//! Canvas nodes — the fundamental building blocks of canvas content.
//!
//! A [`Node`] combines identity, spatial transform, visual style, and
//! type-specific content. Nodes are created via [`NodeBuilder`] and
//! inserted into the canvas via [`Command::InsertNode`](crate::events::Command::InsertNode).
//!
//! ## Node Types
//!
//! ```text
//! NodeContent
//! ├── Rect      Rounded rectangle
//! ├── Ellipse   Circle or ellipse
//! ├── Line      Single line segment
//! ├── Path      Polyline or polygon
//! ├── Text      Rich text block
//! ├── Image     Raster image reference
//! ├── Group     Container for child nodes
//! └── Frame     Artboard / clipping container
//! ```

use crate::id::NodeId;
use crate::style::Style;
use crate::transform::Transform2D;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A node on the infinite canvas.
///
/// Every visible element — shapes, text, images, groups — is a node with a
/// unique ID, transform, style, and type-specific content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub label: Option<String>,
    pub transform: Transform2D,
    pub content: NodeContent,
    pub style: Style,
    pub z_index: i32,
    pub visible: bool,
    pub locked: bool,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub metadata: HashMap<String, serde_json::Value>,
}

impl Node {
    /// Axis-aligned bounding box in world space as `(min, max)`.
    ///
    /// Uses the true local axis-aligned bounds of the content (e.g. line segment
    /// endpoints), transforms all four corners, then takes the enclosing AABB.
    pub fn world_bounds(&self) -> (Vec2, Vec2) {
        let (lmin, lmax) = self.content.local_axis_bounds();
        let corners = [
            Vec2::new(lmin.x, lmin.y),
            Vec2::new(lmax.x, lmin.y),
            Vec2::new(lmax.x, lmax.y),
            Vec2::new(lmin.x, lmax.y),
        ];

        let mut min = Vec2::splat(f32::MAX);
        let mut max = Vec2::splat(f32::MIN);

        for corner in &corners {
            let world = self.transform.transform_point(*corner);
            min = min.min(world);
            max = max.max(world);
        }

        (min, max)
    }

    /// Expanded world AABB for the spatial index so thin geometry (lines, strokes)
    /// stays discoverable by point queries.
    pub fn spatial_envelope(&self) -> (Vec2, Vec2) {
        let (mut min, mut max) = self.world_bounds();
        let pad = self.pick_slop_world();
        min -= Vec2::splat(pad);
        max += Vec2::splat(pad);
        (min, max)
    }

    fn pick_slop_world(&self) -> f32 {
        let sw = self.style.stroke.as_ref().map(|s| s.width).unwrap_or(1.0);
        (sw * 0.5 + 6.0).max(6.0)
    }

    /// Precise hit test in world space (shape geometry, not just the spatial AABB).
    pub fn hit_contains_world(&self, world: Vec2) -> bool {
        if !self.visible {
            return false;
        }
        match &self.content {
            NodeContent::Line { start, end } => {
                let w0 = self.transform.transform_point(*start);
                let w1 = self.transform.transform_point(*end);
                let sw = self.style.stroke.as_ref().map(|s| s.width).unwrap_or(1.0);
                let tol = (sw * 0.5).max(4.0);
                point_segment_distance_sq(world, w0, w1) <= tol * tol
            }
            NodeContent::Path { points, closed } => {
                if points.len() < 2 {
                    return false;
                }
                let Some(inv) = self.transform.inverse() else {
                    return false;
                };
                let lp = inv.transform_point(world);
                let sw = self.style.stroke.as_ref().map(|s| s.width).unwrap_or(1.0);
                let tol = (sw * 0.5).max(4.0);
                if *closed && points.len() >= 3 && point_in_polygon(lp, points.as_slice()) {
                    return true;
                }
                polyline_min_distance_sq(lp, points.as_slice(), *closed) <= tol * tol
            }
            NodeContent::Group => false,
            _ => {
                let Some(inv) = self.transform.inverse() else {
                    return false;
                };
                let p = inv.transform_point(world);
                let sw = self.style.stroke.as_ref().map(|s| s.width).unwrap_or(1.0);
                self.content.contains_local_point(p, sw)
            }
        }
    }
}

