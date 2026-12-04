//! Dependency patching — create, apply, remove, and list patches for
//! installed dependencies without forking them.
//!
//! Inspired by pnpm's built-in `patch` / `patch-commit` workflow.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

// =========================================================================
// Error type
// =========================================================================

/// Errors that can occur during patching operations.
#[derive(Debug)]
pub enum Error {
    /// The package is not installed.
    NotInstalled(String),
    /// The patch file could not be applied cleanly.
    ApplyFailed(String),
    /// The patch modifies a package manifest (`aipm.toml`).
    ManifestModified,
    /// An I/O or filesystem error.
    Io(std::io::Error),
    /// The patch file was not found.
    FileNotFound(String),
    /// The patch targets a version that no longer matches.
    ObsoleteVersion {
        /// Package name.
        package: String,
        /// Version the patch was written for.
        patch_version: String,
        /// Currently installed version.
        installed_version: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled(pkg) => write!(f, "package {pkg} is not installed"),
            Self::ApplyFailed(pkg) => {
                write!(f, "patch failed to apply for {pkg}")
            },
            Self::ManifestModified => {
                write!(f, "patches must not modify package manifests")
            },
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::FileNotFound(path) => write!(f, "patch file not found: {path}"),
            Self::ObsoleteVersion { package, patch_version, installed_version } => {
                write!(
                    f,
                    "patch for {package}@{patch_version} may not apply to {installed_version}"
                )
            },
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

// =========================================================================
// Core types
// =========================================================================

/// A single unified-diff hunk.
#[derive(Debug, Clone)]
pub struct DiffHunk {
    /// Relative path of the file being patched.
    pub path: String,
    /// The unified diff content for this file.
    pub diff: String,
}

/// Represents a parsed patch file containing one or more hunks.
#[derive(Debug, Clone)]
pub struct File {
    /// The package identifier (e.g. `code-review-skill@1.0.0`).
    pub package_id: String,
    /// Individual diff hunks.
    pub hunks: Vec<DiffHunk>,
}

/// Result of starting a patch session.
#[derive(Debug)]
pub struct Session {
    /// Package identifier.
    pub package_id: String,
    /// Path to the temporary directory containing a copy of the package.
    pub temp_dir: PathBuf,
}

/// An active patch entry for listing.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Package identifier (e.g. `code-review-skill@1.0.0`).
    pub package_id: String,
    /// Path to the patch file.
    pub file_path: String,
}

/// Result of an install operation w.r.t. patches.
#[derive(Debug)]
pub struct InstallResult {
    /// Successfully applied patches.
    pub applied: Vec<String>,
    /// Warnings generated during install.
    pub warnings: Vec<String>,
    /// Whether the install succeeded overall.
    pub success: bool,
    /// Error message, if the install failed due to a patch.
    pub error: Option<String>,
}

/// Installed package metadata used by the patch system.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    /// Package name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// Files in the installed package (relative paths).
    pub files: Vec<String>,
    /// Contents of each file keyed by relative path.
    pub contents: BTreeMap<String, String>,
}

/// Commit result returned by [`commit`].
#[derive(Debug)]
pub struct CommitResult {
    /// Path where the patch file was written.
    pub file_path: String,
    /// The package identifier.
    pub package_id: String,
}

// =========================================================================
// Public API
// =========================================================================

/// Start a patch session for the given package.
///
/// Creates a temporary directory with a copy of the package's files
/// and returns the path for the user to edit.
pub fn start(installed: &InstalledPackage, temp_base: &Path) -> Result<Session, Error> {
    let package_id = format!("{}@{}", installed.name, installed.version);
    let temp_dir = temp_base.join(&package_id);
    std::fs::create_dir_all(&temp_dir)?;

    for (rel_path, content) in &installed.contents {
        let dest = temp_dir.join(rel_path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dest, content)?;
    }

    Ok(Session { package_id, temp_dir })
}

