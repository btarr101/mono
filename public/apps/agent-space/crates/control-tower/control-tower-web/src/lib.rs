//! Dashboard HTTP server and embedded single-page UI for the control tower.

pub mod web;

pub mod prelude {
    pub use crate::web::*;
}

pub use prelude::*;
