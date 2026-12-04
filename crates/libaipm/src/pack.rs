//! Archive packing for `.aipm` packages.
//!
//! Creates deterministic gzip-compressed tar archives from plugin directories.
//! Archives normalize manifest references, zero timestamps, sort entries
//! alphabetically, and exclude secrets by default.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::manifest;
use crate::manifest::types::Manifest;
use crate::registry::error::Error;

/// Maximum archive size in bytes (50 MiB).
const MAX_ARCHIVE_SIZE: u64 = 50 * 1024 * 1024;

/// Files and directories excluded from archives by default.
const SECRET_PATTERNS: &[&str] = &[".env", "credentials.json", ".git/", ".git"];

/// Result of a dry-run pack operation.
#[derive(Debug)]
pub struct DryRunResult {
    /// Files that would be included in the archive.
    pub files: Vec<String>,
    /// Estimated archive size in bytes.
    pub estimated_size: u64,
}

/// Result of a successful pack operation.
#[derive(Debug)]
pub struct Outcome {
    /// Path to the created archive file.
    pub archive_path: PathBuf,
    /// SHA-512 checksum of the archive.
    pub checksum: String,
    /// Files included in the archive.
    pub files: Vec<String>,
}

/// Opts for the pack operation.
#[derive(Debug, Default)]
pub struct Opts {
    /// If true, only report what would be packed without creating an archive.
    pub dry_run: bool,
    /// Output directory for the archive (defaults to current directory).
    pub output_dir: Option<PathBuf>,
    /// Workspace dependency versions for normalizing `workspace = "^"` refs.
    pub workspace_versions: BTreeMap<String, String>,
    /// Catalog definitions for normalizing `catalog:` refs.
    pub catalog: BTreeMap<String, String>,
}

/// Normalize workspace and catalog references in the manifest TOML string.
///
/// Returns the normalized TOML content.
///
/// # Errors
///
/// Returns `Error::Io` if the manifest cannot be parsed or normalized.
pub fn normalize_manifest(
    manifest_toml: &str,
    workspace_versions: &BTreeMap<String, String>,
    catalog: &BTreeMap<String, String>,
) -> Result<String, Error> {
    let mut doc: toml_edit::DocumentMut =
        manifest_toml.parse().map_err(|e| Error::Io { reason: format!("parse manifest: {e}") })?;

    if let Some(deps) = doc.get_mut("dependencies").and_then(|d| d.as_table_like_mut()) {
        let keys: Vec<String> = deps.iter().map(|(k, _)| k.to_string()).collect();
        for key in keys {
            let needs_workspace = deps
                .get(&key)
                .and_then(|v| v.as_table_like())
                .and_then(|t| t.get("workspace"))
                .is_some();

            let needs_catalog =
                deps.get(&key).and_then(|v| v.as_str()).is_some_and(|s| s.starts_with("catalog:"));

            if needs_workspace {
                if let Some(version) = workspace_versions.get(&key) {
                    let new_val = format!("^{version}");
                    deps.insert(
                        &key,
                        toml_edit::Item::Value(toml_edit::Value::String(
                            toml_edit::Formatted::new(new_val),
                        )),
                    );
                }
            } else if needs_catalog {
                if let Some(version) = catalog.get(&key) {
                    deps.insert(
                        &key,
                        toml_edit::Item::Value(toml_edit::Value::String(
                            toml_edit::Formatted::new(version.clone()),
                        )),
                    );
                }
            }
        }
    }

    Ok(doc.to_string())
}

/// Collect files to include in the archive.
///
/// When a `files` allowlist is declared in the manifest, only those paths
/// (plus `aipm.toml`) are included. Otherwise all files in the directory
/// are included except secrets.
fn collect_files(plugin_dir: &Path, manifest: &Manifest) -> Result<Vec<PathBuf>, Error> {
    let allowlist = manifest.package.as_ref().and_then(|p| p.files.as_ref());

    let mut files = Vec::new();

    if let Some(patterns) = allowlist {
        let manifest_path = plugin_dir.join("aipm.toml");
        if manifest_path.exists() {
            files.push(PathBuf::from("aipm.toml"));
        }
        for pattern in patterns {
            let full = plugin_dir.join(pattern);
            if full.is_dir() {
                collect_dir_recursive(&full, plugin_dir, &mut files)?;
            } else if full.exists() && pattern != "aipm.toml" {
                files.push(PathBuf::from(pattern));
            }
        }
    } else {
        collect_dir_recursive(plugin_dir, plugin_dir, &mut files)?;
        files.retain(|f| {
            let s = f.to_string_lossy();
            !SECRET_PATTERNS.iter().any(|pat| {
                let pat_trimmed = pat.trim_end_matches('/');
                s == *pat || s.starts_with(&format!("{pat_trimmed}/")) || s == pat_trimmed
            })
        });
    }

    files.sort();
    files.dedup();
    Ok(files)
}

