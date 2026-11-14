//! The [`ModelListing`] port and its domain types (layer 3, pure data;
//! the IO adapter implements the trait).
//!
//! A [`ModelListing`] fetches the models a provider-host serves. The pure
//! functions in [`super::refresh`] map the result into catalog entries.
//!
//! [`RemoteModel`] is the raw shape the adapter hands back — an
//! OpenAI-style `/models` entry plus the extensions Venice and OpenRouter
//! add on top.

use std::collections::BTreeMap;

use super::model::{ModelId, ModelSpec};
use super::source::CatalogError;

/// One model as reported by a remote API. Flattened from the
/// OpenAI `/models` shape with Venice and OpenRouter extensions.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteModel {
    /// Provider-assigned model id (e.g. `kimi-k3-1-pro`, `openai/gpt-6.1-sol`).
    pub id: ModelId,
    /// For Venice: `model_spec.availableContextTokens`. For OpenRouter: `context_length`.
    pub context_tokens: Option<u64>,
    /// For Venice and OpenRouter: `model_spec.maxCompletionTokens` / `top_provider.max_completion_tokens`.
    pub max_completion_tokens: Option<u64>,
    /// Does the model support function calling?
    pub supports_function_calling: Option<bool>,
    /// Does the model support reasoning/thinking?
    pub supports_reasoning: Option<bool>,
    /// Is the model marked offline?
    pub offline: bool,
}

/// Policy that controls how remote models become catalog entries.
#[derive(Debug, Clone, Default)]
pub struct ListingPolicy {
    /// If true, keep only text models that support function calling.
    pub tool_capable_only: bool,
    /// If set, skip models whose id appears in this set.
    pub exclude_ids: BTreeMap<ModelId, ()>,
}

/// Something that can list a provider's available models.
pub trait ModelListing {
    /// Fetch the models a provider serves. Returns `Ok(vec)` on success.
    fn list(
        &self,
        preset: &super::model::ProviderPreset,
    ) -> Result<Vec<RemoteModel>, CatalogError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_policy_defaults() {
        let p = ListingPolicy::default();
        assert!(!p.tool_capable_only);
        assert!(p.exclude_ids.is_empty());
    }
}
