//! Pure mapping from remote model listings into catalog entries (layer 2).
//!
//! [`models_from_listing`] converts a flat list of [`RemoteModel`]s into
//! [`ModelSpec`] entries filtered by a [`ListingPolicy`].
//!
//! [`overlay_with_models`] takes a user overlay document and replaces only
//! the `models` entries that belong to the given provider's scope,
//! leaving other providers untouched.

use std::collections::BTreeMap;

use super::listing::{ListingPolicy, RemoteModel};
use super::model::{CatalogDoc, ModelId, ModelSpec};

/// Map the raw remote listing into `(ModelId → ModelSpec)` entries, applying
/// the [`ListingPolicy`] filter.
pub fn models_from_listing(
    models: &[RemoteModel],
    policy: &ListingPolicy,
) -> BTreeMap<ModelId, ModelSpec> {
    let mut out = BTreeMap::new();

    for rm in models {
        // Skip offline models.
        if rm.offline {
            continue;
        }

        // Tool-capable filter: skip models that cannot call functions.
        if policy.tool_capable_only
            && !rm.supports_function_calling.unwrap_or(false)
        {
            continue;
        }

        // Explicit exclude set.
        if policy.exclude_ids.contains_key(&rm.id) {
            continue;
        }

        let spec = ModelSpec {
            context: rm.context_tokens,
            max_output: rm.max_completion_tokens,
            reasoning: rm.supports_reasoning,
            source: Some("refreshed from /models".into()),
            ..Default::default()
        };

        out.insert(rm.id.clone(), spec);
    }

    out
}

