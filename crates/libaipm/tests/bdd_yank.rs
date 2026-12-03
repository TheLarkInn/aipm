//! BDD test harness for registry yank/deprecation feature scenarios.
//!
//! Tests the registry yank module against `tests/features/registry/yank.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use cucumber::{given, then, when, World};
use libaipm::registry;
use libaipm::registry::yank;
use libaipm::version;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, Default, World)]
pub struct YankWorld {
    /// Registry entries for the package under test.
    entries: Vec<registry::VersionEntry>,
    /// Package name under test.
    package_name: String,
    /// Whether the user is authenticated.
    authenticated: bool,
    /// Whether the user owns the package.
    owns_package: bool,
    /// Lockfile pins: package_name -> version.
    lockfile_pins: BTreeMap<String, String>,
    /// Last yank/unyank result.
    last_yank_result: Option<yank::OperationResult>,
    /// Deprecation info for the package.
    deprecation: Option<yank::DeprecationInfo>,
    /// Last deprecation warning emitted during install.
    last_warning: Option<String>,
    /// Last installed version.
    installed_version: Option<String>,
    /// Last resolved version.
    resolved_version: Option<String>,
}

impl YankWorld {
    fn find_entry(&self, version: &str) -> Option<&registry::VersionEntry> {
        self.entries.iter().find(|e| e.vers == version)
    }

    fn add_version(&mut self, ver: &str, yanked: bool) {
        self.entries.push(registry::VersionEntry {
            name: self.package_name.clone(),
            vers: ver.to_string(),
            deps: vec![],
            cksum: format!("sha512-{ver}"),
            features: BTreeMap::new(),
            yanked,
        });
    }
}

// =========================================================================
// Background steps
// =========================================================================

#[given("the user is authenticated with the registry")]
async fn given_authenticated(world: &mut YankWorld) {
    world.authenticated = true;
}

#[given(expr = "the user owns the package {string}")]
async fn given_owns_package(world: &mut YankWorld, name: String) {
    world.package_name = name;
    world.owns_package = true;
}

// =========================================================================
// Given steps
// =========================================================================

#[given(expr = "{string} version {string} is published")]
async fn given_version_published(world: &mut YankWorld, _name: String, ver: String) {
    world.add_version(&ver, false);
}

#[given(expr = "{string} version {string} is yanked")]
async fn given_version_yanked(world: &mut YankWorld, _name: String, ver: String) {
    if world.find_entry(&ver).is_none() {
        world.add_version(&ver, true);
    } else {
        for entry in &mut world.entries {
            if entry.vers == ver {
                entry.yanked = true;
            }
        }
    }
}

#[given(expr = "{string} version {string} is available")]
async fn given_version_available(world: &mut YankWorld, _name: String, ver: String) {
    if world.find_entry(&ver).is_none() {
        world.add_version(&ver, false);
    }
}

#[given(expr = "a project has a lockfile pinning {string} to {string}")]
async fn given_lockfile_pins(world: &mut YankWorld, name: String, ver: String) {
    world.lockfile_pins.insert(name, ver);
}

// =========================================================================
// When steps
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut YankWorld, command: String) {
    let parts: Vec<&str> = command.split_whitespace().collect();

    if parts.len() >= 2 && parts.get(1).copied() == Some("yank") {
        if parts.len() >= 4 && parts.get(2).copied() == Some("--undo") {
            // Un-yank: "aipm yank --undo my-plugin@1.0.0"
            if let Some(pkg_ver) = parts.get(3) {
                if let Some((_, ver)) = pkg_ver.split_once('@') {
                    if let Ok(r) = yank::unyank(&mut world.entries, &world.package_name, ver) {
                        world.last_yank_result = Some(r);
                    }
                }
            }
        } else if let Some(pkg_ver) = parts.get(2) {
            // Yank: "aipm yank my-plugin@1.0.0"
            if let Some((_, ver)) = pkg_ver.split_once('@') {
                if let Ok(r) = yank::yank(&mut world.entries, &world.package_name, ver) {
                    world.last_yank_result = Some(r);
                }
            }
        }
    } else if parts.len() >= 2 && parts.get(1).copied() == Some("deprecate") {
        // "aipm deprecate my-plugin --message 'Use new-plugin instead'"
        let mut message = String::new();
        let mut capture = false;
        for part in &parts {
            if capture {
                if !message.is_empty() {
                    message.push(' ');
                }
                message.push_str(part.trim_matches('\''));
            }
            if *part == "--message" {
                capture = true;
            }
        }
        if let Ok(info) = yank::deprecate_package(&world.package_name, &message) {
            world.deprecation = Some(info);
        }
    }
}

