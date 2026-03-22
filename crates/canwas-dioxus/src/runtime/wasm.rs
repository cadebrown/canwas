//! WASM-only: `requestAnimationFrame` render loop + async WebGPU init.
//!
//! See `docs/canvas-runtime.md` for lifecycle rules.

use std::cell::RefCell;
use std::rc::Rc;

use canwas_core::canvas::Canvas;
use canwas_core::id::NodeId;
use canwas_core::viewport::Viewport;
use canwas_renderer::RenderPipeline;
use dioxus::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::backend::{BackendKind, WebBackend};

use super::paint::{paint_canvas_frame, FrameStats};
use super::CanvasRuntime;
use super::DomSurfaceIds;

// ── Dirty fingerprint (skip full paint when idle) ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
struct PaintFingerprint {
    content_epoch: u64,
    /// 0 none, 1 canvas2d, 2 wgpu, 3 dom
    backend_tag: u8,
    selected: Option<NodeId>,
    center_x_bits: u32,
    center_y_bits: u32,
    zoom_bits: u32,
    vp_sw_bits: u32,
    vp_sh_bits: u32,
    layout_w_bits: u32,
    layout_h_bits: u32,
    dpr_bits: u32,
}

fn backend_tag(backend: &Option<WebBackend>) -> u8 {
    match backend {
        None => 0,
        Some(WebBackend::Canvas2d(_)) => 1,
        Some(WebBackend::Wgpu(_)) => 2,
        Some(WebBackend::HtmlDom(_)) => 3,
    }
}

fn try_paint_fingerprint(
    canvas: &Canvas,
    viewport: Viewport,
    selected: Option<NodeId>,
    backend: &Option<WebBackend>,
) -> Option<PaintFingerprint> {
    let tag = backend_tag(backend);
    if tag == 0 {
        return None;
    }
    let (lw, lh) = match backend {
        Some(WebBackend::Wgpu(g)) => g.layout_css_pixels(),
        _ => (viewport.screen_size.x, viewport.screen_size.y),
    };
    let dpr = web_sys::window()
        .map(|w| w.device_pixel_ratio() as f32)
        .unwrap_or(1.0);
    Some(PaintFingerprint {
        content_epoch: canvas.content_epoch(),
        backend_tag: tag,
        selected,
        center_x_bits: viewport.center.x.to_bits(),
        center_y_bits: viewport.center.y.to_bits(),
        zoom_bits: viewport.zoom.to_bits(),
        vp_sw_bits: viewport.screen_size.x.to_bits(),
        vp_sh_bits: viewport.screen_size.y.to_bits(),
        layout_w_bits: lw.to_bits(),
        layout_h_bits: lh.to_bits(),
        dpr_bits: dpr.to_bits(),
    })
}

/// One rAF loop: peek signals → optional paint. **Only** [`paint_canvas_frame`] submits draws.
pub(crate) fn start_render_loop(
    runtime: &CanvasRuntime,
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
    pipeline: Signal<RenderPipeline>,
    mut backend: Signal<Option<WebBackend>>,
    frame_stats: Signal<FrameStats>,
) {
    let _ = runtime; // reserved for future traced runtime id
    let last_paint: Rc<RefCell<Option<PaintFingerprint>>> = Rc::new(RefCell::new(None));
    let last_for_frame = last_paint.clone();

    let slot: Rc<RefCell<Option<Closure<dyn FnMut()>>>> = Rc::new(RefCell::new(None));
    let slot_next = slot.clone();
    *slot.borrow_mut() = Some(Closure::new(move || {
        {
            let _span = tracing::trace_span!("canwas.runtime.raf_tick").entered();
            let cvs = canvas.peek();
            let vp = *viewport.peek();
            let sel = *selected.peek();
            let pl = pipeline.peek();
            let fp_opt = {
                let b_guard = backend.peek();
                try_paint_fingerprint(&*cvs, vp, sel, &*b_guard)
            };

            match fp_opt {
                None => {
                    *last_for_frame.borrow_mut() = None;
                }
                Some(fp) => {
                    if *last_for_frame.borrow() == Some(fp) {
                        tracing::trace!(target: "canwas.runtime", skip_paint = true);
                    } else {
                        *last_for_frame.borrow_mut() = Some(fp);
                        tracing::trace!(target: "canwas.runtime", skip_paint = false);
                        let mut b = backend.write();
                        paint_canvas_frame(&*cvs, vp, sel, &*pl, &mut *b, frame_stats);
                    }
                }
            }
        }
        if let Some(cb) = slot_next.borrow().as_ref() {
            let _ = web_sys::window()
                .expect("window")
                .request_animation_frame(cb.as_ref().unchecked_ref());
        }
    }));

    let slot_borrow = slot.borrow();
    let first = slot_borrow
        .as_ref()
        .expect("raf closure installed")
        .as_ref()
        .unchecked_ref();
    let _ = web_sys::window()
        .expect("window")
        .request_animation_frame(first);
    drop(slot_borrow);

    std::mem::forget(slot);
}

