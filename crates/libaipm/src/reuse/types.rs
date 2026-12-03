//! Types for the compositional-reuse module.

use std::collections::BTreeSet;

use crate::manifest::types::PluginType;

/// The kind of component within a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentKind {
    /// A skill definition.
    Skill,
    /// An agent definition.
    Agent,
    /// An MCP server configuration.
    Mcp,
    /// A hook definition.
    Hook,
    /// An LSP server configuration.
    Lsp,
    /// A composite package.
    Composite,
}

/// Result of a successful publish operation.
#[derive(Debug, Clone)]
pub struct PublishResult {
    /// Package name.
    pub name: String,
    /// Package version.
    pub version: String,
    /// Declared component type.
    pub component_type: PluginType,
    /// Component kinds contained in the package.
    pub component_kinds: Vec<ComponentKind>,
}

/// A single component installed from a dependency package.
#[derive(Debug, Clone)]
pub struct InstalledComponent {
    /// Component name.
    pub name: String,
    /// Component kind.
    pub kind: ComponentKind,
    /// Package the component came from.
    pub source_package: String,
    /// Feature gate (if the component is behind a feature flag).
    pub feature: Option<String>,
}

/// An installed dependency package with its resolved components.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    /// Package name.
    pub name: String,
    /// Resolved version.
    pub version: String,
    /// Declared component type.
    pub component_type: PluginType,
    /// Components exposed by the package.
    pub components: Vec<InstalledComponent>,
}

/// A resolved dependency shared by one or more consumers.
#[derive(Debug, Clone)]
pub struct ResolvedDependency {
    /// Package name.
    pub name: String,
    /// Resolved version.
    pub version: String,
    /// Declared component type.
    pub component_type: PluginType,
    /// Consumer plugins that depend on this package.
    pub consumers: BTreeSet<String>,
}

/// Errors from compositional-reuse operations.
#[derive(Debug)]
pub enum ReuseError {
    /// Manifest has no `[package]` section.
    MissingPackage(String),
    /// Package does not declare a component type.
    MissingComponentType(String),
    /// Component type string is invalid.
    InvalidComponentType(String),
    /// Composite package is missing `[components]`.
    MissingComponents(String),
    /// Dependency not found in registry.
    DependencyNotFound(String),
    /// Requested feature not found in package.
    FeatureNotFound {
        /// Package name.
        package: String,
        /// Feature name.
        feature: String,
    },
}

impl std::fmt::Display for ReuseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingPackage(msg) => write!(f, "missing package: {msg}"),
            Self::MissingComponentType(name) => {
                write!(f, "package '{name}' does not declare a component type")
            },
            Self::InvalidComponentType(msg) => write!(f, "invalid component type: {msg}"),
            Self::MissingComponents(msg) => write!(f, "missing components: {msg}"),
            Self::DependencyNotFound(name) => {
                write!(f, "dependency '{name}' not found in registry")
            },
            Self::FeatureNotFound { package, feature } => {
                write!(f, "feature '{feature}' not found in package '{package}'")
            },
        }
    }
}

impl std::error::Error for ReuseError {}
