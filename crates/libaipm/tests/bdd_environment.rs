//! BDD test harness for environment dependency feature scenarios.
//!
//! Tests the environment module against
//! `tests/features/environment/dependencies.feature`.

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
use libaipm::environment::{self, FindingKind, Report, Severity, SystemQuery};
use libaipm::manifest::types::{Environment, EnvironmentVariables};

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
}

impl Default for FakeSystem {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            env_vars: BTreeMap::new(),
            aipm_version: "1.0.0".to_string(),
            platform: "linux-x64".to_string(),
            runtimes: BTreeMap::new(),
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
        None
    }

    fn host_version(&self) -> Option<String> {
        None
    }
}

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct EnvWorld {
    env: Environment,
    sys: FakeSystem,
    report: Option<Report>,
    checked_tools: Vec<String>,
    checked_vars: Vec<String>,
    command: String,
}

impl Default for EnvWorld {
    fn default() -> Self {
        Self {
            env: Environment::default(),
            sys: FakeSystem::default(),
            report: None,
            checked_tools: Vec::new(),
            checked_vars: Vec::new(),
            command: String::new(),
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

#[given(expr = "a manifest with environment dependencies:")]
async fn given_manifest_env_deps(world: &mut EnvWorld, step: &Step) {
    world.env = parse_env_from_docstring(step);
}

#[given(expr = "a manifest requiring {string}")]
async fn given_manifest_requiring_tool(world: &mut EnvWorld, tool: String) {
    world.env.requires = Some(vec![tool]);
}

#[given(expr = "{string} is not installed on the system")]
async fn given_tool_not_installed(world: &mut EnvWorld, tool: String) {
    world.sys.tools.retain(|t| t != &tool);
}

#[given(expr = "a manifest with:")]
async fn given_manifest_with(world: &mut EnvWorld, step: &Step) {
    world.env = parse_env_from_docstring(step);
}

#[given(expr = "{string} is not available on PATH")]
async fn given_tool_not_on_path(world: &mut EnvWorld, tool: String) {
    world.sys.tools.retain(|t| t != &tool);
}

#[given(expr = "a manifest requiring env var {string}")]
async fn given_manifest_requiring_env_var(world: &mut EnvWorld, var: String) {
    world.env.variables = Some(EnvironmentVariables::Simple { required: vec![var] });
}

#[given(expr = "the environment variable {string} is not set")]
async fn given_env_var_not_set(world: &mut EnvWorld, var: String) {
    world.sys.env_vars.remove(&var);
}

#[given(expr = "the installed aipm version is {string}")]
async fn given_aipm_version(world: &mut EnvWorld, ver: String) {
    world.sys.aipm_version = ver;
}

#[given(expr = "the current platform is {string}")]
async fn given_platform(world: &mut EnvWorld, plat: String) {
    world.sys.platform = plat;
}

#[given(expr = "a package containing an MCP server that requires Node.js")]
async fn given_mcp_server_package(_world: &mut EnvWorld) {
    // Context-only step, the manifest declares runtime requirements separately.
}

#[given(expr = "the manifest declares:")]
async fn given_manifest_declares(world: &mut EnvWorld, step: &Step) {
    let parsed = parse_env_from_docstring(step);
    // Merge parsed fields into existing env
    if parsed.runtime.is_some() {
        world.env.runtime = parsed.runtime;
    }
    if parsed.requires.is_some() {
        world.env.requires = parsed.requires;
    }
    if parsed.aipm.is_some() {
        world.env.aipm = parsed.aipm;
    }
    if parsed.platforms.is_some() {
        world.env.platforms = parsed.platforms;
    }
    if parsed.variables.is_some() {
        world.env.variables = parsed.variables;
    }
    if parsed.strict.is_some() {
        world.env.strict = parsed.strict;
    }
}

#[given(expr = "Node.js version {string} is installed")]
async fn given_nodejs_version(world: &mut EnvWorld, ver: String) {
    world.sys.runtimes.insert("node".to_string(), ver);
}

#[given(expr = "a project with multiple installed packages having environment requirements")]
async fn given_project_with_multiple_packages(world: &mut EnvWorld) {
    world.env.requires = Some(vec!["git".to_string(), "docker".to_string()]);
    world.env.variables =
        Some(EnvironmentVariables::Simple { required: vec!["OPENAI_API_KEY".to_string()] });
    // git is available, docker is not
    world.sys.tools.push("git".to_string());
    // OPENAI_API_KEY is set
    world.sys.env_vars.insert("OPENAI_API_KEY".to_string(), "sk-test".to_string());
}

#[given(expr = "a package requiring {string} which is not installed")]
async fn given_package_requiring_missing_tool(world: &mut EnvWorld, tool: String) {
    world.env.requires = Some(vec![tool.clone()]);
    world.sys.tools.retain(|t| t != &tool);
}

// =========================================================================
// When
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut EnvWorld, cmd: String) {
    world.command = cmd;
    let report = environment::check(&world.env, &world.sys);
    world.report = Some(report);
}

// =========================================================================
// Then
// =========================================================================

#[then(expr = "the command checks that {string} is available on PATH")]
async fn then_checks_tool(world: &mut EnvWorld, tool: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found =
        report.findings.iter().any(|f| matches!(&f.kind, FindingKind::SystemTool(t) if t == &tool));
    assert!(found, "expected a finding for tool '{tool}'");
    world.checked_tools.push(tool);
}

#[then(expr = "a warning is displayed: {string}")]
async fn then_warning_displayed(world: &mut EnvWorld, msg: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found = report.findings.iter().any(|f| f.severity == Severity::Warning && f.message == msg);
    assert!(
        found,
        "expected warning '{msg}', found: {:?}",
        report.findings.iter().map(|f| (&f.severity, &f.message)).collect::<Vec<_>>()
    );
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut EnvWorld, msg: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found = report.findings.iter().any(|f| f.severity == Severity::Error && f.message == msg);
    assert!(
        found,
        "expected error '{msg}', found: {:?}",
        report.findings.iter().map(|f| (&f.severity, &f.message)).collect::<Vec<_>>()
    );
}

#[then(expr = "the validator checks for the presence of {string}")]
async fn then_validator_checks_var(world: &mut EnvWorld, var: String) {
    let report = world.report.as_ref().expect("report should exist");
    let found =
        report.findings.iter().any(|f| matches!(&f.kind, FindingKind::EnvVar(v) if v == &var));
    assert!(found, "expected a finding for env var '{var}'");
    world.checked_vars.push(var);
}

#[then(expr = "the environment variable requirements are listed with descriptions")]
async fn then_env_var_listed_with_descriptions(world: &mut EnvWorld) {
    let specs = environment::variable_specs(&world.env);
    assert!(!specs.is_empty(), "expected variable specs with descriptions");
    for spec in &specs {
        assert!(spec.description.is_some(), "expected description for '{}'", spec.name);
    }
}

#[then(expr = "all environment requirements across all installed packages are checked")]
async fn then_all_requirements_checked(world: &mut EnvWorld) {
    let report = world.report.as_ref().expect("report should exist");
    assert!(!report.findings.is_empty(), "expected findings from doctor check");
}

#[then(expr = "a summary report shows which requirements are met and which are missing")]
async fn then_summary_report(world: &mut EnvWorld) {
    let report = world.report.as_ref().expect("report should exist");
    let ok_count = report.findings.iter().filter(|f| f.severity == Severity::Ok).count();
    let problem_count = report.problems().len();
    assert!(ok_count > 0, "expected some met requirements");
    assert!(problem_count > 0, "expected some missing requirements");
}

#[then(expr = "the report includes the missing requirement")]
async fn then_report_includes_missing(world: &mut EnvWorld) {
    let report = world.report.as_ref().expect("report should exist");
    let has_missing = report.findings.iter().any(|f| f.severity != Severity::Ok);
    assert!(has_missing, "expected at least one missing requirement in report");
}

#[then(expr = "a suggested installation command is provided")]
async fn then_suggested_install(world: &mut EnvWorld) {
    let report = world.report.as_ref().expect("report should exist");
    let has_suggestion = report.findings.iter().any(|f| f.suggestion.is_some());
    assert!(has_suggestion, "expected at least one finding with a suggestion");
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/environment");
    futures::executor::block_on(EnvWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "dependencies.feature"
        },
    ));
}