/// Commit a patch by diffing the edited temp directory against the
/// original installed package.
///
/// Returns an error if the patch modifies `aipm.toml`.
pub fn commit(
    installed: &InstalledPackage,
    temp_dir: &Path,
    patches_dir: &Path,
) -> Result<CommitResult, Error> {
    let package_id = format!("{}@{}", installed.name, installed.version);
    let mut hunks = Vec::new();

    for (rel_path, original) in &installed.contents {
        let edited_path = temp_dir.join(rel_path);
        let edited = std::fs::read_to_string(&edited_path).unwrap_or_default();
        if edited != *original {
            if is_manifest_path(rel_path) {
                return Err(Error::ManifestModified);
            }
            hunks.push(DiffHunk {
                path: rel_path.clone(),
                diff: unified_diff(rel_path, original, &edited),
            });
        }
    }

    if temp_dir.exists() {
        collect_new_files(temp_dir, temp_dir, installed, &mut hunks)?;
    }

    std::fs::create_dir_all(patches_dir)?;
    let patch_filename = format!("{package_id}.patch");
    let dest = patches_dir.join(&patch_filename);
    let mut patch_content = String::new();
    for hunk in &hunks {
        patch_content.push_str(&hunk.diff);
        patch_content.push('\n');
    }
    std::fs::write(&dest, &patch_content)?;

    Ok(CommitResult { file_path: format!("patches/{patch_filename}"), package_id })
}

fn is_manifest_path(rel_path: &str) -> bool {
    rel_path == "aipm.toml" || rel_path.ends_with("/aipm.toml")
}

fn collect_new_files(
    base: &Path,
    current: &Path,
    installed: &InstalledPackage,
    hunks: &mut Vec<DiffHunk>,
) -> Result<(), Error> {
    let Ok(entries) = std::fs::read_dir(current) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_new_files(base, &path, installed, hunks)?;
        } else if let Ok(rel) = path.strip_prefix(base) {
            let rel_str = rel.to_string_lossy().to_string();
            if !installed.contents.contains_key(&rel_str) {
                if is_manifest_path(&rel_str) {
                    return Err(Error::ManifestModified);
                }
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                hunks.push(DiffHunk {
                    path: rel_str.clone(),
                    diff: unified_diff(&rel_str, "", &content),
                });
            }
        }
    }
    Ok(())
}

/// Generate a minimal unified diff between two strings.
fn unified_diff(path: &str, original: &str, edited: &str) -> String {
    let mut diff = format!("--- a/{path}\n+++ b/{path}\n");

    let orig_lines: Vec<&str> =
        if original.is_empty() { Vec::new() } else { original.lines().collect() };
    let edit_lines: Vec<&str> =
        if edited.is_empty() { Vec::new() } else { edited.lines().collect() };

    let orig_start = usize::from(!orig_lines.is_empty());
    let edit_start = usize::from(!edit_lines.is_empty());

    let _ = writeln!(
        diff,
        "@@ -{},{} +{},{} @@",
        orig_start,
        orig_lines.len(),
        edit_start,
        edit_lines.len()
    );
    for line in &orig_lines {
        let _ = writeln!(diff, "-{line}");
    }
    for line in &edit_lines {
        let _ = writeln!(diff, "+{line}");
    }
    diff
}

