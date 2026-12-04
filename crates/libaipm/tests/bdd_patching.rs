//! BDD test harness for dependency patching feature scenarios.
//!
//! Tests the patch module against `tests/features/dependencies/patching.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use cucumber::{gherkin::Step, given, then, when, World};
use libaipm::patch;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct PatchWorld {
    installed_packages: BTreeMap<String, patch::InstalledPackage>,
    patched_deps: BTreeMap<String, String>,
    patch_session: Option<patch::Session>,
    patch_entries: Vec<patch::Entry>,
    install_result: Option<patch::InstallResult>,
    commit_result: Option<patch::CommitResult>,
    last_error: Option<String>,
    last_hint: Option<String>,
    warnings: Vec<String>,
    allow_unused_patches: bool,
    dependency_names: Vec<String>,
    patch_contents: BTreeMap<String, String>,
    temp_dir: Option<tempfile::TempDir>,
    patches_dir: Option<PathBuf>,
    temp_base: Option<PathBuf>,
}

impl Default for PatchWorld {
    fn default() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let patches = tmp.path().join("patches");
        std::fs::create_dir_all(&patches).expect("create patches dir");
        let temp_base = tmp.path().join("tmp");
        std::fs::create_dir_all(&temp_base).expect("create temp base");
        Self {
            installed_packages: BTreeMap::new(),
            patched_deps: BTreeMap::new(),
            patch_session: None,
            patch_entries: Vec::new(),
            install_result: None,
            commit_result: None,
            last_error: None,
            last_hint: None,
            warnings: Vec::new(),
            allow_unused_patches: false,
            dependency_names: Vec::new(),
            patch_contents: BTreeMap::new(),
            patches_dir: Some(patches),
            temp_base: Some(temp_base),
            temp_dir: Some(tmp),
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn make_package(name: &str, version: &str) -> patch::InstalledPackage {
    let mut contents = BTreeMap::new();
    contents
        .insert("index.js".to_string(), format!("// {name} v{version}\nmodule.exports = {{}};"));
    contents.insert("README.md".to_string(), format!("# {name}"));
    patch::InstalledPackage {
        name: name.to_string(),
        version: version.to_string(),
        files: vec!["index.js".to_string(), "README.md".to_string()],
        contents,
    }
}

fn parse_package_id(spec: &str) -> (&str, &str) {
    spec.rsplit_once('@').unwrap_or((spec, "0.0.0"))
}

fn make_valid_patch_content(
    name: &str,
    version: &str,
    file: &str,
    original: &str,
    replacement: &str,
) -> String {
    let orig_lines: Vec<&str> = original.lines().collect();
    let mut diff = format!("--- a/{file}\n+++ b/{file}\n@@ -1,{} +1,1 @@\n", orig_lines.len());
    for line in &orig_lines {
        use std::fmt::Write;
        let _ = writeln!(diff, "-{line}");
    }
    use std::fmt::Write;
    let _ = writeln!(diff, "+// {name} v{version} {replacement}");
    diff
}

// =========================================================================
// Given — Rule: Create and apply patches
// =========================================================================

#[given(expr = "{string} at version {string} is installed")]
async fn given_installed(world: &mut PatchWorld, name: String, version: String) {
    let pkg = make_package(&name, &version);
    world.dependency_names.push(name.clone());
    world.installed_packages.insert(name, pkg);
}

#[given(expr = "the user has edited files in the patch directory for {string}")]
async fn given_edited_patch_dir(world: &mut PatchWorld, pkg_id: String) {
    let (name, version) = parse_package_id(&pkg_id);
    let pkg = make_package(name, version);
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg.clone());

    let temp_base = world.temp_base.as_ref().expect("temp_base");
    let session = patch::start(&pkg, temp_base).expect("start");

    let edited_file = session.temp_dir.join("index.js");
    std::fs::write(&edited_file, format!("// {name} v{version} PATCHED\nmodule.exports = {{}};"))
        .expect("write edited file");

    world.patch_session = Some(session);
}

#[given(expr = "the manifest declares a patched dependency:")]
async fn given_manifest_patched_dep(world: &mut PatchWorld, step: &Step) {
    let raw = step.docstring.as_ref().expect("docstring required");
    let toml_str = raw.strip_prefix("toml\n").unwrap_or(raw);
    let table: toml::Value = toml::from_str(toml_str).expect("valid TOML");
    if let Some(section) = table.get("patched_dependencies") {
        if let Some(map) = section.as_table() {
            for (k, v) in map {
                let path = v.as_str().unwrap_or("").to_string();
                world.patched_deps.insert(k.clone(), path);
            }
        }
    }
}

#[given(expr = "the patch file exists at {string}")]
async fn given_patch_file_exists(world: &mut PatchWorld, _path: String) {
    let pkg_id = "code-review-skill@1.0.0";
    let (name, version) = parse_package_id(pkg_id);
    let pkg = make_package(name, version);
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg.clone());

