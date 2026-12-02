//! Dependency patching — create, apply, and manage patches for installed plugins.
//!
//! Inspired by pnpm's built-in patch workflow: `aipm patch <dep>` creates an
//! editable copy, `aipm patch-commit <dir>` captures a unified diff, and
//! `aipm install` applies saved patches automatically.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Errors returned by patching operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An I/O error during file operations.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// The patch modifies the package manifest, which is not allowed.
    #[error("patches must not modify package manifests")]
    ManifestModified,

    /// A patch file could not be applied cleanly.
    #[error("patch failed to apply for {0}")]
    ApplyFailed(String),

    /// The named dependency is not installed.
    #[error("dependency {0} is not installed")]
    NotInstalled(String),

    /// The named patch does not exist.
    #[error("no patch found for {0}")]
    NoPatch(String),
}

/// Result alias for patching operations.
pub type Result<T> = std::result::Result<T, Error>;

/// Per-file diff tracking: (original content, edited content).
type FileDiffMap<'a> = BTreeMap<PathBuf, (Option<&'a [u8]>, Option<Vec<u8>>)>;

/// Represents a patched dependency entry in the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The dependency identifier (e.g. `code-review-skill@1.0.0`).
    pub dep_id: String,
    /// Relative path to the `.patch` file.
    pub patch_path: PathBuf,
}

/// An installed package available for patching.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    /// Package name.
    pub name: String,
    /// Package version.
    pub version: String,
    /// Files in the package: relative path → content.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
}

/// Outcome of starting a patch session.
#[derive(Debug)]
pub struct Session {
    /// Path to the temporary directory with editable package contents.
    pub temp_dir: PathBuf,
    /// The dependency identifier for this patch.
    pub dep_id: String,
}

/// A warning emitted during install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// A patch targets a version that is no longer installed.
    Obsolete {
        /// The dep identifier the patch was written for.
        patch_dep_id: String,
        /// The currently installed version.
        installed_version: String,
    },
    /// A patch file exists but no matching dependency is declared.
    Unused {
        /// The dep identifier from the `patched_dependencies` table.
        dep_id: String,
    },
}

/// Start a patch session by copying the installed package to a temp directory.
///
/// Returns the [`Session`] with the temp directory path and dep identifier.
pub fn start(temp_root: &Path, installed: &InstalledPackage) -> Result<Session> {
    let dep_id = format!("{}@{}", installed.name, installed.version);
    let temp_dir = temp_root.join(&dep_id);
    std::fs::create_dir_all(&temp_dir)?;

    for (rel_path, content) in &installed.files {
        let dest = temp_dir.join(rel_path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = std::fs::File::create(&dest)?;
        f.write_all(content)?;
    }

    Ok(Session { temp_dir, dep_id })
}

/// Commit a patch by diffing the temp directory against the original package.
///
/// Returns the unified diff as a byte vector. Fails if the diff modifies `aipm.toml`.
pub fn commit(temp_dir: &Path, original: &InstalledPackage) -> Result<Vec<u8>> {
    let mut diff = Vec::new();
    let dep_id = format!("{}@{}", original.name, original.version);

    let mut all_paths: FileDiffMap<'_> = BTreeMap::new();

    for (path, content) in &original.files {
        all_paths.entry(path.clone()).or_insert((None, None)).0 = Some(content.as_slice());
    }

    visit_dir(temp_dir, temp_dir, &mut all_paths)?;

    for (path, (orig, edited)) in &all_paths {
        let path_str = path.to_string_lossy();

        if path_str == "aipm.toml" {
            let changed = match (orig, edited) {
                (Some(o), Some(e)) => *o != e.as_slice(),
                (None, Some(_)) | (Some(_), None) => true,
                (None, None) => false,
            };
            if changed {
                return Err(Error::ManifestModified);
            }
        }

        let orig_content = orig.map_or("", |b| std::str::from_utf8(b).unwrap_or(""));
        let edit_content = edited.as_ref().map_or("", |b| std::str::from_utf8(b).unwrap_or(""));

        if orig_content != edit_content {
            let _ = writeln!(diff, "--- a/{path_str}");
            let _ = writeln!(diff, "+++ b/{path_str}");

            for line in orig_content.lines() {
                let _ = writeln!(diff, "-{line}");
            }
            for line in edit_content.lines() {
                let _ = writeln!(diff, "+{line}");
            }
        }
    }

    if diff.is_empty() {
        let _ = writeln!(diff, "# empty patch for {dep_id}");
    }

    Ok(diff)
}

/// Recursively visit a directory and collect file contents keyed by relative path.
fn visit_dir(base: &Path, dir: &Path, out: &mut FileDiffMap<'_>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_dir() {
            visit_dir(base, &entry.path(), out)?;
        } else if ft.is_file() {
            let rel =
                entry.path().strip_prefix(base).map_or_else(|_| entry.path(), Path::to_path_buf);
            let content = std::fs::read(entry.path())?;
            out.entry(rel).or_insert((None, None)).1 = Some(content);
        }
    }
    Ok(())
}

