//! # canwas
//!
//! The complete infinite canvas toolkit for Rust.
//!
//! This umbrella crate re-exports [`canwas_core`] and [`canwas_renderer`].
//! For most consumers, depending on `canwas` is the simplest way to get started.
//!
//! ## Feature Flags
//!
//! - `renderer` *(default)* — include the render pipeline and backend traits.
//!
//! ## Quick Start
//!
//! ```rust
//! use canwas::prelude::*;
//!
//! let mut canvas = Canvas::new();
//!
//! let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
//!     .position(Vec2::new(200.0, 150.0))
//!     .style(Style::default().with_fill(Color::BLUE))
//!     .build();
//!
//! canvas.apply(Command::InsertNode { node }).unwrap();
//! ```

pub use canwas_core as core;

#[cfg(feature = "renderer")]
pub use canwas_renderer as renderer;

/// Convenience re-exports.
pub mod prelude {
    pub use canwas_core::prelude::*;

    #[cfg(feature = "renderer")]
    pub use canwas_renderer::{RenderBackend, RenderCommand, RenderPipeline};
}
