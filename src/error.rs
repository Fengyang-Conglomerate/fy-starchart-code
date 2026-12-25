//! Unified error and result type definitions.

use std::fmt;
use std::path::PathBuf;

/// Unified result alias for `fy-starchart`.
pub type Result<T> = std::result::Result<T, Error>;

/// Runtime and parsing errors for `fy-starchart`.
#[derive(Debug)]
pub enum Error {
    /// Local file read/write failure.
    Io {
        /// Path to the file involved, if available.
        path: Option<PathBuf>,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// HTTP request or non-success status failure.
    Http {
        /// Target endpoint URL or description.
        url: String,
        /// Failure details.
        message: String,
    },
    /// JSON deserialization or serialization failure.
    Json {
        /// Operation context.
        context: String,
        /// Underlying `serde_json` error.
        source: serde_json::Error,
    },
    /// TOML configuration parsing failure.
    Toml {
        /// Configuration file path.
        path: PathBuf,
        /// Underlying `toml` error.
        source: toml::de::Error,
    },
    /// Invalid date, version tag, argument, or custom data format.
    InvalidInput(String),
}

impl Error {
    /// Construct an I/O error annotated with a file path.
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: Some(path.into()),
            source,
        }
    }

    /// Construct a JSON error annotated with context.
    pub(crate) fn json(context: impl Into<String>, source: serde_json::Error) -> Self {
        Self::Json {
            context: context.into(),
            source,
        }
    }

    /// Construct an HTTP error.
    pub(crate) fn http(url: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Http {
            url: url.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                path: Some(path),
                source,
            } => write!(f, "I/O error at {}: {source}", path.display()),
            Self::Io { path: None, source } => write!(f, "I/O error: {source}"),
            Self::Http { url, message } => write!(f, "HTTP request failed ({url}): {message}"),
            Self::Json { context, source } => write!(f, "JSON error ({context}): {source}"),
            Self::Toml { path, source } => {
                write!(f, "failed to parse config {}: {source}", path.display())
            }
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            Self::Toml { source, .. } => Some(source),
            Self::Http { .. } | Self::InvalidInput(_) => None,
        }
    }
}
