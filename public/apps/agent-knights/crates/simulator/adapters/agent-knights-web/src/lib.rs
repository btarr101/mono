//! HTTP/SSE browser adapter over simulator services; no concrete store
//! dependency.

mod assets;
pub mod dto;
pub mod server;

pub mod prelude {
    pub use crate::{dto::*, server::AgentKnightsWeb};
}

pub use prelude::*;
