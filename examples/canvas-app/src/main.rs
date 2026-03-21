//! Canvas demo app — showcases [`canwas_dioxus::CanvasView`] with a toolbar,
//! info panel, and performance monitor.
//!
//! Run with `dx serve` from this directory, or `dx build --release` for a
//! static build served without the Dioxus hot-reload overlay.

#![allow(non_snake_case)]

use canwas_core::edge::{EdgeRouting, EdgeType};
use canwas_core::prelude::*;
use canwas_dioxus::CanvasView;
use dioxus::prelude::*;

/// High-resolution timestamp in milliseconds (via `performance.now()`).
fn perf_now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

const HISTORY_LEN: usize = 60;

/// Rolling frame-time statistics for the performance panel.
#[derive(Clone)]
struct PerfStats {
    samples: Vec<f64>,
    head: usize,
    count: usize,
    render_count: u64,
    last_time: f64,
}

impl Default for PerfStats {
    fn default() -> Self {
        Self {
            samples: vec![0.0; HISTORY_LEN],
            head: 0,
            count: 0,
            render_count: 0,
            last_time: perf_now(),
        }
    }
}

impl PerfStats {
    fn tick(&mut self) {
        let now = perf_now();
        let dt = now - self.last_time;
        self.last_time = now;
        self.render_count += 1;
        if dt > 0.0 && dt < 1000.0 {
            self.samples[self.head] = dt;
            self.head = (self.head + 1) % HISTORY_LEN;
            self.count = (self.count + 1).min(HISTORY_LEN);
        }
    }

    fn last_ms(&self) -> f64 {
        if self.count == 0 {
            return 0.0;
        }
        let idx = (self.head + HISTORY_LEN - 1) % HISTORY_LEN;
        self.samples[idx]
    }

    fn avg_ms(&self) -> f64 {
        if self.count == 0 {
            return 0.0;
        }
        let sum: f64 = self.filled().iter().sum();
        sum / self.count as f64
    }

    fn max_ms(&self) -> f64 {
        self.filled().iter().cloned().fold(0.0_f64, f64::max)
    }

    fn fps(&self) -> f64 {
        let avg = self.avg_ms();
        if avg > 0.0 {
            1000.0 / avg
        } else {
            0.0
        }
    }

    fn filled(&self) -> &[f64] {
        &self.samples[..self.count.min(HISTORY_LEN)]
    }

    fn history(&self) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.count);
        for i in 0..self.count {
            let idx = (self.head + HISTORY_LEN - self.count + i) % HISTORY_LEN;
            out.push(self.samples[idx]);
        }
        out
    }
}

fn main() {
    tracing_wasm::set_as_global_default();
    launch(App);
}

// ── App root ──────────────────────────────────────────────────────────────────

#[component]
fn App() -> Element {
    let canvas = use_signal(|| {
        let mut c = Canvas::new();
        seed_demo(&mut c);
        c
    });
    let viewport = use_signal(|| Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0)));
    let selected: Signal<Option<NodeId>> = use_signal(|| None);
    let node_counter = use_signal(|| 0u32);
    let mut perf = use_signal(PerfStats::default);

    perf.write().tick();

    rsx! {
        style { {APP_CSS} }
        div { class: "app",
            CanvasView { canvas, viewport, selected }
            Toolbar { canvas, viewport, selected, node_counter }
            InfoPanel { canvas, viewport, selected }
            PerfPanel { canvas, viewport, perf }
        }
    }
}

// ── Toolbar ───────────────────────────────────────────────────────────────────

