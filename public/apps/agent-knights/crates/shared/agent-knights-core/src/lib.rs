//! Shared Agent Knights domain contracts: identifiers, typed errors,
//! seat scope, JWT tokens/claims/verifier, timeline/history contracts, and
//! storage traits.
//!
//! This crate must not depend on simulator, producer, renderer, adapter, or
//! concrete store crates.

pub mod actions;
pub mod error;
pub mod history;
pub mod ids;
pub mod messaging;
pub mod metadata;
pub mod narration;
pub mod pagination;
pub mod roles;
pub mod scope;
pub mod setup;
pub mod state;
pub mod storage;
pub mod timeline;
pub mod tokens;

pub mod prelude {
    pub use crate::{
        actions::*, error::*, history::*, ids::*, messaging::*, metadata::*, narration::*, pagination::*, roles::*, scope::*,
        setup::*, state::*, storage::*, timeline::*, tokens::*,
    };
}

pub use prelude::*;