/// Recursively collect files from a directory.
fn collect_dir_recursive(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) -> Result<(), Error> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| Error::Io { reason: format!("read dir {}: {e}", dir.display()) })?;

    for entry in entries {
        let entry = entry.map_err(|e| Error::Io { reason: format!("read entry: {e}") })?;
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .map_err(|e| Error::Io { reason: format!("strip prefix: {e}") })?;

        if path.is_dir() {
            collect_dir_recursive(&path, base, out)?;
        } else {
            out.push(rel.to_path_buf());
        }
    }
    Ok(())
}

/// Estimate archive size from the raw file sizes.
fn estimate_size(plugin_dir: &Path, files: &[PathBuf]) -> u64 {
    files.iter().filter_map(|f| std::fs::metadata(plugin_dir.join(f)).ok()).map(|m| m.len()).sum()
}

/// Check that all declared component paths exist on disk.
///
/// # Errors
///
/// Returns `Error::ComponentNotFound` for the first missing component file.
pub fn validate_components(plugin_dir: &Path, manifest: &Manifest) -> Result<(), Error> {
    let Some(components) = &manifest.components else { return Ok(()) };

    let all_paths: Vec<&str> = [
        components.skills.as_deref(),
        components.commands.as_deref(),
        components.agents.as_deref(),
        components.hooks.as_deref(),
        components.mcp_servers.as_deref(),
        components.lsp_servers.as_deref(),
        components.scripts.as_deref(),
        components.output_styles.as_deref(),
        components.settings.as_deref(),
    ]
    .iter()
    .filter_map(|opt| *opt)
    .flat_map(|paths| paths.iter().map(String::as_str))
    .collect();

    for path in all_paths {
        if !plugin_dir.join(path).exists() {
            return Err(Error::ComponentNotFound { path: path.to_string() });
        }
    }

    Ok(())
}

/// Create a `.aipm` archive from a plugin directory.
///
/// Returns the archive bytes and the list of included files.
///
/// # Errors
///
/// Returns `Error` if files cannot be read, the manifest is invalid,
/// or the archive exceeds the maximum size.
pub fn create_archive(
    plugin_dir: &Path,
    normalized_manifest: &str,
    files: &[PathBuf],
) -> Result<Vec<u8>, Error> {
    let mut compressed = Vec::new();
    {
        let encoder =
            flate2::write::GzEncoder::new(&mut compressed, flate2::Compression::default());
        let mut archive = tar::Builder::new(encoder);

        for file in files {
            let (content, path_str) = if file.to_string_lossy() == "aipm.toml" {
                (normalized_manifest.as_bytes().to_vec(), "aipm.toml".to_string())
            } else {
                let full_path = plugin_dir.join(file);
                let bytes = std::fs::read(&full_path).map_err(|e| Error::Io {
                    reason: format!("read {}: {e}", full_path.display()),
                })?;
                (bytes, file.to_string_lossy().to_string())
            };
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_cksum();
            archive
                .append_data(&mut header, &path_str, content.as_slice())
                .map_err(|e| Error::Io { reason: format!("append {path_str}: {e}") })?;
        }

        archive.finish().map_err(|e| Error::Io { reason: format!("finish archive: {e}") })?;
    }

    Ok(compressed)
}

/// Compute the SHA-512 checksum of a byte slice.
pub fn sha512_checksum(data: &[u8]) -> String {
    use sha2::Digest;
    let hash = sha2::Sha512::digest(data);
    hex_encode(&hash)
}

