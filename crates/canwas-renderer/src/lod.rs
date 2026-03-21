//! Level-of-detail (LOD) system for rendering at different zoom levels.
//!
//! When viewing 1M nodes, most are far away and can be rendered as simplified
//! shapes or dots. The LOD system picks the right detail level based on the
//! node's screen-space area.

use serde::{Deserialize, Serialize};

/// Detail level for rendering a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LodLevel {
    Hidden,
    Dot,
    Simplified,
    Full,
}

/// Policy for determining LOD from screen-space metrics.
pub trait LodPolicy {
    fn determine(&self, screen_area: f32, zoom: f32) -> LodLevel;
}

/// Default threshold-based LOD policy.
///
/// ```text
/// screen_area ≥ full_threshold       → Full
/// screen_area ≥ simplified_threshold → Simplified
/// screen_area ≥ dot_threshold        → Dot
/// otherwise                          → Hidden
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultLodPolicy {
    /// Minimum screen-space area (px²) for full detail.
    pub full_threshold: f32,
    /// Minimum screen-space area (px²) for simplified rendering.
    pub simplified_threshold: f32,
    /// Minimum screen-space area (px²) for a dot.
    pub dot_threshold: f32,
}

impl Default for DefaultLodPolicy {
    fn default() -> Self {
        Self {
            full_threshold: 400.0,
            simplified_threshold: 25.0,
            dot_threshold: 1.0,
        }
    }
}

impl LodPolicy for DefaultLodPolicy {
    fn determine(&self, screen_area: f32, _zoom: f32) -> LodLevel {
        if screen_area >= self.full_threshold {
            LodLevel::Full
        } else if screen_area >= self.simplified_threshold {
            LodLevel::Simplified
        } else if screen_area >= self.dot_threshold {
            LodLevel::Dot
        } else {
            LodLevel::Hidden
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_thresholds() {
        let policy = DefaultLodPolicy::default();
        assert_eq!(policy.determine(1000.0, 1.0), LodLevel::Full);
        assert_eq!(policy.determine(100.0, 1.0), LodLevel::Simplified);
        assert_eq!(policy.determine(10.0, 1.0), LodLevel::Dot);
        assert_eq!(policy.determine(0.5, 1.0), LodLevel::Hidden);
    }

    #[test]
    fn lod_ordering() {
        assert!(LodLevel::Hidden < LodLevel::Dot);
        assert!(LodLevel::Dot < LodLevel::Simplified);
        assert!(LodLevel::Simplified < LodLevel::Full);
    }
}
