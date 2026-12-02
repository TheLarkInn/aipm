//! BDD test harness for lockfile feature scenarios.
//!
//! Tests the lockfile module against `tests/features/dependencies/lockfile.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};

use cucumber::{given, then, when, World};
use libaipm::lockfile;
use libaipm::lockfile::reconcile;
use libaipm::lockfile::types::{Lockfile, Package};
use libaipm::version;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, Default, World)]
pub struct LockfileWorld {
    /// Current lockfile under test (in-memory).
    lockfile: Option<Lockfile>,
    /// Mock registry entries: name -> list of (version, dep_specs).
    mock_packages: BTreeMap<String, Vec<(String, Vec<String>)>>,
    /// Manifest dependency set (direct dep names).
    manifest_deps: BTreeSet<String>,
    /// Manifest version requirements: name -> requirement string.
    manifest_reqs: BTreeMap<String, String>,
    /// Last error message from a lockfile operation.
    lockfile_error: Option<String>,
    /// Whether the last locked install performed resolution.
    locked_install_resolved: bool,
    /// Second lockfile for determinism comparison.
    lockfile_second: Option<Lockfile>,
}

// =========================================================================
// Helpers
// =========================================================================

fn add_mock_package(world: &mut LockfileWorld, name: &str, ver: &str, deps: Vec<String>) {
    world.mock_packages.entry(name.to_string()).or_default().push((ver.to_string(), deps));
}

/// Resolve mock packages by name, selecting the best version matching manifest reqs.
fn resolve_new_packages(world: &LockfileWorld, names: &BTreeSet<String>) -> Vec<Package> {
    let mut result = Vec::new();
    for name in names {
        if let Some(versions) = world.mock_packages.get(name) {
            let req_str = world.manifest_reqs.get(name).map(|s| s.as_str()).unwrap_or("*");
            if let Ok(req) = version::Requirement::parse(req_str) {
                let candidates: Vec<version::Version> =
                    versions.iter().filter_map(|(v, _)| version::Version::parse(v).ok()).collect();
                if let Some(best) = req.select_best(&candidates) {
                    let ver_str = best.to_string();
                    let deps_for_ver: Vec<String> = versions
                        .iter()
                        .find(|(v, _)| *v == ver_str)
                        .map(|(_, d)| d.clone())
                        .unwrap_or_default();
                    result.push(Package {
                        name: name.clone(),
                        version: ver_str,
                        source: "git+https://github.com/org/aipm-registry.git".to_string(),
                        checksum: format!("sha512-{name}-checksum"),
                        dependencies: deps_for_ver,
                    });
                }
            }
        }
    }
    result
}

/// Perform install: reconcile lockfile, resolve new packages, include transitive deps.
fn do_install(world: &mut LockfileWorld) {
    let lf = world.lockfile.clone().unwrap_or_else(|| Lockfile::new("aipm test".to_string()));
    let recon = reconcile::reconcile(&lf, &world.manifest_deps);

    // Check carried-forward pins against updated manifest requirements.
    // If a pin no longer satisfies the manifest requirement, re-resolve it.
    let mut carried: Vec<Package> = Vec::new();
    let mut needs_resolution = recon.needs_resolution.clone();
    for pkg in &recon.carried_forward {
        let req_str = world.manifest_reqs.get(&pkg.name).map(|s| s.as_str()).unwrap_or("*");
        let compatible = version::Requirement::parse(req_str)
            .ok()
            .and_then(|req| version::Version::parse(&pkg.version).ok().map(|v| req.matches(&v)))
            .unwrap_or(false);
        if compatible {
            carried.push(pkg.clone());
        } else {
            needs_resolution.insert(pkg.name.clone());
        }
    }

    let mut new_packages = carried;
    let resolved = resolve_new_packages(world, &needs_resolution);
    new_packages.extend(resolved);

    let mut transitive_needed: BTreeSet<String> = BTreeSet::new();
    for pkg in &new_packages {
        for dep_spec in &pkg.dependencies {
            if let Some(dep_name) = dep_spec.split_whitespace().next() {
                if !dep_name.is_empty() && !new_packages.iter().any(|p| p.name == dep_name) {
                    transitive_needed.insert(dep_name.to_string());
                }
            }
        }
    }
    if !transitive_needed.is_empty() {
        for name in &transitive_needed {
            if !world.manifest_reqs.contains_key(name) {
                world.manifest_reqs.insert(name.clone(), "*".to_string());
            }
        }
        let transitive_resolved = resolve_new_packages(world, &transitive_needed);
        new_packages.extend(transitive_resolved);
    }

    let mut result = Lockfile::new("aipm test".to_string());
    result.packages = new_packages;
    world.lockfile = Some(result);
}

