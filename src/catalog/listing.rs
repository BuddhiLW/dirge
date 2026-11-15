//! The [`ModelListing`] port and its domain types. IO is confined to adapters;
//! listing URL resolution and policy are pure.

use std::collections::BTreeMap;

use super::model::{ModelId, ProviderPreset};
use super::source::CatalogError;

/// One text model reported by an OpenAI-style listing, normalized with the
/// capability/context extensions that Venice and OpenRouter provide.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteModel {
    pub id: ModelId,
    pub context_tokens: Option<u64>,
    pub max_completion_tokens: Option<u64>,
    pub supports_function_calling: Option<bool>,
    pub supports_reasoning: Option<bool>,
    pub offline: bool,
}

/// Policy that controls how remote text models become catalog entries.
#[derive(Debug, Clone)]
pub struct ListingPolicy {
    /// Keep only text models explicitly known to support function calling.
    pub tool_capable_only: bool,
    /// Skip models whose id appears in this set.
    pub exclude_ids: BTreeMap<ModelId, ()>,
}

impl Default for ListingPolicy {
    fn default() -> Self {
        Self {
            tool_capable_only: true,
            exclude_ids: BTreeMap::new(),
        }
    }
}

/// Resolve an explicit listing endpoint: an absolute HTTPS URL, or a path
/// relative to the preset's base URL. Never infer a different provider's host.
pub fn listing_url(preset: &ProviderPreset) -> Option<String> {
    let endpoint = preset.models_endpoint.as_deref()?.trim();
    if endpoint.is_empty() {
        return None;
    }
    if let Ok(url) = reqwest::Url::parse(endpoint) {
        return (url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.to_string());
    }
    if endpoint.starts_with("//") || endpoint.contains("://") {
        return None;
    }
    let base = reqwest::Url::parse(preset.base_url.as_deref()?).ok()?;
    if !matches!(base.scheme(), "https" | "http") || !base.has_host() {
        return None;
    }
    let url = reqwest::Url::parse(&format!(
        "{}/{}",
        base.as_str().trim_end_matches('/'),
        endpoint.trim_start_matches('/')
    ))
    .ok()?;
    Some(url.to_string())
}

/// Something that can list a provider's available models.
pub trait ModelListing {
    fn list(&self, preset: &ProviderPreset) -> Result<Vec<RemoteModel>, CatalogError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_policy_defaults_to_tool_capable() {
        let policy = ListingPolicy::default();
        assert!(policy.tool_capable_only);
        assert!(policy.exclude_ids.is_empty());
    }

    #[test]
    fn listing_url_accepts_absolute_https_without_a_base() {
        for endpoint in [
            "https://api.openai.com/v1/models",
            "https://openrouter.ai/api/v1/models",
        ] {
            let preset = ProviderPreset {
                models_endpoint: Some(endpoint.into()),
                ..Default::default()
            };
            assert_eq!(listing_url(&preset).as_deref(), Some(endpoint));
        }
    }

    #[test]
    fn listing_url_appends_relative_endpoint_to_base_path() {
        for base in [
            "https://api.venice.ai/api/v1",
            "https://api.venice.ai/api/v1/",
        ] {
            for endpoint in ["/models", "models"] {
                let preset = ProviderPreset {
                    base_url: Some(base.into()),
                    models_endpoint: Some(endpoint.into()),
                    ..Default::default()
                };
                assert_eq!(
                    listing_url(&preset).as_deref(),
                    Some("https://api.venice.ai/api/v1/models")
                );
            }
        }
    }

    #[test]
    fn listing_url_refuses_unresolved_or_insecure_absolute_endpoints() {
        for endpoint in [
            None,
            Some(""),
            Some("/models"),
            Some("http://other.example/models"),
            Some("//other.example/models"),
        ] {
            let preset = ProviderPreset {
                models_endpoint: endpoint.map(str::to_string),
                ..Default::default()
            };
            assert_eq!(listing_url(&preset), None);
        }
    }

    #[test]
    fn embedded_refresh_endpoints_resolve_without_changing_client_bases() {
        let doc = super::super::adapters::EmbeddedSource;
        let doc = super::super::CatalogSource::load(&doc).unwrap().unwrap();
        for name in ["openai", "openrouter"] {
            let preset = &doc.providers[name];
            assert!(preset.base_url.is_none());
            assert!(listing_url(preset).unwrap().ends_with("/models"));
        }
        assert_eq!(
            doc.providers["venice"].models_endpoint.as_deref(),
            Some("/models")
        );
    }
}
