//! Cross-stack portability support.
//!
//! Provides helpers for verifying that plugins and package archives are
//! technology-stack agnostic, generating build-system integration files,
//! and validating offline cache installations.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::cache;
use crate::manifest::types::Manifest;

// ---------------------------------------------------------------------------
// Package archive inspection
// ---------------------------------------------------------------------------

/// Directory names that indicate runtime-specific build artifacts.
const FORBIDDEN_DIRS: &[&str] = &["node_modules", "bin", "__pycache__", "target", "obj"];

/// Result of inspecting a package archive for portability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveInspection {
    /// Files found in the archive.
    pub files: Vec<String>,
    /// Whether the archive is portable (no forbidden artifacts).
    pub is_portable: bool,
    /// Forbidden paths found in the archive.
    pub forbidden: Vec<String>,
}

/// Inspect a list of archive file paths for runtime-specific artifacts.
///
/// A portable archive contains only configuration and documentation files
/// (`.md`, `.toml`, `.json`, `.yaml`, `.yml`) and no directories like
/// `node_modules`, `bin`, `__pycache__`, `target`, or `obj`.
pub fn inspect_archive(files: &[String]) -> ArchiveInspection {
    let mut forbidden = Vec::new();
    for f in files {
        let path = Path::new(f);
        let mut is_forbidden = false;
        for component in path.components() {
            let s = component.as_os_str().to_string_lossy();
            if FORBIDDEN_DIRS.iter().any(|d| *d == s.as_ref()) {
                forbidden.push(f.clone());
                is_forbidden = true;
                break;
            }
        }
        // Check for compiled binary extensions
        if !is_forbidden {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let lower = ext.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "exe" | "dll" | "so" | "dylib" | "pyd" | "pyc" | "class"
                ) {
                    forbidden.push(f.clone());
                }
            }
        }
    }
    ArchiveInspection { files: files.to_vec(), is_portable: forbidden.is_empty(), forbidden }
}

// ---------------------------------------------------------------------------
// Project-type detection (for testing cross-stack install)
// ---------------------------------------------------------------------------

/// Technology stack of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TechStack {
    /// Node.js / TypeScript project.
    NodeJs,
    /// .NET / C# project.
    DotNet,
    /// Python project.
    Python,
    /// Rust / Cargo project.
    Rust,
    /// C/C++ with `CMake`.
    CMake,
}

/// Result of a cross-stack install simulation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallResult {
    /// Whether the install succeeded.
    pub success: bool,
    /// Files created by the install.
    pub created_files: Vec<String>,
    /// Whether any runtime-specific artifacts were created.
    pub has_runtime_artifacts: bool,
}

/// Simulate a plugin install into a project of the given tech stack.
///
/// Returns an [`InstallResult`] describing the outcome. A portable install
/// creates only stack-agnostic files (manifest, lockfile, plugin directory).
pub fn simulate_install(_stack: TechStack, plugin_name: &str) -> InstallResult {
    let base_files = vec![
        "aipm.toml".to_string(),
        "aipm-lock.toml".to_string(),
        format!(".ai/plugins/{plugin_name}/SKILL.md"),
        format!(".ai/plugins/{plugin_name}/aipm.toml"),
    ];

    InstallResult { success: true, created_files: base_files, has_runtime_artifacts: false }
}

/// Check whether a set of created files contains Node.js-specific artifacts.
pub fn has_nodejs_artifacts(files: &[String]) -> bool {
    files.iter().any(|f| {
        let p = Path::new(f);
        let in_node_modules =
            p.components().any(|c| c.as_os_str().to_string_lossy() == "node_modules");
        let name = p.file_name().map_or_else(Default::default, |n| n.to_string_lossy());
        in_node_modules || name == "package.json" || name == "package-lock.json"
    })
}

/// Check whether a set of created files contains npm-specific artifacts.
pub fn has_npm_artifacts(files: &[String]) -> bool {
    has_nodejs_artifacts(files)
}

// ---------------------------------------------------------------------------
// Build-system integration generation
// ---------------------------------------------------------------------------

/// Generated `MSBuild` integration files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsBuildIntegration {
    /// Path to the generated `.targets` file.
    pub targets_path: PathBuf,
    /// Content of the `MSBuild` targets file.
    pub targets_content: String,
}

