//! `GameService` plus per-game and per-viewer handles, engine lifecycle,
//! pending game actions, message priority rounds, and update streams.
//!
//! This crate must not depend on thoughts, adapters, a concrete store, the
//! producer, or the renderer.
