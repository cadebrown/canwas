//! WASM-only: Dioxus mounts DOM once; pointers use `web_sys`; render uses `requestAnimationFrame`.
//!
//! This avoids Dioxus `Signal` on the hot path (see repo `examples/wgpu-pan-minimal/README.md`).

use std::cell::RefCell;
use std::rc::Rc;

use canwas_core::canvas::Canvas;
use canwas_core::color::Color;
use canwas_core::events::Command;
use canwas_core::node::{NodeBuilder, NodeContent};
use canwas_core::style::Style;
use canwas_core::viewport::Viewport;
use canwas_renderer::pipeline::FrameOptions;
use canwas_renderer::RenderBackend;
use canwas_renderer::RenderPipeline;
use dioxus::prelude::*;
use glam::Vec2;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

struct DemoState {
    backend: Option<canwas_wgpu::WgpuCanvasBackend>,
    host: web_sys::HtmlElement,
    pipeline: RenderPipeline,
    canvas_engine: Canvas,
    viewport: Viewport,
    panning: bool,
    pan_start_screen: Vec2,
    pan_start_center: Vec2,
}

fn local_point(host: &web_sys::HtmlElement, e: &web_sys::PointerEvent) -> Vec2 {
    let r = host.get_bounding_client_rect();
    Vec2::new(
        (e.client_x() as f64 - r.left()) as f32,
        (e.client_y() as f64 - r.top()) as f32,
    )
}

/// A few bright shapes offset from the origin so panning is obvious (not just the grid).
fn seed_demo_content(canvas: &mut Canvas) {
    let shapes = [
        (
            NodeContent::rect(140.0, 90.0),
            Vec2::new(-260.0, -140.0),
            Color::from_hex(0x6366F1),
        ),
        (
            NodeContent::circle(72.0),
            Vec2::new(200.0, -100.0),
            Color::from_hex(0x10B981),
        ),
        (
            NodeContent::rect(100.0, 100.0),
            Vec2::new(-120.0, 160.0),
            Color::from_hex(0xF59E0B),
        ),
        (
            NodeContent::ellipse(85.0, 55.0),
            Vec2::new(240.0, 180.0),
            Color::from_hex(0xEC4899),
        ),
        (
            NodeContent::rect(220.0, 50.0),
            Vec2::new(-40.0, -220.0),
            Color::from_hex(0x3B82F6),
        ),
        (
            NodeContent::circle(40.0),
            Vec2::new(0.0, 0.0),
            Color::from_hex(0x14B8A6),
        ),
    ];
    for (i, (content, pos, fill)) in shapes.into_iter().enumerate() {
        let node = NodeBuilder::new(content)
            .position(pos)
            .z_index(i as i32)
            .style(Style::default().with_fill(fill))
            .build();
        let _ = canvas.apply(Command::InsertNode { node });
    }
}

fn request_frame(f: &Closure<dyn FnMut()>) {
    web_sys::window()
        .expect("window")
        .request_animation_frame(f.as_ref().unchecked_ref())
        .expect("requestAnimationFrame");
}

pub fn run() {
    launch(App);
}

#[component]
fn App() -> Element {
    rsx! {
        style { {CSS} }
        div { class: "page",
            h1 { "wgpu pan minimal" }
            p { class: "hint",
                "Drag on the canvas to pan. Colored rects/circles sit off the origin so motion is obvious. Input path: web_sys + Rc<RefCell> (no Dioxus Signals)."
            }
            div {
                id: "wgpu-pan-host",
                class: "host",
                onmounted: move |_| {
                    spawn_local(async move {
                        if let Err(e) = init_demo().await {
                            web_sys::console::error_1(&format!("init failed: {e}").into());
                        }
                    });
                },
                canvas {
                    id: "wgpu-pan-canvas",
                    class: "fill-canvas",
                }
            }
        }
    }
}

