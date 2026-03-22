//! HTML DOM rendering backend.
//!
//! Renders shapes as absolutely-positioned `<div>` elements and edges as
//! SVG `<path>` elements inside an SVG overlay.  All positions are computed
//! in screen space.  This is intentionally the "naive DOM" approach so the
//! comparison against Canvas2D / WebGL is honest.

use canwas_core::color::Color;
use canwas_core::viewport::Viewport;
use canwas_renderer::command::{RenderCommand, TextAlign};
use canwas_renderer::RenderBackend;
use wasm_bindgen::JsCast;

pub struct HtmlBackend {
    container: web_sys::HtmlElement,
    svg: web_sys::Element,
    shapes: Vec<web_sys::HtmlElement>,
    shape_idx: usize,
    paths: Vec<web_sys::Element>,
    path_idx: usize,
    width: f64,
    height: f64,
    zoom: f64,
    cx: f64,
    cy: f64,
}

#[derive(Debug)]
pub struct HtmlError(pub String);
impl std::fmt::Display for HtmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTML: {}", self.0)
    }
}
impl std::error::Error for HtmlError {}

fn w2s(width: f64, height: f64, cx: f64, cy: f64, zoom: f64, wx: f32, wy: f32) -> (f64, f64) {
    (
        width / 2.0 + (wx as f64 - cx) * zoom,
        height / 2.0 + (wy as f64 - cy) * zoom,
    )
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

impl HtmlBackend {
    pub fn new(container: web_sys::HtmlElement, width: f64, height: f64) -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let svg = doc
            .create_element_ns(Some("http://www.w3.org/2000/svg"), "svg")
            .unwrap();
        svg.set_attribute(
            "style",
            "position:absolute;inset:0;width:100%;height:100%;overflow:visible;\
             pointer-events:none;",
        )
        .ok();
        container.append_child(&svg).ok();

        Self {
            container,
            svg,
            shapes: Vec::new(),
            shape_idx: 0,
            paths: Vec::new(),
            path_idx: 0,
            width,
            height,
            zoom: 1.0,
            cx: 0.0,
            cy: 0.0,
        }
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        self.width = width;
        self.height = height;
    }

    pub fn cleanup(&self) {
        self.container.set_inner_html("");
    }

    fn acquire_div(&mut self) -> &web_sys::HtmlElement {
        if self.shape_idx < self.shapes.len() {
            let el = &self.shapes[self.shape_idx];
            el.style().set_property("display", "block").ok();
            self.shape_idx += 1;
            return el;
        }
        let doc = web_sys::window().unwrap().document().unwrap();
        let div: web_sys::HtmlElement = doc.create_element("div").unwrap().dyn_into().unwrap();
        self.container.append_child(&div).ok();
        self.shapes.push(div);
        self.shape_idx += 1;
        &self.shapes[self.shape_idx - 1]
    }

    fn acquire_path(&mut self) -> &web_sys::Element {
        if self.path_idx < self.paths.len() {
            let el = &self.paths[self.path_idx];
            el.set_attribute("display", "inline").ok();
            self.path_idx += 1;
            return el;
        }
        let doc = web_sys::window().unwrap().document().unwrap();
        let p = doc
            .create_element_ns(Some("http://www.w3.org/2000/svg"), "path")
            .unwrap();
        p.set_attribute("fill", "none").ok();
        self.svg.append_child(&p).ok();
        self.paths.push(p);
        self.path_idx += 1;
        &self.paths[self.path_idx - 1]
    }

    fn hide_unused(&mut self) {
        for el in &self.shapes[self.shape_idx..] {
            el.style().set_property("display", "none").ok();
        }
        for el in &self.paths[self.path_idx..] {
            el.set_attribute("display", "none").ok();
        }
    }

    fn vp(&self) -> (f64, f64, f64, f64, f64) {
        (self.width, self.height, self.cx, self.cy, self.zoom)
    }
}

impl RenderBackend for HtmlBackend {
    type Error = HtmlError;

    fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), Self::Error> {
        self.shape_idx = 0;
        self.path_idx = 0;
        self.zoom = viewport.zoom as f64;
        self.cx = viewport.center.x as f64;
        self.cy = viewport.center.y as f64;
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        for cmd in commands {
            self.exec_one(cmd);
        }
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        self.hide_unused();
        Ok(())
    }

    fn name(&self) -> &str {
        "html-dom"
    }
}