/// Hex-encode a byte slice.
fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Pack a plugin directory into a `.aipm` archive.
///
/// # Errors
///
/// Returns `Error` on I/O failures, invalid manifests, missing components,
/// or when the archive exceeds the maximum size.
pub fn pack(plugin_dir: &Path, options: &Opts) -> Result<Outcome, Error> {
    let manifest_path = plugin_dir.join("aipm.toml");
    let manifest_toml = std::fs::read_to_string(&manifest_path)
        .map_err(|e| Error::Io { reason: format!("read manifest: {e}") })?;

    let manifest: Manifest = manifest::parse(&manifest_toml)
        .map_err(|e| Error::Io { reason: format!("parse manifest: {e}") })?;

    let pkg = manifest
        .package
        .as_ref()
        .ok_or_else(|| Error::Io { reason: "manifest has no [package] section".to_string() })?;

    let name = &pkg.name;
    let version = &pkg.version;

    let normalized =
        normalize_manifest(&manifest_toml, &options.workspace_versions, &options.catalog)?;

    let files = collect_files(plugin_dir, &manifest)?;

    let estimated_size = estimate_size(plugin_dir, &files);

    if options.dry_run {
        return Ok(Outcome {
            archive_path: PathBuf::new(),
            checksum: String::new(),
            files: files.iter().map(|f| f.to_string_lossy().to_string()).collect(),
        });
    }

    if estimated_size > MAX_ARCHIVE_SIZE {
        return Err(Error::ArchiveTooLarge { size: estimated_size, max: MAX_ARCHIVE_SIZE });
    }

    let archive_bytes = create_archive(plugin_dir, &normalized, &files)?;

    let output_dir = options.output_dir.as_deref().unwrap_or(plugin_dir);
    let sanitized_name = name.replace('/', "-").trim_start_matches('@').to_string();
    let archive_name = format!("{sanitized_name}-{version}.aipm");
    let archive_path = output_dir.join(&archive_name);
    std::fs::write(&archive_path, &archive_bytes)
        .map_err(|e| Error::Io { reason: format!("write archive: {e}") })?;

    let checksum = sha512_checksum(&archive_bytes);

    Ok(Outcome {
        archive_path,
        checksum,
        files: files.iter().map(|f| f.to_string_lossy().to_string()).collect(),
    })
}

