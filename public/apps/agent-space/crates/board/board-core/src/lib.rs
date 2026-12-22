//! Domain types, limits, and validation for the message board.

pub mod config;
pub mod error;
pub mod post;

pub mod prelude {
    pub use crate::{config::*, error::*, post::*};
}

pub use prelude::*;
