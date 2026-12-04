//! Manifest editing using `toml_edit` for comment and formatting preservation.
//!
//! When `aipm install <pkg>` adds a new dependency, the manifest file must be
//! updated without losing existing comments, whitespace, or ordering.

use std::path::Path;

use super::error::Error;
use crate::fs::Fs;

/// Add a dependency to `aipm.toml`, preserving comments and formatting.
///
/// If the `[dependencies]` table does not exist, it is created.
/// If the dependency already exists, its version requirement is updated.
///
/// # Arguments
///
/// * `manifest_path` - Path to the `aipm.toml` file.
/// * `name` - The package name to add.
/// * `version_req` - The version requirement string (e.g. `"^1.0"`).
///
/// # Errors
///
/// Returns [`Error::Io`] if the file cannot be read or written.
/// Returns [`Error::Manifest`] if the TOML is invalid.
pub fn add_dependency(
    fs: &dyn Fs,
    manifest_path: &Path,
    name: &str,
    version_req: &str,
) -> Result<(), Error> {
    let content = fs.read_to_string(manifest_path)?;
    let mut doc = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| Error::Manifest { reason: e.to_string() })?;

    // Ensure [dependencies] table exists and get a mutable reference to it.
    if doc.get("dependencies").is_none() {
        doc.insert("dependencies", toml_edit::Item::Table(toml_edit::Table::new()));
    }

    let deps = doc.get_mut("dependencies").and_then(|d| d.as_table_mut()).ok_or_else(|| {
        Error::Manifest { reason: "could not access [dependencies] table".to_string() }
    })?;

    // Set the dependency.
    deps.insert(name, toml_edit::value(version_req));

    fs.write_file(manifest_path, doc.to_string().as_bytes())?;
    Ok(())
}

/// Remove a dependency from `aipm.toml`, preserving comments and formatting.
///
/// No-op if the dependency does not exist.
///
/// # Errors
///
/// Returns [`Error::Io`] if the file cannot be read or written.
/// Returns [`Error::Manifest`] if the TOML is invalid.
pub fn remove_dependency(fs: &dyn Fs, manifest_path: &Path, name: &str) -> Result<(), Error> {
    let content = fs.read_to_string(manifest_path)?;
    let mut doc = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| Error::Manifest { reason: e.to_string() })?;

    if let Some(deps) = doc.get_mut("dependencies").and_then(|d| d.as_table_mut()) {
        deps.remove(name);
    }

    fs.write_file(manifest_path, doc.to_string().as_bytes())?;
    Ok(())
}

/// Parse a `name@version` string into `(name, version_req)`.
///
/// If no `@version` suffix is present, defaults to `"*"`.
/// Scoped packages (`@scope/name@version`) are handled correctly.
/// Bare semver versions are normalized to caret ranges via [`normalize_version_req`].
pub fn parse_package_spec(spec: &str) -> (String, String) {
    // Handle scoped packages: @scope/name or @scope/name@version
    if spec.starts_with('@') {
        if let Some(slash_pos) = spec.find('/') {
            let after_slash = &spec[slash_pos + 1..];
            if let Some(at_pos) = after_slash.find('@') {
                let name = &spec[..slash_pos + 1 + at_pos];
                let version = &spec[slash_pos + 1 + at_pos + 1..];
                return (name.to_string(), normalize_version_req(version));
            }
        }
        return (spec.to_string(), "*".to_string());
    }
    match spec.split_once('@') {
        Some((name, version)) => (name.to_string(), normalize_version_req(version)),
        None => (spec.to_string(), "*".to_string()),
    }
}

