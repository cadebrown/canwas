//! RGBA color representation.
//!
//! Colors use `f32` components in `[0.0, 1.0]` for maximum compatibility
//! with GPU rendering pipelines. Named constants and conversions from
//! common formats (hex, RGBA8) are provided.

use serde::{Deserialize, Serialize};

/// An RGBA color with `f32` components in `[0.0, 1.0]`.
///
/// ```rust
/// use canwas_core::color::Color;
///
/// let red = Color::RED;
/// let custom = Color::new(0.2, 0.4, 0.8, 1.0);
/// let from_hex = Color::from_hex(0xFF6B35);
/// let arr = custom.to_array(); // [0.2, 0.4, 0.8, 1.0]
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Construct from a 24-bit hex value (e.g. `0xFF6B35`).
    pub fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// Construct from 8-bit RGBA components.
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Pack into `[r, g, b, a]` for GPU upload.
    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    pub const RED: Self = Self::rgb(1.0, 0.0, 0.0);
    pub const GREEN: Self = Self::rgb(0.0, 1.0, 0.0);
    pub const BLUE: Self = Self::rgb(0.0, 0.0, 1.0);
    pub const YELLOW: Self = Self::rgb(1.0, 1.0, 0.0);
    pub const CYAN: Self = Self::rgb(0.0, 1.0, 1.0);
    pub const MAGENTA: Self = Self::rgb(1.0, 0.0, 1.0);
    pub const GRAY: Self = Self::rgb(0.5, 0.5, 0.5);
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_hex() {
        let c = Color::from_hex(0xFF6B35);
        assert!((c.r - 1.0).abs() < 0.01);
        assert!((c.g - 0.42).abs() < 0.01);
        assert!((c.b - 0.208).abs() < 0.01);
        assert_eq!(c.a, 1.0);
    }

    #[test]
    fn from_rgba8() {
        let c = Color::from_rgba8(128, 64, 32, 255);
        assert!((c.r - 0.502).abs() < 0.01);
        assert!((c.g - 0.251).abs() < 0.01);
        assert!((c.b - 0.125).abs() < 0.01);
        assert_eq!(c.a, 1.0);
    }

    #[test]
    fn with_alpha_preserves_rgb() {
        let c = Color::RED.with_alpha(0.5);
        assert_eq!(c.r, 1.0);
        assert_eq!(c.g, 0.0);
        assert_eq!(c.b, 0.0);
        assert_eq!(c.a, 0.5);
    }

    #[test]
    fn serde_roundtrip() {
        let c = Color::new(0.1, 0.2, 0.3, 0.4);
        let json = serde_json::to_string(&c).unwrap();
        let recovered: Color = serde_json::from_str(&json).unwrap();
        assert_eq!(c, recovered);
    }
}
