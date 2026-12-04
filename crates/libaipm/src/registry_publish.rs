//! Package publishing to the aipm registry.
//!
//! Handles authentication, validation, packing, and upload of plugin
//! packages to the registry. Published versions are immutable — once
//! published, a version cannot be overwritten.

use std::collections::BTreeMap;
use std::path::Path;

use crate::manifest;
use crate::pack;
use crate::registry::error::Error;

/// Authentication token for registry operations.
#[derive(Debug, Clone)]
pub struct AuthToken(String);

impl AuthToken {
    /// Create a new auth token.
    pub fn new(token: &str) -> Self {
        Self(token.to_string())
    }

    /// Get the token value.
    pub fn value(&self) -> &str {
        &self.0
    }
}

/// A mock registry for testing publish operations.
#[derive(Debug, Default)]
pub struct MockRegistry {
    /// Published packages: (name, version) -> archive bytes.
    packages: BTreeMap<(String, String), Vec<u8>>,
}

impl MockRegistry {
    /// Create a new empty mock registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Check if a version exists in the registry.
    pub fn version_exists(&self, name: &str, version: &str) -> bool {
        self.packages.contains_key(&(name.to_string(), version.to_string()))
    }

    /// Add a pre-existing version to the mock registry.
    pub fn add_version(&mut self, name: &str, version: &str) {
        self.packages.insert((name.to_string(), version.to_string()), Vec::new());
    }

    /// Upload a package version to the mock registry.
    ///
    /// # Errors
    ///
    /// Returns `Error::VersionAlreadyExists` if the version is already published.
    pub fn upload(&mut self, name: &str, version: &str, archive: Vec<u8>) -> Result<(), Error> {
        let key = (name.to_string(), version.to_string());
        if self.packages.contains_key(&key) {
            return Err(Error::VersionAlreadyExists {
                name: name.to_string(),
                version: version.to_string(),
            });
        }
        self.packages.insert(key, archive);
        Ok(())
    }

    /// Check if a package/version is published.
    pub fn contains(&self, name: &str, version: &str) -> bool {
        self.packages.contains_key(&(name.to_string(), version.to_string()))
    }
}

/// Opts for the publish operation.
#[derive(Debug, Default)]
pub struct Opts {
    /// If true, validate and pack without uploading.
    pub dry_run: bool,
    /// Workspace dependency versions for normalizing references.
    pub workspace_versions: BTreeMap<String, String>,
    /// Catalog definitions for normalizing references.
    pub catalog: BTreeMap<String, String>,
}

/// Result of a publish operation.
#[derive(Debug)]
pub struct Outcome {
    /// Package name.
    pub name: String,
    /// Published version.
    pub version: String,
    /// Whether the publish was a dry run.
    pub dry_run: bool,
    /// Whether the package was uploaded.
    pub uploaded: bool,
    /// Package scope (if any).
    pub scope: Option<String>,
}

/// Extract the scope from a scoped package name (e.g. `@myorg/my-plugin` → `@myorg`).
fn extract_scope(name: &str) -> Option<String> {
    if name.starts_with('@') {
        name.find('/').and_then(|idx| name.get(..idx).map(String::from))
    } else {
        None
    }
}

/// Publish a package to the registry.
///
/// # Errors
///
/// Returns `Error` on authentication failure, validation errors, duplicate
/// versions, or I/O failures.
pub fn publish(
    plugin_dir: &Path,
    auth: Option<&AuthToken>,
    registry: &mut MockRegistry,
    options: &Opts,
) -> Result<Outcome, Error> {
    // Check authentication.
    if auth.is_none() {
        return Err(Error::NotAuthenticated);
    }

    // Read and parse the manifest.
    let manifest_path = plugin_dir.join("aipm.toml");
    let manifest_toml = std::fs::read_to_string(&manifest_path)
        .map_err(|e| Error::Io { reason: format!("read manifest: {e}") })?;

    let parsed = manifest::parse(&manifest_toml)
        .map_err(|e| Error::Io { reason: format!("parse manifest: {e}") })?;

    let pkg = parsed
        .package
        .as_ref()
        .ok_or_else(|| Error::Io { reason: "manifest has no [package] section".to_string() })?;

    let name = pkg.name.clone();
    let version = pkg.version.clone();
    let scope = extract_scope(&name);

    // Validate components exist.
    pack::validate_components(plugin_dir, &parsed)?;

    // Check for existing version.
    if registry.version_exists(&name, &version) {
        return Err(Error::VersionAlreadyExists { name, version });
    }

    // Pack the archive.
    let pack_opts = pack::Opts {
        dry_run: false,
        output_dir: None,
        workspace_versions: options.workspace_versions.clone(),
        catalog: options.catalog.clone(),
    };

    let _normalized = pack::normalize_manifest(
        &manifest_toml,
        &pack_opts.workspace_versions,
        &pack_opts.catalog,
    )?;

    // Collect and create archive in memory (without writing to disk for publish).
    let _manifest_for_files = manifest::parse(&manifest_toml)
        .map_err(|e| Error::Io { reason: format!("parse manifest: {e}") })?;

    // Use pack to create the archive.
    let pack_result = pack::pack(plugin_dir, &pack_opts)?;

    if options.dry_run {
        return Ok(Outcome { name, version, dry_run: true, uploaded: false, scope });
    }

    // Read the archive and upload.
    let archive_bytes = std::fs::read(&pack_result.archive_path)
        .map_err(|e| Error::Io { reason: format!("read archive: {e}") })?;

    // Clean up the archive file.
    let _ = std::fs::remove_file(&pack_result.archive_path);

    registry.upload(&name, &version, archive_bytes)?;

    Ok(Outcome { name, version, dry_run: false, uploaded: true, scope })
}

