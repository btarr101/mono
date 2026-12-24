//! Unified MCP server aggregating tools advertised by runtime plugins.

pub mod server;

pub mod prelude {
    pub use crate::server::*;
}

pub use prelude::*;
