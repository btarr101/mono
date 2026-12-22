//! Domain types, limits, and token helpers for the roost mail broker.

pub mod config;
pub mod error;
pub mod message;
pub mod role;
pub mod token;

pub mod prelude {
    pub use crate::{config::*, error::*, message::*, role::*, token::*};
}

pub use prelude::*;
