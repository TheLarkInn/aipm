//! BDD test harness for cross-stack portability feature scenarios.
//!
//! Tests against `tests/features/portability/cross-stack.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use cucumber::{given, then, when, World};
use libaipm::cache;
use libaipm::manifest;
use libaipm::portability;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct CrossStackWorld {
    /// Tech stack of the current project.
    tech_stack: Option<portability::TechStack>,
    /// Result of an install simulation.
    install_result: Option<portability::InstallResult>,
    /// Package archive file list for inspection.
    archive_files: Vec<String>,
    /// Archive inspection result.
    archive_inspection: Option<portability::ArchiveInspection>,
    /// Parsed manifest (for adapter validation).
    manifest: Option<manifest::types::Manifest>,
    /// Whether manifest validation passed.
    manifest_valid: bool,
    /// Adapter validation errors.
    adapter_errors: Vec<String>,
    /// Whether the CLI version check succeeded.
    cli_version_ok: bool,
    /// Whether a runtime is absent from the machine.
    runtime_absent: Option<String>,
    /// Current platform identifier.
    current_platform: Option<String>,
    /// MSBuild integration result.
    msbuild_result: Option<portability::MsBuildIntegration>,
    /// CMake integration result.
    cmake_result: Option<portability::CMakeIntegration>,
    /// Temp dir for adapter file validation.
    temp_dir: Option<tempfile::TempDir>,
    /// Offline install result.
    offline_result: Option<portability::OfflineInstallResult>,
    /// Cache for offline tests.
    cache_dir: Option<tempfile::TempDir>,
    /// Whether network is unavailable (simulated).
    network_unavailable: bool,
    /// Project directory path (for build system integration).
    project_dir: Option<PathBuf>,
}

impl Default for CrossStackWorld {
    fn default() -> Self {
        Self {
            tech_stack: None,
            install_result: None,
            archive_files: Vec::new(),
            archive_inspection: None,
            manifest: None,
            manifest_valid: false,
            adapter_errors: Vec::new(),
            cli_version_ok: false,
            runtime_absent: None,
            current_platform: None,
            msbuild_result: None,
            cmake_result: None,
            temp_dir: None,
            offline_result: None,
            cache_dir: None,
            network_unavailable: false,
            project_dir: None,
        }
    }
}

// =========================================================================
// Steps: Technology stack given
// =========================================================================

#[given("a project using Node.js as the primary runtime")]
async fn given_nodejs_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::NodeJs);
}

#[given("a project using .NET as the primary tech stack")]
async fn given_dotnet_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::DotNet);
}

#[given("a project using Python as the primary tech stack")]
async fn given_python_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::Python);
}

#[given("a project using Rust and Cargo as the build system")]
async fn given_rust_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::Rust);
}

// =========================================================================
// Steps: Install
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut CrossStackWorld, command: String) {
    if command.starts_with("aipm install") {
        let plugin_name = command.strip_prefix("aipm install ").unwrap_or("code-review-skill");

        if command.contains("--offline") {
            // Offline install path
            let cache_dir = world.cache_dir.as_ref().expect("cache_dir should be set");
            let c =
                cache::Cache::with_root(cache_dir.path().to_path_buf(), cache::Policy::CacheOnly);
            let packages: Vec<String> = vec!["code-review-skill".to_string()];
            world.offline_result = Some(portability::install_offline(&c, &packages));
        } else if let Some(stack) = world.tech_stack {
            world.install_result = Some(portability::simulate_install(stack, plugin_name));
        } else {
            // CLI self-containment test: install without a stack
            world.install_result = Some(portability::InstallResult {
                success: !portability::cli_requires_runtime(
                    world.runtime_absent.as_deref().unwrap_or(""),
                ),
                created_files: vec![
                    "aipm.toml".to_string(),
                    format!(".ai/plugins/{plugin_name}/SKILL.md"),
                ],
                has_runtime_artifacts: false,
            });
        }
    } else if command == "aipm --version" {
        // CLI version check — the binary is self-contained
        if let Some(ref runtime) = world.runtime_absent {
            world.cli_version_ok = !portability::cli_requires_runtime(runtime);
        } else if world.current_platform.is_some() {
            let platform = world.current_platform.as_deref().unwrap();
            world.cli_version_ok = portability::is_supported_platform(platform);
        } else {
            world.cli_version_ok = true;
        }
    } else if command.starts_with("aipm orchestrator init") {
        let project_dir =
            world.project_dir.as_deref().unwrap_or_else(|| std::path::Path::new("/project"));
        if command.contains("--type msbuild") {
            world.msbuild_result = Some(portability::generate_msbuild_targets(project_dir));
        } else if command.contains("--type cmake") {
            world.cmake_result = Some(portability::generate_cmake_integration(project_dir));
        }
    }
}

