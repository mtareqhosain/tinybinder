use std::{io, path::PathBuf};

use crate::DocId;

/// Errors returned by the core.
#[derive(thiserror::Error, Debug)]
pub enum CoreError {
    /// A file system operation failed.
    #[error("{}: {source}", path.display())]
    Io {
        /// File or folder involved.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// A path resolved to somewhere outside the configured folders.
    #[error("{} is outside the configured folders", .0.display())]
    OutsideRoot(PathBuf),
    /// No document with this id.
    #[error("document not found")]
    NotFound(DocId),
    /// The file changed on disk since it was opened.
    #[error("the file changed on disk since you opened it")]
    Conflict,
    /// A request that cannot be carried out.
    #[error("{0}")]
    Invalid(String),
    /// The configuration could not be read or written.
    #[error("configuration: {0}")]
    Config(String),
    /// A renderer could not be set up.
    #[error("renderer: {0}")]
    Render(String),
    /// Search index failure.
    #[error("search: {0}")]
    Index(#[from] tantivy::TantivyError),
}

impl CoreError {
    /// Short machine-readable name of the error.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Io { .. } => "io",
            Self::OutsideRoot(_) => "outside_root",
            Self::NotFound(_) => "not_found",
            Self::Conflict => "conflict",
            Self::Invalid(_) => "invalid",
            Self::Config(_) => "config",
            Self::Render(_) => "render",
            Self::Index(_) => "search",
        }
    }
}