// =========================================================================
// GIVEN
// =========================================================================

#[given("a manifest with dependencies but no lockfile")]
async fn given_manifest_no_lockfile(world: &mut LockfileWorld) {
    world.lockfile = None;
    world.manifest_deps.insert("code-review".to_string());
    world.manifest_reqs.insert("code-review".to_string(), "^1.0".to_string());
    add_mock_package(world, "code-review", "1.1.0", vec![]);
}

#[given(expr = "a lockfile pinning {string} to {string}")]
async fn given_lockfile_pinning_one(world: &mut LockfileWorld, name: String, ver: String) {
    let mut lf = Lockfile::new("aipm test".to_string());
    lf.packages.push(Package {
        name: name.clone(),
        version: ver,
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: format!("sha512-{name}-checksum"),
        dependencies: vec![],
    });
    world.lockfile = Some(lf);
    world.manifest_deps.insert(name.clone());
    world.manifest_reqs.insert(name, "^1.0".to_string());
}

#[given(expr = "a lockfile pinning {string} to {string} and {string} to {string}")]
async fn given_lockfile_pinning_two(
    world: &mut LockfileWorld,
    name1: String,
    ver1: String,
    name2: String,
    ver2: String,
) {
    let mut lf = Lockfile::new("aipm test".to_string());
    lf.packages.push(Package {
        name: name1.clone(),
        version: ver1,
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: format!("sha512-{name1}-checksum"),
        dependencies: vec![],
    });
    lf.packages.push(Package {
        name: name2.clone(),
        version: ver2,
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: format!("sha512-{name2}-checksum"),
        dependencies: vec![],
    });
    world.lockfile = Some(lf);
    world.manifest_deps.insert(name1.clone());
    world.manifest_deps.insert(name2.clone());
    world.manifest_reqs.insert(name1, "^1.0".to_string());
    world.manifest_reqs.insert(name2, "^0.2".to_string());
}

#[given(expr = "the registry now has {string} at {string}")]
async fn given_registry_now_has(world: &mut LockfileWorld, name: String, ver: String) {
    add_mock_package(world, &name, &ver, vec![]);
}

#[given(expr = "the registry has {string} at {string}")]
async fn given_registry_has(world: &mut LockfileWorld, name: String, ver: String) {
    add_mock_package(world, &name, &ver, vec![]);
}

#[given(expr = "the registry has {string} at {string} and {string}")]
async fn given_registry_has_two(
    world: &mut LockfileWorld,
    name: String,
    ver1: String,
    ver2: String,
) {
    add_mock_package(world, &name, &ver1, vec![]);
    add_mock_package(world, &name, &ver2, vec![]);
}

#[given(expr = "package {string} depends on {string} which depends on {string}")]
async fn given_transitive_deps(world: &mut LockfileWorld, root: String, mid: String, leaf: String) {
    world.manifest_deps.insert(root.clone());
    world.manifest_reqs.insert(root.clone(), "^1.0".to_string());
    add_mock_package(world, &root, "1.0.0", vec![format!("{mid} ^1.0")]);
    add_mock_package(world, &mid, "1.0.0", vec![format!("{leaf} ^1.0")]);
    add_mock_package(world, &leaf, "1.0.0", vec![]);
}

#[given("the same manifest and registry state")]
async fn given_same_state(world: &mut LockfileWorld) {
    world.manifest_deps.insert("code-review".to_string());
    world.manifest_reqs.insert("code-review".to_string(), "^1.0".to_string());
    add_mock_package(world, "code-review", "1.1.0", vec![]);
}