/// Type-specific content and intrinsic geometry of a node.
///
/// Coordinates are in the node's local space, centered on the transform origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum NodeContent {
    Rect {
        width: f32,
        height: f32,
        #[serde(default)]
        corner_radius: f32,
    },
    Ellipse {
        radius_x: f32,
        radius_y: f32,
    },
    Line {
        start: Vec2,
        end: Vec2,
    },
    Path {
        points: Vec<Vec2>,
        closed: bool,
    },
    Text {
        content: String,
        font_size: f32,
        #[serde(default = "default_font_family")]
        font_family: String,
        max_width: Option<f32>,
    },
    Image {
        source: ImageSource,
        width: f32,
        height: f32,
    },
    Group,
    Frame {
        width: f32,
        height: f32,
        clip_content: bool,
    },
}

fn default_font_family() -> String {
    "sans-serif".to_string()
}

impl NodeContent {
    pub fn rect(width: f32, height: f32) -> Self {
        Self::Rect {
            width,
            height,
            corner_radius: 0.0,
        }
    }

    pub fn rounded_rect(width: f32, height: f32, corner_radius: f32) -> Self {
        Self::Rect {
            width,
            height,
            corner_radius,
        }
    }

    pub fn circle(radius: f32) -> Self {
        Self::Ellipse {
            radius_x: radius,
            radius_y: radius,
        }
    }

    pub fn ellipse(radius_x: f32, radius_y: f32) -> Self {
        Self::Ellipse { radius_x, radius_y }
    }

    pub fn text(content: impl Into<String>, font_size: f32) -> Self {
        Self::Text {
            content: content.into(),
            font_size,
            font_family: default_font_family(),
            max_width: None,
        }
    }

    /// Tight axis-aligned bounds in **local space** (before node transform).
    pub fn local_axis_bounds(&self) -> (Vec2, Vec2) {
        match self {
            Self::Rect { width, height, .. } | Self::Frame { width, height, .. } => {
                let hw = width / 2.0;
                let hh = height / 2.0;
                (Vec2::new(-hw, -hh), Vec2::new(hw, hh))
            }
            Self::Ellipse { radius_x, radius_y } => (
                Vec2::new(-radius_x, -radius_y),
                Vec2::new(*radius_x, *radius_y),
            ),
            Self::Line { start, end } => {
                let lo = start.min(*end);
                let hi = start.max(*end);
                (lo, hi)
            }
            Self::Path { points, .. } => {
                if points.is_empty() {
                    return (Vec2::ZERO, Vec2::ZERO);
                }
                let mut lo = Vec2::splat(f32::MAX);
                let mut hi = Vec2::splat(f32::MIN);
                for p in points {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
                (lo, hi)
            }
            Self::Text {
                font_size,
                content,
                max_width,
                ..
            } => {
                let w = max_width.unwrap_or(content.len() as f32 * font_size * 0.6);
                let hw = w / 2.0;
                let hh = font_size / 2.0;
                (Vec2::new(-hw, -hh), Vec2::new(hw, hh))
            }
            Self::Image { width, height, .. } => {
                let hw = width / 2.0;
                let hh = height / 2.0;
                (Vec2::new(-hw, -hh), Vec2::new(hw, hh))
            }
            Self::Group => (Vec2::ZERO, Vec2::ZERO),
        }
    }

    /// Half-extents in local space — used for legacy helpers and sizing hints.
    pub fn local_half_extents(&self) -> Vec2 {
        let (lo, hi) = self.local_axis_bounds();
        (hi - lo) / 2.0
    }

    /// Point-in-shape in local space (node origin = transform pivot).
    pub fn contains_local_point(&self, p: Vec2, stroke_width: f32) -> bool {
        match self {
            Self::Rect {
                width,
                height,
                corner_radius,
            } => rounded_rect_contains(p.x, p.y, width / 2.0, height / 2.0, *corner_radius),
            Self::Ellipse { radius_x, radius_y } => {
                if radius_x.abs() < f32::EPSILON || radius_y.abs() < f32::EPSILON {
                    return false;
                }
                let nx = p.x / radius_x;
                let ny = p.y / radius_y;
                nx * nx + ny * ny <= 1.0
            }
            Self::Line { start, end } => {
                let tol = (stroke_width * 0.5).max(4.0);
                point_segment_distance_sq(p, *start, *end) <= tol * tol
            }
            Self::Path { points, closed } => {
                if points.len() < 2 {
                    return false;
                }
                let tol = (stroke_width * 0.5).max(4.0);
                if *closed && points.len() >= 3 && point_in_polygon(p, points.as_slice()) {
                    return true;
                }
                polyline_min_distance_sq(p, points.as_slice(), *closed) <= tol * tol
            }
            Self::Text {
                font_size,
                content,
                max_width,
                ..
            } => {
                let w = max_width.unwrap_or(content.len() as f32 * font_size * 0.6);
                let hw = w / 2.0;
                let hh = font_size / 2.0;
                p.x.abs() <= hw && p.y.abs() <= hh
            }
            Self::Image { width, height, .. } => {
                let hw = width / 2.0;
                let hh = height / 2.0;
                p.x.abs() <= hw && p.y.abs() <= hh
            }
            Self::Frame { width, height, .. } => {
                let hw = width / 2.0;
                let hh = height / 2.0;
                p.x.abs() <= hw && p.y.abs() <= hh
            }
            Self::Group => false,
        }
    }

    /// Human-readable type name for display/logging.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Rect { .. } => "Rect",
            Self::Ellipse { .. } => "Ellipse",
            Self::Line { .. } => "Line",
            Self::Path { .. } => "Path",
            Self::Text { .. } => "Text",
            Self::Image { .. } => "Image",
            Self::Group => "Group",
            Self::Frame { .. } => "Frame",
        }
    }
}

