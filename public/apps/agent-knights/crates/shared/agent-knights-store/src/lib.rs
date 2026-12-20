//! Concrete persistence implementations (Postgres/SQLite/in-memory) for shared
//! game/history/thought/artifact storage and timeline traits.
//!
//! This crate must never be depended on directly by adapters.

mod common;
mod dto;
mod error;
mod memory;
mod migrations;
mod postgres;
mod schema;
mod sqlite;

pub mod prelude {
    pub use crate::{memory::*, postgres::*, sqlite::*};
}

pub use prelude::*;