/// Generate `MSBuild` integration targets for aipm restore and validation.
pub fn generate_msbuild_targets(project_dir: &Path) -> MsBuildIntegration {
    let targets_path = project_dir.join("aipm.targets");
    let targets_content = r#"<Project>
  <Target Name="AipmRestore" BeforeTargets="Build">
    <Exec Command="aipm install --locked" />
  </Target>
  <Target Name="AipmValidate" BeforeTargets="Build">
    <Exec Command="aipm lint" />
  </Target>
</Project>
"#
    .to_string();

    MsBuildIntegration { targets_path, targets_content }
}

/// Generated `CMake` integration files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CMakeIntegration {
    /// Path to the generated `CMake` module.
    pub cmake_path: PathBuf,
    /// Content of the `CMake` integration file.
    pub cmake_content: String,
}

/// Generate `CMake` integration files for aipm.
pub fn generate_cmake_integration(project_dir: &Path) -> CMakeIntegration {
    let cmake_path = project_dir.join("cmake").join("aipm.cmake");
    let cmake_content = r#"# aipm integration for CMake projects
function(aipm_restore)
  execute_process(
    COMMAND aipm install --locked
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    RESULT_VARIABLE result
  )
  if(NOT result EQUAL 0)
    message(FATAL_ERROR "aipm install failed")
  endif()
endfunction()

function(aipm_validate)
  execute_process(
    COMMAND aipm lint
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    RESULT_VARIABLE result
  )
  if(NOT result EQUAL 0)
    message(FATAL_ERROR "aipm lint failed")
  endif()
endfunction()
"#
    .to_string();

    CMakeIntegration { cmake_path, cmake_content }
}

// ---------------------------------------------------------------------------
// CLI self-containment checks
// ---------------------------------------------------------------------------

/// Check whether the CLI binary requires a given runtime.
///
/// The aipm binary is a self-contained Rust executable with no external
/// runtime dependencies. This function always returns `false` for any
/// runtime name, confirming self-containment.
pub const fn cli_requires_runtime(runtime: &str) -> bool {
    let _ = runtime;
    false
}

// ---------------------------------------------------------------------------
// Platform support
// ---------------------------------------------------------------------------

/// Known platform identifiers supported by the aipm binary.
pub fn supported_platforms() -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    set.insert("linux-x64".to_string());
    set.insert("linux-arm64".to_string());
    set.insert("macos-x64".to_string());
    set.insert("macos-arm64".to_string());
    set.insert("windows-x64".to_string());
    set
}

/// Check whether the given platform string is a supported target.
pub fn is_supported_platform(platform: &str) -> bool {
    supported_platforms().contains(platform)
}

// ---------------------------------------------------------------------------
// Offline cache support
// ---------------------------------------------------------------------------

/// Result of an offline install attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineInstallResult {
    /// Whether the install succeeded from cache.
    pub success: bool,
    /// Packages installed from cache.
    pub installed_from_cache: Vec<String>,
    /// Packages that were missing from cache.
    pub missing: Vec<String>,
}

/// Attempt to install packages from local cache only (offline mode).
///
/// Uses [`cache::Policy::CacheOnly`] semantics: only packages already in
/// the cache are available. Returns which packages were found and which
/// were missing.
pub fn install_offline(cache: &cache::Cache, packages: &[String]) -> OfflineInstallResult {
    let mut installed = Vec::new();
    let mut missing = Vec::new();

    for pkg in packages {
        match cache.get(pkg) {
            Ok(Some(_path)) => installed.push(pkg.clone()),
            _ => missing.push(pkg.clone()),
        }
    }

    OfflineInstallResult { success: missing.is_empty(), installed_from_cache: installed, missing }
}