#[component]
fn Toolbar(
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
    node_counter: Signal<u32>,
) -> Element {
    let mut canvas = canvas;
    let mut selected = selected;
    let mut node_counter = node_counter;

    let colors = [
        ("Indigo", Color::from_hex(0x6366F1)),
        ("Sky", Color::from_hex(0x0EA5E9)),
        ("Teal", Color::from_hex(0x14B8A6)),
        ("Amber", Color::from_hex(0xF59E0B)),
        ("Rose", Color::from_hex(0xF43F5E)),
        ("Violet", Color::from_hex(0x8B5CF6)),
    ];

    let spawn_pos = {
        let vp = viewport.read();
        vp.center
    };

    let can_undo = canvas.read().can_undo();
    let can_redo = canvas.read().can_redo();
    let has_selection = selected.read().is_some();

    rsx! {
        div { class: "toolbar",
            div { class: "toolbar-section",
                span { class: "toolbar-label", "Create" }
                button {
                    class: "tool-btn",
                    title: "Add Rectangle",
                    onclick: move |_| {
                        let mut count = node_counter.write();
                        *count += 1;
                        let n = *count;
                        let node = NodeBuilder::new(NodeContent::rounded_rect(120.0, 60.0, 8.0))
                            .label(format!("Note {n}"))
                            .position(spawn_pos + Vec2::new(n as f32 * 10.0, n as f32 * 10.0))
                            .style(Style::default().with_fill(colors[n as usize % colors.len()].1))
                            .build();
                        let id = node.id;
                        let _ = canvas.write().apply(Command::InsertNode { node });
                        selected.set(Some(id));
                    },
                    div { class: "tool-icon", "▭" }
                    "Rect"
                }
                button {
                    class: "tool-btn",
                    title: "Add Ellipse",
                    onclick: move |_| {
                        let mut count = node_counter.write();
                        *count += 1;
                        let n = *count;
                        let node = NodeBuilder::new(NodeContent::ellipse(40.0, 30.0))
                            .label(format!("Ellipse {n}"))
                            .position(spawn_pos + Vec2::new(n as f32 * 10.0, n as f32 * 10.0))
                            .style(Style::default().with_fill(colors[(n as usize + 2) % colors.len()].1))
                            .build();
                        let id = node.id;
                        let _ = canvas.write().apply(Command::InsertNode { node });
                        selected.set(Some(id));
                    },
                    div { class: "tool-icon", "⬭" }
                    "Ellipse"
                }
                button {
                    class: "tool-btn",
                    title: "Add Text",
                    onclick: move |_| {
                        let mut count = node_counter.write();
                        *count += 1;
                        let n = *count;
                        let node = NodeBuilder::new(NodeContent::text(format!("Text {n}"), 16.0))
                            .position(spawn_pos + Vec2::new(n as f32 * 10.0, n as f32 * 10.0))
                            .style(Style::default().with_fill(Color::from_hex(0x334155)))
                            .build();
                        let id = node.id;
                        let _ = canvas.write().apply(Command::InsertNode { node });
                        selected.set(Some(id));
                    },
                    div { class: "tool-icon", "T" }
                    "Text"
                }
            }

            div { class: "toolbar-divider" }

            div { class: "toolbar-section",
                span { class: "toolbar-label", "Edit" }
                button {
                    class: "tool-btn",
                    disabled: !can_undo,
                    title: "Undo",
                    onclick: move |_| { let _ = canvas.write().undo(); },
                    div { class: "tool-icon", "↩" }
                    "Undo"
                }
                button {
                    class: "tool-btn",
                    disabled: !can_redo,
                    title: "Redo",
                    onclick: move |_| { let _ = canvas.write().redo(); },
                    div { class: "tool-icon", "↪" }
                    "Redo"
                }
                button {
                    class: "tool-btn danger",
                    disabled: !has_selection,
                    title: "Delete selected",
                    onclick: move |_| {
                        let id = *selected.read();
                        if let Some(id) = id {
                            let _ = canvas.write().apply(Command::RemoveNode { id });
                            selected.set(None);
                        }
                    },
                    div { class: "tool-icon", "✕" }
                    "Delete"
                }
            }

            div { class: "toolbar-divider" }

            div { class: "toolbar-section",
                span { class: "toolbar-label", "View" }
                button {
                    class: "tool-btn",
                    title: "Zoom In",
                    onclick: move |_| {
                        let mut vp = viewport.write();
                        let mid = vp.screen_size / 2.0;
                        vp.zoom_toward(mid, 1.25);
                    },
                    div { class: "tool-icon", "+" }
                    "Zoom In"
                }
                button {
                    class: "tool-btn",
                    title: "Zoom Out",
                    onclick: move |_| {
                        let mut vp = viewport.write();
                        let mid = vp.screen_size / 2.0;
                        vp.zoom_toward(mid, 0.8);
                    },
                    div { class: "tool-icon", "−" }
                    "Zoom Out"
                }
                button {
                    class: "tool-btn",
                    title: "Reset View",
                    onclick: move |_| {
                        let mut vp = viewport.write();
                        vp.center = Vec2::ZERO;
                        vp.zoom = 1.0;
                    },
                    div { class: "tool-icon", "⟳" }
                    "Reset"
                }
            }
        }
    }
}

