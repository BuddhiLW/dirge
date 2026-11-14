//! The catalog source PORT (layer 3).
//!
//! Callers depend on this trait, not on file formats or locations. Adapters
//! (embedded JSON, user overlay files, later an HTTP `/models` fetch)
//! implement it.

use std::path::PathBuf;

use super::model::CatalogDoc;

/// Why a source could not produce a document.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("reading catalog {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing catalog {origin}: {source}")]
    Parse {
        origin: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("catalog {origin} has schema_version {found}, this dirge understands {supported}")]
    UnsupportedSchema {
        origin: String,
        found: u32,
        supported: u32,
    },
}

/// Something that can provide a catalog document.
pub trait CatalogSource {
    /// `Ok(None)` means the source is absent (no file, env var unset).
    fn load(&self) -> Result<Option<CatalogDoc>, CatalogError>;

    /// Human-readable origin, for log messages.
    fn describe(&self) -> String {
        "catalog source".to_string()
    }
}
