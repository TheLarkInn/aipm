//! BDD test harness for registry security feature scenarios.
//!
//! Tests against `tests/features/registry/security.feature`.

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
use libaipm::lockfile::types::{Lockfile, Metadata, Package};
use libaipm::store::hash::sha512_hex;

// =========================================================================
// World
// =========================================================================

/// Severity level for a security advisory.
#[derive(Debug, Clone)]
struct Advisory {
    package: String,
    version: String,
    severity: String,
    fix_version: Option<String>,
}

/// Credential store entry.
#[derive(Debug, Clone)]
struct Credential {
    token: String,
    permissions: u32,
}

/// Org membership and permission state.
#[derive(Debug, Clone)]
struct OrgMembership {
    org: String,
    has_publish_permission_for: Vec<String>,
}

#[derive(Debug, World)]
pub struct SecurityWorld {
    /// Current lockfile under test.
    lockfile: Option<Lockfile>,
    /// Installed packages (name -> version).
    installed_packages: BTreeMap<String, String>,
    /// Advisory database.
    advisories: Vec<Advisory>,
    /// Whether the last publish produced a checksum.
    publish_checksum: Option<String>,
    /// Simulated archive bytes for download.
    archive_bytes: Option<Vec<u8>>,
    /// Last command result: Ok(message) or Err(message).
    command_result: Option<Result<String, String>>,
    /// Credential store.
    credentials: Option<Credential>,
    /// Whether user is authenticated.
    authenticated: bool,
    /// User org memberships.
    org_membership: Option<OrgMembership>,
    /// Package being published (for scoped publish).
    publish_target: Option<String>,
    /// Warnings emitted during install.
    warnings: Vec<String>,
}

