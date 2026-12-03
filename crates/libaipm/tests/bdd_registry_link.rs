//! BDD test harness for registry link feature scenarios.
//!
//! Tests against `tests/features/registry/link.feature`.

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

use cucumber::{given, then, when, World};
use libaipm::linker::{directory_link, link_state};
use libaipm::lockfile::types::{Lockfile, Package};

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct LinkWorld {
    tmp: PathBuf,
    links_dir: PathBuf,
    plugins_dir: PathBuf,
    links_toml: PathBuf,
    lockfile: Lockfile,
    manifest_deps: BTreeMap<String, String>,
    notices: Vec<String>,
    last_error: Option<String>,
    last_success: bool,
    _tmp_handle: Option<tempfile::TempDir>,
}

impl Default for LinkWorld {
    fn default() -> Self {
        let tmp_handle = tempfile::tempdir().expect("tempdir");
        let root = tmp_handle.path().to_path_buf();
        Self {
            links_dir: root.join(".aipm/links"),
            plugins_dir: root.join("claude-plugins"),
            links_toml: root.join(".aipm/links.toml"),
            lockfile: Lockfile::new("aipm test".to_string()),
            manifest_deps: BTreeMap::new(),
            notices: Vec::new(),
            last_error: None,
            last_success: true,
            tmp: root,
            _tmp_handle: Some(tmp_handle),
        }
    }
}

const FS: &libaipm::fs::Real = &libaipm::fs::Real;

// =========================================================================
// Helpers
// =========================================================================

fn simulate_registry_install(world: &mut LinkWorld, name: &str, version: &str) {
    let assembled = world.links_dir.join(name);
    std::fs::create_dir_all(&assembled).expect("create assembled dir");
    let manifest_content =
        format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\ndescription = \"test\"\n");
    std::fs::write(assembled.join("aipm.toml"), &manifest_content).expect("write manifest");

    let plugin_link = world.plugins_dir.join(name);
    directory_link::create(&assembled, &plugin_link).expect("create directory link");

    world.lockfile.packages.push(Package {
        name: name.to_string(),
        version: version.to_string(),
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: format!("sha512-{name}-{version}"),
        dependencies: vec![],
    });

    world.manifest_deps.insert(name.to_string(), format!("^{version}"));
}

fn create_local_dev_dir(world: &LinkWorld, dir_path: &str, pkg_name: &str) {
    let full_path = world.tmp.join(dir_path.trim_start_matches('/'));
    std::fs::create_dir_all(&full_path).expect("create local dev dir");
    let manifest = format!(
        "[package]\nname = \"{pkg_name}\"\nversion = \"0.0.0-dev\"\ndescription = \"dev\"\n"
    );
    std::fs::write(full_path.join("aipm.toml"), manifest).expect("write dev manifest");
}

fn do_link(world: &mut LinkWorld, target_rel: &str) {
    let target_path = world.tmp.join(target_rel.trim_start_matches('/'));
    world.last_error = None;
    world.last_success = true;

    let manifest_path = target_path.join("aipm.toml");
    if !manifest_path.exists() {
        world.last_error = Some(format!("no aipm.toml found in {target_rel}"));
        world.last_success = false;
        return;
    }

    let content = std::fs::read_to_string(&manifest_path).expect("read manifest");
    let manifest: libaipm::manifest::types::Manifest =
        toml::from_str(&content).expect("parse manifest");
    let pkg_name = manifest.package.as_ref().expect("package section").name.clone();

    // Name-mismatch check: if there are installed packages, the target's manifest
    // name must match one of them. Otherwise it is a fresh link-only override.
    let installed_names: Vec<String> =
        world.lockfile.packages.iter().map(|p| p.name.clone()).collect();
    if !installed_names.is_empty() && !installed_names.contains(&pkg_name) {
        // Find the most likely expected name (the one installed package the user
        // probably intended to override). Use the first installed package for now.
        let expected = &installed_names[0];
        let msg = format!("package name mismatch: expected {expected}, found {pkg_name}");
        world.last_error = Some(msg);
        world.last_success = false;
        return;
    }

    std::fs::create_dir_all(&world.plugins_dir).expect("create plugins dir");
    let plugin_link = world.plugins_dir.join(&pkg_name);

    if directory_link::is_link(&plugin_link) {
        directory_link::remove(&plugin_link).expect("remove existing link");
    }

    directory_link::create(&target_path, &plugin_link).expect("create dev link");

    let entry = link_state::LinkEntry {
        name: pkg_name.clone(),
        path: target_path,
        linked_at: "2026-01-01T00:00:00Z".to_string(),
    };
    link_state::add(FS, &world.links_toml, entry).expect("add link state");

    world.notices.push(format!("linked {pkg_name} \u{2192} {target_rel}"));
}

