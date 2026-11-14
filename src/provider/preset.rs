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