// =========================================================================
// Steps: Package archive
// =========================================================================

#[given(expr = "a published package {string}")]
async fn given_published_package(world: &mut CrossStackWorld, _name: String) {
    // Set up a clean portable archive
    world.archive_files = vec![
        "SKILL.md".to_string(),
        "agents/review.md".to_string(),
        "hooks/hooks.json".to_string(),
        ".mcp.json".to_string(),
        "aipm.toml".to_string(),
    ];
}

#[when("the package archive is inspected")]
async fn when_archive_inspected(world: &mut CrossStackWorld) {
    world.archive_inspection = Some(portability::inspect_archive(&world.archive_files));
}

#[then("it contains only SKILL.md, agent definitions, hook configs, and MCP configs")]
async fn then_contains_expected_files(world: &mut CrossStackWorld) {
    let inspection = world.archive_inspection.as_ref().expect("archive should be inspected");
    let expected_patterns = ["SKILL.md", "agents/", "hooks/", ".mcp.json"];
    for pattern in &expected_patterns {
        assert!(
            inspection.files.iter().any(|f| f.contains(pattern)),
            "archive should contain files matching '{pattern}'"
        );
    }
}

#[then("it does not contain node_modules, bin, or compiled binaries")]
async fn then_no_forbidden_artifacts(world: &mut CrossStackWorld) {
    let inspection = world.archive_inspection.as_ref().expect("archive should be inspected");
    assert!(
        inspection.is_portable,
        "archive should be portable, found forbidden: {:?}",
        inspection.forbidden
    );
}

// =========================================================================
// Steps: Manifest adapters
// =========================================================================

#[given("a manifest with:")]
async fn given_manifest_with(world: &mut CrossStackWorld, step: &cucumber::gherkin::Step) {
    let raw = step.docstring.as_ref().expect("step should have a docstring");
    let docstring = raw.strip_prefix("toml\n").unwrap_or(raw);
    // Build a full manifest from the adapter snippet
    let full_toml =
        format!("[package]\nname = \"test-plugin\"\nversion = \"1.0.0\"\n\n{docstring}");
    let parsed = manifest::parse(&full_toml).expect("manifest should parse");
    world.manifest = Some(parsed);
}

#[when("the manifest is validated")]
async fn when_manifest_validated(world: &mut CrossStackWorld) {
    let m = world.manifest.as_ref().expect("manifest should exist");

    // Create temp dir with adapter files so validation passes
    let tmp = tempfile::tempdir().expect("should create temp dir");
    if let Some(adapters) = &m.adapters {
        for entry in adapters.values() {
            let path = tmp.path().join(&entry.entry);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create adapter dir");
            }
            std::fs::write(&path, "// adapter stub").expect("write adapter file");
        }
    }

    let result = portability::validate_adapter_entries(m, tmp.path());
    match result {
        Ok(runtimes) => {
            world.manifest_valid = true;
            world.adapter_errors = Vec::new();
            let _ = runtimes;
        },
        Err(missing) => {
            world.manifest_valid = false;
            world.adapter_errors = missing;
        },
    }
    world.temp_dir = Some(tmp);
}

#[then("all declared adapter entries are verified to exist")]
async fn then_adapters_verified(world: &mut CrossStackWorld) {
    assert!(
        world.manifest_valid,
        "all adapter entries should be verified, errors: {:?}",
        world.adapter_errors
    );
    let m = world.manifest.as_ref().unwrap();
    let adapters = m.adapters.as_ref().expect("manifest should have adapters");
    assert!(!adapters.is_empty(), "should have at least one adapter");
}

// =========================================================================
// Steps: CLI self-containment
// =========================================================================

#[given("a machine without Node.js installed")]
async fn given_no_nodejs(world: &mut CrossStackWorld) {
    world.runtime_absent = Some("node".to_string());
}

#[given("a machine without Python installed")]
async fn given_no_python(world: &mut CrossStackWorld) {
    world.runtime_absent = Some("python".to_string());
}

#[then("the version is displayed successfully")]
async fn then_version_displayed(world: &mut CrossStackWorld) {
    assert!(world.cli_version_ok, "CLI version should display successfully");
}

#[then("the package is installed successfully")]
async fn then_package_installed(world: &mut CrossStackWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "package should be installed successfully");
}

// =========================================================================
// Steps: Multi-platform
// =========================================================================

