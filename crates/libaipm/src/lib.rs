//! Core library for AIPM — AI Plugin Manager.
//!
//! This crate contains the shared logic used by the `aipm` binary: manifest
//! parsing, dependency resolution, content-addressable store, lockfile
//! management, and linking.

pub mod acquirer;
pub mod cache;
pub mod discovery;
mod discovery_legacy;
pub mod engine;
pub mod environment;
pub mod frontmatter;
pub mod fs;
pub mod generate;
pub mod init;
pub mod installed;
pub mod installer;
pub mod linker;
pub mod lint;
pub mod locked_file;
pub mod lockfile;
pub mod logging;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod make;
pub mod manifest;
pub mod marketplace;
pub mod migrate;
pub mod orchestration;
pub mod pack;
pub mod patch;
pub mod path_security;
pub mod platform;
pub mod portability;
pub mod publish;
pub mod registry;
pub mod resolver;
pub mod reuse;
pub mod security;
pub mod spec;
pub mod store;
pub mod version;
#[cfg(feature = "wizard")]
pub mod wizard;
pub mod workspace;
pub mod workspace_init;

// Re-export engine-spec types and modules for convenient libaipm-side use.
// `libaipm::Engine` resolves to the schema-driven enum from
// libaipm-engine-spec; the legacy hand-written enum still lives at
// `libaipm::engine::Engine` until feature #18 replaces it.
pub use libaipm_engine_spec::{constraints, paths, Engine, EngineSet, MarketplaceHost};

/// Returns the library version.
#[must_use]
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!version().is_empty());
    }
}
