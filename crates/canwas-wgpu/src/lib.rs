//! WebGPU (`wgpu`) rendering for canwas on **WASM** (browser WebGPU).
//!
//! On non-WASM targets this crate only builds [`tessellate`] (CPU-side command expansion).

pub mod tessellate;

#[cfg(target_arch = "wasm32")]
mod backend;

#[cfg(target_arch = "wasm32")]
pub use backend::{init_from_canvas, WgpuCanvasBackend, WgpuError};