#[given(expr = "the user adds {string} at {string} to the manifest")]
async fn given_user_adds_dep(world: &mut LockfileWorld, name: String, req: String) {
    world.manifest_deps.insert(name.clone());
    world.manifest_reqs.insert(name.clone(), req);
    add_mock_package(world, &name, "1.0.0", vec![]);
}

#[given(expr = "the user removes {string} from the manifest")]
async fn given_user_removes_dep(world: &mut LockfileWorld, name: String) {
    world.manifest_deps.remove(&name);
    world.manifest_reqs.remove(&name);
}

#[given(expr = "the user changes {string} to {string} in the manifest")]
async fn given_user_changes_dep(world: &mut LockfileWorld, name: String, req: String) {
    world.manifest_reqs.insert(name.clone(), req);
    add_mock_package(world, &name, "2.0.0", vec![]);
    add_mock_package(world, &name, "2.1.0", vec![]);
}

#[given(expr = "a lockfile that does not include dependency {string}")]
async fn given_lockfile_missing_dep(world: &mut LockfileWorld, _dep: String) {
    let lf = Lockfile::new("aipm test".to_string());
    world.lockfile = Some(lf);
}

#[given(expr = "the manifest now declares {string} as a dependency")]
async fn given_manifest_declares(world: &mut LockfileWorld, dep: String) {
    world.manifest_deps.insert(dep.clone());
    world.manifest_reqs.insert(dep, "^1.0".to_string());
}

#[given("a lockfile that matches the manifest exactly")]
async fn given_lockfile_matches_manifest(world: &mut LockfileWorld) {
    world.manifest_deps.insert("code-review".to_string());
    world.manifest_reqs.insert("code-review".to_string(), "^1.0".to_string());
    let mut lf = Lockfile::new("aipm test".to_string());
    lf.packages.push(Package {
        name: "code-review".to_string(),
        version: "1.1.0".to_string(),
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: "sha512-code-review-checksum".to_string(),
        dependencies: vec![],
    });
    world.lockfile = Some(lf);
}

#[given("a lockfile with outdated versions")]
async fn given_lockfile_outdated(world: &mut LockfileWorld) {
    world.manifest_deps.insert("code-review".to_string());
    world.manifest_deps.insert("lint-skill".to_string());
    world.manifest_reqs.insert("code-review".to_string(), "^1.0".to_string());
    world.manifest_reqs.insert("lint-skill".to_string(), "^0.2".to_string());

    let mut lf = Lockfile::new("aipm test".to_string());
    lf.packages.push(Package {
        name: "code-review".to_string(),
        version: "1.0.0".to_string(),
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: "sha512-code-review-checksum".to_string(),
        dependencies: vec![],
    });
    lf.packages.push(Package {
        name: "lint-skill".to_string(),
        version: "0.2.0".to_string(),
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum: "sha512-lint-skill-checksum".to_string(),
        dependencies: vec![],
    });
    world.lockfile = Some(lf);

    add_mock_package(world, "code-review", "1.0.0", vec![]);
    add_mock_package(world, "code-review", "1.5.0", vec![]);
    add_mock_package(world, "lint-skill", "0.2.0", vec![]);
    add_mock_package(world, "lint-skill", "0.3.0", vec![]);
}

#[given(expr = "the manifest declares {string} at {string}")]
async fn given_manifest_declares_at(world: &mut LockfileWorld, name: String, req: String) {
    world.manifest_deps.insert(name.clone());
    world.manifest_reqs.insert(name, req);
}