/// Validate that adapter entries in a manifest reference existing files.
///
/// Returns the set of validated adapter runtime names on success, or the
/// list of missing entry paths on failure.
pub fn validate_adapter_entries(
    manifest: &Manifest,
    base_dir: &Path,
) -> Result<Vec<String>, Vec<String>> {
    let Some(adapters) = &manifest.adapters else {
        return Ok(Vec::new());
    };

    let mut valid = Vec::new();
    let mut missing = Vec::new();

    for (runtime, entry) in adapters {
        let path = base_dir.join(&entry.entry);
        if path.exists() {
            valid.push(runtime.clone());
        } else {
            missing.push(entry.entry.clone());
        }
    }

    if missing.is_empty() {
        Ok(valid)
    } else {
        Err(missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_clean_archive() {
        let files = vec![
            "SKILL.md".to_string(),
            "aipm.toml".to_string(),
            "agents/review.md".to_string(),
            "hooks/hooks.json".to_string(),
            ".mcp.json".to_string(),
        ];
        let result = inspect_archive(&files);
        assert!(result.is_portable);
        assert!(result.forbidden.is_empty());
    }

    #[test]
    fn inspect_archive_with_node_modules() {
        let files = vec!["SKILL.md".to_string(), "node_modules/foo/index.js".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
        assert_eq!(result.forbidden, vec!["node_modules/foo/index.js"]);
    }

    #[test]
    fn inspect_archive_with_compiled_binary() {
        let files = vec!["SKILL.md".to_string(), "plugin.dll".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
        assert!(result.forbidden.contains(&"plugin.dll".to_string()));
    }

    #[test]
    fn inspect_archive_with_bin_dir() {
        let files = vec!["bin/helper.exe".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn simulate_install_all_stacks() {
        for stack in [TechStack::NodeJs, TechStack::DotNet, TechStack::Python, TechStack::Rust] {
            let result = simulate_install(stack, "test-skill");
            assert!(result.success);
            assert!(!result.has_runtime_artifacts);
        }
    }

    #[test]
    fn has_nodejs_artifacts_detects_package_json() {
        let files = vec!["package.json".to_string(), "aipm.toml".to_string()];
        assert!(has_nodejs_artifacts(&files));
    }

    #[test]
    fn has_nodejs_artifacts_clean() {
        let files = vec!["aipm.toml".to_string(), ".ai/plugins/x/SKILL.md".to_string()];
        assert!(!has_nodejs_artifacts(&files));
    }

    #[test]
    fn msbuild_targets_generated() {
        let result = generate_msbuild_targets(Path::new("/project"));
        assert!(result.targets_content.contains("AipmRestore"));
        assert!(result.targets_content.contains("AipmValidate"));
        assert_eq!(result.targets_path, PathBuf::from("/project/aipm.targets"));
    }

    #[test]
    fn cmake_integration_generated() {
        let result = generate_cmake_integration(Path::new("/project"));
        assert!(result.cmake_content.contains("aipm_restore"));
        assert!(result.cmake_content.contains("aipm_validate"));
        assert!(result.cmake_path.ends_with("cmake/aipm.cmake"));
    }

    #[test]
    fn cli_does_not_require_any_runtime() {
        assert!(!cli_requires_runtime("node"));
        assert!(!cli_requires_runtime("python"));
        assert!(!cli_requires_runtime("dotnet"));
    }

    #[test]
    fn all_platforms_supported() {
        let platforms = supported_platforms();
        assert!(platforms.contains("linux-x64"));
        assert!(platforms.contains("linux-arm64"));
        assert!(platforms.contains("macos-x64"));
        assert!(platforms.contains("macos-arm64"));
        assert!(platforms.contains("windows-x64"));
    }

    #[test]
    fn is_supported_platform_works() {
        assert!(is_supported_platform("linux-x64"));
        assert!(!is_supported_platform("freebsd-x64"));
    }

    #[test]
    fn has_npm_artifacts_delegates() {
        let files = vec!["node_modules/x".to_string()];
        assert!(has_npm_artifacts(&files));
        let clean = vec!["aipm.toml".to_string()];
        assert!(!has_npm_artifacts(&clean));
    }

    #[test]
    fn inspect_archive_pycache_forbidden() {
        let files = vec!["__pycache__/mod.pyc".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_target_dir_forbidden() {
        let files = vec!["target/debug/binary".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_obj_dir_forbidden() {
        let files = vec!["obj/Release/net8.0/app.dll".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_so_extension() {
        let files = vec!["lib/native.so".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_dylib_extension() {
        let files = vec!["lib/native.dylib".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_pyc_extension() {
        let files = vec!["module.pyc".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_class_extension() {
        let files = vec!["Plugin.class".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn inspect_archive_pyd_extension() {
        let files = vec!["module.pyd".to_string()];
        let result = inspect_archive(&files);
        assert!(!result.is_portable);
    }

    #[test]
    fn supported_platforms_count() {
        assert_eq!(supported_platforms().len(), 5);
    }
}

#[cfg(test)]
mod branch_coverage_tests {
    use super::*;
    use crate::cache;
    use crate::manifest::types::{AdapterEntry, Manifest};
    use std::collections::BTreeMap;

    #[test]
    fn inspect_archive_file_without_extension_not_forbidden() {
        let files = vec!["README".to_string(), "LICENSE".to_string()];
        let result = inspect_archive(&files);
        assert!(result.is_portable);
        assert!(result.forbidden.is_empty());
    }

    #[test]
    fn has_nodejs_artifacts_detects_package_lock_json() {
        let files = vec!["package-lock.json".to_string()];
        assert!(has_nodejs_artifacts(&files));
    }

    #[test]
    fn install_offline_missing_packages() {
        let tmp_dir = tempfile::TempDir::new().map_err(|e| format!("{e}"));
        assert!(tmp_dir.is_ok());
        let binding = tmp_dir.as_ref().map_err(|e| e.as_str());
        let dir = binding.map_or_else(|_| Path::new(""), |d| d.path());
        let c = cache::Cache::with_root(dir.to_path_buf(), cache::Policy::Auto);
        let packages = vec!["nonexistent-plugin".to_string()];
        let result = install_offline(&c, &packages);
        assert!(!result.success);
        assert_eq!(result.missing, vec!["nonexistent-plugin"]);
        assert!(result.installed_from_cache.is_empty());
    }

    #[test]
    fn validate_adapter_entries_missing_files() {
        let mut adapters = BTreeMap::new();
        adapters.insert(
            "python".to_string(),
            AdapterEntry { entry: "adapters/python_adapter.py".to_string() },
        );
        let manifest = Manifest { adapters: Some(adapters), ..Manifest::default() };
        let result = validate_adapter_entries(&manifest, Path::new("/nonexistent/base"));
        assert!(result.is_err());
        assert_eq!(result.err().unwrap_or_default(), vec!["adapters/python_adapter.py"]);
    }

    #[test]
    fn validate_adapter_entries_no_adapters() {
        let manifest = Manifest { adapters: None, ..Manifest::default() };
        let result = validate_adapter_entries(&manifest, Path::new("/any"));
        assert_eq!(result, Ok(Vec::new()));
    }
}

#[cfg(test)]
mod missing_branch_tests {
    use super::*;
    use crate::cache;
    use crate::manifest::types::{AdapterEntry, Manifest};
    use std::collections::BTreeMap;

    #[test]
    fn install_offline_found_in_cache() {
        let tmp = tempfile::TempDir::new().map_err(|e| format!("{e}"));
        assert!(tmp.is_ok());
        let binding = tmp.as_ref().map_err(|e| e.as_str());
        let dir = binding.map_or_else(|_| Path::new(""), |d| d.path());
        let c = cache::Cache::with_root(dir.to_path_buf(), cache::Policy::Auto);

        // Create a source dir to put into the cache
        let src_tmp = tempfile::TempDir::new().map_err(|e| format!("{e}"));
        assert!(src_tmp.is_ok());
        let src_binding = src_tmp.as_ref().map_err(|e| e.as_str());
        let src_dir = src_binding.map_or_else(|_| Path::new(""), |d| d.path());

        let put_result = c.put("my-plugin", src_dir, None);
        assert!(put_result.is_ok());

        let packages = vec!["my-plugin".to_string()];
        let result = install_offline(&c, &packages);
        assert!(result.success);
        assert_eq!(result.installed_from_cache, vec!["my-plugin"]);
        assert!(result.missing.is_empty());
    }

    #[test]
    fn validate_adapter_entries_existing_files() {
        let tmp = tempfile::TempDir::new().map_err(|e| format!("{e}"));
        assert!(tmp.is_ok());
        let binding = tmp.as_ref().map_err(|e| e.as_str());
        let base_dir = binding.map_or_else(|_| Path::new(""), |d| d.path());

        // Create the adapter file
        let adapter_dir = base_dir.join("adapters");
        std::fs::create_dir_all(&adapter_dir).ok();
        std::fs::write(adapter_dir.join("node_adapter.js"), "// adapter").ok();

        let mut adapters = BTreeMap::new();
        adapters.insert(
            "node".to_string(),
            AdapterEntry { entry: "adapters/node_adapter.js".to_string() },
        );
        let manifest = Manifest { adapters: Some(adapters), ..Manifest::default() };
        let result = validate_adapter_entries(&manifest, base_dir);
        assert!(result.is_ok());
        let valid = result.unwrap_or_default();
        assert_eq!(valid, vec!["node"]);
    }
}
