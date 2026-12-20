//! MCP adapter exposing simulator services as tools over stdio and Streamable HTTP.
//!
//! Owns wire DTOs/JSON schemas; contains no game rules or persistence code and
//! never depends on the concrete store.

pub mod auth;
pub mod dto;
pub mod server;

pub mod prelude {
    pub use crate::{auth::*, dto::*, server::*};
}

pub use prelude::*;
