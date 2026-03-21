//! # canwas-web
//!
//! Web integration for the canwas infinite canvas engine.
//!
//! Provides two render backends for the browser:
//!
//! - [`backend::WgpuBackend`] — WebGPU-accelerated rendering via `wgpu` onto a `<canvas>`.
//!   Best for: large node counts, GPU effects, pixel-perfect drawing.
//!
//! - [`dom_backend::DomBackend`] — renders using real HTML/SVG DOM elements.
//!   Best for: native text selection, accessibility, CSS styling, embedding
//!   interactive content, and situations where WebGPU isn't available.
//!
//! Both implement [`canwas_renderer::backend::RenderBackend`], so you can swap
//! them without changing any engine or pipeline code.
//!
//! ## Architecture
//!
//! ```text
//! Browser DOM events
//!       │
//!       ▼
//! WebInputHandler  ──►  Command
//!                          │
//!                          ▼
//!                     Canvas::apply()
//!                          │
//!                          ▼
//!                    RenderPipeline
//!                          │
//!                    ┌─────┴─────┐
//!                    ▼           ▼
//!              WgpuBackend  DomBackend
//!                    │           │
//!                    ▼           ▼
//!              WebGPU surf  HTML/SVG DOM
//! ```
//!
//! ## Usage
//!
//! Build with `wasm-pack build --target web` or `cargo build --target wasm32-unknown-unknown`.
//! The `start()` function is the WASM entry point, exported via `wasm_bindgen`.

pub mod backend;
pub mod dom_backend;

#[cfg(target_arch = "wasm32")]
pub mod input;
#[cfg(target_arch = "wasm32")]
pub mod runner;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// WASM entry point — call from JavaScript to boot the canvas.
///
/// Expects a `<canvas>` element with the given ID to exist in the DOM.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn start(canvas_id: &str) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    console_log::init_with_level(log::Level::Info).ok();

    runner::run(canvas_id).await
}
