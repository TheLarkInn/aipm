//! BDD test harness for compositional-reuse feature scenarios.
//!
//! Tests against `tests/features/reuse/compositional-reuse.feature`.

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
use libaipm::manifest::types::{Components, DependencySpec, Manifest, Package, PluginType};
use libaipm::reuse;
use libaipm::reuse::types::{ComponentKind, InstalledComponent, InstalledPackage};
use libaipm::reuse::RegistryEntry;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct ReuseWorld {
    manifest: Manifest,
    plugin_manifests: BTreeMap<String, Manifest>,
    available: BTreeMap<String, Vec<RegistryEntry>>,
    publish_result: Option<reuse::types::PublishResult>,
    installed: Vec<InstalledPackage>,
    discovered: Vec<InstalledComponent>,
    resolved_shared: Vec<reuse::types::ResolvedDependency>,
    activated: Vec<InstalledComponent>,
    command: String,
    last_error: Option<String>,
    requested_features: Vec<String>,
}

impl Default for ReuseWorld {
    fn default() -> Self {
        Self {
            manifest: Manifest::default(),
            plugin_manifests: BTreeMap::new(),
            available: BTreeMap::new(),
            publish_result: None,
            installed: Vec::new(),
            discovered: Vec::new(),
            resolved_shared: Vec::new(),
            activated: Vec::new(),
            command: String::new(),
            last_error: None,
            requested_features: Vec::new(),
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn make_package(name: &str, version: &str, ptype: &str) -> Package {
    Package {
        name: name.into(),
        version: version.into(),
        description: None,
        plugin_type: Some(ptype.into()),
        files: None,
        engines: None,
        source: None,
    }
}

fn register_simple(
    available: &mut BTreeMap<String, Vec<RegistryEntry>>,
    name: &str,
    version: &str,
    ptype: PluginType,
) {
    let kind = match ptype {
        PluginType::Skill => ComponentKind::Skill,
        PluginType::Agent => ComponentKind::Agent,
        PluginType::Mcp => ComponentKind::Mcp,
        PluginType::Hook => ComponentKind::Hook,
        PluginType::Lsp => ComponentKind::Lsp,
        PluginType::Composite => ComponentKind::Composite,
    };
    let entry = RegistryEntry {
        name: name.into(),
        version: version.into(),
        component_type: ptype,
        components: vec![InstalledComponent {
            name: name.into(),
            kind,
            source_package: name.into(),
            feature: None,
        }],
    };
    available.entry(name.into()).or_default().push(entry);
}

// =========================================================================
// Given — Skills
// =========================================================================

#[given(expr = "a package {string} containing only a SKILL.md")]
async fn given_skill_package(world: &mut ReuseWorld, name: String) {
    world.manifest =
        Manifest { package: Some(make_package(&name, "1.0.0", "skill")), ..Manifest::default() };
    register_simple(&mut world.available, &name, "1.0.0", PluginType::Skill);
}

#[given(expr = "the manifest declares the component type as {string}")]
async fn given_manifest_component_type(world: &mut ReuseWorld, ctype: String) {
    if let Some(pkg) = world.manifest.package.as_mut() {
        pkg.plugin_type = Some(ctype);
    }
}

#[given(expr = "a plugin {string} with manifest:")]
async fn given_plugin_with_manifest(world: &mut ReuseWorld, name: String, step: &Step) {
    let raw = step.docstring.as_ref().expect("docstring required");
    let toml_str = raw.strip_prefix("toml\n").unwrap_or(raw);
    let m: Manifest = toml::from_str(toml_str).expect("valid TOML manifest");
    // Auto-register any declared dependencies as skill packages in the registry
    if let Some(deps) = &m.dependencies {
        for dep_name in deps.keys() {
            if !world.available.contains_key(dep_name) {
                register_simple(&mut world.available, dep_name, "1.0.0", PluginType::Skill);
            }
        }
    }
    world.plugin_manifests.insert(name, m);
}

#[given(expr = "a plugin with an installed skill dependency {string}")]
async fn given_plugin_with_installed_skill(world: &mut ReuseWorld, dep: String) {
    register_simple(&mut world.available, &dep, "1.0.0", PluginType::Skill);
    let entry = &world.available[&dep][0];
    world.installed.push(InstalledPackage {
        name: dep.clone(),
        version: "1.0.0".into(),
        component_type: PluginType::Skill,
        components: entry.components.clone(),
    });
}

// =========================================================================
// Given — Agents
// =========================================================================

#[given(expr = "a package {string} containing an agent markdown file")]
async fn given_agent_package(world: &mut ReuseWorld, name: String) {
    world.manifest =
        Manifest { package: Some(make_package(&name, "1.0.0", "agent")), ..Manifest::default() };
    register_simple(&mut world.available, &name, "1.0.0", PluginType::Agent);
}

#[given(expr = "a plugin {string} depending on:")]
async fn given_plugin_depending_on(world: &mut ReuseWorld, name: String, step: &Step) {
    let table = step.table.as_ref().expect("table required");
    let mut deps = BTreeMap::new();
    for row in &table.rows[1..] {
        let dep_name = &row[0];
        let dep_type = &row[1];
        let ptype: PluginType = dep_type.parse().expect("valid plugin type");
        deps.insert(dep_name.clone(), DependencySpec::Simple("^1.0".into()));
        register_simple(&mut world.available, dep_name, "1.0.0", ptype);
    }
    let m = Manifest {
        package: Some(make_package(&name, "1.0.0", "composite")),
        dependencies: Some(deps),
        ..Manifest::default()
    };
    world.plugin_manifests.insert(name, m);
}

// =========================================================================
// Given — MCP
// =========================================================================

#[given(expr = "a package {string} containing an MCP server definition")]
async fn given_mcp_package(world: &mut ReuseWorld, name: String) {
    world.manifest =
        Manifest { package: Some(make_package(&name, "1.0.0", "mcp")), ..Manifest::default() };
    register_simple(&mut world.available, &name, "1.0.0", PluginType::Mcp);
}

#[given(expr = "a plugin {string} with dependency {string} at {string}")]
async fn given_plugin_with_dep(world: &mut ReuseWorld, plugin: String, dep: String, _ver: String) {
    // Ensure the dependency is in the registry
    if !world.available.contains_key(&dep) {
        register_simple(&mut world.available, &dep, "1.0.0", PluginType::Mcp);
    }
    let m = Manifest {
        package: Some(make_package(&plugin, "1.0.0", "composite")),
        dependencies: Some(BTreeMap::from([(dep, DependencySpec::Simple("^1.0".into()))])),
        ..Manifest::default()
    };
    world.plugin_manifests.insert(plugin, m);
}

// =========================================================================
// Given — Hooks
// =========================================================================

#[given(expr = "a package {string} containing hook definitions")]
async fn given_hook_package(world: &mut ReuseWorld, name: String) {
    world.manifest =
        Manifest { package: Some(make_package(&name, "1.0.0", "hook")), ..Manifest::default() };
    register_simple(&mut world.available, &name, "1.0.0", PluginType::Hook);
}

#[given(expr = "plugin {string} depends on {string} at {string}")]
async fn given_plugin_depends_on(
    world: &mut ReuseWorld,
    plugin: String,
    dep: String,
    _ver: String,
) {
    // Ensure the dependency is registered
    if !world.available.contains_key(&dep) {
        register_simple(&mut world.available, &dep, "1.0.0", PluginType::Hook);
    }
    let m = world.plugin_manifests.entry(plugin.clone()).or_insert_with(|| Manifest {
        package: Some(make_package(&plugin, "1.0.0", "composite")),
        ..Manifest::default()
    });
    let deps = m.dependencies.get_or_insert_with(BTreeMap::new);
    deps.insert(dep, DependencySpec::Simple("^1.0".into()));
}

// =========================================================================
// Given — Composite
// =========================================================================

#[given(expr = "a package {string} with manifest:")]
async fn given_package_with_manifest(world: &mut ReuseWorld, name: String, step: &Step) {
    let raw = step.docstring.as_ref().expect("docstring required");
    let toml_str = raw.strip_prefix("toml\n").unwrap_or(raw);
    let m: Manifest = toml::from_str(toml_str).expect("valid TOML manifest");
    world.manifest = m;
    let components = vec![
        InstalledComponent {
            name: "lint".into(),
            kind: ComponentKind::Skill,
            source_package: name.clone(),
            feature: Some("lint-skill".into()),
        },
        InstalledComponent {
            name: "format".into(),
            kind: ComponentKind::Skill,
            source_package: name.clone(),
            feature: Some("format-skill".into()),
        },
        InstalledComponent {
            name: "ci-runner".into(),
            kind: ComponentKind::Agent,
            source_package: name.clone(),
            feature: Some("ci-runner-agent".into()),
        },
        InstalledComponent {
            name: "pre-push".into(),
            kind: ComponentKind::Hook,
            source_package: name.clone(),
            feature: Some("pre-push-hook".into()),
        },
    ];
    let entry = RegistryEntry {
        name: name.clone(),
        version: "1.0.0".into(),
        component_type: PluginType::Composite,
        components,
    };
    world.available.entry(name).or_default().push(entry);
}

#[given(regex = r#"^a dependency on "([^"]+)" with features \[(".*?")\]$"#)]
async fn given_dep_with_features(world: &mut ReuseWorld, dep: String, features_str: String) {
    let features: Vec<String> = features_str
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    world.requested_features = features;

    if !world.available.contains_key(&dep) {
        let components = vec![
            InstalledComponent {
                name: "lint".into(),
                kind: ComponentKind::Skill,
                source_package: dep.clone(),
                feature: Some("lint-skill".into()),
            },
            InstalledComponent {
                name: "format".into(),
                kind: ComponentKind::Skill,
                source_package: dep.clone(),
                feature: Some("format-skill".into()),
            },
            InstalledComponent {
                name: "ci-runner".into(),
                kind: ComponentKind::Agent,
                source_package: dep.clone(),
                feature: Some("ci-runner-agent".into()),
            },
            InstalledComponent {
                name: "pre-push".into(),
                kind: ComponentKind::Hook,
                source_package: dep.clone(),
                feature: Some("pre-push-hook".into()),
            },
        ];
        let entry = RegistryEntry {
            name: dep.clone(),
            version: "1.0.0".into(),
            component_type: PluginType::Composite,
            components,
        };
        world.available.entry(dep.clone()).or_default().push(entry);
    }

    world.manifest = Manifest {
        package: Some(make_package("consumer", "1.0.0", "composite")),
        dependencies: Some(BTreeMap::from([(dep, DependencySpec::Simple("^1.0".into()))])),
        ..Manifest::default()
    };
}
// =========================================================================
// When
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut ReuseWorld, cmd: String) {
    world.command = cmd.clone();
    match cmd.as_str() {
        "aipm publish" => match reuse::publish(&world.manifest) {
            Ok(result) => {
                world.publish_result = Some(result);
                world.last_error = None;
            },
            Err(e) => {
                world.last_error = Some(e.to_string());
            },
        },
        "aipm install" => {
            let manifest = world
                .plugin_manifests
                .values()
                .find(|m| m.dependencies.is_some())
                .cloned()
                .unwrap_or_else(|| world.manifest.clone());

            match reuse::install(&manifest, &world.available) {
                Ok(pkgs) => {
                    if !world.requested_features.is_empty() && !pkgs.is_empty() {
                        match reuse::activate_features(&pkgs[0], &world.requested_features) {
                            Ok(activated) => {
                                world.activated = activated;
                            },
                            Err(e) => {
                                world.last_error = Some(e.to_string());
                            },
                        }
                    }
                    world.installed = pkgs;
                    world.last_error = None;
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                },
            }
        },
        _ => {},
    }
}

#[when(expr = "the host agent loads the plugin")]
async fn when_host_loads_plugin(world: &mut ReuseWorld) {
    world.discovered = reuse::discover(&world.installed);
}

#[when(expr = "both plugins are installed")]
async fn when_both_plugins_installed(world: &mut ReuseWorld) {
    let sets: Vec<(&str, BTreeMap<String, String>)> = world
        .plugin_manifests
        .iter()
        .map(|(name, m)| {
            let deps = m
                .dependencies
                .as_ref()
                .map(|d| {
                    d.iter()
                        .map(|(k, v)| {
                            let ver = match v {
                                DependencySpec::Simple(s) => s.clone(),
                                DependencySpec::Detailed(d) => {
                                    d.version.clone().unwrap_or_default()
                                },
                            };
                            (k.clone(), ver)
                        })
                        .collect()
                })
                .unwrap_or_default();
            (name.as_str(), deps)
        })
        .collect();

    match reuse::resolve_shared(&sets, &world.available) {
        Ok(resolved) => {
            world.resolved_shared = resolved;
            world.last_error = None;
        },
        Err(e) => {
            world.last_error = Some(e.to_string());
        },
    }
}

// =========================================================================
// Then
// =========================================================================

#[then(expr = "the package is published to the registry as a reusable skill")]
async fn then_published_as_skill(world: &mut ReuseWorld) {
    let result = world.publish_result.as_ref().expect("publish result");
    assert_eq!(result.component_type, PluginType::Skill);
    assert!(result.component_kinds.contains(&ComponentKind::Skill));
}

#[then(expr = "the skill from {string} is available in {string}")]
async fn then_skill_available(world: &mut ReuseWorld, dep: String, _plugin: String) {
    assert!(
        world.installed.iter().any(|p| p.name == dep),
        "expected installed package '{dep}', got: {:?}",
        world.installed.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
}

#[then(expr = "the skill {string} appears in the available skills list")]
async fn then_skill_in_list(world: &mut ReuseWorld, name: String) {
    assert!(
        world.discovered.iter().any(|c| c.name == name && c.kind == ComponentKind::Skill),
        "expected skill '{name}' in discovered list"
    );
}

#[then(expr = "the package is published as a reusable agent")]
async fn then_published_as_agent(world: &mut ReuseWorld) {
    let result = world.publish_result.as_ref().expect("publish result");
    assert_eq!(result.component_type, PluginType::Agent);
    assert!(result.component_kinds.contains(&ComponentKind::Agent));
}

#[then(expr = "both agents are available in {string}")]
async fn then_both_agents_available(world: &mut ReuseWorld, _plugin: String) {
    let agent_count =
        world.installed.iter().filter(|p| p.component_type == PluginType::Agent).count();
    assert!(agent_count >= 2, "expected at least 2 agents, got {agent_count}");
}

#[then(expr = "the package is published as a reusable MCP server definition")]
async fn then_published_as_mcp(world: &mut ReuseWorld) {
    let result = world.publish_result.as_ref().expect("publish result");
    assert_eq!(result.component_type, PluginType::Mcp);
    assert!(result.component_kinds.contains(&ComponentKind::Mcp));
}

#[then(expr = "the MCP server configuration from {string} is merged into the plugin")]
async fn then_mcp_merged(world: &mut ReuseWorld, dep: String) {
    assert!(
        world.installed.iter().any(|p| p.name == dep && p.component_type == PluginType::Mcp),
        "expected MCP package '{dep}' in installed list"
    );
}

#[then(expr = "the package is published as a reusable hook set")]
async fn then_published_as_hook(world: &mut ReuseWorld) {
    let result = world.publish_result.as_ref().expect("publish result");
    assert_eq!(result.component_type, PluginType::Hook);
    assert!(result.component_kinds.contains(&ComponentKind::Hook));
}

#[then(expr = "{string} is resolved once and shared")]
async fn then_resolved_once(world: &mut ReuseWorld, dep: String) {
    let resolved =
        world.resolved_shared.iter().find(|r| r.name == dep).expect("expected shared dependency");
    assert!(
        resolved.consumers.len() >= 2,
        "expected at least 2 consumers, got {}",
        resolved.consumers.len()
    );
}

#[then(expr = "the composite package is published with all components")]
async fn then_composite_published(world: &mut ReuseWorld) {
    let result = world.publish_result.as_ref().expect("publish result");
    assert_eq!(result.component_type, PluginType::Composite);
    assert!(
        result.component_kinds.len() >= 2,
        "expected multiple component kinds, got {}",
        result.component_kinds.len()
    );
}

#[then(expr = "only the lint skill component is activated")]
async fn then_only_lint_activated(world: &mut ReuseWorld) {
    assert_eq!(world.activated.len(), 1, "expected exactly 1 activated component");
    assert_eq!(world.activated[0].name, "lint");
    assert_eq!(world.activated[0].kind, ComponentKind::Skill);
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/reuse");
    futures::executor::block_on(ReuseWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "compositional-reuse.feature"
        },
    ));
}
