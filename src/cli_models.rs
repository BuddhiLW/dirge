//! `dirge models list|refresh` subcommands. Lives in its own module because
//! `src/cli.rs` is past the 400-line ceiling.

use crate::catalog::{
    self, Catalog, ListingPolicy, ModelListing, OpenAiModelsSource, overlay_with_models,
};

/// `dirge models list|refresh` subcommands.
#[derive(clap::Subcommand, Debug)]
pub enum ModelsAction {
    /// List models for one provider or all providers.
    List {
        /// Provider name (preset key or alias). Omit for all.
        provider: Option<String>,
    },
    /// Refresh a provider's model list from its /models endpoint.
    Refresh {
        /// Provider name (preset key or alias).
        provider: String,
    },
}

/// Dispatch from `main.rs` BEFORE config is loaded (self-contained).
/// The catalog loads from embedded data and file overlays; no runtime
/// config.json is needed.
pub fn run_from_main(action: &ModelsAction) -> anyhow::Result<()> {
    let cat = catalog::current();

    match action {
        ModelsAction::List { provider } => list_models(&cat, provider.as_deref()),
        ModelsAction::Refresh { provider } => refresh_models(&cat, provider),
    }
}

fn list_models(cat: &Catalog, provider: Option<&str>) -> anyhow::Result<()> {
    if let Some(name) = provider {
        let key = cat.canonical_name(name).unwrap_or(name);
        let preset = cat
            .preset(name)
            .ok_or_else(|| anyhow::anyhow!("provider {name:?} not found in catalog"))?;

        let default = preset.default_model.as_deref().unwrap_or("(none)");
        let catalog_scoped = preset.catalog_scoped.unwrap_or(false);

        println!("{key}:");
        println!(
            "  provider_type:    {}",
            preset.provider_type.as_deref().unwrap_or("(none)")
        );
        println!("  default_model:    {default}");
        println!(
            "  models_endpoint:  {}",
            preset.models_endpoint.as_deref().unwrap_or("(none)")
        );
        println!("  catalog_scoped:   {catalog_scoped}");

        let models = cat.doc().models.iter().filter(|(id, _)| {
            if catalog_scoped {
                true
            } else {
                cat.family_of(id) == Some(key)
            }
        });

        println!("  models:");
        let mut count = 0;
        for (id, spec) in models {
            let ctx = spec
                .context
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".into());
            let reason = spec
                .reasoning
                .map(|r| if r { "R" } else { " " })
                .unwrap_or("?");
            println!("    {id}  ctx={ctx}  reasoning={reason}");
            count += 1;
        }
        println!("  ({count} models)");
    } else {
        let mut providers: Vec<_> = cat.doc().providers.keys().collect();
        providers.sort();
        for name in &providers {
            let default = cat.default_model(name).unwrap_or("(none)");
            println!("{name}: default_model={default}");
        }
        println!("  ({} providers)", providers.len());
    }
    Ok(())
}

fn refresh_models(cat: &Catalog, provider: &str) -> anyhow::Result<()> {
    let key = cat.canonical_name(provider).unwrap_or(provider);
    let preset = cat
        .preset(key)
        .ok_or_else(|| anyhow::anyhow!("provider {provider:?} not found in catalog"))?;

    let endpoint = preset.models_endpoint.as_deref().unwrap_or("/models");
    if endpoint.is_empty() {
        anyhow::bail!("provider {provider:?} has no models_endpoint; cannot refresh");
    }

    let base = preset
        .base_url
        .as_deref()
        .unwrap_or("https://api.openai.com/v1");
    eprintln!("Fetching {base}{endpoint} ...");

    let source = OpenAiModelsSource;
    let remote = source
        .list(preset)
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    eprintln!("  received {} models", remote.len());

    let policy = ListingPolicy {
        tool_capable_only: true,
        ..Default::default()
    };
    let models = catalog::models_from_listing(&remote, &policy);
    eprintln!(
        "  {} tool-capable text models ({} filtered out)",
        models.len(),
        remote.len().saturating_sub(models.len()),
    );

    let overlay = overlay_with_models(
        catalog::CatalogDoc {
            schema_version: 1,
            ..Default::default()
        },
        key,
        models,
    );

    let path = catalog::registry::user_catalog_path();
    let src = catalog::FileSource::new(&path);
    src.write_overlay(&overlay)?;
    eprintln!("  written to {}", path.display());
    println!(
        "OK: refreshed {} models for provider {key}",
        overlay.models.len()
    );

    Ok(())
}
