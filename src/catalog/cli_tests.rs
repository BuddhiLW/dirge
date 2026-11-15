//! Binary-only CLI coverage; no provider credentials or network access.

use super::*;
use crate::cli::{Cli, Command};
use clap::{CommandFactory, Parser};

#[test]
fn parses_models_list_all() {
    let cli = Cli::try_parse_from(["dirge", "models", "list"]).unwrap();
    assert!(matches!(
        cli.command,
        Some(Command::Models {
            action: ModelsAction::List { provider: None }
        })
    ));
}

#[test]
fn parses_models_list_one_provider() {
    let cli = Cli::try_parse_from(["dirge", "models", "list", "venice-ai"]).unwrap();
    assert!(
        matches!(cli.command, Some(Command::Models { action: ModelsAction::List { provider: Some(name) } }) if name == "venice-ai")
    );
}

#[test]
fn parses_models_refresh() {
    let cli = Cli::try_parse_from(["dirge", "models", "refresh", "venice"]).unwrap();
    assert!(
        matches!(cli.command, Some(Command::Models { action: ModelsAction::Refresh { provider } }) if provider == "venice")
    );
}

#[test]
fn refresh_requires_a_provider_and_models_requires_an_action() {
    assert!(Cli::try_parse_from(["dirge", "models", "refresh"]).is_err());
    assert!(Cli::try_parse_from(["dirge", "models"]).is_err());
}

#[test]
fn models_help_exposes_list_and_refresh() {
    assert!(Cli::command().render_help().to_string().contains("models"));
    let error = Cli::try_parse_from(["dirge", "models", "--help"])
        .err()
        .unwrap();
    assert_eq!(error.kind(), clap::error::ErrorKind::DisplayHelp);
    let help = error.to_string();
    assert!(help.contains("list"));
    assert!(help.contains("refresh"));
}

#[test]
fn unknown_provider_is_a_clear_error() {
    let error = list_models(&Catalog::default(), Some("missing")).unwrap_err();
    assert!(error.to_string().contains("not found in catalog"));
}

#[test]
fn refresh_without_a_listing_url_fails_before_io() {
    let doc = catalog::CatalogDoc {
        schema_version: catalog::model::SCHEMA_VERSION,
        providers: [("no-listing".into(), catalog::ProviderPreset::default())].into(),
        ..Default::default()
    };
    let error = refresh_models(&Catalog::new(doc), "no-listing").unwrap_err();
    assert!(error.to_string().contains("no listing URL resolves"));
}

#[tokio::test]
async fn models_dispatch_runs_outside_async_runtime_workers() {
    // Exercise the spawn_blocking boundary without touching HTTP or credentials.
    run_from_main(&ModelsAction::List {
        provider: Some("venice".into()),
    })
    .await
    .unwrap();
}