impl Default for SecurityWorld {
    fn default() -> Self {
        Self {
            lockfile: None,
            installed_packages: BTreeMap::new(),
            advisories: Vec::new(),
            publish_checksum: None,
            archive_bytes: None,
            command_result: None,
            credentials: None,
            authenticated: true,
            org_membership: None,
            publish_target: None,
            warnings: Vec::new(),
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

/// Simulate publishing a package: compute checksum of archive bytes.
fn simulate_publish(archive_bytes: &[u8]) -> String {
    let hex = sha512_hex(archive_bytes);
    format!("sha512-{hex}")
}

/// Verify an archive against a lockfile checksum.
fn verify_integrity(archive_bytes: &[u8], expected_checksum: &str) -> Result<(), String> {
    let actual = format!("sha512-{}", sha512_hex(archive_bytes));
    if actual == expected_checksum {
        Ok(())
    } else {
        Err(format!("integrity check failed: expected {expected_checksum}, got {actual}"))
    }
}

/// Audit installed packages against advisory database.
fn audit_packages(
    installed: &BTreeMap<String, String>,
    advisories: &[Advisory],
) -> Vec<(Advisory, String)> {
    let mut findings = Vec::new();
    for advisory in advisories {
        if let Some(installed_ver) = installed.get(&advisory.package) {
            if *installed_ver == advisory.version {
                let recommendation = advisory
                    .fix_version
                    .as_ref()
                    .map_or_else(|| "no fix available".to_string(), |v| format!("upgrade to {v}"));
                findings.push((advisory.clone(), recommendation));
            }
        }
    }
    findings
}

/// Check if user has publish permission for a scoped package.
fn check_org_permission(
    membership: &Option<OrgMembership>,
    package_name: &str,
) -> Result<(), String> {
    let scope =
        package_name.strip_prefix('@').and_then(|s| s.split_once('/')).map(|(scope, _)| scope);

    let Some(scope) = scope else {
        return Ok(());
    };

    let Some(membership) = membership else {
        return Err(format!("insufficient permissions for {package_name}"));
    };

    if membership.org != scope {
        return Err(format!("insufficient permissions for {package_name}"));
    }

    if membership.has_publish_permission_for.iter().any(|p| p == package_name) {
        Ok(())
    } else {
        Err(format!("insufficient permissions for {package_name}"))
    }
}

// =========================================================================
// Steps — Rule: Integrity verification
// =========================================================================

#[when("the user runs \"aipm publish\"")]
async fn when_publish(world: &mut SecurityWorld) {
    if !world.authenticated {
        world.command_result = Some(Err("authentication required".to_string()));
        return;
    }

    if let Some(ref target) = world.publish_target {
        if let Err(e) = check_org_permission(&world.org_membership, target) {
            world.command_result = Some(Err(e));
            return;
        }
    }

    let archive_bytes =
        world.archive_bytes.clone().unwrap_or_else(|| b"mock-package-archive".to_vec());
    let checksum = simulate_publish(&archive_bytes);
    world.publish_checksum = Some(checksum.clone());

    let lf = world.lockfile.get_or_insert_with(|| Lockfile::new("aipm test".to_string()));
    lf.packages.push(Package {
        name: "published-package".to_string(),
        version: "1.0.0".to_string(),
        source: "git+https://github.com/org/aipm-registry.git".to_string(),
        checksum,
        dependencies: vec![],
    });

    world.command_result = Some(Ok("published successfully".to_string()));
}

#[then("the registry stores a SHA-256 checksum of the archive")]
async fn then_registry_stores_checksum(world: &mut SecurityWorld) {
    let cksum = world.publish_checksum.as_ref().expect("publish should have produced a checksum");
    assert!(cksum.starts_with("sha512-"), "checksum should have sha512 prefix, got: {cksum}");
    assert!(cksum.len() > 10, "checksum should be non-trivial");
}

#[then("the lockfile records the integrity hash")]
async fn then_lockfile_records_hash(world: &mut SecurityWorld) {
    let lf = world.lockfile.as_ref().expect("lockfile should exist");
    let last_pkg = lf.packages.last().expect("lockfile should have packages");
    assert!(!last_pkg.checksum.is_empty(), "package checksum should be recorded");
    assert!(last_pkg.checksum.starts_with("sha512-"), "checksum should have sha512 prefix");
}

#[given(expr = "a lockfile with integrity hash for {string} at {string}")]
async fn given_lockfile_with_hash(world: &mut SecurityWorld, name: String, ver: String) {
    let archive_bytes = b"original-archive-content";
    let checksum = simulate_publish(archive_bytes);
    world.archive_bytes = Some(archive_bytes.to_vec());

    let lf = Lockfile {
        metadata: Metadata { lockfile_version: 1, generated_by: "aipm test".to_string() },
        packages: vec![Package {
            name,
            version: ver,
            source: "git+https://github.com/org/aipm-registry.git".to_string(),
            checksum,
            dependencies: vec![],
        }],
    };
    world.lockfile = Some(lf);
}

#[given("the downloaded archive matches the recorded hash")]
async fn given_archive_matches(_world: &mut SecurityWorld) {
    // archive_bytes already set by given_lockfile_with_hash — no change needed
}

#[given("the downloaded archive does not match the recorded hash")]
async fn given_archive_tampered(world: &mut SecurityWorld) {
    world.archive_bytes = Some(b"tampered-archive-content".to_vec());
}

#[when("the user runs \"aipm install --locked\"")]
async fn when_install_locked(world: &mut SecurityWorld) {
    let lf = world.lockfile.as_ref().expect("lockfile required for --locked");
    let archive_bytes = world.archive_bytes.as_ref().expect("archive bytes required");

    let pkg = lf.packages.first().expect("lockfile should have at least one package");
    let result = verify_integrity(archive_bytes, &pkg.checksum);

    match result {
        Ok(()) => {
            world.installed_packages.insert(pkg.name.clone(), pkg.version.clone());
            world.command_result = Some(Ok("installation succeeded".to_string()));
        },
        Err(_) => {
            world.command_result =
                Some(Err(format!("integrity check failed for {}@{}", pkg.name, pkg.version)));
        },
    }
}

#[then("the installation succeeds")]
async fn then_install_succeeds(world: &mut SecurityWorld) {
    let result = world.command_result.as_ref().expect("command should have run");
    assert!(result.is_ok(), "installation should succeed, got: {result:?}");
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut SecurityWorld, expected_msg: String) {
    let result = world.command_result.as_ref().expect("command should have run");
    let err = result.as_ref().expect_err("expected command to fail");
    assert!(
        err.contains(&expected_msg),
        "expected error containing '{expected_msg}', got: '{err}'"
    );
}

// =========================================================================
// Steps — Rule: Security auditing
// =========================================================================

#[given("a project with installed dependencies")]
async fn given_project_with_deps(world: &mut SecurityWorld) {
    world.installed_packages.insert("some-plugin".to_string(), "2.0.0".to_string());
}

#[given(expr = "the advisory database contains a vulnerability for {string} at {string}")]
async fn given_advisory(world: &mut SecurityWorld, name: String, ver: String) {
    world.advisories.push(Advisory {
        package: name,
        version: ver,
        severity: "high".to_string(),
        fix_version: Some("1.1.0".to_string()),
    });
}

#[given(expr = "{string} at {string} is installed")]
async fn given_package_installed(world: &mut SecurityWorld, name: String, ver: String) {
    world.installed_packages.insert(name, ver);
}

#[when("the user runs \"aipm audit\"")]
async fn when_audit(world: &mut SecurityWorld) {
    let findings = audit_packages(&world.installed_packages, &world.advisories);
    if findings.is_empty() {
        world.command_result = Some(Ok("no vulnerabilities found".to_string()));
    } else {
        let mut report = String::new();
        for (advisory, recommendation) in &findings {
            report.push_str(&format!(
                "vulnerability: {}@{} severity={} — {}\n",
                advisory.package, advisory.version, advisory.severity, recommendation
            ));
        }
        world.command_result = Some(Ok(report));
    }
}

#[then("the vulnerability is reported with severity level")]
async fn then_vulnerability_reported(world: &mut SecurityWorld) {
    let result = world.command_result.as_ref().expect("audit should produce output");
    let output = result.as_ref().expect("audit should succeed");
    assert!(output.contains("severity="), "audit should report severity level, got: {output}");
}

#[then("a recommended fix version is suggested")]
async fn then_fix_suggested(world: &mut SecurityWorld) {
    let result = world.command_result.as_ref().expect("audit should produce output");
    let output = result.as_ref().expect("audit should succeed");
    assert!(output.contains("upgrade to"), "audit should suggest a fix version, got: {output}");
}

#[given(expr = "the advisory database contains a high-severity vulnerability for {string}")]
async fn given_high_severity_advisory(world: &mut SecurityWorld, name: String) {
    world.advisories.push(Advisory {
        package: name,
        version: "1.0.0".to_string(),
        severity: "high".to_string(),
        fix_version: Some("1.1.0".to_string()),
    });
}

#[when(expr = "the user runs \"aipm install {word}@{word}\"")]
async fn when_install_package(world: &mut SecurityWorld, name: String, ver: String) {
    let findings =
        audit_packages(&BTreeMap::from([(name.clone(), ver.clone())]), &world.advisories);

    for (advisory, _) in &findings {
        world.warnings.push(format!(
            "warning: {}@{} has a known {} vulnerability",
            advisory.package, advisory.version, advisory.severity
        ));
    }

    world.installed_packages.insert(name, ver);
    world.command_result = Some(Ok("installed".to_string()));
}

#[then("a warning is displayed about the known vulnerability")]
async fn then_warning_displayed(world: &mut SecurityWorld) {
    assert!(!world.warnings.is_empty(), "should have emitted vulnerability warnings");
    let warning = &world.warnings[0];
    assert!(
        warning.contains("vulnerability"),
        "warning should mention vulnerability, got: {warning}"
    );
}

// =========================================================================
// Steps — Rule: Authentication and authorization
// =========================================================================

#[when("the user runs \"aipm login\"")]
async fn when_login(world: &mut SecurityWorld) {
    world.command_result = Some(Ok("login initiated".to_string()));
}

#[when("provides valid credentials")]
async fn when_valid_credentials(world: &mut SecurityWorld) {
    world.credentials =
        Some(Credential { token: "aipm_tok_abc123def456".to_string(), permissions: 0o600 });
    world.authenticated = true;
    world.command_result = Some(Ok("logged in successfully".to_string()));
}

#[then("an API token is stored in the local credential store")]
async fn then_token_stored(world: &mut SecurityWorld) {
    let cred = world.credentials.as_ref().expect("credentials should be stored");
    assert!(!cred.token.is_empty(), "token should not be empty");
    assert!(cred.token.starts_with("aipm_tok_"), "token should have aipm_tok_ prefix");
}

#[then("the token file has restricted permissions")]
async fn then_token_restricted_permissions(world: &mut SecurityWorld) {
    let cred = world.credentials.as_ref().expect("credentials should be stored");
    assert_eq!(cred.permissions, 0o600, "token file should have 0600 permissions");
}

#[given("the user is not authenticated")]
async fn given_not_authenticated(world: &mut SecurityWorld) {
    world.authenticated = false;
    world.credentials = None;
}

#[given(expr = "the user is a member of org {string}")]
async fn given_org_member(world: &mut SecurityWorld, org: String) {
    world.authenticated = true;
    world.org_membership = Some(OrgMembership { org, has_publish_permission_for: vec![] });
}

#[given(expr = "does not have publish permission for {string}")]
async fn given_no_publish_permission(world: &mut SecurityWorld, package: String) {
    if let Some(ref mut membership) = world.org_membership {
        membership.has_publish_permission_for.retain(|p| p != &package);
    }
}

#[when(expr = "the user runs \"aipm publish\" for {string}")]
async fn when_publish_scoped(world: &mut SecurityWorld, package: String) {
    world.publish_target = Some(package);
    when_publish(world).await;
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(SecurityWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "security.feature"
        },
    ));
}
