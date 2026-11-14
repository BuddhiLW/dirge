//! Integration tests for catalog::refresh and catalog::OpenAiModelsSource
//! using fixture data under tests/fixtures/catalog/.

use dirge_agent::catalog::{
    self, ListingPolicy, ModelListing, OpenAiModelsSource, RemoteModel,
};

/// Build a Venice-flavoured preset pointing at a local JSON fixture.
/// We don't use the actual HTTP adapter here — we test the pure mapping
/// directly by constructing RemoteModel values from the fixture.
fn venice_models() -> Vec<RemoteModel> {
    vec![
        RemoteModel {
            id: "kimi-k3-1-pro".into(),
            context_tokens: Some(1_000_000),
            max_completion_tokens: Some(131072),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: false,
        },
        RemoteModel {
            id: "qwen-3-8-flash".into(),
            context_tokens: Some(1_000_000),
            max_completion_tokens: Some(131072),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: false,
        },
        RemoteModel {
            id: "claude-opus-5-5".into(),
            context_tokens: Some(1_000_000),
            max_completion_tokens: Some(128000),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: false,
        },
        RemoteModel {
            id: "vision-only-model".into(),
            context_tokens: Some(128000),
            max_completion_tokens: Some(8192),
            supports_function_calling: Some(false),
            supports_reasoning: Some(false),
            offline: false,
        },
        RemoteModel {
            id: "offline-model".into(),
            context_tokens: Some(100000),
            max_completion_tokens: Some(4096),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: true,
        },
    ]
}

fn openrouter_models() -> Vec<RemoteModel> {
    vec![
        RemoteModel {
            id: "openai/gpt-6.1-sol".into(),
            context_tokens: Some(1_050_000),
            max_completion_tokens: Some(128000),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: false,
        },
        RemoteModel {
            id: "deepseek/deepseek-v4-flash".into(),
            context_tokens: Some(1_048_576),
            max_completion_tokens: Some(262144),
            supports_function_calling: Some(true),
            supports_reasoning: Some(true),
            offline: false,
        },
        RemoteModel {
            id: "openai/gpt-4o-mini".into(),
            context_tokens: Some(128000),
            max_completion_tokens: Some(16384),
            supports_function_calling: Some(false),
            supports_reasoning: Some(false),
            offline: false,
        },
    ]
}

#[test]
fn venice_models_filters_tool_capable() {
    let models = venice_models();
    let policy = ListingPolicy {
        tool_capable_only: true,
        ..Default::default()
    };
    let out = catalog::models_from_listing(&models, &policy);
    // 3 tool-capable text models (vision-only-model excluded, offline excluded)
    assert_eq!(out.len(), 3);
    assert!(out.contains_key("kimi-k3-1-pro"));
    assert!(out.contains_key("qwen-3-8-flash"));
    assert!(out.contains_key("claude-opus-5-5"));
}

#[test]
fn venice_models_keeps_all_when_no_filter() {
    let models = venice_models();
    let out = catalog::models_from_listing(&models, &ListingPolicy::default());
    // 4 online models (offline excluded)
    assert_eq!(out.len(), 4);
}

#[test]
fn openrouter_models_filters_tool_capable() {
    let models = openrouter_models();
    let policy = ListingPolicy {
        tool_capable_only: true,
        ..Default::default()
    };
    let out = catalog::models_from_listing(&models, &policy);
    // gpt-4o-mini has tools=false, so it is filtered out
    assert_eq!(out.len(), 2);
    assert!(out.contains_key("openai/gpt-6.1-sol"));
    assert!(out.contains_key("deepseek/deepseek-v4-flash"));
}

#[test]
fn overlay_keeps_other_providers() {
    let base = catalog::CatalogDoc {
        schema_version: 1,
        providers: [
            (
                "venice".into(),
                catalog::ProviderPreset {
                    provider_type: Some("openai".into()),
                    base_url: Some("https://api.venice.ai/api/v1".into()),
                    catalog_scoped: Some(true),
                    ..Default::default()
                },
            ),
            (
                "openai".into(),
                catalog::ProviderPreset {
                    provider_type: Some("openai".into()),
                    default_model: Some("gpt-6.1-sol".into()),
                    ..Default::default()
                },
            ),
        ]
        .into(),
        ..Default::default()
    };

    let models = [(
        "new-model".to_string(),
        catalog::ModelSpec {
            context: Some(200000),
            ..Default::default()
        },
    )]
    .into();

    let out = catalog::overlay_with_models(base, "venice", models);

    // openai provider is still there
    assert!(out.providers.contains_key("openai"));
    assert_eq!(
        out.providers["openai"].default_model.as_deref(),
        Some("gpt-6.1-sol")
    );
    // venice still has its fields
    let venice = &out.providers["venice"];
    assert_eq!(
        venice.base_url.as_deref(),
        Some("https://api.venice.ai/api/v1")
    );
    assert_eq!(venice.catalog_scoped, Some(true));
    // models were replaced
    assert_eq!(out.models.len(), 1);
    assert!(out.models.contains_key("new-model"));
}

#[test]
fn atomic_write_and_reread() {
    let dir = std::env::temp_dir().join(format!(
        "dirge-catalog-overlay-{}-{:?}",
        std::process::id(),
        std::thread::current().id(),
    ));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("catalog.json");

    let doc = catalog::CatalogDoc {
        schema_version: 1,
        providers: [(
            "test".into(),
            catalog::ProviderPreset {
                provider_type: Some("openai".into()),
                default_model: Some("m".into()),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };

    let src = catalog::FileSource::new(&path);
    src.write_overlay(&doc).unwrap();

    // Read it back
    let loaded = src.load().unwrap().unwrap();
    assert_eq!(loaded.providers.len(), 1);
    assert_eq!(
        loaded.providers["test"].default_model.as_deref(),
        Some("m")
    );

    // Clean up
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn parse_venice_fixture_json_and_map() {
    let json = include_str!("fixtures/catalog/venice-models.json");
    let parsed: serde_json::Value =
        serde_json::from_str(json).expect("venice fixture parses");

    let data = parsed["data"].as_array().expect("data is array");
    assert_eq!(data.len(), 5);

    // Spot-check: the first entry is kimi-k3-1-pro
    let first = &data[0];
    assert_eq!(first["id"].as_str().unwrap(), "kimi-k3-1-pro");
    assert_eq!(first["type"].as_str().unwrap(), "text");
    assert_eq!(first["offline"].as_bool().unwrap(), false);

    let spec = &first["model_spec"];
    assert_eq!(spec["availableContextTokens"].as_u64().unwrap(), 1_000_000);
    assert_eq!(spec["maxCompletionTokens"].as_u64().unwrap(), 131072);
    assert!(spec["capabilities"]["supportsFunctionCalling"]
        .as_bool()
        .unwrap());
}