/// Apply a patch (as bytes) to an installed package's files.
///
/// Returns the patched file map. Fails if the patch cannot be applied cleanly.
pub fn apply(
    original: &BTreeMap<PathBuf, Vec<u8>>,
    patch_content: &[u8],
    dep_id: &str,
) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let patch_str =
        std::str::from_utf8(patch_content).map_err(|_| Error::ApplyFailed(dep_id.to_string()))?;

    let mut result = original.clone();
    let mut current_file: Option<PathBuf> = None;
    let mut added_lines: Vec<String> = Vec::new();

    for line in patch_str.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            if let Some(ref file_path) = current_file {
                flush_lines(&mut result, file_path, &added_lines);
            }
            current_file = Some(PathBuf::from(path));
            added_lines.clear();
        } else if line.starts_with("--- a/") || line.starts_with('#') {
            // Skip "from" header and comment lines.
        } else if let Some(added) = line.strip_prefix('+') {
            added_lines.push(added.to_string());
        } else if let Some(removed) = line.strip_prefix('-') {
            if let Some(ref file_path) = current_file {
                let orig_content =
                    original.get(file_path).map(|b| String::from_utf8_lossy(b).to_string());
                if let Some(ref content) = orig_content {
                    if !content.lines().any(|l| l == removed) {
                        return Err(Error::ApplyFailed(dep_id.to_string()));
                    }
                }
            }
        }
    }

    if let Some(ref file_path) = current_file {
        flush_lines(&mut result, file_path, &added_lines);
    }

    Ok(result)
}

/// Write accumulated added lines into the result map for a file.
fn flush_lines(result: &mut BTreeMap<PathBuf, Vec<u8>>, file_path: &Path, added_lines: &[String]) {
    let content = added_lines.join("\n");
    let mut bytes = content.into_bytes();
    if !added_lines.is_empty() {
        bytes.push(b'\n');
    }
    result.insert(file_path.to_path_buf(), bytes);
}

/// Remove a patch entry: returns the updated `patched_dependencies` map.
pub fn remove(
    patched_deps: &BTreeMap<String, String>,
    dep_id: &str,
) -> Result<BTreeMap<String, String>> {
    if !patched_deps.contains_key(dep_id) {
        return Err(Error::NoPatch(dep_id.to_string()));
    }
    let mut result = patched_deps.clone();
    result.remove(dep_id);
    Ok(result)
}

/// List all active patches.
pub fn list(patched_deps: &BTreeMap<String, String>) -> Vec<Entry> {
    patched_deps
        .iter()
        .map(|(dep_id, path)| Entry { dep_id: dep_id.clone(), patch_path: PathBuf::from(path) })
        .collect()
}

/// Check for warnings about patches during install.
///
/// Returns warnings for obsolete patches (version mismatch) and unused patches
/// (dependency no longer declared).
pub fn check_warnings(
    patched_deps: &BTreeMap<String, String>,
    installed: &BTreeMap<String, String>,
    _allow_unused: bool,
) -> Vec<Warning> {
    let mut warnings = Vec::new();

    for dep_id in patched_deps.keys() {
        if let Some((name, patch_ver)) = dep_id.rsplit_once('@') {
            if let Some(installed_ver) = installed.get(name) {
                if installed_ver != patch_ver {
                    warnings.push(Warning::Obsolete {
                        patch_dep_id: dep_id.clone(),
                        installed_version: installed_ver.clone(),
                    });
                }
            } else {
                warnings.push(Warning::Unused { dep_id: dep_id.clone() });
            }
        }
    }

    warnings
}