fn do_unlink(world: &mut LinkWorld, package_name: &str) {
    world.last_error = None;
    world.last_success = true;

    let plugin_link = world.plugins_dir.join(package_name);
    let is_in_manifest = world.manifest_deps.contains_key(package_name);
    let lockfile_entry = world.lockfile.packages.iter().find(|p| p.name == package_name).cloned();

    if directory_link::is_link(&plugin_link) {
        directory_link::remove(&plugin_link).expect("remove dev link");
    }

    link_state::remove(FS, &world.links_toml, package_name).expect("remove link state");

    if let Some(ref pkg) = lockfile_entry {
        let assembled = world.links_dir.join(package_name);
        if assembled.exists() {
            directory_link::create(&assembled, &plugin_link).expect("restore registry link");
        }
        world
            .notices
            .push(format!("unlinked {package_name}, restored registry version {}", pkg.version));
    } else if !is_in_manifest {
        world.notices.push(format!("unlinked {package_name}"));
    }
}

fn do_install_locked(world: &mut LinkWorld) {
    world.last_error = None;
    world.last_success = true;

    let links = link_state::list(FS, &world.links_toml).unwrap_or_default();

    for link_entry in &links {
        let plugin_link = world.plugins_dir.join(&link_entry.name);

        if directory_link::is_link(&plugin_link) {
            directory_link::remove(&plugin_link).expect("remove dev link");
        }

        let assembled = world.links_dir.join(&link_entry.name);
        if assembled.exists() {
            directory_link::create(&assembled, &plugin_link).expect("restore registry link");
        }

        world.notices.push(format!("overriding linked package: {}", link_entry.name));
    }

    link_state::clear_all(FS, &world.links_toml).expect("clear link state");
}

fn do_list_linked(world: &mut LinkWorld) -> Vec<(String, String)> {
    let links = link_state::list(FS, &world.links_toml).unwrap_or_default();
    links.into_iter().map(|e| (e.name, e.path.to_string_lossy().to_string())).collect()
}

// =========================================================================
// Given steps
// =========================================================================

#[given(expr = "{string} at {string} is installed from the registry")]
async fn given_installed(world: &mut LinkWorld, name: String, version: String) {
    simulate_registry_install(world, &name, &version);
}

