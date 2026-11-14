//! Composition root (layer 5): which sources, in which order, and the
//! process-wide catalog.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use super::adapters::{EmbeddedSource, FileSource};
use super::model::CatalogDoc;
use super::query::{Catalog, overlay};
use super::source::CatalogSource;

/// Env var naming an extra overlay file, applied last.
pub const CATALOG_ENV: &str = "DIRGE_CATALOG";

/// File name of the user overlay inside the dirge config dir.
pub const USER_CATALOG_FILE: &str = "catalog.json";

/// Merge `sources` in order; each later document overlays the earlier ones.
/// An absent source is skipped silently, a failing one with a warning: a bad
/// overlay never stops startup.
pub fn load_layered(sources: &[&dyn CatalogSource]) -> Catalog {
    let mut doc: Option<CatalogDoc> = None;
    for source in sources {
        match source.load() {
            Ok(Some(top)) => {
                doc = Some(match doc {
                    Some(base) => overlay(base, top),
                    None => top,
                });
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    source = %source.describe(),
                    error = %err,
                    "skipping malformed model catalog"
                );
            }
        }
    }
    Catalog::new(doc.unwrap_or_default())
}

/// Path of the user overlay: `<dirge config dir>/catalog.json`.
pub fn user_catalog_path() -> PathBuf {
    crate::session::storage::config_path().join(USER_CATALOG_FILE)
}

/// Embedded built-in, then the user overlay, then `$DIRGE_CATALOG`.
pub fn default_sources() -> Vec<Box<dyn CatalogSource + Send + Sync>> {
    let mut sources: Vec<Box<dyn CatalogSource + Send + Sync>> = vec![
        Box::new(EmbeddedSource),
        Box::new(FileSource::new(user_catalog_path())),
    ];
    if let Some(path) = std::env::var_os(CATALOG_ENV).filter(|p| !p.is_empty()) {
        sources.push(Box::new(FileSource::new(path)));
    }
    sources
}

/// Load the catalog from [`default_sources`].
pub fn load_default() -> Catalog {
    let sources = default_sources();
    let refs: Vec<&dyn CatalogSource> = sources
        .iter()
        .map(|s| s.as_ref() as &dyn CatalogSource)
        .collect();
    load_layered(&refs)
}

static CURRENT: OnceLock<Arc<Catalog>> = OnceLock::new();

/// The process-wide catalog, loaded on first use.
pub fn current() -> Arc<Catalog> {
    current_ref().clone()
}

/// The process-wide catalog as a `'static` borrow, for call sites that hand
/// out `&'static str` (e.g. `default_model_for`). Loaded once, never replaced.
pub fn current_static() -> &'static Catalog {
    current_ref().as_ref()
}

fn current_ref() -> &'static Arc<Catalog> {
    CURRENT.get_or_init(|| Arc::new(load_default()))
}

/// Build a catalog from one JSON document (tests only).
#[cfg(test)]
pub fn catalog_from_json(json: &str) -> Result<Catalog, super::source::CatalogError> {
    super::adapters::parse_doc(json, "test").map(Catalog::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(tag: &str, contents: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "dirge-catalog-{tag}-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn embedded_only() {
        let c = load_layered(&[&EmbeddedSource]);
        assert_eq!(c.default_model("openai"), Some("gpt-6.1-sol"));
    }

    #[test]
    fn malformed_overlay_is_skipped() {
        let bad = temp_file("bad", "{ this is not json");
        let good = temp_file(
            "good",
            r#"{"schema_version":1,"providers":{"openai":{"default_model":"gpt-6-sol"}}}"#,
        );
        let c = load_layered(&[
            &EmbeddedSource,
            &FileSource::new(&bad),
            &FileSource::new(&good),
        ]);
        let _ = std::fs::remove_file(&bad);
        let _ = std::fs::remove_file(&good);
        assert_eq!(c.default_model("openai"), Some("gpt-6-sol"));
        assert_eq!(c.default_model("anthropic"), Some("claude-opus-5-5"));
        assert!(c.is_catalog_scoped("venice"));
    }

    #[test]
    fn missing_overlay_is_ignored() {
        let missing = FileSource::new("/nonexistent/dirge/catalog.json");
        let c = load_layered(&[&EmbeddedSource, &missing]);
        assert!(c.preset("venice").is_some());
    }

    #[test]
    fn no_sources_gives_empty_catalog() {
        let c = load_layered(&[]);
        assert!(c.preset("openai").is_none());
        assert_eq!(c.family_of("gpt-6"), None);
    }

    #[test]
    fn catalog_from_json_builds() {
        let c = catalog_from_json(
            r#"{"schema_version":1,"providers":{"x":{"provider_type":"openai","aliases":["y"],"default_model":"m"}}}"#,
        )
        .unwrap();
        assert_eq!(c.default_model("Y"), Some("m"));
    }

    #[test]
    fn current_is_shared() {
        let a = current();
        let b = current();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(a.preset("openai").is_some());
    }

    #[test]
    fn user_path_ends_with_catalog_json() {
        assert!(user_catalog_path().ends_with("catalog.json"));
    }
}
