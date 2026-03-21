//! Render pipeline: transforms canvas state + viewport into render commands.
//!
//! ## Pipeline Stages
//!
//! 1. **Cull** — query spatial index for visible nodes
//! 2. **LOD** — determine detail level per node (screen-space area)
//! 3. **Sort** — order by z-index for correct layering
//! 4. **Emit** — generate render commands

use canwas_core::canvas::Canvas;
use canwas_core::color::Color;
use canwas_core::node::{Node, NodeContent};
use canwas_core::viewport::Viewport;

use crate::command::RenderCommand;
use crate::lod::{DefaultLodPolicy, LodLevel, LodPolicy};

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

    pub fn render(&self, canvas: &Canvas, viewport: &Viewport) -> Vec<RenderCommand> {
        let mut commands = vec![RenderCommand::Clear {
            color: Color::WHITE,
        }];

        let mut visible: Vec<&Node> = canvas.query_viewport(viewport);
        visible.sort_by_key(|n| n.z_index);

        for node in visible {
            let lod = self.compute_lod(node, viewport);
            if lod == LodLevel::Hidden {
                continue;
            }
            self.emit_node(node, lod, &mut commands);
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
            }
            NodeContent::Ellipse { radius_x, radius_y } => {
                cmds.push(RenderCommand::DrawEllipse {
                    center: node.transform.position,
                    radius: glam::Vec2::new(*radius_x, *radius_y) * node.transform.scale,
                    fill,
                    stroke,
                });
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
}

impl Default for RenderPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canwas_core::events::Command;
    use canwas_core::node::NodeBuilder;
    use glam::Vec2;

    #[test]
    fn empty_canvas_produces_clear_only() {
        let canvas = Canvas::new();
        let vp = Viewport::default();
        let pipeline = RenderPipeline::new();

        let cmds = pipeline.render(&canvas, &vp);
        assert_eq!(cmds.len(), 1);
        assert!(matches!(cmds[0], RenderCommand::Clear { .. }));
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
        let cmds = pipeline.render(&canvas, &vp);

        assert!(cmds.len() >= 2);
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
        let cmds = pipeline.render(&canvas, &vp);

        assert_eq!(cmds.len(), 1);
    }
}
