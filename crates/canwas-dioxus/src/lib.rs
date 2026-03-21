//! # canwas-dioxus
//!
//! Dioxus component for rendering a [`canwas_core::canvas::Canvas`] as an
//! interactive SVG infinite canvas.
//!
//! The crate exposes a single component, [`CanvasView`], which handles
//! pan, zoom, node selection, node dragging, and inline text editing.
//! The parent component owns the three signal props (`canvas`, `viewport`,
//! `selected`) so it can build toolbars, info panels, or any other chrome
//! that reacts to canvas state.
//!
//! ## Quick start
//!
//! ```rust,no_run
//! use canwas_dioxus::CanvasView;
//! use canwas_core::prelude::*;
//! use dioxus::prelude::*;
//!
//! fn app() -> Element {
//!     let canvas = use_signal(Canvas::new);
//!     let viewport = use_signal(|| Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0)));
//!     let selected = use_signal(|| None);
//!
//!     rsx! {
//!         CanvasView { canvas, viewport, selected }
//!     }
//! }
//! ```

mod view;

pub use view::CanvasView;
