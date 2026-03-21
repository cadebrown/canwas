//! Render commands — the GPU-agnostic drawing instruction set.
//!
//! The engine produces a `Vec<RenderCommand>` per frame; each backend
//! translates these into API-specific draw calls.

use canwas_core::color::Color;
use canwas_core::style::{Fill, Stroke};
use canwas_core::transform::Transform2D;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// A single drawing instruction in the render command buffer.
///
/// Commands are sorted and batched by the pipeline for optimal rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RenderCommand {
    Clear {
        color: Color,
    },
    PushTransform(Transform2D),
    PopTransform,
    SetClip {
        min: Vec2,
        max: Vec2,
    },
    ClearClip,
    DrawRect {
        min: Vec2,
        max: Vec2,
        corner_radius: f32,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    DrawEllipse {
        center: Vec2,
        radius: Vec2,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    DrawLine {
        from: Vec2,
        to: Vec2,
        stroke: Stroke,
    },
    DrawPath {
        points: Vec<Vec2>,
        closed: bool,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    DrawText {
        position: Vec2,
        content: String,
        font_size: f32,
        font_family: String,
        color: Color,
    },
    DrawImage {
        min: Vec2,
        max: Vec2,
        source: String,
    },
    /// Simplified representation for very distant nodes (LOD optimization).
    DrawDot {
        center: Vec2,
        radius: f32,
        color: Color,
    },
}
