//! BDD test harness for host versioning feature scenarios.
//!
//! Tests the environment module against
//! `tests/features/environment/host-versioning.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use cucumber::{gherkin::Step, given, then, when, World};
use libaipm::environment::{
    self, declared_hosts, filter_by_host, host_metadata, FindingKind, Report, Severity, SystemQuery,
};
use libaipm::manifest::types::{Environment, HostDeclarations, HostEntry};

// =========================================================================
// Fake system for injecting into the checker
// =========================================================================

#[derive(Debug, Clone)]
struct FakeSystem {
    tools: Vec<String>,
    env_vars: BTreeMap<String, String>,
    aipm_version: String,
    platform: String,
    runtimes: BTreeMap<String, String>,
    host_name: Option<String>,
    host_ver: Option<String>,
}

impl Default for FakeSystem {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            env_vars: BTreeMap::new(),
            aipm_version: "1.0.0".to_string(),
            platform: "linux-x64".to_string(),
            runtimes: BTreeMap::new(),
            host_name: None,
            host_ver: None,
        }
    }
}

impl SystemQuery for FakeSystem {
    fn tool_on_path(&self, tool: &str) -> bool {
        self.tools.iter().any(|t| t == tool)
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.env_vars.get(name).cloned()
    }

    fn aipm_version(&self) -> String {
        self.aipm_version.clone()
    }

    fn current_platform(&self) -> String {
        self.platform.clone()
    }

    fn runtime_version(&self, runtime: &str) -> Option<String> {
        self.runtimes.get(runtime).cloned()
    }

    fn host_identity(&self) -> Option<String> {
        self.host_name.clone()
    }

    fn host_version(&self) -> Option<String> {
        self.host_ver.clone()
    }
}

// =========================================================================
// World
// =========================================================================

#[derive(Debug, Default)]
struct RegistryPackage {
    name: String,
    hosts: Vec<String>,
}

#[derive(Debug, World)]
pub struct HostWorld {
    env: Environment,
    sys: FakeSystem,
    report: Option<Report>,
    command: String,
    registry: Vec<RegistryPackage>,
    search_results: Vec<String>,
}

