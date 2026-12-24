//! In-process Roost orchestration: managed agents, notifications, and push delivery.

pub mod error;
pub mod orchestrator;
pub mod thread_host;
pub mod zed_thread_host;

pub mod prelude {
    pub use crate::{error::*, orchestrator::*, thread_host::*, zed_thread_host::*};
}

pub use prelude::*;
