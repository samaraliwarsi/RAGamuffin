//! Shared library for the Ragamuffin GUI and CLI binaries.

pub mod db;
pub mod indexer;
pub mod markdown;
pub mod ollama;
pub mod paths;
pub mod retrieve;
pub mod settings;

pub use paths::{
    current_db, data_dir, db_path_for, migrate_index_to_vault, migrate_legacy_db,
    migrate_legacy_location, vault_local_db,
};
pub use retrieve::retrieve;
