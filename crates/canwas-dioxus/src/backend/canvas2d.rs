//! Canvas 2D rendering backend.
//!
//! Translates [`RenderCommand`]s into `CanvasRenderingContext2d` draw calls.
//! The viewport transform is applied once per frame via `setTransform()`,
//! so all commands draw in world-space coordinates.

use canwas_core::color::Color;
use canwas_core::style::{Fill, Stroke};
use canwas_core::viewport::Viewport;
use canwas_renderer::command::{RenderCommand, TextAlign};
use canwas_renderer::RenderBackend;
use std::f64::consts::PI;
use web_sys::CanvasRenderingContext2d;

pub struct Canvas2dBackend {
    ctx: CanvasRenderingContext2d,
    canvas_width: f64,
    canvas_height: f64,
}

impl Canvas2dBackend {
    pub fn new(ctx: CanvasRenderingContext2d, width: f64, height: f64) -> Self {
        Self {
            ctx,
            canvas_width: width,
            canvas_height: height,
        }
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        self.canvas_width = width;
        self.canvas_height = height;
    }

    fn set_fill(&self, color: &Color) {
        self.ctx.set_fill_style_str(&css(color));
    }

    fn set_stroke(&self, stroke: &Stroke) {
        self.ctx.set_stroke_style_str(&css(&stroke.color));
        self.ctx.set_line_width(stroke.width as f64);
    }

    fn apply_fill_stroke(&self, fill: &Option<Fill>, stroke: &Option<Stroke>) {
        if let Some(f) = fill {
            self.set_fill(&f.color);
            self.ctx.fill();
        }
        if let Some(s) = stroke {
            self.set_stroke(s);
            self.ctx.stroke();
        }
    }
}

#[derive(Debug)]
pub struct Canvas2dError(pub String);

impl std::fmt::Display for Canvas2dError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Canvas2D: {}", self.0)
    }
}
impl std::error::Error for Canvas2dError {}

impl RenderBackend for Canvas2dBackend {
    type Error = Canvas2dError;

    fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), Self::Error> {
        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0);

        let pw = (self.canvas_width * dpr) as u32;
        let ph = (self.canvas_height * dpr) as u32;
        let canvas = self.ctx.canvas().unwrap();
        if canvas.width() != pw || canvas.height() != ph {
            canvas.set_width(pw);
            canvas.set_height(ph);
        }

        self.ctx.reset_transform().ok();

        self.ctx.clear_rect(0.0, 0.0, pw as f64, ph as f64);

        let z = viewport.zoom as f64 * dpr;
        let cx = viewport.center.x as f64;
        let cy = viewport.center.y as f64;
        let ox = self.canvas_width * dpr / 2.0 - cx * z;
        let oy = self.canvas_height * dpr / 2.0 - cy * z;

        self.ctx
            .set_transform(z, 0.0, 0.0, z, ox, oy)
            .map_err(|e| Canvas2dError(format!("{e:?}")))?;

        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        for cmd in commands {
            self.exec_one(cmd)?;
        }
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn name(&self) -> &str {
        "canvas2d"
    }
}

