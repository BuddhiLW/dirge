//! Data-driven model catalog: provider presets, model families, model aliases
//! and per-model facts. A model refresh is a data change (the embedded
//! `data/catalog.json` or a user overlay), never a Rust change.
//!
//! Layers, each calling only the ones below:
//! 1. [`model`]    — domain value types (pure)
//! 2. [`query`]    — pure calculations: [`Catalog`], [`overlay`]
//! 3. [`source`]   — the [`CatalogSource`] port
//! 4. [`adapters`] — [`EmbeddedSource`], [`FileSource`] (all IO)
//! 5. [`registry`] — composition root: [`load_layered`], [`current`]

// Call sites are wired in a follow-up; until then most items are unused.
#![allow(dead_code, unused_imports)]

pub mod adapters;
pub mod model;
pub mod query;
pub mod registry;
pub mod source;

pub use adapters::{EmbeddedSource, FileSource};
pub use model::{CatalogDoc, FamilyRule, ModelId, ModelSpec, ProviderName, ProviderPreset};
pub use query::{Catalog, overlay};
pub use registry::{current, current_static, default_sources, load_layered};
pub use source::{CatalogError, CatalogSource};
