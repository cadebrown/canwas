//! Interactive infinite canvas — **DOM + input shell** around [`crate::runtime`].
//!
//! Rendering and backend lifecycle live in [`CanvasRuntime`](crate::CanvasRuntime); see
//! `docs/canvas-runtime.md`.

use canwas_core::canvas::Canvas;
use canwas_core::events::Command;
use canwas_core::id::NodeId;
use canwas_core::node::NodeContent;
use canwas_core::viewport::Viewport;
use canwas_renderer::RenderPipeline;
use dioxus::html::input_data::MouseButton;
use dioxus::html::PointerData;
use dioxus::prelude::*;
use glam::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

use crate::backend::{BackendKind, WebBackend};
#[cfg(not(target_arch = "wasm32"))]
use crate::runtime::paint::paint_canvas_frame;
use crate::runtime::{CanvasRuntime, DomSurfaceIds, FrameStats};

// ── Internal state ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Idle,
    Panning {
        start_screen: Vec2,
        start_center: Vec2,
    },
    MovingNode {
        id: NodeId,
        start_screen: Vec2,
        start_pos: Vec2,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct EditState {
    node_id: NodeId,
    text: String,
    screen_pos: Vec2,
    width: f32,
    font_size: f32,
}

// ── Component ────────────────────────────────────────────────────────────────

static CANVAS_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn next_id() -> u32 {
    CANVAS_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Start pan / node drag only for primary mouse button or touch/pen contact.
fn pointer_may_start_drag(pd: &PointerData) -> bool {
    match pd.pointer_type().as_str() {
        "touch" => true,
        _ => matches!(pd.trigger_button(), Some(MouseButton::Primary)),
    }
}

/// An interactive infinite canvas rendered via canwas's render pipeline.
///
/// # Props
///
/// * `canvas`       – the [`Canvas`] state (nodes, edges, undo history)
/// * `viewport`     – current pan/zoom; written by scroll & drag handlers
/// * `selected`     – the currently selected node, if any
/// * `backend_kind` – which rendering backend to use
/// * `frame_stats`  – written after each render with timing info
#[component]
pub fn CanvasView(
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
    backend_kind: Signal<BackendKind>,
    frame_stats: Signal<FrameStats>,
) -> Element {
    let mut drag = use_signal(|| Drag::Idle);
    let mut editing: Signal<Option<EditState>> = use_signal(|| None);

    // Stable element IDs for the three render surfaces
    let base = use_signal(next_id);
    let n = *base.read();
    let id_c2d = format!("canwas-c2d-{n}");
    let id_wgl = format!("canwas-wgl-{n}");
    let id_dom = format!("canwas-dom-{n}");

    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut backend: Signal<Option<WebBackend>> = use_signal(|| None);
    let mut active_kind: Signal<Option<BackendKind>> = use_signal(|| None);
    let pipeline = use_signal(RenderPipeline::new);

    let runtime = use_hook(CanvasRuntime::new);
    #[cfg(target_arch = "wasm32")]
    {
        let rt = runtime.clone();
        use_drop(move || {
            rt.invalidate_in_flight_wgpu();
        });
    }

    let surface_ids = DomSurfaceIds {
        c2d: id_c2d.clone(),
        wgl: id_wgl.clone(),
        dom: id_dom.clone(),
    };

    // WASM: subscribe to `backend_kind` only; paint is owned by [`CanvasRuntime::start_wasm_render_loop`].
    #[cfg(target_arch = "wasm32")]
    {
        let rt = runtime.clone();
        let ids = surface_ids.clone();
        use_effect(move || {
            let kind = *backend_kind.read();
            rt.wasm_apply_backend_kind(&mut active_kind, backend, backend_kind, &ids, kind);
        });
    }

    #[cfg(target_arch = "wasm32")]
    {
        let rt = runtime.clone();
        use_hook(move || {
            rt.start_wasm_render_loop(canvas, viewport, selected, pipeline, backend, frame_stats);
        });
    }

    // Native: model + backend_kind subscription → init + paint in one effect.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let rt = runtime.clone();
        let ids = surface_ids.clone();
        use_effect(move || {
            let kind = *backend_kind.read();
            let _cvs_sub = canvas.read();
            let _vp_sub = viewport.read();
            let _sel_sub = selected.read();
            let _ = editing.read();
            drop(_cvs_sub);
            drop(_vp_sub);
            drop(_sel_sub);
            rt.run_native_paint_effect(
                kind,
                &mut active_kind,
                backend,
                canvas,
                viewport,
                selected,
                pipeline,
                frame_stats,
                &ids,
            );
        });
    }

    // ── Interaction helpers ──────────────────────────────────────────────
    let mut viewport = viewport;
    let mut selected = selected;

    let kind_now = *backend_kind.read();
    let vis_c2d = if kind_now == BackendKind::Canvas2d {
        "visibility:visible;"
    } else {
        "visibility:hidden;"
    };
    let vis_wgpu = {
        #[cfg(target_arch = "wasm32")]
        {
            if kind_now == BackendKind::Wgpu {
                "visibility:visible;"
            } else {
                "visibility:hidden;"
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            "visibility:hidden;"
        }
    };
    let vis_dom = if kind_now == BackendKind::HtmlDom {
        "visibility:visible;"
    } else {
        "visibility:hidden;"
    };

    let edit_overlay = editing.read().as_ref().map(|e| {
        (
            e.screen_pos.x,
            e.screen_pos.y,
            e.width,
            e.font_size,
            e.text.clone(),
        )
    });

    rsx! {
        div {
            style: "position:relative;width:100%;height:100%;overflow:hidden;",

            onmounted: move |evt| async move {
                if let Ok(rect) = evt.data().get_client_rect().await {
                    let (w, h) = (rect.width() as f32, rect.height() as f32);
                    if w > 0.0 && h > 0.0 {
                        viewport.write().screen_size = Vec2::new(w, h);
                    }
                }
            },

            // Surface 1: Canvas2D — must not capture pointers; the overlay handles input.
            canvas {
                id: "{id_c2d}",
                style: "position:absolute;inset:0;width:100%;height:100%;pointer-events:none;{vis_c2d}",
            }

            // Surface 2: WebGPU (`wgpu` / browser WebGPU)
            canvas {
                id: "{id_wgl}",
                style: "position:absolute;inset:0;width:100%;height:100%;pointer-events:none;{vis_wgpu}",
            }

            // Surface 3: HTML DOM
            div {
                id: "{id_dom}",
                style: "position:absolute;inset:0;overflow:hidden;pointer-events:none;{vis_dom}",
            }

            // Interaction layer (always on top). `data-testid` / ARIA for E2E (Playwright, etc.).
            div {
                style: "position:absolute;inset:0;z-index:1;\
                        cursor:grab;user-select:none;touch-action:none;-webkit-user-drag:none;",
                role: "application",
                aria_label: "Infinite canvas — pan, zoom, drag nodes",
                "data-testid": "canwas-interaction",

                ondoubleclick: move |evt| {
                    let sp = canvas_pointer_from_mouse_evt(&evt, &mut viewport);
                    let vp = viewport.read();
                    let wp = s2w(sp, vp.center, vp.zoom, vp.screen_size);
                    let z = vp.zoom;
                    drop(vp);

                    let hit = {
                        let cvs = canvas.read();
                        cvs.hit_test(wp).first().map(|n| (*n).clone())
                    };
                    if let Some(node) = hit {
                        drag.set(Drag::Idle);
                        let (text, width, font_size) = node_edit_info(&node, z);
                        let vp = viewport.read();
                        let screen_pos =
                            w2s(node.transform.position, vp.center, vp.zoom, vp.screen_size);
                        drop(vp);
                        editing.set(Some(EditState {
                            node_id: node.id,
                            text,
                            screen_pos,
                            width,
                            font_size,
                        }));
                        selected.set(Some(node.id));
                    }
                },

                onpointerdown: move |evt| {
                    if editing.read().is_some() {
                        let mut canvas = canvas;
                        commit_edit(&mut editing, &mut canvas);
                        return;
                    }

                    let pd = evt.data();
                    if !pointer_may_start_drag(pd.as_ref()) {
                        return;
                    }

                    let sp = canvas_pointer_from_pointer_evt(&evt, &mut viewport);
                    let vp = viewport.read();
                    let wp = s2w(sp, vp.center, vp.zoom, vp.screen_size);
                    drop(vp);

                    let hit = canvas.read().hit_test(wp).first().map(|n| n.id);
                    if let Some(node_id) = hit {
                        let pos = canvas
                            .read()
                            .get_node(node_id)
                            .unwrap()
                            .transform
                            .position;
                        drag.set(Drag::MovingNode {
                            id: node_id,
                            start_screen: sp,
                            start_pos: pos,
                        });
                        selected.set(Some(node_id));
                        capture_pointer(&evt);
                    } else {
                        let center = viewport.read().center;
                        drag.set(Drag::Panning {
                            start_screen: sp,
                            start_center: center,
                        });
                        selected.set(None);
                        capture_pointer(&evt);
                    }
                },

                onpointermove: move |evt| {
                    let d = *drag.read();
                    let sp = canvas_pointer_from_pointer_evt(&evt, &mut viewport);
                    match d {
                        Drag::Panning {
                            start_screen,
                            start_center,
                        } => {
                            evt.prevent_default();
                            let delta = sp - start_screen;
                            {
                                let mut vp = viewport.write();
                                vp.center = start_center - delta / vp.zoom;
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let cvs = canvas.peek();
                                let vp = *viewport.peek();
                                let sel = *selected.peek();
                                let pl = pipeline.peek();
                                let mut b = backend.write();
                                paint_canvas_frame(&*cvs, vp, sel, &*pl, &mut *b, frame_stats);
                            }
                        }
                        Drag::MovingNode {
                            id,
                            start_screen,
                            start_pos,
                        } => {
                            evt.prevent_default();
                            let z = viewport.read().zoom;
                            let world_delta = (sp - start_screen) / z;
                            let final_pos = start_pos + world_delta;
                            let transform = canvas.read().get_node(id).map(|n| {
                                let mut t = n.transform;
                                t.position = final_pos;
                                t
                            });
                            if let Some(t) = transform {
                                {
                                    let mut c = canvas.write();
                                    let _ = c.apply(Command::UpdateTransform {
                                        id,
                                        transform: t,
                                    });
                                }
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    let cvs = canvas.peek();
                                    let vp = *viewport.peek();
                                    let sel = *selected.peek();
                                    let pl = pipeline.peek();
                                    let mut b = backend.write();
                                    paint_canvas_frame(&*cvs, vp, sel, &*pl, &mut *b, frame_stats);
                                }
                            }
                        }
                        Drag::Idle => {}
                    }
                },

                onpointerup: move |evt| {
                    release_pointer(&evt);
                    drag.set(Drag::Idle);
                },

                onpointercancel: move |evt| {
                    release_pointer(&evt);
                    drag.set(Drag::Idle);
                },

                onlostpointercapture: move |_| {
                    drag.set(Drag::Idle);
                },

                onwheel: move |evt| {
                    evt.prevent_default();
                    let d = evt.data();
                    let dy = d.delta().strip_units().y;
                    let factor = if dy > 0.0 { 0.9 } else { 1.1 };
                    let pivot = canvas_pointer_from_wheel_evt(&evt, &mut viewport);
                    {
                        let mut vp = viewport.write();
                        vp.zoom_toward(pivot, factor);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let cvs = canvas.peek();
                        let vp = *viewport.peek();
                        let sel = *selected.peek();
                        let pl = pipeline.peek();
                        let mut b = backend.write();
                        paint_canvas_frame(&*cvs, vp, sel, &*pl, &mut *b, frame_stats);
                    }
                },
            }

            // Inline text editor overlay
            if let Some((x, y, w, fs, val)) = edit_overlay {
                input {
                    r#type: "text",
                    style: "position:absolute;\
                            left:{x}px;top:{y}px;\
                            transform:translate(-50%,-50%);\
                            width:{w}px;\
                            font-size:{fs}px;\
                            font-family:system-ui,sans-serif;\
                            font-weight:500;\
                            text-align:center;\
                            border:2px solid rgb(99,102,241);\
                            border-radius:4px;\
                            outline:none;\
                            padding:2px 6px;\
                            background:white;\
                            color:rgb(30,41,59);\
                            z-index:20;\
                            box-shadow:0 0 0 3px rgba(99,102,241,0.15);",
                    value: "{val}",
                    autofocus: true,
                    onpointerdown: move |evt| { evt.stop_propagation(); },
                    ondoubleclick: move |evt| { evt.stop_propagation(); },
                    oninput: move |evt| {
                        if let Some(e) = editing.write().as_mut() {
                            e.text = evt.value();
                        }
                    },
                    onkeydown: move |evt| {
                        if evt.key() == Key::Enter {
                            let mut canvas = canvas;
                            commit_edit(&mut editing, &mut canvas);
                        } else if evt.key() == Key::Escape {
                            editing.set(None);
                        }
                    },
                }
            }
        }
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Keep receiving `pointermove` / `pointerup` while dragging even if the cursor leaves the div.
#[cfg(target_arch = "wasm32")]
fn capture_pointer(evt: &Event<PointerData>) {
    use dioxus::web::WebEventExt;
    if let Some(pe) = evt.data().try_as_web_event() {
        let el = pe
            .current_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .or_else(|| {
                pe.target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            });
        if let Some(el) = el {
            let _ = el.set_pointer_capture(pe.pointer_id());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn capture_pointer(_: &Event<PointerData>) {}

#[cfg(target_arch = "wasm32")]
fn release_pointer(evt: &Event<PointerData>) {
    use dioxus::web::WebEventExt;
    if let Some(pe) = evt.data().try_as_web_event() {
        if let Some(t) = pe.current_target() {
            if let Ok(el) = t.dyn_into::<web_sys::Element>() {
                let _ = el.release_pointer_capture(pe.pointer_id());
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn release_pointer(_: &Event<PointerData>) {}

fn w2s(world: Vec2, center: Vec2, zoom: f32, screen: Vec2) -> Vec2 {
    screen / 2.0 + (world - center) * zoom
}

fn s2w(screen_pt: Vec2, center: Vec2, zoom: f32, screen: Vec2) -> Vec2 {
    center + (screen_pt - screen / 2.0) / zoom
}

/// CSS-pixel position inside the interaction layer (`current_target`), and sync [`Viewport::screen_size`]
/// from that element's layout box. Stable for the whole drag under pointer capture — avoids mixing
/// `element_coordinates` with `client − layout_origin` when `onmounted` fills layout late.
#[cfg(target_arch = "wasm32")]
fn canvas_point_from_mouse_event(
    me: &web_sys::MouseEvent,
    viewport: &mut Signal<Viewport>,
) -> Vec2 {
    use wasm_bindgen::JsCast;
    let evt: &web_sys::Event = me.as_ref();
    if let Some(t) = evt.current_target() {
        if let Ok(el) = t.dyn_into::<web_sys::Element>() {
            let r = el.get_bounding_client_rect();
            let w = r.width() as f32;
            let h = r.height() as f32;
            if w > 0.0 && h > 0.0 {
                viewport.write().screen_size = Vec2::new(w, h);
            }
            return Vec2::new(
                (me.client_x() as f64 - r.left()) as f32,
                (me.client_y() as f64 - r.top()) as f32,
            );
        }
    }
    Vec2::new(me.client_x() as f32, me.client_y() as f32)
}

#[cfg(target_arch = "wasm32")]
fn canvas_pointer_from_pointer_evt(
    evt: &Event<PointerData>,
    viewport: &mut Signal<Viewport>,
) -> Vec2 {
    use dioxus::web::WebEventExt;
    if let Some(pe) = evt.data().try_as_web_event() {
        return canvas_point_from_mouse_event(pe.as_ref(), viewport);
    }
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn canvas_pointer_from_pointer_evt(
    evt: &Event<PointerData>,
    _viewport: &mut Signal<Viewport>,
) -> Vec2 {
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

#[cfg(target_arch = "wasm32")]
fn canvas_pointer_from_wheel_evt(evt: &Event<WheelData>, viewport: &mut Signal<Viewport>) -> Vec2 {
    use dioxus::web::WebEventExt;
    if let Some(we) = evt.data().try_as_web_event() {
        return canvas_point_from_mouse_event(we.as_ref(), viewport);
    }
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn canvas_pointer_from_wheel_evt(evt: &Event<WheelData>, _viewport: &mut Signal<Viewport>) -> Vec2 {
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

#[cfg(target_arch = "wasm32")]
fn canvas_pointer_from_mouse_evt(evt: &Event<MouseData>, viewport: &mut Signal<Viewport>) -> Vec2 {
    use dioxus::web::WebEventExt;
    if let Some(me) = evt.data().try_as_web_event() {
        return canvas_point_from_mouse_event(me.as_ref(), viewport);
    }
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn canvas_pointer_from_mouse_evt(evt: &Event<MouseData>, _viewport: &mut Signal<Viewport>) -> Vec2 {
    let d = evt.data();
    Vec2::new(
        d.element_coordinates().x as f32,
        d.element_coordinates().y as f32,
    )
}

fn node_edit_info(node: &canwas_core::node::Node, zoom: f32) -> (String, f32, f32) {
    match &node.content {
        NodeContent::Text {
            content, font_size, ..
        } => {
            let fs = (font_size * zoom).clamp(10.0, 48.0);
            let w = (content.len() as f32 * fs * 0.65 + 40.0).max(120.0);
            (content.clone(), w, fs)
        }
        _ => {
            let label = node.label.clone().unwrap_or_default();
            let shape_width = match &node.content {
                NodeContent::Rect { width, .. } => *width,
                NodeContent::Ellipse { radius_x, .. } => radius_x * 2.0,
                _ => 100.0,
            };
            let w = (shape_width * zoom).max(80.0);
            let fs = (13.0 * zoom).clamp(10.0, 24.0);
            (label, w, fs)
        }
    }
}

fn commit_edit(editing: &mut Signal<Option<EditState>>, canvas: &mut Signal<Canvas>) {
    let Some(e) = editing.write().take() else {
        return;
    };
    let Some(node) = canvas.read().get_node(e.node_id).cloned() else {
        return;
    };

    match &node.content {
        NodeContent::Text {
            font_size,
            font_family,
            ..
        } => {
            let _ = canvas.write().apply(Command::UpdateContent {
                id: e.node_id,
                content: NodeContent::Text {
                    content: e.text,
                    font_size: *font_size,
                    font_family: font_family.clone(),
                    max_width: None,
                },
            });
        }
        _ => {
            let label = if e.text.is_empty() {
                None
            } else {
                Some(e.text)
            };
            let _ = canvas.write().apply(Command::UpdateLabel {
                id: e.node_id,
                label,
            });
        }
    }
}