impl Default for HostWorld {
    fn default() -> Self {
        Self {
            env: Environment::default(),
            sys: FakeSystem::default(),
            report: None,
            command: String::new(),
            registry: Vec::new(),
            search_results: Vec::new(),
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn parse_env_from_docstring(step: &Step) -> Environment {
    let raw = step.docstring.as_ref().expect("docstring required");
    let toml_str = raw.strip_prefix("toml\n").unwrap_or(raw);
    let table: toml::Value = toml::from_str(toml_str).expect("valid TOML");
    let env_table = table.get("environment").expect("[environment] section");
    env_table.clone().try_into().expect("parse environment")
}

// =========================================================================
// Given
// =========================================================================

#[given(expr = "a manifest with:")]
async fn given_manifest_with(world: &mut HostWorld, step: &Step) {
    world.env = parse_env_from_docstring(step);
}

#[given(expr = "the active host is {string} at version {string}")]
async fn given_active_host(world: &mut HostWorld, host: String, ver: String) {
    world.sys.host_name = Some(host);
    world.sys.host_ver = Some(ver);
}

#[given(expr = "a manifest declaring host {string} with version {string}")]
async fn given_manifest_declaring_host(world: &mut HostWorld, host: String, version: String) {
    let mut entries = BTreeMap::new();
    entries.insert(host, HostEntry { version });
    world.env.hosts = Some(HostDeclarations { strict: None, entries });
}

#[given(regex = r"^a registry with packages:$")]
async fn given_registry_packages(world: &mut HostWorld, step: &Step) {
    let table = step.table.as_ref().expect("data table required");
    for row in table.rows.iter().skip(1) {
        let name = row[0].clone();
        let hosts_str = &row[1];
        let hosts: Vec<String> = if hosts_str.is_empty() {
            Vec::new()
        } else {
            hosts_str.split(',').map(|s| s.trim().to_string()).collect()
        };
        world.registry.push(RegistryPackage { name, hosts });
    }
}

// =========================================================================
// When
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut HostWorld, cmd: String) {
    world.command = cmd;
    let report = environment::check(&world.env, &world.sys);
    world.report = Some(report);
}

#[when(expr = "the user searches for packages compatible with host {string}")]
async fn when_search_by_host(world: &mut HostWorld, host: String) {
    let packages: Vec<(&str, Option<&HostDeclarations>)> = world
        .registry
        .iter()
        .map(|p| {
            // Build a HostDeclarations on the fly and leak it for the lifetime
            // This is a test-only convenience; we box-leak so the reference lives long enough.
            if p.hosts.is_empty() {
                (p.name.as_str(), None)
            } else {
                let mut entries = BTreeMap::new();
                for h in &p.hosts {
                    entries.insert(h.clone(), HostEntry { version: "*".to_string() });
                }
                let decl = Box::new(HostDeclarations { strict: None, entries });
                (p.name.as_str(), Some(&*Box::leak(decl)))
            }
        })
        .collect();

    world.search_results = filter_by_host(&packages, &host).into_iter().map(String::from).collect();
}

// =========================================================================
// Then
// =========================================================================

#[then(expr = "the declared hosts include {string} and {string}")]
async fn then_declared_hosts_include(world: &mut HostWorld, h1: String, h2: String) {
    let hosts = declared_hosts(world.env.hosts.as_ref());
    assert!(hosts.contains(&h1.as_str()), "expected host '{h1}' in {hosts:?}");
    assert!(hosts.contains(&h2.as_str()), "expected host '{h2}' in {hosts:?}");
}

#[then(expr = "host compatibility is {string} for {string}")]
async fn then_host_compat(world: &mut HostWorld, expected: String, host: String) {
    let report = world.report.as_ref().expect("report should exist");
    let finding =
        report.findings.iter().find(|f| matches!(&f.kind, FindingKind::HostTool(h) if h == &host));

    match expected.as_str() {
        "ok" => {
            let f = finding.unwrap_or_else(|| {
                panic!(
                    "expected ok finding for host '{host}', got: {:?}",
                    report
                        .findings
                        .iter()
                        .map(|f| (&f.kind, &f.severity, &f.message))
                        .collect::<Vec<_>>()
                )
            });
            assert_eq!(
                f.severity,
                Severity::Ok,
                "expected ok for host '{host}', got {:?}: {}",
                f.severity,
                f.message
            );
        },
        "warning" => {
            let f = finding.unwrap_or_else(|| {
                panic!(
                    "expected warning finding for host '{host}', got: {:?}",
                    report
                        .findings
                        .iter()
                        .map(|f| (&f.kind, &f.severity, &f.message))
                        .collect::<Vec<_>>()
                )
            });
            assert_eq!(
                f.severity,
                Severity::Warning,
                "expected warning for host '{host}', got {:?}: {}",
                f.severity,
                f.message
            );
        },
        other => panic!("unknown expected result: {other}"),
    }
}

#[then(expr = "a warning is displayed: {string}")]
async fn then_warning_displayed(world: &mut HostWorld, msg: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found = report.findings.iter().any(|f| f.severity == Severity::Warning && f.message == msg);
    assert!(
        found,
        "expected warning '{msg}', found: {:?}",
        report.findings.iter().map(|f| (&f.severity, &f.message)).collect::<Vec<_>>()
    );
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut HostWorld, msg: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found = report.findings.iter().any(|f| f.severity == Severity::Error && f.message == msg);
    assert!(
        found,
        "expected error '{msg}', found: {:?}",
        report.findings.iter().map(|f| (&f.severity, &f.message)).collect::<Vec<_>>()
    );
}

#[then(expr = "no host compatibility findings are reported")]
async fn then_no_host_findings(world: &mut HostWorld) {
    let report = world.report.as_ref().expect("report should exist");
    let host_findings: Vec<_> =
        report.findings.iter().filter(|f| matches!(&f.kind, FindingKind::HostTool(_))).collect();
    assert!(host_findings.is_empty(), "expected no host findings, got: {host_findings:?}");
}

#[then(expr = "the doctor report includes host compatibility for {string}")]
async fn then_doctor_includes_host(world: &mut HostWorld, host: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found =
        report.findings.iter().any(|f| matches!(&f.kind, FindingKind::HostTool(h) if h == &host));
    assert!(found, "expected host compatibility finding for '{host}'");
}

#[then(expr = "the publish metadata includes host compatibility for {string} and {string}")]
async fn then_publish_metadata(world: &mut HostWorld, h1: String, h2: String) {
    let meta = host_metadata(world.env.hosts.as_ref());
    let names: Vec<&str> = meta.iter().map(|(n, _)| *n).collect();
    assert!(names.contains(&h1.as_str()), "expected '{h1}' in publish metadata {names:?}");
    assert!(names.contains(&h2.as_str()), "expected '{h2}' in publish metadata {names:?}");
}

#[then(expr = "the results include {string}")]
async fn then_results_include(world: &mut HostWorld, name: String) {
    assert!(
        world.search_results.contains(&name),
        "expected '{name}' in results {:?}",
        world.search_results
    );
}

#[then(expr = "the results do not include {string}")]
async fn then_results_exclude(world: &mut HostWorld, name: String) {
    assert!(
        !world.search_results.contains(&name),
        "expected '{name}' NOT in results {:?}",
        world.search_results
    );
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/environment");
    futures::executor::block_on(HostWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "host-versioning.feature"
        },
    ));
}
