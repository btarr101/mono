//! HTTP/SSE browser adapter over simulator services; no concrete store
//! dependency.

mod assets;
pub mod auth;
mod cards;
pub mod dto;
pub mod server;

pub mod prelude {
    pub use crate::{auth::AdminAuth, dto::*, server::AgentKnightsWeb};
}

pub use prelude::*;
