//! Error types for monorepo orchestration operations.

/// Errors that can occur during orchestration operations.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A workspace configuration or resolution error.
    #[error("workspace error: {0}")]
    Workspace(String),

    /// An orchestrator integration error.
    #[error("orchestrator error: {0}")]
    Orchestrator(String),

    /// A catalog resolution error.
    #[error("catalog error: {0}")]
    Catalog(String),

    /// A workspace protocol validation error.
    #[error("workspace protocol error: {0}")]
    Protocol(String),

    /// A filter expression error.
    #[error("filter error: {0}")]
    Filter(String),

    /// A validation error across workspace members.
    #[error("validation error: {0}")]
    Validation(String),

    /// A publish pre-check error.
    #[error("publish error: {0}")]
    Publish(String),
}
