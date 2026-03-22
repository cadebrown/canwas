use std::collections::HashSet;

use canwas_core::prelude::*;
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};

// ── Helpers ──────────────────────────────────────────────────────────────────

const SIZES: &[usize] = &[100, 200, 500, 1_000, 2_000, 5_000];

fn make_palette() -> [Color; 6] {
    [
        Color::from_hex(0x6366F1),
        Color::from_hex(0x0EA5E9),
        Color::from_hex(0x14B8A6),
        Color::from_hex(0xF59E0B),
        Color::from_hex(0xF43F5E),
        Color::from_hex(0x8B5CF6),
    ]
}

fn build_nodes(n: usize) -> Vec<Node> {
    let palette = make_palette();
    let cols = (n as f32).sqrt().ceil() as usize;
    (0..n)
        .map(|i| {
            let col = i % cols;
            let row = i / cols;
            let pos = Vec2::new(col as f32 * 80.0, row as f32 * 80.0);
            let color = palette[i % palette.len()];
            match i % 3 {
                0 => NodeBuilder::new(NodeContent::rounded_rect(44.0, 28.0, 4.0))
                    .position(pos)
                    .label(format!("n{i}"))
                    .style(Style::default().with_fill(color))
                    .build(),
                1 => NodeBuilder::new(NodeContent::ellipse(20.0, 16.0))
                    .position(pos)
                    .label(format!("e{i}"))
                    .style(Style::default().with_fill(color))
                    .build(),
                _ => NodeBuilder::new(NodeContent::text(format!("{i}"), 10.0))
                    .position(pos)
                    .style(Style::default().with_fill(color))
                    .build(),
            }
        })
        .collect()
}

fn seeded_canvas(n: usize) -> Canvas {
    let mut canvas = Canvas::new();
    for node in build_nodes(n) {
        let _ = canvas.apply(Command::InsertNode { node });
    }
    canvas
}

fn seeded_canvas_with_edges(n: usize) -> Canvas {
    let mut canvas = Canvas::new();
    let nodes = build_nodes(n);
    let ids: Vec<NodeId> = nodes.iter().map(|n| n.id).collect();
    for node in nodes {
        let _ = canvas.apply(Command::InsertNode { node });
    }
    let cols = (n as f32).sqrt().ceil() as usize;
    let edge_color = Color::from_hex(0x94A3B8);
    for i in 0..n {
        let col = i % cols;
        if col + 1 < cols && i + 1 < n {
            let e = Edge::new(ids[i], ids[i + 1])
                .with_stroke(Stroke::new(edge_color.with_alpha(0.3), 0.8));
            let _ = canvas.apply(Command::InsertEdge { edge: e });
        }
    }
    canvas
}

fn viewport_center(n: usize) -> Viewport {
    let cols = (n as f32).sqrt().ceil();
    let cx = cols * 80.0 / 2.0;
    Viewport::new(Vec2::new(cx, cx), 1.0, Vec2::new(1280.0, 720.0))
}

fn viewport_zoomed_out(n: usize) -> Viewport {
    let cols = (n as f32).sqrt().ceil();
    let cx = cols * 80.0 / 2.0;
    Viewport::new(Vec2::new(cx, cx), 0.1, Vec2::new(1280.0, 720.0))
}

// ═══════════════════════════════════════════════════════════════════════════════
//  SPATIAL INDEX BENCHMARKS
// ═══════════════════════════════════════════════════════════════════════════════

fn bench_insert_nodes(c: &mut Criterion) {
    let mut group = c.benchmark_group("spatial/insert_nodes");
    for &n in SIZES {
        let nodes = build_nodes(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &nodes, |b, nodes| {
            b.iter(|| {
                let mut canvas = Canvas::new();
                for node in nodes.iter().cloned() {
                    let _ = canvas.apply(Command::InsertNode { node });
                }
                canvas.node_count()
            });
        });
    }
    group.finish();
}

fn bench_query_viewport_center(c: &mut Criterion) {
    let mut group = c.benchmark_group("spatial/query_viewport_center");
    for &n in SIZES {
        let canvas = seeded_canvas(n);
        let vp = viewport_center(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.query_viewport(&vp).len());
        });
    }
    group.finish();
}

fn bench_query_viewport_zoomed_out(c: &mut Criterion) {
    let mut group = c.benchmark_group("spatial/query_viewport_zoomed_out");
    for &n in SIZES {
        let canvas = seeded_canvas(n);
        let vp = viewport_zoomed_out(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.query_viewport(&vp).len());
        });
    }
    group.finish();
}

