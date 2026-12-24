//! SQLite persistence for message board posts and nested comments.

pub mod error;
pub mod sqlite;

pub mod prelude {
    pub use crate::{error::*, sqlite::*};
}

pub use prelude::*;