/// Source reference for image content.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageSource {
    Url(String),
    Path(String),
    Embedded { data: Vec<u8>, mime_type: String },
}

/// Fluent builder for constructing [`Node`] instances.
///
/// ```rust
/// use canwas_core::prelude::*;
///
/// let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
///     .label("my-rect")
///     .position(Vec2::new(50.0, 50.0))
///     .style(Style::default().with_fill(Color::RED))
///     .z_index(5)
///     .build();
/// ```
pub struct NodeBuilder {
    node: Node,
}

impl NodeBuilder {
    pub fn new(content: NodeContent) -> Self {
        Self {
            node: Node {
                id: NodeId::new(),
                label: None,
                transform: Transform2D::IDENTITY,
                content,
                style: Style::default(),
                z_index: 0,
                visible: true,
                locked: false,
                parent: None,
                children: Vec::new(),
                metadata: HashMap::new(),
            },
        }
    }

    pub fn id(mut self, id: NodeId) -> Self {
        self.node.id = id;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.node.label = Some(label.into());
        self
    }

    pub fn position(mut self, pos: Vec2) -> Self {
        self.node.transform.position = pos;
        self
    }

    pub fn transform(mut self, transform: Transform2D) -> Self {
        self.node.transform = transform;
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.node.style = style;
        self
    }

    pub fn z_index(mut self, z: i32) -> Self {
        self.node.z_index = z;
        self
    }

    pub fn visible(mut self, v: bool) -> Self {
        self.node.visible = v;
        self
    }

    pub fn locked(mut self, l: bool) -> Self {
        self.node.locked = l;
        self
    }

    pub fn metadata(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.node.metadata.insert(key.into(), value);
        self
    }

    pub fn build(self) -> Node {
        self.node
    }
}

fn point_segment_distance_sq(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let ap = p - a;
    let ab_len_sq = ab.length_squared().max(f32::EPSILON);
    let t = (ap.dot(ab) / ab_len_sq).clamp(0.0, 1.0);
    let closest = a + ab * t;
    (p - closest).length_squared()
}