impl HtmlBackend {
    fn exec_one(&mut self, cmd: &RenderCommand) {
        match cmd {
            RenderCommand::Clear { color } => {
                self.container
                    .style()
                    .set_property("background-color", &css(color))
                    .ok();
            }

            RenderCommand::DrawGrid {
                spacing,
                color,
                dot_radius,
                ..
            } => {
                let z = self.zoom;
                let ss = *spacing as f64 * z;
                if ss < 3.0 {
                    self.container
                        .style()
                        .set_property("background-image", "none")
                        .ok();
                    return;
                }
                let r = *dot_radius as f64 * z;
                let c = css(color);
                let (w, h, cx, cy, zm) = self.vp();
                let (gx, gy) = w2s(w, h, cx, cy, zm, 0.0, 0.0);
                let bx = gx % ss;
                let by = gy % ss;
                self.container
                    .style()
                    .set_property(
                        "background-image",
                        &format!("radial-gradient(circle {r:.1}px, {c} 100%, transparent 100%)"),
                    )
                    .ok();
                self.container
                    .style()
                    .set_property("background-size", &format!("{ss:.1}px {ss:.1}px"))
                    .ok();
                self.container
                    .style()
                    .set_property("background-position", &format!("{bx:.1}px {by:.1}px"))
                    .ok();
            }

            RenderCommand::DrawOriginMarker { radius, color } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (sx, sy) = w2s(w, h, cx, cy, zm, 0.0, 0.0);
                let r = *radius as f64 * zm;
                let d = r * 2.0;
                let c = css(color);
                let style = format!(
                    "position:absolute;\
                     left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px;\
                     background:{c};border-radius:50%;pointer-events:none;",
                    sx - r,
                    sy - r,
                    d,
                    d,
                );
                let div = self.acquire_div();
                div.style().set_css_text(&style);
            }

            RenderCommand::DrawRect {
                min,
                max,
                corner_radius,
                fill,
                stroke,
            } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (sx, sy) = w2s(w, h, cx, cy, zm, min.x, min.y);
                let sw = (max.x - min.x) as f64 * zm;
                let sh = (max.y - min.y) as f64 * zm;
                let cr = *corner_radius as f64 * zm;
                let bg = fill
                    .as_ref()
                    .map(|f| css(&f.color))
                    .unwrap_or_else(|| "transparent".into());
                let border = stroke
                    .as_ref()
                    .map(|s| format!("{:.1}px solid {}", s.width as f64 * zm, css(&s.color)))
                    .unwrap_or_else(|| "none".into());
                let style = format!(
                    "position:absolute;\
                     left:{sx:.1}px;top:{sy:.1}px;width:{sw:.1}px;height:{sh:.1}px;\
                     background:{bg};border-radius:{cr:.1}px;border:{border};\
                     box-sizing:border-box;pointer-events:none;",
                );
                let div = self.acquire_div();
                div.style().set_css_text(&style);
            }

