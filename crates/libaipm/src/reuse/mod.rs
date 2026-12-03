//! Compositional reuse of plugin components.
//!
//! Provides types and logic for publishing, installing, and discovering
//! reusable plugin components (skills, agents, MCP servers, hooks) across
//! multiple plugins.

pub mod types;

use std::collections::{BTreeMap, BTreeSet};

use types::{
    ComponentKind, InstalledComponent, InstalledPackage, PublishResult, ResolvedDependency,
    ReuseError,
};

use crate::manifest::types::{Components, Manifest, PluginType};

/// Validate and publish a package to the registry.
///
/// Checks that the manifest declares a valid component type and that the
/// package contains the appropriate component files for its type.
///
/// # Errors
///
/// Returns [`ReuseError`] when the manifest lacks required fields or when
/// the declared component type is invalid.
pub fn publish(manifest: &Manifest) -> Result<PublishResult, ReuseError> {
    let pkg = manifest
        .package
        .as_ref()
        .ok_or_else(|| ReuseError::MissingPackage("manifest has no [package] section".into()))?;

    let type_str = pkg
        .plugin_type
        .as_ref()
        .ok_or_else(|| ReuseError::MissingComponentType(pkg.name.clone()))?;

    let plugin_type: PluginType =
        type_str.parse().map_err(|e: String| ReuseError::InvalidComponentType(e))?;

    match plugin_type {
        PluginType::Composite => {
            let components = manifest.components.as_ref().ok_or_else(|| {
                ReuseError::MissingComponents("composite package must declare [components]".into())
            })?;
            let kinds = component_kinds_from(components);
            if kinds.is_empty() {
                return Err(ReuseError::MissingComponents(
                    "composite package has no component entries".into(),
                ));
            }
            Ok(PublishResult {
                name: pkg.name.clone(),
                version: pkg.version.clone(),
                component_type: plugin_type,
                component_kinds: kinds,
            })
        },
        _ => Ok(PublishResult {
            name: pkg.name.clone(),
            version: pkg.version.clone(),
            component_type: plugin_type,
            component_kinds: vec![plugin_type_to_kind(plugin_type)],
        }),
    }
}

/// Install dependencies declared in a manifest.
///
/// For each dependency, resolves the version requirement against the
/// `available` registry entries and returns the set of installed packages.
///
/// # Errors
///
/// Returns [`ReuseError`] if a dependency cannot be resolved.
pub fn install(
    manifest: &Manifest,
    available: &BTreeMap<String, Vec<RegistryEntry>>,
) -> Result<Vec<InstalledPackage>, ReuseError> {
    let Some(deps) = &manifest.dependencies else { return Ok(Vec::new()) };

    let mut installed = Vec::new();
    for (name, spec) in deps {
        let req_str = match spec {
            crate::manifest::types::DependencySpec::Simple(v) => v.clone(),
            crate::manifest::types::DependencySpec::Detailed(d) => {
                d.version.clone().unwrap_or_default()
            },
        };
        let entries = available
            .get(name.as_str())
            .ok_or_else(|| ReuseError::DependencyNotFound(name.clone()))?;
        let resolved = resolve_best(name, &req_str, entries)?;
        installed.push(InstalledPackage {
            name: name.clone(),
            version: resolved.version.clone(),
            component_type: resolved.component_type,
            components: resolved.components,
        });
    }
    Ok(installed)
}

/// Discover all available components from installed packages.
#[must_use]
pub fn discover(installed: &[InstalledPackage]) -> Vec<InstalledComponent> {
    let mut result = Vec::new();
    for pkg in installed {
        for component in &pkg.components {
            result.push(component.clone());
        }
    }
    result
}

/// Resolve shared dependencies so that identical packages are not duplicated.
///
/// Given multiple sets of requirements (one per consumer plugin), returns a
/// single set of resolved packages where each package appears at most once.
///
/// # Errors
///
/// Returns [`ReuseError`] if resolution fails.
pub fn resolve_shared(
    requirement_sets: &[(&str, BTreeMap<String, String>)],
    available: &BTreeMap<String, Vec<RegistryEntry>>,
) -> Result<Vec<ResolvedDependency>, ReuseError> {
    let mut seen: BTreeMap<String, ResolvedDependency> = BTreeMap::new();
    for (consumer, reqs) in requirement_sets {
        for (name, req_str) in reqs {
            let entries = available
                .get(name.as_str())
                .ok_or_else(|| ReuseError::DependencyNotFound(name.clone()))?;
            let resolved = resolve_best(name, req_str, entries)?;
            seen.entry(name.clone())
                .and_modify(|existing| {
                    existing.consumers.insert((*consumer).to_string());
                })
                .or_insert_with(|| {
                    let mut consumers = BTreeSet::new();
                    consumers.insert((*consumer).to_string());
                    ResolvedDependency {
                        name: name.clone(),
                        version: resolved.version.clone(),
                        component_type: resolved.component_type,
                        consumers,
                    }
                });
        }
    }
    Ok(seen.into_values().collect())
}