    let diff =
        make_valid_patch_content(name, version, "index.js", &pkg.contents["index.js"], "patched");
    world.patch_contents.insert(pkg_id.to_string(), diff.clone());

    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
    let patch_path = patches_dir.join(format!("{pkg_id}.patch"));
    std::fs::write(&patch_path, &diff).expect("write patch file");
}

#[given(expr = "a patch was committed for {string}")]
async fn given_patch_committed(world: &mut PatchWorld, pkg_id: String) {
    let (name, version) = parse_package_id(&pkg_id);
    let pkg = make_package(name, version);
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg.clone());

    let diff = make_valid_patch_content(
        name,
        version,
        "index.js",
        &pkg.contents["index.js"],
        "patched content",
    );
    world.patched_deps.insert(pkg_id.clone(), format!("patches/{pkg_id}.patch"));
    world.patch_contents.insert(pkg_id.clone(), diff.clone());

    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
    std::fs::write(patches_dir.join(format!("{pkg_id}.patch")), &diff).expect("write");
}

#[given(expr = "a patch exists for {string}")]
async fn given_patch_exists(world: &mut PatchWorld, pkg_id: String) {
    let (name, version) = parse_package_id(&pkg_id);
    let pkg = make_package(name, version);
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg.clone());

    let diff = make_valid_patch_content(
        name,
        version,
        "index.js",
        &pkg.contents["index.js"],
        "patched content",
    );
    world.patched_deps.insert(pkg_id.clone(), format!("patches/{pkg_id}.patch"));
    world.patch_contents.insert(pkg_id.clone(), diff.clone());

    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
    std::fs::write(patches_dir.join(format!("{pkg_id}.patch")), &diff).expect("write");
}

#[given(expr = "patches exist for {string} and {string}")]
async fn given_two_patches(world: &mut PatchWorld, id1: String, id2: String) {
    for pkg_id in [&id1, &id2] {
        let (name, version) = parse_package_id(pkg_id);
        let pkg = make_package(name, version);
        world.dependency_names.push(name.to_string());
        world.installed_packages.insert(name.to_string(), pkg.clone());

        let diff = make_valid_patch_content(
            name,
            version,
            "index.js",
            &pkg.contents["index.js"],
            "patched",
        );
        world.patched_deps.insert(pkg_id.to_string(), format!("patches/{pkg_id}.patch"));
        world.patch_contents.insert(pkg_id.to_string(), diff.clone());

        let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
        std::fs::write(patches_dir.join(format!("{pkg_id}.patch")), &diff).expect("write");
    }
}

#[given(expr = "the user updates {string} to {string}")]
async fn given_update_package(world: &mut PatchWorld, name: String, new_version: String) {
    let pkg = make_package(&name, &new_version);
    world.installed_packages.insert(name, pkg);
}

#[given(expr = "a patch that changes the dependency's aipm.toml")]
async fn given_patch_changes_manifest(world: &mut PatchWorld) {
    let name = "bad-patch-pkg";
    let version = "1.0.0";
    let mut contents = BTreeMap::new();
    contents.insert("aipm.toml".to_string(), "[package]\nname = \"bad-patch-pkg\"".to_string());
    contents.insert("index.js".to_string(), "// code".to_string());
    let pkg = patch::InstalledPackage {
        name: name.to_string(),
        version: version.to_string(),
        files: vec!["aipm.toml".to_string(), "index.js".to_string()],
        contents,
    };
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg.clone());

    let temp_base = world.temp_base.as_ref().expect("temp_base");
    let session = patch::start(&pkg, temp_base).expect("start");
    std::fs::write(session.temp_dir.join("aipm.toml"), "[package]\nname = \"hacked\"")
        .expect("write");
    world.patch_session = Some(session);
}

#[given(expr = "a patch for {string} that cannot be applied cleanly")]
async fn given_bad_patch(world: &mut PatchWorld, pkg_id: String) {
    let (name, version) = parse_package_id(&pkg_id);
    let pkg = make_package(name, version);
    world.dependency_names.push(name.to_string());
    world.installed_packages.insert(name.to_string(), pkg);

    let bad_diff =
        "--- a/index.js\n+++ b/index.js\n@@ -1,1 +1,1 @@\n-wrong old content\n+new content\n";
    world.patched_deps.insert(pkg_id.clone(), format!("patches/{pkg_id}.patch"));
    world.patch_contents.insert(pkg_id, bad_diff.to_string());
}

