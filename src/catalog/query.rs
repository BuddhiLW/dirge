//! Pure calculations over a catalog (layer 2).
//!
//! [`Catalog`] wraps a [`CatalogDoc`] with a case-insensitive name index so
//! lookups honour preset aliases. [`overlay`] merges two documents. Nothing
//! here touches files, env or the network.

use std::borrow::Cow;
use std::collections::HashMap;

use super::model::{CatalogDoc, ModelSpec, ProviderPreset};

/// The queryable model catalog.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    doc: CatalogDoc,
    /// lowercase name or alias -> canonical preset key.
    names: HashMap<String, String>,
}

impl Catalog {
    /// Build the catalog and its name index. Canonical names win over aliases
    /// that collide with them.
    pub fn new(doc: CatalogDoc) -> Self {
        let mut names = HashMap::new();
        for (key, preset) in &doc.providers {
            for alias in preset.aliases.iter().flatten() {
                names
                    .entry(alias.to_ascii_lowercase())
                    .or_insert_with(|| key.clone());
            }
        }
        for key in doc.providers.keys() {
            names.insert(key.to_ascii_lowercase(), key.clone());
        }
        Catalog { doc, names }
    }

    /// The underlying document.
    pub fn doc(&self) -> &CatalogDoc {
        &self.doc
    }

    /// Canonical preset key for `name` (case-insensitive, aliases honoured).
    pub fn canonical_name(&self, name: &str) -> Option<&str> {
        self.names
            .get(&name.trim().to_ascii_lowercase())
            .map(String::as_str)
    }

    /// The preset for `name` (case-insensitive, aliases honoured).
    pub fn preset(&self, name: &str) -> Option<&ProviderPreset> {
        self.canonical_name(name)
            .and_then(|key| self.doc.providers.get(key))
    }

    /// The preset's default model, if it names a non-empty one.
    pub fn default_model(&self, provider: &str) -> Option<&str> {
        self.preset(provider)
            .and_then(|p| p.default_model.as_deref())
            .filter(|m| !m.is_empty())
    }

    /// Model used when neither config nor a preset names one.
    pub fn fallback_default_model(&self) -> Option<&str> {
        self.doc
            .fallback_default_model
            .as_deref()
            .filter(|m| !m.is_empty())
    }

    /// Which provider family owns `model_id`. An OpenRouter-style `vendor/`
    /// prefix is stripped first; the first matching rule wins.
    pub fn family_of(&self, model_id: &str) -> Option<&str> {
        let id = normalize_model_id(model_id);
        if id.is_empty() {
            return None;
        }
        self.doc
            .families
            .iter()
            .find(|rule| rule.matches(&id))
            .map(|rule| rule.provider.as_str())
    }

    /// Apply the provider's model alias map (`openai-codex`: `gpt-6.1` ->
    /// `gpt-6.1-sol`). Unknown provider or model returns `model` unchanged.
    pub fn resolve_alias<'a>(&'a self, provider: &str, model: &'a str) -> Cow<'a, str> {
        let key = self.canonical_name(provider).unwrap_or(provider);
        let map = self.doc.aliases.get(key).or_else(|| {
            self.doc
                .aliases
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(provider))
                .map(|(_, v)| v)
        });
        match map.and_then(|m| m.get(model)) {
            Some(to) => Cow::Borrowed(to.as_str()),
            None => Cow::Borrowed(model),
        }
    }

    /// Facts for `id`: exact key first, then case-insensitive, then with the
    /// `vendor/` prefix stripped.
    pub fn model(&self, id: &str) -> Option<&ModelSpec> {
        if let Some(spec) = self.doc.models.get(id) {
            return Some(spec);
        }
        let lower = id.trim().to_ascii_lowercase();
        let find = |needle: &str| {
            self.doc
                .models
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(needle))
                .map(|(_, v)| v)
        };
        find(&lower).or_else(|| {
            let bare = normalize_model_id(id);
            (bare != lower).then(|| find(&bare)).flatten()
        })
    }

    /// True when `/model <id>` must keep this provider's client.
    pub fn is_catalog_scoped(&self, provider: &str) -> bool {
        self.preset(provider)
            .and_then(|p| p.catalog_scoped)
            .unwrap_or(false)
    }

    /// Context window (tokens) the catalog knows for `model`.
    pub fn context_window(&self, model: &str) -> Option<u64> {
        self.model(model).and_then(|m| m.context)
    }
}

