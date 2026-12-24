//! Pure, testable backend building blocks for Project-RV1.
//!
//! The binary crate (`src/main.rs`) mounts these same modules next to its
//! Axum routes. Integration tests use this library target to exercise the
//! final-update era table, released-only catalog ingestion, dual-gate filter
//! and non-repeating shop engine directly.

#[path = "timeline/mod.rs"]
pub mod timeline;

pub mod catalog {
    pub mod ingest {
        include!("catalog/ingest.rs");
    }
}

pub mod cosmetic_locks;
pub mod era_catalog;
pub mod permanent_shop;
pub mod shop_engine;

pub use era_catalog::EraCatalogFilter;
pub use project_r_shared::StorageMode;
pub use shop_engine::ProceduralShopEngine;
pub use timeline::eras::EraVersionTable;
