//! Canvas **runtime**: single paint path, WASM rAF loop, backend lifecycle.
//!
//! Dioxus [`crate::view::CanvasView`] is a thin shell (DOM + input). All frame submission goes
//! through [`paint::paint_canvas_frame`]. See `docs/canvas-runtime.md`.

pub(crate) mod paint;

#[cfg(target_arch = "wasm32")]
mod wasm;

#[cfg(not(target_arch = "wasm32"))]
mod native;

pub use paint::FrameStats;

/// DOM element ids for the three draw surfaces (one [`crate::view::CanvasView`] instance).
#[derive(Clone)]
pub(crate) struct DomSurfaceIds {
    pub c2d: String,
    /// Used on WASM for WebGPU surface lookup; unused on native builds.
    #[allow(dead_code)]
    pub wgl: String,
    pub dom: String,
}

/// Owning handle for **auditable** backend lifecycle (WASM WebGPU init generation, future hooks).
///
/// Construct once per [`crate::view::CanvasView`] with [`CanvasRuntime::new`]. On WASM, call
/// `invalidate_in_flight_wgpu` from `use_drop` so async init never completes after unmount.
#[derive(Clone)]
pub struct CanvasRuntime {
    #[cfg(target_arch = "wasm32")]
    wgpu_init_generation: std::rc::Rc<std::cell::Cell<u64>>,
}

impl CanvasRuntime {
    pub fn new() -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            wgpu_init_generation: std::rc::Rc::new(std::cell::Cell::new(0)),
        }
    }

    /// Bump the WebGPU init token so any in-flight `spawn_local` init ignores its result.
    #[cfg(target_arch = "wasm32")]
    pub fn invalidate_in_flight_wgpu(&self) {
        self.bump_wgpu_init_generation();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn bump_wgpu_init_generation(&self) {
        let g = self.wgpu_init_generation.get().wrapping_add(1);
        self.wgpu_init_generation.set(g);
        tracing::debug!(target: "canwas.runtime", gen = g, "wgpu_init_generation bump");
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wgpu_init_generation_value(&self) -> u64 {
        self.wgpu_init_generation.get()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wgpu_init_generation_rc(&self) -> std::rc::Rc<std::cell::Cell<u64>> {
        self.wgpu_init_generation.clone()
    }

    /// Start the continuous rAF loop (WASM only). **Idempotent per view instance** via `use_hook`.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn start_wasm_render_loop(
        &self,
        canvas: dioxus::prelude::Signal<canwas_core::canvas::Canvas>,
        viewport: dioxus::prelude::Signal<canwas_core::viewport::Viewport>,
        selected: dioxus::prelude::Signal<Option<canwas_core::id::NodeId>>,
        pipeline: dioxus::prelude::Signal<canwas_renderer::RenderPipeline>,
        backend: dioxus::prelude::Signal<Option<crate::backend::WebBackend>>,
        frame_stats: dioxus::prelude::Signal<FrameStats>,
    ) {
        wasm::start_render_loop(
            self,
            canvas,
            viewport,
            selected,
            pipeline,
            backend,
            frame_stats,
        );
    }

    /// Apply `backend_kind` from props: init surfaces, spawn WebGPU async if needed.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wasm_apply_backend_kind(
        &self,
        active_kind: &mut dioxus::prelude::Signal<Option<crate::backend::BackendKind>>,
        backend: dioxus::prelude::Signal<Option<crate::backend::WebBackend>>,
        backend_kind: dioxus::prelude::Signal<crate::backend::BackendKind>,
        ids: &DomSurfaceIds,
        kind: crate::backend::BackendKind,
    ) {
        wasm::apply_backend_kind_change(self, active_kind, backend, backend_kind, ids, kind);
    }

    /// Called from [`crate::view::CanvasView`]'s native `use_effect` only.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn run_native_paint_effect(
        &self,
        kind: crate::backend::BackendKind,
        active_kind: &mut dioxus::prelude::Signal<Option<crate::backend::BackendKind>>,
        backend: dioxus::prelude::Signal<Option<crate::backend::WebBackend>>,
        canvas: dioxus::prelude::Signal<canwas_core::canvas::Canvas>,
        viewport: dioxus::prelude::Signal<canwas_core::viewport::Viewport>,
        selected: dioxus::prelude::Signal<Option<canwas_core::id::NodeId>>,
        pipeline: dioxus::prelude::Signal<canwas_renderer::RenderPipeline>,
        frame_stats: dioxus::prelude::Signal<FrameStats>,
        ids: &DomSurfaceIds,
    ) {
        let _ = self;
        native::run_native_effect(
            kind,
            active_kind,
            backend,
            canvas,
            viewport,
            selected,
            pipeline,
            frame_stats,
            ids,
        );
    }
}

impl Default for CanvasRuntime {
    fn default() -> Self {
        Self::new()
    }
}
