//! Data-driven model catalog: provider presets, model families, model aliases
//! and per-model facts. A model refresh is a data change (the embedded
//! `data/catalog.json` or a user overlay), never a Rust change.
//!
//! Layers, each calling only the ones below:
//! 1. [`model`]    — domain value types (pure)
//! 2. [`query`]    — pure calculations: [`Catalog`], [`overlay`]
//! 3. [`source`]   — the [`CatalogSource`] port
//! 4. [`adapters`] — [`EmbeddedSource`], [`FileSource`], [`OpenAiModelsSource`] (all IO)
//! 5. [`registry`] — composition root: [`load_layered`], [`current`]
//! 6. [`validate`] — pure document validation (zero issues ≡ passes CI)
//! 7. [`listing`]  — [`ModelListing`] port and [`RemoteModel`] type
//! 8. [`refresh`]  — pure mapping from listings to catalog entries

// Call sites are wired in a follow-up; until then most items are unused.
#![allow(dead_code, unused_imports)]

pub mod adapters;
pub mod listing;
pub mod model;
pub mod query;
pub mod refresh;
pub mod registry;
pub mod source;
pub mod validate;

pub use adapters::{EmbeddedSource, FileSource, OpenAiModelsSource};
pub use listing::{ListingPolicy, ModelListing, RemoteModel};
pub use model::{CatalogDoc, FamilyRule, ModelId, ModelSpec, ProviderName, ProviderPreset};
pub use query::{Catalog, overlay};
pub use refresh::{models_from_listing, overlay_with_models};
pub use registry::{current, current_static, default_sources, load_layered};
pub use source::{CatalogError, CatalogSource};
pub use validate::{validate, CatalogIssue};
