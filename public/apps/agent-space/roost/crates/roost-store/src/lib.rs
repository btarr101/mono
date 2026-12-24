//! SQLite persistence for roost roles, tokens, messages, and deliveries.

pub mod error;
pub mod sqlite;

pub mod prelude {
    pub use crate::{error::*, sqlite::*};
}

pub use prelude::*;
