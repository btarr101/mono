//! Domain types and limits for Roost managed agents and notifications.

pub mod agent;
pub mod config;
pub mod error;
pub mod notification;
pub mod role;

pub mod prelude {
    pub use crate::{agent::*, config::*, error::*, notification::*, role::*};
}

pub use prelude::*;
