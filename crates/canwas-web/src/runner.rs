//! WASM application runner: event loop, frame loop, wgpu initialization.
//!
//! Ties together the engine, input handler, render pipeline, and WebGPU backend
//! into a single `requestAnimationFrame`-driven loop.

use crate::backend::WgpuBackend;
use crate::input::{self, DragMode, WebInputHandler};
use canwas_core::canvas::Canvas;
use canwas_core::color::Color;
use canwas_core::events::Command;
use canwas_core::node::{NodeBuilder, NodeContent};
use canwas_core::viewport::Viewport;
use canwas_renderer::backend::RenderBackend;
use canwas_renderer::pipeline::RenderPipeline;
use glam::Vec2;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// Initialize wgpu and start the render loop.
pub async fn run(canvas_id: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let canvas_el = document
        .get_element_by_id(canvas_id)
        .ok_or("canvas element not found")?;
    let canvas: HtmlCanvasElement = canvas_el.dyn_into::<HtmlCanvasElement>()?;

    let width = canvas.client_width() as u32;
    let height = canvas.client_height() as u32;
    canvas.set_width(width);
    canvas.set_height(height);

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..Default::default()
    });

    let surface_target = wgpu::SurfaceTarget::Canvas(canvas.clone());
    let surface = instance
        .create_surface(surface_target)
        .map_err(|e| JsValue::from_str(&format!("surface creation failed: {e}")))?;

    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .map_err(|e| JsValue::from_str(&format!("adapter request failed: {e}")))?;

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .map_err(|e| JsValue::from_str(&format!("device request failed: {e}")))?;

    let surface_caps = surface.get_capabilities(&adapter);
    let format = surface_caps
        .formats
        .iter()
        .find(|f| f.is_srgb())
        .copied()
        .unwrap_or(surface_caps.formats[0]);

    let surface_config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width,
        height,
        present_mode: wgpu::PresentMode::AutoVsync,
        alpha_mode: surface_caps.alpha_modes[0],
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &surface_config);

    let backend = WgpuBackend::new(device, queue, surface, surface_config);
    let input_handler = WebInputHandler::attach(&canvas);
    let render_pipeline = RenderPipeline::new();

    let mut engine = Canvas::new();
    seed_demo_scene(&mut engine);

    let viewport = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(width as f32, height as f32));

    let state = Rc::new(RefCell::new(AppState {
        engine,
        viewport,
        backend,
        render_pipeline,
        input_handler,
        drag: DragMode::None,
        canvas_el: canvas,
    }));

    request_animation_frame(state);

    Ok(())
}

struct AppState {
    engine: Canvas,
    viewport: Viewport,
    backend: WgpuBackend,
    render_pipeline: RenderPipeline,
    input_handler: WebInputHandler,
    drag: DragMode,
    canvas_el: HtmlCanvasElement,
}

fn request_animation_frame(state: Rc<RefCell<AppState>>) {
    let cb = Closure::once(move || {
        tick(&state);
        request_animation_frame(state);
    });

    web_sys::window()
        .unwrap()
        .request_animation_frame(cb.as_ref().unchecked_ref())
        .unwrap();
    cb.forget();
}

fn tick(state: &Rc<RefCell<AppState>>) {
    let mut s = state.borrow_mut();
    let s = &mut *s;

    let width = s.canvas_el.client_width() as u32;
    let height = s.canvas_el.client_height() as u32;
    if width != s.canvas_el.width() || height != s.canvas_el.height() {
        s.canvas_el.set_width(width);
        s.canvas_el.set_height(height);
        s.backend.resize(width, height);
        s.viewport.screen_size = Vec2::new(width as f32, height as f32);
    }

    let actions = s.input_handler.drain();
    let commands = input::process_actions(&actions, &mut s.viewport, &mut s.drag, &s.engine);

    for cmd in commands {
        let _ = s.engine.apply(cmd);
    }

    s.backend.set_viewport(s.viewport.center, s.viewport.zoom);

    let render_cmds = s.render_pipeline.render(&s.engine, &s.viewport);
    let _ = s.backend.begin_frame();
    let _ = s.backend.execute(&render_cmds);
    let _ = s.backend.end_frame();
}

fn seed_demo_scene(canvas: &mut Canvas) {
    let shapes = [
        (
            NodeContent::rect(140.0, 65.0),
            Vec2::new(-180.0, 60.0),
            Color::from_hex(0x3b82f6),
            "canwas-core",
        ),
        (
            NodeContent::rect(140.0, 65.0),
            Vec2::new(0.0, 60.0),
            Color::from_hex(0x8b5cf6),
            "renderer",
        ),
        (
            NodeContent::rect(140.0, 65.0),
            Vec2::new(180.0, 60.0),
            Color::from_hex(0x10b981),
            "canwas-cli",
        ),
        (
            NodeContent::circle(30.0),
            Vec2::new(-240.0, 180.0),
            Color::from_hex(0xf59e0b),
            "R*-tree",
        ),
        (
            NodeContent::circle(30.0),
            Vec2::new(-120.0, 180.0),
            Color::from_hex(0xf59e0b),
            "events",
        ),
        (
            NodeContent::circle(30.0),
            Vec2::new(0.0, 180.0),
            Color::from_hex(0xf59e0b),
            "undo",
        ),
        (
            NodeContent::circle(30.0),
            Vec2::new(120.0, 180.0),
            Color::from_hex(0xf59e0b),
            "LOD",
        ),
        (
            NodeContent::circle(30.0),
            Vec2::new(240.0, 180.0),
            Color::from_hex(0xf59e0b),
            "pipeline",
        ),
    ];

    for (content, pos, color, label) in shapes {
        let node = NodeBuilder::new(content)
            .position(pos)
            .style(
                canwas_core::style::Style::default()
                    .with_fill(color)
                    .with_opacity(0.8),
            )
            .label(label)
            .build();
        let _ = canvas.apply(Command::InsertNode { node });
    }
}