impl Canvas2dBackend {
    fn exec_one(&self, cmd: &RenderCommand) -> Result<(), Canvas2dError> {
        match cmd {
            RenderCommand::Clear { color } => {
                self.ctx.save();
                self.ctx.reset_transform().ok();
                let dpr = web_sys::window()
                    .map(|w| w.device_pixel_ratio())
                    .unwrap_or(1.0);
                let w = self.canvas_width * dpr;
                let h = self.canvas_height * dpr;
                self.set_fill(color);
                self.ctx.fill_rect(0.0, 0.0, w, h);
                self.ctx.restore();
            }

            RenderCommand::DrawGrid {
                spacing,
                world_min,
                world_max,
                dot_radius,
                color,
            } => {
                self.set_fill(color);
                let step = *spacing;
                let r = *dot_radius as f64;

                let mut x = (world_min.x / step).floor() * step;
                while x <= world_max.x {
                    let mut y = (world_min.y / step).floor() * step;
                    while y <= world_max.y {
                        self.ctx.begin_path();
                        self.ctx.arc(x as f64, y as f64, r, 0.0, PI * 2.0).ok();
                        self.ctx.fill();
                        y += step;
                    }
                    x += step;
                }
            }

            RenderCommand::DrawOriginMarker { radius, color } => {
                self.set_fill(color);
                self.ctx.begin_path();
                self.ctx.arc(0.0, 0.0, *radius as f64, 0.0, PI * 2.0).ok();
                self.ctx.fill();
            }

            RenderCommand::DrawRect {
                min,
                max,
                corner_radius,
                fill,
                stroke,
            } => {
                let (x, y) = (min.x as f64, min.y as f64);
                let (w, h) = ((max.x - min.x) as f64, (max.y - min.y) as f64);
                let r = (*corner_radius as f64).min(w / 2.0).min(h / 2.0);

                self.ctx.begin_path();
                if r > 0.1 {
                    self.ctx.move_to(x + r, y);
                    self.ctx.line_to(x + w - r, y);
                    self.ctx.arc_to(x + w, y, x + w, y + r, r).ok();
                    self.ctx.line_to(x + w, y + h - r);
                    self.ctx.arc_to(x + w, y + h, x + w - r, y + h, r).ok();
                    self.ctx.line_to(x + r, y + h);
                    self.ctx.arc_to(x, y + h, x, y + h - r, r).ok();
                    self.ctx.line_to(x, y + r);
                    self.ctx.arc_to(x, y, x + r, y, r).ok();
                    self.ctx.close_path();
                } else {
                    self.ctx.rect(x, y, w, h);
                }
                self.apply_fill_stroke(fill, stroke);
            }

            RenderCommand::DrawEllipse {
                center,
                radius,
                fill,
                stroke,
            } => {
                self.ctx.begin_path();
                self.ctx
                    .ellipse(
                        center.x as f64,
                        center.y as f64,
                        radius.x.abs() as f64,
                        radius.y.abs() as f64,
                        0.0,
                        0.0,
                        PI * 2.0,
                    )
                    .ok();
                self.apply_fill_stroke(fill, stroke);
            }

            RenderCommand::DrawLine { from, to, stroke } => {
                self.set_stroke(stroke);
                self.ctx.begin_path();
                self.ctx.move_to(from.x as f64, from.y as f64);
                self.ctx.line_to(to.x as f64, to.y as f64);
                self.ctx.stroke();
            }

            RenderCommand::DrawCubicBezier {
                from,
                ctrl1,
                ctrl2,
                to,
                stroke,
            } => {
                self.set_stroke(stroke);
                self.ctx.set_line_cap("round");
                self.ctx.begin_path();
                self.ctx.move_to(from.x as f64, from.y as f64);
                self.ctx.bezier_curve_to(
                    ctrl1.x as f64,
                    ctrl1.y as f64,
                    ctrl2.x as f64,
                    ctrl2.y as f64,
                    to.x as f64,
                    to.y as f64,
                );
                self.ctx.stroke();
            }

            RenderCommand::DrawPath {
                points,
                closed,
                fill,
                stroke,
            } => {
                if points.is_empty() {
                    return Ok(());
                }
                self.ctx.begin_path();
                self.ctx.move_to(points[0].x as f64, points[0].y as f64);
                for p in &points[1..] {
                    self.ctx.line_to(p.x as f64, p.y as f64);
                }
                if *closed {
                    self.ctx.close_path();
                }
                self.apply_fill_stroke(fill, stroke);
            }

            RenderCommand::DrawText {
                position,
                content,
                font_size,
                font_family,
                color,
                align,
            } => {
                self.set_fill(color);
                let weight = if *font_size > 16.0 { "600" } else { "500" };
                self.ctx.set_font(&format!(
                    "{weight} {fs}px {fam}",
                    fs = font_size,
                    fam = font_family
                ));
                self.ctx.set_text_align(match align {
                    TextAlign::Left => "left",
                    TextAlign::Center => "center",
                    TextAlign::Right => "right",
                });
                self.ctx.set_text_baseline("middle");
                self.ctx
                    .fill_text(content, position.x as f64, position.y as f64)
                    .ok();
            }

            RenderCommand::DrawDot {
                center,
                radius,
                color,
            } => {
                self.set_fill(color);
                self.ctx.begin_path();
                self.ctx
                    .arc(
                        center.x as f64,
                        center.y as f64,
                        *radius as f64,
                        0.0,
                        PI * 2.0,
                    )
                    .ok();
                self.ctx.fill();
            }

            RenderCommand::DrawImage { min, max, source } => {
                let _ = (min, max, source);
            }

            RenderCommand::PushTransform(_t) => {
                self.ctx.save();
            }
            RenderCommand::PopTransform => {
                self.ctx.restore();
            }
            RenderCommand::SetClip { min, max } => {
                self.ctx.save();
                self.ctx.begin_path();
                self.ctx.rect(
                    min.x as f64,
                    min.y as f64,
                    (max.x - min.x) as f64,
                    (max.y - min.y) as f64,
                );
                self.ctx.clip();
            }
            RenderCommand::ClearClip => {
                self.ctx.restore();
            }
        }
        Ok(())
    }
}

fn css(c: &Color) -> String {
    let (r, g, b) = (
        (c.r * 255.0) as u8,
        (c.g * 255.0) as u8,
        (c.b * 255.0) as u8,
    );
    if (c.a - 1.0).abs() < 1e-4 {
        format!("rgb({r},{g},{b})")
    } else {
        format!("rgba({r},{g},{b},{:.2})", c.a)
    }
}
