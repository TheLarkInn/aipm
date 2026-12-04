//! Pack pipeline — creates `.aipm` archives from plugin directories.
//!
//! The pack flow collects files from a plugin directory, normalises the
//! manifest (workspace/catalog references), and produces a deterministic
//! gzip-compressed tar archive.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::fs::Fs;
use crate::store::hash::sha512_hex;

/// Maximum archive size in bytes (50 MiB).
pub const MAX_ARCHIVE_SIZE: u64 = 50 * 1024 * 1024;

/// Secret file patterns excluded by default.
const SECRET_PATTERNS: &[&str] = &[".env", "credentials.json", ".git"];

/// Error type for pack operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Archive exceeds maximum size.
    #[error("archive exceeds maximum size")]
    TooLarge,
    /// Manifest parse error.
    #[error("invalid manifest: {0}")]
    Manifest(String),
}

/// A single file entry destined for the archive.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileEntry {
    /// Relative path inside the archive.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
}

/// Result of a dry-run pack.
#[derive(Debug)]
pub struct DryRunResult {
    /// Files that would be included.
    pub files: Vec<FileEntry>,
    /// Estimated archive size in bytes.
    pub estimated_size: u64,
}

/// Result of a successful pack.
#[derive(Debug)]
pub struct Outcome {
    /// Path to the created `.aipm` archive.
    pub archive_path: PathBuf,
    /// SHA-512 checksum of the archive.
    pub checksum: String,
    /// Files included in the archive.
    pub files: Vec<FileEntry>,
}

/// Manifest information extracted for packing.
#[derive(Debug, Clone)]
pub struct ManifestInfo {
    /// Package name.
    pub name: String,
    /// Package version.
    pub version: String,
    /// Files allowlist (empty means include all non-secret files).
    pub files: Vec<String>,
    /// Components declared in the manifest.
    pub components: BTreeMap<String, Vec<String>>,
}

/// Workspace member information for normalisation.
#[derive(Debug, Clone)]
pub struct WorkspaceMember {
    /// Member name.
    pub name: String,
    /// Member version.
    pub version: String,
}

/// Catalog entry for normalisation.
#[derive(Debug, Clone)]
pub struct CatalogEntry {
    /// Package name.
    pub name: String,
    /// Resolved version requirement.
    pub version_req: String,
}

/// Parse manifest info from an `aipm.toml` string.
///
/// # Errors
///
/// Returns an error if the manifest is malformed.
pub fn parse_manifest_info(content: &str) -> Result<ManifestInfo, Error> {
    let doc: toml::Value = toml::from_str(content).map_err(|e| Error::Manifest(e.to_string()))?;
    let pkg = doc.get("package").ok_or_else(|| Error::Manifest("missing [package]".to_string()))?;
    let name = pkg
        .get("name")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| Error::Manifest("missing package.name".to_string()))?
        .to_string();
    let version = pkg
        .get("version")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| Error::Manifest("missing package.version".to_string()))?
        .to_string();
    let files = doc
        .get("package")
        .and_then(|p| p.get("files"))
        .and_then(toml::Value::as_array)
        .map_or_else(Vec::new, |arr| {
            arr.iter().filter_map(toml::Value::as_str).map(String::from).collect()
        });

    let components =
        doc.get("components").and_then(toml::Value::as_table).map_or_else(BTreeMap::new, |t| {
            t.iter()
                .map(|(k, v)| {
                    let paths = v.as_array().map_or_else(Vec::new, |a| {
                        a.iter().filter_map(toml::Value::as_str).map(String::from).collect()
                    });
                    (k.clone(), paths)
                })
                .collect()
        });
    Ok(ManifestInfo { name, version, files, components })
}