// ── Info Panel ────────────────────────────────────────────────────────────────

#[component]
fn InfoPanel(
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
) -> Element {
    let cvs = canvas.read();
    let vp = viewport.read();
    let sel = *selected.read();

    let node_count = cvs.node_count();
    let edge_count = cvs.edge_count();
    let zoom_pct = (vp.zoom * 100.0).round() as i32;
    let cx = vp.center.x;
    let cy = vp.center.y;
    let can_undo = cvs.can_undo();
    let can_redo = cvs.can_redo();

    let sel_info = sel.and_then(|id| cvs.get_node(id)).map(|n| {
        let kind = match &n.content {
            NodeContent::Rect { .. } => "Rect",
            NodeContent::Ellipse { .. } => "Ellipse",
            NodeContent::Text { .. } => "Text",
            NodeContent::Line { .. } => "Line",
            NodeContent::Path { .. } => "Path",
            NodeContent::Image { .. } => "Image",
            NodeContent::Group => "Group",
            NodeContent::Frame { .. } => "Frame",
        };
        let label = n.label.as_deref().unwrap_or("(unlabeled)");
        let pos = n.transform.position;
        (kind.to_string(), label.to_string(), pos)
    });

    drop(cvs);
    drop(vp);

    rsx! {
        div { class: "info-panel",
            div { class: "info-title", "Canvas Info" }
            div { class: "info-grid",
                span { class: "info-key", "Nodes" }
                span { class: "info-val", "{node_count}" }
                span { class: "info-key", "Edges" }
                span { class: "info-val", "{edge_count}" }
                span { class: "info-key", "Zoom" }
                span { class: "info-val", "{zoom_pct}%" }
                span { class: "info-key", "Center" }
                span { class: "info-val mono", "{cx:.0}, {cy:.0}" }
                span { class: "info-key", "Undo" }
                span { class: "info-val",
                    if can_undo { "● available" } else { "○ empty" }
                }
                span { class: "info-key", "Redo" }
                span { class: "info-val",
                    if can_redo { "● available" } else { "○ empty" }
                }
            }

            if let Some((kind, label, pos)) = sel_info {
                div { class: "info-divider" }
                div { class: "info-title", "Selected" }
                div { class: "info-grid",
                    span { class: "info-key", "Type" }
                    span { class: "info-val accent", "{kind}" }
                    span { class: "info-key", "Label" }
                    span { class: "info-val", "{label}" }
                    span { class: "info-key", "Position" }
                    span { class: "info-val mono", "{pos.x:.0}, {pos.y:.0}" }
                }
            }
        }
    }
}

// ── Perf Panel ────────────────────────────────────────────────────────────────

