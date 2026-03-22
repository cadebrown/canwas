//! # canwas-renderer
//!
//! Render backend abstraction for the canwas infinite canvas.
//!
//! This crate defines the [`RenderBackend`] trait and [`RenderCommand`] buffer
//! that decouple the canvas engine from any specific rendering technology.
//!
//! ## Architecture
//!
//! ```text
//! canwas-core (state)
//!     │
//!     ▼
//! RenderPipeline::render()
//!     │ produces
//!     ▼
//! Vec<RenderCommand>
//!     │ consumed by
//!     ▼
//! impl RenderBackend
//!     ├── WebGPU    (future crate)
//!     ├── SVG       (future crate)
//!     ├── TUI       (future crate)
//!     └── Null / Recording  (included — for testing)
//! ```

pub mod backend;
pub mod command;
pub mod lod;
pub mod pipeline;

pub use backend::RenderBackend;
pub use command::{RenderCommand, TextAlign};
pub use lod::{LodLevel, LodPolicy};
pub use pipeline::{FrameOptions, RenderPipeline};
