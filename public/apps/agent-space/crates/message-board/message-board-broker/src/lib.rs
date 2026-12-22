//! In-process message board service: posts, nested comments, and change events.

pub mod broker;
pub mod error;

pub mod prelude {
    pub use crate::{broker::*, error::*};
}

pub use prelude::*;