/// Apply a patch to an installed package's contents.
///
/// Returns the patched file contents, or an error if the patch cannot apply.
pub fn apply(
    installed: &InstalledPackage,
    patch: &File,
) -> Result<BTreeMap<String, String>, Error> {
    let mut contents = installed.contents.clone();
    let pkg_id = format!("{}@{}", installed.name, installed.version);

    for hunk in &patch.hunks {
        let mut new_lines = Vec::new();
        let mut old_lines = Vec::new();
        for line in hunk.diff.lines() {
            if let Some(rest) = line.strip_prefix('+') {
                if !line.starts_with("+++") {
                    new_lines.push(rest.to_string());
                }
            } else if let Some(rest) = line.strip_prefix('-') {
                if !line.starts_with("---") {
                    old_lines.push(rest.to_string());
                }
            }
        }

        if let Some(original) = contents.get(&hunk.path) {
            let current_lines: Vec<&str> = original.lines().collect();
            let old_refs: Vec<&str> = old_lines.iter().map(String::as_str).collect();
            if current_lines != old_refs {
                return Err(Error::ApplyFailed(pkg_id));
            }
        } else if !old_lines.is_empty() {
            return Err(Error::ApplyFailed(pkg_id));
        }

        let new_content = new_lines.join("\n");
        contents.insert(hunk.path.clone(), new_content);
    }

    Ok(contents)
}

/// Parse a patch file from its string contents.
pub fn parse(package_id: &str, content: &str) -> File {
    let mut hunks = Vec::new();
    let mut current_path: Option<String> = None;
    let mut current_diff = String::new();

    for line in content.lines() {
        if let Some(path) = line.strip_prefix("--- a/") {
            if let Some(prev_path) = current_path.take() {
                hunks.push(DiffHunk { path: prev_path, diff: current_diff.clone() });
            }
            current_path = Some(path.to_string());
            current_diff.clear();
        }
        current_diff.push_str(line);
        current_diff.push('\n');
    }

    if let Some(path) = current_path {
        hunks.push(DiffHunk { path, diff: current_diff });
    }

    File { package_id: package_id.to_string(), hunks }
}

/// Remove a patch for a given package id.
pub fn remove(
    package_id: &str,
    patched_deps: &mut BTreeMap<String, String>,
    patches_dir: &Path,
) -> Result<(), Error> {
    let patch_filename = format!("{package_id}.patch");
    let path = patches_dir.join(&patch_filename);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    patched_deps.remove(package_id);
    Ok(())
}

/// List all active patches from the `patched_dependencies` manifest section.
pub fn list(patched_deps: &BTreeMap<String, String>) -> Vec<Entry> {
    patched_deps
        .iter()
        .map(|(id, path)| Entry { package_id: id.clone(), file_path: path.clone() })
        .collect()
}

/// Check for obsolete patches during install.
///
/// Returns warnings for patches whose target version differs from the
/// installed version.
pub fn check_obsolete(
    patched_deps: &BTreeMap<String, String>,
    installed_versions: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for pkg_id in patched_deps.keys() {
        let Some((name, patch_ver)) = pkg_id.rsplit_once('@') else {
            continue;
        };
        if let Some(installed_ver) = installed_versions.get(name) {
            if installed_ver != patch_ver {
                warnings
                    .push(format!("patch for {name}@{patch_ver} may not apply to {installed_ver}"));
            }
        }
    }
    warnings
}

/// Check for unused patches during install.
///
/// Returns warnings for patches referencing packages that are no longer
/// dependencies.
pub fn check_unused(
    patched_deps: &BTreeMap<String, String>,
    dependency_names: &[String],
) -> Vec<String> {
    let mut warnings = Vec::new();
    for pkg_id in patched_deps.keys() {
        let Some((name, _)) = pkg_id.rsplit_once('@') else {
            continue;
        };
        if !dependency_names.contains(&name.to_string()) {
            warnings.push(format!("unused patch for {pkg_id}"));
        }
    }
    warnings
}

