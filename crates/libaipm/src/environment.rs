//! Environment dependency checking for AIPM plugins.
//!
//! Validates that a system meets the requirements declared in a manifest's
//! `[environment]` section: system tools on `PATH`, environment variables,
//! version constraints, and platform compatibility.

use std::collections::BTreeMap;
use std::fmt;

use crate::manifest::types::{Environment, EnvironmentVariables, HostDeclarations, VariableSpec};
use crate::version::{Requirement, Version};

// =========================================================================
// Types
// =========================================================================

/// Severity of an environment check finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Informational — the requirement is met.
    Ok,
    /// Soft warning — something is missing but `strict` is false.
    Warning,
    /// Hard error — a requirement is unmet and `strict` is true.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::Warning => f.write_str("warning"),
            Self::Error => f.write_str("error"),
        }
    }
}

/// A single finding from an environment check.
#[derive(Debug, Clone)]
pub struct Finding {
    /// What kind of requirement was checked.
    pub kind: FindingKind,
    /// The severity of the finding.
    pub severity: Severity,
    /// A human-readable message.
    pub message: String,
    /// An optional suggested fix.
    pub suggestion: Option<String>,
}

/// The kind of environment requirement that produced a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindingKind {
    /// A system tool on PATH.
    SystemTool(String),
    /// An environment variable.
    EnvVar(String),
    /// The aipm version requirement.
    AipmVersion,
    /// Platform compatibility.
    Platform,
    /// A runtime version constraint (e.g. `node >= 18.0.0`).
    Runtime(String),
    /// A host tool compatibility check (e.g. `claude`, `copilot`).
    HostTool(String),
}

/// Known AI host tool names for validation.
const KNOWN_HOSTS: &[&str] = &["claude", "copilot", "cursor", "windsurf"];

/// Full report from checking all environment requirements.
#[derive(Debug, Clone)]
pub struct Report {
    /// Individual findings.
    pub findings: Vec<Finding>,
}

impl Report {
    /// Returns `true` if any finding is an error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.findings.iter().any(|f| f.severity == Severity::Error)
    }

    /// Returns `true` if any finding is a warning.
    #[must_use]
    pub fn has_warnings(&self) -> bool {
        self.findings.iter().any(|f| f.severity == Severity::Warning)
    }

    /// Returns all findings that are warnings or errors.
    #[must_use]
    pub fn problems(&self) -> Vec<&Finding> {
        self.findings.iter().filter(|f| f.severity != Severity::Ok).collect()
    }
}

// =========================================================================
// Checker — injectable system queries
// =========================================================================

/// Abstraction over system queries so tests can inject fakes.
pub trait SystemQuery {
    /// Returns `true` if `tool` is available on `PATH`.
    fn tool_on_path(&self, tool: &str) -> bool;

    /// Returns the value of the named environment variable, or `None`.
    fn env_var(&self, name: &str) -> Option<String>;

    /// Returns the current aipm version string.
    fn aipm_version(&self) -> String;

    /// Returns the current platform identifier (e.g. `linux-x64`).
    fn current_platform(&self) -> String;

    /// Returns the installed version of a runtime, or `None`.
    fn runtime_version(&self, runtime: &str) -> Option<String>;

    /// Returns the active host tool identity (e.g. `"claude"`, `"copilot"`), or `None`.
    fn host_identity(&self) -> Option<String>;

    /// Returns the active host tool version, or `None`.
    fn host_version(&self) -> Option<String>;
}

/// Real system query that checks the actual environment.
pub struct RealSystem;

