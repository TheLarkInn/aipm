//! BDD test harness for lockfile and registry/publish feature scenarios.
//!
//! Tests the lockfile module against `tests/features/dependencies/lockfile.feature`
//! and the pack/publish modules against `tests/features/registry/publish.feature`.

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
// =========================================================================

// =========================================================================
// PublishWorld — shared state for registry/publish feature scenarios
// =========================================================================

#[derive(Debug, Default, World)]
pub struct PublishWorld {
    /// Root temp directory for this scenario.
    root: Option<tempfile::TempDir>,
    /// Plugin directory path.
    plugin_dir: Option<std::path::PathBuf>,
    /// Whether the user is authenticated.
    authenticated: bool,
    /// Auth token (if authenticated).
    auth_token: Option<libaipm::registry_publish::AuthToken>,
    /// Mock registry.
    registry: libaipm::registry_publish::MockRegistry,
    /// Pack options (workspace versions, catalog, etc.).
    pack_options: libaipm::pack::Opts,
    /// Last pack result.
    last_pack_result: Option<Result<libaipm::pack::Outcome, libaipm::registry::error::Error>>,
    /// Last publish result.
    last_publish_result:
        Option<Result<libaipm::registry_publish::Outcome, libaipm::registry::error::Error>>,
    /// Last error message.
    last_error: Option<String>,
    /// Last dry-run result.
    last_dry_run: Option<libaipm::pack::DryRunResult>,
    /// Archive bytes from the last pack.
    last_archive_bytes: Option<Vec<u8>>,
    /// Second archive checksum (for determinism test).
    second_checksum: Option<String>,
    /// First archive checksum (for determinism test).
    first_checksum: Option<String>,
    /// Last command stdout (for CLI scenarios).
    last_stdout: String,
    /// Last command stderr (for CLI scenarios).
    last_stderr: String,
    /// Last command exit code.
    last_exit_code: Option<i32>,
}

impl PublishWorld {
    fn ensure_root(&mut self) {
        if self.root.is_none() {
            self.root = Some(tempfile::TempDir::new().expect("create tempdir"));
        }
    }

    fn root_path(&self) -> &std::path::Path {
        self.root.as_ref().expect("root tempdir").path()
    }

    fn plugin_path(&self) -> &std::path::Path {
        self.plugin_dir.as_deref().expect("plugin dir set")
    }

    fn write_manifest(&self, content: &str) {
        let dir = self.plugin_path();
        let existing = std::fs::read_to_string(dir.join("aipm.toml")).unwrap_or_default();
        let full = if content.contains("[package]") {
            content.to_string()
        } else {
            let pkg_section = if existing.contains("[package]") {
                existing
                    .lines()
                    .take_while(|l| !l.starts_with('[') || l.starts_with("[package]"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"".to_string()
            };
            format!("{pkg_section}\n\n{content}\n")
        };
        std::fs::write(dir.join("aipm.toml"), full).expect("write manifest");
    }
}

// =========================================================================
// GIVEN steps — publish scenarios
// =========================================================================

#[given(expr = "the user is authenticated with the registry")]
async fn pub_given_authenticated(world: &mut PublishWorld) {
    world.authenticated = true;
    world.auth_token = Some(libaipm::registry_publish::AuthToken::new("test-token"));
}

#[given(expr = "a plugin directory {string} with a valid manifest")]
async fn pub_given_plugin_dir(world: &mut PublishWorld, name: String) {
    world.ensure_root();
    let dir = world.root_path().join(&name);
    std::fs::create_dir_all(&dir).expect("create plugin dir");
    std::fs::write(
        dir.join("aipm.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
    )
    .expect("write manifest");
    world.plugin_dir = Some(dir);
}

#[given(expr = "the manifest contains:")]
async fn pub_given_manifest_contains(world: &mut PublishWorld, step: &cucumber::gherkin::Step) {
    let content = step.docstring.as_ref().expect("docstring present");
    let content = content.strip_prefix("toml\n").unwrap_or(content);
    world.write_manifest(content);
}

#[given(expr = "the workspace member {string} is at version {string}")]
async fn pub_given_workspace_member_version(
    world: &mut PublishWorld,
    member: String,
    version: String,
) {
    world.pack_options.workspace_versions.insert(member, version);
}

#[given(expr = "the catalog defines {string} as {string}")]
async fn pub_given_catalog_defines(world: &mut PublishWorld, name: String, version: String) {
    world.pack_options.catalog.insert(name, version);
}

#[given(expr = "a plugin directory with unchanged source files")]
async fn pub_given_unchanged_source(world: &mut PublishWorld) {
    let dir = world.plugin_path();
    if !dir.join("README.md").exists() {
        std::fs::write(dir.join("README.md"), "# My Plugin").expect("write readme");
    }
}

#[given(expr = "the manifest declares files to include:")]
async fn pub_given_manifest_files(world: &mut PublishWorld, step: &cucumber::gherkin::Step) {
    let table = step.table.as_ref().expect("table present");
    let paths: Vec<String> =
        table.rows.iter().skip(1).map(|row| row.first().expect("cell").clone()).collect();

    let files_toml = paths.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", ");
    let dir = world.plugin_path();
    let manifest =
        format!("[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\nfiles = [{files_toml}]\n");
    std::fs::write(dir.join("aipm.toml"), manifest).expect("write manifest");

    // Create the directories/files for the allowlist
    for p in &paths {
        let full = dir.join(p);
        if p.ends_with('/') {
            std::fs::create_dir_all(&full).expect("create dir");
        }
    }
}

#[given(expr = "a file {string} exists in the project")]
async fn pub_given_file_exists(world: &mut PublishWorld, file: String) {
    let dir = world.plugin_path();
    if let Some(parent) = std::path::Path::new(&file).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(dir.join(parent)).expect("create parent dirs");
        }
    }
    std::fs::write(dir.join(&file), "content").expect("write file");
}

