//! Pure mapping from remote listings into catalog facts and user overlays.

use std::collections::BTreeMap;

use super::listing::{ListingPolicy, RemoteModel};
use super::model::{CatalogDoc, ModelId, ModelSpec, SCHEMA_VERSION};

/// Convert an already-normalized text listing into model facts. Offline and
/// excluded models are skipped; capability filtering fails closed by default.
pub fn models_from_listing(
    models: &[RemoteModel],
    policy: &ListingPolicy,
) -> BTreeMap<ModelId, ModelSpec> {
    models
        .iter()
        .filter(|model| {
            !model.offline
                && (!policy.tool_capable_only || model.supports_function_calling == Some(true))
                && !policy.exclude_ids.contains_key(&model.id)
        })
        .map(|model| {
            (
                model.id.clone(),
                ModelSpec {
                    context: model.context_tokens,
                    max_output: model.max_completion_tokens,
                    reasoning: model.supports_reasoning,
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// Replace only rows previously refreshed for `provider_name` in the USER
/// overlay. Provider-scoped provenance records ownership even for hosts such as
/// Venice that serve several model families. Unrelated presets, aliases, family
/// rules, manual model rows and other providers' refreshed rows are preserved.
///
/// Catalog model IDs are global: when two hosts report the same ID, the newest
/// refresh supplies that ID's facts, just like any other model-map overlay.
pub fn overlay_with_models(
    mut user_overlay: CatalogDoc,
    provider_name: &str,
    models: BTreeMap<ModelId, ModelSpec>,
) -> CatalogDoc {
    let source = format!("{provider_name} /models");
    user_overlay
        .models
        .retain(|_, spec| spec.source.as_deref() != Some(source.as_str()));
    user_overlay
        .models
        .extend(models.into_iter().map(|(id, mut spec)| {
            spec.source = Some(source.clone());
            (id, spec)
        }));
    user_overlay.schema_version = user_overlay.schema_version.max(SCHEMA_VERSION);
    user_overlay
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::model::{FamilyRule, ProviderPreset};

    fn remote(id: &str, tools: bool) -> RemoteModel {
        RemoteModel {
            id: id.into(),
            context_tokens: Some(100_000),
            max_completion_tokens: Some(12_500),
            supports_function_calling: Some(tools),
            supports_reasoning: Some(true),
            offline: false,
        }
    }

    #[test]
    fn filters_tool_capable_only_by_default() {
        let models = [remote("tools", true), remote("no-tools", false)];
        let out = models_from_listing(&models, &ListingPolicy::default());
        assert_eq!(out.len(), 1);
        assert_eq!(out["tools"].context, Some(100_000));
        assert_eq!(out["tools"].max_output, Some(12_500));
        assert_eq!(out["tools"].reasoning, Some(true));
    }

    #[test]
    fn can_opt_out_of_tool_filter() {
        let models = [remote("tools", true), remote("no-tools", false)];
        let policy = ListingPolicy {
            tool_capable_only: false,
            ..Default::default()
        };
        assert_eq!(models_from_listing(&models, &policy).len(), 2);
    }

    #[test]
    fn skips_offline_and_unknown_capabilities() {
        let mut offline = remote("offline", true);
        offline.offline = true;
        let mut unknown = remote("unknown", true);
        unknown.supports_function_calling = None;
        assert!(models_from_listing(&[offline, unknown], &ListingPolicy::default()).is_empty());
    }

    #[test]
    fn excludes_ids_in_policy() {
        let models = [remote("keep", true), remote("drop", true)];
        let policy = ListingPolicy {
            exclude_ids: [("drop".into(), ())].into(),
            ..Default::default()
        };
        let out = models_from_listing(&models, &policy);
        assert_eq!(out.len(), 1);
        assert!(out.contains_key("keep"));
    }

    fn facts(id: &str) -> BTreeMap<ModelId, ModelSpec> {
        [(
            id.into(),
            ModelSpec {
                context: Some(200_000),
                ..Default::default()
            },
        )]
        .into()
    }

    #[test]
    fn overlay_replaces_only_this_providers_refreshed_rows() {
        let base = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [
                (
                    "venice".into(),
                    ProviderPreset {
                        provider_type: Some("openai".into()),
                        base_url: Some("https://api.venice.ai/api/v1".into()),
                        default_model: Some("kimi-k3-1-pro".into()),
                        catalog_scoped: Some(true),
                        ..Default::default()
                    },
                ),
                (
                    "openai".into(),
                    ProviderPreset {
                        provider_type: Some("openai".into()),
                        default_model: Some("gpt-6.1-sol".into()),
                        ..Default::default()
                    },
                ),
            ]
            .into(),
            models: facts("manual-model"),
            aliases: [(
                "venice".into(),
                [("short".into(), "kimi-k3-1-pro".into())].into(),
            )]
            .into(),
            families: vec![FamilyRule {
                provider: "venice".into(),
                prefix: vec!["mine-".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let with_openai = overlay_with_models(base.clone(), "openai", facts("gpt-6.1-sol"));
        let old = overlay_with_models(with_openai, "venice", facts("stale-venice-model"));
        let refreshed = overlay_with_models(old, "venice", facts("new-venice-model"));
        assert_eq!(refreshed.providers, base.providers);
        assert_eq!(refreshed.aliases, base.aliases);
        assert_eq!(refreshed.families, base.families);
        assert_eq!(refreshed.models.len(), 3);
        assert_eq!(
            refreshed.models["manual-model"],
            base.models["manual-model"]
        );
        assert!(refreshed.models.contains_key("gpt-6.1-sol"));
        assert!(!refreshed.models.contains_key("stale-venice-model"));
        assert_eq!(
            refreshed.models["new-venice-model"].source.as_deref(),
            Some("venice /models")
        );
    }

    #[test]
    fn overlay_does_not_invent_or_overwrite_a_preset() {
        let out = overlay_with_models(CatalogDoc::default(), "venice", facts("new"));
        assert_eq!(out.schema_version, SCHEMA_VERSION);
        assert!(out.providers.is_empty());
        assert_eq!(out.models.len(), 1);
    }

    #[test]
    fn empty_refresh_keeps_other_providers_rows() {
        let base = overlay_with_models(CatalogDoc::default(), "openrouter", facts("vendor/model"));
        let base = overlay_with_models(base, "venice", facts("venice-model"));
        let out = overlay_with_models(base, "venice", BTreeMap::new());
        assert_eq!(out.models.len(), 1);
        assert!(out.models.contains_key("vendor/model"));
    }
}