const CSS: &str = r#"
* { box-sizing: border-box; }
body { margin: 0; font-family: system-ui, sans-serif; background: #111; color: #e2e8f0; }
.page { padding: 1rem; }
.hint { max-width: 56rem; line-height: 1.4; color: #94a3b8; }
.host {
  position: relative;
  width: min(920px, 95vw);
  height: min(560px, 70vh);
  margin-top: 1rem;
  background: #1e293b;
  border-radius: 8px;
  touch-action: none;
  user-select: none;
  cursor: grab;
}
.fill-canvas { display: block; width: 100%; height: 100%; }
"#;

async fn init_demo() -> Result<(), String> {
    let doc = web_sys::window()
        .ok_or("no window")?
        .document()
        .ok_or("no document")?;
    let host = doc
        .get_element_by_id("wgpu-pan-host")
        .ok_or("no #wgpu-pan-host")?
        .dyn_into::<web_sys::HtmlElement>()
        .map_err(|_| "host element")?;
    let canvas = doc
        .get_element_by_id("wgpu-pan-canvas")
        .ok_or("no #wgpu-pan-canvas")?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| "canvas element")?;

    let r = host.get_bounding_client_rect();
    let w = (r.width() as f32).max(1.0);
    let h = (r.height() as f32).max(1.0);

    let backend = canwas_wgpu::init_from_canvas(canvas, w, h)
        .await
        .map_err(|e| e.to_string())?;

    let mut canvas_engine = Canvas::new();
    seed_demo_content(&mut canvas_engine);

    let state = Rc::new(RefCell::new(DemoState {
        backend: Some(backend),
        host: host.clone(),
        pipeline: RenderPipeline::new(),
        canvas_engine,
        viewport: Viewport::new(Vec2::ZERO, 1.0, Vec2::new(w, h)),
        panning: false,
        pan_start_screen: Vec2::ZERO,
        pan_start_center: Vec2::ZERO,
    }));

    {
        let st = state.clone();
        let h = host.clone();
        let c: Closure<dyn FnMut(web_sys::Event)> = Closure::new(move |ev: web_sys::Event| {
            let e: web_sys::PointerEvent = ev.unchecked_into();
            if e.button() != 0 {
                return;
            }
            let sp = local_point(&h, &e);
            let mut s = st.borrow_mut();
            s.panning = true;
            s.pan_start_screen = sp;
            s.pan_start_center = s.viewport.center;
            let _ = h.set_pointer_capture(e.pointer_id());
        });
        host.add_event_listener_with_callback("pointerdown", c.as_ref().unchecked_ref())
            .map_err(|e| format!("pointerdown listener: {e:?}"))?;
        c.forget();
    }
    {
        let st = state.clone();
        let h = host.clone();
        let c: Closure<dyn FnMut(web_sys::Event)> = Closure::new(move |ev: web_sys::Event| {
            let mut s = st.borrow_mut();
            if !s.panning {
                return;
            }
            ev.prevent_default();
            let e: &web_sys::PointerEvent = ev.unchecked_ref();
            let sp = local_point(&h, e);
            let z = s.viewport.zoom;
            let delta = sp - s.pan_start_screen;
            s.viewport.center = s.pan_start_center - delta / z;
        });
        host.add_event_listener_with_callback("pointermove", c.as_ref().unchecked_ref())
            .map_err(|e| format!("pointermove listener: {e:?}"))?;
        c.forget();
    }
    {
        let st = state.clone();
        let h = host.clone();
        let c: Closure<dyn FnMut(web_sys::Event)> = Closure::new(move |ev: web_sys::Event| {
            let e: web_sys::PointerEvent = ev.unchecked_into();
            let mut s = st.borrow_mut();
            s.panning = false;
            let _ = h.release_pointer_capture(e.pointer_id());
        });
        host.add_event_listener_with_callback("pointerup", c.as_ref().unchecked_ref())
            .map_err(|e| format!("pointerup listener: {e:?}"))?;
        c.forget();
    }
    {
        let st = state.clone();
        let c: Closure<dyn FnMut(web_sys::Event)> = Closure::new(move |_ev: web_sys::Event| {
            st.borrow_mut().panning = false;
        });
        host.add_event_listener_with_callback("pointercancel", c.as_ref().unchecked_ref())
            .map_err(|e| format!("pointercancel listener: {e:?}"))?;
        c.forget();
    }

    // rAF: RefCell<Option<Closure>> + Rc cycle is intentional (infinite loop; demo only).
    let st_loop = state;
    let slot: Rc<RefCell<Option<Closure<dyn FnMut()>>>> = Rc::new(RefCell::new(None));
    let slot_for_cb = slot.clone();
    *slot.borrow_mut() = Some(Closure::<dyn FnMut()>::new(move || {
        let (w, h, vp, cmds) = {
            let mut s = st_loop.borrow_mut();
            let r = s.host.get_bounding_client_rect();
            let w = (r.width() as f32).max(1.0);
            let h = (r.height() as f32).max(1.0);
            s.viewport.screen_size = Vec2::new(w, h);
            let vp = s.viewport;
            let cmds = s
                .pipeline
                .render(&s.canvas_engine, &vp, &FrameOptions::default());
            (w, h, vp, cmds)
        };
        {
            let mut s = st_loop.borrow_mut();
            if let Some(ref mut backend) = s.backend {
                backend.resize(w as f64, h as f64);
                let _ = backend.begin_frame(&vp);
                let _ = backend.execute(&cmds);
                let _ = backend.end_frame();
            }
        }
        if let Some(cb) = slot_for_cb.borrow().as_ref() {
            request_frame(cb);
        }
    }));

    request_frame(slot.borrow().as_ref().expect("closure just installed"));

    Ok(())
}