/// Attempt to overwrite a published version (always fails).
///
/// # Errors
///
/// Always returns `Error::ImmutableVersion`.
pub fn overwrite(_registry: &MockRegistry, name: &str, version: &str) -> Result<(), Error> {
    Err(Error::ImmutableVersion { name: name.to_string(), version: version.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_token_stores_value() {
        let token = AuthToken::new("test-token-123");
        assert_eq!(token.value(), "test-token-123");
    }

    #[test]
    fn mock_registry_starts_empty() {
        let reg = MockRegistry::new();
        assert!(!reg.version_exists("pkg", "1.0.0"));
    }

    #[test]
    fn mock_registry_add_and_check() {
        let mut reg = MockRegistry::new();
        reg.add_version("pkg", "1.0.0");
        assert!(reg.version_exists("pkg", "1.0.0"));
        assert!(!reg.version_exists("pkg", "2.0.0"));
    }

    #[test]
    fn mock_registry_upload_new_version() {
        let mut reg = MockRegistry::new();
        let result = reg.upload("pkg", "1.0.0", vec![1, 2, 3]);
        assert!(result.is_ok());
        assert!(reg.contains("pkg", "1.0.0"));
    }

    #[test]
    fn mock_registry_upload_duplicate_fails() {
        let mut reg = MockRegistry::new();
        reg.add_version("pkg", "1.0.0");
        let result = reg.upload("pkg", "1.0.0", vec![1, 2, 3]);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("already exists"), "got: {err}");
    }

    #[test]
    fn extract_scope_scoped_name() {
        assert_eq!(extract_scope("@myorg/my-plugin"), Some("@myorg".to_string()));
    }

    #[test]
    fn extract_scope_unscoped_name() {
        assert_eq!(extract_scope("my-plugin"), None);
    }

    #[test]
    fn overwrite_always_fails() {
        let reg = MockRegistry::new();
        let result = overwrite(&reg, "pkg", "1.0.0");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("immutable"), "got: {err}");
    }

    #[test]
    fn publish_without_auth_fails() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        let opts = Opts::default();
        let result = publish(dir.path(), None, &mut reg, &opts);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("not authenticated"), "got: {err}");
    }

    #[test]
    fn publish_new_version_succeeds() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        let auth = AuthToken::new("token");
        let opts = Opts::default();
        let result = publish(dir.path(), Some(&auth), &mut reg, &opts);
        assert!(result.is_ok());
        let pr = result.unwrap();
        assert_eq!(pr.name, "my-plugin");
        assert_eq!(pr.version, "0.1.0");
        assert!(pr.uploaded);
        assert!(!pr.dry_run);
        assert!(reg.contains("my-plugin", "0.1.0"));
    }

    #[test]
    fn publish_dry_run_does_not_upload() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        let auth = AuthToken::new("token");
        let opts = Opts { dry_run: true, ..Default::default() };
        let result = publish(dir.path(), Some(&auth), &mut reg, &opts);
        assert!(result.is_ok());
        let pr = result.unwrap();
        assert!(pr.dry_run);
        assert!(!pr.uploaded);
        assert!(!reg.contains("my-plugin", "0.1.0"));
    }

    #[test]
    fn publish_existing_version_fails() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        reg.add_version("my-plugin", "0.1.0");
        let auth = AuthToken::new("token");
        let opts = Opts::default();
        let result = publish(dir.path(), Some(&auth), &mut reg, &opts);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("already exists"), "got: {err}");
    }

    #[test]
    fn publish_scoped_package() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"@myorg/my-plugin\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        let auth = AuthToken::new("token");
        let opts = Opts::default();
        let result = publish(dir.path(), Some(&auth), &mut reg, &opts);
        assert!(result.is_ok());
        let pr = result.unwrap();
        assert_eq!(pr.scope, Some("@myorg".to_string()));
    }

    #[test]
    fn publish_missing_component_fails() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("aipm.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n\n\
             [components]\nskills = [\"skills/review/SKILL.md\"]\n",
        )
        .unwrap();

        let mut reg = MockRegistry::new();
        let auth = AuthToken::new("token");
        let opts = Opts::default();
        let result = publish(dir.path(), Some(&auth), &mut reg, &opts);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("component not found"), "got: {err}");
    }
}
