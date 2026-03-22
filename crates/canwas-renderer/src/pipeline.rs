//! Render pipeline: transforms canvas state + viewport into render commands.
//!
//! ## Pipeline Stages
//!
//! 1. **Clear** — background fill
//! 2. **Grid** — dot grid based on viewport (single batched command)
//! 3. **Cull edges** — visible edges via adjacency index
//! 4. **Emit edges** — bezier curves, arrowheads, labels
//! 5. **Cull nodes** — spatial index query
//! 6. **LOD** — determine detail level per node (screen-space area)
//! 7. **Sort** — order by z-index for correct layering
//! 8. **Emit nodes** — generate render commands per node
//! 9. **Selection** — highlight selected nodes on top

use std::collections::HashSet;

use canwas_core::canvas::Canvas;
use canwas_core::color::Color;
use canwas_core::edge::{Edge, EdgeRouting, EdgeType};
use canwas_core::id::NodeId;
use canwas_core::node::{Node, NodeContent};
use canwas_core::style::Stroke;
use canwas_core::viewport::Viewport;
use glam::Vec2;

use crate::command::{RenderCommand, TextAlign};
use crate::lod::{DefaultLodPolicy, LodLevel, LodPolicy};

/// Options controlling what the pipeline renders each frame.
pub struct FrameOptions {
    pub selected: HashSet<NodeId>,
    pub show_grid: bool,
    pub background: Color,
    pub selection_color: Color,
    pub grid_color: Color,
}

impl Default for FrameOptions {
    fn default() -> Self {
        Self {
            selected: HashSet::new(),
            show_grid: true,
            // Light but not pure white so the canvas reads as “content” not a blank square.
            background: Color::new(0.88, 0.90, 0.93, 1.0),
            selection_color: Color::from_hex(0x6366F1),
            // High enough contrast to read on `background` (old 0.25 alpha was nearly invisible).
            grid_color: Color::new(0.38, 0.44, 0.52, 0.65),
        }
    }
}

/// Produces a `Vec<RenderCommand>` from canvas state and viewport.
pub struct RenderPipeline {
    lod_policy: Box<dyn LodPolicy>,
}

impl RenderPipeline {
    pub fn new() -> Self {
        Self {
            lod_policy: Box::new(DefaultLodPolicy::default()),
        }
    }

    pub fn with_lod_policy(policy: impl LodPolicy + 'static) -> Self {
        Self {
            lod_policy: Box::new(policy),
        }
    }

    pub fn render(
        &self,
        canvas: &Canvas,
        viewport: &Viewport,
        options: &FrameOptions,
    ) -> Vec<RenderCommand> {
        let mut commands = Vec::with_capacity(256);

        commands.push(RenderCommand::Clear {
            color: options.background,
        });

        // Grid
        if options.show_grid {
            self.emit_grid(viewport, &options.grid_color, &mut commands);
        }

        // Edges (behind nodes)
        let visible_edges = canvas.visible_edges(viewport);
        for edge in &visible_edges {
            self.emit_edge(edge, canvas, &mut commands);
        }

        // Nodes
        let mut visible: Vec<&Node> = canvas.query_viewport(viewport);
        visible.sort_by_key(|n| n.z_index);

        for node in &visible {
            let lod = self.compute_lod(node, viewport);
            if lod == LodLevel::Hidden {
                continue;
            }
            self.emit_node(node, lod, &mut commands);
        }

        // Selection highlights (on top)
        for node in &visible {
            if options.selected.contains(&node.id) {
                self.emit_selection(node, &options.selection_color, &mut commands);
            }
        }

        commands
    }

    fn compute_lod(&self, node: &Node, viewport: &Viewport) -> LodLevel {
        let (min, max) = node.world_bounds();
        let screen_min = viewport.world_to_screen(min);
        let screen_max = viewport.world_to_screen(max);
        let size = screen_max - screen_min;
        let area = size.x.abs() * size.y.abs();
        self.lod_policy.determine(area, viewport.zoom)
    }

    // ── Grid ─────────────────────────────────────────────────────────────

    fn emit_grid(&self, viewport: &Viewport, color: &Color, cmds: &mut Vec<RenderCommand>) {
        let raw = 40.0 / viewport.zoom;
        let mag = 10f32.powf(raw.log10().floor());
        let ratio = raw / mag;
        let step = if ratio > 5.0 {
            10.0
        } else if ratio > 2.0 {
            5.0
        } else {
            2.0
        } * mag;

        let (wmin, wmax) = viewport.world_bounds();

        cmds.push(RenderCommand::DrawGrid {
            spacing: step,
            world_min: wmin,
            world_max: wmax,
            dot_radius: 1.0,
            color: *color,
        });

        cmds.push(RenderCommand::DrawOriginMarker {
            radius: 2.5,
            color: Color::new(0.35, 0.38, 0.90, 0.85),
        });
    }

