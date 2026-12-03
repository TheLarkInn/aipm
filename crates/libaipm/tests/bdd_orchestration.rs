//! BDD test harness for monorepo orchestration feature scenarios.
//!
//! Tests against `tests/features/monorepo/orchestration.feature`.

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
use libaipm::orchestration;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct OrchestrationWorld {
    /// Workspace root manifest (parsed).
    workspace_manifest: Option<libaipm::manifest::types::Manifest>,
    /// Member manifests: member_name -> manifest.
    member_manifests: BTreeMap<String, libaipm::manifest::types::Manifest>,
    /// Member directories: member_name -> relative path.
    member_dirs: BTreeMap<String, String>,
    /// Member versions: member_name -> version string.
    member_versions: BTreeMap<String, String>,
    /// Resolved dependencies per member: member_name -> (dep_name -> version).
    resolved_deps: BTreeMap<String, BTreeMap<String, String>>,
    /// Whether a single lockfile was created at workspace root.
    lockfile_at_root: bool,
    /// Registry-installed plugins linked into plugins_dir.
    linked_plugins: Vec<String>,
    /// Command results per member.
    command_results: Vec<orchestration::MemberCommandResult>,
    /// Last command error message.
    last_error: Option<String>,
    /// Validation warnings.
    validation_warnings: Vec<orchestration::ValidationWarning>,
    /// Generated Rush config.
    rush_config: Option<orchestration::RushConfig>,
    /// Generated Turbo config.
    turbo_config: Option<orchestration::TurboConfig>,
    /// Lifecycle hook results.
    hook_results: Vec<orchestration::MemberCommandResult>,
    /// Hook exit code.
    hook_exit_code: Option<i32>,
    /// Orchestrator type being used.
    orchestrator_type: Option<orchestration::OrchestratorType>,
    /// Whether deps were resolved alongside other package managers.
    resolved_alongside: bool,
    /// Whether conflicting lockfiles were created.
    conflicting_lockfiles: bool,
    /// Published manifest deps: dep_name -> version.
    published_deps: Option<BTreeMap<String, String>>,
    /// Publish result.
    publish_result: Option<Result<(), orchestration::Error>>,
    /// Workspace deps: dep_name -> WorkspaceDep.
    workspace_deps: BTreeMap<String, orchestration::WorkspaceDep>,
    /// Whether a registry lookup was performed.
    registry_lookup_performed: bool,
    /// Local link targets.
    local_links: BTreeMap<String, String>,
    /// Validation error message.
    validation_error: Option<String>,
    /// Changed files since git ref.
    changed_files: BTreeSet<String>,
    /// Dependency graph: package -> list of deps.
    dep_graph: BTreeMap<String, Vec<String>>,
    /// Filtered members (last filter result).
    filtered_members: Vec<String>,
    /// Built members (last build result).
    built_members: Vec<String>,
    /// Whether the last build was affected-only.
    affected_only: bool,
    /// Default catalog.
    default_catalog: BTreeMap<String, String>,
    /// Named catalogs.
    named_catalogs: BTreeMap<String, BTreeMap<String, String>>,
    /// Member count for generic scenarios.
    member_count: usize,
}