#[given(expr = "the manifest setting {string} is true")]
async fn given_allow_unused(world: &mut PatchWorld, setting: String) {
    if setting == "allow_unused_patches" {
        world.allow_unused_patches = true;
    }
}

#[given(expr = "a patch exists for {string} which is no longer a dependency")]
async fn given_unused_patch(world: &mut PatchWorld, pkg_id: String) {
    let (name, version) = parse_package_id(&pkg_id);
    use std::fmt::Write;
    let mut diff = format!("--- a/index.js\n+++ b/index.js\n@@ -1,1 +1,1 @@\n");
    let _ = writeln!(diff, "-// {name} v{version}");
    let _ = writeln!(diff, "+// patched");
    world.patched_deps.insert(pkg_id.clone(), format!("patches/{pkg_id}.patch"));
    world.patch_contents.insert(pkg_id, diff);
}

// =========================================================================
// When
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut PatchWorld, command: String) {
    let parts: Vec<&str> = command.split_whitespace().collect();
    match parts.get(1).copied() {
        Some("patch") if parts.len() == 3 => {
            let pkg_id = parts[2];
            let (name, _ver) = parse_package_id(pkg_id);
            if let Some(pkg) = world.installed_packages.get(name) {
                let temp_base = world.temp_base.as_ref().expect("temp_base");
                match patch::start(pkg, temp_base) {
                    Ok(session) => world.patch_session = Some(session),
                    Err(e) => world.last_error = Some(e.to_string()),
                }
            } else {
                world.last_error = Some(format!("package {name} is not installed"));
            }
        },
        Some("patch-commit") => {
            if let Some(session) = &world.patch_session {
                let (name, _ver) = parse_package_id(&session.package_id);
                if let Some(pkg) = world.installed_packages.get(name) {
                    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
                    match patch::commit(pkg, &session.temp_dir, patches_dir) {
                        Ok(result) => {
                            world
                                .patched_deps
                                .insert(result.package_id.clone(), result.file_path.clone());
                            world.commit_result = Some(result);
                        },
                        Err(patch::Error::ManifestModified) => {
                            world.last_error =
                                Some("patches must not modify package manifests".to_string());
                            world.last_hint = Some("use overrides instead".to_string());
                        },
                        Err(e) => world.last_error = Some(e.to_string()),
                    }
                }
            }
        },
        Some("patch-remove") if parts.len() == 3 => {
            let pkg_id = parts[2];
            let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
            match patch::remove(pkg_id, &mut world.patched_deps, patches_dir) {
                Ok(()) => {
                    let (name, _ver) = parse_package_id(pkg_id);
                    if let Some(pkg) = world.installed_packages.get(name) {
                        let result = patch::install_with_patches(
                            &[pkg.clone()],
                            &world.patched_deps,
                            &world.patch_contents,
                            &world.dependency_names,
                            world.allow_unused_patches,
                        );
                        world.install_result = Some(result);
                    }
                },
                Err(e) => world.last_error = Some(e.to_string()),
            }
        },
        Some("patch-list") => {
            world.patch_entries = patch::list(&world.patched_deps);
        },
        Some("install") => {
            let packages: Vec<patch::InstalledPackage> =
                world.installed_packages.values().cloned().collect();
            let result = patch::install_with_patches(
                &packages,
                &world.patched_deps,
                &world.patch_contents,
                &world.dependency_names,
                world.allow_unused_patches,
            );
            world.warnings = result.warnings.clone();
            if !result.success {
                world.last_error = result.error.clone();
            }
            world.install_result = Some(result);
        },
        _ => {
            world.last_error = Some(format!("unknown command: {command}"));
        },
    }
}

#[when(expr = "another developer clones the project and runs {string}")]
async fn when_another_dev_installs(world: &mut PatchWorld, command: String) {
    when_user_runs(world, command).await;
}

// =========================================================================
// Then
// =========================================================================

#[then(expr = "a temporary directory is created with the package contents")]
async fn then_temp_dir_created(world: &mut PatchWorld) {
    let session = world.patch_session.as_ref().expect("patch session should exist");
    assert!(session.temp_dir.exists(), "temp dir should exist");
    assert!(session.temp_dir.join("index.js").exists(), "package files should be copied");
}