impl SystemQuery for RealSystem {
    fn tool_on_path(&self, tool: &str) -> bool {
        std::env::var_os("PATH")
            .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(tool).is_file()))
    }

    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn aipm_version(&self) -> String {
        crate::version().to_string()
    }

    fn current_platform(&self) -> String {
        let arch = std::env::consts::ARCH;
        let os = std::env::consts::OS;
        let mapped_arch = match arch {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        };
        format!("{os}-{mapped_arch}")
    }

    fn runtime_version(&self, _runtime: &str) -> Option<String> {
        None
    }

    fn host_identity(&self) -> Option<String> {
        std::env::var("AIPM_HOST").ok()
    }

    fn host_version(&self) -> Option<String> {
        std::env::var("AIPM_HOST_VERSION").ok()
    }
}

// =========================================================================
// Core check logic
// =========================================================================

/// Check all environment requirements declared in the manifest's
/// `[environment]` section.
#[must_use]
pub fn check(env: &Environment, sys: &dyn SystemQuery) -> Report {
    let mut findings = Vec::new();
    let strict = env.strict.unwrap_or(false);

    check_requires(env.requires.as_deref(), strict, sys, &mut findings);
    check_aipm_version(env.aipm.as_deref(), sys, &mut findings);
    check_platforms(env.platforms.as_deref(), sys, &mut findings);
    check_variables(env.variables.as_ref(), strict, sys, &mut findings);
    check_runtime(env.runtime.as_ref(), sys, &mut findings);
    check_hosts(env.hosts.as_ref(), strict, sys, &mut findings);

    Report { findings }
}

/// Check required system tools.
fn check_requires(
    requires: Option<&[String]>,
    strict: bool,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    let Some(tools) = requires else { return };

    for tool in tools {
        if sys.tool_on_path(tool) {
            findings.push(Finding {
                kind: FindingKind::SystemTool(tool.clone()),
                severity: Severity::Ok,
                message: format!("{tool} is available on PATH"),
                suggestion: None,
            });
        } else {
            let severity = if strict { Severity::Error } else { Severity::Warning };
            let prefix = if strict {
                "required environment dependency not found"
            } else {
                "missing required environment dependency"
            };
            findings.push(Finding {
                kind: FindingKind::SystemTool(tool.clone()),
                severity,
                message: format!("{prefix}: {tool}"),
                suggestion: Some(suggest_install(tool)),
            });
        }
    }
}

/// Check the aipm version requirement.
fn check_aipm_version(aipm_req: Option<&str>, sys: &dyn SystemQuery, findings: &mut Vec<Finding>) {
    let Some(req_str) = aipm_req else { return };

    let current_str = sys.aipm_version();
    let Ok(req) = Requirement::parse(req_str) else {
        findings.push(Finding {
            kind: FindingKind::AipmVersion,
            severity: Severity::Error,
            message: format!("invalid aipm version requirement: {req_str}"),
            suggestion: None,
        });
        return;
    };

    let Ok(current) = Version::parse(&current_str) else {
        findings.push(Finding {
            kind: FindingKind::AipmVersion,
            severity: Severity::Error,
            message: format!("cannot parse current aipm version: {current_str}"),
            suggestion: None,
        });
        return;
    };

    if req.matches(&current) {
        findings.push(Finding {
            kind: FindingKind::AipmVersion,
            severity: Severity::Ok,
            message: format!("aipm {current_str} satisfies {req_str}"),
            suggestion: None,
        });
    } else {
        findings.push(Finding {
            kind: FindingKind::AipmVersion,
            severity: Severity::Error,
            message: format!("requires aipm {}, found {current_str}", format_req(req_str)),
            suggestion: None,
        });
    }
}

/// Check platform compatibility.
fn check_platforms(
    platforms: Option<&[String]>,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    let Some(declared) = platforms.filter(|p| !p.is_empty()) else {
        return;
    };

    let current = sys.current_platform();
    if declared.iter().any(|p| p == &current) {
        findings.push(Finding {
            kind: FindingKind::Platform,
            severity: Severity::Ok,
            message: format!("current platform {current} is supported"),
            suggestion: None,
        });
    } else {
        findings.push(Finding {
            kind: FindingKind::Platform,
            severity: Severity::Warning,
            message: format!("current platform {current} not in supported platforms"),
            suggestion: None,
        });
    }
}

