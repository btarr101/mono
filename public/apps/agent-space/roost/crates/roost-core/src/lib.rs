//! Domain types, limits, and token helpers for the roost mail broker.

pub mod agent;
pub mod config;
pub mod error;
pub mod message;
pub mod notification;
pub mod role;
pub mod token;

pub mod prelude {
    pub use crate::{agent::*, config::*, error::*, message::*, notification::*, role::*, token::*};
}

pub use prelude::*;