fn bench_hit_test(c: &mut Criterion) {
    let mut group = c.benchmark_group("spatial/hit_test");
    for &n in SIZES {
        let canvas = seeded_canvas(n);
        let cols = (n as f32).sqrt().ceil();
        let center = Vec2::new(cols * 80.0 / 2.0, cols * 80.0 / 2.0);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.hit_test(center).len());
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  NODE MUTATION BENCHMARKS
// ═══════════════════════════════════════════════════════════════════════════════

fn bench_move_node(c: &mut Criterion) {
    let mut group = c.benchmark_group("mutate/move_node");
    for &n in SIZES {
        let nodes = build_nodes(n);
        let target_id = nodes[0].id;
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter_batched(
                || seeded_canvas(n),
                |mut canvas: Canvas| {
                    let t = Transform2D {
                        position: Vec2::new(999.0, 999.0),
                        ..Default::default()
                    };
                    let _ = canvas.apply(Command::UpdateTransform {
                        id: target_id,
                        transform: t,
                    });
                    canvas.node_count()
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn bench_remove_node(c: &mut Criterion) {
    let mut group = c.benchmark_group("mutate/remove_node");
    for &n in SIZES {
        let nodes = build_nodes(n);
        let target_id = nodes[0].id;
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter_batched(
                || seeded_canvas(n),
                |mut canvas: Canvas| {
                    let _ = canvas.apply(Command::RemoveNode { id: target_id });
                    canvas.node_count()
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn bench_undo_redo(c: &mut Criterion) {
    let mut group = c.benchmark_group("mutate/undo_redo");
    for &n in SIZES {
        let nodes = build_nodes(n);
        let target_id = nodes[0].id;
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter_batched(
                || {
                    let mut canvas = seeded_canvas(n);
                    let _ = canvas.apply(Command::UpdateTransform {
                        id: target_id,
                        transform: Transform2D {
                            position: Vec2::new(999.0, 999.0),
                            ..Default::default()
                        },
                    });
                    canvas
                },
                |mut canvas: Canvas| {
                    let _ = canvas.undo();
                    let _ = canvas.redo();
                    canvas.node_count()
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  EDGE & ADJACENCY BENCHMARKS
// ═══════════════════════════════════════════════════════════════════════════════

fn bench_edges_for_node(c: &mut Criterion) {
    let mut group = c.benchmark_group("edge/edges_for_node");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let nodes = build_nodes(n);
        let target_id = nodes[n / 2].id;
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.edges_for_node(target_id).len());
        });
    }
    group.finish();
}

fn bench_visible_edges(c: &mut Criterion) {
    let mut group = c.benchmark_group("edge/visible_edges_center");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_center(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.visible_edges(&vp).len());
        });
    }
    group.finish();
}

fn bench_visible_edges_zoomed_out(c: &mut Criterion) {
    let mut group = c.benchmark_group("edge/visible_edges_zoomed_out");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_zoomed_out(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.visible_edges(&vp).len());
        });
    }
    group.finish();
}

/// Old approach: clone ALL edges, look up endpoints.
fn bench_all_edges_clone(c: &mut Criterion) {
    let mut group = c.benchmark_group("edge/all_edges_clone_BASELINE");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let edges: Vec<Edge> = canvas.edges().cloned().collect();
                let mut count = 0usize;
                for edge in &edges {
                    if canvas.get_node(edge.from).is_some() && canvas.get_node(edge.to).is_some() {
                        count += 1;
                    }
                }
                count
            });
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  RENDER FRAME SIMULATION BENCHMARKS
// ═══════════════════════════════════════════════════════════════════════════════

/// Simulates the OLD per-frame cost: query + clone nodes + clone ALL edges.
fn bench_render_frame_old(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame/old_full_clone");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_center(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let visible: Vec<Node> = canvas.query_viewport(&vp).into_iter().cloned().collect();
                let edges: Vec<Edge> = canvas.edges().cloned().collect();
                let mut edge_lookups = 0usize;
                for edge in &edges {
                    if canvas.get_node(edge.from).is_some() && canvas.get_node(edge.to).is_some() {
                        edge_lookups += 1;
                    }
                }
                (visible.len(), edges.len(), edge_lookups)
            });
        });
    }
    group.finish();
}

/// Simulates the NEW per-frame cost: query + viewport-culled edges, references only.
fn bench_render_frame_new(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame/new_culled_refs");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_center(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let visible: Vec<&Node> = canvas.query_viewport(&vp);
                let visible_ids: HashSet<NodeId> = visible.iter().map(|n| n.id).collect();

                let mut edge_set = HashSet::new();
                let mut edge_count = 0usize;
                for &nid in &visible_ids {
                    for &eid in canvas.edges_for_node(nid) {
                        if edge_set.insert(eid) {
                            if let Some(edge) = canvas.get_edge(eid) {
                                if canvas.get_node(edge.from).is_some()
                                    && canvas.get_node(edge.to).is_some()
                                {
                                    edge_count += 1;
                                }
                            }
                        }
                    }
                }
                (visible.len(), edge_count)
            });
        });
    }
    group.finish();
}

