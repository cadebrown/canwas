//! Native (non-WASM): backend init + paint in one `use_effect` subscription.

use canwas_core::canvas::Canvas;
use canwas_core::id::NodeId;
use canwas_core::viewport::Viewport;
use canwas_renderer::RenderPipeline;
use dioxus::prelude::*;
use wasm_bindgen::JsCast;

use crate::backend::{BackendKind, WebBackend};

use super::paint::{paint_canvas_frame, FrameStats};
use super::DomSurfaceIds;

/// When `backend_kind` or model signals change: (re)init backend if needed, then paint.
pub(crate) fn run_native_effect(
    kind: BackendKind,
    active_kind: &mut Signal<Option<BackendKind>>,
    mut backend: Signal<Option<WebBackend>>,
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
    pipeline: Signal<RenderPipeline>,
    frame_stats: Signal<FrameStats>,
    ids: &DomSurfaceIds,
) {
    let doc = web_sys::window().unwrap().document().unwrap();

    if *active_kind.peek() != Some(kind) {
        if let Some(el) = doc.get_element_by_id(&ids.dom) {
            el.set_inner_html("");
        }

        let new_backend = match kind {
            BackendKind::Canvas2d => doc
                .get_element_by_id(&ids.c2d)
                .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
                .and_then(|ce| {
                    let r = ce.get_bounding_client_rect();
                    let (w, h) = (r.width(), r.height());
                    ce.get_context("2d")
                        .ok()
                        .flatten()
                        .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
                        .map(|c| {
                            WebBackend::Canvas2d(crate::backend::canvas2d::Canvas2dBackend::new(
                                c, w, h,
                            ))
                        })
                }),
            BackendKind::HtmlDom => doc
                .get_element_by_id(&ids.dom)
                .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                .map(|el| {
                    let r = el.get_bounding_client_rect();
                    WebBackend::HtmlDom(crate::backend::html::HtmlBackend::new(
                        el,
                        r.width(),
                        r.height(),
                    ))
                }),
        };

        if let Some(b) = new_backend {
            tracing::info!(target: "canwas.runtime", backend = b.name(), "initialized");
            *backend.write() = Some(b);
        }
        active_kind.set(Some(kind));
    }

    let cvs = canvas.peek();
    let vp = *viewport.peek();
    let sel = *selected.peek();
    let mut b_lock = backend.write();
    paint_canvas_frame(&cvs, vp, sel, &pipeline.peek(), &mut *b_lock, frame_stats);
}
