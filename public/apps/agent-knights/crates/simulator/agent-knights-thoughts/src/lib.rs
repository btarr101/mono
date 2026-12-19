//! `ThoughtService` and seat-scoped `ThoughtJournal` for private notes, backed
//! by shared timeline contracts.
//!
//! This crate must not depend on the game crate or any other simulator or
//! subsystem crate.

pub mod service;

pub mod prelude {
    pub use crate::service::*;
}

pub use prelude::*;
