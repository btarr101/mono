//! Simulator facade composing the game service, thought service, shared
//! timeline, engine driver, and persistence for controller-driven games.
//!
//! Must not depend on adapters, producer, or renderer.

pub mod error;
pub mod simulator;

pub mod prelude {
    pub use crate::{error::*, simulator::*};
}

pub use prelude::*;
