//! DOM render backend — renders canvas content using real HTML/SVG elements.
//!
//! Instead of drawing to a GPU surface, this backend creates, updates, and
//! removes DOM elements inside a container `<div>`. Each render command maps
//! to one or more positioned elements:
//!
//! | RenderCommand | DOM element |
//! |---------------|-------------|
//! | `DrawRect` | `<div>` with border-radius, background, border |
//! | `DrawEllipse` | `<div>` with `border-radius: 50%` |
//! | `DrawLine` | `<svg><line>` |
//! | `DrawText` | `<div>` with text content and font styles |
//! | `DrawImage` | `<img>` |
//! | `DrawDot` | `<div>` (small circle) |
//! | `DrawPath` | `<svg><polyline>` or `<polygon>` |
//! | `SetClip` | container `<div>` with `overflow: hidden` |
//!
//! ## Advantages over WgpuBackend
//!
//! - Native text selection and editing
//! - Browser accessibility (screen readers see real elements)
//! - CSS styling and transitions
//! - Embeddable interactive content (iframes, forms, etc.)
//! - No WebGPU requirement — works in any browser
//!
//! ## Trade-offs
//!
//! - Slower for very large node counts (DOM layout is O(n))
//! - No custom shaders or GPU effects
//! - Less precise sub-pixel positioning than GPU rendering

use canwas_core::color::Color;
use canwas_renderer::backend::RenderBackend;
use canwas_renderer::command::RenderCommand;
use glam::Vec2;
use std::fmt;
use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlElement};

/// Error type for DOM backend operations.
#[derive(Debug)]
pub enum DomError {
    MissingDocument,
    DomOperation(String),
}

impl fmt::Display for DomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDocument => write!(f, "no document available"),
            Self::DomOperation(msg) => write!(f, "DOM operation failed: {msg}"),
        }
    }
}

impl std::error::Error for DomError {}

/// DOM-based render backend.
///
/// Manages a pool of DOM elements inside a container div, creating and
/// recycling them each frame to match the render command buffer.
pub struct DomBackend {
    container: HtmlElement,
    document: Document,
    viewport_center: Vec2,
    viewport_zoom: f32,
    screen_size: Vec2,
    /// Elements from the previous frame, keyed by frame-local index.
    /// Recycled where possible to minimize DOM churn.
    pool: Vec<HtmlElement>,
    /// Commands buffered during execute(), applied in end_frame().
    pending: Vec<RenderCommand>,
    clear_color: Color,
    /// Active clip region (world coords).
    clip: Option<(Vec2, Vec2)>,
}

impl DomBackend {
    /// Create a new DOM backend rendering into the given container element.
    ///
    /// The container should be a positioned element (`position: relative`)
    /// that the backend will fill with absolutely-positioned children.
    pub fn new(container: HtmlElement, document: Document) -> Self {
        container.style().set_property("position", "relative").ok();
        container.style().set_property("overflow", "hidden").ok();

        let width = container.client_width() as f32;
        let height = container.client_height() as f32;

        Self {
            container,
            document,
            viewport_center: Vec2::ZERO,
            viewport_zoom: 1.0,
            screen_size: Vec2::new(width, height),
            pool: Vec::new(),
            pending: Vec::new(),
            clear_color: Color::WHITE,
            clip: None,
        }
    }

    pub fn set_viewport(&mut self, center: Vec2, zoom: f32) {
        self.viewport_center = center;
        self.viewport_zoom = zoom;
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.screen_size = Vec2::new(width, height);
    }

    /// Convert world coordinates to screen pixel position.
    fn world_to_screen(&self, world: Vec2) -> Vec2 {
        let half = self.screen_size / 2.0;
        half + (world - self.viewport_center) * self.viewport_zoom
    }

