//! Package initialization and scaffolding for `aipm pack init`.
//!
//! Creates a new plugin directory with an `aipm.toml` manifest and
//! conventional directory layout based on the plugin type.

use std::path::Path;

use crate::fs::Fs;
use crate::manifest::error::Error as ManifestError;
use crate::manifest::types::PluginType;
use crate::paths;

/// Options for initializing a new plugin package.
pub struct Options<'a> {
    /// Target directory to initialize in.
    pub dir: &'a Path,
    /// Package name (defaults to directory name).
    pub name: Option<&'a str>,
    /// Plugin type (defaults to composite).
    pub plugin_type: Option<PluginType>,
}

/// Errors specific to the init command.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The directory already has an aipm.toml.
    #[error("already initialized: aipm.toml already exists in {}", .0.display())]
    AlreadyInitialized(std::path::PathBuf),

    /// Invalid package name.
    #[error("invalid package name: {name} — {reason}")]
    InvalidName {
        /// The invalid name.
        name: String,
        /// Why it's invalid.
        reason: String,
    },

    /// Could not determine directory name.
    #[error("cannot determine package name from directory path")]
    NoDirectoryName,

    /// Manifest validation error.
    #[error(transparent)]
    Manifest(#[from] ManifestError),

    /// I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Initialize a new plugin package in the given directory.
///
/// # Errors
///
/// Returns `Error` if the directory already contains an `aipm.toml`,
/// the package name is invalid, or I/O operations fail.
pub fn init(opts: &Options<'_>, fs: &dyn Fs) -> Result<(), Error> {
    let dir = opts.dir;

    // Check for existing manifest
    let manifest_path = dir.join(paths::AIPM_TOML);
    if fs.exists(&manifest_path) {
        return Err(Error::AlreadyInitialized(dir.to_path_buf()));
    }

    // Determine package name
    let name = match opts.name {
        Some(n) => n.to_string(),
        None => dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(String::from)
            .ok_or(Error::NoDirectoryName)?,
    };

    // Validate name
    if !crate::manifest::validate::is_valid_name(
        &name,
        crate::manifest::validate::ValidationMode::Strict,
    ) {
        return Err(Error::InvalidName {
            name,
            reason: "must be lowercase alphanumeric with hyphens, optionally scoped with @org/name"
                .to_string(),
        });
    }

    let plugin_type = opts.plugin_type.unwrap_or(PluginType::Composite);

    // Create directory structure
    fs.create_dir_all(dir)?;
    create_directory_layout(dir, plugin_type, fs)?;

    // Generate aipm.toml
    let toml_content = generate_manifest(&name, plugin_type);
    fs.write_file(&manifest_path, toml_content.as_bytes())?;

    Ok(())
}

/// Result of initializing all plugins in a marketplace directory.
#[derive(Debug)]
pub struct MarketplaceInitResult {
    /// Plugins that were successfully initialized.
    pub initialized: Vec<std::path::PathBuf>,
    /// Plugins that were skipped because they already have an `aipm.toml`.
    pub skipped: Vec<std::path::PathBuf>,
    /// Plugins that failed to initialize, with error messages.
    pub failed: Vec<(std::path::PathBuf, String)>,
}

/// Initialize every plugin subdirectory in a marketplace directory.
///
/// Scans `marketplace_dir` for immediate child directories, skipping hidden
/// directories and files. For each child directory, runs [`init`] with the
/// given `plugin_type` (defaulting to composite). Directories that already
/// contain an `aipm.toml` are silently skipped.
///
/// # Errors
///
/// Returns `Error::Io` if the marketplace directory cannot be read.
pub fn marketplace(
    marketplace_dir: &Path,
    plugin_type: Option<PluginType>,
    fs: &dyn Fs,
) -> Result<MarketplaceInitResult, Error> {
    let entries = fs.read_dir(marketplace_dir)?;

    let mut result =
        MarketplaceInitResult { initialized: Vec::new(), skipped: Vec::new(), failed: Vec::new() };

    for entry in entries {
        if !entry.is_dir {
            continue;
        }
        // Skip hidden directories (e.g. `.claude-plugin`)
        if entry.name.starts_with('.') {
            continue;
        }

        let plugin_dir = marketplace_dir.join(&entry.name);
        let manifest_path = plugin_dir.join(paths::AIPM_TOML);

        if fs.exists(&manifest_path) {
            result.skipped.push(plugin_dir);
            continue;
        }

        let opts = Options { dir: &plugin_dir, name: None, plugin_type };
        match init(&opts, fs) {
            Ok(()) => result.initialized.push(plugin_dir),
            Err(e) => result.failed.push((plugin_dir, e.to_string())),
        }
    }

    Ok(result)
}

/// Create the conventional directory layout for a plugin type.
fn create_directory_layout(
    dir: &Path,
    plugin_type: PluginType,
    fs: &dyn Fs,
) -> Result<(), std::io::Error> {
    match plugin_type {
        PluginType::Skill => {
            fs.create_dir_all(&dir.join("skills"))?;
            create_gitkeep(&dir.join("skills"), fs)?;
            create_skill_template(dir, fs)?;
        },
        PluginType::Agent => {
            fs.create_dir_all(&dir.join("agents"))?;
            create_gitkeep(&dir.join("agents"), fs)?;
        },
        PluginType::Mcp => {
            fs.create_dir_all(&dir.join("mcp"))?;
            create_gitkeep(&dir.join("mcp"), fs)?;
        },
        PluginType::Hook => {
            fs.create_dir_all(&dir.join("hooks"))?;
            create_gitkeep(&dir.join("hooks"), fs)?;
        },
        PluginType::Lsp => {
            // LSP plugins just need the .lsp.json config (generated separately)
        },
        PluginType::Composite => {
            fs.create_dir_all(&dir.join("skills"))?;
            fs.create_dir_all(&dir.join("agents"))?;
            fs.create_dir_all(&dir.join("hooks"))?;
            create_gitkeep(&dir.join("skills"), fs)?;
            create_gitkeep(&dir.join("agents"), fs)?;
            create_gitkeep(&dir.join("hooks"), fs)?;
        },
    }
    Ok(())
}

fn create_gitkeep(dir: &Path, fs: &dyn Fs) -> Result<(), std::io::Error> {
    fs.write_file(&dir.join(".gitkeep"), b"")
}

fn create_skill_template(dir: &Path, fs: &dyn Fs) -> Result<(), std::io::Error> {
    let skill_dir = dir.join("skills").join("default");
    fs.create_dir_all(&skill_dir)?;
    fs.write_file(
        &skill_dir.join("SKILL.md"),
        b"---\n\
        name: default-skill\n\
        description: A starter skill template\n\
        ---\n\n\
        # Default Skill\n\n\
        Describe what this skill does and when Claude should invoke it.\n",
    )
}

/// Generate the `aipm.toml` manifest content.
fn generate_manifest(name: &str, plugin_type: PluginType) -> String {
    let type_str = match plugin_type {
        PluginType::Skill => "skill",
        PluginType::Agent => "agent",
        PluginType::Mcp => "mcp",
        PluginType::Hook => "hook",
        PluginType::Lsp => "lsp",
        PluginType::Composite => "composite",
    };

    crate::manifest::builder::build_plugin_manifest(
        &crate::manifest::builder::PluginManifestOpts {
            name,
            version: "0.1.0",
            plugin_type: Some(type_str),
            description: None,
            engines: None,
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::Real;

    /// Creates a fresh temporary directory named `aipm-test-init-{name}`.
    ///
    /// If the directory already exists from a previous test run it is removed
    /// first, exercising the cleanup-before-recreate branch.
    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let tmp = std::env::temp_dir().join(format!("aipm-test-init-{name}"));
        if tmp.exists() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
        std::fs::create_dir_all(&tmp).ok();
        tmp
    }

    fn cleanup(path: &std::path::Path) {
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn make_temp_dir_cleans_up_existing_directory() {
        // Pre-create the directory so the `if tmp.exists()` branch in
        // `make_temp_dir` (the cleanup-before-recreate path) is exercised.
        let name = "cleanup-guard";
        let tmp = std::env::temp_dir().join(format!("aipm-test-init-{name}"));
        std::fs::create_dir_all(&tmp).ok();
        std::fs::write(tmp.join("sentinel.txt"), b"old").ok();
        assert!(tmp.exists(), "pre-condition: directory must exist before make_temp_dir");

        let path = make_temp_dir(name);
        // The old directory (and its sentinel) should have been removed and recreated.
        assert!(path.exists());
        assert!(!path.join("sentinel.txt").exists(), "old sentinel should have been removed");

        cleanup(&path);
    }

    use crate::manifest::validate::ValidationMode;

    fn check_strict(name: &str) -> bool {
        crate::manifest::validate::is_valid_name(name, ValidationMode::Strict)
    }

    #[test]
    fn valid_names() {
        assert!(check_strict("my-plugin"));
        assert!(check_strict("plugin123"));
        assert!(check_strict("@org/my-plugin"));
        // Digit-starting names
        assert!(check_strict("1abc"));
        assert!(check_strict("123"));
        // Hyphens in middle
        assert!(check_strict("a-b-c"));
        // Scoped with digit-starting segments
        assert!(check_strict("@1org/2pkg"));
        // All-digit segments
        assert!(check_strict("@123/456"));
    }

    #[test]
    fn invalid_names() {
        assert!(!check_strict(""));
        assert!(!check_strict("INVALID_Name!"));
        assert!(!check_strict("has spaces"));
        assert!(!check_strict("-starts-dash"));
        // Scoped name edge cases
        assert!(!check_strict("@noslash"));
        assert!(!check_strict("@/pkg"));
        assert!(!check_strict("@org/"));
        assert!(!check_strict("@ORG/my-plugin"));
        assert!(!check_strict("@org/INVALID"));
    }

    #[test]
    fn init_creates_manifest_and_dirs() {
        let tmp = make_temp_dir("basic");

        let opts = Options { dir: &tmp, name: Some("test-plugin"), plugin_type: None };
        let result = init(&opts, &Real);
        assert!(result.is_ok());

        // Manifest exists
        assert!(tmp.join("aipm.toml").exists());

        // Directories exist (composite default)
        assert!(tmp.join("skills").exists());
        assert!(tmp.join("agents").exists());
        assert!(tmp.join("hooks").exists());

        // Gitkeep exists
        assert!(tmp.join("skills/.gitkeep").exists());

        // Cleanup
        cleanup(&tmp);
    }

    #[test]
    fn init_uses_directory_name_as_default() {
        let tmp = make_temp_dir("dirname");

        let opts = Options { dir: &tmp, name: None, plugin_type: None };
        let result = init(&opts, &Real);
        assert!(result.is_ok());

        let content = std::fs::read_to_string(tmp.join("aipm.toml"));
        assert!(content.is_ok());
        assert!(content.is_ok_and(|c| c.contains("aipm-test-init-dirname")));

        cleanup(&tmp);
    }

    #[test]
    fn init_fails_if_already_initialized() {
        let tmp = make_temp_dir("exists");
        std::fs::File::create(tmp.join("aipm.toml")).ok();

        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: None };
        let result = init(&opts, &Real);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("already initialized")));

        cleanup(&tmp);
    }

    #[test]
    fn init_fails_for_invalid_name() {
        let tmp = make_temp_dir("badname");

        let opts = Options { dir: &tmp, name: Some("INVALID_Name!"), plugin_type: None };
        let result = init(&opts, &Real);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("invalid package name")));

        cleanup(&tmp);
    }

    #[test]
    fn init_skill_type_creates_template() {
        let tmp = make_temp_dir("skill");

        let opts =
            Options { dir: &tmp, name: Some("my-skill"), plugin_type: Some(PluginType::Skill) };
        let result = init(&opts, &Real);
        assert!(result.is_ok());

        // Skill template created
        assert!(tmp.join("skills/default/SKILL.md").exists());

        // Manifest has skill type
        let content = std::fs::read_to_string(tmp.join("aipm.toml"));
        assert!(content.is_ok_and(|c| c.contains("type = \"skill\"")));

        cleanup(&tmp);
    }

    #[test]
    fn init_each_type_sets_correct_manifest() {
        for (type_str, pt) in [
            ("skill", PluginType::Skill),
            ("agent", PluginType::Agent),
            ("mcp", PluginType::Mcp),
            ("hook", PluginType::Hook),
            ("lsp", PluginType::Lsp),
            ("composite", PluginType::Composite),
        ] {
            let tmp = make_temp_dir(&format!("type-{type_str}"));

            let opts = Options { dir: &tmp, name: Some("test-pkg"), plugin_type: Some(pt) };
            let result = init(&opts, &Real);
            assert!(result.is_ok(), "init should succeed for type {type_str}");

            let content = std::fs::read_to_string(tmp.join("aipm.toml"));
            assert!(
                content.is_ok_and(|c| c.contains(&format!("type = \"{type_str}\""))),
                "manifest should contain type = \"{type_str}\""
            );

            cleanup(&tmp);
        }
    }

    #[test]
    fn generated_manifest_is_parseable() {
        let tmp = make_temp_dir("parseable");

        let opts = Options {
            dir: &tmp,
            name: Some("valid-plugin"),
            plugin_type: Some(PluginType::Composite),
        };
        let result = init(&opts, &Real);
        assert!(result.is_ok());

        let content = std::fs::read_to_string(tmp.join("aipm.toml"));
        assert!(content.is_ok());
        let parsed = crate::manifest::parse_and_validate(content.as_deref().unwrap_or(""), None);
        assert!(parsed.is_ok(), "generated manifest should be valid");

        cleanup(&tmp);
    }

    // =====================================================================
    // Mock Fs tests — I/O error path coverage
    // =====================================================================

    struct FailFs {
        fail_on: &'static str,
    }

    impl crate::fs::Fs for FailFs {
        fn exists(&self, _: &Path) -> bool {
            false
        }

        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            if self.fail_on == "create_dir" {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "mock: read-only",
                ));
            }
            Ok(())
        }

        fn write_file(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
            if self.fail_on == "write_file" {
                return Err(std::io::Error::new(std::io::ErrorKind::Other, "mock: disk full"));
            }
            Ok(())
        }

        fn read_to_string(&self, _: &Path) -> std::io::Result<String> {
            Ok(String::new())
        }

        fn read_dir(&self, _: &Path) -> std::io::Result<Vec<crate::fs::DirEntry>> {
            Ok(Vec::new())
        }
    }

    /// Mock that succeeds N times then fails on the (N+1)th call.
    struct CountingFs {
        create_dir_fail_after: std::sync::atomic::AtomicU32,
        write_file_fail_after: std::sync::atomic::AtomicU32,
    }

    impl crate::fs::Fs for CountingFs {
        fn exists(&self, _: &Path) -> bool {
            false
        }

        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            let n = self.create_dir_fail_after.load(std::sync::atomic::Ordering::Relaxed);
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "mock: create_dir failed",
                ));
            }
            self.create_dir_fail_after.store(n - 1, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }

        fn write_file(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
            let n = self.write_file_fail_after.load(std::sync::atomic::Ordering::Relaxed);
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "mock: write_file failed",
                ));
            }
            self.write_file_fail_after.store(n - 1, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }

        fn read_to_string(&self, _: &Path) -> std::io::Result<String> {
            Ok(String::new())
        }

        fn read_dir(&self, _: &Path) -> std::io::Result<Vec<crate::fs::DirEntry>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn init_fails_on_create_dir_error() {
        let fs = FailFs { fail_on: "create_dir" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-dir");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: None };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("mock")));
    }

    #[test]
    fn init_fails_on_write_file_error() {
        let fs = FailFs { fail_on: "write_file" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-write");
        // Lsp type skips directory layout (no create_dir in layout), so write_file is first to fail
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Lsp) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("mock")));
    }

    #[test]
    fn init_skill_layout_fails_on_second_create_dir() {
        // First create_dir_all (init:88) succeeds, second (create_directory_layout:135) fails
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(1),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-skill-dir");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Skill) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_composite_write_fails_on_gitkeep() {
        // create_dir_all succeeds (all of them), but write_file fails (gitkeep)
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(0),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-composite-write");
        let opts =
            Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Composite) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_skill_write_fails_on_template() {
        // create_dir_all succeeds, first write (gitkeep) succeeds, second write (SKILL.md) fails
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(1),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-skill-write");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Skill) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_agent_layout_write_fails() {
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(0),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-agent-write");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Agent) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_mcp_layout_write_fails() {
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(0),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-mcp-write");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Mcp) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_hook_layout_write_fails() {
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(0),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-hook-write");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Hook) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_agent_layout_dir_fails() {
        let fs = CountingFs {
            create_dir_fail_after: std::sync::atomic::AtomicU32::new(1),
            write_file_fail_after: std::sync::atomic::AtomicU32::new(u32::MAX),
        };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-agent-dir");
        let opts = Options { dir: &tmp, name: Some("test"), plugin_type: Some(PluginType::Agent) };
        let result = init(&opts, &fs);
        assert!(result.is_err());
    }

    #[test]
    fn init_no_directory_name_from_root_path() {
        let root = std::path::PathBuf::from("/");
        let opts = Options { dir: &root, name: None, plugin_type: None };
        let result = init(&opts, &Real);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("cannot determine package name")));
    }

    #[test]
    fn init_fails_for_empty_name() {
        let fs = FailFs { fail_on: "never" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-empty-name");
        let opts = Options { dir: &tmp, name: Some(""), plugin_type: None };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("invalid package name")));
    }

    #[test]
    fn init_fails_for_scoped_name_without_slash() {
        let fs = FailFs { fail_on: "never" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-scoped-noslash");
        let opts = Options { dir: &tmp, name: Some("@noslash"), plugin_type: None };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("invalid package name")));
    }

    #[test]
    fn init_fails_for_scoped_name_with_empty_scope() {
        let fs = FailFs { fail_on: "never" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-scoped-noscope");
        let opts = Options { dir: &tmp, name: Some("@/pkg"), plugin_type: None };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("invalid package name")));
    }

    #[test]
    fn init_fails_for_scoped_name_with_invalid_segment() {
        let fs = FailFs { fail_on: "never" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-scoped-invalid-seg");
        let opts = Options { dir: &tmp, name: Some("@INVALID/pkg"), plugin_type: None };
        let result = init(&opts, &fs);
        assert!(result.is_err());
        let err = result.err();
        assert!(err.is_some_and(|e| e.to_string().contains("invalid package name")));
    }

    #[test]
    fn fail_fs_write_file_ok_branch() {
        // Covers the false branch of `if self.fail_on == "write_file"` in FailFs::write_file.
        // A valid name with PluginType::Lsp means init() reaches write_file and it succeeds.
        let fs = FailFs { fail_on: "never" };
        let tmp = std::path::PathBuf::from("/tmp/fake-init-write-ok");
        let opts =
            Options { dir: &tmp, name: Some("test-plugin"), plugin_type: Some(PluginType::Lsp) };
        let result = init(&opts, &fs);
        assert!(result.is_ok());
    }

    #[test]
    fn marketplace_initializes_subdirectories() {
        let tmp = make_temp_dir("marketplace-basic");
        // Create plugin subdirectories
        std::fs::create_dir_all(tmp.join("plugin-a")).ok();
        std::fs::create_dir_all(tmp.join("plugin-b")).ok();
        // Create a hidden dir that should be skipped
        std::fs::create_dir_all(tmp.join(".claude-plugin")).ok();
        // Create a file that should be skipped
        std::fs::write(tmp.join("README.md"), b"hello").ok();

        let result = marketplace(&tmp, None, &Real);
        assert!(result.is_ok());
        let result = result.ok();
        assert!(result.is_some());
        let result = result.as_ref();
        let r = result.map(|r| r.initialized.len());
        assert_eq!(r, Some(2));
        assert!(tmp.join("plugin-a/aipm.toml").exists());
        assert!(tmp.join("plugin-b/aipm.toml").exists());
        assert!(!tmp.join(".claude-plugin/aipm.toml").exists());

        cleanup(&tmp);
    }

    #[test]
    fn marketplace_skips_already_initialized() {
        let tmp = make_temp_dir("marketplace-skip");
        std::fs::create_dir_all(tmp.join("plugin-a")).ok();
        std::fs::create_dir_all(tmp.join("plugin-b")).ok();
        // Pre-initialize plugin-a
        std::fs::write(tmp.join("plugin-a/aipm.toml"), "[package]\n").ok();

        let result = marketplace(&tmp, None, &Real);
        assert!(result.is_ok());
        let r = result.as_ref().ok();
        assert!(r.is_some_and(|r| r.initialized.len() == 1));
        assert!(r.is_some_and(|r| r.skipped.len() == 1));
        assert!(tmp.join("plugin-b/aipm.toml").exists());

        cleanup(&tmp);
    }

    #[test]
    fn marketplace_with_plugin_type() {
        let tmp = make_temp_dir("marketplace-type");
        std::fs::create_dir_all(tmp.join("my-skill")).ok();

        let result = marketplace(&tmp, Some(PluginType::Skill), &Real);
        assert!(result.is_ok());
        let content = std::fs::read_to_string(tmp.join("my-skill/aipm.toml"));
        assert!(content.is_ok_and(|c| c.contains("type = \"skill\"")));

        cleanup(&tmp);
    }

    #[test]
    fn marketplace_empty_directory() {
        let tmp = make_temp_dir("marketplace-empty");

        let result = marketplace(&tmp, None, &Real);
        assert!(result.is_ok());
        let r = result.as_ref().ok();
        assert!(r.is_some_and(|r| r.initialized.is_empty()));
        assert!(r.is_some_and(|r| r.skipped.is_empty()));
        assert!(r.is_some_and(|r| r.failed.is_empty()));

        cleanup(&tmp);
    }
}