/// Normalise workspace references in a manifest string.
///
/// Replaces `{ workspace = "^" }` entries with concrete `"^<version>"` values.
#[must_use]
pub fn normalise_workspace_refs(manifest: &str, members: &[WorkspaceMember]) -> String {
    let mut result = manifest.to_string();
    for member in members {
        let dep_pattern = format!("{} = {{ workspace = \"^\" }}", member.name);
        let dep_replacement = format!("{} = \"^{}\"", member.name, member.version);
        result = result.replace(&dep_pattern, &dep_replacement);
    }
    result
}

/// Normalise catalog references in a manifest string.
///
/// Replaces `"catalog:"` entries with concrete version requirements.
#[must_use]
pub fn normalise_catalog_refs(manifest: &str, catalog: &[CatalogEntry]) -> String {
    let mut result = manifest.to_string();
    for entry in catalog {
        let cat_pattern = format!("{} = \"catalog:\"", entry.name);
        let replacement = format!("{} = \"{}\"", entry.name, entry.version_req);
        result = result.replace(&cat_pattern, &replacement);
    }
    result
}

/// Check whether a path matches a secret pattern.
#[must_use]
pub fn is_secret(path: &str) -> bool {
    for pattern in SECRET_PATTERNS {
        if path == *pattern {
            return true;
        }
        if path.starts_with(&format!("{pattern}/")) {
            return true;
        }
        for component in path.split('/') {
            if component == *pattern {
                return true;
            }
        }
    }
    false
}

/// Check whether a path is allowed by the files allowlist.
///
/// If the allowlist is empty, all non-secret files are allowed.
#[must_use]
pub fn is_allowed(path: &str, allowlist: &[String]) -> bool {
    if allowlist.is_empty() {
        return !is_secret(path);
    }
    for allowed in allowlist {
        if path == allowed {
            return true;
        }
        let trimmed = allowed.trim_end_matches('/');
        if path == trimmed || path.starts_with(&format!("{trimmed}/")) {
            return true;
        }
    }
    false
}

/// Collect files from a directory for packing.
///
/// # Errors
///
/// Returns an error on I/O failure.
pub fn collect_files(
    dir: &Path,
    allowlist: &[String],
    fs: &dyn Fs,
) -> Result<Vec<FileEntry>, Error> {
    let mut entries = Vec::new();
    collect_recursive(dir, dir, allowlist, fs, &mut entries)?;
    entries.sort();
    Ok(entries)
}

fn collect_recursive(
    base: &Path,
    current: &Path,
    allowlist: &[String],
    fs: &dyn Fs,
    entries: &mut Vec<FileEntry>,
) -> Result<(), Error> {
    let Ok(listing) = std::fs::read_dir(current) else {
        return Ok(());
    };
    for entry in listing {
        let entry = entry?;
        let path = entry.path();
        let rel = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().to_string();

        if is_secret(&rel) {
            continue;
        }

        if path.is_dir() {
            collect_recursive(base, &path, allowlist, fs, entries)?;
        } else if is_allowed(&rel, allowlist) {
            let size = fs.read_to_string(&path).map_or(0, |s| s.len() as u64);
            entries.push(FileEntry { path: rel, size });
        }
    }
    Ok(())
}

/// Create a deterministic gzip-compressed tar archive.
///
/// Files are sorted alphabetically, timestamps are zeroed, and the archive
/// is reproducible across runs.
///
/// # Errors
///
/// Returns an error on I/O failure or if the archive exceeds the size limit.
pub fn create_archive(
    dir: &Path,
    info: &ManifestInfo,
    normalised_manifest: &str,
    files: &[FileEntry],
    output_dir: &Path,
) -> Result<Outcome, Error> {
    let archive_name = format!("{}-{}.aipm", info.name, info.version);
    let archive_path = output_dir.join(&archive_name);

    let buf = build_archive_bytes(dir, normalised_manifest, files)?;

    if buf.len() as u64 > MAX_ARCHIVE_SIZE {
        return Err(Error::TooLarge);
    }

    let checksum = sha512_hex(&buf);

    std::fs::write(&archive_path, &buf)?;

    Ok(Outcome { archive_path, checksum, files: files.to_vec() })
}

