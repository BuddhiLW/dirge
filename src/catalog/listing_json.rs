//! Pure decoding of OpenAI-style listings and Venice/OpenRouter extensions.

use serde_json::Value;

use super::listing::RemoteModel;

/// Normalize a listing response without performing any IO. Unknown capability
/// information stays `None`, so the listing policy can fail closed.
pub(super) fn parse_listing(body: &Value) -> Result<Vec<RemoteModel>, &'static str> {
    let data = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or("missing or non-array 'data' field")?;

    Ok(data
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?.trim();
            if id.is_empty() {
                return None;
            }
            if entry
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind != "text")
            {
                return None;
            }
            if entry
                .pointer("/architecture/output_modalities")
                .and_then(Value::as_array)
                .is_some_and(|modalities| !modalities.iter().any(|m| m.as_str() == Some("text")))
            {
                return None;
            }

            let spec = entry.get("model_spec");
            let capability = |name: &str, parameter: &str| {
                spec.and_then(|s| s.get("capabilities"))
                    .and_then(|caps| caps.get(name))
                    .and_then(Value::as_bool)
                    .or_else(|| {
                        entry
                            .get("supported_parameters")
                            .and_then(Value::as_array)
                            .map(|parameters| {
                                parameters.iter().any(|p| p.as_str() == Some(parameter))
                            })
                    })
            };

            Some(RemoteModel {
                id: id.into(),
                context_tokens: spec
                    .and_then(|s| s.get("availableContextTokens"))
                    .and_then(Value::as_u64)
                    .or_else(|| entry.get("context_length").and_then(Value::as_u64)),
                max_completion_tokens: spec
                    .and_then(|s| s.get("maxCompletionTokens"))
                    .and_then(Value::as_u64)
                    .or_else(|| {
                        entry
                            .pointer("/top_provider/max_completion_tokens")
                            .and_then(Value::as_u64)
                    }),
                supports_function_calling: capability("supportsFunctionCalling", "tools"),
                supports_reasoning: capability("supportsReasoning", "reasoning"),
                offline: entry
                    .get("offline")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{ListingPolicy, models_from_listing};

    fn fixture_models(json: &str) -> Vec<RemoteModel> {
        parse_listing(&serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn venice_fixture_maps_tool_capable_text_models() {
        let remote = fixture_models(include_str!(
            "../../tests/fixtures/catalog/venice-models.json"
        ));
        let models = models_from_listing(&remote, &ListingPolicy::default());
        assert_eq!(remote.len(), 5);
        assert_eq!(models.len(), 3);
        let kimi = &models["kimi-k3-1-pro"];
        assert_eq!(kimi.context, Some(1_000_000));
        assert_eq!(kimi.max_output, Some(131_072));
        assert_eq!(kimi.reasoning, Some(true));
        assert!(models.contains_key("qwen-3-8-flash"));
        assert!(models.contains_key("claude-opus-5-5"));
        assert!(!models.contains_key("vision-only-model"));
        assert!(!models.contains_key("offline-model"));
    }

    #[test]
    fn venice_fixture_can_opt_out_of_tool_filter() {
        let remote = fixture_models(include_str!(
            "../../tests/fixtures/catalog/venice-models.json"
        ));
        let policy = ListingPolicy {
            tool_capable_only: false,
            ..Default::default()
        };
        let models = models_from_listing(&remote, &policy);
        assert_eq!(models.len(), 4);
        assert!(models.contains_key("vision-only-model"));
        assert!(!models.contains_key("offline-model"));
    }

    #[test]
    fn openrouter_fixture_maps_capabilities_and_limits() {
        let remote = fixture_models(include_str!(
            "../../tests/fixtures/catalog/openrouter-models.json"
        ));
        let models = models_from_listing(&remote, &ListingPolicy::default());
        assert_eq!(remote.len(), 3);
        assert_eq!(models.len(), 2);
        let gpt = &models["openai/gpt-6.1-sol"];
        assert_eq!(gpt.context, Some(1_050_000));
        assert_eq!(gpt.max_output, Some(128_000));
        assert_eq!(gpt.reasoning, Some(true));
        let deepseek = &models["deepseek/deepseek-v4-flash"];
        assert_eq!(deepseek.context, Some(1_048_576));
        assert_eq!(deepseek.max_output, Some(262_144));
        assert_eq!(deepseek.reasoning, Some(true));
        assert!(!models.contains_key("openai/gpt-4o-mini"));
    }

    #[test]
    fn missing_or_malformed_data_is_rejected() {
        for body in [serde_json::json!({}), serde_json::json!({"data": {}})] {
            assert!(parse_listing(&body).is_err());
        }
        assert!(
            parse_listing(&serde_json::json!({"data": []}))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn skips_empty_ids_and_non_text_outputs() {
        let remote = parse_listing(&serde_json::json!({"data": [
            {"id": "", "type": "text"},
            {"id": "  "},
            {"type": "text"},
            {"id": "image", "type": "image"},
            {"id": "audio", "architecture": {"output_modalities": ["audio"]}},
            {"id": "plain-openai", "object": "model"}
        ]}))
        .unwrap();
        assert_eq!(remote.len(), 1);
        assert_eq!(remote[0].id, "plain-openai");
        assert_eq!(remote[0].supports_function_calling, None);
        assert!(models_from_listing(&remote, &ListingPolicy::default()).is_empty());
    }
}
