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

use cucumber::gherkin;
use cucumber::{given, then, when, World};
use libaipm::patch::{self, InstalledPackage};

#[derive(Debug, Default, World)]
pub struct PatchWorld {
    installed: BTreeMap<String, InstalledPackage>,
    installed_versions: BTreeMap<String, String>,
    patch_session: Option<patch::Session>,
    patched_deps: BTreeMap<String, String>,
    patch_files: BTreeMap<PathBuf, Vec<u8>>,
    output: Vec<String>,
    last_error: Option<String>,
    warnings: Vec<patch::Warning>,
    install_succeeded: bool,
    temp_root: Option<tempfile::TempDir>,
    package_patched: BTreeMap<String, bool>,
    allow_unused_patches: bool,
    installed_files: BTreeMap<String, BTreeMap<PathBuf, Vec<u8>>>,
}

fn dep_id(name: &str, version: &str) -> String {
    format!("{name}@{version}")
}

fn default_package(name: &str, version: &str) -> InstalledPackage {
    let mut files = BTreeMap::new();
    files.insert(
        PathBuf::from("index.js"),
        format!("// {name} v{version}\nmodule.exports = {{}};").into_bytes(),
    );
    files.insert(
        PathBuf::from("aipm.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"{version}\"").into_bytes(),
    );
    InstalledPackage { name: name.to_string(), version: version.to_string(), files }
}

fn ensure_temp_root(world: &mut PatchWorld) -> PathBuf {
    if world.temp_root.is_none() {
        world.temp_root = Some(tempfile::TempDir::new().expect("create temp dir"));
    }
    world.temp_root.as_ref().expect("temp root").path().to_path_buf()
}

fn ensure_installed(world: &mut PatchWorld, id: &str) {
    if !world.installed.contains_key(id) {
        if let Some(at) = id.rfind('@') {
            let name = &id[..at];
            let ver = &id[at + 1..];
            let pkg = default_package(name, ver);
            world.installed.insert(id.to_string(), pkg);
            world.installed_versions.insert(name.to_string(), ver.to_string());
        }
    }
}

fn sample_patch_content() -> Vec<u8> {
    b"--- a/index.js\n+++ b/index.js\n\
        -// code-review-skill v1.0.0\n\
        -module.exports = {};\n\
        +// patched code-review-skill@1.0.0\n\
        +module.exports = { patched: true };\n"
        .to_vec()
}

// =========================================================================
// GIVEN
// =========================================================================

#[given(expr = "{string} at version {string} is installed")]
async fn given_installed(world: &mut PatchWorld, name: String, version: String) {
    let pkg = default_package(&name, &version);
    let id = dep_id(&name, &version);
    world.installed.insert(id, pkg);
    world.installed_versions.insert(name.clone(), version);
    world.package_patched.insert(name, false);
}

#[given(expr = "the user has edited files in the patch directory for {string}")]
async fn given_user_edited_patch_dir(world: &mut PatchWorld, id: String) {
    ensure_installed(world, &id);
    let pkg = world.installed.get(&id).expect("package must be installed").clone();
    let temp_root = ensure_temp_root(world);
    let session = patch::start(&temp_root, &pkg).expect("start_patch");
    let edit_path = session.temp_dir.join("index.js");
    std::fs::write(&edit_path, format!("// patched {id}\nmodule.exports = {{ patched: true }};"))
        .expect("write edited file");
    world.patch_session = Some(session);
}

#[given(expr = "the manifest declares a patched dependency:")]
async fn given_manifest_patched_dep(world: &mut PatchWorld, step: &gherkin::Step) {
    let _ = step;
    world.patched_deps.insert(
        "code-review-skill@1.0.0".to_string(),
        "patches/code-review-skill@1.0.0.patch".to_string(),
    );
    ensure_installed(world, "code-review-skill@1.0.0");
}

#[given(expr = "the patch file exists at {string}")]
async fn given_patch_file_exists(world: &mut PatchWorld, path: String) {
    world.patch_files.insert(PathBuf::from(path), sample_patch_content());
}

#[given(expr = "a patch was committed for {string}")]
async fn given_patch_committed(world: &mut PatchWorld, id: String) {
    let patch_path = format!("patches/{id}.patch");
    world.patch_files.insert(PathBuf::from(&patch_path), sample_patch_content());
    world.patched_deps.insert(id.clone(), patch_path);
    ensure_installed(world, &id);
}