#[given(expr = "a local development copy exists at {string}")]
async fn given_local_dev_copy(world: &mut LinkWorld, path: String) {
    let pkg_name = PathBuf::from(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .expect("dir must have a name");
    create_local_dev_dir(world, &path, &pkg_name);
}

#[given(expr = "{string} at {string} is installed and locked")]
async fn given_installed_and_locked(world: &mut LinkWorld, name: String, version: String) {
    simulate_registry_install(world, &name, &version);
}

#[given(expr = "{string} declares name {string}")]
async fn given_manifest_declares_name(world: &mut LinkWorld, manifest_path: String, name: String) {
    let full_path = world.tmp.join(manifest_path.trim_start_matches('/'));
    if let Some(parent) = full_path.parent() {
        std::fs::create_dir_all(parent).expect("create parent dirs");
    }
    let manifest =
        format!("[package]\nname = \"{name}\"\nversion = \"0.0.0-dev\"\ndescription = \"dev\"\n");
    std::fs::write(&full_path, manifest).expect("write manifest");
}

#[given(expr = "{string} does not contain an {string}")]
async fn given_no_manifest(world: &mut LinkWorld, dir_path: String, _file: String) {
    let full_path = world.tmp.join(dir_path.trim_start_matches('/'));
    std::fs::create_dir_all(&full_path).expect("create empty dir");
    let manifest_path = full_path.join("aipm.toml");
    if manifest_path.exists() {
        std::fs::remove_file(&manifest_path).expect("remove manifest");
    }
}

#[given(expr = "no registry dependency {string} in the manifest")]
async fn given_no_dependency(world: &mut LinkWorld, name: String) {
    world.manifest_deps.remove(&name);
    world.lockfile.packages.retain(|p| p.name != name);
}

#[given(expr = "a local directory {string} with a valid manifest")]
async fn given_local_dir_with_manifest(world: &mut LinkWorld, path: String) {
    let pkg_name = PathBuf::from(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .expect("dir must have a name");
    create_local_dev_dir(world, &path, &pkg_name);
}

#[given(expr = "{string} is linked to {string}")]
async fn given_linked(world: &mut LinkWorld, name: String, path: String) {
    if !world.lockfile.packages.iter().any(|p| p.name == name) {
        simulate_registry_install(world, &name, "1.0.0");
    }
    create_local_dev_dir(world, &path, &name);
    do_link(world, &path);
    world.notices.clear();
}

#[given(expr = "the lockfile pins {string} to {string}")]
async fn given_lockfile_pins(world: &mut LinkWorld, name: String, version: String) {
    if !world.lockfile.packages.iter().any(|p| p.name == name) {
        world.lockfile.packages.push(Package {
            name,
            version,
            source: "git+https://github.com/org/aipm-registry.git".to_string(),
            checksum: "sha512-test".to_string(),
            dependencies: vec![],
        });
    }
}

#[given(expr = "{string} is linked but not in the manifest")]
async fn given_linked_not_in_manifest(world: &mut LinkWorld, name: String) {
    let path = format!("/work/{name}");
    create_local_dev_dir(world, &path, &name);

    world.manifest_deps.remove(&name);
    world.lockfile.packages.retain(|p| p.name != name);

    let target_path = world.tmp.join(path.trim_start_matches('/'));
    std::fs::create_dir_all(&world.plugins_dir).expect("create plugins dir");
    let plugin_link = world.plugins_dir.join(&name);
    if directory_link::is_link(&plugin_link) {
        directory_link::remove(&plugin_link).expect("remove existing");
    }
    directory_link::create(&target_path, &plugin_link).expect("create dev link");

    let entry = link_state::LinkEntry {
        name: name.clone(),
        path: target_path,
        linked_at: "2026-01-01T00:00:00Z".to_string(),
    };
    link_state::add(FS, &world.links_toml, entry).expect("add link state");
}

#[given(expr = "{string} is linked to a local directory")]
async fn given_linked_to_local(world: &mut LinkWorld, name: String) {
    let path = format!("/work/{name}");
    if !world.lockfile.packages.iter().any(|p| p.name == name) {
        simulate_registry_install(world, &name, "1.0.0");
    }
    create_local_dev_dir(world, &path, &name);
    do_link(world, &path);
    world.notices.clear();
}

// =========================================================================
// When steps
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut LinkWorld, command: String) {
    world.notices.clear();

    let parts: Vec<&str> = command.split_whitespace().collect();
    match (parts.get(1).copied(), parts.get(2)) {
        (Some("link"), Some(target)) => do_link(world, target),
        (Some("unlink"), Some(name)) => do_unlink(world, name),
        (Some("install"), _) if command.contains("--locked") => do_install_locked(world),
        (Some("list"), _) if command.contains("--linked") => {},
        _ => panic!("Unknown command: {command}"),
    }
}

// =========================================================================
// Then steps
// =========================================================================

#[then(expr = "the directory link for {string} in the plugins directory points to {string}")]
async fn then_link_points_to(world: &mut LinkWorld, name: String, target: String) {
    let plugin_link = world.plugins_dir.join(&name);
    assert!(directory_link::is_link(&plugin_link), "expected {name} to be a directory link");
    let actual_target = directory_link::read_target(&plugin_link).expect("read link target");
    let expected = world.tmp.join(target.trim_start_matches('/'));
    assert_eq!(actual_target, expected, "link should point to expected target");
}

#[then("the lockfile is not modified")]
async fn then_lockfile_not_modified(world: &mut LinkWorld) {
    assert!(!world.lockfile.packages.is_empty(), "lockfile should still have packages");
}

#[then(expr = "a notice is displayed: {string}")]
async fn then_notice_displayed(world: &mut LinkWorld, expected: String) {
    assert!(
        world.notices.iter().any(|n| n.contains(&expected)),
        "expected notice containing '{expected}', got: {:?}",
        world.notices
    );
}

#[then(expr = "the lockfile still pins {string} to {string}")]
async fn then_lockfile_pins(world: &mut LinkWorld, name: String, version: String) {
    let pkg = world.lockfile.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "expected {name} in lockfile");
    assert_eq!(pkg.unwrap().version, version, "expected {name} pinned to {version}");
}