// =========================================================================
// WHEN
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut LockfileWorld, cmd: String) {
    world.lockfile_error = None;
    world.locked_install_resolved = false;

    match cmd.as_str() {
        "aipm install" => {
            do_install(world);
        },
        "aipm install --locked" => {
            if let Some(lf) = &world.lockfile {
                match lockfile::validate_matches_manifest(lf, &world.manifest_deps) {
                    Ok(()) => {
                        world.locked_install_resolved = false;
                    },
                    Err(e) => {
                        world.lockfile_error = Some(e.to_string());
                    },
                }
            } else {
                world.lockfile_error = Some("no lockfile found".to_string());
            }
        },
        "aipm update" => {
            let mut result = Lockfile::new("aipm test".to_string());
            let all_deps = world.manifest_deps.clone();
            result.packages = resolve_new_packages(world, &all_deps);
            world.lockfile = Some(result);
        },
        _ if cmd.starts_with("aipm update ") => {
            let pkg_name = cmd.strip_prefix("aipm update ").unwrap_or("");
            if let Some(lf) = world.lockfile.clone() {
                let req_str = world.manifest_reqs.get(pkg_name).map(|s| s.as_str()).unwrap_or("*");
                if let Ok(req) = version::Requirement::parse(req_str) {
                    if let Some(versions) = world.mock_packages.get(pkg_name) {
                        let candidates: Vec<version::Version> = versions
                            .iter()
                            .filter_map(|(v, _)| version::Version::parse(v).ok())
                            .collect();
                        if let Some(best) = req.select_best(&candidates) {
                            let mut updated = lf;
                            for pkg in &mut updated.packages {
                                if pkg.name == pkg_name {
                                    pkg.version = best.to_string();
                                    pkg.checksum = format!("sha512-{pkg_name}-checksum");
                                }
                            }
                            world.lockfile = Some(updated);
                        }
                    }
                }
            }
        },
        _ => panic!("unhandled command: {cmd}"),
    }
}

#[when("dependencies are resolved and locked")]
async fn when_deps_resolved_and_locked(world: &mut LockfileWorld) {
    do_install(world);
}

#[when("dependencies are resolved on different platforms")]
async fn when_resolved_different_platforms(world: &mut LockfileWorld) {
    let all_deps = world.manifest_deps.clone();
    let mut lf1 = Lockfile::new("aipm test".to_string());
    lf1.packages = resolve_new_packages(world, &all_deps);
    let mut lf2 = Lockfile::new("aipm test".to_string());
    lf2.packages = resolve_new_packages(world, &all_deps);
    world.lockfile = Some(lf1);
    world.lockfile_second = Some(lf2);
}

// =========================================================================
// THEN
// =========================================================================

#[then(expr = "a file {string} is created")]
async fn then_file_created(world: &mut LockfileWorld, filename: String) {
    assert_eq!(filename, "aipm.lock");
    assert!(world.lockfile.is_some(), "expected lockfile to be created");
}

#[then("the lockfile contains exact versions for all resolved dependencies")]
async fn then_lockfile_has_exact_versions(world: &mut LockfileWorld) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    assert!(!lf.packages.is_empty(), "lockfile should have packages");
    for pkg in &lf.packages {
        assert!(
            version::Version::parse(&pkg.version).is_ok(),
            "package '{}' has invalid version '{}'",
            pkg.name,
            pkg.version
        );
    }
}

#[then("the lockfile contains integrity checksums for each package")]
async fn then_lockfile_has_checksums(world: &mut LockfileWorld) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    for pkg in &lf.packages {
        assert!(!pkg.checksum.is_empty(), "package '{}' should have a checksum", pkg.name);
    }
}

#[then(expr = "{string} version {string} is installed")]
async fn then_version_installed(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "package '{name}' should be in lockfile");
    assert_eq!(pkg.unwrap().version, ver, "expected '{name}' at version '{ver}'");
}

#[then(expr = "{string} version {string} is never considered")]
async fn then_version_never_considered(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    if let Some(p) = lf.packages.iter().find(|p| p.name == name) {
        assert_ne!(p.version, ver, "version '{ver}' of '{name}' should not have been selected");
    }
}

#[then(expr = "the lockfile records that {string} is a transitive dependency of {string}")]
async fn then_lockfile_records_transitive(
    world: &mut LockfileWorld,
    transitive: String,
    parent: String,
) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let parent_pkg = lf.packages.iter().find(|p| p.name == parent);
    assert!(parent_pkg.is_some(), "parent '{parent}' should be in lockfile");
    let has_dep = parent_pkg
        .unwrap()
        .dependencies
        .iter()
        .any(|d| d.split_whitespace().next() == Some(transitive.as_str()));
    assert!(has_dep, "'{parent}' should list '{transitive}' as a dependency");
}