#[component]
fn PerfPanel(
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    perf: Signal<PerfStats>,
) -> Element {
    let stats = perf.read();
    let cvs = canvas.read();
    let vp = viewport.read();

    let visible_count = cvs.query_viewport(&vp).len();
    let total_nodes = cvs.node_count();
    let total_edges = cvs.edge_count();

    let last = stats.last_ms();
    let avg = stats.avg_ms();
    let max = stats.max_ms();
    let fps = stats.fps();
    let renders = stats.render_count;
    let history = stats.history();

    drop(stats);
    drop(cvs);
    drop(vp);

    let sparkline = build_sparkline(&history, 160.0, 32.0);

    let fps_color = if fps >= 55.0 {
        "color: rgb(16,185,129);"
    } else if fps >= 30.0 {
        "color: rgb(245,158,11);"
    } else {
        "color: rgb(244,63,94);"
    };

    rsx! {
        div { class: "perf-panel",
            div { class: "info-title", "Performance" }

            div { class: "perf-sparkline-row",
                div {
                    class: "perf-sparkline",
                    dangerous_inner_html: "{sparkline}",
                }
                div {
                    class: "perf-fps",
                    style: "{fps_color}",
                    span { class: "perf-fps-num", "{fps:.0}" }
                    span { class: "perf-fps-unit", "fps" }
                }
            }

            div { class: "info-grid",
                span { class: "info-key", "Frame" }
                span { class: "info-val mono", "{last:.1} ms" }
                span { class: "info-key", "Avg" }
                span { class: "info-val mono", "{avg:.1} ms" }
                span { class: "info-key", "Peak" }
                span { class: "info-val mono", "{max:.1} ms" }
                span { class: "info-key", "Renders" }
                span { class: "info-val mono", "{renders}" }
            }

            div { class: "info-divider" }

            div { class: "info-grid",
                span { class: "info-key", "Visible" }
                span { class: "info-val",
                    "{visible_count}"
                    span { class: "info-dim", " / {total_nodes}" }
                }
                span { class: "info-key", "Edges" }
                span { class: "info-val", "{total_edges}" }
            }
        }
    }
}

fn build_sparkline(data: &[f64], width: f64, height: f64) -> String {
    if data.is_empty() {
        return format!(
            r##"<svg width="{width}" height="{height}" xmlns="http://www.w3.org/2000/svg"></svg>"##
        );
    }

    let max = data.iter().cloned().fold(1.0_f64, f64::max);
    let n = data.len();
    let step = width / (n.max(2) - 1) as f64;

    let mut points = String::new();
    let mut fill_points = format!("0,{height} ");
    for (i, &v) in data.iter().enumerate() {
        let x = i as f64 * step;
        let y = height - (v / max * (height - 2.0)).min(height - 2.0);
        points.push_str(&format!("{x:.1},{y:.1} "));
        fill_points.push_str(&format!("{x:.1},{y:.1} "));
    }
    fill_points.push_str(&format!("{width},{height}"));

    let target_y = height - (16.67 / max * (height - 2.0)).min(height - 2.0);

    format!(
        r##"<svg width="{width}" height="{height}" xmlns="http://www.w3.org/2000/svg"><polygon points="{fill_points}" fill="rgba(99,102,241,0.08)"/><polyline points="{points}" fill="none" stroke="rgb(99,102,241)" stroke-width="1.2" stroke-linejoin="round"/><line x1="0" y1="{target_y:.1}" x2="{width}" y2="{target_y:.1}" stroke="rgba(16,185,129,0.3)" stroke-width="0.5" stroke-dasharray="3,3"/></svg>"##
    )
}

// ── Demo scene ────────────────────────────────────────────────────────────────

