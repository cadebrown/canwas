//! Visual style types for canvas nodes.
//!
//! Styles control how nodes are rendered. Every node has a [`Style`] that
//! defines its fill, stroke, and opacity. The style system is renderer-agnostic:
//! the same style produces appropriate output whether targeting SVG, WebGPU,
//! or a terminal.

use crate::color::Color;
use serde::{Deserialize, Serialize};

/// Complete visual style for a node.
///
/// ```rust
/// use canwas_core::prelude::*;
///
/// let style = Style::default()
///     .with_fill(Color::BLUE)
///     .with_stroke(Stroke::new(Color::BLACK, 2.0))
///     .with_opacity(0.8);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    pub opacity: f32,
}

impl Style {
    pub fn with_fill(mut self, color: Color) -> Self {
        self.fill = Some(Fill { color });
        self
    }

    pub fn with_stroke(mut self, stroke: Stroke) -> Self {
        self.stroke = Some(stroke);
        self
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Some(Fill {
                color: Color::WHITE,
            }),
            stroke: Some(Stroke {
                color: Color::BLACK,
                width: 1.0,
                line_cap: LineCap::Butt,
                line_join: LineJoin::Miter,
                dash_pattern: None,
            }),
            opacity: 1.0,
        }
    }
}

/// Solid color fill.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub color: Color,
}

/// Stroke (outline) with configurable width and line properties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub dash_pattern: Option<DashPattern>,
}

impl Stroke {
    pub fn new(color: Color, width: f32) -> Self {
        Self {
            color,
            width,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            dash_pattern: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

/// Alternating dash and gap lengths for dashed strokes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashPattern {
    pub segments: Vec<f32>,
    pub offset: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_fill_and_stroke() {
        let s = Style::default();
        assert!(s.fill.is_some());
        assert!(s.stroke.is_some());
        assert_eq!(s.opacity, 1.0);
    }

    #[test]
    fn builder_pattern() {
        let s = Style::default()
            .with_fill(Color::RED)
            .with_stroke(Stroke::new(Color::BLUE, 3.0))
            .with_opacity(0.5);
        assert_eq!(s.fill.unwrap().color, Color::RED);
        assert_eq!(s.stroke.as_ref().unwrap().color, Color::BLUE);
        assert_eq!(s.stroke.as_ref().unwrap().width, 3.0);
        assert_eq!(s.opacity, 0.5);
    }

    #[test]
    fn serde_roundtrip() {
        let s = Style::default()
            .with_fill(Color::from_hex(0xFF6B35))
            .with_stroke(Stroke::new(Color::BLACK, 2.0));
        let json = serde_json::to_string_pretty(&s).unwrap();
        let recovered: Style = serde_json::from_str(&json).unwrap();
        assert_eq!(s, recovered);
    }
}
