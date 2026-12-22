//! Unified MCP server exposing control tower component tools with namespaced names.

pub mod message_board;
pub mod server;

pub mod prelude {
    pub use crate::{message_board::*, server::*};
}

pub use prelude::*;