/// Install dependencies with patches applied.
///
/// Returns a result describing which patches were applied, any warnings,
/// and whether the install succeeded.
pub fn install_with_patches(
    packages: &[InstalledPackage],
    patched_deps: &BTreeMap<String, String>,
    patch_contents: &BTreeMap<String, String>,
    dependency_names: &[String],
    allow_unused: bool,
) -> InstallResult {
    let mut applied = Vec::new();
    let mut warnings = Vec::new();

    let installed_versions: BTreeMap<String, String> =
        packages.iter().map(|p| (p.name.clone(), p.version.clone())).collect();
    warnings.extend(check_obsolete(patched_deps, &installed_versions));

    let unused_warnings = check_unused(patched_deps, dependency_names);
    if !unused_warnings.is_empty() && !allow_unused {
        return InstallResult {
            applied,
            warnings: unused_warnings,
            success: false,
            error: Some("unused patches found".to_string()),
        };
    }
    warnings.extend(unused_warnings);

    for pkg_id in patched_deps.keys() {
        let Some(content) = patch_contents.get(pkg_id) else {
            continue;
        };
        let patch = parse(pkg_id, content);

        let maybe_pkg = if let Some((name, _ver)) = pkg_id.rsplit_once('@') {
            packages.iter().find(|p| p.name == name)
        } else {
            None
        };

        if let Some(pkg) = maybe_pkg {
            match apply(pkg, &patch) {
                Ok(_patched) => {
                    applied.push(pkg_id.clone());
                },
                Err(e) => {
                    return InstallResult {
                        applied,
                        warnings,
                        success: false,
                        error: Some(e.to_string()),
                    };
                },
            }
        }
    }

    InstallResult { applied, warnings, success: true, error: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_produces_unified_format() {
        let diff = unified_diff("lib.rs", "old line\n", "new line\n");
        assert!(diff.contains("--- a/lib.rs"));
        assert!(diff.contains("+++ b/lib.rs"));
        assert!(diff.contains("-old line"));
        assert!(diff.contains("+new line"));
    }

    #[test]
    fn parse_and_apply_roundtrip() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "original".to_string());
        let pkg = InstalledPackage {
            name: "test-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let diff = unified_diff("lib.rs", "original", "modified");
        let parsed = parse("test-pkg@1.0.0", &diff);
        let result = apply(&pkg, &parsed).expect("apply should succeed");
        assert_eq!(result.get("lib.rs").expect("lib.rs"), "modified");
    }

    #[test]
    fn apply_fails_on_mismatch() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "different content".to_string());
        let pkg = InstalledPackage {
            name: "test-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let diff = unified_diff("lib.rs", "original", "modified");
        let parsed = parse("test-pkg@1.0.0", &diff);
        let result = apply(&pkg, &parsed);
        assert!(result.is_err());
    }

    #[test]
    fn obsolete_detects_version_mismatch() {
        let mut patched = BTreeMap::new();
        patched.insert("pkg@1.0.0".to_string(), "patches/pkg@1.0.0.patch".to_string());
        let mut installed = BTreeMap::new();
        installed.insert("pkg".to_string(), "1.1.0".to_string());
        let warnings = check_obsolete(&patched, &installed);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("may not apply to 1.1.0"));
    }

    #[test]
    fn unused_detects_removed_dep() {
        let mut patched = BTreeMap::new();
        patched
            .insert("old-plugin@1.0.0".to_string(), "patches/old-plugin@1.0.0.patch".to_string());
        let deps = vec!["other-plugin".to_string()];
        let warnings = check_unused(&patched, &deps);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("unused patch"));
    }

    #[test]
    fn list_returns_entries() {
        let mut patched = BTreeMap::new();
        patched.insert("a@1.0.0".to_string(), "patches/a@1.0.0.patch".to_string());
        patched.insert("b@2.0.0".to_string(), "patches/b@2.0.0.patch".to_string());
        let entries = list(&patched);
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn error_display_coverage() {
        let e = Error::NotInstalled("pkg".to_string());
        assert!(format!("{e}").contains("not installed"));

        let e = Error::ApplyFailed("pkg".to_string());
        assert!(format!("{e}").contains("patch failed to apply"));

        let e = Error::ManifestModified;
        assert!(format!("{e}").contains("must not modify"));

        let e = Error::FileNotFound("x".to_string());
        assert!(format!("{e}").contains("not found"));

        let e = Error::ObsoleteVersion {
            package: "p".to_string(),
            patch_version: "1".to_string(),
            installed_version: "2".to_string(),
        };
        assert!(format!("{e}").contains("may not apply"));

        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "test");
        let e = Error::from(io_err);
        assert!(format!("{e}").contains("I/O error"));
    }

    #[test]
    fn remove_cleans_map() {
        let mut patched = BTreeMap::new();
        patched.insert("pkg@1.0.0".to_string(), "patches/pkg@1.0.0.patch".to_string());
        let tmp = tempfile::tempdir().expect("tempdir");
        let result = remove("pkg@1.0.0", &mut patched, tmp.path());
        assert!(result.is_ok());
        assert!(patched.is_empty());
    }

    #[test]
    fn install_allow_unused() {
        let mut patched = BTreeMap::new();
        patched.insert("old@1.0.0".to_string(), "patches/old@1.0.0.patch".to_string());
        let result = install_with_patches(&[], &patched, &BTreeMap::new(), &[], true);
        assert!(result.success);
        assert!(!result.warnings.is_empty());
    }

    #[test]
    fn install_disallow_unused() {
        let mut patched = BTreeMap::new();
        patched.insert("old@1.0.0".to_string(), "patches/old@1.0.0.patch".to_string());
        let result = install_with_patches(&[], &patched, &BTreeMap::new(), &[], false);
        assert!(!result.success);
    }

    #[test]
    fn start_creates_temp_files() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "fn main() {}".to_string());
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let session = start(&pkg, tmp.path()).expect("start should succeed");
        assert_eq!(session.package_id, "my-pkg@1.0.0");
        assert!(session.temp_dir.join("lib.rs").exists());
    }

    #[test]
    fn commit_creates_file() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "original".to_string());
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let temp_dir = tmp.path().join("edit");
        std::fs::create_dir_all(&temp_dir).expect("mkdir");
        std::fs::write(temp_dir.join("lib.rs"), "modified").expect("write");
        let patches = tmp.path().join("patches");
        let result = commit(&pkg, &temp_dir, &patches).expect("commit should succeed");
        assert!(result.file_path.contains("my-pkg@1.0.0.patch"));
        assert!(patches.join("my-pkg@1.0.0.patch").exists());
    }

    #[test]
    fn commit_rejects_manifest_change() {
        let mut contents = BTreeMap::new();
        contents.insert("aipm.toml".to_string(), "[package]".to_string());
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["aipm.toml".to_string()],
            contents,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let temp_dir = tmp.path().join("edit");
        std::fs::create_dir_all(&temp_dir).expect("mkdir");
        std::fs::write(temp_dir.join("aipm.toml"), "changed").expect("write");
        let patches = tmp.path().join("patches");
        let result = commit(&pkg, &temp_dir, &patches);
        assert!(result.is_err());
        let err = format!("{}", result.unwrap_err());
        assert!(err.contains("must not modify"));
    }

    #[test]
    fn install_applies_valid() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "original".to_string());
        let pkg = InstalledPackage {
            name: "code-review-skill".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let diff = unified_diff("lib.rs", "original", "patched");
        let mut patched_deps = BTreeMap::new();
        patched_deps.insert(
            "code-review-skill@1.0.0".to_string(),
            "patches/code-review-skill@1.0.0.patch".to_string(),
        );
        let mut pc = BTreeMap::new();
        pc.insert("code-review-skill@1.0.0".to_string(), diff);
        let deps = vec!["code-review-skill".to_string()];
        let result = install_with_patches(&[pkg], &patched_deps, &pc, &deps, false);
        assert!(result.success);
        assert_eq!(result.applied.len(), 1);
    }

    #[test]
    fn install_fails_on_bad() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "different".to_string());
        let pkg = InstalledPackage {
            name: "code-review-skill".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let diff = unified_diff("lib.rs", "original", "patched");
        let mut patched_deps = BTreeMap::new();
        patched_deps.insert(
            "code-review-skill@1.0.0".to_string(),
            "patches/code-review-skill@1.0.0.patch".to_string(),
        );
        let mut pc = BTreeMap::new();
        pc.insert("code-review-skill@1.0.0".to_string(), diff);
        let deps = vec!["code-review-skill".to_string()];
        let result = install_with_patches(&[pkg], &patched_deps, &pc, &deps, false);
        assert!(!result.success);
        assert!(result.error.as_deref().unwrap_or("").contains("patch failed to apply"));
    }

    #[test]
    fn parse_empty_content() {
        let parsed = parse("pkg@1.0.0", "");
        assert!(parsed.hunks.is_empty());
    }

    #[test]
    fn remove_nonexistent_file() {
        let mut patched = BTreeMap::new();
        patched.insert("pkg@1.0.0".to_string(), "patches/pkg@1.0.0.patch".to_string());
        let tmp = tempfile::tempdir().expect("tempdir");
        let result = remove("pkg@1.0.0", &mut patched, tmp.path());
        assert!(result.is_ok());
        assert!(patched.is_empty());
    }

    #[test]
    fn obsolete_no_mismatch() {
        let mut patched = BTreeMap::new();
        patched.insert("pkg@1.0.0".to_string(), "patches/pkg@1.0.0.patch".to_string());
        let mut installed = BTreeMap::new();
        installed.insert("pkg".to_string(), "1.0.0".to_string());
        let warnings = check_obsolete(&patched, &installed);
        assert!(warnings.is_empty());
    }

    #[test]
    fn unused_all_present() {
        let mut patched = BTreeMap::new();
        patched.insert("pkg@1.0.0".to_string(), "patches/pkg@1.0.0.patch".to_string());
        let deps = vec!["pkg".to_string()];
        let warnings = check_unused(&patched, &deps);
        assert!(warnings.is_empty());
    }

    #[test]
    fn is_manifest_path_checks() {
        assert!(is_manifest_path("aipm.toml"));
        assert!(is_manifest_path("sub/aipm.toml"));
        assert!(!is_manifest_path("lib.rs"));
        assert!(!is_manifest_path("aipm.toml.bak"));
    }

    #[test]
    fn diff_empty_original() {
        let diff = unified_diff("new.rs", "", "new content");
        assert!(diff.contains("@@ -0,0 +1,1 @@"));
        assert!(diff.contains("+new content"));
    }

    #[test]
    fn apply_new_file_hunk() {
        let pkg = InstalledPackage {
            name: "pkg".to_string(),
            version: "1.0.0".to_string(),
            files: Vec::new(),
            contents: BTreeMap::new(),
        };
        let diff = unified_diff("new.rs", "", "new content");
        let parsed = parse("pkg@1.0.0", &diff);
        let result = apply(&pkg, &parsed).expect("should apply");
        assert_eq!(result.get("new.rs").expect("new.rs"), "new content");
    }

    #[test]
    fn check_obsolete_no_at_sign() {
        let mut patched = BTreeMap::new();
        patched.insert("bad-id".to_string(), "patches/bad.patch".to_string());
        let warnings = check_obsolete(&patched, &BTreeMap::new());
        assert!(warnings.is_empty());
    }

    #[test]
    fn check_unused_no_at_sign() {
        let mut patched = BTreeMap::new();
        patched.insert("bad-id".to_string(), "patches/bad.patch".to_string());
        let warnings = check_unused(&patched, &[]);
        assert!(warnings.is_empty());
    }

    #[test]
    fn install_no_matching_package() {
        let mut patched = BTreeMap::new();
        patched.insert("missing@1.0.0".to_string(), "patches/missing@1.0.0.patch".to_string());
        let mut pc = BTreeMap::new();
        pc.insert("missing@1.0.0".to_string(), "--- a/f\n+++ b/f\n".to_string());
        let deps = vec!["missing".to_string()];
        let result = install_with_patches(&[], &patched, &pc, &deps, false);
        assert!(result.success);
        assert!(result.applied.is_empty());
    }

    #[test]
    fn commit_new_file_in_subdir() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "original".to_string());
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let temp_dir = tmp.path().join("edit");
        std::fs::create_dir_all(temp_dir.join("sub")).expect("mkdir sub");
        std::fs::write(temp_dir.join("lib.rs"), "original").expect("write lib");
        std::fs::write(temp_dir.join("sub/extra.rs"), "new code").expect("write extra");
        let patches = tmp.path().join("patches");
        let result = commit(&pkg, &temp_dir, &patches).expect("commit should succeed");
        assert!(result.file_path.contains("my-pkg@1.0.0.patch"));
        let patch = std::fs::read_to_string(patches.join("my-pkg@1.0.0.patch")).expect("read");
        assert!(patch.contains("extra.rs"));
    }

    #[test]
    fn commit_new_manifest_rejected() {
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: Vec::new(),
            contents: BTreeMap::new(),
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let temp_dir = tmp.path().join("edit");
        std::fs::create_dir_all(&temp_dir).expect("mkdir");
        std::fs::write(temp_dir.join("aipm.toml"), "bad").expect("write");
        let patches = tmp.path().join("patches");
        let result = commit(&pkg, &temp_dir, &patches);
        assert!(result.is_err());
        let err = format!("{}", result.unwrap_err());
        assert!(err.contains("must not modify"));
    }

    #[test]
    fn commit_nonexistent_temp_dir() {
        let mut contents = BTreeMap::new();
        contents.insert("lib.rs".to_string(), "original".to_string());
        let pkg = InstalledPackage {
            name: "my-pkg".to_string(),
            version: "1.0.0".to_string(),
            files: vec!["lib.rs".to_string()],
            contents,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let temp_dir = tmp.path().join("nonexistent");
        let patches = tmp.path().join("patches");
        let result = commit(&pkg, &temp_dir, &patches).expect("commit should succeed");
        assert!(result.file_path.contains("my-pkg@1.0.0.patch"));
    }

    #[test]
    fn diff_empty_edited() {
        let diff = unified_diff("old.rs", "some content\n", "");
        assert!(diff.contains("@@ -1,1 +0,0 @@"));
        assert!(diff.contains("-some content"));
    }

    #[test]
    fn apply_old_lines_missing_file() {
        let pkg = InstalledPackage {
            name: "pkg".to_string(),
            version: "1.0.0".to_string(),
            files: Vec::new(),
            contents: BTreeMap::new(),
        };
        let hunk = DiffHunk {
            path: "missing.rs".to_string(),
            diff: "--- a/missing.rs\n+++ b/missing.rs\n-old line\n+new line\n".to_string(),
        };
        let patch = File { package_id: "pkg@1.0.0".to_string(), hunks: vec![hunk] };
        let result = apply(&pkg, &patch);
        assert!(result.is_err());
    }

    #[test]
    fn parse_multi_file_patch() {
        let content =
            "--- a/file1.rs\n+++ b/file1.rs\n-old\n+new\n--- a/file2.rs\n+++ b/file2.rs\n-a\n+b\n";
        let parsed = parse("pkg@1.0.0", content);
        assert_eq!(parsed.hunks.len(), 2);
        assert_eq!(parsed.hunks[0].path, "file1.rs");
        assert_eq!(parsed.hunks[1].path, "file2.rs");
    }

    #[test]
    fn install_pkg_id_without_at() {
        let mut patched = BTreeMap::new();
        patched.insert("nover".to_string(), "patches/nover.patch".to_string());
        let mut pc = BTreeMap::new();
        pc.insert("nover".to_string(), "--- a/f.rs\n+++ b/f.rs\n+new\n".to_string());
        let deps = vec!["nover".to_string()];
        let result = install_with_patches(&[], &patched, &pc, &deps, false);
        assert!(result.success);
        assert!(result.applied.is_empty());
    }
}
