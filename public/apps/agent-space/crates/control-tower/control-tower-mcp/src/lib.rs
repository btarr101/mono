//! Unified MCP server exposing control tower component tools with namespaced names.

pub mod server;

pub mod prelude {
    pub use crate::server::*;
}

pub use prelude::*;
