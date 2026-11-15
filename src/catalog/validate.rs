//! Pure validation of a complete [`CatalogDoc`] (layer 2).
//!
//! [`validate`] returns a list of issues. An empty list means the document
//! passes every check. Callers decide whether zero issues means pass, or
//! whether some issues are only warnings.

use super::model::{CatalogDoc, SCHEMA_VERSION};

/// One validation issue found in a [`CatalogDoc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogIssue {
    /// `schema_version` is not supported by this build.
    UnsupportedSchema { found: u32, supported: u32 },
    /// A preset's `default_model` is the empty string.
    EmptyDefaultModel { preset: String },
    /// A family rule names a provider with no preset.
    FamilyProviderMissing { index: usize, provider: String },
    /// A provider alias is already claimed by another preset.
    DuplicateAlias {
        alias: String,
        owner: String,
        claimed_by: String,
    },
    /// A preset has no `provider_type`.
    MissingProviderType { preset: String },
}

/// Validate a complete catalog: schema support, preset defaults and behavior,
/// unique provider names/aliases, and family references. Partial overlays are
/// merged before validating; they need not repeat every preset field.
pub fn validate(doc: &CatalogDoc) -> Vec<CatalogIssue> {
    let mut issues = Vec::new();

    // schema_version check (we also guard at load time, but validate is
    // meant to be the single gate).
    if doc.schema_version != SCHEMA_VERSION {
        issues.push(CatalogIssue::UnsupportedSchema {
            found: doc.schema_version,
            supported: SCHEMA_VERSION,
        });
    }

    // ---- presets: default_model, provider_type, alias uniqueness -----
    let mut alias_owners: std::collections::HashMap<String, &str> = doc
        .providers
        .keys()
        .map(|name| (name.to_ascii_lowercase(), name.as_str()))
        .collect();

    for (name, preset) in &doc.providers {
        if preset
            .default_model
            .as_deref()
            .is_none_or(|model| model.trim().is_empty())
        {
            issues.push(CatalogIssue::EmptyDefaultModel {
                preset: name.clone(),
            });
        }

        if preset
            .provider_type
            .as_deref()
            .is_none_or(|kind| kind.trim().is_empty())
        {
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
    }

    // ---- families: provider names a real preset ---------------------
    for (i, rule) in doc.families.iter().enumerate() {
        if !doc.providers.contains_key(&rule.provider) {
            issues.push(CatalogIssue::FamilyProviderMissing {
                index: i,
                provider: rule.provider.clone(),
            });
        }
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
    fn unsupported_schema_is_caught() {
        for version in [0, SCHEMA_VERSION + 1] {
            let doc = CatalogDoc {
                schema_version: version,
                ..Default::default()
            };
            assert!(matches!(
                validate(&doc).as_slice(),
                [CatalogIssue::UnsupportedSchema { .. }]
            ));
        }
    }

    #[test]
    fn missing_and_blank_defaults_and_types_are_caught() {
        for value in [None, Some(""), Some("   ")] {
            let doc = CatalogDoc {
                schema_version: SCHEMA_VERSION,
                providers: [(
                    "x".into(),
                    ProviderPreset {
                        provider_type: value.map(str::to_string),
                        default_model: value.map(str::to_string),
                        ..Default::default()
                    },
                )]
                .into(),
                ..Default::default()
            };
            let issues = validate(&doc);
            assert!(
                issues
                    .iter()
                    .any(|i| matches!(i, CatalogIssue::EmptyDefaultModel { .. }))
            );
            assert!(
                issues
                    .iter()
                    .any(|i| matches!(i, CatalogIssue::MissingProviderType { .. }))
            );
        }
    }

    #[test]
    fn alias_cannot_claim_a_later_canonical_name() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [
                (
                    "a".into(),
                    ProviderPreset {
                        aliases: Some(vec!["Z".into()]),
                        ..preset("a", "openai", "m")
                    },
                ),
                ("z".into(), preset("z", "openai", "n")),
            ]
            .into(),
            ..Default::default()
        };
        assert!(
            validate(&doc)
                .iter()
                .any(|i| matches!(i, CatalogIssue::DuplicateAlias { .. }))
        );
    }

    #[test]
    fn valid_doc_passes() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [("x".to_string(), preset("x", "openai", "gpt-6.1-sol"))].into(),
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
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, CatalogIssue::EmptyDefaultModel { .. }))
        );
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
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, CatalogIssue::MissingProviderType { .. }))
        );
    }

    #[test]
    fn family_provider_missing_is_caught() {
        let doc = CatalogDoc {
            schema_version: SCHEMA_VERSION,
            providers: [("a".to_string(), preset("a", "openai", "m"))].into(),
            families: vec![FamilyRule {
                provider: "nonexistent".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let issues = validate(&doc);
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, CatalogIssue::FamilyProviderMissing { .. }))
        );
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
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, CatalogIssue::DuplicateAlias { .. }))
        );
    }
}
