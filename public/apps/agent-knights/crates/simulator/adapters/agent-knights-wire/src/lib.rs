//! Transport-neutral wire contracts shared by the Agent Knights web and MCP
//! adapters: DTOs, agent hints, request builders, and auth/token-leak helpers.
//!
//! Stays free of transport crates (`axum`, `rmcp`, `http`) so both adapters can
//! serialize the same shapes without depending on each other.

pub mod agent;
pub mod http_auth;
pub mod limits;
pub mod requests;
pub mod responses;
pub mod token_leak;

pub mod prelude {
    pub use crate::{agent::*, http_auth::*, limits::*, requests::*, responses::*, token_leak::*};
}

pub use prelude::*;
