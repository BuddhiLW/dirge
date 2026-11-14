//! Pure Codex model selection: subscription defaults and catalog aliases.

use crate::catalog::Catalog;

pub(crate) fn resolve_model_name(is_codex: bool, requested: &str, explicit: bool) -> String {
    resolve_with(
        crate::catalog::current_static(),
        super::super::default_model_for("openai"),
        is_codex,
        requested,
        explicit,
    )
}

pub(crate) fn codex_default(
    catalog: &Catalog,
    openai_default: &str,
    is_codex: bool,
    requested: &str,
    explicit: bool,
) -> String {
    if !explicit && is_codex && requested == openai_default {
        catalog.default_model("openai-codex").unwrap_or(requested)
    } else {
        requested
    }
    .to_string()
}

fn resolve_with(
    catalog: &Catalog,
    openai_default: &str,
    is_codex: bool,
    requested: &str,
    explicit: bool,
) -> String {
    let selected = codex_default(catalog, openai_default, is_codex, requested, explicit);
    codex_alias(catalog, is_codex, &selected, explicit)
}

pub(crate) fn codex_alias(
    catalog: &Catalog,
    is_codex: bool,
    requested: &str,
    explicit: bool,
) -> String {
    if is_codex && !explicit {
        catalog
            .resolve_alias("openai-codex", requested)
            .into_owned()
    } else {
        requested.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        crate::catalog::load_layered(&[&crate::catalog::EmbeddedSource])
    }

    #[test]
    fn codex_default_comes_from_the_catalog() {
        assert_eq!(
            codex_default(&catalog(), "gpt-old", true, "gpt-old", false),
            "gpt-6.1-sol"
        );
        assert_eq!(
            codex_default(&catalog(), "gpt-old", true, "gpt-6", false),
            "gpt-6"
        );
    }

    #[test]
    fn codex_aliases_come_from_the_catalog() {
        let catalog = catalog();
        assert_eq!(
            resolve_with(&catalog, "gpt-6.1-sol", true, "gpt-6.1", false),
            "gpt-6.1-sol"
        );
        assert_eq!(
            resolve_with(&catalog, "gpt-6.1-sol", true, "gpt-6", false),
            "gpt-6-sol"
        );
    }

    #[test]
    fn explicit_and_non_codex_names_stay_verbatim() {
        let catalog = catalog();
        assert_eq!(
            resolve_with(&catalog, "gpt-6.1-sol", true, "gpt-6.1", true),
            "gpt-6.1"
        );
        assert_eq!(
            resolve_with(&catalog, "gpt-6.1-sol", false, "gpt-6.1", false),
            "gpt-6.1"
        );
    }
}
