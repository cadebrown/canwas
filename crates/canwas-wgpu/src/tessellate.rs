//! CPU tessellation of [`RenderCommand`] into world-space `(x, y, rgba)` vertices.
//! Camera / clip transform is applied on the GPU via uniform (see `WgpuCanvasBackend`).

use canwas_core::color::Color;
use canwas_renderer::command::RenderCommand;
use glam::Vec2;

const CIRCLE_SEGMENTS: usize = 24;
const FLOATS_PER_VERTEX: usize = 6;

/// Batches triangle vertices: `x, y` world + `r, g, b, a`.
#[derive(Debug, Default)]
pub struct Tessellator {
    pub vertices: Vec<f32>,
    pub clear_color: Color,
}

impl Tessellator {
    pub fn new() -> Self {
        Self {
            vertices: Vec::with_capacity(256 * 1024),
            clear_color: Color::WHITE,
        }
    }

    pub fn clear_for_frame(&mut self) {
        self.vertices.clear();
    }

    fn push_vertex(&mut self, x: f32, y: f32, c: &Color) {
        self.vertices.extend_from_slice(&[x, y, c.r, c.g, c.b, c.a]);
    }

    fn push_tri(&mut self, a: Vec2, b: Vec2, c_pt: Vec2, color: &Color) {
        self.push_vertex(a.x, a.y, color);
        self.push_vertex(b.x, b.y, color);
        self.push_vertex(c_pt.x, c_pt.y, color);
    }

    fn push_rect(&mut self, min: Vec2, max: Vec2, color: &Color) {
        let tl = min;
        let tr = Vec2::new(max.x, min.y);
        let br = max;
        let bl = Vec2::new(min.x, max.y);
        self.push_tri(tl, tr, br, color);
        self.push_tri(tl, br, bl, color);
    }

    fn push_circle(&mut self, center: Vec2, radius: f32, color: &Color) {
        let step = std::f32::consts::TAU / CIRCLE_SEGMENTS as f32;
        for i in 0..CIRCLE_SEGMENTS {
            let a0 = step * i as f32;
            let a1 = step * (i + 1) as f32;
            let p0 = center + Vec2::new(a0.cos(), a0.sin()) * radius;
            let p1 = center + Vec2::new(a1.cos(), a1.sin()) * radius;
            self.push_tri(center, p0, p1, color);
        }
    }

    fn push_ellipse(&mut self, center: Vec2, rx: f32, ry: f32, color: &Color) {
        let step = std::f32::consts::TAU / CIRCLE_SEGMENTS as f32;
        for i in 0..CIRCLE_SEGMENTS {
            let a0 = step * i as f32;
            let a1 = step * (i + 1) as f32;
            let p0 = center + Vec2::new(rx * a0.cos(), ry * a0.sin());
            let p1 = center + Vec2::new(rx * a1.cos(), ry * a1.sin());
            self.push_tri(center, p0, p1, color);
        }
    }

    fn push_thick_line(&mut self, from: Vec2, to: Vec2, width: f32, color: &Color) {
        let d = to - from;
        let len = d.length();
        if len < 1e-6 {
            return;
        }
        let perp = Vec2::new(-d.y, d.x) / len * (width / 2.0);
        let a = from + perp;
        let b = from - perp;
        let c = to - perp;
        let d_pt = to + perp;
        self.push_tri(a, b, c, color);
        self.push_tri(a, c, d_pt, color);
    }

    fn push_cubic_bezier(
        &mut self,
        from: Vec2,
        c1: Vec2,
        c2: Vec2,
        to: Vec2,
        stroke: &canwas_core::style::Stroke,
    ) {
        let segments = 16;
        let mut prev = from;
        for i in 1..=segments {
            let t = i as f32 / segments as f32;
            let it = 1.0 - t;
            let p = from * (it * it * it)
                + c1 * (3.0 * it * it * t)
                + c2 * (3.0 * it * t * t)
                + to * (t * t * t);
            self.push_thick_line(prev, p, stroke.width, &stroke.color);
            prev = p;
        }
    }