// =========================================================================
// .claude-plugin/plugin.json auto-detection
// =========================================================================

/// Pre-filled defaults detected from an existing `.claude-plugin/plugin.json`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PluginJsonDefaults {
    /// Plugin name from plugin.json.
    pub name: Option<String>,
    /// Plugin description from plugin.json.
    pub description: Option<String>,
}

/// Try to read `.claude-plugin/plugin.json` from `dir` and extract defaults.
///
/// Returns `PluginJsonDefaults::default()` if the file is missing or invalid —
/// this is best-effort and never fails.
pub fn detect_plugin_json(dir: &Path) -> PluginJsonDefaults {
    let path = dir.join(".claude-plugin").join("plugin.json");
    let Ok(bytes) = std::fs::read(&path) else { return PluginJsonDefaults::default() };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return PluginJsonDefaults::default();
    };
    PluginJsonDefaults {
        name: value.get("name").and_then(serde_json::Value::as_str).map(String::from),
        description: value.get("description").and_then(serde_json::Value::as_str).map(String::from),
    }
}

#[cfg(test)]
mod detect_tests {
    use super::*;

    #[test]
    fn detect_plugin_json_missing_file() {
        let tmp = std::env::temp_dir().join("aipm-test-detect-missing");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).ok();
        let result = detect_plugin_json(&tmp);
        assert_eq!(result, PluginJsonDefaults::default());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_plugin_json_invalid_json() {
        let tmp = std::env::temp_dir().join("aipm-test-detect-invalid");
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join(".claude-plugin");
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(dir.join("plugin.json"), b"not json {{{").ok();
        let result = detect_plugin_json(&tmp);
        assert_eq!(result, PluginJsonDefaults::default());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_plugin_json_extracts_name_and_description() {
        let tmp = std::env::temp_dir().join("aipm-test-detect-full");
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join(".claude-plugin");
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(
            dir.join("plugin.json"),
            r#"{"name": "my-plugin", "description": "A cool plugin", "version": "1.0.0"}"#,
        )
        .ok();
        let result = detect_plugin_json(&tmp);
        assert_eq!(result.name.as_deref(), Some("my-plugin"));
        assert_eq!(result.description.as_deref(), Some("A cool plugin"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_plugin_json_partial_fields() {
        let tmp = std::env::temp_dir().join("aipm-test-detect-partial");
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join(".claude-plugin");
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(dir.join("plugin.json"), r#"{"name": "only-name"}"#).ok();
        let result = detect_plugin_json(&tmp);
        assert_eq!(result.name.as_deref(), Some("only-name"));
        assert!(result.description.is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_plugin_json_empty_object() {
        let tmp = std::env::temp_dir().join("aipm-test-detect-empty");
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join(".claude-plugin");
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(dir.join("plugin.json"), b"{}").ok();
        let result = detect_plugin_json(&tmp);
        assert!(result.name.is_none());
        assert!(result.description.is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