    // ── Edges ────────────────────────────────────────────────────────────

    fn emit_edge(&self, edge: &Edge, canvas: &Canvas, cmds: &mut Vec<RenderCommand>) {
        let (from_node, to_node) = match (canvas.get_node(edge.from), canvas.get_node(edge.to)) {
            (Some(f), Some(t)) => (f, t),
            _ => return,
        };

        let from_center = from_node.transform.position;
        let to_center = to_node.transform.position;
        let from_pt = node_boundary_point(from_node, to_center);
        let to_pt = node_boundary_point(to_node, from_center);

        let diff = to_pt - from_pt;
        let dist = diff.length();
        if dist < 0.5 {
            return;
        }

        match &edge.routing {
            EdgeRouting::Direct => {
                let normal = Vec2::new(-diff.y, diff.x) / dist;
                let curve = dist * 0.03;
                let ctrl1 = from_pt + diff * 0.3 + normal * curve;
                let ctrl2 = from_pt + diff * 0.7 + normal * curve;
                cmds.push(RenderCommand::DrawCubicBezier {
                    from: from_pt,
                    ctrl1,
                    ctrl2,
                    to: to_pt,
                    stroke: edge.stroke.clone(),
                });
            }
            EdgeRouting::Bezier { control1, control2 } => {
                cmds.push(RenderCommand::DrawCubicBezier {
                    from: from_pt,
                    ctrl1: *control1,
                    ctrl2: *control2,
                    to: to_pt,
                    stroke: edge.stroke.clone(),
                });
            }
            EdgeRouting::Orthogonal => {
                let mid_x = (from_pt.x + to_pt.x) / 2.0;
                let points = vec![
                    from_pt,
                    Vec2::new(mid_x, from_pt.y),
                    Vec2::new(mid_x, to_pt.y),
                    to_pt,
                ];
                cmds.push(RenderCommand::DrawPath {
                    points,
                    closed: false,
                    fill: None,
                    stroke: Some(edge.stroke.clone()),
                });
            }
            EdgeRouting::Waypoints(wps) => {
                let mut points = Vec::with_capacity(wps.len() + 2);
                points.push(from_pt);
                points.extend_from_slice(wps);
                points.push(to_pt);
                cmds.push(RenderCommand::DrawPath {
                    points,
                    closed: false,
                    fill: None,
                    stroke: Some(edge.stroke.clone()),
                });
            }
        }

        // Arrowheads
        let arrow_size = 8.0;
        match edge.edge_type {
            EdgeType::Arrow | EdgeType::Dependency => {
                self.emit_arrowhead(to_pt, from_pt, arrow_size, &edge.stroke.color, cmds);
            }
            EdgeType::Bidirectional => {
                self.emit_arrowhead(to_pt, from_pt, arrow_size, &edge.stroke.color, cmds);
                self.emit_arrowhead(from_pt, to_pt, arrow_size, &edge.stroke.color, cmds);
            }
            EdgeType::Line => {}
        }

        // Edge label
        if let Some(label) = &edge.label {
            let mid = (from_pt + to_pt) / 2.0;
            let fs = 11.0;
            let text_color = Color::from_hex(0x64748B);

            let pad = fs * 0.4;
            let tw = label.len() as f32 * fs * 0.42;
            cmds.push(RenderCommand::DrawRect {
                min: mid - Vec2::new(tw / 2.0 + pad, fs / 2.0 + pad * 0.6),
                max: mid + Vec2::new(tw / 2.0 + pad, fs / 2.0 + pad * 0.6),
                corner_radius: 3.0,
                fill: Some(canwas_core::style::Fill {
                    color: Color::new(0.973, 0.98, 0.988, 0.9),
                }),
                stroke: None,
            });
            cmds.push(RenderCommand::DrawText {
                position: mid,
                content: label.clone(),
                font_size: fs,
                font_family: "system-ui, sans-serif".into(),
                color: text_color,
                align: TextAlign::Center,
            });
        }
    }

    fn emit_arrowhead(
        &self,
        tip: Vec2,
        tail: Vec2,
        size: f32,
        color: &Color,
        cmds: &mut Vec<RenderCommand>,
    ) {
        let dir = (tip - tail).normalize_or_zero();
        let perp = Vec2::new(-dir.y, dir.x);
        let base = tip - dir * size;
        let left = base + perp * size * 0.35;
        let right = base - perp * size * 0.35;

        cmds.push(RenderCommand::DrawPath {
            points: vec![tip, left, right],
            closed: true,
            fill: Some(canwas_core::style::Fill { color: *color }),
            stroke: None,
        });
    }