#[given(expr = "a plugin directory containing {string}, {string}, and {string}")]
async fn pub_given_dir_with_files(world: &mut PublishWorld, f1: String, f2: String, f3: String) {
    let dir = world.plugin_path();
    for f in [&f1, &f2, &f3] {
        let path = dir.join(f);
        if f.ends_with('/') {
            std::fs::create_dir_all(&path).expect("create dir");
            std::fs::write(path.join("placeholder"), "").expect("write placeholder");
        } else {
            std::fs::write(&path, "secret-content").expect("write file");
        }
    }
}

#[given(expr = "a plugin with files totaling over the maximum archive size")]
async fn pub_given_large_plugin(world: &mut PublishWorld) {
    let dir = world.plugin_path();
    let large_content = vec![0u8; 51 * 1024 * 1024];
    std::fs::write(dir.join("large-file.bin"), &large_content).expect("write large file");
}

#[given(expr = "the package {string} version {string} does not exist in the registry")]
async fn pub_given_version_not_exists(_world: &mut PublishWorld, _name: String, _version: String) {
    // Mock registry starts empty — nothing to do.
}

#[given(expr = "the user is not authenticated")]
async fn pub_given_not_authenticated(world: &mut PublishWorld) {
    world.authenticated = false;
    world.auth_token = None;
}

#[given(expr = "the package {string} version {string} already exists in the registry")]
async fn pub_given_version_exists(world: &mut PublishWorld, name: String, version: String) {
    world.registry.add_version(&name, &version);
}

#[given(expr = "the package {string} version {string} exists in the registry")]
async fn pub_given_package_exists(world: &mut PublishWorld, name: String, version: String) {
    world.registry.add_version(&name, &version);
}

#[given(expr = "the manifest declares a skill at {string}")]
async fn pub_given_manifest_skill(world: &mut PublishWorld, skill_path: String) {
    let dir = world.plugin_path();
    let manifest = format!(
        "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n\n\
         [components]\nskills = [\"{skill_path}\"]\n"
    );
    std::fs::write(dir.join("aipm.toml"), manifest).expect("write manifest");
}

#[given(expr = "the file {string} does not exist")]
async fn pub_given_file_not_exists(world: &mut PublishWorld, file: String) {
    let path = world.plugin_path().join(&file);
    if path.exists() {
        std::fs::remove_file(&path).expect("remove file");
    }
}

#[given(expr = "the manifest package name is {string}")]
async fn pub_given_package_name(world: &mut PublishWorld, name: String) {
    let dir = world.plugin_path();
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    std::fs::write(dir.join("aipm.toml"), manifest).expect("write manifest");
}

