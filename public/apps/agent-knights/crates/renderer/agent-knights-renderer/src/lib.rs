//! Renderer facade executing animation timelines and producing video through
//! Blender/FFmpeg backends; consumes timeline/audio artifacts, no story or
//! editorial logic.
//!
//! Also provides a deterministic mock SVG comic preview for storyboard
//! artifacts via [`comic`].

pub mod comic;

pub use comic::{ComicRenderOutput, render_preview, render_preview_with_plates};