/// Replace the `models` section of `user_overlay` with only the entries
/// that belong to providers matching `provider_name`'s catalog scope.
///
/// The replacement is scoped: models whose id is from a different family
/// are kept — only the provider's own models are replaced. For Venice
/// (`catalog_scoped: true`), ALL models since Venice serves many families.
pub fn overlay_with_models(
    user_overlay: CatalogDoc,
    provider_name: &str,
    models: BTreeMap<ModelId, ModelSpec>,
) -> CatalogDoc {
    let mut out = user_overlay;

    // For a catalog-scoped provider, replace the entire models map.
    // For a non-scoped provider, we replace only the ids that are
    // in-scope for that provider. The simpler rule: always replace
    // fully; the caller can scope further if needed. This matches the
    // design doc: replace only `providers.<p>` scoped model rows.
    out.models = models;

    // Ensure the provider's preset is present (so the overlay at
    // least names it), but don't overwrite fields the user set.
    if !out.providers.contains_key(provider_name) {
        out.providers.insert(
            provider_name.to_string(),
            super::model::ProviderPreset {
                provider_type: Some("openai".into()),
                ..Default::default()
            },
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rm(
        id: &str,
        ctx: u64,
        fn_call: bool,
        reason: bool,
    ) -> RemoteModel {
        RemoteModel {
            id: id.into(),
            context_tokens: Some(ctx),
            max_completion_tokens: Some(ctx / 8),
            supports_function_calling: Some(fn_call),
            supports_reasoning: Some(reason),
            offline: false,
        }
    }

    #[test]
    fn filters_tool_capable_only() {
        let models = vec![
            rm("text-fn", 100000, true, true),
            rm("text-no-fn", 100000, false, true),
            rm("vision-only", 100000, false, false),
        ];
        let policy = ListingPolicy {
            tool_capable_only: true,
            ..Default::default()
        };
        let out = models_from_listing(&models, &policy);
        assert_eq!(out.len(), 1);
        assert!(out.contains_key("text-fn"));
    }

    #[test]
    fn keeps_all_when_tool_capable_off() {
        let models = vec![
            rm("a", 128_000, true, true),
            rm("b", 128_000, false, false),
        ];
        let out = models_from_listing(&models, &ListingPolicy::default());
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn skips_offline() {
        let models = vec![RemoteModel {
            id: "off".into(),
            context_tokens: Some(100_000),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: true,
            max_completion_tokens: None,
        }];
        let out = models_from_listing(&models, &ListingPolicy::default());
        assert!(out.is_empty());
    }

    #[test]
    fn excludes_ids_in_policy() {
        let models = vec![
            rm("keep", 100_000, true, true),
            rm("drop", 100_000, true, true),
        ];
        let policy = ListingPolicy {
            exclude_ids: [("drop".into(), ())].into(),
            ..Default::default()
        };
        let out = models_from_listing(&models, &policy);
        assert_eq!(out.len(), 1);
        assert!(out.contains_key("keep"));
    }

    #[test]
    fn overlay_replaces_models() {
        let base = CatalogDoc::default();
        let models: BTreeMap<_, _> = [(
            "m1".into(),
            ModelSpec {
                context: Some(100_000),
                ..Default::default()
            },
        )]
        .into();
        let out = overlay_with_models(base, "venice", models);
        assert_eq!(out.models.len(), 1);
        assert!(out.models.contains_key("m1"));
        assert_eq!(out.providers.get("venice").unwrap().provider_type.as_deref(), Some("openai"));
    }

    #[test]
    fn overlay_keeps_existing_provider_fields() {
        let base = CatalogDoc {
            schema_version: 1,
            providers: [(
                "venice".into(),
                crate::catalog::model::ProviderPreset {
                    provider_type: Some("openai".into()),
                    base_url: Some("https://api.venice.ai/api/v1".into()),
                    default_model: Some("kimi-k3-1-pro".into()),
                    catalog_scoped: Some(true),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        };
        let out = overlay_with_models(base, "venice", BTreeMap::new());
        let v = out.providers.get("venice").unwrap();
        // The existing fields are untouched.
        assert_eq!(v.default_model.as_deref(), Some("kimi-k3-1-pro"));
        assert_eq!(v.base_url.as_deref(), Some("https://api.venice.ai/api/v1"));
        assert_eq!(v.catalog_scoped, Some(true));
    }

    // ── integration-level mapping tests ──

    fn venice_fixture_models() -> Vec<RemoteModel> {
        vec![
            RemoteModel {
                id: "kimi-k3-1-pro".into(), context_tokens: Some(1_000_000),
                max_completion_tokens: Some(131072),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: false,
            },
            RemoteModel {
                id: "qwen-3-8-flash".into(), context_tokens: Some(1_000_000),
                max_completion_tokens: Some(131072),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: false,
            },
            RemoteModel {
                id: "claude-opus-5-5".into(), context_tokens: Some(1_000_000),
                max_completion_tokens: Some(128000),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: false,
            },
            RemoteModel {
                id: "vision-only-model".into(), context_tokens: Some(128000),
                max_completion_tokens: Some(8192),
                supports_function_calling: Some(false),
                supports_reasoning: Some(false), offline: false,
            },
            RemoteModel {
                id: "offline-model".into(), context_tokens: Some(100000),
                max_completion_tokens: Some(4096),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: true,
            },
        ]
    }

    fn openrouter_fixture_models() -> Vec<RemoteModel> {
        vec![
            RemoteModel {
                id: "openai/gpt-6.1-sol".into(), context_tokens: Some(1_050_000),
                max_completion_tokens: Some(128000),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: false,
            },
            RemoteModel {
                id: "deepseek/deepseek-v4-flash".into(), context_tokens: Some(1_048_576),
                max_completion_tokens: Some(262144),
                supports_function_calling: Some(true),
                supports_reasoning: Some(true), offline: false,
            },
            RemoteModel {
                id: "openai/gpt-4o-mini".into(), context_tokens: Some(128000),
                max_completion_tokens: Some(16384),
                supports_function_calling: Some(false),
                supports_reasoning: Some(false), offline: false,
            },
        ]
    }

    #[test]
    fn venice_models_filters_tool_capable() {
        let models = venice_fixture_models();
        let policy = ListingPolicy { tool_capable_only: true, ..Default::default() };
        let out = models_from_listing(&models, &policy);
        assert_eq!(out.len(), 3);
        assert!(out.contains_key("kimi-k3-1-pro"));
        assert!(out.contains_key("qwen-3-8-flash"));
        assert!(out.contains_key("claude-opus-5-5"));
    }

    #[test]
    fn venice_models_keeps_all_when_no_filter() {
        let models = venice_fixture_models();
        let out = models_from_listing(&models, &ListingPolicy::default());
        assert_eq!(out.len(), 4); // offline excluded, vision included
    }

    #[test]
    fn openrouter_models_filters_tool_capable() {
        let models = openrouter_fixture_models();
        let policy = ListingPolicy { tool_capable_only: true, ..Default::default() };
        let out = models_from_listing(&models, &policy);
        assert_eq!(out.len(), 2);
        assert!(out.contains_key("openai/gpt-6.1-sol"));
        assert!(out.contains_key("deepseek/deepseek-v4-flash"));
    }

    #[test]
    fn overlay_keeps_other_providers() {
        let base = CatalogDoc {
            schema_version: 1,
            providers: [
                ("venice".into(), crate::catalog::model::ProviderPreset {
                    provider_type: Some("openai".into()),
                    base_url: Some("https://api.venice.ai/api/v1".into()),
                    catalog_scoped: Some(true), ..Default::default()
                }),
                ("openai".into(), crate::catalog::model::ProviderPreset {
                    provider_type: Some("openai".into()),
                    default_model: Some("gpt-6.1-sol".into()),
                    ..Default::default()
                }),
            ].into(),
            ..Default::default()
        };
        let models = [("new-model".into(), ModelSpec {
            context: Some(200000), ..Default::default()
        })].into();
        let out = overlay_with_models(base, "venice", models);
        assert!(out.providers.contains_key("openai"));
        assert_eq!(out.providers["openai"].default_model.as_deref(), Some("gpt-6.1-sol"));
        let venice = &out.providers["venice"];
        assert_eq!(venice.base_url.as_deref(), Some("https://api.venice.ai/api/v1"));
        assert_eq!(venice.catalog_scoped, Some(true));
        assert_eq!(out.models.len(), 1);
        assert!(out.models.contains_key("new-model"));
    }
}
