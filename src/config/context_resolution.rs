//! Pure precedence between catalog model facts and the legacy context tables.

use crate::catalog::Catalog;

pub(super) fn preferred_window(
    catalog: &Catalog,
    model: &str,
    legacy: impl FnOnce() -> Option<u64>,
) -> Option<u64> {
    catalog.context_window(model).or_else(legacy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_model_windows_precede_legacy_tables() {
        let catalog = crate::catalog::load_layered(&[&crate::catalog::EmbeddedSource]);
        assert_eq!(
            preferred_window(&catalog, "gpt-6.1-sol", || None),
            Some(1_050_000)
        );
        assert_eq!(
            preferred_window(&catalog, "kimi-k3.1-pro", || None),
            Some(1_048_576)
        );
        assert_eq!(
            preferred_window(&catalog, "legacy-only", || Some(32_768)),
            Some(32_768)
        );
    }
}