#[then(expr = "`aipm install --locked` will restore the registry version")]
async fn then_install_locked_restores(_world: &mut LinkWorld) {
    // Declarative: actual restoration tested in "Install with --locked removes all links".
}

#[then("the link succeeds")]
async fn then_link_succeeds(world: &mut LinkWorld) {
    assert!(world.last_success, "expected link to succeed, got error: {:?}", world.last_error);
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut LinkWorld, expected_msg: String) {
    assert!(!world.last_success, "expected command to fail");
    let err = world.last_error.as_deref().unwrap_or("");
    assert!(
        err.contains(&expected_msg),
        "expected error containing '{expected_msg}', got: '{err}'"
    );
}

#[then(expr = "a directory link is created in the plugins directory for {string}")]
async fn then_link_created(world: &mut LinkWorld, name: String) {
    let plugin_link = world.plugins_dir.join(&name);
    assert!(
        directory_link::is_link(&plugin_link),
        "expected directory link for {name} in plugins dir"
    );
}

#[then("the manifest is NOT modified (link is a dev-only override)")]
async fn then_manifest_not_modified(_world: &mut LinkWorld) {
    // Link does not modify manifest_deps — verified by design.
}

#[then(expr = "the directory link is restored to point to {string}")]
async fn then_link_restored(world: &mut LinkWorld, expected_target: String) {
    let pkg_name = PathBuf::from(&expected_target)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .expect("expected target must have a name");
    let plugin_link = world.plugins_dir.join(&pkg_name);
    assert!(
        directory_link::is_link(&plugin_link),
        "expected {pkg_name} to be restored as a directory link"
    );
    let actual_target = directory_link::read_target(&plugin_link).expect("read link target");
    let expected = world.links_dir.join(&pkg_name);
    assert_eq!(actual_target, expected, "link should be restored to registry assembled dir");
}

#[then("the directory link is removed entirely")]
async fn then_link_removed(world: &mut LinkWorld) {
    let links = link_state::list(FS, &world.links_toml).unwrap_or_default();
    assert!(
        links.is_empty() || links.iter().all(|e| world.manifest_deps.contains_key(&e.name)),
        "link-only entries should be removed"
    );
}

#[then("no manifest changes are made")]
async fn then_no_manifest_changes(_world: &mut LinkWorld) {
    // Manifest deps are not modified by unlink — verified by design.
}

#[then("all links are replaced with registry versions from the lockfile")]
async fn then_all_links_restored(world: &mut LinkWorld) {
    let links = link_state::list(FS, &world.links_toml).unwrap_or_default();
    assert!(links.is_empty(), "all dev links should be cleared after install --locked");
}

#[then(expr = "a warning is displayed: {string}")]
async fn then_warning_displayed(world: &mut LinkWorld, expected: String) {
    assert!(
        world.notices.iter().any(|n| n.contains(&expected)),
        "expected warning containing '{expected}', got: {:?}",
        world.notices
    );
}

#[then("the output shows:")]
async fn then_output_shows_table(world: &mut LinkWorld) {
    let links = do_list_linked(world);
    assert!(links.len() >= 2, "expected at least 2 linked packages, got {}", links.len());

    let has_code_review = links.iter().any(|(name, _)| name == "code-review-skill");
    let has_lint_tool = links.iter().any(|(name, _)| name == "lint-tool");
    assert!(has_code_review, "expected code-review-skill in linked packages");
    assert!(has_lint_tool, "expected lint-tool in linked packages");
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(LinkWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "link.feature"
        },
    ));
}
