//! MCP adapter exposing simulator services as tools over stdio and Streamable HTTP.
//!
//! Owns request schemas/action parsing; game rules and wire DTO shapes live in
//! `agent-knights-core`/`agent-knights-game`/`agent-knights-wire`, and it never
//! depends on the concrete store.

pub mod auth;
pub mod dto;
pub mod error;
pub mod server;

pub mod prelude {
    pub use crate::{auth::*, dto::*, error::*, server::*};
}

pub use prelude::*;