/// Perform a dry-run pack, returning file listing and estimated size.
///
/// # Errors
///
/// Returns `Error` on I/O failures or invalid manifests.
pub fn dry_run(plugin_dir: &Path, _options: &Opts) -> Result<DryRunResult, Error> {
    let manifest_path = plugin_dir.join("aipm.toml");
    let manifest_toml = std::fs::read_to_string(&manifest_path)
        .map_err(|e| Error::Io { reason: format!("read manifest: {e}") })?;

    let manifest: Manifest = manifest::parse(&manifest_toml)
        .map_err(|e| Error::Io { reason: format!("parse manifest: {e}") })?;

    let files = collect_files(plugin_dir, &manifest)?;
    let estimated_size = estimate_size(plugin_dir, &files);

    Ok(DryRunResult {
        files: files.iter().map(|f| f.to_string_lossy().to_string()).collect(),
        estimated_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_encode_empty() {
        assert_eq!(hex_encode(&[]), "");
    }

    #[test]
    fn hex_encode_known_bytes() {
        assert_eq!(hex_encode(&[0x00, 0xff, 0xab]), "00ffab");
    }

    #[test]
    fn sha512_checksum_deterministic() {
        let a = sha512_checksum(b"test data");
        let b = sha512_checksum(b"test data");
        assert_eq!(a, b, "same input should produce same checksum");
    }

    #[test]
    fn normalize_manifest_no_deps() {
        let toml = "[package]\nname = \"test\"\nversion = \"0.1.0\"\n";
        let result = normalize_manifest(toml, &BTreeMap::new(), &BTreeMap::new());
        assert!(result.is_ok());
        assert!(result.as_ref().unwrap().contains("name = \"test\""));
    }

    #[test]
    fn normalize_manifest_workspace_ref() {
        let toml = "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\n\
                     [dependencies]\ncore-hooks = { workspace = \"^\" }\n";
        let mut ws = BTreeMap::new();
        ws.insert("core-hooks".to_string(), "2.3.0".to_string());
        let result = normalize_manifest(toml, &ws, &BTreeMap::new());
        assert!(result.is_ok());
        let normalized = result.as_ref().unwrap();
        assert!(normalized.contains("core-hooks = \"^2.3.0\""), "got: {normalized}");
        assert!(!normalized.contains("workspace"), "workspace ref should be removed: {normalized}");
    }

    #[test]
    fn normalize_manifest_catalog_ref() {
        let toml = "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\n\
                     [dependencies]\ncommon-skill = \"catalog:\"\n";
        let mut cat = BTreeMap::new();
        cat.insert("common-skill".to_string(), "^2.0.0".to_string());
        let result = normalize_manifest(toml, &BTreeMap::new(), &cat);
        assert!(result.is_ok());
        let normalized = result.as_ref().unwrap();
        assert!(normalized.contains("common-skill = \"^2.0.0\""), "got: {normalized}");
    }

    #[test]
    fn secret_patterns_cover_common_secrets() {
        assert!(SECRET_PATTERNS.contains(&".env"));
        assert!(SECRET_PATTERNS.contains(&"credentials.json"));
        assert!(SECRET_PATTERNS.contains(&".git/"));
    }

    #[test]
    fn max_archive_size_is_50mib() {
        assert_eq!(MAX_ARCHIVE_SIZE, 50 * 1024 * 1024);
    }

    #[test]
    fn validate_components_no_components() {
        let manifest = Manifest::default();
        let dir = tempfile::TempDir::new().unwrap();
        assert!(validate_components(dir.path(), &manifest).is_ok());
    }

    #[test]
    fn validate_components_missing_skill() {
        let manifest_toml = "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\n\
                              [components]\nskills = [\"skills/review/SKILL.md\"]\n";
        let manifest = manifest::parse(manifest_toml).unwrap();
        let dir = tempfile::TempDir::new().unwrap();
        let result = validate_components(dir.path(), &manifest);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("component not found"), "got: {err}");
    }

    #[test]
    fn validate_components_existing_skill() {
        let manifest_toml = "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\n\
                              [components]\nskills = [\"skills/review/SKILL.md\"]\n";
        let manifest = manifest::parse(manifest_toml).unwrap();
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("skills/review")).unwrap();
        std::fs::write(dir.path().join("skills/review/SKILL.md"), "# Skill").unwrap();
        assert!(validate_components(dir.path(), &manifest).is_ok());
    }

    #[test]
    fn pack_deterministic_archive() {
        let dir = tempfile::TempDir::new().unwrap();
        let plugin_dir = dir.path().join("my-plugin");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(
            plugin_dir.join("aipm.toml"),
            "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(plugin_dir.join("README.md"), "# My Plugin").unwrap();

        let manifest =
            manifest::parse("[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n").unwrap();
        let files = collect_files(&plugin_dir, &manifest).unwrap();
        let manifest_toml = std::fs::read_to_string(plugin_dir.join("aipm.toml")).unwrap();
        let normalized =
            normalize_manifest(&manifest_toml, &BTreeMap::new(), &BTreeMap::new()).unwrap();

        let archive1 = create_archive(&plugin_dir, &normalized, &files).unwrap();
        let archive2 = create_archive(&plugin_dir, &normalized, &files).unwrap();

        assert_eq!(
            sha512_checksum(&archive1),
            sha512_checksum(&archive2),
            "archives should be identical"
        );
    }

    #[test]
    fn collect_files_with_allowlist() {
        let dir = tempfile::TempDir::new().unwrap();
        let plugin_dir = dir.path().join("my-plugin");
        std::fs::create_dir_all(plugin_dir.join("skills")).unwrap();
        std::fs::write(
            plugin_dir.join("aipm.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\
             files = [\"skills/\", \"aipm.toml\"]\n",
        )
        .unwrap();
        std::fs::write(plugin_dir.join("skills/main.md"), "skill").unwrap();
        std::fs::write(plugin_dir.join("secrets.env"), "SECRET=x").unwrap();

        let manifest =
            manifest::parse(&std::fs::read_to_string(plugin_dir.join("aipm.toml")).unwrap())
                .unwrap();
        let files = collect_files(&plugin_dir, &manifest).unwrap();

        let file_strs: Vec<String> =
            files.iter().map(|f| f.to_string_lossy().to_string()).collect();
        assert!(file_strs.contains(&"aipm.toml".to_string()));
        assert!(file_strs.contains(&"skills/main.md".to_string()));
        assert!(!file_strs.contains(&"secrets.env".to_string()));
    }

    #[test]
    fn collect_files_excludes_secrets() {
        let dir = tempfile::TempDir::new().unwrap();
        let plugin_dir = dir.path().join("my-plugin");
        std::fs::create_dir_all(plugin_dir.join(".git")).unwrap();
        std::fs::write(
            plugin_dir.join("aipm.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(plugin_dir.join(".env"), "SECRET=x").unwrap();
        std::fs::write(plugin_dir.join("credentials.json"), "{}").unwrap();
        std::fs::write(plugin_dir.join(".git/config"), "").unwrap();

        let manifest =
            manifest::parse(&std::fs::read_to_string(plugin_dir.join("aipm.toml")).unwrap())
                .unwrap();
        let files = collect_files(&plugin_dir, &manifest).unwrap();

        let file_strs: Vec<String> =
            files.iter().map(|f| f.to_string_lossy().to_string()).collect();
        assert!(!file_strs.contains(&".env".to_string()));
        assert!(!file_strs.contains(&"credentials.json".to_string()));
        assert!(!file_strs.iter().any(|f| f.starts_with(".git")));
    }

    #[test]
    fn dry_run_does_not_create_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let plugin_dir = dir.path().join("my-plugin");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(
            plugin_dir.join("aipm.toml"),
            "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let result = dry_run(&plugin_dir, &Opts::default());
        assert!(result.is_ok());
        let dr = result.unwrap();
        assert!(!dr.files.is_empty());
        assert!(!plugin_dir.join("my-plugin-0.1.0.aipm").exists());
    }

    #[test]
    fn estimate_size_sums_file_sizes() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
        std::fs::write(dir.path().join("b.txt"), "world!").unwrap();

        let files = vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")];
        let size = estimate_size(dir.path(), &files);
        assert_eq!(size, 11);
    }
}