    // ── Nodes ────────────────────────────────────────────────────────────

    fn emit_node(&self, node: &Node, lod: LodLevel, cmds: &mut Vec<RenderCommand>) {
        let (min, max) = node.world_bounds();
        let center = (min + max) / 2.0;

        if lod == LodLevel::Dot {
            let color = node
                .style
                .fill
                .as_ref()
                .map(|f| f.color)
                .unwrap_or(Color::GRAY);
            cmds.push(RenderCommand::DrawDot {
                center,
                radius: 2.0,
                color,
            });
            return;
        }

        let fill = node.style.fill;
        let stroke = node.style.stroke.clone();

        match &node.content {
            NodeContent::Rect { corner_radius, .. } => {
                cmds.push(RenderCommand::DrawRect {
                    min,
                    max,
                    corner_radius: *corner_radius,
                    fill,
                    stroke,
                });
                if lod == LodLevel::Full {
                    if let Some(label) = &node.label {
                        cmds.push(RenderCommand::DrawText {
                            position: center,
                            content: label.clone(),
                            font_size: 13.0,
                            font_family: "system-ui, sans-serif".into(),
                            color: Color::from_hex(0x1E293B),
                            align: TextAlign::Center,
                        });
                    }
                }
            }
            NodeContent::Ellipse { radius_x, radius_y } => {
                cmds.push(RenderCommand::DrawEllipse {
                    center: node.transform.position,
                    radius: Vec2::new(*radius_x, *radius_y) * node.transform.scale,
                    fill,
                    stroke,
                });
                if lod == LodLevel::Full {
                    if let Some(label) = &node.label {
                        cmds.push(RenderCommand::DrawText {
                            position: node.transform.position,
                            content: label.clone(),
                            font_size: radius_x.min(*radius_y) * 0.4,
                            font_family: "system-ui, sans-serif".into(),
                            color: Color::from_hex(0x1E293B),
                            align: TextAlign::Center,
                        });
                    }
                }
            }
            NodeContent::Line { start, end } => {
                if let Some(s) = stroke {
                    cmds.push(RenderCommand::DrawLine {
                        from: node.transform.transform_point(*start),
                        to: node.transform.transform_point(*end),
                        stroke: s,
                    });
                }
            }
            NodeContent::Path { points, closed } => {
                let world_points: Vec<_> = points
                    .iter()
                    .map(|p| node.transform.transform_point(*p))
                    .collect();
                cmds.push(RenderCommand::DrawPath {
                    points: world_points,
                    closed: *closed,
                    fill,
                    stroke,
                });
            }
            NodeContent::Text {
                content,
                font_size,
                font_family,
                ..
            } if lod == LodLevel::Full => {
                let color = fill.map(|f| f.color).unwrap_or(Color::BLACK);
                cmds.push(RenderCommand::DrawText {
                    position: node.transform.position,
                    content: content.clone(),
                    font_size: *font_size * node.transform.scale.y,
                    font_family: font_family.clone(),
                    color,
                    align: TextAlign::Center,
                });
            }
            NodeContent::Image { source, .. } if lod == LodLevel::Full => {
                let src = match source {
                    canwas_core::node::ImageSource::Url(u) => u.clone(),
                    canwas_core::node::ImageSource::Path(p) => p.clone(),
                    canwas_core::node::ImageSource::Embedded { .. } => "[embedded]".to_string(),
                };
                cmds.push(RenderCommand::DrawImage {
                    min,
                    max,
                    source: src,
                });
            }
            NodeContent::Text { .. } | NodeContent::Image { .. } => {
                cmds.push(RenderCommand::DrawRect {
                    min,
                    max,
                    corner_radius: 0.0,
                    fill,
                    stroke,
                });
            }
            NodeContent::Group => {}
            NodeContent::Frame { clip_content, .. } => {
                if *clip_content {
                    cmds.push(RenderCommand::SetClip { min, max });
                }
                cmds.push(RenderCommand::DrawRect {
                    min,
                    max,
                    corner_radius: 0.0,
                    fill,
                    stroke,
                });
            }
        }
    }

    // ── Selection ────────────────────────────────────────────────────────