#[given(expr = "a patch exists for {string}")]
async fn given_patch_exists(world: &mut PatchWorld, id: String) {
    let patch_path = format!("patches/{id}.patch");
    world.patch_files.insert(PathBuf::from(&patch_path), sample_patch_content());
    world.patched_deps.insert(id.clone(), patch_path);
    ensure_installed(world, &id);
    if let Some(at) = id.rfind('@') {
        world.package_patched.insert(id[..at].to_string(), false);
    }
}

#[given(expr = "patches exist for {string} and {string}")]
async fn given_patches_exist_two(world: &mut PatchWorld, id1: String, id2: String) {
    for id in [&id1, &id2] {
        let patch_path = format!("patches/{id}.patch");
        let patch_content =
            format!("--- a/index.js\n+++ b/index.js\n-// original\n+// patched {id}\n");
        world.patch_files.insert(PathBuf::from(&patch_path), patch_content.into_bytes());
        world.patched_deps.insert(id.clone(), patch_path);
        ensure_installed(world, id);
    }
}

#[given(expr = "the user updates {string} to {string}")]
async fn given_user_updates(world: &mut PatchWorld, name: String, new_version: String) {
    let pkg = default_package(&name, &new_version);
    let new_id = dep_id(&name, &new_version);
    let old_id = world.installed_versions.get(&name).map(|v| dep_id(&name, v));
    if let Some(ref oid) = old_id {
        world.installed.remove(oid);
    }
    world.installed.insert(new_id, pkg);
    world.installed_versions.insert(name, new_version);
}

#[given(expr = "a patch that changes the dependency's aipm.toml")]
async fn given_patch_changes_manifest(world: &mut PatchWorld) {
    let pkg = default_package("code-review-skill", "1.0.0");
    let id = "code-review-skill@1.0.0".to_string();
    world.installed.insert(id, pkg.clone());
    world.installed_versions.insert("code-review-skill".to_string(), "1.0.0".to_string());
    let temp_root = ensure_temp_root(world);
    let session = patch::start(&temp_root, &pkg).expect("start_patch");
    let manifest_path = session.temp_dir.join("aipm.toml");
    std::fs::write(&manifest_path, "[package]\nname = \"hacked\"\nversion = \"9.9.9\"")
        .expect("write modified manifest");
    world.patch_session = Some(session);
}

#[given(expr = "a patch for {string} that cannot be applied cleanly")]
async fn given_bad_patch(world: &mut PatchWorld, id: String) {
    let patch_path = format!("patches/{id}.patch");
    let patch_content = b"--- a/index.js\n+++ b/index.js\n\
        -this line does not exist in the original file\n\
        +replacement line\n";
    world.patch_files.insert(PathBuf::from(&patch_path), patch_content.to_vec());
    world.patched_deps.insert(id.clone(), patch_path);
    ensure_installed(world, &id);
    if let Some(at) = id.rfind('@') {
        world.package_patched.insert(id[..at].to_string(), false);
    }
}

#[given(expr = "the manifest setting {string} is true")]
async fn given_allow_unused(world: &mut PatchWorld, _setting: String) {
    world.allow_unused_patches = true;
}

#[given(expr = "a patch exists for {string} which is no longer a dependency")]
async fn given_patch_for_removed_dep(world: &mut PatchWorld, id: String) {
    let patch_path = format!("patches/{id}.patch");
    let patch_content = b"--- a/index.js\n+++ b/index.js\n-old\n+new\n";
    world.patch_files.insert(PathBuf::from(&patch_path), patch_content.to_vec());
    world.patched_deps.insert(id, patch_path);
}

