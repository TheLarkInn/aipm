//! Monorepo orchestration: workspace operations, orchestrator integration,
//! catalog resolution, workspace protocol handling, and filtering.

pub mod error;

use std::collections::{BTreeMap, BTreeSet};

pub use error::Error;

/// Supported external orchestrator types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrchestratorType {
    /// Microsoft Rush monorepo orchestrator.
    Rush,
    /// Vercel Turborepo.
    Turborepo,
    /// Microsoft `BuildXL`.
    BuildXl,
    /// `MSBuild`.
    MsBuild,
}

impl OrchestratorType {
    /// Parse an orchestrator type from a string.
    ///
    /// # Errors
    ///
    /// Returns `Error::Orchestrator` if the string is not a recognized type.
    pub fn from_str_checked(s: &str) -> Result<Self, Error> {
        match s.to_lowercase().as_str() {
            "rush" => Ok(Self::Rush),
            "turborepo" => Ok(Self::Turborepo),
            "buildxl" => Ok(Self::BuildXl),
            "msbuild" => Ok(Self::MsBuild),
            other => Err(Error::Orchestrator(format!("unknown orchestrator type: {other}"))),
        }
    }
}

/// A resolved dependency with its version pinned.
#[derive(Debug, Clone)]
pub struct ResolvedDep {
    /// Package name.
    pub name: String,
    /// Resolved version string.
    pub version: String,
}

/// Result of running a workspace command against members.
#[derive(Debug, Clone)]
pub struct MemberCommandResult {
    /// Member name.
    pub member: String,
    /// Whether the command succeeded.
    pub success: bool,
    /// Output or error message.
    pub message: String,
}

/// Lifecycle hook event names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleHook {
    /// Runs before install.
    PreInstall,
    /// Runs after install.
    PostInstall,
    /// Runs before build.
    PreBuild,
    /// Runs after build.
    PostBuild,
}

impl LifecycleHook {
    /// Parse a hook name from a string.
    ///
    /// # Errors
    ///
    /// Returns `Error::Orchestrator` if the hook name is unrecognized.
    pub fn from_str_checked(s: &str) -> Result<Self, Error> {
        match s {
            "preinstall" => Ok(Self::PreInstall),
            "postinstall" => Ok(Self::PostInstall),
            "prebuild" => Ok(Self::PreBuild),
            "postbuild" => Ok(Self::PostBuild),
            other => Err(Error::Orchestrator(format!("unknown lifecycle hook: {other}"))),
        }
    }
}

/// Rush-compatible project configuration output.
#[derive(Debug, Clone)]
pub struct RushConfig {
    /// Project entries mapping names to directories.
    pub projects: Vec<RushProject>,
    /// Commands registered for aipm.
    pub commands: Vec<String>,
}

/// A project entry in a Rush config.
#[derive(Debug, Clone)]
pub struct RushProject {
    /// Package name.
    pub package_name: String,
    /// Project folder relative to workspace root.
    pub project_folder: String,
}

/// Turborepo pipeline configuration output.
#[derive(Debug, Clone)]
pub struct TurboConfig {
    /// Pipeline task entries.
    pub pipeline: BTreeMap<String, TurboPipelineEntry>,
}

/// A pipeline entry in a Turborepo config.
#[derive(Debug, Clone)]
pub struct TurboPipelineEntry {
    /// Tasks this depends on.
    pub depends_on: Vec<String>,
    /// Output directories to cache.
    pub outputs: Vec<String>,
}

/// Validation warning about workspace inconsistency.
#[derive(Debug, Clone)]
pub struct ValidationWarning {
    /// The dependency name with inconsistent versions.
    pub dependency: String,
    /// Member-to-range map showing the conflict.
    pub member_ranges: BTreeMap<String, String>,
}

/// Filter expression for targeting workspace members.
#[derive(Debug, Clone)]
pub enum FilterExpr {
    /// Match by package name glob pattern (e.g., `plugin-*`).
    NamePattern(String),
    /// Match by directory path glob (e.g., `./plugins/**`).
    DirPath(String),
    /// Match packages changed since a git ref (e.g., `[origin/main]`).
    ChangedSince(String),
    /// Match a package and its transitive dependencies (e.g., `plugin-cli...`).
    WithDeps(String),
    /// Match a package and all its dependents (e.g., `...shared-utils`).
    Dependents(String),
    /// Exclude a package (e.g., `!plugin-c`).
    Exclude(String),
}

