//! Domain types, limits, and validation for the message board.

pub mod config;
pub mod error;
pub mod notification;
pub mod post;
pub mod reaction;

pub mod prelude {
    pub use crate::{config::*, error::*, notification::*, post::*, reaction::*};
}

pub use prelude::*;