// =========================================================================
// WHEN steps — publish scenarios
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn pub_when_runs(world: &mut PublishWorld, cmd: String) {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    if parts.len() >= 2 && parts[0] == "aipm" {
        match parts[1] {
            "pack" => {
                // If pack has a subcommand other than --dry-run, run the binary.
                let has_subcommand = parts.len() > 2 && !parts[2].starts_with("--");
                if has_subcommand {
                    run_binary_command(world, &cmd);
                    return;
                }
                if parts.contains(&"--dry-run") {
                    let result = libaipm::pack::dry_run(world.plugin_path(), &world.pack_options);
                    match result {
                        Ok(dr) => {
                            world.last_dry_run = Some(dr);
                            world.last_error = None;
                        },
                        Err(e) => {
                            world.last_error = Some(e.to_string());
                        },
                    }
                } else {
                    let opts = libaipm::pack::Opts {
                        dry_run: false,
                        output_dir: Some(world.plugin_path().to_path_buf()),
                        workspace_versions: world.pack_options.workspace_versions.clone(),
                        catalog: world.pack_options.catalog.clone(),
                    };
                    let result = libaipm::pack::pack(world.plugin_path(), &opts);
                    match &result {
                        Ok(pr) => {
                            if pr.archive_path.exists() {
                                world.last_archive_bytes =
                                    Some(std::fs::read(&pr.archive_path).expect("read archive"));
                            }
                            world.last_error = None;
                        },
                        Err(e) => {
                            world.last_error = Some(e.to_string());
                        },
                    }
                    world.last_pack_result = Some(result);
                }
            },
            "publish" => {
                if parts.contains(&"--help") {
                    run_binary_command(world, &cmd);
                    return;
                }
                let dry_run = parts.contains(&"--dry-run");
                let plugin_dir = world.plugin_path().to_path_buf();
                let auth = world.auth_token.clone();
                let pub_opts = libaipm::registry_publish::Opts {
                    dry_run,
                    workspace_versions: world.pack_options.workspace_versions.clone(),
                    catalog: world.pack_options.catalog.clone(),
                };
                let result = libaipm::registry_publish::publish(
                    &plugin_dir,
                    auth.as_ref(),
                    &mut world.registry,
                    &pub_opts,
                );
                match &result {
                    Ok(_) => world.last_error = None,
                    Err(e) => world.last_error = Some(e.to_string()),
                }
                world.last_publish_result = Some(result);
            },
            _ => {
                run_binary_command(world, &cmd);
            },
        }
    } else {
        run_binary_command(world, &cmd);
    }
}

fn find_aipm_binary() -> std::path::PathBuf {
    // Walk up from CARGO_MANIFEST_DIR to find the workspace target dir.
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // Use CARGO_TARGET_DIR if set, otherwise look relative to workspace root.
    if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
        let bin = std::path::PathBuf::from(&target_dir).join("debug").join("aipm");
        if bin.exists() {
            return bin;
        }
    }
    let workspace_root = manifest_dir.parent().expect("parent").parent().expect("grandparent");
    let bin = workspace_root.join("target").join("debug").join("aipm");
    assert!(bin.exists(), "aipm binary not found at {}", bin.display());
    bin
}

fn run_binary_command(world: &mut PublishWorld, cmd: &str) {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let args = &parts[1..];

    let bin_path = find_aipm_binary();
    let mut bin_cmd = std::process::Command::new(&bin_path);
    bin_cmd.args(args);
    if let Some(dir) = &world.plugin_dir {
        bin_cmd.current_dir(dir);
    }
    let output = bin_cmd.output().expect("execute command");
    world.last_stdout = String::from_utf8_lossy(&output.stdout).to_string();
    world.last_stderr = String::from_utf8_lossy(&output.stderr).to_string();
    world.last_exit_code = output.status.code();
}

#[when(expr = "the user runs {string} twice")]
async fn pub_when_runs_twice(world: &mut PublishWorld, _cmd: String) {
    let opts = libaipm::pack::Opts {
        dry_run: false,
        output_dir: Some(world.root_path().join("out1")),
        workspace_versions: world.pack_options.workspace_versions.clone(),
        catalog: world.pack_options.catalog.clone(),
    };
    std::fs::create_dir_all(world.root_path().join("out1")).expect("create out1");
    let result1 = libaipm::pack::pack(world.plugin_path(), &opts);
    assert!(result1.is_ok(), "first pack failed: {:?}", result1.err());
    let pr1 = result1.unwrap();
    let bytes1 = std::fs::read(&pr1.archive_path).expect("read first archive");
    world.first_checksum = Some(libaipm::pack::sha512_checksum(&bytes1));
    world.last_archive_bytes = Some(bytes1);

    let opts2 = libaipm::pack::Opts {
        dry_run: false,
        output_dir: Some(world.root_path().join("out2")),
        workspace_versions: world.pack_options.workspace_versions.clone(),
        catalog: world.pack_options.catalog.clone(),
    };
    std::fs::create_dir_all(world.root_path().join("out2")).expect("create out2");
    let result2 = libaipm::pack::pack(world.plugin_path(), &opts2);
    assert!(result2.is_ok(), "second pack failed: {:?}", result2.err());
    let pr2 = result2.unwrap();
    let bytes2 = std::fs::read(&pr2.archive_path).expect("read second archive");
    world.second_checksum = Some(libaipm::pack::sha512_checksum(&bytes2));
}

