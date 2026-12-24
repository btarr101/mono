//! SQLite persistence for Roost managed agents, notifications, and delivery batches.

pub mod error;
pub mod sqlite;

pub mod prelude {
    pub use crate::{error::*, sqlite::*};
}

pub use prelude::*;
