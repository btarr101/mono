//! Transport-independent Agent Knights tool operations: request/response DTOs,
//! viewer/seat/search tool behavior, and typed tool errors shared by the MCP
//! adapter and the integrated agent harness.
//!
//! Admin-only game lifecycle tools (create/resume/export) remain in the adapter
//! layer; this crate owns the per-seat and public tool surface.

pub mod dto;
pub mod error;
pub mod service;

pub mod prelude {
    pub use crate::{dto::*, error::*, service::*};
}

pub use prelude::*;
