//! # canwas-core
//!
//! The pure engine crate for the canwas infinite canvas.
//!
//! This crate provides the complete data model, spatial indexing, event system,
//! and state management for an infinite canvas, with **zero rendering dependencies**.
//!
//! ## Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────┐
//! │                     Canvas                       │
//! │  ┌──────────┐  ┌──────────┐  ┌───────────────┐  │
//! │  │  Nodes   │  │  Edges   │  │ SpatialIndex  │  │
//! │  └──────────┘  └──────────┘  └───────────────┘  │
//! │  ┌──────────┐  ┌──────────┐  ┌───────────────┐  │
//! │  │Selection │  │UndoStack │  │   Viewport    │  │
//! │  └──────────┘  └──────────┘  └───────────────┘  │
//! └─────────────────────────────────────────────────┘
//!       ▲  apply(Command) → Vec<Event>
//!       │
//!    Commands are the ONLY way to mutate state.
//! ```
//!
//! ## Quick Start
//!
//! ```rust
//! use canwas_core::prelude::*;
//!
//! let mut canvas = Canvas::new();
//!
//! // Create a rectangle
//! let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
//!     .position(Vec2::new(200.0, 150.0))
//!     .style(Style::default().with_fill(Color::BLUE))
//!     .build();
//!
//! // Apply command — the only way to mutate
//! let events = canvas.apply(Command::InsertNode { node }).unwrap();
//!
//! // Query visible nodes via spatial index
//! let visible = canvas.query_viewport(&Viewport::new(
//!     Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0),
//! ));
//! ```

pub mod canvas;
pub mod color;
pub mod edge;
pub mod error;
pub mod events;
pub mod id;
pub mod node;
pub mod spatial;
pub mod style;
pub mod transform;
pub mod viewport;

/// Convenience re-exports for the most commonly used types.
///
/// ```rust
/// use canwas_core::prelude::*;
/// ```
pub mod prelude {
    pub use crate::canvas::Canvas;
    pub use crate::color::Color;
    pub use crate::edge::{Edge, EdgeRouting, EdgeType};
    pub use crate::error::CanvasError;
    pub use crate::events::{Command, Event};
    pub use crate::id::{EdgeId, NodeId};
    pub use crate::node::{Node, NodeBuilder, NodeContent};
    pub use crate::style::{Fill, Stroke, Style};
    pub use crate::transform::Transform2D;
    pub use crate::viewport::Viewport;
    pub use glam::Vec2;
}
