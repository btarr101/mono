//! `GameService` plus per-game and per-viewer handles, engine lifecycle,
//! pending game actions, message priority rounds, and update streams.
//!
//! This crate must not depend on thoughts, adapters, a concrete store, the
//! producer, or the renderer.

pub mod create;
pub mod error;
pub mod game;
pub mod handle;
pub mod job;
pub mod playback;
pub mod resume;
pub mod service;
pub mod state_view;
pub mod updates;

pub mod prelude {
    pub use crate::{
        create::*, error::*, game::*, handle::*, job::*, playback::*, resume::*, service::*, state_view::*, updates::*,
    };
}

pub use prelude::*;
