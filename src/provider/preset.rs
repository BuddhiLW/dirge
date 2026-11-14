//! Catalog preset data applied to provider behavior and configuration.

use std::collections::HashMap;

use crate::catalog::Catalog;
use crate::config::{Config, ProviderAuth, ProviderEntry};

use super::resolve::{
    ProviderInfo, builtin_kind, is_openai_responses_type, validate_custom_provider,
};

pub(super) fn is_catalog_scoped(providers: &HashMap<String, ProviderEntry>, active: &str) -> bool {
    is_catalog_scoped_in(crate::catalog::current_static(), providers, active)
}

/// Pure routing decision: catalog hosts retain cross-family model ids.
fn is_catalog_scoped_in(
    catalog: &Catalog,
    providers: &HashMap<String, ProviderEntry>,
    active: &str,
) -> bool {
    catalog.is_catalog_scoped(active)
        || providers
            .get(active)
            .or_else(|| providers.get(&active.to_ascii_lowercase()))
            .is_some_and(|entry| {
                catalog.is_catalog_scoped(&Config::provider_type_of(active, entry))
            })
}

pub(super) fn preset_provider_info(name: &str) -> Option<ProviderInfo> {
    preset_provider_info_in(crate::catalog::current_static(), name)
}

/// Pure translation of catalog data into an implemented wire behavior.
fn preset_provider_info_in(catalog: &Catalog, name: &str) -> Option<ProviderInfo> {
    if builtin_kind(name).is_some() {
        return None;
    }
    let preset = catalog.preset(name)?;
    let provider_type = preset.provider_type.as_deref()?;
    let kind = builtin_kind(provider_type)?;
    let auth = preset
        .auth
        .as_ref()
        .map(|auth| serde_json::from_value::<ProviderAuth>(serde_json::Value::String(auth.clone())))
        .transpose()
        .ok()?;
    if let Some(url) = preset.base_url.as_deref() {
        validate_custom_provider(name, url, false, false).ok()?;
    }
    Some(ProviderInfo {
        kind,
        base_url: preset.base_url.clone(),
        api_key_env: preset.api_key_env.clone(),
        auth,
        api_key_literal: None,
        openai_responses: is_openai_responses_type(provider_type),
    })
}

pub(super) fn fill_from_preset(provider_type: &str, info: &mut ProviderInfo) {
    fill_from_preset_in(crate::catalog::current_static(), provider_type, info);
}

