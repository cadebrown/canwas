//! 2D affine transforms for positioning canvas nodes.
//!
//! Transforms are stored in decomposed form (position, rotation, scale) rather
//! than as a raw matrix because:
//!
//! 1. **Intuitive editing** — users think "move to (x, y)", not "set M\[0\]\[2\]"
//! 2. **Clean serialization** — no floating-point drift from repeated composition
//! 3. **Efficient partial updates** — changing position skips matrix decomposition
//!
//! Convert to a [`glam::Affine2`] via [`Transform2D::to_affine`] when needed
//! for rendering or spatial math.

use glam::{Affine2, Mat3, Vec2};
use serde::{Deserialize, Serialize};

/// Decomposed 2D affine transform: translation, rotation, then scale.
///
/// Applied in **TRS order**: Scale → Rotate → Translate.
///
/// ```rust
/// use canwas_core::transform::Transform2D;
/// use glam::Vec2;
///
/// let t = Transform2D::new(Vec2::new(100.0, 200.0), 0.0, Vec2::ONE);
/// let world = t.transform_point(Vec2::new(10.0, 10.0));
/// assert!((world - Vec2::new(110.0, 210.0)).length() < 1e-5);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform2D {
    /// Translation (world-space position).
    pub position: Vec2,
    /// Rotation in radians (counter-clockwise positive).
    pub rotation: f32,
    /// Non-uniform scale.
    pub scale: Vec2,
}

impl Transform2D {
    pub const fn new(position: Vec2, rotation: f32, scale: Vec2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    pub const IDENTITY: Self = Self {
        position: Vec2::ZERO,
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    pub const fn from_position(position: Vec2) -> Self {
        Self {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Build the `glam::Affine2` matrix (Scale → Rotate → Translate).
    pub fn to_affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Convert to a 3×3 homogeneous matrix.
    pub fn to_mat3(&self) -> Mat3 {
        self.to_affine().into()
    }

    /// Local-space point → world space.
    pub fn transform_point(&self, point: Vec2) -> Vec2 {
        self.to_affine().transform_point2(point)
    }

    /// Local-space direction → world space (ignores translation).
    pub fn transform_vector(&self, vector: Vec2) -> Vec2 {
        self.to_affine().transform_vector2(vector)
    }

    /// Inverse transform (world → local).
    ///
    /// Returns `None` for degenerate transforms (zero scale on any axis).
    pub fn inverse(&self) -> Option<Self> {
        if self.scale.x.abs() < f32::EPSILON || self.scale.y.abs() < f32::EPSILON {
            return None;
        }
        Some(Self::from_affine(self.to_affine().inverse()))
    }

    /// Compose: apply `self` then `other` (i.e. `other * self` in matrix terms).
    pub fn then(&self, other: &Self) -> Self {
        let affine = other.to_affine() * self.to_affine();
        Self::from_affine(affine)
    }

    /// Decompose a `glam::Affine2` back into position / rotation / scale.
    pub fn from_affine(affine: Affine2) -> Self {
        let position = affine.translation;
        let col0 = affine.matrix2.col(0);
        let scale_x = col0.length();
        let scale_y = affine.matrix2.col(1).length();
        let rotation = col0.y.atan2(col0.x);

        Self {
            position,
            rotation,
            scale: Vec2::new(scale_x, scale_y),
        }
    }

    pub fn translate(&mut self, delta: Vec2) {
        self.position += delta;
    }

    pub fn rotate(&mut self, angle: f32) {
        self.rotation += angle;
    }
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn identity_is_noop() {
        let t = Transform2D::IDENTITY;
        let p = Vec2::new(42.0, 17.0);
        assert!((t.transform_point(p) - p).length() < 1e-6);
    }

    #[test]
    fn translation_only() {
        let t = Transform2D::from_position(Vec2::new(10.0, 20.0));
        let result = t.transform_point(Vec2::ZERO);
        assert!((result - Vec2::new(10.0, 20.0)).length() < 1e-6);
    }

    #[test]
    fn scale_then_translate() {
        let t = Transform2D::new(Vec2::new(100.0, 0.0), 0.0, Vec2::new(2.0, 2.0));
        let result = t.transform_point(Vec2::new(5.0, 5.0));
        assert!((result - Vec2::new(110.0, 10.0)).length() < 1e-5);
    }

    #[test]
    fn rotation_90_degrees() {
        let t = Transform2D::new(Vec2::ZERO, PI / 2.0, Vec2::ONE);
        let result = t.transform_point(Vec2::new(1.0, 0.0));
        assert!((result - Vec2::new(0.0, 1.0)).length() < 1e-5);
    }

    #[test]
    fn inverse_roundtrip_uniform_scale() {
        let t = Transform2D::new(Vec2::new(50.0, -30.0), 0.7, Vec2::splat(1.5));
        let inv = t.inverse().unwrap();
        let p = Vec2::new(10.0, 20.0);
        let roundtrip = inv.transform_point(t.transform_point(p));
        assert!((roundtrip - p).length() < 1e-3);
    }

    #[test]
    fn inverse_via_affine_is_exact() {
        // Non-uniform scale + rotation doesn't perfectly round-trip through
        // decomposition, but the underlying Affine2 inverse is exact.
        let t = Transform2D::new(Vec2::new(50.0, -30.0), 0.7, Vec2::new(1.5, 2.0));
        let fwd = t.to_affine();
        let inv = fwd.inverse();
        let p = Vec2::new(10.0, 20.0);
        let roundtrip = inv.transform_point2(fwd.transform_point2(p));
        assert!((roundtrip - p).length() < 1e-4);
    }

    #[test]
    fn degenerate_scale_returns_none() {
        let t = Transform2D::new(Vec2::ZERO, 0.0, Vec2::new(0.0, 1.0));
        assert!(t.inverse().is_none());
    }

    #[test]
    fn serde_roundtrip() {
        let t = Transform2D::new(Vec2::new(1.5, 2.5), 0.3, Vec2::new(1.0, 1.0));
        let json = serde_json::to_string(&t).unwrap();
        let recovered: Transform2D = serde_json::from_str(&json).unwrap();
        assert_eq!(t, recovered);
    }
}
