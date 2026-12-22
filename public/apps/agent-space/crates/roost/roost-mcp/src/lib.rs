//! MCP adapter exposing the roost mail broker as tools over stdio.

pub mod dto;
pub mod server;

pub mod prelude {
    pub use crate::{dto::*, server::*};
}

pub use prelude::*;