// =========================================================================
// WHEN
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut PatchWorld, cmd: String) {
    world.output.clear();
    world.last_error = None;
    world.warnings.clear();

    let parts: Vec<&str> = cmd.split_whitespace().collect();

    match parts.get(1).copied() {
        Some("patch-commit") => {
            let session = world.patch_session.take().expect("no active patch session");
            let original =
                world.installed.get(&session.dep_id).expect("original package must exist").clone();

            match patch::commit(&session.temp_dir, &original) {
                Ok(diff) => {
                    let patch_path = format!("patches/{}.patch", session.dep_id);
                    world.patch_files.insert(PathBuf::from(&patch_path), diff.clone());
                    world.patched_deps.insert(session.dep_id.clone(), patch_path);

                    if let Ok(patched_files) = patch::apply(&original.files, &diff, &session.dep_id)
                    {
                        world.installed_files.insert(session.dep_id.clone(), patched_files);
                        world.package_patched.insert(original.name.clone(), true);
                    }

                    world.output.push(format!("Patch created: patches/{}.patch", session.dep_id));
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                    if matches!(e, patch::Error::ManifestModified) {
                        world.output.push(
                            "hint: use overrides instead of patching the manifest".to_string(),
                        );
                    }
                },
            }
        },
        Some("patch-remove") => {
            let dep_id_arg = parts.get(2).expect("missing dep id").to_string();
            match patch::remove(&world.patched_deps, &dep_id_arg) {
                Ok(new_deps) => {
                    if let Some(path) = world.patched_deps.get(&dep_id_arg) {
                        world.patch_files.remove(&PathBuf::from(path));
                    }
                    world.patched_deps = new_deps;

                    if let Some(at) = dep_id_arg.rfind('@') {
                        let name = &dep_id_arg[..at];
                        let ver = &dep_id_arg[at + 1..];
                        let pkg = default_package(name, ver);
                        world.installed_files.insert(dep_id_arg.clone(), pkg.files);
                        world.package_patched.insert(name.to_string(), false);
                    }

                    world.output.push(format!("Patch removed for {dep_id_arg}"));
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                },
            }
        },
        Some("patch-list") => {
            let entries = patch::list(&world.patched_deps);
            for entry in &entries {
                world.output.push(format!("{} -> {}", entry.dep_id, entry.patch_path.display()));
            }
        },
        Some("patch") => {
            let dep_id_arg = parts.get(2).expect("missing dep id").to_string();
            let pkg = world.installed.get(&dep_id_arg).cloned();
            if let Some(pkg) = pkg {
                let temp_root = ensure_temp_root(world);
                match patch::start(&temp_root, &pkg) {
                    Ok(session) => {
                        world
                            .output
                            .push(format!("Editable directory: {}", session.temp_dir.display()));
                        world.patch_session = Some(session);
                    },
                    Err(e) => {
                        world.last_error = Some(e.to_string());
                    },
                }
            } else {
                world.last_error = Some(format!("dependency {dep_id_arg} is not installed"));
            }
        },
        Some("install") | None if cmd.contains("install") => {
            world.install_succeeded = true;

            let warnings = patch::check_warnings(
                &world.patched_deps,
                &world.installed_versions,
                world.allow_unused_patches,
            );
            world.warnings = warnings;

            let patched_deps_snapshot: Vec<(String, String)> =
                world.patched_deps.iter().map(|(k, v)| (k.clone(), v.clone())).collect();

            for (patch_dep_id, patch_path) in &patched_deps_snapshot {
                let patch_content = world.patch_files.get(&PathBuf::from(patch_path)).cloned();
                let pkg = world.installed.get(patch_dep_id).cloned();

                if let (Some(content), Some(pkg)) = (patch_content, pkg) {
                    match patch::apply(&pkg.files, &content, patch_dep_id) {
                        Ok(patched_files) => {
                            world.installed_files.insert(patch_dep_id.clone(), patched_files);
                            world.package_patched.insert(pkg.name.clone(), true);
                        },
                        Err(e) => {
                            world.last_error = Some(e.to_string());
                            world.install_succeeded = false;
                            world.package_patched.insert(pkg.name.clone(), false);
                        },
                    }
                }
            }
        },
        _ => {
            world.last_error = Some(format!("unknown command: {cmd}"));
        },
    }
}

#[when(expr = "another developer clones the project and runs {string}")]
async fn when_another_dev_clones_and_installs(world: &mut PatchWorld, cmd: String) {
    world.installed_files.clear();
    for v in world.package_patched.values_mut() {
        *v = false;
    }
    when_user_runs(world, cmd).await;
}

// =========================================================================
// THEN
// =========================================================================

#[then("a temporary directory is created with the package contents")]
async fn then_temp_dir_created(world: &mut PatchWorld) {
    let session = world.patch_session.as_ref().expect("patch session should exist");
    assert!(session.temp_dir.exists(), "temp dir should exist");
    let entries: Vec<_> = std::fs::read_dir(&session.temp_dir).expect("read temp dir").collect();
    assert!(!entries.is_empty(), "temp dir should contain files");
}

