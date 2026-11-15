//! Boundary adapters for [`CatalogSource`] and [`ModelListing`]. All catalog
//! IO lives here; listing normalization and refresh policy are pure helpers.

use std::path::PathBuf;

use super::listing::{ModelListing, RemoteModel, listing_url};
use super::listing_json::parse_listing;
use super::model::{CatalogDoc, ProviderPreset, SCHEMA_VERSION};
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

    /// Write JSON through a sibling temp file + rename, creating the config
    /// directory if this is the user's first overlay.
    pub fn write_overlay(&self, doc: &CatalogDoc) -> Result<(), std::io::Error> {
        let json = serde_json::to_string_pretty(doc).map_err(std::io::Error::other)?;
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        crate::fs_atomic::atomic_write_sync(&self.path, json.as_bytes())
    }
}

impl CatalogSource for FileSource {
    fn load(&self) -> Result<Option<CatalogDoc>, CatalogError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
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

/// Fetch an explicit listing URL with the key named by the preset's
/// `api_key_env`. Blocking IO: invoke outside an async runtime worker.
#[derive(Debug, Clone, Default)]
pub struct OpenAiModelsSource;

impl ModelListing for OpenAiModelsSource {
    fn list(&self, preset: &ProviderPreset) -> Result<Vec<RemoteModel>, CatalogError> {
        let url = listing_url(preset).ok_or_else(|| CatalogError::Io {
            path: PathBuf::from("models_endpoint"),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput,
                "no listing URL resolves; set models_endpoint to an absolute HTTPS URL or a path relative to base_url"),
        })?;
        let io_error = |source: std::io::Error| CatalogError::Io {
            path: PathBuf::from(&url),
            source,
        };
        let key = preset
            .api_key_env
            .as_deref()
            .and_then(|name| std::env::var(name).ok())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                io_error(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!(
                        "environment variable {} not set or empty",
                        preset.api_key_env.as_deref().unwrap_or("(none)")
                    ),
                ))
            })?;

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| io_error(std::io::Error::other(error)))?;
        let response = client
            .get(&url)
            .bearer_auth(key)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|error| io_error(std::io::Error::other(error)))?;
        let body: serde_json::Value = response
            .json()
            .map_err(|error| io_error(std::io::Error::other(error)))?;
        parse_listing(&body).map_err(|message| {
            io_error(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                message,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "dirge-catalog-{}-{:?}-{}",
                std::process::id(),
                std::thread::current().id(),
                crate::time_util::now_unix_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn embedded_parses_and_defaults_are_set() {
        let doc = EmbeddedSource.load().unwrap().unwrap();
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        assert!(!doc.providers.is_empty());
        for (name, preset) in &doc.providers {
            assert!(
                preset
                    .default_model
                    .as_deref()
                    .is_some_and(|model| !model.is_empty()),
                "preset {name} has no default_model"
            );
            assert!(
                preset
                    .provider_type
                    .as_deref()
                    .is_some_and(|kind| !kind.is_empty()),
                "preset {name} has no provider_type"
            );
        }
        assert!(!doc.families.is_empty());
        assert!(!doc.models.is_empty());
    }

    #[test]
    fn missing_file_is_absent() {
        let source = FileSource::new("/nonexistent/dirge/catalog-does-not-exist.json");
        assert!(source.load().unwrap().is_none());
    }

    #[test]
    fn malformed_file_is_parse_error() {
        let directory = TempDir::new();
        let path = directory.path().join("catalog.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(matches!(
            FileSource::new(path).load().unwrap_err(),
            CatalogError::Parse { .. }
        ));
    }

    #[test]
    fn future_schema_is_rejected() {
        let error = parse_doc(r#"{"schema_version":99}"#, "test").unwrap_err();
        assert!(matches!(error, CatalogError::UnsupportedSchema { .. }));
    }

    #[test]
    fn atomic_write_creates_directory_and_replaces_complete_document() {
        let directory = TempDir::new();
        let path = directory.path().join("dirge/catalog.json");
        let source = FileSource::new(&path);
        let mut doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            ..Default::default()
        };
        source.write_overlay(&doc).unwrap();
        assert_eq!(source.load().unwrap(), Some(doc.clone()));

        doc.providers.insert(
            "test".into(),
            ProviderPreset {
                provider_type: Some("openai".into()),
                default_model: Some("m".into()),
                ..Default::default()
            },
        );
        source.write_overlay(&doc).unwrap();
        assert_eq!(source.load().unwrap(), Some(doc));
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1,
            "no temp file left behind"
        );
    }

    #[test]
    fn listing_without_endpoint_is_rejected_before_any_network_io() {
        let error = OpenAiModelsSource
            .list(&ProviderPreset::default())
            .unwrap_err();
        assert!(error.to_string().contains("no listing URL resolves"));
    }
}