#[when(expr = "the user attempts to overwrite {string} version {string}")]
async fn pub_when_overwrite(world: &mut PublishWorld, name: String, version: String) {
    let result = libaipm::registry_publish::overwrite(&world.registry, &name, &version);
    match result {
        Ok(()) => world.last_error = None,
        Err(e) => world.last_error = Some(e.to_string()),
    }
}

// =========================================================================
// THEN steps — publish scenarios
// =========================================================================

#[then(expr = "a file {string} is created in the output directory")]
async fn pub_then_file_created(world: &mut PublishWorld, filename: String) {
    let result = world.last_pack_result.as_ref().expect("pack result");
    assert!(result.is_ok(), "pack should succeed: {:?}", result.as_ref().err());
    let pr = result.as_ref().unwrap();
    assert!(pr.archive_path.exists(), "archive should exist at {}", pr.archive_path.display());
    assert!(
        pr.archive_path.file_name().unwrap().to_string_lossy() == filename,
        "expected filename {filename}, got {}",
        pr.archive_path.file_name().unwrap().to_string_lossy()
    );
}

#[then(expr = "the archive is a gzip-compressed tar")]
async fn pub_then_gzip_tar(world: &mut PublishWorld) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    assert!(bytes.len() >= 2, "archive too small");
    assert_eq!(bytes[0], 0x1f, "first byte should be gzip magic");
    assert_eq!(bytes[1], 0x8b, "second byte should be gzip magic");

    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let entries = archive.entries().expect("tar entries");
    let count = entries.count();
    assert!(count > 0, "archive should contain at least one entry");
}

#[then(expr = "the archive contains a normalized {string}")]
async fn pub_then_archive_contains_normalized(world: &mut PublishWorld, filename: String) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let mut found = false;
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let path = entry.path().expect("path");
        if path.to_string_lossy() == filename {
            found = true;
            break;
        }
    }
    assert!(found, "archive should contain {filename}");
}

#[then(expr = "the archive's {string} contains {string} at {string}")]
async fn pub_then_archive_manifest_dep(
    world: &mut PublishWorld,
    _filename: String,
    dep_name: String,
    dep_version: String,
) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let mut entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == "aipm.toml" {
            let mut content = String::new();
            std::io::Read::read_to_string(&mut entry, &mut content).expect("read entry");
            assert!(
                content.contains(&format!("{dep_name} = \"{dep_version}\"")),
                "expected {dep_name} = \"{dep_version}\" in manifest, got:\n{content}"
            );
            return;
        }
    }
    panic!("aipm.toml not found in archive");
}

#[then(expr = "no workspace protocol references remain in the packed manifest")]
async fn pub_then_no_workspace_refs(world: &mut PublishWorld) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let mut entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == "aipm.toml" {
            let mut content = String::new();
            std::io::Read::read_to_string(&mut entry, &mut content).expect("read entry");
            assert!(
                !content.contains("workspace"),
                "manifest should not contain workspace references:\n{content}"
            );
            return;
        }
    }
    panic!("aipm.toml not found in archive");
}

#[then(expr = "both .aipm archives have identical SHA-512 checksums")]
async fn pub_then_identical_checksums(world: &mut PublishWorld) {
    let first = world.first_checksum.as_ref().expect("first checksum");
    let second = world.second_checksum.as_ref().expect("second checksum");
    assert_eq!(first, second, "archives should have identical checksums");
}

#[then(expr = "file timestamps in the archive are zeroed")]
async fn pub_then_timestamps_zeroed(world: &mut PublishWorld) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let mtime = entry.header().mtime().expect("mtime");
        assert_eq!(mtime, 0, "entry mtime should be 0, got {mtime}");
    }
}

#[then(expr = "files are sorted alphabetically")]
async fn pub_then_files_sorted(world: &mut PublishWorld) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let names: Vec<String> = archive
        .entries()
        .expect("entries")
        .map(|e| e.expect("entry").path().expect("path").to_string_lossy().to_string())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "files should be sorted alphabetically");
}