            RenderCommand::DrawEllipse {
                center,
                radius,
                fill,
                stroke,
            } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (sx, sy) = w2s(w, h, cx, cy, zm, center.x - radius.x, center.y - radius.y);
                let sw = radius.x as f64 * 2.0 * zm;
                let sh = radius.y as f64 * 2.0 * zm;
                let bg = fill
                    .as_ref()
                    .map(|f| css(&f.color))
                    .unwrap_or_else(|| "transparent".into());
                let border = stroke
                    .as_ref()
                    .map(|s| format!("{:.1}px solid {}", s.width as f64 * zm, css(&s.color)))
                    .unwrap_or_else(|| "none".into());
                let style = format!(
                    "position:absolute;\
                     left:{sx:.1}px;top:{sy:.1}px;width:{sw:.1}px;height:{sh:.1}px;\
                     background:{bg};border-radius:50%;border:{border};\
                     box-sizing:border-box;pointer-events:none;",
                );
                let div = self.acquire_div();
                div.style().set_css_text(&style);
            }

            RenderCommand::DrawText {
                position,
                content,
                font_size,
                font_family,
                color,
                align,
            } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (sx, sy) = w2s(w, h, cx, cy, zm, position.x, position.y);
                let fs = *font_size as f64 * zm;
                let ta = match align {
                    TextAlign::Left => "left",
                    TextAlign::Center => "center",
                    TextAlign::Right => "right",
                };
                let c = css(color);
                let style = format!(
                    "position:absolute;\
                     left:{sx:.1}px;top:{sy:.1}px;\
                     transform:translate(-50%,-50%);\
                     font-size:{fs:.1}px;font-family:{ff};\
                     font-weight:500;color:{c};white-space:nowrap;\
                     text-align:{ta};pointer-events:none;",
                    ff = font_family,
                );
                let text = content.clone();
                let div = self.acquire_div();
                div.style().set_css_text(&style);
                div.set_inner_text(&text);
            }

            RenderCommand::DrawDot {
                center,
                radius,
                color,
            } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (sx, sy) = w2s(w, h, cx, cy, zm, center.x, center.y);
                let r = *radius as f64 * zm;
                let d = r * 2.0;
                let c = css(color);
                let style = format!(
                    "position:absolute;\
                     left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px;\
                     background:{c};border-radius:50%;pointer-events:none;",
                    sx - r,
                    sy - r,
                    d,
                    d,
                );
                let div = self.acquire_div();
                div.style().set_css_text(&style);
            }

            RenderCommand::DrawLine { from, to, stroke } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (x1, y1) = w2s(w, h, cx, cy, zm, from.x, from.y);
                let (x2, y2) = w2s(w, h, cx, cy, zm, to.x, to.y);
                let sw = stroke.width as f64 * zm;
                let sc = css(&stroke.color);
                let d_attr = format!("M{x1:.1},{y1:.1} L{x2:.1},{y2:.1}");
                let p = self.acquire_path();
                p.set_attribute("d", &d_attr).ok();
                p.set_attribute("stroke", &sc).ok();
                p.set_attribute("stroke-width", &format!("{sw:.1}")).ok();
                p.set_attribute("fill", "none").ok();
            }

            RenderCommand::DrawCubicBezier {
                from,
                ctrl1,
                ctrl2,
                to,
                stroke,
            } => {
                let (w, h, cx, cy, zm) = self.vp();
                let (x0, y0) = w2s(w, h, cx, cy, zm, from.x, from.y);
                let (cx1, cy1) = w2s(w, h, cx, cy, zm, ctrl1.x, ctrl1.y);
                let (cx2, cy2) = w2s(w, h, cx, cy, zm, ctrl2.x, ctrl2.y);
                let (x1, y1) = w2s(w, h, cx, cy, zm, to.x, to.y);
                let sw = stroke.width as f64 * zm;
                let sc = css(&stroke.color);
                let d_attr = format!(
                    "M{x0:.1},{y0:.1} C{cx1:.1},{cy1:.1} {cx2:.1},{cy2:.1} {x1:.1},{y1:.1}"
                );
                let p = self.acquire_path();
                p.set_attribute("d", &d_attr).ok();
                p.set_attribute("stroke", &sc).ok();
                p.set_attribute("stroke-width", &format!("{sw:.1}")).ok();
                p.set_attribute("fill", "none").ok();
            }

            RenderCommand::DrawPath {
                points,
                closed,
                fill,
                stroke,
            } => {
                if points.is_empty() {
                    return;
                }
                let (w, h, cx, cy, zm) = self.vp();
                let (x0, y0) = w2s(w, h, cx, cy, zm, points[0].x, points[0].y);
                let mut d = format!("M{x0:.1},{y0:.1}");
                for pt in &points[1..] {
                    let (x, y) = w2s(w, h, cx, cy, zm, pt.x, pt.y);
                    d.push_str(&format!(" L{x:.1},{y:.1}"));
                }
                if *closed {
                    d.push('Z');
                }
                let fill_attr = fill
                    .as_ref()
                    .map(|f| css(&f.color))
                    .unwrap_or_else(|| "none".into());
                let (stroke_attr, sw) = match stroke {
                    Some(s) => (css(&s.color), format!("{:.1}", s.width as f64 * zm)),
                    None => ("none".into(), "0".into()),
                };
                let p = self.acquire_path();
                p.set_attribute("d", &d).ok();
                p.set_attribute("fill", &fill_attr).ok();
                p.set_attribute("stroke", &stroke_attr).ok();
                p.set_attribute("stroke-width", &sw).ok();
            }

            RenderCommand::DrawImage { .. }
            | RenderCommand::PushTransform(_)
            | RenderCommand::PopTransform
            | RenderCommand::SetClip { .. }
            | RenderCommand::ClearClip => {}
        }
    }
}
