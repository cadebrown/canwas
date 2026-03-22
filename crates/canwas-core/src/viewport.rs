//! Viewport (camera) for viewing the infinite canvas.
//!
//! The viewport maps between two coordinate spaces:
//!
//! ```text
//!   World Space (infinite)            Screen Space (pixels)
//!  ┌───────────────────────┐         ┌──────────────┐
//!  │                       │         │              │
//!  │    ┌──────────┐       │  ────►  │              │
//!  │    │ viewport │       │  zoom   │              │
//!  │    └──────────┘       │  + pan  │              │
//!  │                       │         └──────────────┘
//!  └───────────────────────┘
//! ```

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Camera into the infinite canvas.
///
/// - **center**: world-space point at the screen's center
/// - **zoom**: scale factor (1.0 = 100%, 0.5 = see 2× more, 2.0 = zoomed in)
/// - **screen_size**: display dimensions in pixels
///
/// ```rust
/// use canwas_core::viewport::Viewport;
/// use glam::Vec2;
///
/// let vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(1920.0, 1080.0));
/// let world = vp.screen_to_world(Vec2::new(960.0, 540.0));
/// assert!((world - Vec2::ZERO).length() < 1e-5);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub center: Vec2,
    pub zoom: f32,
    pub screen_size: Vec2,
}

impl Viewport {
    pub fn new(center: Vec2, zoom: f32, screen_size: Vec2) -> Self {
        Self {
            center,
            zoom: zoom.max(f32::EPSILON),
            screen_size,
        }
    }

    /// Screen pixels → world coordinates.
    pub fn screen_to_world(&self, screen_pos: Vec2) -> Vec2 {
        let half = self.screen_size / 2.0;
        self.center + (screen_pos - half) / self.zoom
    }

    /// World coordinates → screen pixels.
    pub fn world_to_screen(&self, world_pos: Vec2) -> Vec2 {
        let half = self.screen_size / 2.0;
        half + (world_pos - self.center) * self.zoom
    }

    /// AABB of the visible world region as `(min, max)`.
    pub fn world_bounds(&self) -> (Vec2, Vec2) {
        let half_extent = self.screen_size / (2.0 * self.zoom);
        (self.center - half_extent, self.center + half_extent)
    }

    /// Whether a world-space AABB is at least partially visible.
    pub fn intersects_aabb(&self, min: Vec2, max: Vec2) -> bool {
        let (vp_min, vp_max) = self.world_bounds();
        !(max.x < vp_min.x || min.x > vp_max.x || max.y < vp_min.y || min.y > vp_max.y)
    }

    /// Zoom toward a screen point, keeping the world position under the cursor fixed.
    pub fn zoom_toward(&mut self, screen_point: Vec2, zoom_factor: f32) {
        let world_before = self.screen_to_world(screen_point);
        self.zoom = (self.zoom * zoom_factor).max(f32::EPSILON);
        let world_after = self.screen_to_world(screen_point);
        self.center += world_before - world_after;
    }

    /// Pan by a screen-space pixel delta.
    pub fn pan(&mut self, screen_delta: Vec2) {
        self.center -= screen_delta / self.zoom;
    }

    /// **Camera only:** column-major 3×3 affine that maps **world** `(x, y)` into WebGL clip space
    /// `[-1, 1]²` (Y flipped so +Y is down on screen, matching CSS / Canvas2D).
    ///
    /// - **World space** — node geometry after [`crate::transform::Transform2D`] (what [`RenderCommand`] uses).
    /// - **Not mixed** with node matrices here; the pipeline emits world-space coordinates and this matrix
    ///   is the single viewport / pan-zoom transform applied in `begin_frame`.
    ///
    /// Pass to `uniformMatrix3fv(..., false, &arr)` (transpose `false`).
    pub fn world_to_clip_column_major3(&self) -> [f32; 9] {
        let z = self.zoom;
        let cx = self.center.x;
        let cy = self.center.y;
        // Avoid div-by-zero / inf uniforms if layout hasn't reported a size yet.
        let hw = (self.screen_size.x * 0.5).max(1.0);
        let hh = (self.screen_size.y * 0.5).max(1.0);
        let sx = z / hw;
        let sy = -z / hh;
        let tx = -cx * sx;
        let ty = -cy * sy;
        // Column-major columns: (sx,0,tx), (0,sy,ty), (0,0,1)
        [sx, 0.0, 0.0, 0.0, sy, 0.0, tx, ty, 1.0]
    }

