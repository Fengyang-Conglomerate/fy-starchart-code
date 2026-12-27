//! Unified error and result types.

use std::fmt;
use std::path::PathBuf;

/// Unified result alias for `fy-starchart`.
pub type Result<T> = std::result::Result<T, Error>;

/// Runtime and parsing error enum for `fy-starchart`.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// Local file read/write failure.
    Io {
        /// File path associated with the error, if any.
        path: Option<PathBuf>,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// HTTP request or status code failure.
    Http {
        /// Target endpoint description.
        url: String,
        /// Failure reason.
        message: String,
    },
    /// JSON parsing or serialization failure.
    Json {
        /// Context description.
        context: String,
        /// Underlying `serde_json` error.
        source: serde_json::Error,
    },
    /// TOML parsing or serialization failure (covering config files and history snapshots).
    Toml {
        /// Context description (e.g. config path or snapshot operation).
        context: String,
        /// Underlying TOML deserialization/serialization error.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// Invalid date, version tag, argument, or custom data format.
    InvalidInput(String),
}

impl Error {
    /// Constructs an I/O error with a file path.
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: Some(path.into()),
            source,
        }
    }

    /// Constructs a JSON error with context.
    pub(crate) fn json(context: impl Into<String>, source: serde_json::Error) -> Self {
        Self::Json {
            context: context.into(),
            source,
        }
    }

    /// Constructs a TOML deserialization error with context.
    pub(crate) fn toml_de(context: impl Into<String>, source: toml::de::Error) -> Self {
        Self::Toml {
            context: context.into(),
            source: Box::new(source),
        }
    }

    /// Constructs a TOML serialization error with context.
    #[allow(dead_code)]
    pub(crate) fn toml_ser(context: impl Into<String>, source: toml::ser::Error) -> Self {
        Self::Toml {
            context: context.into(),
            source: Box::new(source),
        }
    }

    /// Constructs an HTTP error.
    #[cfg(feature = "fetch")]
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
            Self::Toml { context, source } => write!(f, "TOML error ({context}): {source}"),
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            Self::Toml { source, .. } => Some(source.as_ref()),
            Self::Http { .. } | Self::InvalidInput(_) => None,
        }
    }
}
