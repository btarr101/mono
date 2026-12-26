//! Magic: The Gathering domain support: card catalog, card sync, deck
//! import/validation, typed Ironsmith decision mapping, and an engine-driver
//! boundary.
//!
//! This crate must not depend on simulator services, adapters, producer,
//! renderer, or concrete stores.

pub mod cards;
pub mod catalog;
pub mod decision;
pub mod deck;
pub mod engine;
pub mod error;
pub mod event;
pub mod import;
mod naming;
pub mod state;
pub mod sync;

pub mod prelude {
    pub use crate::{cards::*, catalog::*, decision::*, deck::*, engine::*, error::*, event::*, import::*, state::*, sync::*};
}

pub use prelude::*;
