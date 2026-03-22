//! Web render backends for canwas.
//!
//! Three backends implement the same drawing interface, translating
//! [`RenderCommand`]s into platform-native draw calls. The Dioxus component
//! can swap backends at runtime.
//!
//! On **WASM**, [`BackendKind::Wgpu`] uses browser WebGPU via [`canwas_wgpu`].
//! On native builds of this crate, only Canvas2D and HTML DOM are available.

pub mod canvas2d;
pub mod html;

use canwas_core::viewport::Viewport;
use canwas_renderer::{RenderBackend, RenderCommand};

use self::canvas2d::Canvas2dBackend;
use self::html::HtmlBackend;

#[cfg(target_arch = "wasm32")]
use canwas_wgpu::WgpuCanvasBackend;

/// Selector for which rendering backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Canvas2d,
    /// Browser WebGPU (`wgpu`). **WASM only.**
    #[cfg(target_arch = "wasm32")]
    Wgpu,
    HtmlDom,
}

impl Default for BackendKind {
    fn default() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            BackendKind::Wgpu
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            BackendKind::Canvas2d
        }
    }
}

/// Unified web backend that dispatches to the concrete implementation.
pub enum WebBackend {
    Canvas2d(Canvas2dBackend),
    #[cfg(target_arch = "wasm32")]
    Wgpu(WgpuCanvasBackend),
    HtmlDom(HtmlBackend),
}

impl WebBackend {
    pub fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), String> {
        match self {
            Self::Canvas2d(b) => b.begin_frame(viewport).map_err(|e| e.to_string()),
            #[cfg(target_arch = "wasm32")]
            Self::Wgpu(b) => b.begin_frame(viewport).map_err(|e| e.to_string()),
            Self::HtmlDom(b) => b.begin_frame(viewport).map_err(|e| e.to_string()),
        }
    }

    pub fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), String> {
        match self {
            Self::Canvas2d(b) => b.execute(commands).map_err(|e| e.to_string()),
            #[cfg(target_arch = "wasm32")]
            Self::Wgpu(b) => b.execute(commands).map_err(|e| e.to_string()),
            Self::HtmlDom(b) => b.execute(commands).map_err(|e| e.to_string()),
        }
    }

    pub fn end_frame(&mut self) -> Result<(), String> {
        match self {
            Self::Canvas2d(b) => b.end_frame().map_err(|e| e.to_string()),
            #[cfg(target_arch = "wasm32")]
            Self::Wgpu(b) => b.end_frame().map_err(|e| e.to_string()),
            Self::HtmlDom(b) => b.end_frame().map_err(|e| e.to_string()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Canvas2d(b) => b.name(),
            #[cfg(target_arch = "wasm32")]
            Self::Wgpu(b) => b.name(),
            Self::HtmlDom(b) => b.name(),
        }
    }

    pub fn kind(&self) -> BackendKind {
        match self {
            Self::Canvas2d(_) => BackendKind::Canvas2d,
            #[cfg(target_arch = "wasm32")]
            Self::Wgpu(_) => BackendKind::Wgpu,
            Self::HtmlDom(_) => BackendKind::HtmlDom,
        }
    }
}