/// Check environment variable requirements.
fn check_variables(
    variables: Option<&EnvironmentVariables>,
    strict: bool,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    let Some(vars) = variables else { return };

    match vars {
        EnvironmentVariables::Simple { required } => {
            for name in required {
                check_single_env_var(name, strict, sys, findings);
            }
        },
        EnvironmentVariables::Detailed { required, spec } => {
            if let Some(req) = required {
                for name in req {
                    check_single_env_var(name, strict, sys, findings);
                }
            }
            if let Some(specs) = spec {
                for s in specs {
                    check_var_spec(s, sys, findings);
                }
            }
        },
    }
}

/// Check a single required environment variable by name.
fn check_single_env_var(
    name: &str,
    strict: bool,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    if sys.env_var(name).is_some() {
        findings.push(Finding {
            kind: FindingKind::EnvVar(name.to_string()),
            severity: Severity::Ok,
            message: format!("{name} is set"),
            suggestion: None,
        });
    } else {
        let severity = if strict { Severity::Error } else { Severity::Warning };
        findings.push(Finding {
            kind: FindingKind::EnvVar(name.to_string()),
            severity,
            message: format!("missing required environment variable: {name}"),
            suggestion: None,
        });
    }
}

/// Check a detailed variable specification.
fn check_var_spec(spec: &VariableSpec, sys: &dyn SystemQuery, findings: &mut Vec<Finding>) {
    let is_required = spec.required.unwrap_or(false);
    let value = sys.env_var(&spec.name);

    match (is_required, &value, &spec.default) {
        (true, None, _) => {
            findings.push(Finding {
                kind: FindingKind::EnvVar(spec.name.clone()),
                severity: Severity::Warning,
                message: format!("missing required environment variable: {}", spec.name),
                suggestion: spec.description.clone(),
            });
        },
        (false, None, Some(default)) => {
            findings.push(Finding {
                kind: FindingKind::EnvVar(spec.name.clone()),
                severity: Severity::Ok,
                message: format!("{} not set, using default: {default}", spec.name),
                suggestion: None,
            });
        },
        _ => {
            findings.push(Finding {
                kind: FindingKind::EnvVar(spec.name.clone()),
                severity: Severity::Ok,
                message: format!("{} is set", spec.name),
                suggestion: None,
            });
        },
    }
}

/// Check runtime version constraints.
fn check_runtime(
    runtime: Option<&BTreeMap<String, String>>,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    let Some(rt) = runtime else { return };

    for (name, req_str) in rt {
        let Ok(req) = Requirement::parse(req_str) else {
            findings.push(Finding {
                kind: FindingKind::Runtime(name.clone()),
                severity: Severity::Error,
                message: format!("invalid runtime version requirement for {name}: {req_str}"),
                suggestion: None,
            });
            continue;
        };

        let Some(ver_str) = sys.runtime_version(name) else {
            findings.push(Finding {
                kind: FindingKind::Runtime(name.clone()),
                severity: Severity::Warning,
                message: format!("{name} is not installed"),
                suggestion: Some(format!("Install {name}")),
            });
            continue;
        };

        let Ok(ver) = Version::parse(&ver_str) else {
            findings.push(Finding {
                kind: FindingKind::Runtime(name.clone()),
                severity: Severity::Warning,
                message: format!("cannot parse {name} version: {ver_str}"),
                suggestion: None,
            });
            continue;
        };

        if req.matches(&ver) {
            findings.push(Finding {
                kind: FindingKind::Runtime(name.clone()),
                severity: Severity::Ok,
                message: format!("{name} {ver_str} satisfies {req_str}"),
                suggestion: None,
            });
        } else {
            findings.push(Finding {
                kind: FindingKind::Runtime(name.clone()),
                severity: Severity::Warning,
                message: format!(
                    "MCP server requires {name} {}, found {ver_str}",
                    format_req(req_str)
                ),
                suggestion: None,
            });
        }
    }
}