#[then("the path to the temporary directory is displayed for editing")]
async fn then_temp_dir_displayed(world: &mut PatchWorld) {
    assert!(
        world.output.iter().any(|l| l.contains("Editable directory:")),
        "output should show temp directory path, got: {:?}",
        world.output
    );
}

#[then(expr = "a unified diff file is created at {string}")]
async fn then_diff_created(world: &mut PatchWorld, path: String) {
    let pb = PathBuf::from(&path);
    assert!(world.patch_files.contains_key(&pb), "patch file should exist at {path}");
    let content = world.patch_files.get(&pb).expect("patch content");
    assert!(!content.is_empty(), "patch file should not be empty");
}

#[then("the manifest is updated with a patched dependencies entry")]
async fn then_manifest_updated(world: &mut PatchWorld) {
    assert!(!world.patched_deps.is_empty(), "patched_dependencies should have entries");
}

#[then("the patch is applied to the installed package")]
async fn then_patch_applied(world: &mut PatchWorld) {
    assert!(world.package_patched.values().any(|&v| v), "at least one package should be patched");
}

#[then(expr = "{string} is installed with the patch applied")]
async fn then_installed_with_patch(world: &mut PatchWorld, name: String) {
    assert!(
        world.package_patched.get(&name).copied().unwrap_or(false),
        "{name} should be installed with patch applied"
    );
}

#[then("the same patch is applied to their installation")]
async fn then_same_patch_applied(world: &mut PatchWorld) {
    assert!(
        world.package_patched.values().any(|&v| v),
        "patch should be applied after clone + install"
    );
}

#[then("the patch file is deleted")]
async fn then_patch_file_deleted(world: &mut PatchWorld) {
    assert!(
        world.output.iter().any(|l| l.contains("Patch removed")),
        "should output patch removed message"
    );
}

#[then("the patched dependencies entry is removed from the manifest")]
async fn then_patched_dep_removed(world: &mut PatchWorld) {
    assert!(
        !world.patched_deps.contains_key("code-review-skill@1.0.0"),
        "patched_dependencies should not contain the removed entry"
    );
}

#[then("the package is reinstalled without the patch")]
async fn then_reinstalled_without_patch(world: &mut PatchWorld) {
    assert!(
        !world.package_patched.get("code-review-skill").copied().unwrap_or(true),
        "package should be in unpatched state after removal"
    );
}

#[then("both patches are listed with their file paths")]
async fn then_both_patches_listed(world: &mut PatchWorld) {
    assert!(world.output.len() >= 2, "should list at least 2 patches, got: {:?}", world.output);
    for line in &world.output {
        assert!(line.contains("->"), "each line should show dep -> path: {line}");
    }
}

#[then(expr = "a warning is displayed: {string}")]
async fn then_warning_displayed(world: &mut PatchWorld, expected: String) {
    let has_warning = world.warnings.iter().any(|w| match w {
        patch::Warning::Obsolete { patch_dep_id, installed_version } => {
            expected.contains(patch_dep_id) || expected.contains(installed_version)
        },
        patch::Warning::Unused { dep_id } => expected.contains(dep_id),
    });
    assert!(has_warning, "expected warning containing '{expected}', got: {:?}", world.warnings);
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut PatchWorld, msg: String) {
    let err = world.last_error.as_ref().expect("command should have failed");
    assert!(err.contains(&msg), "error should contain '{msg}', got: '{err}'");
}

#[then("a hint suggests using overrides instead")]
async fn then_hint_overrides(world: &mut PatchWorld) {
    assert!(
        world.output.iter().any(|l| l.contains("overrides")),
        "should hint about using overrides: {:?}",
        world.output
    );
}

#[then("the package is left in its unpatched state")]
async fn then_package_unpatched(world: &mut PatchWorld) {
    assert!(
        !world.package_patched.get("code-review-skill").copied().unwrap_or(true),
        "package should remain unpatched after failed apply"
    );
}

#[then("the install succeeds with a warning about the unused patch")]
async fn then_install_succeeds_with_unused_warning(world: &mut PatchWorld) {
    assert!(world.install_succeeded, "install should succeed");
    let has_unused = world.warnings.iter().any(|w| matches!(w, patch::Warning::Unused { .. }));
    assert!(has_unused, "should have an unused patch warning, got: {:?}", world.warnings);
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