    fn emit_selection(&self, node: &Node, color: &Color, cmds: &mut Vec<RenderCommand>) {
        let sel_stroke = Stroke::new(*color, 2.0);
        let (min, max) = node.world_bounds();

        match &node.content {
            NodeContent::Ellipse { radius_x, radius_y } => {
                cmds.push(RenderCommand::DrawEllipse {
                    center: node.transform.position,
                    radius: Vec2::new(*radius_x, *radius_y) * node.transform.scale,
                    fill: None,
                    stroke: Some(sel_stroke),
                });
            }
            _ => {
                let cr = match &node.content {
                    NodeContent::Rect { corner_radius, .. } => *corner_radius,
                    _ => 0.0,
                };
                cmds.push(RenderCommand::DrawRect {
                    min,
                    max,
                    corner_radius: cr,
                    fill: None,
                    stroke: Some(sel_stroke),
                });
            }
        }
    }
}

impl Default for RenderPipeline {
    fn default() -> Self {
        Self::new()
    }
}

// ── Geometry helpers ─────────────────────────────────────────────────────

/// Compute where an edge exits a node's shape boundary toward `toward`.
fn node_boundary_point(node: &Node, toward: Vec2) -> Vec2 {
    let c = node.transform.position;
    let d = toward - c;
    if d.length_squared() < 1e-6 {
        return c;
    }

    match &node.content {
        NodeContent::Rect { width, height, .. } => {
            let (hw, hh) = (width / 2.0, height / 2.0);
            if hw < 1e-6 || hh < 1e-6 {
                return c;
            }
            let tx = if d.x.abs() > 1e-6 {
                hw / d.x.abs()
            } else {
                f32::MAX
            };
            let ty = if d.y.abs() > 1e-6 {
                hh / d.y.abs()
            } else {
                f32::MAX
            };
            c + d * tx.min(ty)
        }
        NodeContent::Ellipse { radius_x, radius_y } => {
            let angle = d.y.atan2(d.x);
            c + Vec2::new(radius_x * angle.cos(), radius_y * angle.sin())
        }
        _ => {
            let (min, max) = node.world_bounds();
            let (hw, hh) = ((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
            if hw < 1e-6 || hh < 1e-6 {
                return c;
            }
            let tx = if d.x.abs() > 1e-6 {
                hw / d.x.abs()
            } else {
                f32::MAX
            };
            let ty = if d.y.abs() > 1e-6 {
                hh / d.y.abs()
            } else {
                f32::MAX
            };
            c + d * tx.min(ty)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canwas_core::events::Command;
    use canwas_core::node::NodeBuilder;

    #[test]
    fn empty_canvas_produces_clear_and_grid() {
        let canvas = Canvas::new();
        let vp = Viewport::default();
        let pipeline = RenderPipeline::new();
        let opts = FrameOptions::default();

        let cmds = pipeline.render(&canvas, &vp, &opts);
        assert!(cmds.len() >= 2);
        assert!(matches!(cmds[0], RenderCommand::Clear { .. }));
        assert!(matches!(cmds[1], RenderCommand::DrawGrid { .. }));
    }

    #[test]
    fn visible_rect_produces_draw_command() {
        let mut canvas = Canvas::new();
        let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .position(Vec2::ZERO)
            .build();
        canvas.apply(Command::InsertNode { node }).unwrap();

        let vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        let pipeline = RenderPipeline::new();
        let opts = FrameOptions::default();
        let cmds = pipeline.render(&canvas, &vp, &opts);

        assert!(cmds
            .iter()
            .any(|c| matches!(c, RenderCommand::DrawRect { .. })));
    }

    #[test]
    fn offscreen_node_not_rendered() {
        let mut canvas = Canvas::new();
        let node = NodeBuilder::new(NodeContent::rect(10.0, 10.0))
            .position(Vec2::new(10000.0, 10000.0))
            .build();
        canvas.apply(Command::InsertNode { node }).unwrap();

        let vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        let pipeline = RenderPipeline::new();
        let opts = FrameOptions::default();
        let cmds = pipeline.render(&canvas, &vp, &opts);

        assert!(!cmds
            .iter()
            .any(|c| matches!(c, RenderCommand::DrawRect { .. })));
    }

    #[test]
    fn selected_node_gets_highlight() {
        let mut canvas = Canvas::new();
        let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .position(Vec2::ZERO)
            .build();
        let id = node.id;
        canvas.apply(Command::InsertNode { node }).unwrap();

        let vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        let pipeline = RenderPipeline::new();
        let mut opts = FrameOptions::default();
        opts.selected.insert(id);
        let cmds = pipeline.render(&canvas, &vp, &opts);

        let rect_count = cmds
            .iter()
            .filter(|c| matches!(c, RenderCommand::DrawRect { .. }))
            .count();
        assert!(rect_count >= 2, "node + selection highlight");
    }
}
