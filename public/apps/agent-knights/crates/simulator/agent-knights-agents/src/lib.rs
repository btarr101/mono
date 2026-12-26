//! Integrated seat agent harness: a server-managed seat session loop with
//! in-process tool access (including `search_cards`) and an OpenAI-compatible
//! / DeepSeek chat-completions provider.
//!
//! This crate never depends on the web adapter or concrete store.

pub mod error;
pub mod harness;
pub mod provider;
pub mod session;
pub mod status;
pub mod tools;

pub mod prelude {
    pub use crate::{error::*, harness::*, provider::*, session::*, status::*, tools::*};
}

pub use prelude::*;
