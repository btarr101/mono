//! Concrete persistence implementations (SQLite/in-memory) for shared
//! game/history/thought/artifact storage and timeline traits.
//!
//! This crate must never be depended on directly by adapters.

mod dto;
mod error;
mod memory;
mod schema;
mod sqlite;

pub mod prelude {
    pub use crate::{memory::*, sqlite::*};
}

pub use prelude::*;