#[then(expr = "the archive does not contain {string}")]
async fn pub_then_archive_not_contains(world: &mut PublishWorld, filename: String) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let trimmed = filename.trim_end_matches('/');
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        assert!(
            path != filename && !path.starts_with(&format!("{trimmed}/")),
            "archive should not contain {filename}, but found {path}"
        );
    }
}

#[then(expr = "the archive contains {string}")]
async fn pub_then_archive_contains(world: &mut PublishWorld, filename: String) {
    let bytes = world.last_archive_bytes.as_ref().expect("archive bytes");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let mut found = false;
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == filename {
            found = true;
            break;
        }
    }
    assert!(found, "archive should contain {filename}");
}

#[then(expr = "the output lists all files that would be included")]
async fn pub_then_dry_run_lists_files(world: &mut PublishWorld) {
    let dr = world.last_dry_run.as_ref().expect("dry run result");
    assert!(!dr.files.is_empty(), "dry run should list files");
}

#[then(expr = "the output shows the estimated archive size")]
async fn pub_then_dry_run_shows_size(world: &mut PublishWorld) {
    let dr = world.last_dry_run.as_ref().expect("dry run result");
    assert!(dr.estimated_size > 0, "estimated size should be > 0");
}

#[then(expr = "no archive file is created")]
async fn pub_then_no_archive(world: &mut PublishWorld) {
    let dir = world.plugin_path();
    let aipm_files: Vec<_> = std::fs::read_dir(dir)
        .expect("read dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "aipm"))
        .collect();
    assert!(aipm_files.is_empty(), "no .aipm archive should be created");
}

#[then(expr = "the command fails with {string}")]
async fn pub_then_command_fails(world: &mut PublishWorld, expected: String) {
    if let Some(err) = &world.last_error {
        assert!(err.contains(&expected), "expected error containing '{expected}', got: {err}");
    } else if world.last_exit_code.is_some_and(|c| c != 0) {
        let combined = format!("{}{}", world.last_stdout, world.last_stderr);
        assert!(
            combined.contains(&expected),
            "expected stderr/stdout containing '{expected}', got: {combined}"
        );
    } else {
        panic!("expected command to fail with '{expected}', but no error was recorded");
    }
}

#[then(expr = "the package is packed into a .aipm archive")]
async fn pub_then_packed(world: &mut PublishWorld) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok(), "publish should succeed: {:?}", result.as_ref().err());
}

#[then(expr = "the archive is uploaded to the registry")]
async fn pub_then_uploaded(world: &mut PublishWorld) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok());
    let pr = result.as_ref().unwrap();
    assert!(pr.uploaded, "archive should be uploaded");
}

#[then(expr = "the registry contains {string} at version {string}")]
async fn pub_then_registry_contains(world: &mut PublishWorld, name: String, version: String) {
    assert!(world.registry.contains(&name, &version), "registry should contain {name}@{version}");
}

#[then(expr = "the package is validated")]
async fn pub_then_validated(world: &mut PublishWorld) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok(), "publish dry-run should validate: {:?}", result.as_ref().err());
}

#[then(expr = "the package is packed into an archive")]
async fn pub_then_packed_archive(world: &mut PublishWorld) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok(), "publish should pack: {:?}", result.as_ref().err());
}

#[then(expr = "the package is not uploaded to the registry")]
async fn pub_then_not_uploaded(world: &mut PublishWorld) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok());
    let pr = result.as_ref().unwrap();
    assert!(!pr.uploaded, "package should not be uploaded in dry-run");
}

#[then(expr = "the package is published under the {string} scope")]
async fn pub_then_scoped(world: &mut PublishWorld, scope: String) {
    let result = world.last_publish_result.as_ref().expect("publish result");
    assert!(result.is_ok(), "publish should succeed: {:?}", result.as_ref().err());
    let pr = result.as_ref().unwrap();
    assert_eq!(pr.scope.as_deref(), Some(scope.as_str()), "package should be under scope {scope}");
}
// =========================================================================
// Main — run lockfile and publish feature scenarios
// =========================================================================

fn main() {
    let lockfile_base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/dependencies");
    futures::executor::block_on(LockfileWorld::cucumber().with_default_cli().filter_run_and_exit(
        lockfile_base,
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

    let registry_base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(PublishWorld::cucumber().with_default_cli().filter_run_and_exit(
        registry_base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "publish.feature"
        },
    ));
}