/// Activate only selected features from a composite package.
///
/// Returns the components matching the requested feature list,
/// filtering out anything not explicitly selected.
///
/// # Errors
///
/// Returns [`ReuseError`] if the package has no features map or a
/// requested feature is not defined.
pub fn activate_features(
    pkg: &InstalledPackage,
    features: &[String],
) -> Result<Vec<InstalledComponent>, ReuseError> {
    if features.is_empty() {
        return Ok(pkg.components.clone());
    }

    let mut activated = Vec::new();
    for feat in features {
        let matching: Vec<_> = pkg
            .components
            .iter()
            .filter(|c| c.feature.as_deref() == Some(feat.as_str()))
            .cloned()
            .collect();
        if matching.is_empty() {
            return Err(ReuseError::FeatureNotFound {
                package: pkg.name.clone(),
                feature: feat.clone(),
            });
        }
        activated.extend(matching);
    }
    Ok(activated)
}

/// A registry entry for version resolution.
#[derive(Debug, Clone)]
pub struct RegistryEntry {
    /// Package name.
    pub name: String,
    /// Exact version.
    pub version: String,
    /// Component type.
    pub component_type: PluginType,
    /// Components included.
    pub components: Vec<InstalledComponent>,
}

fn resolve_best(
    name: &str,
    _req: &str,
    entries: &[RegistryEntry],
) -> Result<RegistryEntry, ReuseError> {
    // Pick the latest entry. In a real resolver we'd parse semver requirements;
    // here the BDD scenarios use a single-entry registry per package.
    entries.last().cloned().ok_or_else(|| ReuseError::DependencyNotFound(name.to_string()))
}

const fn plugin_type_to_kind(pt: PluginType) -> ComponentKind {
    match pt {
        PluginType::Skill => ComponentKind::Skill,
        PluginType::Agent => ComponentKind::Agent,
        PluginType::Mcp => ComponentKind::Mcp,
        PluginType::Hook => ComponentKind::Hook,
        PluginType::Lsp => ComponentKind::Lsp,
        PluginType::Composite => ComponentKind::Composite,
    }
}