/// Normalize a version requirement string for display, inserting a space
/// after comparison operators (e.g. `>=0.5.0` → `>= 0.5.0`).
/// Check host tool compatibility declarations.
fn check_hosts(
    hosts: Option<&HostDeclarations>,
    env_strict: bool,
    sys: &dyn SystemQuery,
    findings: &mut Vec<Finding>,
) {
    let Some(decl) = hosts else { return };
    let strict = decl.strict.unwrap_or(env_strict);

    for name in decl.entries.keys() {
        if !KNOWN_HOSTS.contains(&name.as_str()) {
            findings.push(Finding {
                kind: FindingKind::HostTool(name.clone()),
                severity: Severity::Warning,
                message: format!("unrecognized host tool: {name}"),
                suggestion: Some(format!("known hosts: {}", KNOWN_HOSTS.join(", "))),
            });
        }
    }

    let active_host = sys.host_identity();
    let active_version = sys.host_version();

    if let (Some(host), Some(ver_str)) = (&active_host, &active_version) {
        if let Some(entry) = decl.entries.get(host.as_str()) {
            let Ok(req) = Requirement::parse(&entry.version) else {
                findings.push(Finding {
                    kind: FindingKind::HostTool(host.clone()),
                    severity: Severity::Error,
                    message: format!(
                        "invalid host version requirement for {host}: {}",
                        entry.version
                    ),
                    suggestion: None,
                });
                return;
            };

            let Ok(ver) = Version::parse(ver_str) else {
                findings.push(Finding {
                    kind: FindingKind::HostTool(host.clone()),
                    severity: Severity::Warning,
                    message: format!("cannot parse host {host} version: {ver_str}"),
                    suggestion: None,
                });
                return;
            };

            if req.matches(&ver) {
                findings.push(Finding {
                    kind: FindingKind::HostTool(host.clone()),
                    severity: Severity::Ok,
                    message: format!("host {host} {ver_str} satisfies {}", entry.version),
                    suggestion: None,
                });
            } else {
                let severity = if strict { Severity::Error } else { Severity::Warning };
                findings.push(Finding {
                    kind: FindingKind::HostTool(host.clone()),
                    severity,
                    message: format!(
                        "host {host} version {ver_str} does not satisfy {}",
                        entry.version
                    ),
                    suggestion: None,
                });
            }
        }
    }
}

/// Return the list of declared host names from host declarations.
#[must_use]
pub fn declared_hosts(hosts: Option<&HostDeclarations>) -> Vec<&str> {
    hosts.map_or_else(Vec::new, |decl| decl.entries.keys().map(String::as_str).collect())
}

/// Return host compatibility metadata suitable for publish/registry indexing.
#[must_use]
pub fn host_metadata(hosts: Option<&HostDeclarations>) -> Vec<(&str, &str)> {
    hosts.map_or_else(Vec::new, |decl| {
        decl.entries.iter().map(|(name, entry)| (name.as_str(), entry.version.as_str())).collect()
    })
}

/// Filter packages by host compatibility: a package is compatible with a host
/// if it declares that host, or if it has no host declarations (host-agnostic).
#[must_use]
pub fn filter_by_host<'a>(
    packages: &'a [(&'a str, Option<&'a HostDeclarations>)],
    host: &str,
) -> Vec<&'a str> {
    packages
        .iter()
        .filter(|(_, hosts)| hosts.as_ref().is_none_or(|decl| decl.entries.contains_key(host)))
        .map(|(name, _)| *name)
        .collect()
}

fn format_req(req: &str) -> String {
    let mut result = String::with_capacity(req.len() + 2);
    let mut chars = req.chars().peekable();
    while let Some(ch) = chars.next() {
        result.push(ch);
        if (ch == '>' || ch == '<') && chars.peek().is_some_and(char::is_ascii_digit) {
            result.push(' ');
        } else if ch == '=' && chars.peek().is_some_and(char::is_ascii_digit) && result.len() >= 2 {
            let prev = result.as_bytes().get(result.len() - 2).copied();
            if prev == Some(b'>') || prev == Some(b'<') {
                result.push(' ');
            }
        }
    }
    result
}