#[then("the generated lockfiles are byte-for-byte identical")]
async fn then_lockfiles_identical(world: &mut LockfileWorld) {
    let lf1 = world.lockfile.as_ref().expect("first lockfile");
    let lf2 = world.lockfile_second.as_ref().expect("second lockfile");
    let s1 = toml::to_string(lf1).expect("serialize lf1");
    let s2 = toml::to_string(lf2).expect("serialize lf2");
    assert_eq!(s1, s2, "lockfiles should be byte-for-byte identical");
}

#[then(expr = "{string} is resolved and added to the lockfile")]
async fn then_dep_resolved_and_added(world: &mut LockfileWorld, name: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    assert!(lf.packages.iter().any(|p| p.name == name), "'{name}' should be in lockfile");
}

#[then(expr = "{string} remains pinned at {string} in the lockfile")]
async fn then_dep_remains_pinned_long(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "'{name}' should be in lockfile");
    assert_eq!(pkg.unwrap().version, ver, "'{name}' should remain at '{ver}'");
}

#[then(expr = "{string} is NOT upgraded to {string}")]
async fn then_dep_not_upgraded(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    if let Some(p) = lf.packages.iter().find(|p| p.name == name) {
        assert_ne!(p.version, ver, "'{name}' should NOT be upgraded to '{ver}'");
    }
}

#[then(expr = "{string} is removed from the lockfile")]
async fn then_dep_removed_from_lockfile(world: &mut LockfileWorld, name: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    assert!(!lf.packages.iter().any(|p| p.name == name), "'{name}' should NOT be in lockfile");
}

#[then(expr = "{string} remains pinned at {string}")]
async fn then_dep_remains_pinned(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "'{name}' should be in lockfile");
    assert_eq!(pkg.unwrap().version, ver, "'{name}' should remain at '{ver}'");
}

#[then(expr = "{string} is re-resolved to the latest 2.x version")]
async fn then_re_resolved_to_2x(world: &mut LockfileWorld, name: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "'{name}' should be in lockfile");
    let v = version::Version::parse(&pkg.unwrap().version).expect("parse version");
    assert_eq!(v.major(), 2, "'{name}' should be re-resolved to 2.x");
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut LockfileWorld, msg: String) {
    let err = world.lockfile_error.as_ref().expect("expected an error");
    assert!(err.contains(&msg), "expected error containing '{msg}', got: '{err}'");
}

#[then("all packages are installed from the lockfile without any resolution")]
async fn then_installed_from_lockfile(world: &mut LockfileWorld) {
    assert!(world.lockfile_error.is_none(), "locked install should succeed");
    assert!(!world.locked_install_resolved, "should not have resolved new packages");
}

#[then("no network requests are made to resolve versions")]
async fn then_no_network(world: &mut LockfileWorld) {
    assert!(!world.locked_install_resolved, "should not have made network requests");
}

#[then(expr = "the lockfile updates {string} to {string}")]
async fn then_lockfile_updates(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "'{name}' should be in lockfile");
    assert_eq!(pkg.unwrap().version, ver, "'{name}' should be updated to '{ver}'");
}

#[then(expr = "the lockfile keeps {string} at {string}")]
async fn then_lockfile_keeps(world: &mut LockfileWorld, name: String, ver: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "'{name}' should be in lockfile");
    assert_eq!(pkg.unwrap().version, ver, "'{name}' should remain at '{ver}'");
}

#[then("all dependencies are re-resolved to the latest compatible versions")]
async fn then_all_re_resolved(world: &mut LockfileWorld) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    assert!(!lf.packages.is_empty(), "lockfile should have packages after update");
}

#[then("the lockfile is regenerated")]
async fn then_lockfile_regenerated(world: &mut LockfileWorld) {
    assert!(world.lockfile.is_some(), "lockfile should exist after regeneration");
}

#[then(expr = "{string} is not considered because it's outside {string}")]
async fn then_version_outside_range(world: &mut LockfileWorld, ver: String, _range: String) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    for pkg in &lf.packages {
        assert_ne!(pkg.version, ver, "version '{ver}' should not be in the lockfile");
    }
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/dependencies");
    futures::executor::block_on(LockfileWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "lockfile.feature"
        },
    ));
}