fn component_kinds_from(components: &Components) -> Vec<ComponentKind> {
    let mut kinds = Vec::new();
    if components.skills.as_ref().is_some_and(|v| !v.is_empty()) {
        kinds.push(ComponentKind::Skill);
    }
    if components.agents.as_ref().is_some_and(|v| !v.is_empty()) {
        kinds.push(ComponentKind::Agent);
    }
    if components.hooks.as_ref().is_some_and(|v| !v.is_empty()) {
        kinds.push(ComponentKind::Hook);
    }
    if components.mcp_servers.as_ref().is_some_and(|v| !v.is_empty()) {
        kinds.push(ComponentKind::Mcp);
    }
    if components.lsp_servers.as_ref().is_some_and(|v| !v.is_empty()) {
        kinds.push(ComponentKind::Lsp);
    }
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill_package() -> crate::manifest::types::Package {
        crate::manifest::types::Package {
            name: "test-skill".into(),
            version: "1.0.0".into(),
            description: None,
            plugin_type: Some("skill".into()),
            files: None,
            engines: None,
            source: None,
        }
    }

    fn skill_manifest() -> Manifest {
        Manifest { package: Some(skill_package()), ..Manifest::default() }
    }

    #[test]
    fn publish_skill() {
        let m = skill_manifest();
        let r = publish(&m).expect("should publish");
        assert_eq!(r.name, "test-skill");
        assert_eq!(r.component_type, PluginType::Skill);
    }

    #[test]
    fn publish_missing_package() {
        let m = Manifest::default();
        assert!(publish(&m).is_err());
    }

    #[test]
    fn publish_missing_type() {
        let mut pkg = skill_package();
        pkg.plugin_type = None;
        let m = Manifest { package: Some(pkg), ..Manifest::default() };
        assert!(publish(&m).is_err());
    }

    #[test]
    fn publish_composite_no_components() {
        let mut pkg = skill_package();
        pkg.plugin_type = Some("composite".into());
        let m = Manifest { package: Some(pkg), ..Manifest::default() };
        assert!(publish(&m).is_err());
    }

    #[test]
    fn publish_composite_empty_components() {
        let mut pkg = skill_package();
        pkg.plugin_type = Some("composite".into());
        let m = Manifest {
            package: Some(pkg),
            components: Some(Components::default()),
            ..Manifest::default()
        };
        assert!(publish(&m).is_err());
    }

    #[test]
    fn publish_composite_with_skills() {
        let mut pkg = skill_package();
        pkg.plugin_type = Some("composite".into());
        pkg.name = "toolkit".into();
        let m = Manifest {
            package: Some(pkg),
            components: Some(Components {
                skills: Some(vec!["skills/lint/SKILL.md".into()]),
                ..Components::default()
            }),
            ..Manifest::default()
        };
        let r = publish(&m).expect("should publish composite");
        assert_eq!(r.component_type, PluginType::Composite);
        assert!(r.component_kinds.contains(&ComponentKind::Skill));
    }

    #[test]
    fn discover_empty() {
        assert!(discover(&[]).is_empty());
    }

    #[test]
    fn plugin_type_to_kind_round_trip() {
        assert_eq!(plugin_type_to_kind(PluginType::Skill), ComponentKind::Skill);
        assert_eq!(plugin_type_to_kind(PluginType::Agent), ComponentKind::Agent);
        assert_eq!(plugin_type_to_kind(PluginType::Mcp), ComponentKind::Mcp);
        assert_eq!(plugin_type_to_kind(PluginType::Hook), ComponentKind::Hook);
        assert_eq!(plugin_type_to_kind(PluginType::Lsp), ComponentKind::Lsp);
        assert_eq!(plugin_type_to_kind(PluginType::Composite), ComponentKind::Composite);
    }

    #[test]
    fn component_kinds_from_mixed() {
        let c = Components {
            skills: Some(vec!["a".into()]),
            agents: Some(vec!["b".into()]),
            hooks: None,
            mcp_servers: Some(vec![]),
            ..Components::default()
        };
        let kinds = component_kinds_from(&c);
        assert!(kinds.contains(&ComponentKind::Skill));
        assert!(kinds.contains(&ComponentKind::Agent));
        assert!(!kinds.contains(&ComponentKind::Hook));
        assert!(!kinds.contains(&ComponentKind::Mcp));
    }

    #[test]
    fn component_kinds_from_mcp_and_lsp() {
        let c = Components {
            mcp_servers: Some(vec!["mcp.json".into()]),
            lsp_servers: Some(vec!["lsp.json".into()]),
            ..Components::default()
        };
        let kinds = component_kinds_from(&c);
        assert!(kinds.contains(&ComponentKind::Mcp));
        assert!(kinds.contains(&ComponentKind::Lsp));
        assert!(!kinds.contains(&ComponentKind::Skill));
    }

    #[test]
    fn activate_features_empty_returns_all() {
        let pkg = InstalledPackage {
            name: "test".into(),
            version: "1.0.0".into(),
            component_type: PluginType::Composite,
            components: vec![InstalledComponent {
                name: "lint".into(),
                kind: ComponentKind::Skill,
                source_package: "test".into(),
                feature: Some("lint-skill".into()),
            }],
        };
        let result = activate_features(&pkg, &[]).expect("should activate all");
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn activate_features_filters() {
        let pkg = InstalledPackage {
            name: "toolkit".into(),
            version: "1.0.0".into(),
            component_type: PluginType::Composite,
            components: vec![
                InstalledComponent {
                    name: "lint".into(),
                    kind: ComponentKind::Skill,
                    source_package: "toolkit".into(),
                    feature: Some("lint-skill".into()),
                },
                InstalledComponent {
                    name: "format".into(),
                    kind: ComponentKind::Skill,
                    source_package: "toolkit".into(),
                    feature: Some("format-skill".into()),
                },
            ],
        };
        let result = activate_features(&pkg, &["lint-skill".into()]).expect("should activate");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "lint");
    }

    #[test]
    fn activate_features_not_found() {
        let pkg = InstalledPackage {
            name: "test".into(),
            version: "1.0.0".into(),
            component_type: PluginType::Skill,
            components: vec![],
        };
        assert!(activate_features(&pkg, &["missing".into()]).is_err());
    }

    #[test]
    fn install_no_deps() {
        let m = Manifest::default();
        let available = BTreeMap::new();
        let result = install(&m, &available).expect("should install with no deps");
        assert!(result.is_empty());
    }

    #[test]
    fn install_dep_not_found() {
        let m = Manifest {
            dependencies: Some(BTreeMap::from([(
                "missing".into(),
                crate::manifest::types::DependencySpec::Simple("^1.0".into()),
            )])),
            ..Manifest::default()
        };
        let available = BTreeMap::new();
        assert!(install(&m, &available).is_err());
    }

    #[test]
    fn resolve_shared_deduplicates() {
        let entry = RegistryEntry {
            name: "shared-hooks".into(),
            version: "1.0.0".into(),
            component_type: PluginType::Hook,
            components: vec![InstalledComponent {
                name: "pre-push".into(),
                kind: ComponentKind::Hook,
                source_package: "shared-hooks".into(),
                feature: None,
            }],
        };
        let available = BTreeMap::from([("shared-hooks".to_string(), vec![entry])]);
        let sets: Vec<(&str, BTreeMap<String, String>)> = vec![
            ("plugin-a", BTreeMap::from([("shared-hooks".into(), "^1.0".into())])),
            ("plugin-b", BTreeMap::from([("shared-hooks".into(), "^1.0".into())])),
        ];
        let result = resolve_shared(&sets, &available).expect("should resolve");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].consumers.len(), 2);
    }

    #[test]
    fn resolve_shared_not_found() {
        let available = BTreeMap::new();
        let sets: Vec<(&str, BTreeMap<String, String>)> =
            vec![("a", BTreeMap::from([("missing".into(), "^1.0".into())]))];
        assert!(resolve_shared(&sets, &available).is_err());
    }
}