/// Build archive bytes without writing to disk.
fn build_archive_bytes(
    dir: &Path,
    normalised_manifest: &str,
    files: &[FileEntry],
) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::new();
    {
        let encoder = flate2::write::GzEncoder::new(&mut buf, flate2::Compression::default());
        let mut tar_builder = tar::Builder::new(encoder);

        let manifest_bytes = normalised_manifest.as_bytes();
        let mut header = tar::Header::new_gnu();
        header.set_size(manifest_bytes.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(0);
        header.set_cksum();
        tar_builder.append_data(&mut header, "aipm.toml", manifest_bytes)?;

        for file in files {
            if file.path == "aipm.toml" {
                continue;
            }
            let full_path = dir.join(&file.path);
            let content = std::fs::read(&full_path)?;
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_cksum();
            tar_builder.append_data(&mut header, &file.path, content.as_slice())?;
        }

        let encoder = tar_builder.into_inner()?;
        encoder.finish()?;
    }
    Ok(buf)
}

/// Perform a dry-run pack: list files and estimate size without creating an archive.
///
/// # Errors
///
/// Returns an error on I/O failure.
pub fn dry_run(dir: &Path, allowlist: &[String], fs: &dyn Fs) -> Result<DryRunResult, Error> {
    let files = collect_files(dir, allowlist, fs)?;
    let estimated_size: u64 = files.iter().map(|f| f.size).sum();
    Ok(DryRunResult { files, estimated_size })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_secret() {
        assert!(is_secret(".env"));
        assert!(is_secret("credentials.json"));
        assert!(is_secret(".git"));
        assert!(is_secret(".git/config"));
        assert!(!is_secret("src/main.rs"));
        assert!(!is_secret("aipm.toml"));
    }

    #[test]
    fn test_is_allowed_empty_allowlist() {
        let allow: Vec<String> = vec![];
        assert!(is_allowed("src/main.rs", &allow));
        assert!(!is_allowed(".env", &allow));
    }

    #[test]
    fn test_is_allowed_with_allowlist() {
        let allow = vec!["skills/".to_string(), "agents/".to_string(), "aipm.toml".to_string()];
        assert!(is_allowed("skills/review.md", &allow));
        assert!(is_allowed("agents/helper.md", &allow));
        assert!(is_allowed("aipm.toml", &allow));
        assert!(!is_allowed("secrets.env", &allow));
    }

    #[test]
    fn test_parse_manifest_info() {
        let content = "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n";
        let info = parse_manifest_info(content).unwrap();
        assert_eq!(info.name, "my-plugin");
        assert_eq!(info.version, "0.1.0");
        assert!(info.files.is_empty());
    }

    #[test]
    fn test_parse_manifest_info_with_files() {
        let content =
            "[package]\nname = \"p\"\nversion = \"1.0.0\"\nfiles = [\"skills/\", \"aipm.toml\"]\n";
        let info = parse_manifest_info(content).unwrap();
        assert_eq!(info.files.len(), 2);
    }

    #[test]
    fn test_parse_manifest_info_with_components() {
        let content = "[package]\nname = \"p\"\nversion = \"1.0.0\"\n\n[components]\nskills = [\"skills/review/SKILL.md\"]\n";
        let info = parse_manifest_info(content).unwrap();
        assert_eq!(info.components.len(), 1);
        assert!(info.components.contains_key("skills"));
    }

    #[test]
    fn test_normalise_workspace_refs() {
        let manifest = "[dependencies]\ncore-hooks = { workspace = \"^\" }\n";
        let members =
            vec![WorkspaceMember { name: "core-hooks".to_string(), version: "2.3.0".to_string() }];
        let result = normalise_workspace_refs(manifest, &members);
        assert!(result.contains("\"^2.3.0\""));
        assert!(!result.contains("workspace"));
    }

    #[test]
    fn test_normalise_catalog_refs() {
        let manifest = "[dependencies]\ncommon-skill = \"catalog:\"\n";
        let catalog = vec![CatalogEntry {
            name: "common-skill".to_string(),
            version_req: "^2.0.0".to_string(),
        }];
        let result = normalise_catalog_refs(manifest, &catalog);
        assert!(result.contains("\"^2.0.0\""));
        assert!(!result.contains("catalog:"));
    }

    #[test]
    fn test_parse_manifest_missing_package() {
        let content = "name = \"test\"\n";
        let result = parse_manifest_info(content);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_manifest_missing_name() {
        let content = "[package]\nversion = \"1.0.0\"\n";
        let result = parse_manifest_info(content);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_manifest_missing_version() {
        let content = "[package]\nname = \"test\"\n";
        let result = parse_manifest_info(content);
        assert!(result.is_err());
    }

    #[test]
    fn test_is_secret_subdirectory() {
        assert!(is_secret(".git/objects/abc"));
    }

    #[test]
    fn test_is_allowed_directory_prefix() {
        let allow = vec!["skills/".to_string()];
        assert!(is_allowed("skills/deep/nested.md", &allow));
        assert!(!is_allowed("other/file.rs", &allow));
    }

    #[test]
    fn test_normalise_workspace_no_match() {
        let manifest = "[dependencies]\nother = \"^1.0\"\n";
        let members =
            vec![WorkspaceMember { name: "core-hooks".to_string(), version: "2.3.0".to_string() }];
        let result = normalise_workspace_refs(manifest, &members);
        assert_eq!(result, manifest);
    }

    #[test]
    fn test_normalise_catalog_no_match() {
        let manifest = "[dependencies]\nother = \"^1.0\"\n";
        let catalog = vec![CatalogEntry {
            name: "common-skill".to_string(),
            version_req: "^2.0.0".to_string(),
        }];
        let result = normalise_catalog_refs(manifest, &catalog);
        assert_eq!(result, manifest);
    }

    #[test]
    fn test_create_archive_deterministic() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "[package]\nname = \"test\"\nversion = \"1.0.0\"\n")
            .unwrap();
        std::fs::write(dir.join("readme.md"), "hello").unwrap();

        let info = ManifestInfo {
            name: "test".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![
            FileEntry { path: "aipm.toml".to_string(), size: 42 },
            FileEntry { path: "readme.md".to_string(), size: 5 },
        ];
        let manifest = "[package]\nname = \"test\"\nversion = \"1.0.0\"\n";

        let out1 = tmp.path().join("out1");
        std::fs::create_dir_all(&out1).unwrap();
        let r1 = create_archive(&dir, &info, manifest, &files, &out1).unwrap();

        let out2 = tmp.path().join("out2");
        std::fs::create_dir_all(&out2).unwrap();
        let r2 = create_archive(&dir, &info, manifest, &files, &out2).unwrap();

        assert_eq!(r1.checksum, r2.checksum);
    }

    #[test]
    fn test_create_archive_is_gzip_tar() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "[package]\nname = \"t\"\nversion = \"1.0.0\"\n")
            .unwrap();

        let info = ManifestInfo {
            name: "t".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![FileEntry { path: "aipm.toml".to_string(), size: 40 }];
        let manifest = "[package]\nname = \"t\"\nversion = \"1.0.0\"\n";

        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let result = create_archive(&dir, &info, manifest, &files, &out).unwrap();

        // Verify gzip magic bytes
        let bytes = std::fs::read(&result.archive_path).unwrap();
        assert!(bytes.len() >= 2);
        assert_eq!(bytes.get(0).copied(), Some(0x1f));
        assert_eq!(bytes.get(1).copied(), Some(0x8b));
    }

    #[test]
    fn test_archive_contains_normalised_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "original").unwrap();

        let info = ManifestInfo {
            name: "t".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![FileEntry { path: "aipm.toml".to_string(), size: 8 }];
        let normalised = "[package]\nname = \"t\"\nversion = \"1.0.0\"\n";

        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let result = create_archive(&dir, &info, normalised, &files, &out).unwrap();

        // Read back and verify content
        let bytes = std::fs::read(&result.archive_path).unwrap();
        let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut archive = tar::Archive::new(decoder);
        let mut found = false;
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().to_string();
            if path == "aipm.toml" {
                let mut content = String::new();
                std::io::Read::read_to_string(&mut entry, &mut content).unwrap();
                assert_eq!(content, normalised);
                found = true;
            }
        }
        assert!(found, "archive must contain aipm.toml");
    }

    #[test]
    fn test_archive_timestamps_zeroed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "data").unwrap();

        let info = ManifestInfo {
            name: "t".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![FileEntry { path: "aipm.toml".to_string(), size: 4 }];

        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let result = create_archive(&dir, &info, "data", &files, &out).unwrap();

        let bytes = std::fs::read(&result.archive_path).unwrap();
        let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut archive = tar::Archive::new(decoder);
        for entry in archive.entries().unwrap() {
            let entry = entry.unwrap();
            assert_eq!(entry.header().mtime().unwrap(), 0);
        }
    }

    #[test]
    fn test_is_secret_nested_component() {
        assert!(is_secret("src/.env"));
        assert!(is_secret("deep/nested/.git"));
        assert!(is_secret("path/to/credentials.json"));
    }

    #[test]
    fn test_is_allowed_trimmed_exact_match() {
        let allow = vec!["skills/".to_string()];
        assert!(is_allowed("skills", &allow));
    }

    #[test]
    fn test_collect_files_nonexistent_dir() {
        let fs = crate::fs::Real;
        let result = collect_files(Path::new("/nonexistent_dir_aipm_test"), &[], &fs);
        match result {
            Ok(files) => assert!(files.is_empty()),
            Err(_) => {},
        }
    }

    #[test]
    fn test_create_archive_too_large() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "[package]\nname = \"big\"\nversion = \"1.0.0\"\n")
            .unwrap();

        let large_path = dir.join("big.bin");
        let size: usize = 55 * 1024 * 1024;
        let mut data = vec![0u8; size];
        let mut state: u64 = 0x1234_5678_9abc_def0;
        for byte in data.iter_mut() {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            *byte = (state >> 33) as u8;
        }
        std::fs::write(&large_path, &data).unwrap();
        drop(data);

        let info = ManifestInfo {
            name: "big".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![
            FileEntry { path: "aipm.toml".to_string(), size: 42 },
            FileEntry { path: "big.bin".to_string(), size: size as u64 },
        ];
        let manifest = "[package]\nname = \"big\"\nversion = \"1.0.0\"\n";

        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let result = create_archive(&dir, &info, manifest, &files, &out);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), Error::TooLarge), "expected TooLarge error");
    }

    #[test]
    fn test_archive_multiple_files_manifest_check() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aipm.toml"), "original").unwrap();
        std::fs::write(dir.join("readme.md"), "hello").unwrap();

        let info = ManifestInfo {
            name: "t".to_string(),
            version: "1.0.0".to_string(),
            files: vec![],
            components: BTreeMap::new(),
        };
        let files = vec![
            FileEntry { path: "aipm.toml".to_string(), size: 8 },
            FileEntry { path: "readme.md".to_string(), size: 5 },
        ];
        let normalised = "[package]\nname = \"t\"\nversion = \"1.0.0\"\n";

        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let result = create_archive(&dir, &info, normalised, &files, &out).unwrap();

        let bytes = std::fs::read(&result.archive_path).unwrap();
        let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut archive = tar::Archive::new(decoder);
        let mut found_manifest = false;
        let mut found_readme = false;
        for entry in archive.entries().unwrap() {
            let entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().to_string();
            if path == "aipm.toml" {
                found_manifest = true;
            } else if path == "readme.md" {
                found_readme = true;
            }
        }
        assert!(found_manifest, "archive must contain aipm.toml");
        assert!(found_readme, "archive must contain readme.md");
    }
}