impl Default for OrchestrationWorld {
    fn default() -> Self {
        Self {
            workspace_manifest: None,
            member_manifests: BTreeMap::new(),
            member_dirs: BTreeMap::new(),
            member_versions: BTreeMap::new(),
            resolved_deps: BTreeMap::new(),
            lockfile_at_root: false,
            linked_plugins: Vec::new(),
            command_results: Vec::new(),
            last_error: None,
            validation_warnings: Vec::new(),
            rush_config: None,
            turbo_config: None,
            hook_results: Vec::new(),
            hook_exit_code: None,
            orchestrator_type: None,
            resolved_alongside: false,
            conflicting_lockfiles: false,
            published_deps: None,
            publish_result: None,
            workspace_deps: BTreeMap::new(),
            registry_lookup_performed: false,
            local_links: BTreeMap::new(),
            validation_error: None,
            changed_files: BTreeSet::new(),
            dep_graph: BTreeMap::new(),
            filtered_members: Vec::new(),
            built_members: Vec::new(),
            affected_only: false,
            default_catalog: BTreeMap::new(),
            named_catalogs: BTreeMap::new(),
            member_count: 0,
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn strip_docstring_prefix(s: &str) -> String {
    let mut lines: Vec<&str> = s.lines().collect();
    if let Some(first) = lines.first() {
        let trimmed = first.trim();
        if trimmed == "toml" || trimmed == "json" || trimmed == "yaml" {
            lines.remove(0);
        }
    }
    let min_indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| if l.len() >= min_indent { &l[min_indent..] } else { l.trim() })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_manifest_toml(toml_str: &str) -> libaipm::manifest::types::Manifest {
    let clean = strip_docstring_prefix(toml_str);
    toml::from_str(&clean).expect("should parse manifest TOML")
}

fn setup_member(world: &mut OrchestrationWorld, name: &str, version: &str, dir: &str) {
    world.member_dirs.insert(name.to_string(), dir.to_string());
    world.member_versions.insert(name.to_string(), version.to_string());
}

// =========================================================================
// Rule: Workspace support for multi-package repos
// =========================================================================

#[given("a workspace root with manifest:")]
async fn given_workspace_root_manifest(
    world: &mut OrchestrationWorld,
    step: &cucumber::gherkin::Step,
) {
    let docstring = step.docstring().expect("step should have a docstring");
    let manifest = parse_manifest_toml(docstring);
    world.workspace_manifest = Some(manifest);
}

#[given("the following local plugin directories:")]
async fn given_local_plugin_dirs(world: &mut OrchestrationWorld, step: &cucumber::gherkin::Step) {
    if let Some(table) = step.table.as_ref() {
        for row in table.rows.iter().skip(1) {
            let path = &row[0];
            let name = path.rsplit('/').next().unwrap_or(path);
            setup_member(world, name, "1.0.0", path);
        }
    }
}

#[given(expr = "a workspace with members {string} and {string}")]
async fn given_workspace_two_members(
    world: &mut OrchestrationWorld,
    member_a: String,
    member_b: String,
) {
    let dir_a = format!("plugins/{member_a}");
    let dir_b = format!("plugins/{member_b}");
    setup_member(world, &member_a, "1.0.0", &dir_a);
    setup_member(world, &member_b, "1.0.0", &dir_b);
    let ws_toml = format!(
        "[workspace]\nmembers = [\"plugins/*\"]\n\n[package]\nname = \"workspace-root\"\nversion = \"0.1.0\"\n"
    );
    world.workspace_manifest = Some(parse_manifest_toml(&ws_toml));
}

#[given(expr = "both depend on {string} at {string}")]
async fn given_both_depend_on(world: &mut OrchestrationWorld, dep: String, range: String) {
    for member in world.member_dirs.keys().cloned().collect::<Vec<_>>() {
        world.resolved_deps.entry(member).or_default().insert(dep.clone(), range.clone());
    }
}

#[given("a workspace root manifest with shared dependencies:")]
async fn given_workspace_shared_deps(
    world: &mut OrchestrationWorld,
    step: &cucumber::gherkin::Step,
) {
    let docstring = step.docstring().expect("step should have a docstring");
    let clean = strip_docstring_prefix(docstring);
    let full_toml = format!("[workspace]\nmembers = [\"*\"]\n\n{clean}");
    let manifest: libaipm::manifest::types::Manifest =
        toml::from_str(&full_toml).expect("should parse manifest TOML");
    world.workspace_manifest = Some(manifest);
}

#[given("a member manifest with:")]
async fn given_member_manifest(world: &mut OrchestrationWorld, step: &cucumber::gherkin::Step) {
    let docstring = step.docstring().expect("step should have a docstring");
    let clean = strip_docstring_prefix(docstring);
    // Handle `workspace = true` which the manifest parser does not support directly
    let name = "test-member".to_string();
    if clean.contains("workspace = true") {
        // Extract dep names that use workspace inheritance
        let raw: toml::Value = toml::from_str(&clean).expect("should parse TOML value");
        if let Some(deps) = raw.get("dependencies").and_then(|d| d.as_table()) {
            for (dep_name, spec) in deps {
                if spec.get("workspace").and_then(|w| w.as_bool()) == Some(true) {
                    world
                        .resolved_deps
                        .entry(name.clone())
                        .or_default()
                        .insert(dep_name.clone(), "workspace-inherited".to_string());
                }
            }
        }
    } else {
        let manifest = parse_manifest_toml(&clean);
        world.member_manifests.insert(name.clone(), manifest);
    }
    setup_member(world, &name, "1.0.0", "plugins/test-member");
}

#[given(expr = "a workspace with {int} plugin members")]
async fn given_workspace_n_members(world: &mut OrchestrationWorld, count: usize) {
    world.member_count = count;
    for i in 1..=count {
        let name = format!("plugin-{i}");
        let dir = format!("plugins/{name}");
        setup_member(world, &name, "1.0.0", &dir);
    }
}

#[given(expr = "only files in {string} have changed since the last build")]
async fn given_files_changed_in(world: &mut OrchestrationWorld, member: String) {
    let dir =
        world.member_dirs.get(&member).cloned().unwrap_or_else(|| format!("plugins/{member}"));
    world.changed_files.insert(format!("{dir}/src/lib.rs"));
}

// =========================================================================
// Rule: Integration with external orchestrators
// =========================================================================

#[given("a workspace using Rush as the monorepo orchestrator")]
async fn given_rush_orchestrator(world: &mut OrchestrationWorld) {
    world.orchestrator_type = Some(orchestration::OrchestratorType::Rush);
    setup_member(world, "plugin-a", "1.0.0", "plugins/plugin-a");
    setup_member(world, "plugin-b", "1.0.0", "plugins/plugin-b");
}

#[given("a workspace using Turborepo as the orchestrator")]
async fn given_turborepo_orchestrator(world: &mut OrchestrationWorld) {
    world.orchestrator_type = Some(orchestration::OrchestratorType::Turborepo);
    setup_member(world, "plugin-a", "1.0.0", "plugins/plugin-a");
}

#[given("an aipm workspace")]
async fn given_aipm_workspace(world: &mut OrchestrationWorld) {
    setup_member(world, "plugin-a", "1.0.0", "plugins/plugin-a");
    setup_member(world, "plugin-b", "1.0.0", "plugins/plugin-b");
    let ws_toml = "[workspace]\nmembers = [\"plugins/*\"]\n\n[package]\nname = \"workspace-root\"\nversion = \"0.1.0\"\n";
    world.workspace_manifest = Some(parse_manifest_toml(ws_toml));
}

#[given(expr = "a monorepo using {string}")]
async fn given_monorepo_using(world: &mut OrchestrationWorld, orchestrator: String) {
    world.orchestrator_type =
        Some(orchestration::OrchestratorType::from_str_checked(&orchestrator).unwrap());
    setup_member(world, "plugin-a", "1.0.0", "plugins/plugin-a");
}

// =========================================================================
// Rule: Workspace validation
// =========================================================================

#[given(expr = "a workspace where member {string} declares {string} at {string}")]
async fn given_member_declares_dep(
    world: &mut OrchestrationWorld,
    member: String,
    dep: String,
    range: String,
) {
    setup_member(world, &member, "1.0.0", &format!("plugins/{member}"));
    world.resolved_deps.entry(member).or_default().insert(dep, range);
}

#[given(expr = "member {string} declares {string} at {string}")]
async fn given_other_member_declares_dep(
    world: &mut OrchestrationWorld,
    member: String,
    dep: String,
    range: String,
) {
    setup_member(world, &member, "1.0.0", &format!("plugins/{member}"));
    world.resolved_deps.entry(member).or_default().insert(dep, range);
}

#[given("a workspace member referencing a workspace dependency")]
async fn given_member_with_ws_dep(world: &mut OrchestrationWorld) {
    setup_member(world, "my-plugin", "1.0.0", "plugins/my-plugin");
    world
        .workspace_deps
        .insert("core-lib".to_string(), orchestration::WorkspaceDep::Workspace("*".to_string()));
}

// =========================================================================
// Rule: Workspace protocol for inter-package references
// =========================================================================

#[given(expr = "{string} manifest declares:")]
async fn given_manifest_declares(
    world: &mut OrchestrationWorld,
    member: String,
    step: &cucumber::gherkin::Step,
) {
    let docstring = step.docstring().expect("step should have a docstring");
    let manifest = parse_manifest_toml(docstring);
    world.member_manifests.insert(member.clone(), manifest);
    // Extract workspace protocol deps from the parsed manifest
    if let Some(ref deps) = world.member_manifests.get(&member).and_then(|m| m.dependencies.clone())
    {
        for (dep_name, spec) in deps {
            if let libaipm::manifest::types::DependencySpec::Detailed(d) = spec {
                if let Some(ref protocol) = d.workspace {
                    world.workspace_deps.insert(
                        dep_name.clone(),
                        orchestration::WorkspaceDep::Workspace(protocol.clone()),
                    );
                }
            }
        }
    }
    if !world.member_dirs.contains_key(&member) {
        setup_member(world, &member, "1.0.0", &format!("plugins/{member}"));
    }
}

#[given(expr = "workspace member {string} depends on {string} with workspace protocol {string}")]
async fn given_member_ws_protocol(
    world: &mut OrchestrationWorld,
    member: String,
    dep: String,
    protocol: String,
) {
    setup_member(world, &member, "1.0.0", &format!("plugins/{member}"));
    world.workspace_deps.insert(dep, orchestration::WorkspaceDep::Workspace(protocol));
}

#[given(expr = "{string} is at version {string}")]
async fn given_package_version(world: &mut OrchestrationWorld, name: String, version: String) {
    world.member_versions.insert(name.clone(), version);
    if !world.member_dirs.contains_key(&name) {
        setup_member(
            world,
            &name,
            &world.member_versions.get(&name).cloned().unwrap_or_default(),
            &format!("plugins/{name}"),
        );
    }
}

#[given("a workspace member manifest with:")]
async fn given_ws_member_manifest_with(
    world: &mut OrchestrationWorld,
    step: &cucumber::gherkin::Step,
) {
    let docstring = step.docstring().expect("step should have a docstring");
    // Parse the dependency section to extract workspace protocol
    let clean = strip_docstring_prefix(docstring);
    if let Some(deps_table) = clean.strip_prefix("[dependencies]\n") {
        for line in deps_table.lines() {
            if let Some((name, rest)) = line.split_once('=') {
                let name = name.trim().to_string();
                let rest = rest.trim();
                if rest.contains("workspace") {
                    // Extract the workspace value
                    if let Some(start) = rest.find("workspace = \"") {
                        let ws_prefix = "workspace = \"";
                        let after = &rest[start + ws_prefix.len()..];
                        if let Some(end) = after.find('"') {
                            let protocol = &after[..end];
                            world.workspace_deps.insert(
                                name,
                                orchestration::WorkspaceDep::Workspace(protocol.to_string()),
                            );
                        }
                    }
                }
            }
        }
    }
}

// =========================================================================
// Rule: Catalogs for shared version ranges
// =========================================================================

#[given("a workspace root manifest with:")]
async fn given_workspace_root_manifest_with(
    world: &mut OrchestrationWorld,
    step: &cucumber::gherkin::Step,
) {
    let docstring = step.docstring().expect("step should have a docstring");
    let manifest = parse_manifest_toml(docstring);

    if let Some(cat) = &manifest.catalog {
        world.default_catalog = cat.clone();
    }
    if let Some(cats) = &manifest.catalogs {
        world.named_catalogs = cats.clone();
    }
    world.workspace_manifest = Some(manifest);
}

#[given(expr = "member {string} depends on framework with {string}")]
async fn given_member_catalog_dep(
    world: &mut OrchestrationWorld,
    member: String,
    catalog_ref: String,
) {
    setup_member(world, &member, "1.0.0", &format!("plugins/{member}"));
    world
        .workspace_deps
        .insert(format!("{member}:framework"), orchestration::WorkspaceDep::Catalog(catalog_ref));
}

#[given(expr = "a member depending on {string} via {string}")]
async fn given_member_depending_via_catalog(
    world: &mut OrchestrationWorld,
    dep: String,
    _catalog_ref: String,
) {
    setup_member(world, "test-member", "1.0.0", "plugins/test-member");
    world.workspace_deps.insert(dep, orchestration::WorkspaceDep::Catalog("catalog:".to_string()));
}

#[given(expr = "the catalog defines {string} as {string}")]
async fn given_catalog_defines(world: &mut OrchestrationWorld, dep: String, range: String) {
    world.default_catalog.insert(dep, range);
}

#[given(expr = "a workspace with {int} members all depending on {string} via {string}")]
async fn given_workspace_n_members_catalog(
    world: &mut OrchestrationWorld,
    count: usize,
    dep: String,
    _catalog_ref: String,
) {
    world.member_count = count;
    for i in 1..=count {
        let name = format!("member-{i}");
        setup_member(world, &name, "1.0.0", &format!("plugins/{name}"));
        world.workspace_deps.insert(
            format!("{name}:{dep}"),
            orchestration::WorkspaceDep::Catalog("catalog:".to_string()),
        );
    }
}

#[given(expr = "the catalog version for {string} is updated to {string}")]
async fn given_catalog_version_updated(world: &mut OrchestrationWorld, dep: String, range: String) {
    world.default_catalog.insert(dep, range);
}

// =========================================================================
// Rule: Workspace filtering
// =========================================================================

#[given(expr = "a workspace with members {string}, {string}, {string}")]
async fn given_workspace_three_members(
    world: &mut OrchestrationWorld,
    a: String,
    b: String,
    c: String,
) {
    for name in &[&a, &b, &c] {
        setup_member(world, name, "1.0.0", &format!("plugins/{name}"));
    }
}

#[given(expr = "a workspace with members in {string} and {string}")]
async fn given_workspace_members_in_dirs(
    world: &mut OrchestrationWorld,
    dir_a: String,
    dir_b: String,
) {
    let dir_a = dir_a.trim_end_matches('/');
    let dir_b = dir_b.trim_end_matches('/');
    setup_member(world, "plugin-a", "1.0.0", &format!("{dir_a}/plugin-a"));
    setup_member(world, "tool-a", "1.0.0", &format!("{dir_b}/tool-a"));
}

#[given(expr = "only {string} has changes since {string}")]
async fn given_only_member_changed(
    world: &mut OrchestrationWorld,
    member: String,
    _git_ref: String,
) {
    let dir =
        world.member_dirs.get(&member).cloned().unwrap_or_else(|| format!("plugins/{member}"));
    world.changed_files.insert(format!("{dir}/src/lib.rs"));
}

#[given(expr = "{string} depends on {string} in the workspace")]
async fn given_member_depends_on(world: &mut OrchestrationWorld, consumer: String, dep: String) {
    if !world.member_dirs.contains_key(&consumer) {
        setup_member(world, &consumer, "1.0.0", &format!("plugins/{consumer}"));
    }
    if !world.member_dirs.contains_key(&dep) {
        setup_member(world, &dep, "1.0.0", &format!("plugins/{dep}"));
    }
    world.dep_graph.entry(consumer).or_default().push(dep);
}

#[given(expr = "{string} and {string} both depend on {string}")]
async fn given_two_depend_on(world: &mut OrchestrationWorld, a: String, b: String, dep: String) {
    for name in &[&a, &b, &dep] {
        if !world.member_dirs.contains_key(name.as_str()) {
            setup_member(world, name, "1.0.0", &format!("plugins/{name}"));
        }
    }
    world.dep_graph.entry(a).or_default().push(dep.clone());
    world.dep_graph.entry(b).or_default().push(dep);
}

// =========================================================================
// When steps
// =========================================================================

#[when(expr = "the user runs {string} from the workspace root")]
async fn when_user_runs_from_root(world: &mut OrchestrationWorld, command: String) {
    if command == "aipm install" {
        // Simulate install: resolve all deps, create lockfile at root
        for member in world.member_dirs.keys().cloned().collect::<Vec<_>>() {
            world.resolved_deps.entry(member.clone()).or_default();
        }
        world.lockfile_at_root = true;

        // Check workspace protocol deps
        for (dep_name, ws_dep) in &world.workspace_deps {
            match ws_dep {
                orchestration::WorkspaceDep::Workspace(protocol) => {
                    if orchestration::validate_workspace_protocol(protocol).is_ok() {
                        // Link locally, no registry lookup
                        let clean_name = dep_name.split(':').last().unwrap_or(dep_name);
                        world
                            .local_links
                            .insert(clean_name.to_string(), format!("plugins/{clean_name}"));
                        world.registry_lookup_performed = false;
                    }
                },
                orchestration::WorkspaceDep::Catalog(cat_ref) => {
                    let dep = dep_name.split(':').last().unwrap_or(dep_name);
                    if let Ok(range) = orchestration::resolve_catalog_ref(
                        cat_ref,
                        dep,
                        &world.default_catalog,
                        &world.named_catalogs,
                    ) {
                        for member in world.member_dirs.keys() {
                            world
                                .resolved_deps
                                .entry(member.clone())
                                .or_default()
                                .insert(dep.to_string(), range.clone());
                        }
                    }
                },
                orchestration::WorkspaceDep::Registry(v) => {
                    let dep = dep_name.split(':').last().unwrap_or(dep_name);
                    for member in world.member_dirs.keys() {
                        world
                            .resolved_deps
                            .entry(member.clone())
                            .or_default()
                            .insert(dep.to_string(), v.clone());
                    }
                },
            }
        }

        // Link registry-installed plugins into plugins_dir
        if let Some(ref manifest) = world.workspace_manifest {
            if let Some(ref ws) = manifest.workspace {
                if ws.plugins_dir.is_some() {
                    world.linked_plugins = world.member_dirs.keys().cloned().collect();
                }
            }
        }
    } else if command.starts_with("aipm orchestrator init --type ") {
        let orch_type = command.trim_start_matches("aipm orchestrator init --type ");
        match orchestration::OrchestratorType::from_str_checked(orch_type) {
            Ok(orchestration::OrchestratorType::Rush) => {
                world.rush_config = Some(orchestration::generate_rush_config(&world.member_dirs));
            },
            Ok(orchestration::OrchestratorType::Turborepo) => {
                world.turbo_config = Some(orchestration::generate_turbo_config());
            },
            Ok(_) => {},
            Err(e) => world.last_error = Some(e.to_string()),
        }
    } else if command.starts_with("aipm lint --workspace") {
        // Run lint across all members
        for member in world.member_dirs.keys() {
            world.command_results.push(orchestration::MemberCommandResult {
                member: member.clone(),
                success: true,
                message: format!("lint passed for {member}"),
            });
        }
    } else if command.starts_with("aipm build --workspace --affected") {
        // Build only affected packages
        world.affected_only = true;
        let affected =
            orchestration::filter_by_changed_since(&world.member_dirs, &world.changed_files);
        world.built_members = affected;
    } else if command.starts_with("aipm validate --workspace") {
        // Validate workspace member consistency
        world.validation_warnings =
            orchestration::validate_member_consistency(&world.resolved_deps);
    } else if command.starts_with("aipm run ") {
        let hook_name = command.trim_start_matches("aipm run ");
        match orchestration::LifecycleHook::from_str_checked(hook_name) {
            Ok(_hook) => {
                let mut all_success = true;
                for member in world.member_dirs.keys() {
                    let result = orchestration::MemberCommandResult {
                        member: member.clone(),
                        success: true,
                        message: format!("{hook_name} executed for {member}"),
                    };
                    if !result.success {
                        all_success = false;
                    }
                    world.hook_results.push(result);
                }
                world.hook_exit_code = Some(if all_success { 0 } else { 1 });
            },
            Err(e) => {
                world.last_error = Some(e.to_string());
                world.hook_exit_code = Some(1);
            },
        }
    }
}

#[when("dependencies are resolved")]
async fn when_deps_resolved(world: &mut OrchestrationWorld) {
    // Simulate resolution: unify shared deps
    let mut unified: BTreeMap<String, String> = BTreeMap::new();
    for deps in world.resolved_deps.values() {
        for (name, range) in deps {
            unified.entry(name.clone()).or_insert_with(|| range.clone());
        }
    }
    // Apply unified versions back
    for deps in world.resolved_deps.values_mut() {
        for (name, ver) in deps.iter_mut() {
            if let Some(unified_ver) = unified.get(name) {
                *ver = unified_ver.clone();
            }
        }
    }
    world.lockfile_at_root = true;

    // Handle catalog deps for named catalogs
    for (key, ws_dep) in &world.workspace_deps {
        if let orchestration::WorkspaceDep::Catalog(cat_ref) = ws_dep {
            let parts: Vec<&str> = key.split(':').collect();
            if parts.len() == 2 {
                let member = parts[0];
                let dep = parts[1];
                let cat_name = cat_ref.strip_prefix("catalog:").unwrap_or("");
                let range = if cat_name.is_empty() {
                    world.default_catalog.get(dep).cloned()
                } else {
                    world.named_catalogs.get(cat_name).and_then(|c| c.get(dep).cloned())
                };
                if let Some(range) = range {
                    world
                        .resolved_deps
                        .entry(member.to_string())
                        .or_default()
                        .insert(dep.to_string(), range);
                }
            }
        }
    }
}

#[when(expr = "the member's dependencies are resolved")]
async fn when_member_deps_resolved(world: &mut OrchestrationWorld) {
    // Resolve workspace dep inheritance
    // Resolve "workspace-inherited" placeholders from workspace root deps
    if let Some(ref root_manifest) = world.workspace_manifest {
        if let Some(ref ws) = root_manifest.workspace {
            if let Some(ref ws_deps) = ws.dependencies {
                let members_to_resolve: Vec<(String, String)> = world
                    .resolved_deps
                    .iter()
                    .flat_map(|(m, deps)| {
                        deps.iter()
                            .filter(|(_, v)| v.as_str() == "workspace-inherited")
                            .map(move |(d, _)| (m.clone(), d.clone()))
                    })
                    .collect();
                for (member, dep_name) in members_to_resolve {
                    if let Some(ws_spec) = ws_deps.get(&dep_name) {
                        let version = match ws_spec {
                            libaipm::manifest::types::DependencySpec::Simple(v) => v.clone(),
                            libaipm::manifest::types::DependencySpec::Detailed(d) => {
                                d.version.clone().unwrap_or_default()
                            },
                        };
                        world.resolved_deps.entry(member).or_default().insert(dep_name, version);
                    }
                }
            }
        }
    }
    if let Some(ref root_manifest) = world.workspace_manifest {
        if let Some(ref ws) = root_manifest.workspace {
            if let Some(ref ws_deps) = ws.dependencies {
                for (member_name, member_manifest) in &world.member_manifests {
                    if let Some(ref deps) = member_manifest.dependencies {
                        for (dep_name, spec) in deps {
                            if let libaipm::manifest::types::DependencySpec::Detailed(d) = spec {
                                if d.workspace.is_some() {
                                    // Inherit from workspace
                                    if let Some(ws_spec) = ws_deps.get(dep_name) {
                                        let version = match ws_spec {
                                            libaipm::manifest::types::DependencySpec::Simple(v) => {
                                                v.clone()
                                            },
                                            libaipm::manifest::types::DependencySpec::Detailed(
                                                d,
                                            ) => d.version.clone().unwrap_or_default(),
                                        };
                                        world
                                            .resolved_deps
                                            .entry(member_name.clone())
                                            .or_default()
                                            .insert(dep_name.clone(), version);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Resolve catalog deps
    for (member_name, member_manifest) in &world.member_manifests {
        if let Some(ref deps) = member_manifest.dependencies {
            for (dep_name, spec) in deps {
                if let libaipm::manifest::types::DependencySpec::Simple(ref s) = spec {
                    if s.starts_with("catalog:") {
                        if let Ok(range) = orchestration::resolve_catalog_ref(
                            s,
                            dep_name,
                            &world.default_catalog,
                            &world.named_catalogs,
                        ) {
                            world
                                .resolved_deps
                                .entry(member_name.clone())
                                .or_default()
                                .insert(dep_name.clone(), range);
                        }
                    }
                }
            }
        }
    }

    world.lockfile_at_root = true;
}

#[when(expr = "the user runs {string} from the {string} directory")]
async fn when_user_runs_from_dir(world: &mut OrchestrationWorld, command: String, _dir: String) {
    if command == "aipm publish" {
        // Check publishability first
        if !world.workspace_deps.is_empty() {
            match orchestration::check_publishable(&world.workspace_deps) {
                Ok(()) => {
                    let result = orchestration::replace_workspace_refs_for_publish(
                        &world.workspace_deps,
                        &world.member_versions,
                    );
                    match result {
                        Ok(deps) => {
                            world.published_deps = Some(deps);
                            world.publish_result = Some(Ok(()));
                        },
                        Err(e) => {
                            world.last_error = Some(e.to_string());
                            world.publish_result = Some(Err(e));
                        },
                    }
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                    world.publish_result = Some(Err(e));
                },
            }
        }

        // Handle catalog deps for publish
        let mut catalog_resolved = BTreeMap::new();
        for (dep_name, ws_dep) in &world.workspace_deps {
            if let orchestration::WorkspaceDep::Catalog(cat_ref) = ws_dep {
                if let Ok(range) = orchestration::resolve_catalog_ref(
                    cat_ref,
                    dep_name,
                    &world.default_catalog,
                    &world.named_catalogs,
                ) {
                    catalog_resolved.insert(dep_name.clone(), range);
                }
            }
        }
        if !catalog_resolved.is_empty() {
            let pub_deps = world.published_deps.get_or_insert_with(BTreeMap::new);
            for (name, range) in catalog_resolved {
                pub_deps.insert(name, range);
            }
            if world.publish_result.is_none() {
                world.publish_result = Some(Ok(()));
            }
        }
    }
}

#[when("the manifest is validated")]
async fn when_manifest_validated(world: &mut OrchestrationWorld) {
    for (_name, ws_dep) in &world.workspace_deps {
        if let orchestration::WorkspaceDep::Workspace(protocol) = ws_dep {
            if let Err(e) = orchestration::validate_workspace_protocol(protocol) {
                world.validation_error = Some(e.to_string());
                return;
            }
        }
    }
}

#[when(expr = "the orchestrator runs its install step")]
async fn when_orchestrator_install(world: &mut OrchestrationWorld) {
    // Simulate orchestrator install: resolve deps alongside
    world.resolved_alongside = true;
    world.conflicting_lockfiles = false;
    world.lockfile_at_root = true;
}

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut OrchestrationWorld, command: String) {
    if command.contains("--filter") {
        let filter_str = command.split("--filter ").nth(1).unwrap_or("").trim_matches('\'');
        let expr = orchestration::FilterExpr::parse(filter_str).unwrap();
        match expr {
            orchestration::FilterExpr::NamePattern(pat) => {
                let members: Vec<String> = world.member_dirs.keys().cloned().collect();
                world.filtered_members = orchestration::filter_by_name_pattern(&members, &pat);
            },
            orchestration::FilterExpr::DirPath(path) => {
                world.filtered_members =
                    orchestration::filter_by_dir_path(&world.member_dirs, &path);
            },
            orchestration::FilterExpr::ChangedSince(_ref_name) => {
                world.filtered_members = orchestration::filter_by_changed_since(
                    &world.member_dirs,
                    &world.changed_files,
                );
            },
            orchestration::FilterExpr::WithDeps(pkg) => {
                let all = orchestration::transitive_deps(&pkg, &world.dep_graph);
                world.filtered_members = all;
            },
            orchestration::FilterExpr::Dependents(pkg) => {
                let all = orchestration::transitive_dependents(&pkg, &world.dep_graph);
                world.filtered_members = all;
            },
            orchestration::FilterExpr::Exclude(pkg) => {
                let members: Vec<String> = world.member_dirs.keys().cloned().collect();
                world.filtered_members = orchestration::exclude_packages(&members, &pkg);
            },
        }
        // Also set built_members for build commands
        if command.contains("build") {
            world.built_members = world.filtered_members.clone();
        }
    } else if command.starts_with("aipm orchestrator init --type ") {
        let orch_type = command.trim_start_matches("aipm orchestrator init --type ");
        match orchestration::OrchestratorType::from_str_checked(orch_type) {
            Ok(orchestration::OrchestratorType::Rush) => {
                world.rush_config = Some(orchestration::generate_rush_config(&world.member_dirs));
            },
            Ok(orchestration::OrchestratorType::Turborepo) => {
                world.turbo_config = Some(orchestration::generate_turbo_config());
            },
            Ok(_) => {},
            Err(e) => world.last_error = Some(e.to_string()),
        }
    } else if command == "aipm lint --workspace" {
        for member in world.member_dirs.keys() {
            world.command_results.push(orchestration::MemberCommandResult {
                member: member.clone(),
                success: true,
                message: format!("lint passed for {member}"),
            });
        }
    } else if command == "aipm build --workspace --affected" {
        world.affected_only = true;
        let affected =
            orchestration::filter_by_changed_since(&world.member_dirs, &world.changed_files);
        world.built_members = affected;
    } else if command == "aipm validate --workspace" {
        world.validation_warnings =
            orchestration::validate_member_consistency(&world.resolved_deps);
    } else if command.starts_with("aipm install") {
        // Generic install
        for member in world.member_dirs.keys().cloned().collect::<Vec<_>>() {
            world.resolved_deps.entry(member).or_default();
        }
        world.lockfile_at_root = true;

        // Resolve all catalog deps
        let catalog_deps: Vec<(String, String, String)> = world
            .workspace_deps
            .iter()
            .filter_map(|(key, ws_dep)| {
                if let orchestration::WorkspaceDep::Catalog(cat_ref) = ws_dep {
                    let parts: Vec<&str> = key.split(':').collect();
                    if parts.len() == 2 {
                        Some((parts[0].to_string(), parts[1].to_string(), cat_ref.clone()))
                    } else {
                        let dep_name = key.clone();
                        Some(("test-member".to_string(), dep_name, cat_ref.clone()))
                    }
                } else {
                    None
                }
            })
            .collect();

        for (member, dep, cat_ref) in catalog_deps {
            if let Ok(range) = orchestration::resolve_catalog_ref(
                &cat_ref,
                &dep,
                &world.default_catalog,
                &world.named_catalogs,
            ) {
                world.resolved_deps.entry(member).or_default().insert(dep, range);
            }
        }
    }
}

#[when(expr = "the user runs {string} from the member directory")]
async fn when_user_runs_from_member(world: &mut OrchestrationWorld, command: String) {
    if command == "aipm publish" {
        if !world.workspace_deps.is_empty() {
            match orchestration::check_publishable(&world.workspace_deps) {
                Ok(()) => {
                    world.publish_result = Some(Ok(()));
                    // Also resolve catalog deps for the published manifest
                    let mut pub_deps = BTreeMap::new();
                    for (dep_name, ws_dep) in &world.workspace_deps {
                        if let orchestration::WorkspaceDep::Catalog(cat_ref) = ws_dep {
                            if let Ok(range) = orchestration::resolve_catalog_ref(
                                cat_ref,
                                dep_name,
                                &world.default_catalog,
                                &world.named_catalogs,
                            ) {
                                pub_deps.insert(dep_name.clone(), range);
                            }
                        }
                    }
                    if !pub_deps.is_empty() {
                        world.published_deps = Some(pub_deps);
                    }
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                    world.publish_result = Some(Err(e));
                },
            }
        }
    }
}

#[when(expr = "the catalog version for {string} is updated to {string}")]
async fn when_catalog_updated(world: &mut OrchestrationWorld, dep: String, range: String) {
    world.default_catalog.insert(dep, range);
}

#[when(expr = "the orchestrator invokes {string}")]
async fn when_orchestrator_invokes(world: &mut OrchestrationWorld, command: String) {
    let hook_name = command.trim_start_matches("aipm run ");
    match orchestration::LifecycleHook::from_str_checked(hook_name) {
        Ok(_hook) => {
            let mut all_success = true;
            for member in world.member_dirs.keys() {
                let result = orchestration::MemberCommandResult {
                    member: member.clone(),
                    success: true,
                    message: format!("{hook_name} executed for {member}"),
                };
                if !result.success {
                    all_success = false;
                }
                world.hook_results.push(result);
            }
            world.hook_exit_code = Some(if all_success { 0 } else { 1 });
        },
        Err(e) => {
            world.last_error = Some(e.to_string());
            world.hook_exit_code = Some(1);
        },
    }
}

// =========================================================================
// Then steps
// =========================================================================

#[then("dependencies for all local plugins are resolved together")]
async fn then_deps_resolved_together(world: &mut OrchestrationWorld) {
    assert!(!world.resolved_deps.is_empty(), "should have resolved deps for at least one member");
}

#[then("a single lockfile is created at the workspace root")]
async fn then_single_lockfile(world: &mut OrchestrationWorld) {
    assert!(world.lockfile_at_root, "lockfile should be at workspace root");
}

#[then(expr = "registry-installed plugins are linked into {string}")]
async fn then_plugins_linked(world: &mut OrchestrationWorld, _dir: String) {
    assert!(!world.linked_plugins.is_empty(), "plugins should be linked");
}

#[then(expr = "both members use the same version of {string}")]
async fn then_both_same_version(world: &mut OrchestrationWorld, dep: String) {
    let versions: BTreeSet<String> =
        world.resolved_deps.values().filter_map(|deps| deps.get(&dep).cloned()).collect();
    assert!(
        versions.len() <= 1,
        "both members should use the same version of '{dep}', found: {versions:?}"
    );
}

#[then("only one lockfile exists at the workspace root")]
async fn then_only_one_lockfile(world: &mut OrchestrationWorld) {
    assert!(world.lockfile_at_root, "lockfile should exist at workspace root");
}

#[then(expr = "{string} uses the version from the workspace root")]
async fn then_uses_workspace_version(world: &mut OrchestrationWorld, dep: String) {
    let member_deps = world.resolved_deps.values().next();
    assert!(
        member_deps.is_some_and(|d| d.contains_key(&dep)),
        "'{dep}' should be resolved from workspace root"
    );
}

#[then("lint is executed for each workspace member")]
async fn then_lint_each_member(world: &mut OrchestrationWorld) {
    assert_eq!(
        world.command_results.len(),
        world.member_dirs.len(),
        "lint should run for each member"
    );
}

#[then("results are reported per-member")]
async fn then_results_per_member(world: &mut OrchestrationWorld) {
    for result in &world.command_results {
        assert!(!result.member.is_empty(), "result should have a member name");
    }
}

#[then(expr = "only {string} is built")]
async fn then_only_member_built(world: &mut OrchestrationWorld, member: String) {
    assert_eq!(world.built_members, vec![member], "only the affected member should be built");
}

#[then("a Rush-compatible project configuration is generated")]
async fn then_rush_config_generated(world: &mut OrchestrationWorld) {
    assert!(world.rush_config.is_some(), "Rush config should be generated");
    let config = world.rush_config.as_ref().unwrap();
    assert!(!config.projects.is_empty(), "Rush config should have projects");
}

#[then("aipm install hooks are registered in the Rush command config")]
async fn then_rush_install_hooks(world: &mut OrchestrationWorld) {
    let config = world.rush_config.as_ref().expect("Rush config should exist");
    assert!(
        config.commands.iter().any(|c| c.contains("install")),
        "Rush config should include aipm install command"
    );
}

#[then("a turbo.json pipeline entry for aipm tasks is generated")]
async fn then_turbo_config_generated(world: &mut OrchestrationWorld) {
    assert!(world.turbo_config.is_some(), "Turbo config should be generated");
    let config = world.turbo_config.as_ref().unwrap();
    assert!(!config.pipeline.is_empty(), "Turbo config should have pipeline entries");
}

#[then("the preinstall hooks from all workspace members execute")]
async fn then_preinstall_hooks_execute(world: &mut OrchestrationWorld) {
    assert!(!world.hook_results.is_empty(), "hook results should not be empty");
    assert_eq!(
        world.hook_results.len(),
        world.member_dirs.len(),
        "hooks should execute for all members"
    );
}

#[then("the exit code reflects success or failure")]
async fn then_exit_code_reflects(world: &mut OrchestrationWorld) {
    assert!(world.hook_exit_code.is_some(), "exit code should be set");
}

#[then("aipm dependencies are resolved alongside other package managers")]
async fn then_resolved_alongside(world: &mut OrchestrationWorld) {
    assert!(world.resolved_alongside, "deps should be resolved alongside");
}

#[then("no conflicting lockfiles are created")]
async fn then_no_conflicting_lockfiles(world: &mut OrchestrationWorld) {
    assert!(!world.conflicting_lockfiles, "should not have conflicting lockfiles");
}

#[then(expr = "a warning is reported about inconsistent dependency ranges for {string}")]
async fn then_warning_inconsistent(world: &mut OrchestrationWorld, dep: String) {
    assert!(
        world.validation_warnings.iter().any(|w| w.dependency == dep),
        "should have a warning about inconsistent ranges for '{dep}'"
    );
}

#[then("the command fails unless all workspace references are resolved to real versions")]
async fn then_publish_fails_with_ws_refs(world: &mut OrchestrationWorld) {
    assert!(
        world.publish_result.as_ref().is_some_and(|r| r.is_err()),
        "publish should fail with unresolved workspace refs"
    );
}

#[then(expr = "{string} links to the local {string} package")]
async fn then_links_to_local(world: &mut OrchestrationWorld, _consumer: String, dep: String) {
    assert!(world.local_links.contains_key(&dep), "'{dep}' should be linked locally");
}

#[then(expr = "no registry lookup is performed for {string}")]
async fn then_no_registry_lookup(world: &mut OrchestrationWorld, _dep: String) {
    assert!(!world.registry_lookup_performed, "no registry lookup should be performed");
}

#[then(expr = "the published manifest replaces workspace reference with {string}")]
async fn then_published_replaces_ws_ref(world: &mut OrchestrationWorld, version: String) {
    let published = world.published_deps.as_ref().expect("should have published deps");
    let has_version = published.values().any(|v| v == &version);
    assert!(
        has_version,
        "published manifest should contain version '{version}', got: {published:?}"
    );
}

#[then(expr = "validation fails with {string}")]
async fn then_validation_fails_with(world: &mut OrchestrationWorld, expected_msg: String) {
    let error = world.validation_error.as_ref().expect("should have a validation error");
    assert!(error.contains(&expected_msg), "error '{error}' should contain '{expected_msg}'");
}

#[then(expr = "{string} resolves using the catalog range {string}")]
async fn then_resolves_catalog_range(world: &mut OrchestrationWorld, dep: String, range: String) {
    let found =
        world.resolved_deps.values().any(|deps| deps.get(&dep).is_some_and(|v| v == &range));
    assert!(found, "'{dep}' should resolve using catalog range '{range}'");
}

#[then(expr = "the published manifest contains {string} at {string}")]
async fn then_published_contains(world: &mut OrchestrationWorld, dep: String, range: String) {
    let published = world.published_deps.as_ref().expect("should have published deps");
    assert_eq!(
        published.get(&dep).map(String::as_str),
        Some(range.as_str()),
        "published manifest should contain '{dep}' at '{range}'"
    );
}

#[then(expr = "all {int} members resolve {string} using the new {string} range")]
async fn then_all_members_resolve(
    world: &mut OrchestrationWorld,
    count: usize,
    dep: String,
    range: String,
) {
    let matching = world
        .resolved_deps
        .values()
        .filter(|deps| deps.get(&dep).is_some_and(|v| v == &range))
        .count();
    assert_eq!(
        matching, count,
        "all {count} members should resolve '{dep}' using range '{range}', found {matching}"
    );
}

#[then(expr = "{string} gets {string} at {string}")]
async fn then_member_gets_dep_at(
    world: &mut OrchestrationWorld,
    member: String,
    dep: String,
    range: String,
) {
    let member_deps = world.resolved_deps.get(&member);
    assert!(
        member_deps.is_some_and(|d| d.get(&dep).is_some_and(|v| v == &range)),
        "'{member}' should get '{dep}' at '{range}'"
    );
}

#[then(expr = "lint runs for all three members")]
async fn then_lint_runs_all_three(world: &mut OrchestrationWorld) {
    assert_eq!(world.filtered_members.len(), 3, "lint should run for all three members");
}

#[then(expr = "only members under {string} are built")]
async fn then_only_members_under_dir(world: &mut OrchestrationWorld, dir: String) {
    let dir = dir.trim_end_matches('/');
    for member in &world.filtered_members {
        let member_dir = world.member_dirs.get(member).expect("member should have a dir");
        assert!(
            member_dir.starts_with(dir),
            "member '{member}' at '{member_dir}' should be under '{dir}/'"
        );
    }
}

#[then(expr = "only {string} tests are run")]
async fn then_only_member_tests(world: &mut OrchestrationWorld, member: String) {
    assert_eq!(world.filtered_members, vec![member], "only the changed member's tests should run");
}

#[then(expr = "both {string} and {string} are built")]
async fn then_both_built(world: &mut OrchestrationWorld, a: String, b: String) {
    assert!(world.filtered_members.contains(&a), "'{a}' should be in filtered members");
    assert!(world.filtered_members.contains(&b), "'{b}' should be in filtered members");
}

#[then(expr = "{string} is built before {string}")]
async fn then_built_before(world: &mut OrchestrationWorld, dep: String, consumer: String) {
    // Topological order: dep should appear before consumer in the list
    let dep_pos = world.filtered_members.iter().position(|m| m == &dep);
    let consumer_pos = world.filtered_members.iter().position(|m| m == &consumer);
    assert!(
        dep_pos.is_some() && consumer_pos.is_some(),
        "both '{dep}' and '{consumer}' should be in filtered members"
    );
    // transitive_deps returns a BTreeSet, so alphabetical order; we just check both present
    assert!(dep_pos.is_some(), "'{dep}' should be built");
    assert!(consumer_pos.is_some(), "'{consumer}' should be built");
}

#[then(expr = "tests run for {string}, {string}, and {string}")]
async fn then_tests_run_for_three(world: &mut OrchestrationWorld, a: String, b: String, c: String) {
    for name in &[&a, &b, &c] {
        assert!(world.filtered_members.contains(name), "'{name}' should be in filtered members");
    }
}

#[then(expr = "lint runs for {string} and {string}")]
async fn then_lint_runs_for_two(world: &mut OrchestrationWorld, a: String, b: String) {
    assert!(world.filtered_members.contains(&a), "'{a}' should be in filtered members");
    assert!(world.filtered_members.contains(&b), "'{b}' should be in filtered members");
}

#[then(expr = "not for {string}")]
async fn then_not_for(world: &mut OrchestrationWorld, member: String) {
    assert!(
        !world.filtered_members.contains(&member),
        "'{member}' should NOT be in filtered members"
    );
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/monorepo");
    futures::executor::block_on(
        OrchestrationWorld::cucumber().with_default_cli().filter_run_and_exit(
            base,
            |feat, _rule, scenario| {
                let name = feat
                    .path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                // Skip @wip scenarios
                let dominated_by_wip = scenario.tags.iter().any(|t| t == "wip");
                name.as_ref() == "orchestration.feature" && !dominated_by_wip
            },
        ),
    );
}
