//! # canwas-dioxus
//!
//! Dioxus components for the canwas infinite canvas engine.
//!
//! - **[`CanvasView`]** — DOM + pointer/text shell.
//! - **[`CanvasRuntime`]** — backend lifecycle + (on WASM) the single `requestAnimationFrame` loop;
//!   all draws go through one internal paint function (see `docs/canvas-runtime.md` in this crate).
//!
//! Backends: Canvas 2D, WebGPU (`wgpu` on WASM), or HTML DOM.

pub mod backend;
mod runtime;
mod view;

pub use backend::BackendKind;
pub use runtime::{CanvasRuntime, FrameStats};
pub use view::CanvasView;