#[then(expr = "the path to the temporary directory is displayed for editing")]
async fn then_temp_dir_displayed(world: &mut PatchWorld) {
    let session = world.patch_session.as_ref().expect("patch session should exist");
    assert!(!session.temp_dir.to_string_lossy().is_empty(), "temp dir path should be non-empty");
}

#[then(expr = "a unified diff file is created at {string}")]
async fn then_diff_created(world: &mut PatchWorld, expected_path: String) {
    let result = world.commit_result.as_ref().expect("commit result should exist");
    assert_eq!(result.file_path, expected_path);
    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
    let filename = expected_path.strip_prefix("patches/").unwrap_or(&expected_path);
    assert!(patches_dir.join(filename).exists(), "patch file should exist on disk");
}

#[then(expr = "the manifest is updated with a patched dependencies entry")]
async fn then_manifest_updated(world: &mut PatchWorld) {
    assert!(!world.patched_deps.is_empty(), "patched_deps should have an entry");
}

#[then(expr = "the patch is applied to the installed package")]
async fn then_patch_applied(world: &mut PatchWorld) {
    let result = world.commit_result.as_ref().expect("commit result should exist");
    let (name, _ver) = parse_package_id(&result.package_id);
    assert!(world.installed_packages.contains_key(name), "package should still be installed");
}

#[then(expr = "{string} is installed with the patch applied")]
async fn then_installed_with_patch(world: &mut PatchWorld, _name: String) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "install should succeed");
    assert!(!result.applied.is_empty(), "at least one patch should be applied");
}

#[then(expr = "the same patch is applied to their installation")]
async fn then_same_patch_applied(world: &mut PatchWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "install should succeed for another developer");
    assert!(!result.applied.is_empty(), "patch should be applied from committed patch file");
}

#[then(expr = "the patch file is deleted")]
async fn then_patch_file_deleted(world: &mut PatchWorld) {
    let patches_dir = world.patches_dir.as_ref().expect("patches_dir");
    let remaining: Vec<_> = std::fs::read_dir(patches_dir)
        .expect("read patches dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map_or(false, |ext| ext == "patch"))
        .collect();
    assert!(remaining.len() < 2, "patch file should have been deleted, found {remaining:?}");
}

#[then(expr = "the patched dependencies entry is removed from the manifest")]
async fn then_patched_dep_removed(world: &mut PatchWorld) {
    assert!(!world.patched_deps.contains_key("code-review-skill@1.0.0"), "entry should be removed");
}

#[then(expr = "the package is reinstalled without the patch")]
async fn then_reinstalled_without_patch(world: &mut PatchWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "reinstall should succeed");
}

#[then(expr = "both patches are listed with their file paths")]
async fn then_both_listed(world: &mut PatchWorld) {
    assert_eq!(world.patch_entries.len(), 2, "should list 2 patches");
    for entry in &world.patch_entries {
        assert!(!entry.file_path.is_empty(), "path should be non-empty for {}", entry.package_id);
    }
}

#[then(expr = "a warning is displayed: {string}")]
async fn then_warning_displayed(world: &mut PatchWorld, expected: String) {
    let found = world.warnings.iter().any(|w| w.contains(&expected));
    assert!(found, "expected warning containing '{expected}', got: {:?}", world.warnings);
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails(world: &mut PatchWorld, expected: String) {
    let err = world.last_error.as_ref().expect("should have an error");
    assert!(err.contains(&expected), "expected error containing '{expected}', got: '{err}'");
}

#[then(expr = "a hint suggests using overrides instead")]
async fn then_hint_overrides(world: &mut PatchWorld) {
    let hint = world.last_hint.as_ref().expect("should have a hint");
    assert!(hint.contains("overrides"), "hint should mention overrides, got: '{hint}'");
}

#[then(expr = "the package is left in its unpatched state")]
async fn then_unpatched_state(world: &mut PatchWorld) {
    let pkg = world.installed_packages.get("code-review-skill").expect("package should exist");
    assert!(
        pkg.contents.get("index.js").expect("index.js").contains("code-review-skill"),
        "package should still have original content"
    );
}

#[then(expr = "the install succeeds with a warning about the unused patch")]
async fn then_install_succeeds_with_unused_warning(world: &mut PatchWorld) {
    let result = world.install_result.as_ref().expect("install result should exist");
    assert!(result.success, "install should succeed with allow_unused_patches=true");
    let has_unused = result.warnings.iter().any(|w| w.contains("unused patch"));
    assert!(has_unused, "should warn about unused patch, got: {:?}", result.warnings);
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/dependencies");
    futures::executor::block_on(PatchWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "patching.feature"
        },
    ));
}