    /// Append geometry for one render command (world space).
    pub fn apply_command(&mut self, cmd: &RenderCommand) {
        match cmd {
            RenderCommand::Clear { color } => {
                self.clear_color = *color;
            }

            RenderCommand::DrawGrid {
                spacing,
                world_min,
                world_max,
                dot_radius,
                color,
            } => {
                let step = *spacing;
                let r = *dot_radius;
                let mut x = (world_min.x / step).floor() * step;
                while x <= world_max.x {
                    let mut y = (world_min.y / step).floor() * step;
                    while y <= world_max.y {
                        self.push_circle(Vec2::new(x, y), r, color);
                        y += step;
                    }
                    x += step;
                }
            }

            RenderCommand::DrawOriginMarker { radius, color } => {
                self.push_circle(Vec2::ZERO, *radius, color);
            }

            RenderCommand::DrawRect {
                min,
                max,
                fill,
                stroke,
                ..
            } => {
                if let Some(f) = fill {
                    self.push_rect(*min, *max, &f.color);
                }
                if let Some(s) = stroke {
                    let w = s.width;
                    let tl = *min;
                    let tr = Vec2::new(max.x, min.y);
                    let br = *max;
                    let bl = Vec2::new(min.x, max.y);
                    self.push_thick_line(tl, tr, w, &s.color);
                    self.push_thick_line(tr, br, w, &s.color);
                    self.push_thick_line(br, bl, w, &s.color);
                    self.push_thick_line(bl, tl, w, &s.color);
                }
            }

            RenderCommand::DrawEllipse {
                center,
                radius,
                fill,
                stroke,
            } => {
                if let Some(f) = fill {
                    self.push_ellipse(*center, radius.x, radius.y, &f.color);
                }
                if let Some(s) = stroke {
                    let segments = CIRCLE_SEGMENTS;
                    let step = std::f32::consts::TAU / segments as f32;
                    let mut prev = *center + Vec2::new(radius.x, 0.0);
                    for i in 1..=segments {
                        let a = step * i as f32;
                        let p = *center + Vec2::new(radius.x * a.cos(), radius.y * a.sin());
                        self.push_thick_line(prev, p, s.width, &s.color);
                        prev = p;
                    }
                }
            }

            RenderCommand::DrawLine { from, to, stroke } => {
                self.push_thick_line(*from, *to, stroke.width, &stroke.color);
            }

            RenderCommand::DrawCubicBezier {
                from,
                ctrl1,
                ctrl2,
                to,
                stroke,
            } => {
                self.push_cubic_bezier(*from, *ctrl1, *ctrl2, *to, stroke);
            }

            RenderCommand::DrawPath {
                points,
                closed,
                fill,
                stroke,
            } => {
                if points.len() < 2 {
                    return;
                }
                if let Some(f) = fill {
                    if points.len() >= 3 {
                        for i in 1..points.len() - 1 {
                            self.push_tri(points[0], points[i], points[i + 1], &f.color);
                        }
                    }
                }
                if let Some(s) = stroke {
                    for i in 0..points.len() - 1 {
                        self.push_thick_line(points[i], points[i + 1], s.width, &s.color);
                    }
                    if *closed && points.len() >= 3 {
                        self.push_thick_line(*points.last().unwrap(), points[0], s.width, &s.color);
                    }
                }
            }

            RenderCommand::DrawText {
                position,
                font_size,
                color,
                ..
            } => {
                let r = font_size * 0.3;
                self.push_circle(*position, r, color);
            }

            RenderCommand::DrawDot {
                center,
                radius,
                color,
            } => {
                self.push_circle(*center, *radius, color);
            }

            RenderCommand::DrawImage { .. }
            | RenderCommand::PushTransform(_)
            | RenderCommand::PopTransform
            | RenderCommand::SetClip { .. }
            | RenderCommand::ClearClip => {}
        }
    }

    pub fn vertex_count(&self) -> u32 {
        (self.vertices.len() / FLOATS_PER_VERTEX) as u32
    }
}