/// Normalize a version string into a version requirement.
///
/// Bare semver versions (e.g. `"1.2.3"`) become caret ranges (`"^1.2.3"`).
/// Inputs with an operator (`^`, `~`, `=`, `>`, `<`, `*`) pass through.
fn normalize_version_req(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return trimmed.to_string();
    }
    if trimmed.starts_with('^')
        || trimmed.starts_with('~')
        || trimmed.starts_with('=')
        || trimmed.starts_with('>')
        || trimmed.starts_with('<')
    {
        return trimmed.to_string();
    }
    format!("^{trimmed}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: &crate::fs::Real = &crate::fs::Real;

    const SAMPLE_MANIFEST: &str = r#"# My project
[package]
name = "my-project"
version = "0.1.0"

# Existing deps
[dependencies]
existing-pkg = "^1.0"
"#;

    #[test]
    fn add_dependency_to_existing_table() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, SAMPLE_MANIFEST).expect("write");

        let result = add_dependency(FS, &manifest, "new-pkg", "^2.0");
        assert!(result.is_ok(), "add_dependency failed: {result:?}");

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(content.contains("new-pkg"));
        assert!(content.contains("^2.0"));
        // Preserves existing entries.
        assert!(content.contains("existing-pkg"));
        // Preserves comments.
        assert!(content.contains("# My project"));
        assert!(content.contains("# Existing deps"));
    }

    #[test]
    fn add_dependency_creates_table_if_missing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, "[package]\nname = \"test\"\n").expect("write");

        let result = add_dependency(FS, &manifest, "new-pkg", "^1.0");
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(content.contains("[dependencies]"));
        assert!(content.contains("new-pkg"));
    }

    #[test]
    fn add_dependency_updates_existing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, SAMPLE_MANIFEST).expect("write");

        let result = add_dependency(FS, &manifest, "existing-pkg", "^2.0");
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(content.contains("^2.0"));
        assert!(!content.contains("^1.0"));
    }

    #[test]
    fn remove_dependency_removes_entry() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, SAMPLE_MANIFEST).expect("write");

        let result = remove_dependency(FS, &manifest, "existing-pkg");
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(!content.contains("existing-pkg"));
        // Preserves other content.
        assert!(content.contains("# My project"));
    }

    #[test]
    fn remove_nonexistent_is_noop() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, SAMPLE_MANIFEST).expect("write");

        let result = remove_dependency(FS, &manifest, "nonexistent");
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(content.contains("existing-pkg"));
    }

    #[test]
    fn parse_package_spec_with_version() {
        let (name, version) = parse_package_spec("my-pkg@^1.0");
        assert_eq!(name, "my-pkg");
        assert_eq!(version, "^1.0");
    }

    #[test]
    fn parse_package_spec_bare_version_gets_caret() {
        let (name, version) = parse_package_spec("my-pkg@1.2.3");
        assert_eq!(name, "my-pkg");
        assert_eq!(version, "^1.2.3");
    }

    #[test]
    fn parse_package_spec_without_version() {
        let (name, version) = parse_package_spec("my-pkg");
        assert_eq!(name, "my-pkg");
        assert_eq!(version, "*");
    }

    #[test]
    fn parse_package_spec_exact_version() {
        let (name, version) = parse_package_spec("my-pkg@=1.2.3");
        assert_eq!(name, "my-pkg");
        assert_eq!(version, "=1.2.3");
    }

    #[test]
    fn parse_package_spec_scoped_without_version() {
        let (name, version) = parse_package_spec("@myorg/custom-linter");
        assert_eq!(name, "@myorg/custom-linter");
        assert_eq!(version, "*");
    }

    #[test]
    fn parse_package_spec_scoped_with_version() {
        let (name, version) = parse_package_spec("@myorg/custom-linter@^1.0");
        assert_eq!(name, "@myorg/custom-linter");
        assert_eq!(version, "^1.0");
    }

    #[test]
    fn parse_package_spec_scoped_bare_version() {
        let (name, version) = parse_package_spec("@myorg/tool@2.0.0");
        assert_eq!(name, "@myorg/tool");
        assert_eq!(version, "^2.0.0");
    }

    #[test]
    fn add_dependency_fails_when_dependencies_is_scalar() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, "dependencies = \"not-a-table\"\n").expect("write");

        let result = add_dependency(FS, &manifest, "new-pkg", "^1.0");
        assert!(result.is_err());
        let err = format!("{result:?}");
        assert!(err.contains("dependencies"));
    }

    #[test]
    fn remove_dependency_no_deps_table_is_noop() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let manifest = tmp.path().join("aipm.toml");
        std::fs::write(&manifest, "[package]\nname = \"test\"\nversion = \"0.1.0\"\n")
            .expect("write");

        let result = remove_dependency(FS, &manifest, "nonexistent-pkg");
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&manifest).expect("read");
        assert!(!content.contains("[dependencies]"));
    }

    #[test]
    fn normalize_version_req_bare() {
        assert_eq!(normalize_version_req("1.0.0"), "^1.0.0");
    }

    #[test]
    fn normalize_version_req_caret() {
        assert_eq!(normalize_version_req("^1.0"), "^1.0");
    }

    #[test]
    fn normalize_version_req_tilde() {
        assert_eq!(normalize_version_req("~1.0"), "~1.0");
    }

    #[test]
    fn normalize_version_req_star() {
        assert_eq!(normalize_version_req("*"), "*");
    }

    #[test]
    fn normalize_version_req_empty() {
        assert_eq!(normalize_version_req(""), "");
    }

    #[test]
    fn parse_package_spec_scoped_no_slash() {
        let (name, version) = parse_package_spec("@noslash");
        assert_eq!(name, "@noslash");
        assert_eq!(version, "*");
    }

    #[test]
    fn normalize_version_req_greater_than() {
        assert_eq!(normalize_version_req(">1.0"), ">1.0");
    }

    #[test]
    fn normalize_version_req_less_than() {
        assert_eq!(normalize_version_req("<2.0"), "<2.0");
    }
}
