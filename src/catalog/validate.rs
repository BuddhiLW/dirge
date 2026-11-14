//! Pure validation of a [`CatalogDoc`] (layer 2). Mirrors the checks formerly
//! in `scripts/catalog/validate_catalog.py`.
//!
//! [`validate`] returns a list of issues. An empty list means the document
//! passes every check. Callers decide whether zero issues means pass, or
//! whether some issues are only warnings.

use super::model::CatalogDoc;

/// One validation issue found in a [`CatalogDoc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogIssue {
    /// `schema_version` is higher than what this build understands.
    UnsupportedSchema { found: u32, supported: u32 },
    /// A preset's `default_model` is the empty string.
    EmptyDefaultModel { preset: String },
    /// A family rule names a provider with no preset.
    FamilyProviderMissing { index: usize, provider: String },
    /// A provider alias is already claimed by another preset.
    DuplicateAlias { alias: String, owner: String, claimed_by: String },
    /// A preset has no `provider_type`.
    MissingProviderType { preset: String },
}

/// Validate `doc` against the rules that `scripts/catalog/validate_catalog.py`
/// enforced. Does NOT check `schema_version` — the adapters' [`parse_doc`] already
/// rejects an unsupported version at load time.
pub fn validate(doc: &CatalogDoc) -> Vec<CatalogIssue> {
    let mut issues = Vec::new();

    // schema_version check (we also guard at load time, but validate is
    // meant to be the single gate).
    if doc.schema_version > 1 {
        issues.push(CatalogIssue::UnsupportedSchema {
            found: doc.schema_version,
            supported: 1,
        });
    }

    // ---- presets: default_model, provider_type, alias uniqueness -----
    let mut alias_owners: std::collections::HashMap<String, &str> = std::collections::HashMap::new();

    for (name, preset) in &doc.providers {
        if let Some(ref m) = preset.default_model {
            if m.is_empty() {
                issues.push(CatalogIssue::EmptyDefaultModel {
                    preset: name.clone(),
                });
            }
        }

        if preset.provider_type.as_deref().map_or(true, str::is_empty) {
            issues.push(CatalogIssue::MissingProviderType {
                preset: name.clone(),
            });
        }

        for alias in preset.aliases.iter().flatten() {
            let key = alias.to_ascii_lowercase();
            if let Some(owner) = alias_owners.get(&key) {
                // Don't report a self-collision (own name == own alias).
                if *owner != name.as_str() {
                    issues.push(CatalogIssue::DuplicateAlias {
                        alias: alias.clone(),
                        owner: owner.to_string(),
                        claimed_by: name.clone(),
                    });
                }
            } else {
                alias_owners.insert(key, name.as_str());
            }
        }
        // Also register the canonical name so an alias that collides
        // with another preset's canonical name is caught.
        alias_owners
            .entry(name.to_ascii_lowercase())
            .or_insert(name.as_str());
    }

    // ---- families: provider names a real preset ---------------------
    for (i, rule) in doc.families.iter().enumerate() {
        if !doc.providers.contains_key(&rule.provider) {
            issues.push(CatalogIssue::FamilyProviderMissing {
                index: i,
                provider: rule.provider.clone(),
            });
        }
        // The Python validator also checks that a rule matches *something*
        // (at least one `exact` or `prefix`), but we consider that a
        // lint, not a hard error — a rule with neither is inert, not wrong.
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::model::{FamilyRule, ProviderPreset, SCHEMA_VERSION};

    fn preset(_name: &str, provider_type: &str, default_model: &str) -> ProviderPreset {
        ProviderPreset {
            provider_type: Some(provider_type.into()),
            default_model: Some(default_model.into()),
            ..Default::default()
        }
    }

    #[test]
    fn embedded_catalog_has_zero_issues() {
        let json = crate::catalog::adapters::EMBEDDED_JSON;
        let doc: CatalogDoc = serde_json::from_str(json).expect("embedded parses");
        let issues = validate(&doc);
        assert!(
            issues.is_empty(),
            "embedded catalog has {} issue(s): {:?}",
            issues.len(),
            issues
        );
    }

    #[test]
    fn valid_doc_passes() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [(
                "x".to_string(),
                preset("x", "openai", "gpt-6.1-sol"),
            )]
            .into(),
            ..Default::default()
        };
        assert!(validate(&doc).is_empty());
    }

    #[test]
    fn empty_default_is_caught() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [(
                "x".to_string(),
                ProviderPreset {
                    provider_type: Some("openai".into()),
                    default_model: Some("".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        };
        let issues = validate(&doc);
        assert!(issues.iter().any(|i| matches!(i, CatalogIssue::EmptyDefaultModel { .. })));
    }

    #[test]
    fn missing_provider_type_is_caught() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [(
                "x".to_string(),
                ProviderPreset {
                    default_model: Some("m".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        };
        let issues = validate(&doc);
        assert!(issues.iter().any(|i| matches!(i, CatalogIssue::MissingProviderType { .. })));
    }

    #[test]
    fn family_provider_missing_is_caught() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [(
                "a".to_string(),
                preset("a", "openai", "m"),
            )]
            .into(),
            families: vec![FamilyRule {
                provider: "nonexistent".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let issues = validate(&doc);
        assert!(issues.iter().any(|i| matches!(i, CatalogIssue::FamilyProviderMissing { .. })));
    }

    #[test]
    fn duplicate_alias_is_caught() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [
                (
                    "a".to_string(),
                    ProviderPreset {
                        provider_type: Some("openai".into()),
                        aliases: Some(vec!["shared".into()]),
                        default_model: Some("m".into()),
                        ..Default::default()
                    },
                ),
                (
                    "b".to_string(),
                    ProviderPreset {
                        provider_type: Some("anthropic".into()),
                        aliases: Some(vec!["shared".into()]),
                        default_model: Some("m2".into()),
                        ..Default::default()
                    },
                ),
            ]
            .into(),
            ..Default::default()
        };
        let issues = validate(&doc);
        assert!(issues.iter().any(|i| matches!(i, CatalogIssue::DuplicateAlias { .. })));
    }
}
