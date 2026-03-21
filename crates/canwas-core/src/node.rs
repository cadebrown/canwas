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
    /// Accounts for rotation by transforming all four corners of the local
    /// bounding box and taking the enclosing AABB.
    pub fn world_bounds(&self) -> (Vec2, Vec2) {
        let half = self.content.local_half_extents();
        let corners = [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(half.x, half.y),
            Vec2::new(-half.x, half.y),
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

    /// Half-extents in local space — used for AABB computation.
    pub fn local_half_extents(&self) -> Vec2 {
        match self {
            Self::Rect { width, height, .. } | Self::Frame { width, height, .. } => {
                Vec2::new(*width / 2.0, *height / 2.0)
            }
            Self::Ellipse { radius_x, radius_y } => Vec2::new(*radius_x, *radius_y),
            Self::Line { start, end } => {
                let lo = start.min(*end);
                let hi = start.max(*end);
                (hi - lo) / 2.0
            }
            Self::Path { points, .. } => {
                if points.is_empty() {
                    return Vec2::ZERO;
                }
                let mut lo = Vec2::splat(f32::MAX);
                let mut hi = Vec2::splat(f32::MIN);
                for p in points {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
                (hi - lo) / 2.0
            }
            Self::Text {
                font_size,
                content,
                max_width,
                ..
            } => {
                let w = max_width.unwrap_or(content.len() as f32 * font_size * 0.6);
                Vec2::new(w / 2.0, *font_size / 2.0)
            }
            Self::Image { width, height, .. } => Vec2::new(*width / 2.0, *height / 2.0),
            Self::Group => Vec2::ZERO,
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