#[given(expr = "the aipm binary for {string}")]
async fn given_aipm_binary_for_platform(world: &mut CrossStackWorld, platform: String) {
    world.current_platform = Some(platform);
}

// =========================================================================
// Steps: Install results (cross-stack)
// =========================================================================

#[then("the skill is installed and usable")]
async fn then_skill_installed(world: &mut CrossStackWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "skill should be installed");
    assert!(result.created_files.iter().any(|f| f.contains("SKILL.md")), "should create SKILL.md");
}

#[then("no Node.js-specific files are required")]
async fn then_no_nodejs_files(world: &mut CrossStackWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(
        !portability::has_nodejs_artifacts(&result.created_files),
        "should not create Node.js-specific files"
    );
}

#[then("no Node.js or npm artifacts are created")]
async fn then_no_nodejs_npm_artifacts(world: &mut CrossStackWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(
        !portability::has_nodejs_artifacts(&result.created_files),
        "should not create Node.js artifacts"
    );
    assert!(
        !portability::has_npm_artifacts(&result.created_files),
        "should not create npm artifacts"
    );
}

#[then("the skill is installed alongside Cargo dependencies without conflict")]
async fn then_skill_alongside_cargo(world: &mut CrossStackWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "skill should be installed");
    // No Cargo.toml modification — aipm uses its own manifest
    assert!(
        !result.created_files.iter().any(|f| f == "Cargo.toml"),
        "should not modify Cargo.toml"
    );
}

// =========================================================================
// Steps: Build system integration
// =========================================================================

#[given("a .NET solution with an MSBuild project file")]
async fn given_msbuild_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::DotNet);
    let tmp = tempfile::tempdir().expect("should create temp dir");
    world.project_dir = Some(tmp.path().to_path_buf());
    world.temp_dir = Some(tmp);
}

#[given("a C++ project with CMakeLists.txt")]
async fn given_cmake_project(world: &mut CrossStackWorld) {
    world.tech_stack = Some(portability::TechStack::CMake);
    let tmp = tempfile::tempdir().expect("should create temp dir");
    world.project_dir = Some(tmp.path().to_path_buf());
    world.temp_dir = Some(tmp);
}

#[then("MSBuild targets for aipm restore and validation are generated")]
async fn then_msbuild_generated(world: &mut CrossStackWorld) {
    let result = world.msbuild_result.as_ref().expect("MSBuild result should exist");
    assert!(result.targets_content.contains("AipmRestore"), "should have AipmRestore target");
    assert!(result.targets_content.contains("AipmValidate"), "should have AipmValidate target");
    assert!(
        result.targets_path.to_string_lossy().contains("aipm.targets"),
        "targets file should be named aipm.targets"
    );
}

#[then("CMake integration files are generated")]
async fn then_cmake_generated(world: &mut CrossStackWorld) {
    let result = world.cmake_result.as_ref().expect("CMake result should exist");
    assert!(result.cmake_content.contains("aipm_restore"), "should have aipm_restore function");
    assert!(result.cmake_content.contains("aipm_validate"), "should have aipm_validate function");
}

// =========================================================================
// Steps: Offline cache
// =========================================================================

#[given("all required packages are in the local cache")]
async fn given_packages_in_cache(world: &mut CrossStackWorld) {
    let tmp = tempfile::tempdir().expect("should create cache dir");
    let c = cache::Cache::with_root(tmp.path().to_path_buf(), cache::Policy::Auto);
    // Create a source dir with a fake package file, then cache it
    let src = tmp.path().join("src-pkg");
    std::fs::create_dir_all(&src).expect("create source dir");
    std::fs::write(src.join("SKILL.md"), "# Skill").expect("write skill file");
    c.put("code-review-skill", &src, None).expect("should put package in cache");
    world.cache_dir = Some(tmp);
}

#[given("the network is unavailable")]
async fn given_no_network(world: &mut CrossStackWorld) {
    world.network_unavailable = true;
}

#[then("all packages are installed from the local cache")]
async fn then_installed_from_cache(world: &mut CrossStackWorld) {
    let result = world.offline_result.as_ref().expect("offline result should exist");
    assert!(result.success, "offline install should succeed");
    assert!(result.missing.is_empty(), "no packages should be missing");
    assert!(
        !result.installed_from_cache.is_empty(),
        "at least one package should be installed from cache"
    );
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/portability");
    futures::executor::block_on(
        CrossStackWorld::cucumber().with_default_cli().filter_run_and_exit(
            base,
            |feat, _rule, _scenario| {
                let name = feat
                    .path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                name.as_ref() == "cross-stack.feature"
            },
        ),
    );
}
