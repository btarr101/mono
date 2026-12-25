//! HTTP/SSE browser adapter over simulator services; no concrete store
//! dependency.

mod assets;
pub mod auth;
pub mod cards;
pub mod cookies;
pub mod dto;
pub mod server;
pub mod tts;

pub mod prelude {
    pub use crate::{
        auth::AdminAuth,
        cookies::{CookieConfig, SameSitePolicy},
        dto::*,
        server::{AgentKnightsWeb, AllowedOrigins, WebConfig},
    };
}

pub use prelude::*;