/// Suggest an installation command for a missing tool.
fn suggest_install(tool: &str) -> String {
    match tool {
        "git" => "Install git: https://git-scm.com/downloads".to_string(),
        "docker" => "Install docker: https://docs.docker.com/get-docker/".to_string(),
        "node" | "nodejs" => "Install Node.js: https://nodejs.org/".to_string(),
        "python" | "python3" => "Install Python: https://www.python.org/downloads/".to_string(),
        other => format!("Install {other}"),
    }
}

/// Get the list of variable specs with their descriptions from an environment.
#[must_use]
pub fn variable_specs(env: &Environment) -> Vec<&VariableSpec> {
    match &env.variables {
        Some(EnvironmentVariables::Detailed { spec: Some(specs), .. }) => specs.iter().collect(),
        _ => Vec::new(),
    }
}

// =========================================================================
// Tests
// =========================================================================

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn check_tools_all_present() {
        let env = Environment {
            requires: Some(vec!["git".to_string(), "docker".to_string()]),
            ..Environment::default()
        };
        let sys = FakeSystem {
            tools: vec!["git".to_string(), "docker".to_string()],
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(!report.has_warnings());
        assert_eq!(report.findings.len(), 2);
    }

    #[test]
    fn check_tools_missing_warns() {
        let env =
            Environment { requires: Some(vec!["docker".to_string()]), ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f
            .message
            .contains("missing required environment dependency: docker")));
    }

    #[test]
    fn check_tools_missing_strict_errors() {
        let env = Environment {
            requires: Some(vec!["git".to_string()]),
            strict: Some(true),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_errors());
        assert!(report
            .findings
            .first()
            .is_some_and(|f| f.message.contains("required environment dependency not found: git")));
    }

    #[test]
    fn check_env_vars_present() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Simple {
                required: vec!["OPENAI_API_KEY".to_string()],
            }),
            ..Environment::default()
        };
        let mut vars = BTreeMap::new();
        vars.insert("OPENAI_API_KEY".to_string(), "sk-test".to_string());
        let sys = FakeSystem { env_vars: vars, ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(!report.has_warnings());
    }

    #[test]
    fn check_env_vars_missing_warns() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Simple {
                required: vec!["OPENAI_API_KEY".to_string()],
            }),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f
            .message
            .contains("missing required environment variable: OPENAI_API_KEY")));
    }

    #[test]
    fn check_aipm_version_satisfied() {
        let env = Environment { aipm: Some(">=0.5.0".to_string()), ..Environment::default() };
        let sys = FakeSystem { aipm_version: "1.0.0".to_string(), ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(!report.has_errors());
    }

    #[test]
    fn check_aipm_version_too_low() {
        let env = Environment { aipm: Some(">=0.5.0".to_string()), ..Environment::default() };
        let sys = FakeSystem { aipm_version: "0.3.0".to_string(), ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(report.has_errors());
        assert!(report
            .findings
            .first()
            .is_some_and(|f| f.message.contains("requires aipm >= 0.5.0, found 0.3.0")));
    }

    #[test]
    fn check_platform_compatible() {
        let env = Environment {
            platforms: Some(vec!["linux-x64".to_string()]),
            ..Environment::default()
        };
        let sys = FakeSystem { platform: "linux-x64".to_string(), ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(!report.has_warnings());
    }

    #[test]
    fn check_platform_incompatible() {
        let env = Environment {
            platforms: Some(vec![
                "linux-x64".to_string(),
                "macos-arm64".to_string(),
                "windows-x64".to_string(),
            ]),
            ..Environment::default()
        };
        let sys = FakeSystem { platform: "linux-arm64".to_string(), ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f
            .message
            .contains("current platform linux-arm64 not in supported platforms")));
    }

    #[test]
    fn check_runtime_version_mismatch() {
        let mut rt = BTreeMap::new();
        rt.insert("node".to_string(), ">=18.0.0".to_string());
        let env = Environment { runtime: Some(rt), ..Environment::default() };
        let mut runtimes = BTreeMap::new();
        runtimes.insert("node".to_string(), "16.0.0".to_string());
        let sys = FakeSystem { runtimes, ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f
            .message
            .contains("MCP server requires node >= 18.0.0, found 16.0.0")));
    }

    #[test]
    fn suggest_install_known_tools() {
        assert!(suggest_install("git").contains("git-scm.com"));
        assert!(suggest_install("docker").contains("docker.com"));
        assert!(suggest_install("node").contains("nodejs.org"));
        assert!(suggest_install("unknown-tool").contains("Install unknown-tool"));
    }

    #[test]
    fn variable_specs_returns_detailed_specs() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Detailed {
                required: None,
                spec: Some(vec![VariableSpec {
                    name: "KEY".to_string(),
                    description: Some("A key".to_string()),
                    required: Some(true),
                    default: None,
                }]),
            }),
            ..Environment::default()
        };
        let specs = variable_specs(&env);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs.first().map(|s| s.name.as_str()), Some("KEY"));
    }

    #[test]
    fn variable_specs_returns_empty_for_simple() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Simple { required: vec!["X".to_string()] }),
            ..Environment::default()
        };
        assert!(variable_specs(&env).is_empty());
    }

    #[test]
    fn variable_specs_returns_empty_for_none() {
        let env = Environment::default();
        assert!(variable_specs(&env).is_empty());
    }

    #[test]
    fn report_problems_filters_ok() {
        let env = Environment {
            requires: Some(vec!["git".to_string(), "docker".to_string()]),
            ..Environment::default()
        };
        let sys = FakeSystem { tools: vec!["git".to_string()], ..FakeSystem::default() };
        let report = check(&env, &sys);
        let problems = report.problems();
        assert_eq!(problems.len(), 1);
        assert!(problems.first().is_some_and(|f| f.message.contains("docker")));
    }

    #[test]
    fn severity_display() {
        assert_eq!(format!("{}", Severity::Ok), "ok");
        assert_eq!(format!("{}", Severity::Warning), "warning");
        assert_eq!(format!("{}", Severity::Error), "error");
    }

    #[test]
    fn check_var_spec_with_default() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Detailed {
                required: None,
                spec: Some(vec![VariableSpec {
                    name: "LOG_LEVEL".to_string(),
                    description: Some("Logging verbosity".to_string()),
                    required: Some(false),
                    default: Some("info".to_string()),
                }]),
            }),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(!report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("using default")));
    }

    #[test]
    fn check_runtime_not_installed() {
        let mut rt = BTreeMap::new();
        rt.insert("node".to_string(), ">=18.0.0".to_string());
        let env = Environment { runtime: Some(rt), ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("not installed")));
    }

    #[test]
    fn check_empty_environment() {
        let env = Environment::default();
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn check_invalid_aipm_requirement() {
        let env = Environment { aipm: Some("not-a-version".to_string()), ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_errors());
        assert!(report
            .findings
            .first()
            .is_some_and(|f| f.message.contains("invalid aipm version requirement")));
    }

    #[test]
    fn check_invalid_runtime_requirement() {
        let mut rt = BTreeMap::new();
        rt.insert("node".to_string(), "???".to_string());
        let env = Environment { runtime: Some(rt), ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_errors());
    }

    #[test]
    fn check_runtime_unparseable_version() {
        let mut rt = BTreeMap::new();
        rt.insert("node".to_string(), ">=18.0.0".to_string());
        let env = Environment { runtime: Some(rt), ..Environment::default() };
        let mut runtimes = BTreeMap::new();
        runtimes.insert("node".to_string(), "not-semver".to_string());
        let sys = FakeSystem { runtimes, ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("cannot parse")));
    }

    #[test]
    fn check_platforms_none_is_universal() {
        let env = Environment { platforms: None, ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(!report.has_warnings());
        assert!(report.findings.is_empty());
    }

    #[test]
    fn check_platforms_empty_is_universal() {
        let env = Environment { platforms: Some(Vec::new()), ..Environment::default() };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(!report.has_warnings());
    }

    #[test]
    fn check_detailed_vars_with_required_list() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Detailed {
                required: Some(vec!["DB_URL".to_string()]),
                spec: None,
            }),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("DB_URL")));
    }

    #[test]
    fn format_req_inserts_space() {
        assert_eq!(format_req(">=0.5.0"), ">= 0.5.0");
        assert_eq!(format_req(">=18.0.0"), ">= 18.0.0");
        assert_eq!(format_req(">1.0.0"), "> 1.0.0");
        assert_eq!(format_req("<2.0.0"), "< 2.0.0");
        assert_eq!(format_req("<=3.0.0"), "<= 3.0.0");
    }

    #[test]
    fn format_req_preserves_already_spaced() {
        assert_eq!(format_req(">= 0.5.0"), ">= 0.5.0");
    }

    #[test]
    fn format_req_preserves_caret_tilde() {
        assert_eq!(format_req("^1.0.0"), "^1.0.0");
        assert_eq!(format_req("~1.0.0"), "~1.0.0");
    }

    #[test]
    fn suggest_install_python() {
        assert!(suggest_install("python").contains("python.org"));
        assert!(suggest_install("python3").contains("python.org"));
    }

    #[test]
    fn suggest_install_nodejs() {
        assert!(suggest_install("nodejs").contains("nodejs.org"));
    }

    #[test]
    fn check_runtime_version_satisfied() {
        let mut rt = BTreeMap::new();
        rt.insert("node".to_string(), ">=18.0.0".to_string());
        let env = Environment { runtime: Some(rt), ..Environment::default() };
        let mut runtimes = BTreeMap::new();
        runtimes.insert("node".to_string(), "20.0.0".to_string());
        let sys = FakeSystem { runtimes, ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(!report.has_warnings());
        assert!(!report.has_errors());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("satisfies")));
    }

    #[test]
    fn check_aipm_invalid_current_version() {
        let env = Environment { aipm: Some(">=0.5.0".to_string()), ..Environment::default() };
        let sys = FakeSystem { aipm_version: "not-semver".to_string(), ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(report.has_errors());
        assert!(report
            .findings
            .first()
            .is_some_and(|f| f.message.contains("cannot parse current aipm version")));
    }

    #[test]
    fn check_var_spec_required_set() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Detailed {
                required: None,
                spec: Some(vec![VariableSpec {
                    name: "KEY".to_string(),
                    description: Some("A key".to_string()),
                    required: Some(true),
                    default: None,
                }]),
            }),
            ..Environment::default()
        };
        let mut vars = BTreeMap::new();
        vars.insert("KEY".to_string(), "val".to_string());
        let sys = FakeSystem { env_vars: vars, ..FakeSystem::default() };
        let report = check(&env, &sys);
        assert!(!report.has_warnings());
        assert!(report.findings.first().is_some_and(|f| f.message.contains("KEY is set")));
    }

    #[test]
    fn check_var_spec_not_required_not_set_no_default() {
        let env = Environment {
            variables: Some(EnvironmentVariables::Detailed {
                required: None,
                spec: Some(vec![VariableSpec {
                    name: "OPT".to_string(),
                    description: None,
                    required: Some(false),
                    default: None,
                }]),
            }),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        // Not required and no default → still OK (falls through to _ arm)
        assert!(!report.has_warnings());
    }

    #[test]
    fn check_hosts_valid_match() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("4.1.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(!report.has_warnings());
        assert!(report.findings.iter().any(|f| f.message.contains("satisfies")));
    }

    #[test]
    fn check_hosts_version_mismatch_warns() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("3.5.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.iter().any(|f| f.message.contains("does not satisfy")));
    }

    #[test]
    fn check_hosts_strict_errors() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: Some(true), entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("3.5.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(report.has_errors());
    }

    #[test]
    fn check_hosts_unrecognized_warns() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("unknown-editor".to_string(), HostEntry { version: ">=1.0.0".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem::default();
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.iter().any(|f| f.message.contains("unrecognized host tool")));
    }

    #[test]
    fn check_hosts_no_declarations() {
        let env = Environment::default();
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("4.0.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        let host_findings: Vec<_> = report
            .findings
            .iter()
            .filter(|f| matches!(&f.kind, FindingKind::HostTool(_)))
            .collect();
        assert!(host_findings.is_empty());
    }

    #[test]
    fn check_hosts_wildcard_accepts_any() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("windsurf".to_string(), HostEntry { version: "*".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("windsurf".to_string()),
            host_ver: Some("0.1.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(!report.has_errors());
        assert!(!report.has_warnings());
    }

    #[test]
    fn check_hosts_invalid_requirement() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: "???".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("4.0.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(report.has_errors());
        assert!(report
            .findings
            .iter()
            .any(|f| f.message.contains("invalid host version requirement")));
    }

    #[test]
    fn check_hosts_unparseable_version() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let env = Environment {
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("not-semver".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(report.has_warnings());
        assert!(report.findings.iter().any(|f| f.message.contains("cannot parse host")));
    }

    #[test]
    fn declared_hosts_returns_names() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        entries.insert("copilot".to_string(), HostEntry { version: ">=1.90.0".to_string() });
        let decl = HostDeclarations { strict: None, entries };
        let hosts = declared_hosts(Some(&decl));
        assert!(hosts.contains(&"claude"));
        assert!(hosts.contains(&"copilot"));
    }

    #[test]
    fn declared_hosts_returns_empty_for_none() {
        assert!(declared_hosts(None).is_empty());
    }

    #[test]
    fn host_metadata_returns_entries() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let decl = HostDeclarations { strict: None, entries };
        let meta = host_metadata(Some(&decl));
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0], ("claude", ">=4.0.0"));
    }

    #[test]
    fn host_metadata_returns_empty_for_none() {
        assert!(host_metadata(None).is_empty());
    }

    #[test]
    fn filter_by_host_includes_agnostic() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: "*".to_string() });
        let decl = HostDeclarations { strict: None, entries };
        let packages: Vec<(&str, Option<&HostDeclarations>)> =
            vec![("plugin-a", Some(&decl)), ("plugin-b", None)];
        let results = filter_by_host(&packages, "claude");
        assert!(results.contains(&"plugin-a"));
        assert!(results.contains(&"plugin-b"));
    }

    #[test]
    fn filter_by_host_excludes_incompatible() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("cursor".to_string(), HostEntry { version: "*".to_string() });
        let decl = HostDeclarations { strict: None, entries };
        let packages: Vec<(&str, Option<&HostDeclarations>)> = vec![("plugin-a", Some(&decl))];
        let results = filter_by_host(&packages, "claude");
        assert!(results.is_empty());
    }

    #[test]
    fn check_hosts_env_strict_fallback() {
        use crate::manifest::types::{HostDeclarations, HostEntry};
        let mut entries = BTreeMap::new();
        entries.insert("claude".to_string(), HostEntry { version: ">=4.0.0".to_string() });
        let env = Environment {
            strict: Some(true),
            hosts: Some(HostDeclarations { strict: None, entries }),
            ..Environment::default()
        };
        let sys = FakeSystem {
            host_name: Some("claude".to_string()),
            host_ver: Some("3.5.0".to_string()),
            ..FakeSystem::default()
        };
        let report = check(&env, &sys);
        assert!(report.has_errors());
    }
}
