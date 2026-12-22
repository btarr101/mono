//! Dashboard HTTP server and embedded single-page UI for the control tower.

pub mod assets;
pub mod web;

pub mod prelude {
    pub use crate::{assets::*, web::*};
}

pub use prelude::*;