fn polyline_min_distance_sq(p: Vec2, points: &[Vec2], closed: bool) -> f32 {
    if points.len() < 2 {
        return f32::MAX;
    }
    let mut d = f32::MAX;
    for i in 0..points.len() - 1 {
        d = d.min(point_segment_distance_sq(p, points[i], points[i + 1]));
    }
    if closed && points.len() >= 2 {
        d = d.min(point_segment_distance_sq(
            p,
            *points.last().unwrap(),
            points[0],
        ));
    }
    d
}

/// Even-odd ray cast (local space).
fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let dy = b.y - a.y;
        if dy.abs() < 1e-8 {
            continue;
        }
        if (a.y > p.y) == (b.y > p.y) {
            continue;
        }
        let x_int = a.x + (p.y - a.y) * (b.x - a.x) / dy;
        if p.x < x_int {
            inside = !inside;
        }
    }
    inside
}

/// Rounded rectangle centered at origin, half-width `hw`, half-height `hh`.
fn rounded_rect_contains(x: f32, y: f32, hw: f32, hh: f32, corner_radius: f32) -> bool {
    let ax = x.abs();
    let ay = y.abs();
    if ax > hw || ay > hh {
        return false;
    }
    let r = corner_radius.min(hw).min(hh).max(0.0);
    if r < 1e-4 {
        return true;
    }
    let bx = hw - r;
    let by = hh - r;
    if ax <= bx || ay <= by {
        return true;
    }
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy <= r * r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn builder_creates_valid_node() {
        let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .label("test-rect")
            .position(Vec2::new(50.0, 50.0))
            .z_index(3)
            .build();

        assert_eq!(node.label.as_deref(), Some("test-rect"));
        assert_eq!(node.transform.position, Vec2::new(50.0, 50.0));
        assert_eq!(node.z_index, 3);
        assert!(node.visible);
        assert!(!node.locked);
    }

    #[test]
    fn world_bounds_no_rotation() {
        let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .position(Vec2::new(200.0, 150.0))
            .build();
        let (min, max) = node.world_bounds();
        assert!((min - Vec2::new(150.0, 120.0)).length() < 1e-4);
        assert!((max - Vec2::new(250.0, 180.0)).length() < 1e-4);
    }

    #[test]
    fn circle_bounds_are_square() {
        let node = NodeBuilder::new(NodeContent::circle(50.0))
            .position(Vec2::ZERO)
            .build();
        let (min, max) = node.world_bounds();
        assert!((min - Vec2::new(-50.0, -50.0)).length() < 1e-4);
        assert!((max - Vec2::new(50.0, 50.0)).length() < 1e-4);
    }

    #[test]
    fn node_serde_roundtrip() {
        let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .label("test")
            .position(Vec2::new(10.0, 20.0))
            .style(Style::default().with_fill(Color::RED))
            .build();

        let json = serde_json::to_string_pretty(&node).unwrap();
        let recovered: Node = serde_json::from_str(&json).unwrap();
        assert_eq!(node, recovered);
    }

    #[test]
    fn content_type_names() {
        assert_eq!(NodeContent::rect(1.0, 1.0).type_name(), "Rect");
        assert_eq!(NodeContent::circle(1.0).type_name(), "Ellipse");
        assert_eq!(NodeContent::text("hi", 12.0).type_name(), "Text");
        assert_eq!(NodeContent::Group.type_name(), "Group");
    }

    #[test]
    fn content_constructors() {
        match NodeContent::rect(10.0, 20.0) {
            NodeContent::Rect {
                width,
                height,
                corner_radius,
            } => {
                assert_eq!(width, 10.0);
                assert_eq!(height, 20.0);
                assert_eq!(corner_radius, 0.0);
            }
            _ => panic!("expected Rect"),
        }

        match NodeContent::circle(5.0) {
            NodeContent::Ellipse { radius_x, radius_y } => {
                assert_eq!(radius_x, 5.0);
                assert_eq!(radius_y, 5.0);
            }
            _ => panic!("expected Ellipse"),
        }
    }
}
