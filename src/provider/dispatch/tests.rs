use super::*;

mod resolve_model_name_tests {
    use super::super::super::client::model_resolution::codex_default;
    use super::*;

    fn resolve_codex_default(is_codex: bool, requested: &str, explicit: bool) -> String {
        codex_default(
            crate::catalog::current_static(),
            crate::provider::default_model_for("openai"),
            is_codex,
            requested,
            explicit,
        )
    }

    // The whole remap hinges on this identity — guard the premise so a change
    // to the OpenAI default can't silently make the matrix below vacuous.
    #[test]
    fn openai_default_is_the_id_that_gets_remapped() {
        assert_eq!(
            crate::provider::default_model_for("openai"),
            crate::catalog::current_static()
                .default_model("openai")
                .unwrap()
        );
    }

    #[test]
    fn defaulted_openai_id_under_codex_becomes_the_codex_default() {
        assert_eq!(
            resolve_codex_default(true, "gpt-6.1-sol", false),
            "gpt-6.1-sol"
        );
    }

    #[test]
    fn configured_openai_default_under_codex_is_not_explicit() {
        let providers = std::collections::HashMap::from([(
            "chatgpt".to_string(),
            crate::config::ProviderEntry {
                provider_type: Some("openai".to_string()),
                ..Default::default()
            },
        )]);
        assert!(!model_is_explicit(
            "chatgpt",
            "gpt-6.1-sol",
            &providers,
            false,
            true
        ));
    }

    #[test]
    fn configured_non_default_under_codex_stays_explicit() {
        let providers = std::collections::HashMap::from([(
            "chatgpt".to_string(),
            crate::config::ProviderEntry {
                provider_type: Some("openai".to_string()),
                ..Default::default()
            },
        )]);
        assert!(model_is_explicit("chatgpt", "o3", &providers, false, true));
    }

    #[test]
    fn explicit_openai_default_under_codex_is_preserved() {
        // dirge-ovjk: an explicit choice must never be rewritten, even when
        // it equals the OpenAI default id.
        let default = crate::provider::default_model_for("openai");
        assert_eq!(resolve_codex_default(true, default, true), default);
    }

    #[test]
    fn non_default_model_under_codex_is_verbatim_either_way() {
        assert_eq!(resolve_codex_default(true, "o3", false), "o3");
        assert_eq!(resolve_codex_default(true, "o3", true), "o3");
    }

    #[test]
    fn non_codex_clients_never_remap() {
        assert_eq!(resolve_codex_default(false, "gpt-6", false), "gpt-6");
        assert_eq!(resolve_codex_default(false, "gpt-6", true), "gpt-6");
        assert_eq!(resolve_codex_default(false, "o3", false), "o3");
    }

    // --- startup / resume resolution (dirge-ovjk follow-ups) -------------

    #[test]
    fn fresh_start_resolves_from_the_cli_config_model() {
        // No resumed session: use (requested, requested_explicit).
        assert_eq!(
            resolve_startup_model_for(true, "gpt-6.1-sol", false, false, None),
            ("gpt-6.1-sol".to_string(), false)
        );
        assert_eq!(
            resolve_startup_model_for(true, "gpt-6.1", true, false, None),
            ("gpt-6.1".to_string(), true)
        );
    }

    #[test]
    fn resume_honors_an_explicit_saved_model_under_codex() {
        // Follow-up #1: a session saved with an explicit gpt-6 keeps it on a
        // plain resume — the shim must not rewrite an explicit choice.
        assert_eq!(
            resolve_startup_model_for(true, "gpt-6", false, false, Some(("gpt-6", true))),
            ("gpt-6".to_string(), true)
        );
    }

    #[test]
    fn resume_still_shims_a_pre_fix_default_codex_session() {
        // A pre-fix session saved the unresolved OpenAI default; its explicit
        // flag deserializes to false, so it still maps to the Codex default.
        assert_eq!(
            resolve_startup_model_for(
                true,
                "gpt-6.1-sol",
                false,
                false,
                Some(("gpt-6.1-sol", false))
            ),
            ("gpt-6.1-sol".to_string(), false)
        );
    }

    #[test]
    fn resume_honors_a_saved_non_default_model() {
        // Follow-up #2: resuming without --model uses the session's own model,
        // not the CLI/config default (`requested` here is a different id).
        assert_eq!(
            resolve_startup_model_for(false, "gpt-4o", false, false, Some(("o3", true))),
            ("o3".to_string(), true)
        );
    }

    #[test]
    fn model_flag_overrides_the_saved_model_on_resume() {
        // A `--model` override this invocation wins over the saved session.
        assert_eq!(
            resolve_startup_model_for(true, "o3", true, true, Some(("gpt-4o", true))),
            ("o3".to_string(), true)
        );
    }
}
