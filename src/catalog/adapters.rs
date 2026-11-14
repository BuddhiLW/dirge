//! Boundary adapters for the [`CatalogSource`] port (layer 4). All catalog IO
//! lives here.

use std::path::PathBuf;

use super::model::{CatalogDoc, SCHEMA_VERSION};
use super::source::{CatalogError, CatalogSource};

/// The built-in catalog compiled into the binary.
pub const EMBEDDED_JSON: &str = include_str!("data/catalog.json");

/// Parse a catalog document from JSON text, checking the schema version.
pub fn parse_doc(text: &str, origin: &str) -> Result<CatalogDoc, CatalogError> {
    let doc: CatalogDoc = serde_json::from_str(text).map_err(|source| CatalogError::Parse {
        origin: origin.to_string(),
        source,
    })?;
    if doc.schema_version > SCHEMA_VERSION {
        return Err(CatalogError::UnsupportedSchema {
            origin: origin.to_string(),
            found: doc.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    Ok(doc)
}

/// The embedded built-in document.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmbeddedSource;

impl CatalogSource for EmbeddedSource {
    fn load(&self) -> Result<Option<CatalogDoc>, CatalogError> {
        parse_doc(EMBEDDED_JSON, "embedded").map(Some)
    }

    fn describe(&self) -> String {
        "embedded catalog".to_string()
    }
}

/// A user overlay file. A missing file is `Ok(None)`.
#[derive(Debug, Clone)]
pub struct FileSource {
    pub path: PathBuf,
}

impl FileSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        FileSource { path: path.into() }
    }
}

impl CatalogSource for FileSource {
    fn load(&self) -> Result<Option<CatalogDoc>, CatalogError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(CatalogError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        parse_doc(&text, &self.path.display().to_string()).map(Some)
    }

    fn describe(&self) -> String {
        self.path.display().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_parses_and_defaults_are_set() {
        let doc = EmbeddedSource.load().unwrap().unwrap();
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        assert!(!doc.providers.is_empty());
        for (name, preset) in &doc.providers {
            let m = preset.default_model.as_deref().unwrap_or("");
            assert!(!m.is_empty(), "preset {name} has no default_model");
            assert!(
                preset
                    .provider_type
                    .as_deref()
                    .is_some_and(|t| !t.is_empty()),
                "preset {name} has no provider_type"
            );
        }
        assert!(!doc.families.is_empty());
        assert!(!doc.models.is_empty());
    }

    #[test]
    fn missing_file_is_absent() {
        let src = FileSource::new("/nonexistent/dirge/catalog-does-not-exist.json");
        assert!(src.load().unwrap().is_none());
    }

    #[test]
    fn malformed_file_is_parse_error() {
        let path = std::env::temp_dir().join(format!(
            "dirge-catalog-malformed-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, "{ not json").unwrap();
        let err = FileSource::new(&path).load().unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(matches!(err, CatalogError::Parse { .. }));
    }

    #[test]
    fn future_schema_is_rejected() {
        let err = parse_doc(r#"{"schema_version": 99}"#, "t").unwrap_err();
        assert!(matches!(err, CatalogError::UnsupportedSchema { .. }));
    }
}
