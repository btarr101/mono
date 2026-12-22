//! In-process roost broker: roles, tokens, mail delivery, and blocking wake.

pub mod broker;
pub mod error;

pub mod prelude {
    pub use crate::{broker::*, error::*};
}

pub use prelude::*;
