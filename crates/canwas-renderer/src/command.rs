//! Render commands — the GPU-agnostic drawing instruction set.
//!
//! The engine produces a `Vec<RenderCommand>` per frame; each backend
//! translates these into API-specific draw calls.
//!
//! All coordinates are in **world space** — node positions after
//! [`canwas_core::transform::Transform2D`], independent of the camera.
//!
//! The **camera** (`canwas_core::viewport::Viewport`: pan, zoom, `screen_size`) is applied only
//! in each backend’s `begin_frame` (e.g. `Viewport::world_to_clip_column_major3` for WebGL).
//! Do not bake viewport offsets into `RenderCommand` geometry.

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
    DrawCubicBezier {
        from: Vec2,
        ctrl1: Vec2,
        ctrl2: Vec2,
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
        align: TextAlign,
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
    /// Efficient grid rendering — the backend iterates grid points internally.
    DrawGrid {
        spacing: f32,
        world_min: Vec2,
        world_max: Vec2,
        dot_radius: f32,
        color: Color,
    },
    /// Origin marker dot (rendered larger than grid dots).
    DrawOriginMarker {
        radius: f32,
        color: Color,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl Default for TextAlign {
    fn default() -> Self {
        Self::Left
    }
}
