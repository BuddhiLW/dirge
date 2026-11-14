//! Domain value types of the model catalog (layer 1, pure).
//!
//! These types are the ubiquitous language of the catalog: a
//! [`ProviderPreset`] maps a provider NAME to a wire behavior
//! (`provider_type`) plus data, a [`FamilyRule`] says which provider owns a
//! model id, a [`ModelSpec`] holds per-model facts. Every field except
//! `schema_version` is optional so an overlay document can set only what it
//! changes; unknown fields are ignored for forward compatibility.
//!
//! No IO lives here: parsing a document from text is the adapters' job.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A model identifier as a provider names it (`gpt-6.1-sol`, `kimi-k3.1-pro`,
/// `openai/gpt-6.1-sol` on OpenRouter).
pub type ModelId = String;

/// A provider name as the user writes it (`venice`, `openai-codex`) — the key
/// of [`CatalogDoc::providers`], or one of a preset's aliases.
pub type ProviderName = String;

/// Schema version this build of dirge understands.
pub const SCHEMA_VERSION: u32 = 1;

/// One catalog document: the embedded built-in, or a user overlay.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogDoc {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// Model used when no preset or config names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_default_model: Option<ModelId>,
    #[serde(default)]
    pub providers: BTreeMap<ProviderName, ProviderPreset>,
    /// Ordered: the first matching rule wins.
    #[serde(default)]
    pub families: Vec<FamilyRule>,
    /// Per-provider model aliases: provider -> {from: to}.
    #[serde(default)]
    pub aliases: BTreeMap<ProviderName, BTreeMap<ModelId, ModelId>>,
    #[serde(default)]
    pub models: BTreeMap<ModelId, ModelSpec>,
}

/// A named provider: one of the behaviors dirge implements plus data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPreset {
    /// The wire dialect / auth behavior (`openai`, `anthropic`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_type: Option<String>,
    /// Alternative names accepted for this preset (case-insensitive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<ProviderName>>,
    /// Auth flow override (e.g. `chatgpt` for the Codex OAuth route).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<ModelId>,
    /// Path (relative to `base_url`) of the OpenAI-style model listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models_endpoint: Option<String>,
    /// When true, `/model <id>` keeps this provider's client: the host serves
    /// ids of many families.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_scoped: Option<bool>,
}

/// Which provider family a model id belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyRule {
    pub provider: ProviderName,
    /// Ids matched verbatim.
    #[serde(default)]
    pub exact: Vec<ModelId>,
    /// Id prefixes that select this family.
    #[serde(default)]
    pub prefix: Vec<String>,
    /// Id prefixes that veto a `prefix` match (e.g. `gpt-oss-`).
    #[serde(default)]
    pub exclude_prefix: Vec<String>,
}

/// Per-model facts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// Context window in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// Default / maximum output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// Sampling is fixed server-side: omit temperature / top_p.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_sampling: Option<bool>,
    /// Accepted `reasoning_effort` values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<Vec<String>>,
    /// Provenance note (where the facts were read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl ProviderPreset {
    /// Field-level merge: every field `top` sets replaces ours.
    pub fn merged_with(self, top: ProviderPreset) -> ProviderPreset {
        ProviderPreset {
            provider_type: top.provider_type.or(self.provider_type),
            aliases: top.aliases.or(self.aliases),
            auth: top.auth.or(self.auth),
            base_url: top.base_url.or(self.base_url),
            api_key_env: top.api_key_env.or(self.api_key_env),
            default_model: top.default_model.or(self.default_model),
            models_endpoint: top.models_endpoint.or(self.models_endpoint),
            catalog_scoped: top.catalog_scoped.or(self.catalog_scoped),
        }
    }
}

impl ModelSpec {
    /// Field-level merge: every field `top` sets replaces ours.
    pub fn merged_with(self, top: ModelSpec) -> ModelSpec {
        ModelSpec {
            context: top.context.or(self.context),
            max_output: top.max_output.or(self.max_output),
            reasoning: top.reasoning.or(self.reasoning),
            fixed_sampling: top.fixed_sampling.or(self.fixed_sampling),
            reasoning_effort: top.reasoning_effort.or(self.reasoning_effort),
            source: top.source.or(self.source),
        }
    }
}

impl FamilyRule {
    /// Does this rule claim `id`? `id` must already be normalized (lowercase,
    /// vendor prefix stripped).
    pub fn matches(&self, id: &str) -> bool {
        if self.exact.iter().any(|e| e.eq_ignore_ascii_case(id)) {
            return true;
        }
        let has = |p: &String| id.starts_with(p.to_ascii_lowercase().as_str());
        self.prefix.iter().any(has) && !self.exclude_prefix.iter().any(has)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_merge_keeps_unset_fields() {
        let base = ProviderPreset {
            provider_type: Some("openai".into()),
            base_url: Some("https://a".into()),
            ..Default::default()
        };
        let top = ProviderPreset {
            base_url: Some("https://b".into()),
            ..Default::default()
        };
        let m = base.merged_with(top);
        assert_eq!(m.provider_type.as_deref(), Some("openai"));
        assert_eq!(m.base_url.as_deref(), Some("https://b"));
    }

    #[test]
    fn family_rule_exclusion_vetoes_prefix() {
        let r = FamilyRule {
            provider: "openai".into(),
            prefix: vec!["gpt-".into()],
            exclude_prefix: vec!["gpt-oss-".into()],
            ..Default::default()
        };
        assert!(r.matches("gpt-6.1-sol"));
        assert!(!r.matches("gpt-oss-120b"));
    }
}