/// Populate the canvas with an architecture diagram used as the demo scene.
fn seed_demo(canvas: &mut Canvas) {
    let indigo = Color::from_hex(0x6366F1);
    let sky = Color::from_hex(0x0EA5E9);
    let teal = Color::from_hex(0x14B8A6);
    let amber = Color::from_hex(0xF59E0B);
    let rose = Color::from_hex(0xF43F5E);
    let violet = Color::from_hex(0x8B5CF6);
    let slate = Color::from_hex(0x64748B);
    let emerald = Color::from_hex(0x10B981);

    let title = NodeBuilder::new(NodeContent::text("canwas", 28.0))
        .position(Vec2::new(0.0, -220.0))
        .style(Style::default().with_fill(indigo))
        .build();

    let subtitle = NodeBuilder::new(NodeContent::text("infinite canvas engine", 14.0))
        .position(Vec2::new(0.0, -190.0))
        .style(Style::default().with_fill(slate))
        .build();

    let core = NodeBuilder::new(NodeContent::rounded_rect(140.0, 60.0, 8.0))
        .label("Core Engine")
        .position(Vec2::new(0.0, -100.0))
        .style(Style::default().with_fill(indigo))
        .build();

    let spatial = NodeBuilder::new(NodeContent::rounded_rect(120.0, 50.0, 8.0))
        .label("Spatial Index")
        .position(Vec2::new(-160.0, 0.0))
        .style(Style::default().with_fill(sky))
        .build();

    let commands = NodeBuilder::new(NodeContent::rounded_rect(120.0, 50.0, 8.0))
        .label("Commands")
        .position(Vec2::new(0.0, 0.0))
        .style(Style::default().with_fill(teal))
        .build();

    let undo = NodeBuilder::new(NodeContent::rounded_rect(120.0, 50.0, 8.0))
        .label("Undo / Redo")
        .position(Vec2::new(160.0, 0.0))
        .style(Style::default().with_fill(amber))
        .build();

    let renderer = NodeBuilder::new(NodeContent::rounded_rect(140.0, 60.0, 8.0))
        .label("Renderer")
        .position(Vec2::new(-80.0, 110.0))
        .style(Style::default().with_fill(violet))
        .build();

    let dioxus_node = NodeBuilder::new(NodeContent::rounded_rect(140.0, 60.0, 8.0))
        .label("Dioxus UI")
        .position(Vec2::new(80.0, 110.0))
        .style(Style::default().with_fill(rose))
        .build();

    let app = NodeBuilder::new(NodeContent::ellipse(55.0, 55.0))
        .label("App")
        .position(Vec2::new(0.0, 220.0))
        .style(Style::default().with_fill(emerald))
        .build();

    let ids = [
        core.id,
        spatial.id,
        commands.id,
        undo.id,
        renderer.id,
        dioxus_node.id,
        app.id,
    ];

    let _ = canvas.apply(Command::InsertNode { node: title });
    let _ = canvas.apply(Command::InsertNode { node: subtitle });
    let _ = canvas.apply(Command::InsertNode { node: core });
    let _ = canvas.apply(Command::InsertNode { node: spatial });
    let _ = canvas.apply(Command::InsertNode { node: commands });
    let _ = canvas.apply(Command::InsertNode { node: undo });
    let _ = canvas.apply(Command::InsertNode { node: renderer });
    let _ = canvas.apply(Command::InsertNode { node: dioxus_node });
    let _ = canvas.apply(Command::InsertNode { node: app });

    let edge_color = Color::from_hex(0x94A3B8);

    for (from, to, label) in [
        (ids[0], ids[1], "R*-tree"),
        (ids[0], ids[2], "apply()"),
        (ids[0], ids[3], "stack"),
        (ids[4], ids[6], "SVG"),
        (ids[5], ids[6], "Dioxus"),
    ] {
        let e = Edge::new(from, to)
            .with_label(label)
            .with_stroke(Stroke::new(edge_color, 1.5))
            .with_edge_type(EdgeType::Arrow);
        let _ = canvas.apply(Command::InsertEdge { edge: e });
    }

    for (from, to) in [
        (ids[1], ids[4]),
        (ids[2], ids[4]),
        (ids[2], ids[5]),
        (ids[3], ids[5]),
    ] {
        let e = Edge::new(from, to)
            .with_stroke(Stroke::new(edge_color.with_alpha(0.4), 1.0))
            .with_edge_type(EdgeType::Line)
            .with_routing(EdgeRouting::Direct);
        let _ = canvas.apply(Command::InsertEdge { edge: e });
    }
}