/// Explicit config fields win; only endpoint and key-env holes inherit data.
fn fill_from_preset_in(catalog: &Catalog, provider_type: &str, info: &mut ProviderInfo) {
    if let Some(preset) = catalog.preset(provider_type) {
        if info.base_url.is_none() {
            info.base_url = preset.base_url.clone();
        }
        if info.api_key_env.is_none() {
            info.api_key_env = preset.api_key_env.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CatalogDoc, ProviderPreset};
    use crate::provider::resolve::{
        ModelSwitch, ProviderKind, default_model_for, model_family, parse_provider,
        resolve_api_key_from, resolve_model_switch, resolve_provider_info,
    };

    const VENICE_URL: &str = "https://api.venice.ai/api/v1";

    fn catalog_with(preset: ProviderPreset) -> Catalog {
        Catalog::new(CatalogDoc {
            schema_version: 1,
            providers: [("gateway".into(), preset)].into(),
            ..Default::default()
        })
    }

    #[test]
    fn venice_resolves_endpoint_key_and_default() {
        for name in ["venice", "VENICE", "venice-ai"] {
            let info = resolve_provider_info(name, &HashMap::new()).unwrap();
            assert_eq!(info.kind, ProviderKind::OpenAI);
            assert_eq!(parse_provider(name), Some(ProviderKind::OpenAI));
            assert_eq!(info.base_url.as_deref(), Some(VENICE_URL));
            assert_eq!(info.api_key_env.as_deref(), Some("VENICE_API_KEY"));
            assert_eq!(default_model_for(name), "kimi-k3-1-pro");
            assert_eq!(info.auth, None);
            assert!(info.api_key_literal.is_none());
            assert!(!info.openai_responses);
        }
    }

    #[test]
    fn venice_model_only_config_keeps_preset_endpoint() {
        let providers: HashMap<String, ProviderEntry> =
            serde_json::from_value(serde_json::json!({"venice": {"model": "x"}})).unwrap();
        let info = resolve_provider_info("VENICE", &providers).unwrap();
        assert_eq!(info.kind, ProviderKind::OpenAI);
        assert_eq!(info.base_url.as_deref(), Some(VENICE_URL));
        assert_eq!(info.api_key_env.as_deref(), Some("VENICE_API_KEY"));
    }

    #[test]
    fn venice_config_fields_override_preset() {
        let providers: HashMap<String, ProviderEntry> = serde_json::from_value(serde_json::json!({
            "venice": {
                "base_url": "https://proxy.example/v1", "api_key_env": "PROXY_KEY",
                "api_key": "literal-key", "auth": "api-key"
            }
        }))
        .unwrap();
        let info = resolve_provider_info("venice", &providers).unwrap();
        assert_eq!(info.base_url.as_deref(), Some("https://proxy.example/v1"));
        assert_eq!(info.api_key_env.as_deref(), Some("PROXY_KEY"));
        assert_eq!(info.api_key_literal.as_deref(), Some("literal-key"));
        assert_eq!(info.auth, Some(ProviderAuth::ApiKey));
    }

    #[test]
    fn config_alias_inherits_venice_preset_by_provider_type() {
        let providers = HashMap::from([(
            "work".into(),
            ProviderEntry {
                provider_type: Some("venice-ai".into()),
                ..Default::default()
            },
        )]);
        let info = resolve_provider_info("work", &providers).unwrap();
        assert_eq!(info.kind, ProviderKind::OpenAI);
        assert_eq!(info.base_url.as_deref(), Some(VENICE_URL));
        assert_eq!(info.api_key_env.as_deref(), Some("VENICE_API_KEY"));
        assert!(is_catalog_scoped(&providers, "work"));
    }

    #[test]
    fn catalog_scoping_distinguishes_venice_from_openai() {
        assert!(is_catalog_scoped(&HashMap::new(), "venice"));
        assert!(!is_catalog_scoped(&HashMap::new(), "openai"));
    }

    #[test]
    fn catalog_scoping_uses_injected_catalog_and_config_type() {
        let catalog = catalog_with(ProviderPreset {
            aliases: Some(vec!["shared".into()]),
            catalog_scoped: Some(true),
            ..Default::default()
        });
        let providers = HashMap::from([(
            "work".into(),
            ProviderEntry {
                provider_type: Some("shared".into()),
                ..Default::default()
            },
        )]);
        assert!(is_catalog_scoped_in(&catalog, &providers, "GATEWAY"));
        assert!(is_catalog_scoped_in(&catalog, &providers, "WORK"));
        assert!(!is_catalog_scoped_in(&catalog, &providers, "unknown"));
        assert!(!is_catalog_scoped_in(
            &Catalog::default(),
            &providers,
            "work"
        ));
    }

    #[test]
    fn resolve_model_switch_keeps_cross_family_ids_on_venice() {
        let providers = HashMap::from([("anthropic".into(), ProviderEntry::default())]);
        assert_eq!(
            resolve_model_switch(&providers, "venice", "claude-opus-5-5"),
            ModelSwitch::Keep
        );
    }

    #[test]
    fn resolve_model_switch_exact_pin_still_beats_catalog_scope() {
        let providers = HashMap::from([(
            "anthropic".into(),
            ProviderEntry {
                model: Some("claude-opus-5-5".into()),
                ..Default::default()
            },
        )]);
        assert_eq!(
            resolve_model_switch(&providers, "venice", "claude-opus-5-5"),
            ModelSwitch::Switch("anthropic".into())
        );
    }

    #[test]
    fn model_family_preserves_kimi_o_series_and_open_weight_exclusion() {
        assert_eq!(model_family("k3.1-pro"), Some(ProviderKind::Kimi));
        assert_eq!(model_family("o4-mini"), Some(ProviderKind::OpenAI));
        assert_eq!(model_family("gpt-oss-120b"), None);
    }

    #[test]
    fn catalog_defaults_match_current_openai_and_gemini() {
        assert_eq!(default_model_for("openai"), "gpt-6.1-sol");
        assert_eq!(default_model_for("gemini"), "gemini-4-argon");
    }

    #[test]
    fn preset_translation_does_not_replace_builtin_resolution() {
        let catalog = catalog_with(ProviderPreset::default());
        assert!(preset_provider_info_in(&catalog, "openai").is_none());
        assert!(preset_provider_info_in(&catalog, "missing").is_none());
        assert!(preset_provider_info_in(&catalog, "gateway").is_none());
        assert!(preset_provider_info("openai").is_none());
        assert!(
            resolve_provider_info("openai", &HashMap::new())
                .unwrap()
                .base_url
                .is_none()
        );
    }

    #[test]
    fn preset_provider_type_must_be_a_builtin_behavior() {
        for provider_type in ["unknown", "gateway", "venice"] {
            let catalog = catalog_with(ProviderPreset {
                provider_type: Some(provider_type.into()),
                ..Default::default()
            });
            assert!(preset_provider_info_in(&catalog, "gateway").is_none());
        }
    }

    #[test]
    fn preset_auth_deserializes_chatgpt_alias_and_rejects_invalid_auth() {
        let info = preset_provider_info("openai-codex").unwrap();
        assert_eq!(info.kind, ProviderKind::OpenAI);
        assert_eq!(info.auth, Some(ProviderAuth::ChatGpt));
        let catalog = catalog_with(ProviderPreset {
            provider_type: Some("openai".into()),
            auth: Some("unsupported-auth".into()),
            ..Default::default()
        });
        assert!(preset_provider_info_in(&catalog, "gateway").is_none());
    }

    #[test]
    fn preset_openai_responses_dialect_is_preserved() {
        for provider_type in ["openai-responses", "openai_responses"] {
            let catalog = catalog_with(ProviderPreset {
                provider_type: Some(provider_type.into()),
                ..Default::default()
            });
            let info = preset_provider_info_in(&catalog, "gateway").unwrap();
            assert_eq!(info.kind, ProviderKind::OpenAI);
            assert!(info.openai_responses);
        }
    }

    #[test]
    fn preset_endpoint_requires_https() {
        for url in ["http://localhost:1234/v1", "ftp://example/v1", ""] {
            let catalog = catalog_with(ProviderPreset {
                provider_type: Some("openai".into()),
                base_url: Some(url.into()),
                ..Default::default()
            });
            assert!(preset_provider_info_in(&catalog, "gateway").is_none());
        }
    }

    #[test]
    fn fill_from_preset_only_fills_endpoint_and_key_env_holes() {
        let mut info = preset_provider_info("venice").unwrap();
        info.base_url = None;
        info.api_key_env = None;
        let catalog = catalog_with(ProviderPreset {
            base_url: Some("https://gateway.example/v1".into()),
            api_key_env: Some("GATEWAY_KEY".into()),
            auth: Some("chatgpt".into()),
            ..Default::default()
        });
        fill_from_preset_in(&catalog, "gateway", &mut info);
        assert_eq!(info.base_url.as_deref(), Some("https://gateway.example/v1"));
        assert_eq!(info.api_key_env.as_deref(), Some("GATEWAY_KEY"));
        assert_eq!(info.auth, None);
        fill_from_preset_in(crate::catalog::current_static(), "venice", &mut info);
        assert_eq!(info.base_url.as_deref(), Some("https://gateway.example/v1"));
        assert_eq!(info.api_key_env.as_deref(), Some("GATEWAY_KEY"));
    }

    #[test]
    fn venice_api_key_resolution_reads_only_venice_env() {
        let info = resolve_provider_info("venice", &HashMap::new()).unwrap();
        let key = resolve_api_key_from(info.kind, info.api_key_env.as_deref(), None, |name| {
            assert_eq!(name, "VENICE_API_KEY", "must not read OPENAI_API_KEY");
            Some("venice-test-key".into())
        })
        .unwrap();
        assert_eq!(key, "venice-test-key");
    }

    #[test]
    fn venice_missing_key_never_falls_back_to_openai_key() {
        let info = resolve_provider_info("venice", &HashMap::new()).unwrap();
        let err = resolve_api_key_from(info.kind, info.api_key_env.as_deref(), None, |name| {
            (name == "OPENAI_API_KEY").then(|| "must-not-leak".into())
        })
        .unwrap_err();
        assert!(err.to_string().contains("VENICE_API_KEY"));
        assert!(!err.to_string().contains("must-not-leak"));
    }
}