impl FilterExpr {
    /// Parse a filter expression string.
    ///
    /// # Errors
    ///
    /// Returns `Error::Filter` if the expression cannot be parsed.
    pub fn parse(s: &str) -> Result<Self, Error> {
        if s.is_empty() {
            return Err(Error::Filter("empty filter expression".to_string()));
        }
        if s.starts_with('!') {
            return Ok(Self::Exclude(s.trim_start_matches('!').to_string()));
        }
        if s.starts_with('[') && s.ends_with(']') {
            let inner = &s[1..s.len() - 1];
            return Ok(Self::ChangedSince(inner.to_string()));
        }
        if s.starts_with("...") {
            return Ok(Self::Dependents(s.trim_start_matches("...").to_string()));
        }
        if s.ends_with("...") {
            return Ok(Self::WithDeps(s.trim_end_matches("...").to_string()));
        }
        if s.starts_with("./") || s.starts_with("../") {
            return Ok(Self::DirPath(s.to_string()));
        }
        Ok(Self::NamePattern(s.to_string()))
    }
}

/// Resolve catalog references in member dependencies.
///
/// Returns the resolved version range for a dependency that uses `"catalog:"`
/// or `"catalog:<name>"` syntax.
///
/// # Errors
///
/// Returns `Error::Catalog` if the catalog or named catalog is not found, or
/// if the dependency is not in the referenced catalog.
pub fn resolve_catalog_ref(
    catalog_ref: &str,
    dep_name: &str,
    default_catalog: &BTreeMap<String, String>,
    named_catalogs: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<String, Error> {
    if catalog_ref == "catalog:" {
        default_catalog.get(dep_name).cloned().ok_or_else(|| {
            Error::Catalog(format!("dependency '{dep_name}' not found in default catalog"))
        })
    } else if let Some(name) = catalog_ref.strip_prefix("catalog:") {
        let cat = named_catalogs
            .get(name)
            .ok_or_else(|| Error::Catalog(format!("named catalog '{name}' not found")))?;
        cat.get(dep_name).cloned().ok_or_else(|| {
            Error::Catalog(format!("dependency '{dep_name}' not found in catalog '{name}'"))
        })
    } else {
        Err(Error::Catalog(format!("invalid catalog reference: '{catalog_ref}'")))
    }
}

/// Validate the workspace protocol value for a dependency.
///
/// Valid workspace protocol values are `"*"` (any version from the workspace sibling).
/// Other values like `"^"` and `"="` are rejected.
///
/// # Errors
///
/// Returns `Error::Protocol` for invalid workspace protocol values.
pub fn validate_workspace_protocol(protocol: &str) -> Result<(), Error> {
    match protocol {
        "*" => Ok(()),
        "^" | "=" => Err(Error::Protocol(format!(
            "invalid workspace protocol '{protocol}' — only '*' is supported"
        ))),
        other => Err(Error::Protocol(format!(
            "invalid workspace protocol '{other}' — only '*' is supported"
        ))),
    }
}

/// Replace workspace protocol references with real versions for publishing.
///
/// Given a member's dependencies and the workspace member versions map,
/// returns new dependency specs with workspace references replaced by
/// the actual version of the referenced workspace sibling.
///
/// # Errors
///
/// Returns `Error::Publish` if a workspace-referenced sibling is not found.
pub fn replace_workspace_refs_for_publish(
    deps: &BTreeMap<String, WorkspaceDep>,
    member_versions: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Error> {
    let mut result = BTreeMap::new();
    for (name, dep) in deps {
        match dep {
            WorkspaceDep::Registry(version) => {
                result.insert(name.clone(), version.clone());
            },
            WorkspaceDep::Workspace(_protocol) => {
                let version = member_versions.get(name).ok_or_else(|| {
                    Error::Publish(format!(
                        "workspace sibling '{name}' not found — cannot publish with workspace-only deps"
                    ))
                })?;
                result.insert(name.clone(), version.clone());
            },
            WorkspaceDep::Catalog(cat_ref) => {
                result.insert(name.clone(), cat_ref.clone());
            },
        }
    }
    Ok(result)
}

/// Dependency source in a workspace context.
#[derive(Debug, Clone)]
pub enum WorkspaceDep {
    /// A regular registry dependency with a version requirement.
    Registry(String),
    /// A workspace protocol reference.
    Workspace(String),
    /// A catalog reference (already resolved range).
    Catalog(String),
}

/// Check that no unresolved workspace-only references remain before publish.
///
/// # Errors
///
/// Returns `Error::Publish` if any workspace references are still present.
pub fn check_publishable(deps: &BTreeMap<String, WorkspaceDep>) -> Result<(), Error> {
    let ws_deps: Vec<&String> = deps
        .iter()
        .filter_map(|(name, dep)| match dep {
            WorkspaceDep::Workspace(_) => Some(name),
            _ => None,
        })
        .collect();
    if ws_deps.is_empty() {
        Ok(())
    } else {
        Err(Error::Publish(format!(
            "cannot publish with unresolved workspace references: {}",
            ws_deps.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        )))
    }
}

/// Validate workspace member consistency: check for conflicting version
/// ranges of the same dependency across members.
pub fn validate_member_consistency(
    member_deps: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<ValidationWarning> {
    let mut dep_ranges: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (member, deps) in member_deps {
        for (dep_name, range) in deps {
            dep_ranges.entry(dep_name.clone()).or_default().insert(member.clone(), range.clone());
        }
    }
    dep_ranges
        .into_iter()
        .filter_map(|(dep_name, ranges)| {
            let unique_ranges: BTreeSet<&String> = ranges.values().collect();
            if unique_ranges.len() > 1 {
                Some(ValidationWarning { dependency: dep_name, member_ranges: ranges })
            } else {
                None
            }
        })
        .collect()
}

/// Generate a Rush-compatible configuration from workspace members.
pub fn generate_rush_config(members: &BTreeMap<String, String>) -> RushConfig {
    let projects = members
        .iter()
        .map(|(name, path)| RushProject {
            package_name: name.clone(),
            project_folder: path.clone(),
        })
        .collect();
    RushConfig {
        projects,
        commands: vec![
            "aipm install".to_string(),
            "aipm build".to_string(),
            "aipm lint".to_string(),
            "aipm test".to_string(),
        ],
    }
}

/// Generate a Turborepo-compatible configuration from workspace members.
pub fn generate_turbo_config() -> TurboConfig {
    let mut pipeline = BTreeMap::new();
    pipeline.insert(
        "aipm#install".to_string(),
        TurboPipelineEntry { depends_on: vec![], outputs: vec![".aipm-cache/**".to_string()] },
    );
    pipeline.insert(
        "aipm#build".to_string(),
        TurboPipelineEntry {
            depends_on: vec!["aipm#install".to_string()],
            outputs: vec!["dist/**".to_string()],
        },
    );
    pipeline.insert(
        "aipm#lint".to_string(),
        TurboPipelineEntry { depends_on: vec!["aipm#install".to_string()], outputs: vec![] },
    );
    pipeline.insert(
        "aipm#test".to_string(),
        TurboPipelineEntry { depends_on: vec!["aipm#build".to_string()], outputs: vec![] },
    );
    TurboConfig { pipeline }
}

/// Apply a name glob pattern filter against a list of member names.
pub fn filter_by_name_pattern(members: &[String], pattern: &str) -> Vec<String> {
    glob::Pattern::new(pattern).map_or_else(
        |_| Vec::new(),
        |pat| members.iter().filter(|m| pat.matches(m)).cloned().collect(),
    )
}
/// Apply a directory path filter against member directory mappings.
pub fn filter_by_dir_path(
    member_dirs: &BTreeMap<String, String>,
    dir_pattern: &str,
) -> Vec<String> {
    let normalized = dir_pattern.trim_start_matches("./");
    let normalized = normalized.trim_end_matches("**").trim_end_matches('*');
    member_dirs
        .iter()
        .filter(|(_name, dir)| dir.starts_with(normalized))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Filter members that have changes since a given git ref.
/// Takes a set of changed file paths and member directory mappings.
pub fn filter_by_changed_since(
    member_dirs: &BTreeMap<String, String>,
    changed_files: &BTreeSet<String>,
) -> Vec<String> {
    member_dirs
        .iter()
        .filter(|(_name, dir)| changed_files.iter().any(|f| f.starts_with(dir.as_str())))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Get transitive dependencies for a given package.
pub fn transitive_deps(package: &str, dep_graph: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut visited = BTreeSet::new();
    let mut stack = vec![package.to_string()];
    while let Some(current) = stack.pop() {
        if visited.insert(current.clone()) {
            if let Some(deps) = dep_graph.get(&current) {
                for dep in deps {
                    if !visited.contains(dep) {
                        stack.push(dep.clone());
                    }
                }
            }
        }
    }
    visited.into_iter().collect()
}

/// Get all dependents of a given package (reverse dependency lookup).
pub fn transitive_dependents(
    package: &str,
    dep_graph: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let mut dependents = BTreeSet::new();
    dependents.insert(package.to_string());
    let mut changed = true;
    while changed {
        changed = false;
        for (name, deps) in dep_graph {
            if !dependents.contains(name) && deps.iter().any(|d| dependents.contains(d)) {
                dependents.insert(name.clone());
                changed = true;
            }
        }
    }
    dependents.into_iter().collect()
}

/// Exclude specific packages from a member list.
pub fn exclude_packages(members: &[String], exclude: &str) -> Vec<String> {
    members.iter().filter(|m| m.as_str() != exclude).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orchestrator_type_parsing() {
        assert!(matches!(OrchestratorType::from_str_checked("rush"), Ok(OrchestratorType::Rush)));
        assert!(matches!(
            OrchestratorType::from_str_checked("turborepo"),
            Ok(OrchestratorType::Turborepo)
        ));
        assert!(matches!(
            OrchestratorType::from_str_checked("buildxl"),
            Ok(OrchestratorType::BuildXl)
        ));
        assert!(matches!(
            OrchestratorType::from_str_checked("msbuild"),
            Ok(OrchestratorType::MsBuild)
        ));
        assert!(OrchestratorType::from_str_checked("unknown").is_err());
    }

    #[test]
    fn lifecycle_hook_parsing() {
        assert!(matches!(
            LifecycleHook::from_str_checked("preinstall"),
            Ok(LifecycleHook::PreInstall)
        ));
        assert!(matches!(
            LifecycleHook::from_str_checked("postinstall"),
            Ok(LifecycleHook::PostInstall)
        ));
        assert!(LifecycleHook::from_str_checked("unknown").is_err());
    }

    #[test]
    fn filter_expr_parsing() {
        assert!(matches!(FilterExpr::parse("plugin-*"), Ok(FilterExpr::NamePattern(_))));
        assert!(matches!(FilterExpr::parse("./plugins/**"), Ok(FilterExpr::DirPath(_))));
        assert!(matches!(FilterExpr::parse("[origin/main]"), Ok(FilterExpr::ChangedSince(_))));
        assert!(matches!(FilterExpr::parse("plugin-cli..."), Ok(FilterExpr::WithDeps(_))));
        assert!(matches!(FilterExpr::parse("...shared-utils"), Ok(FilterExpr::Dependents(_))));
        assert!(matches!(FilterExpr::parse("!plugin-c"), Ok(FilterExpr::Exclude(_))));
        assert!(FilterExpr::parse("").is_err());
    }

    #[test]
    fn validate_workspace_protocol_valid() {
        assert!(validate_workspace_protocol("*").is_ok());
    }

    #[test]
    fn validate_workspace_protocol_caret_rejected() {
        let err = validate_workspace_protocol("^").unwrap_err();
        assert!(err.to_string().contains("invalid workspace protocol"));
    }

    #[test]
    fn validate_workspace_protocol_equals_rejected() {
        let err = validate_workspace_protocol("=").unwrap_err();
        assert!(err.to_string().contains("invalid workspace protocol"));
    }

    #[test]
    fn catalog_resolution_default() {
        let mut cat = BTreeMap::new();
        cat.insert("common-skill".to_string(), "^2.0.0".to_string());
        let result = resolve_catalog_ref("catalog:", "common-skill", &cat, &BTreeMap::new());
        assert_eq!(result.as_deref(), Ok("^2.0.0"));
    }

    #[test]
    fn catalog_resolution_named() {
        let mut named = BTreeMap::new();
        let mut stable = BTreeMap::new();
        stable.insert("framework".to_string(), "^1.0.0".to_string());
        named.insert("stable".to_string(), stable);
        let result = resolve_catalog_ref("catalog:stable", "framework", &BTreeMap::new(), &named);
        assert_eq!(result.as_deref(), Ok("^1.0.0"));
    }

    #[test]
    fn catalog_resolution_missing_dep() {
        let cat = BTreeMap::new();
        let result = resolve_catalog_ref("catalog:", "missing", &cat, &BTreeMap::new());
        assert!(result.is_err());
    }

    #[test]
    fn member_consistency_conflict() {
        let mut member_deps = BTreeMap::new();
        let mut a_deps = BTreeMap::new();
        a_deps.insert("common".to_string(), "^1.0".to_string());
        let mut b_deps = BTreeMap::new();
        b_deps.insert("common".to_string(), "^2.0".to_string());
        member_deps.insert("plugin-a".to_string(), a_deps);
        member_deps.insert("plugin-b".to_string(), b_deps);
        let warnings = validate_member_consistency(&member_deps);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings.first().map(|w| w.dependency.as_str()), Some("common"));
    }

    #[test]
    fn member_consistency_no_conflict() {
        let mut member_deps = BTreeMap::new();
        let mut a_deps = BTreeMap::new();
        a_deps.insert("common".to_string(), "^1.0".to_string());
        let mut b_deps = BTreeMap::new();
        b_deps.insert("common".to_string(), "^1.0".to_string());
        member_deps.insert("plugin-a".to_string(), a_deps);
        member_deps.insert("plugin-b".to_string(), b_deps);
        let warnings = validate_member_consistency(&member_deps);
        assert!(warnings.is_empty());
    }

    #[test]
    fn rush_config_generation() {
        let mut members = BTreeMap::new();
        members.insert("plugin-a".to_string(), "plugins/plugin-a".to_string());
        let config = generate_rush_config(&members);
        assert_eq!(config.projects.len(), 1);
        assert!(!config.commands.is_empty());
    }

    #[test]
    fn turbo_config_generation() {
        let config = generate_turbo_config();
        assert!(config.pipeline.contains_key("aipm#install"));
        assert!(config.pipeline.contains_key("aipm#build"));
    }

    #[test]
    fn filter_by_name() {
        let members =
            vec!["plugin-auth".to_string(), "plugin-lint".to_string(), "tool-build".to_string()];
        let filtered = filter_by_name_pattern(&members, "plugin-*");
        assert_eq!(filtered, vec!["plugin-auth", "plugin-lint"]);
    }

    #[test]
    fn filter_by_dir() {
        let mut dirs = BTreeMap::new();
        dirs.insert("plugin-a".to_string(), "plugins/plugin-a".to_string());
        dirs.insert("tool-b".to_string(), "tools/tool-b".to_string());
        let filtered = filter_by_dir_path(&dirs, "./plugins/**");
        assert_eq!(filtered, vec!["plugin-a"]);
    }

    #[test]
    fn filter_by_changed() {
        let mut dirs = BTreeMap::new();
        dirs.insert("plugin-a".to_string(), "plugins/plugin-a".to_string());
        dirs.insert("plugin-b".to_string(), "plugins/plugin-b".to_string());
        let mut changed = BTreeSet::new();
        changed.insert("plugins/plugin-a/src/lib.rs".to_string());
        let filtered = filter_by_changed_since(&dirs, &changed);
        assert_eq!(filtered, vec!["plugin-a"]);
    }

    #[test]
    fn transitive_deps_graph() {
        let mut graph = BTreeMap::new();
        graph.insert("cli".to_string(), vec!["core".to_string()]);
        graph.insert("core".to_string(), vec![]);
        let deps = transitive_deps("cli", &graph);
        assert!(deps.contains(&"cli".to_string()));
        assert!(deps.contains(&"core".to_string()));
    }

    #[test]
    fn transitive_dependents_graph() {
        let mut graph = BTreeMap::new();
        graph.insert("plugin-a".to_string(), vec!["shared-utils".to_string()]);
        graph.insert("plugin-b".to_string(), vec!["shared-utils".to_string()]);
        graph.insert("shared-utils".to_string(), vec![]);
        let dependents = transitive_dependents("shared-utils", &graph);
        assert!(dependents.contains(&"shared-utils".to_string()));
        assert!(dependents.contains(&"plugin-a".to_string()));
        assert!(dependents.contains(&"plugin-b".to_string()));
    }

    #[test]
    fn exclude_packages_filter() {
        let members = vec!["plugin-a".to_string(), "plugin-b".to_string(), "plugin-c".to_string()];
        let filtered = exclude_packages(&members, "plugin-c");
        assert_eq!(filtered, vec!["plugin-a", "plugin-b"]);
    }

    #[test]
    fn check_publishable_with_workspace_refs() {
        let mut deps = BTreeMap::new();
        deps.insert("core".to_string(), WorkspaceDep::Workspace("*".to_string()));
        let err = check_publishable(&deps).unwrap_err();
        assert!(err.to_string().contains("workspace references"));
    }

    #[test]
    fn check_publishable_without_workspace_refs() {
        let mut deps = BTreeMap::new();
        deps.insert("core".to_string(), WorkspaceDep::Registry("^1.0".to_string()));
        assert!(check_publishable(&deps).is_ok());
    }

    #[test]
    fn replace_workspace_refs() {
        let mut deps = BTreeMap::new();
        deps.insert("core".to_string(), WorkspaceDep::Workspace("*".to_string()));
        let mut versions = BTreeMap::new();
        versions.insert("core".to_string(), "2.3.0".to_string());
        let result = replace_workspace_refs_for_publish(&deps, &versions);
        assert_eq!(result.as_ref().map(|r| r.get("core").cloned()), Ok(Some("2.3.0".to_string())));
    }

    #[test]
    fn replace_workspace_refs_missing_sibling() {
        let mut deps = BTreeMap::new();
        deps.insert("missing".to_string(), WorkspaceDep::Workspace("*".to_string()));
        let result = replace_workspace_refs_for_publish(&deps, &BTreeMap::new());
        assert!(result.is_err());
    }

    #[test]
    fn replace_catalog_refs_for_publish() {
        let mut deps = BTreeMap::new();
        deps.insert("common-skill".to_string(), WorkspaceDep::Catalog("^2.0.0".to_string()));
        let result = replace_workspace_refs_for_publish(&deps, &BTreeMap::new());
        assert_eq!(
            result.as_ref().map(|r| r.get("common-skill").cloned()),
            Ok(Some("^2.0.0".to_string()))
        );
    }

    #[test]
    fn validate_workspace_protocol_other_rejected() {
        let err = validate_workspace_protocol("~").unwrap_err();
        assert!(err.to_string().contains("invalid workspace protocol"));
    }

    #[test]
    fn catalog_resolution_invalid_ref() {
        let result = resolve_catalog_ref("invalid", "dep", &BTreeMap::new(), &BTreeMap::new());
        assert!(result.is_err());
    }

    #[test]
    fn catalog_resolution_named_missing_catalog() {
        let result =
            resolve_catalog_ref("catalog:missing", "dep", &BTreeMap::new(), &BTreeMap::new());
        assert!(result.is_err());
    }

    #[test]
    fn filter_expr_bracket_without_closing() {
        // Covers line 163 col 34: starts_with('[') && ends_with(']') — false branch
        let result = FilterExpr::parse("[no-closing-bracket");
        assert!(matches!(result, Ok(FilterExpr::NamePattern(_))));
    }

    #[test]
    fn filter_expr_relative_parent_dir() {
        // Covers line 173 col 35: starts_with("../") — true branch
        let result = FilterExpr::parse("../parent/path");
        assert!(matches!(result, Ok(FilterExpr::DirPath(_))));
    }

    #[test]
    fn transitive_deps_diamond_graph() {
        // Covers line 408 col 12 (visited.insert false) and line 411 col 24 (visited.contains true)
        let mut graph = BTreeMap::new();
        graph.insert("a".to_string(), vec!["b".to_string(), "c".to_string()]);
        graph.insert("b".to_string(), vec!["d".to_string()]);
        graph.insert("c".to_string(), vec!["d".to_string()]);
        graph.insert("d".to_string(), vec![]);
        let deps = transitive_deps("a", &graph);
        assert!(deps.contains(&"a".to_string()));
        assert!(deps.contains(&"b".to_string()));
        assert!(deps.contains(&"c".to_string()));
        assert!(deps.contains(&"d".to_string()));
        assert_eq!(deps.len(), 4);
    }

    #[test]
    fn transitive_dependents_unrelated_package() {
        // Covers line 432 col 46: deps.iter().any(|d| dependents.contains(d)) — false branch
        let mut graph = BTreeMap::new();
        graph.insert("plugin-a".to_string(), vec!["shared".to_string()]);
        graph.insert("plugin-b".to_string(), vec!["other".to_string()]);
        graph.insert("shared".to_string(), vec![]);
        graph.insert("other".to_string(), vec![]);
        let dependents = transitive_dependents("shared", &graph);
        assert!(dependents.contains(&"shared".to_string()));
        assert!(dependents.contains(&"plugin-a".to_string()));
        assert!(!dependents.contains(&"plugin-b".to_string()));
        assert!(!dependents.contains(&"other".to_string()));
    }
}