// ── Styles ────────────────────────────────────────────────────────────────────

const APP_CSS: &str = r#"
* { margin: 0; padding: 0; box-sizing: border-box; }
html, body { width: 100%; height: 100%; overflow: hidden; font-family: system-ui, -apple-system, sans-serif; }

.app {
    width: 100vw;
    height: 100vh;
    position: relative;
}

/* ── Toolbar ──────────────────────────────────────────────────── */
.toolbar {
    position: absolute;
    top: 12px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 4px;
    background: rgba(255,255,255,0.92);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(0,0,0,0.08);
    border-radius: 12px;
    padding: 6px 10px;
    box-shadow: 0 2px 12px rgba(0,0,0,0.06);
    z-index: 10;
}
.toolbar-section {
    display: flex;
    align-items: center;
    gap: 2px;
}
.toolbar-label {
    font-size: 10px;
    font-weight: 600;
    color: #94a3b8;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 0 6px;
    user-select: none;
}
.toolbar-divider {
    width: 1px;
    height: 28px;
    background: rgba(0,0,0,0.08);
    margin: 0 4px;
}
.tool-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    padding: 6px 10px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: #475569;
    font-size: 9px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.15s, color 0.15s;
    user-select: none;
}
.tool-btn:hover:not(:disabled) {
    background: rgba(99,102,241,0.08);
    color: #6366f1;
}
.tool-btn:active:not(:disabled) {
    background: rgba(99,102,241,0.15);
}
.tool-btn:disabled {
    opacity: 0.35;
    cursor: default;
}
.tool-btn.danger:hover:not(:disabled) {
    background: rgba(244,63,94,0.08);
    color: #f43f5e;
}
.tool-icon {
    font-size: 16px;
    line-height: 1;
}

/* ── Info Panel ───────────────────────────────────────────────── */
.info-panel {
    position: absolute;
    bottom: 12px;
    left: 12px;
    width: 200px;
    background: rgba(255,255,255,0.92);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(0,0,0,0.08);
    border-radius: 12px;
    padding: 12px 14px;
    box-shadow: 0 2px 12px rgba(0,0,0,0.06);
    z-index: 10;
    font-size: 12px;
}
.info-title {
    font-size: 10px;
    font-weight: 700;
    color: #94a3b8;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    margin-bottom: 8px;
    user-select: none;
}
.info-grid {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 3px 10px;
    align-items: baseline;
}
.info-key {
    color: #94a3b8;
    font-size: 11px;
    user-select: none;
}
.info-val {
    color: #334155;
    font-size: 11px;
    font-weight: 500;
    text-align: right;
}
.info-val.mono {
    font-family: ui-monospace, monospace;
    font-size: 10px;
}
.info-val.accent {
    color: #6366f1;
}
.info-divider {
    height: 1px;
    background: rgba(0,0,0,0.06);
    margin: 10px 0;
}
.info-dim {
    color: #94a3b8;
    font-weight: 400;
}

/* ── Perf Panel ──────────────────────────────────────────────── */
.perf-panel {
    position: absolute;
    bottom: 12px;
    right: 12px;
    width: 220px;
    background: rgba(255,255,255,0.92);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(0,0,0,0.08);
    border-radius: 12px;
    padding: 12px 14px;
    box-shadow: 0 2px 12px rgba(0,0,0,0.06);
    z-index: 10;
    font-size: 12px;
}
.perf-sparkline-row {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    margin-bottom: 10px;
}
.perf-sparkline {
    flex: 1;
    height: 32px;
    overflow: hidden;
    border-radius: 4px;
    background: rgba(248,250,252,0.6);
}
.perf-fps {
    text-align: right;
    line-height: 1;
}
.perf-fps-num {
    font-size: 22px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
}
.perf-fps-unit {
    font-size: 10px;
    font-weight: 500;
    opacity: 0.6;
    margin-left: 2px;
}
"#;
