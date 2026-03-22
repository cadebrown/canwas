//! Single paint path: pipeline → backend. Used by the WASM rAF loop and the native effect.

use canwas_core::canvas::Canvas;
use canwas_core::id::NodeId;
use canwas_core::viewport::Viewport;
use canwas_renderer::pipeline::FrameOptions;
use canwas_renderer::RenderPipeline;
use dioxus::prelude::*;
#[cfg(target_arch = "wasm32")]
use glam::Vec2;

use crate::backend::WebBackend;

/// Per-frame timing and stats, written after each successful paint (throttled on WASM).
#[derive(Debug, Clone, Default)]
pub struct FrameStats {
    /// Time spent in `RenderPipeline::render()` (ms).
    pub pipeline_ms: f64,
    /// Time spent in backend `begin_frame` + `execute` + `end_frame` (ms).
    pub backend_ms: f64,
    /// Number of [`canwas_renderer::RenderCommand`]s in this frame.
    pub command_count: usize,
    /// Human-readable backend identifier.
    pub backend_name: String,
}

pub(crate) fn perf_now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// For WebGPU, align the camera's logical size with the `<canvas>` layout box every frame so the
/// clip transform matches what the browser displays (anti-stretch). Does not write the viewport
/// signal — avoids spurious Dioxus effect reruns.
#[cfg(target_arch = "wasm32")]
pub(crate) fn viewport_for_paint(base: Viewport, backend: &Option<WebBackend>) -> Viewport {
    if let Some(WebBackend::Wgpu(g)) = backend {
        let (w, h) = g.layout_css_pixels();
        if w > 0.0 && h > 0.0 {
            let mut v = base;
            v.screen_size = Vec2::new(w, h);
            return v;
        }
    }
    base
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn viewport_for_paint(base: Viewport, _backend: &Option<WebBackend>) -> Viewport {
    base
}

/// Full frame: cull/LOD → command buffer → backend (`begin_frame` → `execute` → `end_frame`).
///
/// This is the **only** function that should submit GPU/2D/DOM draw work for [`CanvasView`].
pub(crate) fn paint_canvas_frame(
    canvas: &Canvas,
    base_vp: Viewport,
    selected: Option<NodeId>,
    pipeline: &RenderPipeline,
    backend: &mut Option<WebBackend>,
    mut frame_stats: Signal<FrameStats>,
) {
    let _span = tracing::debug_span!(
        "canwas.paint_frame",
        commands = tracing::field::Empty,
        backend = tracing::field::Empty,
    )
    .entered();

    let vp = viewport_for_paint(base_vp, backend);

    let mut opts = FrameOptions::default();
    if let Some(id) = selected {
        opts.selected.insert(id);
    }

    let t0 = perf_now();
    let commands = pipeline.render(canvas, &vp, &opts);
    let t1 = perf_now();

    if let Some(b) = backend.as_mut() {
        match b {
            WebBackend::Canvas2d(c) => c.resize(vp.screen_size.x as f64, vp.screen_size.y as f64),
            #[cfg(target_arch = "wasm32")]
            WebBackend::Wgpu(g) => g.resize(vp.screen_size.x as f64, vp.screen_size.y as f64),
            WebBackend::HtmlDom(h) => h.resize(vp.screen_size.x as f64, vp.screen_size.y as f64),
        }
        let _ = b.begin_frame(&vp);
        let _ = b.execute(&commands);
        let _ = b.end_frame();
    }
    let t2 = perf_now();

    _span.record("commands", commands.len());
    _span.record(
        "backend",
        backend.as_ref().map(|b| b.name()).unwrap_or("<none>"),
    );

    let stats = FrameStats {
        pipeline_ms: t1 - t0,
        backend_ms: t2 - t1,
        command_count: commands.len(),
        backend_name: backend
            .as_ref()
            .map(|b| b.name().to_string())
            .unwrap_or_default(),
    };

    // Updating a Dioxus `Signal` every rAF frame schedules reactive work even if nothing reads it.
    #[cfg(target_arch = "wasm32")]
    {
        use std::sync::atomic::{AtomicU32, Ordering};
        static STATS_TICK: AtomicU32 = AtomicU32::new(0);
        if STATS_TICK.fetch_add(1, Ordering::Relaxed) % 24 == 0 {
            frame_stats.set(stats);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        frame_stats.set(stats);
    }
}
