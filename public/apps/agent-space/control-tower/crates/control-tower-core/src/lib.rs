//! Shared configuration for the control tower.

pub mod config;

pub mod prelude {
    pub use crate::config::*;
}

pub use prelude::*;