#[when(expr = "the project runs {string}")]
async fn when_project_runs_install_locked(world: &mut YankWorld, _command: String) {
    // "aipm install --locked" — install from lockfile pins, ignoring yank status.
    // The archive remains available, so a locked install always succeeds.
    for (name, ver) in &world.lockfile_pins {
        let found = world.entries.iter().any(|e| e.name == *name && e.vers == *ver);
        if found {
            world.installed_version = Some(ver.clone());
        }
    }
}

#[when(expr = "a new project runs {string}")]
async fn when_new_project_runs_install(world: &mut YankWorld, command: String) {
    // "aipm install my-plugin@^1.0" — resolve best non-yanked version.
    let parts: Vec<&str> = command.split_whitespace().collect();
    if let Some(pkg_req) = parts.get(2) {
        if let Some((_name, req_str)) = pkg_req.split_once('@') {
            if let Ok(req) = version::Requirement::parse(req_str) {
                let available = yank::available_versions(&world.entries);
                let mut candidates: Vec<&registry::VersionEntry> = available
                    .into_iter()
                    .filter(|e| version::Version::parse(&e.vers).is_ok_and(|v| req.matches(&v)))
                    .collect();
                candidates.sort_by(|a, b| {
                    let va = version::Version::parse(&a.vers);
                    let vb = version::Version::parse(&b.vers);
                    match (vb, va) {
                        (Ok(vb), Ok(va)) => vb.cmp(&va),
                        _ => std::cmp::Ordering::Equal,
                    }
                });
                if let Some(best) = candidates.first() {
                    world.resolved_version = Some(best.vers.clone());
                }
            }
        }
    }
}

// =========================================================================
// Then steps
// =========================================================================

#[then(expr = "version {string} is marked as yanked")]
async fn then_version_yanked(world: &mut YankWorld, ver: String) {
    let status = yank::is_yanked(&world.entries, &ver);
    assert_eq!(status, Some(true), "version {ver} should be yanked");
}

#[then("the archive remains available for existing lockfiles")]
async fn then_archive_remains_available(world: &mut YankWorld) {
    let result = world.last_yank_result.as_ref().expect("should have a yank result");
    let entry = world.find_entry(&result.version);
    assert!(entry.is_some(), "yanked version entry should still exist in index");
}

#[then(expr = "{string} version {string} is installed successfully")]
async fn then_version_installed(world: &mut YankWorld, _name: String, ver: String) {
    assert_eq!(
        world.installed_version.as_deref(),
        Some(ver.as_str()),
        "expected version {ver} to be installed"
    );
}

#[then(expr = "{string} version {string} is resolved")]
async fn then_version_resolved(world: &mut YankWorld, _name: String, ver: String) {
    assert_eq!(
        world.resolved_version.as_deref(),
        Some(ver.as_str()),
        "expected version {ver} to be resolved"
    );
}

#[then(expr = "version {string} is available for new resolutions again")]
async fn then_version_available_again(world: &mut YankWorld, ver: String) {
    let status = yank::is_yanked(&world.entries, &ver);
    assert_eq!(status, Some(false), "version {ver} should no longer be yanked");
}

#[then("the package is marked as deprecated")]
async fn then_package_deprecated(world: &mut YankWorld) {
    let info = world.deprecation.as_ref().expect("deprecation info should exist");
    assert!(info.deprecated, "package should be deprecated");
}

#[then(expr = "installing {string} shows a deprecation warning with {string}")]
async fn then_deprecation_warning(world: &mut YankWorld, pkg_name: String, expected_msg: String) {
    let info = world.deprecation.as_ref().expect("deprecation info should exist");
    let warning = info.warning(&pkg_name).expect("should produce a warning");
    world.last_warning = Some(warning.clone());
    assert!(warning.contains(&expected_msg), "warning '{warning}' should contain '{expected_msg}'");
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(YankWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "yank.feature"
        },
    ));
}
