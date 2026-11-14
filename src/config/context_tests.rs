use super::*;

#[test]
fn catalog_windows_apply_after_config_and_before_legacy_tables() {
    let cfg = Config::default();
    assert_eq!(cfg.resolve_context_window("gpt-6.1-sol"), 1_050_000);
    assert_eq!(
        cfg.resolve_context_window_for("kimi", "kimi-k3.1-pro"),
        1_048_576
    );

    let cfg = Config {
        context_window: Some(42_000),
        ..Default::default()
    };
    assert_eq!(cfg.resolve_context_window("gpt-6.1-sol"), 42_000);
    assert_eq!(
        cfg.resolve_context_window_for("kimi", "kimi-k3.1-pro"),
        42_000
    );
}
