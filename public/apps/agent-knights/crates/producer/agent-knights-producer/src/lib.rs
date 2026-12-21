//! Producer facade over the recording-only production stages.
//!
//! POC branch: the shared story core and manga route live as modules here
//! (`canon`, `story`, `storyboard`, `qa`, `pipeline`). Never reads simulator
//! runtime state.

pub mod canon;
pub mod pipeline;
pub mod qa;
pub mod story;
pub mod storyboard;