/// Backend switch: sync Canvas2D/DOM; async WebGPU with cooperative cancellation.
///
/// **State machine (informal):** `props.backend_kind` drives transitions. Each switch bumps
/// [`CanvasRuntime::wgpu_init_generation`]; stale async completions must not write `backend`.
pub(crate) fn apply_backend_kind_change(
    runtime: &CanvasRuntime,
    active_kind: &mut Signal<Option<BackendKind>>,
    mut backend: Signal<Option<WebBackend>>,
    backend_kind: Signal<BackendKind>,
    ids: &DomSurfaceIds,
    kind: BackendKind,
) {
    if *active_kind.peek() == Some(kind) {
        return;
    }

    runtime.bump_wgpu_init_generation();
    let init_gen = runtime.wgpu_init_generation_value();

    let doc = web_sys::window().unwrap().document().unwrap();
    if let Some(el) = doc.get_element_by_id(&ids.dom) {
        el.set_inner_html("");
    }

    match kind {
        BackendKind::Wgpu => {
            *backend.write() = None;
            active_kind.set(Some(kind));
            let Some(ce) = doc
                .get_element_by_id(&ids.wgl)
                .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            else {
                tracing::warn!(target: "canwas.runtime", "WebGPU canvas element not found");
                return;
            };
            let r = ce.get_bounding_client_rect();
            let (w, h) = (r.width() as f32, r.height() as f32);
            let gen_live = runtime.wgpu_init_generation_rc();
            let mut backend_sig = backend;
            let backend_kind_sig = backend_kind;

            spawn_local(async move {
                let _span =
                    tracing::debug_span!("canwas.runtime.wgpu_init", gen = init_gen).entered();

                let _ = JsFuture::from(js_sys::Promise::resolve(&JsValue::undefined())).await;

                if gen_live.get() != init_gen {
                    tracing::debug!(target: "canwas.runtime", "wgpu init stale after microtask yield");
                    return;
                }

                match canwas_wgpu::init_from_canvas(ce, w, h).await {
                    Ok(gpu) => {
                        if gen_live.get() != init_gen {
                            tracing::debug!(target: "canwas.runtime", "wgpu init stale after device ready");
                            return;
                        }
                        if *backend_kind_sig.peek() != BackendKind::Wgpu {
                            return;
                        }
                        tracing::info!(target: "canwas.runtime", backend = "wgpu", "initialized");
                        *backend_sig.write() = Some(WebBackend::Wgpu(gpu));
                    }
                    Err(e) => {
                        tracing::warn!(target: "canwas.runtime", error = %e, "WebGPU init failed")
                    }
                }
            });
        }
        BackendKind::Canvas2d | BackendKind::HtmlDom => {
            let new_backend = if kind == BackendKind::Canvas2d {
                doc.get_element_by_id(&ids.c2d)
                    .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
                    .and_then(|ce| {
                        let r = ce.get_bounding_client_rect();
                        let (w, h) = (r.width(), r.height());
                        ce.get_context("2d")
                            .ok()
                            .flatten()
                            .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
                            .map(|c| {
                                WebBackend::Canvas2d(
                                    crate::backend::canvas2d::Canvas2dBackend::new(c, w, h),
                                )
                            })
                    })
            } else {
                doc.get_element_by_id(&ids.dom)
                    .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                    .map(|el| {
                        let r = el.get_bounding_client_rect();
                        WebBackend::HtmlDom(crate::backend::html::HtmlBackend::new(
                            el,
                            r.width(),
                            r.height(),
                        ))
                    })
            };

            if let Some(b) = new_backend {
                tracing::info!(target: "canwas.runtime", backend = b.name(), "initialized");
                *backend.write() = Some(b);
            }
            active_kind.set(Some(kind));
        }
    }
}