    /// Get or create an element at the given pool index.
    fn get_or_create_element(&mut self, idx: usize, tag: &str) -> Result<HtmlElement, DomError> {
        if idx < self.pool.len() {
            let existing = &self.pool[idx];
            let existing_tag = existing.tag_name().to_lowercase();
            if existing_tag == tag {
                return Ok(existing.clone());
            }
            existing.remove();
        }

        let el = if tag == "svg"
            || tag == "line"
            || tag == "polyline"
            || tag == "polygon"
            || tag == "ellipse"
        {
            self.document
                .create_element_ns(Some("http://www.w3.org/2000/svg"), tag)
                .map_err(|e| DomError::DomOperation(format!("{e:?}")))?
        } else {
            self.document
                .create_element(tag)
                .map_err(|e| DomError::DomOperation(format!("{e:?}")))?
        };

        let html_el: HtmlElement = el
            .dyn_into()
            .map_err(|_| DomError::DomOperation("element is not HtmlElement".into()))?;

        html_el.style().set_property("position", "absolute").ok();
        html_el.style().set_property("pointer-events", "none").ok();
        html_el
            .style()
            .set_property("box-sizing", "border-box")
            .ok();

        self.container
            .append_child(&html_el)
            .map_err(|e| DomError::DomOperation(format!("{e:?}")))?;

        if idx < self.pool.len() {
            self.pool[idx] = html_el.clone();
        } else {
            self.pool.push(html_el.clone());
        }

        Ok(html_el)
    }

