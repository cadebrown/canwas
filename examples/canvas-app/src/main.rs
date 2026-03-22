//! **Minimal** canvas-app for debugging render smoothness.
//!
//! The previous demo (toolbar, stress presets, perf HUD, backend switching) caused extra
//! Dioxus work every frame — e.g. [`FrameStats`] updates from the canvas tick invalidated
//! heavy UI. This build is intentionally bare: one [`CanvasView`], a few shapes, WebGPU only.

#![allow(non_snake_case)]

use canwas_core::color::Color;
use canwas_core::events::Command;
use canwas_core::node::{NodeBuilder, NodeContent};
use canwas_core::prelude::*;
use canwas_core::style::Style;
use canwas_dioxus::{BackendKind, CanvasView, FrameStats};
use dioxus::prelude::*;

fn main() {
    tracing_wasm::set_as_global_default_with_config(
        tracing_wasm::WASMLayerConfigBuilder::new()
            .set_max_level(tracing::Level::INFO)
            .build(),
    );
    launch(App);
}

#[component]
fn App() -> Element {
    let canvas = use_signal(|| {
        let mut c = Canvas::new();
        seed_minimal(&mut c);
        c
    });
    let viewport = use_signal(|| Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0)));
    let selected: Signal<Option<NodeId>> = use_signal(|| None);
    // No runtime switching — avoids tearing down/recreating backends while debugging.
    let backend_kind = use_signal(BackendKind::default);
    let frame_stats = use_signal(FrameStats::default);

    rsx! {
        style { {APP_CSS} }
        div { class: "app",
            CanvasView {
                canvas,
                viewport,
                selected,
                backend_kind,
                frame_stats,
            }
            div { class: "hint",
                "Pan: drag · Zoom: wheel · Nodes: drag · "
                {hint_backend_label()}
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn hint_backend_label() -> &'static str {
    "WebGPU (default)"
}

#[cfg(not(target_arch = "wasm32"))]
fn hint_backend_label() -> &'static str {
    "Canvas 2D (native)"
}

/// A handful of shapes offset from origin — same idea as `wgpu-pan-minimal`, no edges.
fn seed_minimal(canvas: &mut Canvas) {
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

const APP_CSS: &str = r#"
* { margin: 0; padding: 0; box-sizing: border-box; }
html, body { width: 100%; height: 100%; overflow: hidden; font-family: system-ui, sans-serif; }

.app {
    width: 100vw;
    height: 100vh;
    position: relative;
}

.hint {
    position: absolute;
    bottom: 10px;
    left: 50%;
    transform: translateX(-50%);
    padding: 6px 12px;
    font-size: 11px;
    color: #475569;
    background: rgba(255,255,255,0.85);
    border-radius: 8px;
    border: 1px solid rgba(0,0,0,0.06);
    pointer-events: none;
    z-index: 20;
    user-select: none;
}
"#;