/// Lowercase, trimmed, with any `vendor/` prefix removed.
fn normalize_model_id(model_id: &str) -> String {
    let id = model_id.trim();
    let bare = id.rsplit_once('/').map_or(id, |(_, rest)| rest);
    bare.to_ascii_lowercase()
}

/// Merge `top` over `base`. Presets and models merge field by field, families
/// from `top` are prepended (so its rules win), aliases merge per provider.
/// Scalars `top` sets replace `base`'s.
pub fn overlay(base: CatalogDoc, top: CatalogDoc) -> CatalogDoc {
    let mut out = base;
    out.schema_version = out.schema_version.max(top.schema_version);
    if top.updated.is_some() {
        out.updated = top.updated;
    }
    if top.fallback_default_model.is_some() {
        out.fallback_default_model = top.fallback_default_model;
    }
    for (name, preset) in top.providers {
        let merged = match out.providers.remove(&name) {
            Some(existing) => existing.merged_with(preset),
            None => preset,
        };
        out.providers.insert(name, merged);
    }
    for (id, spec) in top.models {
        let merged = match out.models.remove(&id) {
            Some(existing) => existing.merged_with(spec),
            None => spec,
        };
        out.models.insert(id, merged);
    }
    let mut families = top.families;
    families.append(&mut out.families);
    out.families = families;
    for (provider, map) in top.aliases {
        out.aliases.entry(provider).or_default().extend(map);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::model::FamilyRule;
    use crate::catalog::registry::catalog_from_json;

    fn embedded() -> Catalog {
        catalog_from_json(include_str!("data/catalog.json")).expect("embedded catalog parses")
    }

    #[test]
    fn family_of_kimi() {
        let c = embedded();
        assert_eq!(c.family_of("k3"), Some("kimi"));
        assert_eq!(c.family_of("k3.1-pro"), Some("kimi"));
        assert_eq!(c.family_of("kimi-k3.1-pro"), Some("kimi"));
        assert_eq!(c.family_of("KIMI-K3.1-PRO"), Some("kimi"));
    }

    #[test]
    fn family_of_prefixes() {
        let c = embedded();
        assert_eq!(c.family_of("claude-opus-5-5"), Some("anthropic"));
        assert_eq!(c.family_of("gemini-4-argon"), Some("gemini"));
        assert_eq!(c.family_of("glm-5.2"), Some("glm"));
        assert_eq!(c.family_of("deepseek-v4-pro"), Some("deepseek"));
        assert_eq!(c.family_of("gpt-6.1-sol"), Some("openai"));
    }

    #[test]
    fn family_of_excludes_gpt_oss() {
        let c = embedded();
        assert_eq!(c.family_of("gpt-oss-120b"), None);
    }

    #[test]
    fn family_of_strips_vendor_prefix() {
        let c = embedded();
        assert_eq!(c.family_of("openai/gpt-6.1-sol"), Some("openai"));
        assert_eq!(c.family_of("deepseek/deepseek-v4-flash"), Some("deepseek"));
    }

    #[test]
    fn family_of_unknown_is_none() {
        let c = embedded();
        assert_eq!(c.family_of("llama3"), None);
        assert_eq!(c.family_of("totally-unknown-model"), None);
        assert_eq!(c.family_of(""), None);
    }

    #[test]
    fn preset_through_alias() {
        let c = embedded();
        let venice = c.preset("venice").expect("venice preset");
        assert_eq!(c.preset("venice-ai"), Some(venice));
        assert_eq!(c.preset("Venice-AI"), Some(venice));
        assert_eq!(c.canonical_name("google"), Some("gemini"));
        assert_eq!(c.preset("google"), c.preset("gemini"));
        assert!(c.preset("no-such-provider").is_none());
    }

    #[test]
    fn resolve_alias_codex() {
        let c = embedded();
        assert_eq!(c.resolve_alias("openai-codex", "gpt-6.1"), "gpt-6.1-sol");
        assert_eq!(c.resolve_alias("openai-codex", "gpt-6"), "gpt-6-sol");
        assert_eq!(c.resolve_alias("openai-codex", "other"), "other");
        assert_eq!(c.resolve_alias("openai", "gpt-6.1"), "gpt-6.1");
    }

    #[test]
    fn venice_is_catalog_scoped() {
        let c = embedded();
        assert!(c.is_catalog_scoped("venice"));
        assert!(c.is_catalog_scoped("venice-ai"));
        assert!(!c.is_catalog_scoped("openai"));
        assert!(!c.is_catalog_scoped("unknown"));
    }

    #[test]
    fn model_spec_and_context_window() {
        let c = embedded();
        assert_eq!(c.context_window("gpt-6.1-sol"), Some(1_050_000));
        assert_eq!(c.context_window("openai/gpt-6.1-sol"), Some(1_050_000));
        let k = c.model("kimi-k3.1-pro").expect("kimi spec");
        assert_eq!(k.fixed_sampling, Some(true));
        assert!(c.model("nope").is_none());
    }

    #[test]
    fn default_models() {
        let c = embedded();
        assert_eq!(c.default_model("openai-codex"), Some("gpt-6.1-sol"));
        assert_eq!(c.default_model("google"), Some("gemini-4-argon"));
        assert!(c.fallback_default_model().is_some());
    }

    #[test]
    fn overlay_merges_preset_field() {
        let base = embedded().doc().clone();
        let top: CatalogDoc = serde_json::from_str(
            r#"{"schema_version":1,"providers":{"venice":{"default_model":"claude-opus-5-5"}}}"#,
        )
        .unwrap();
        let c = Catalog::new(overlay(base, top));
        let v = c.preset("venice").unwrap();
        assert_eq!(v.default_model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(v.base_url.as_deref(), Some("https://api.venice.ai/api/v1"));
        assert!(c.is_catalog_scoped("venice"));
    }

    #[test]
    fn overlay_prepended_family_wins() {
        let base = embedded().doc().clone();
        let top = CatalogDoc {
            schema_version: 1,
            families: vec![FamilyRule {
                provider: "venice".into(),
                prefix: vec!["claude-".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let c = Catalog::new(overlay(base, top));
        assert_eq!(c.family_of("claude-opus-5-5"), Some("venice"));
        assert_eq!(c.family_of("gemini-4-argon"), Some("gemini"));
    }

    #[test]
    fn overlay_merges_aliases_and_models() {
        let base = embedded().doc().clone();
        let top: CatalogDoc = serde_json::from_str(
            r#"{"schema_version":1,
                "aliases":{"openai-codex":{"gpt-7":"gpt-7-sol"}},
                "models":{"gpt-6.1-sol":{"max_output":64000}}}"#,
        )
        .unwrap();
        let c = Catalog::new(overlay(base, top));
        assert_eq!(c.resolve_alias("openai-codex", "gpt-7"), "gpt-7-sol");
        assert_eq!(c.resolve_alias("openai-codex", "gpt-6.1"), "gpt-6.1-sol");
        let m = c.model("gpt-6.1-sol").unwrap();
        assert_eq!(m.max_output, Some(64000));
        assert_eq!(m.context, Some(1_050_000));
    }
}
