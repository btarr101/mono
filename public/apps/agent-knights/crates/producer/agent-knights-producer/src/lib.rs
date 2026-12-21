//! Producer facade over the recording-only production stages.
//!
//! POC branch: the shared story core and manga route live as modules here
//! (`canon`, `story`, `storyboard`, `art`, `qa`, `pipeline`) before splitting
//! into stage crates. Never reads simulator runtime state.

pub mod art;
pub mod artgen;
pub mod backends;
pub mod canon;
pub mod cards;
pub mod pipeline;
pub mod qa;
pub mod story;
pub mod storyboard;

pub use backends::google_image;