    fn apply_pending(&mut self) -> Result<(), DomError> {
        let mut idx = 0;

        for cmd in self.pending.drain(..).collect::<Vec<_>>() {
            match cmd {
                RenderCommand::Clear { color } => {
                    self.clear_color = color;
                    let bg = color_to_css(&color);
                    self.container
                        .style()
                        .set_property("background-color", &bg)
                        .ok();
                }
                RenderCommand::SetClip { min, max } => {
                    self.clip = Some((min, max));
                }
                RenderCommand::ClearClip => {
                    self.clip = None;
                }
                RenderCommand::DrawRect {
                    min,
                    max,
                    corner_radius,
                    fill,
                    stroke,
                } => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;
                    let screen_min = self.world_to_screen(min);
                    let screen_max = self.world_to_screen(max);
                    let s = el.style();
                    set_rect_position(&s, screen_min, screen_max);

                    if corner_radius > 0.0 {
                        let r = corner_radius * self.viewport_zoom;
                        s.set_property("border-radius", &format!("{r}px")).ok();
                    } else {
                        s.set_property("border-radius", "0").ok();
                    }

                    apply_fill_stroke(&s, &fill, &stroke, self.viewport_zoom);
                    apply_clip_visibility(&s, &self.clip, min, max, &self);
                }
                RenderCommand::DrawEllipse {
                    center,
                    radius,
                    fill,
                    stroke,
                } => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;
                    let world_min = center - radius;
                    let world_max = center + radius;
                    let screen_min = self.world_to_screen(world_min);
                    let screen_max = self.world_to_screen(world_max);
                    let s = el.style();
                    set_rect_position(&s, screen_min, screen_max);
                    s.set_property("border-radius", "50%").ok();
                    apply_fill_stroke(&s, &fill, &stroke, self.viewport_zoom);
                    apply_clip_visibility(&s, &self.clip, world_min, world_max, &self);
                }
                RenderCommand::DrawLine { from, to, stroke } => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;
                    let screen_from = self.world_to_screen(from);
                    let screen_to = self.world_to_screen(to);
                    let dx = screen_to.x - screen_from.x;
                    let dy = screen_to.y - screen_from.y;
                    let length = (dx * dx + dy * dy).sqrt();
                    let angle = dy.atan2(dx);
                    let w = (stroke.width * self.viewport_zoom).max(1.0);
                    let s = el.style();
                    s.set_property("left", &format!("{}px", screen_from.x)).ok();
                    s.set_property("top", &format!("{}px", screen_from.y - w / 2.0))
                        .ok();
                    s.set_property("width", &format!("{length}px")).ok();
                    s.set_property("height", &format!("{w}px")).ok();
                    s.set_property("background-color", &color_to_css(&stroke.color))
                        .ok();
                    s.set_property("border", "none").ok();
                    s.set_property("border-radius", "0").ok();
                    s.set_property("transform-origin", "0 50%").ok();
                    s.set_property("transform", &format!("rotate({angle}rad)"))
                        .ok();
                }
                RenderCommand::DrawText {
                    position,
                    content,
                    font_size,
                    font_family,
                    color,
                } => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;
                    let screen_pos = self.world_to_screen(position);
                    let scaled_size = font_size * self.viewport_zoom;
                    let s = el.style();
                    s.set_property("left", &format!("{}px", screen_pos.x)).ok();
                    s.set_property("top", &format!("{}px", screen_pos.y)).ok();
                    s.set_property("width", "auto").ok();
                    s.set_property("height", "auto").ok();
                    s.set_property("font-size", &format!("{scaled_size}px"))
                        .ok();
                    s.set_property("font-family", &font_family).ok();
                    s.set_property("color", &color_to_css(&color)).ok();
                    s.set_property("white-space", "pre").ok();
                    s.set_property("background", "transparent").ok();
                    s.set_property("border", "none").ok();
                    s.set_property("border-radius", "0").ok();
                    s.set_property("transform", "translate(-50%, -50%)").ok();
                    s.set_property("pointer-events", "auto").ok();
                    el.set_text_content(Some(&content));
                }
                RenderCommand::DrawImage { min, max, source } => {
                    let el = self.get_or_create_element(idx, "img")?;
                    idx += 1;
                    let screen_min = self.world_to_screen(min);
                    let screen_max = self.world_to_screen(max);
                    let s = el.style();
                    set_rect_position(&s, screen_min, screen_max);
                    s.set_property("border-radius", "0").ok();
                    s.set_property("border", "none").ok();
                    s.set_property("background", "transparent").ok();
                    el.set_attribute("src", &source).ok();
                    s.set_property("object-fit", "contain").ok();
                }
                RenderCommand::DrawDot {
                    center,
                    radius,
                    color,
                } => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;
                    let screen_center = self.world_to_screen(center);
                    let r = radius * self.viewport_zoom;
                    let s = el.style();
                    s.set_property("left", &format!("{}px", screen_center.x - r))
                        .ok();
                    s.set_property("top", &format!("{}px", screen_center.y - r))
                        .ok();
                    s.set_property("width", &format!("{}px", r * 2.0)).ok();
                    s.set_property("height", &format!("{}px", r * 2.0)).ok();
                    s.set_property("border-radius", "50%").ok();
                    s.set_property("background-color", &color_to_css(&color))
                        .ok();
                    s.set_property("border", "none").ok();
                }
                RenderCommand::DrawPath {
                    points,
                    closed,
                    fill,
                    stroke,
                } if !points.is_empty() => {
                    let el = self.get_or_create_element(idx, "div")?;
                    idx += 1;

                    let screen_points: Vec<Vec2> =
                        points.iter().map(|p| self.world_to_screen(*p)).collect();

                    let mut min_p = screen_points[0];
                    let mut max_p = screen_points[0];
                    for p in &screen_points {
                        min_p = min_p.min(*p);
                        max_p = max_p.max(*p);
                    }

                    let padding = 4.0;
                    let origin = min_p - Vec2::splat(padding);
                    let size = max_p - min_p + Vec2::splat(padding * 2.0);

                    let s = el.style();
                    s.set_property("left", &format!("{}px", origin.x)).ok();
                    s.set_property("top", &format!("{}px", origin.y)).ok();
                    s.set_property("width", &format!("{}px", size.x)).ok();
                    s.set_property("height", &format!("{}px", size.y)).ok();
                    s.set_property("background", "transparent").ok();
                    s.set_property("border", "none").ok();
                    s.set_property("border-radius", "0").ok();
                    s.set_property("overflow", "visible").ok();

                    let mut svg_str = format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}">"#,
                        size.x, size.y, size.x, size.y
                    );

                    let pts: String = screen_points
                        .iter()
                        .map(|p| {
                            let local = *p - origin;
                            format!("{},{}", local.x, local.y)
                        })
                        .collect::<Vec<_>>()
                        .join(" ");

                    let tag = if closed { "polygon" } else { "polyline" };
                    let fill_css = fill
                        .as_ref()
                        .map(|f| color_to_css(&f.color))
                        .unwrap_or_else(|| "none".to_string());
                    let stroke_css = stroke
                        .as_ref()
                        .map(|st| color_to_css(&st.color))
                        .unwrap_or_else(|| "none".to_string());
                    let stroke_w = stroke
                        .as_ref()
                        .map(|st| st.width * self.viewport_zoom)
                        .unwrap_or(0.0);

                    svg_str.push_str(&format!(
                        r#"<{tag} points="{pts}" fill="{fill_css}" stroke="{stroke_css}" stroke-width="{stroke_w}"/>"#
                    ));
                    svg_str.push_str("</svg>");

                    el.set_inner_html(&svg_str);
                }
                RenderCommand::PushTransform(_) | RenderCommand::PopTransform => {}
                _ => {}
            }
        }

        // Remove excess elements from previous frame.
        while self.pool.len() > idx {
            if let Some(el) = self.pool.pop() {
                el.remove();
            }
        }

        Ok(())
    }
}