/// Worst case: zoomed out so all nodes visible.
fn bench_render_frame_new_zoomed_out(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame/new_culled_zoomed_out");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_zoomed_out(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let visible: Vec<&Node> = canvas.query_viewport(&vp);
                let visible_ids: HashSet<NodeId> = visible.iter().map(|n| n.id).collect();

                let mut edge_set = HashSet::new();
                let mut edge_count = 0usize;
                for &nid in &visible_ids {
                    for &eid in canvas.edges_for_node(nid) {
                        if edge_set.insert(eid) {
                            if let Some(edge) = canvas.get_edge(eid) {
                                if canvas.get_node(edge.from).is_some()
                                    && canvas.get_node(edge.to).is_some()
                                {
                                    edge_count += 1;
                                }
                            }
                        }
                    }
                }
                (visible.len(), edge_count)
            });
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  SVG STRING BUILDING SIMULATION
// ═══════════════════════════════════════════════════════════════════════════════
//
// canwas-dioxus targets WASM so we can't directly benchmark its emit_* fns.
// Instead we simulate the string-building cost with equivalent format!() work.

fn bench_svg_string_building(c: &mut Criterion) {
    let mut group = c.benchmark_group("svg/string_building");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        let vp = viewport_center(n);
        let zoom = vp.zoom;
        let center = vp.center;
        let screen = vp.screen_size;

        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let visible = canvas.query_viewport(&vp);

                let mut svg = String::with_capacity(16384);
                svg.push_str(&format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">"##,
                    screen.x, screen.y,
                ));

                for node in &visible {
                    let sp = screen / 2.0 + (node.transform.position - center) * zoom;
                    match &node.content {
                        NodeContent::Rect { width, height, corner_radius } => {
                            let tl_x = sp.x - width * zoom / 2.0;
                            let tl_y = sp.y - height * zoom / 2.0;
                            let w = width * zoom;
                            let h = height * zoom;
                            let r = corner_radius * zoom;
                            svg.push_str(&format!(
                                r##"<rect x="{tl_x:.1}" y="{tl_y:.1}" width="{w:.1}" height="{h:.1}" rx="{r:.1}" fill="rgba(255,255,255,0.95)" stroke="rgb(203,213,225)" stroke-width="1.5"/>"##,
                            ));
                            if let Some(label) = &node.label {
                                let fs = (13.0 * zoom).clamp(7.0, 18.0);
                                svg.push_str(&format!(
                                    r##"<text x="{:.1}" y="{:.1}" font-size="{fs:.1}">{label}</text>"##,
                                    sp.x, sp.y,
                                ));
                            }
                        }
                        NodeContent::Ellipse { radius_x, radius_y } => {
                            svg.push_str(&format!(
                                r##"<ellipse cx="{:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" fill="rgba(255,255,255,0.95)"/>"##,
                                sp.x, sp.y, radius_x * zoom, radius_y * zoom,
                            ));
                        }
                        NodeContent::Text { content, font_size, .. } => {
                            let fs = font_size * zoom;
                            svg.push_str(&format!(
                                r##"<text x="{:.1}" y="{:.1}" font-size="{fs:.1}">{content}</text>"##,
                                sp.x, sp.y,
                            ));
                        }
                        _ => {}
                    }
                }

                svg.push_str("</svg>");
                svg.len()
            });
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  SNAPSHOT / PIPELINE
// ═══════════════════════════════════════════════════════════════════════════════

fn bench_snapshot(c: &mut Criterion) {
    let mut group = c.benchmark_group("pipeline/snapshot");
    for &n in SIZES {
        let canvas = seeded_canvas_with_edges(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| canvas.snapshot());
        });
    }
    group.finish();
}

fn bench_bulk_insert_then_query(c: &mut Criterion) {
    let mut group = c.benchmark_group("pipeline/bulk_insert_then_query");
    for &n in SIZES {
        let nodes = build_nodes(n);
        let vp = viewport_center(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let mut canvas = Canvas::new();
                for node in nodes.iter().cloned() {
                    let _ = canvas.apply(Command::InsertNode { node });
                }
                canvas.query_viewport(&vp).len()
            });
        });
    }
    group.finish();
}

// ═══════════════════════════════════════════════════════════════════════════════
//  REGISTRATION
// ═══════════════════════════════════════════════════════════════════════════════

criterion_group!(
    spatial_benches,
    bench_insert_nodes,
    bench_query_viewport_center,
    bench_query_viewport_zoomed_out,
    bench_hit_test,
);

criterion_group!(
    mutate_benches,
    bench_move_node,
    bench_remove_node,
    bench_undo_redo,
);

criterion_group!(
    edge_benches,
    bench_edges_for_node,
    bench_visible_edges,
    bench_visible_edges_zoomed_out,
    bench_all_edges_clone,
);

criterion_group!(
    frame_benches,
    bench_render_frame_old,
    bench_render_frame_new,
    bench_render_frame_new_zoomed_out,
    bench_svg_string_building,
);

criterion_group!(
    pipeline_benches,
    bench_snapshot,
    bench_bulk_insert_then_query,
);

criterion_main!(
    spatial_benches,
    mutate_benches,
    edge_benches,
    frame_benches,
    pipeline_benches,
);
