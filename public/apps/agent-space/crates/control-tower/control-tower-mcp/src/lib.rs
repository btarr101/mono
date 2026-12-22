//! Unified MCP server exposing control tower component tools with namespaced names.

pub mod board;
pub mod server;

pub mod prelude {
    pub use crate::{board::*, server::*};
}

pub use prelude::*;