impl RenderBackend for DomBackend {
    type Error = DomError;

    fn begin_frame(&mut self) -> Result<(), Self::Error> {
        self.pending.clear();
        self.clip = None;
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        self.pending.extend_from_slice(commands);
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        self.apply_pending()
    }

    fn name(&self) -> &str {
        "dom"
    }
}

fn color_to_css(c: &Color) -> String {
    let r = (c.r * 255.0).round() as u8;
    let g = (c.g * 255.0).round() as u8;
    let b = (c.b * 255.0).round() as u8;
    if (c.a - 1.0).abs() < 1e-4 {
        format!("rgb({r},{g},{b})")
    } else {
        format!("rgba({r},{g},{b},{:.3})", c.a)
    }
}

fn set_rect_position(s: &web_sys::CssStyleDeclaration, screen_min: Vec2, screen_max: Vec2) {
    let w = (screen_max.x - screen_min.x).max(0.0);
    let h = (screen_max.y - screen_min.y).max(0.0);
    s.set_property("left", &format!("{}px", screen_min.x)).ok();
    s.set_property("top", &format!("{}px", screen_min.y)).ok();
    s.set_property("width", &format!("{w}px")).ok();
    s.set_property("height", &format!("{h}px")).ok();
    s.set_property("transform", "none").ok();
}

fn apply_fill_stroke(
    s: &web_sys::CssStyleDeclaration,
    fill: &Option<canwas_core::style::Fill>,
    stroke: &Option<canwas_core::style::Stroke>,
    zoom: f32,
) {
    if let Some(f) = fill {
        s.set_property("background-color", &color_to_css(&f.color))
            .ok();
    } else {
        s.set_property("background-color", "transparent").ok();
    }

    if let Some(st) = stroke {
        let w = (st.width * zoom).max(0.5);
        s.set_property(
            "border",
            &format!("{w}px solid {}", color_to_css(&st.color)),
        )
        .ok();
    } else {
        s.set_property("border", "none").ok();
    }
}

fn apply_clip_visibility(
    s: &web_sys::CssStyleDeclaration,
    clip: &Option<(Vec2, Vec2)>,
    world_min: Vec2,
    world_max: Vec2,
    _backend: &DomBackend,
) {
    if let Some((clip_min, clip_max)) = clip {
        let visible = !(world_max.x < clip_min.x
            || world_min.x > clip_max.x
            || world_max.y < clip_min.y
            || world_min.y > clip_max.y);
        if !visible {
            s.set_property("display", "none").ok();
            return;
        }
    }
    s.set_property("display", "block").ok();
}
