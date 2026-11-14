//! Boundary adapters for the [`CatalogSource`] port (layer 4). All catalog IO
//! lives here, plus the [`ModelListing`] adapter and atomic overlay writes.

use std::path::PathBuf;

use super::listing::{ModelListing, RemoteModel};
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

impl FileSource {
    /// Write `doc` as JSON to `self.path` atomically (tmp file + rename)
    /// via [`crate::fs_atomic::atomic_write_sync`].
    pub fn write_overlay(&self, doc: &CatalogDoc) -> Result<(), std::io::Error> {
        let json = serde_json::to_string_pretty(doc).map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::Other, e)
        })?;
        crate::fs_atomic::atomic_write_sync(&self.path, json.as_bytes())
    }
}

/// An adapter that fetches a provider's model list via its
/// `GET {base_url}{models_endpoint}` endpoint.
///
/// The request carries `Authorization: Bearer <key>` where the key comes
/// from the environment variable named by the preset's `api_key_env`.
/// The response must be a JSON object whose `"data"` array contains
/// OpenAI-style model entries with Venice/OpenRouter extensions.
#[derive(Debug, Clone, Default)]
pub struct OpenAiModelsSource;

impl ModelListing for OpenAiModelsSource {
    fn list(
        &self,
        preset: &super::model::ProviderPreset,
    ) -> Result<Vec<RemoteModel>, CatalogError> {
        let base = preset
            .base_url
            .as_deref()
            .unwrap_or("https://api.openai.com/v1");
        let endpoint = preset.models_endpoint.as_deref().unwrap_or("/models");
        let url = format!("{base}{endpoint}");

        let key = preset
            .api_key_env
            .as_deref()
            .and_then(|env| std::env::var(env).ok())
            .ok_or_else(|| CatalogError::Io {
                path: PathBuf::from(&url),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!(
                        "environment variable {} not set",
                        preset.api_key_env.as_deref().unwrap_or("(none)")
                    ),
                ),
            })?;

        // Blocking so the CLI's synchronous dispatch can call it directly.
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| CatalogError::Io {
                path: PathBuf::from(&url),
                source: std::io::Error::new(std::io::ErrorKind::Other, e),
            })?;

        let resp = client
            .get(&url)
            .header("Authorization", format!("Bearer {key}"))
            .send()
            .map_err(|e| CatalogError::Io {
                path: PathBuf::from(&url),
                source: std::io::Error::new(std::io::ErrorKind::Other, e),
            })?;

        let body: serde_json::Value = resp.json().map_err(|e| CatalogError::Io {
            path: PathBuf::from(&url),
            source: std::io::Error::new(std::io::ErrorKind::Other, e),
        })?;

        let data = body.get("data").and_then(|v| v.as_array()).ok_or_else(|| {
            CatalogError::Io {
                path: PathBuf::from(&url),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "missing or non-array 'data' field",
                ),
            }
        })?;

        let mut models = Vec::with_capacity(data.len());
        for entry in data {
            let id = entry
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }

            let is_text = entry
                .get("type")
                .and_then(|v| v.as_str())
                .map_or(true, |t| t == "text");

            if !is_text {
                continue;
            }

            let offline = entry.get("offline").and_then(|v| v.as_bool()).unwrap_or(false);

            // Venice nests extra facts under `model_spec`.
            let spec = entry.get("model_spec");

            let context_tokens = spec
                .and_then(|s| s.get("availableContextTokens"))
                .and_then(|v| v.as_u64())
                .or_else(|| entry.get("context_length").and_then(|v| v.as_u64()));

            let max_completion_tokens = spec
                .and_then(|s| s.get("maxCompletionTokens"))
                .and_then(|v| v.as_u64())
                .or_else(|| {
                    entry
                        .get("top_provider")
                        .and_then(|tp| tp.get("max_completion_tokens"))
                        .and_then(|v| v.as_u64())
                });

            let caps = spec.and_then(|s| s.get("capabilities"));

            let supports_function_calling = caps
                .and_then(|c| c.get("supportsFunctionCalling"))
                .and_then(|v| v.as_bool())
                .or_else(|| {
                    // OpenRouter: `supported_parameters` contains "tools".
                    entry
                        .get("supported_parameters")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().any(|p| p.as_str() == Some("tools")))
                });

            let supports_reasoning = caps
                .and_then(|c| c.get("supportsReasoning"))
                .and_then(|v| v.as_bool())
                .or_else(|| {
                    entry
                        .get("supported_parameters")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().any(|p| p.as_str() == Some("reasoning")))
                });

            models.push(RemoteModel {
                id,
                context_tokens,
                max_completion_tokens,
                supports_function_calling,
                supports_reasoning,
                offline,
            });
        }

        Ok(models)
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

    // ── integration-level tests ──

    #[test]
    fn atomic_write_and_reread() {
        use crate::catalog::source::CatalogSource;
        let dir = std::env::temp_dir().join(format!(
            "dirge-catalog-overlay-{}-{:?}",
            std::process::id(),
            std::thread::current().id(),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("catalog.json");

        let doc = CatalogDoc {
            schema_version: 1,
            providers: [(
                "test".into(),
                crate::catalog::model::ProviderPreset {
                    provider_type: Some("openai".into()),
                    default_model: Some("m".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        };

        let src = FileSource::new(&path);
        src.write_overlay(&doc).unwrap();

        let loaded = src.load().unwrap().unwrap();
        assert_eq!(loaded.providers.len(), 1);
        assert_eq!(loaded.providers["test"].default_model.as_deref(), Some("m"));

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn parse_venice_fixture_json() {
        let json = include_str!("../../tests/fixtures/catalog/venice-models.json");
        let parsed: serde_json::Value =
            serde_json::from_str(json).expect("venice fixture parses");
        let data = parsed["data"].as_array().expect("data is array");
        assert_eq!(data.len(), 5);
        let first = &data[0];
        assert_eq!(first["id"].as_str().unwrap(), "kimi-k3-1-pro");
        assert_eq!(first["type"].as_str().unwrap(), "text");
        assert_eq!(first["offline"].as_bool().unwrap(), false);
        let spec = &first["model_spec"];
        assert_eq!(spec["availableContextTokens"].as_u64().unwrap(), 1_000_000);
        assert_eq!(spec["maxCompletionTokens"].as_u64().unwrap(), 131072);
        assert!(spec["capabilities"]["supportsFunctionCalling"].as_bool().unwrap());
    }
}