    /// World-space distance represented by one screen pixel.
    pub fn world_units_per_pixel(&self) -> f32 {
        1.0 / self.zoom
    }

    /// Reposition the viewport to show the given world-space bounds with padding.
    pub fn fit_to_bounds(&mut self, min: Vec2, max: Vec2, padding: f32) {
        let size = max - min + Vec2::splat(padding * 2.0);
        self.center = (min + max) / 2.0;
        let zoom_x = self.screen_size.x / size.x;
        let zoom_y = self.screen_size.y / size.y;
        self.zoom = zoom_x.min(zoom_y).max(f32::EPSILON);
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_center_maps_to_world_center() {
        let vp = Viewport::new(Vec2::new(50.0, 50.0), 1.0, Vec2::new(800.0, 600.0));
        let world = vp.screen_to_world(Vec2::new(400.0, 300.0));
        assert!((world - Vec2::new(50.0, 50.0)).length() < 1e-5);
    }

    #[test]
    fn world_to_screen_roundtrip() {
        let vp = Viewport::new(Vec2::new(100.0, 200.0), 2.0, Vec2::new(1920.0, 1080.0));
        let world = Vec2::new(150.0, 250.0);
        let screen = vp.world_to_screen(world);
        let recovered = vp.screen_to_world(screen);
        assert!((recovered - world).length() < 1e-4);
    }

    #[test]
    fn zoom_out_sees_more() {
        let vp1 = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        let vp2 = Viewport::new(Vec2::ZERO, 0.5, Vec2::new(800.0, 600.0));
        let (_, max1) = vp1.world_bounds();
        let (_, max2) = vp2.world_bounds();
        assert!(max2.x > max1.x);
        assert!(max2.y > max1.y);
    }

    #[test]
    fn aabb_intersection() {
        let vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(100.0, 100.0));
        assert!(vp.intersects_aabb(Vec2::new(-10.0, -10.0), Vec2::new(10.0, 10.0)));
        assert!(!vp.intersects_aabb(Vec2::new(200.0, 200.0), Vec2::new(300.0, 300.0)));
        assert!(vp.intersects_aabb(Vec2::new(40.0, 40.0), Vec2::new(60.0, 60.0)));
    }

    #[test]
    fn pan_moves_center() {
        let mut vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        vp.pan(Vec2::new(100.0, 0.0));
        assert!((vp.center.x - (-100.0)).abs() < 1e-5);
    }

    #[test]
    fn clip_matrix_maps_camera_center_to_clip_origin() {
        let vp = Viewport::new(Vec2::new(42.0, -17.0), 2.0, Vec2::new(800.0, 600.0));
        let m = vp.world_to_clip_column_major3();
        let wx = vp.center.x;
        let wy = vp.center.y;
        let clip_x = m[0] * wx + m[3] * wy + m[6];
        let clip_y = m[1] * wx + m[4] * wy + m[7];
        assert!(clip_x.abs() < 1e-4, "clip_x={clip_x}");
        assert!(clip_y.abs() < 1e-4, "clip_y={clip_y}");
    }

    #[test]
    fn zoom_toward_preserves_world_point() {
        let mut vp = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(800.0, 600.0));
        let cursor = Vec2::new(200.0, 150.0);
        let world_before = vp.screen_to_world(cursor);
        vp.zoom_toward(cursor, 2.0);
        let world_after = vp.screen_to_world(cursor);
        assert!((world_before - world_after).length() < 1e-3);
    }

    #[test]
    fn serde_roundtrip() {
        let vp = Viewport::new(Vec2::new(100.0, -50.0), 1.5, Vec2::new(1920.0, 1080.0));
        let json = serde_json::to_string(&vp).unwrap();
        let recovered: Viewport = serde_json::from_str(&json).unwrap();
        assert_eq!(vp, recovered);
    }
}
