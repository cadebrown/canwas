//! Spatial indexing for efficient viewport queries.
//!
//! Uses an [R*-tree](https://en.wikipedia.org/wiki/R*-tree) (via [`rstar`]) to
//! provide O(log n + k) range queries over node bounding boxes, where n is the
//! total node count and k is the result count.
//!
//! This is critical for performance at scale: with 1M nodes on the canvas we
//! need sub-millisecond queries to find the ~100 nodes visible in the current
//! viewport.
//!
//! The [`SpatialIndex`] is managed internally by [`Canvas`](crate::canvas::Canvas)
//! and updated automatically when nodes are inserted, removed, or moved.

use std::collections::HashMap;

use crate::id::NodeId;
use glam::Vec2;
use rstar::{RTree, AABB};

/// An entry in the spatial index: a node ID paired with its world-space AABB.
#[derive(Debug, Clone)]
pub struct SpatialEntry {
    pub id: NodeId,
    pub envelope: AABB<[f32; 2]>,
}

impl rstar::RTreeObject for SpatialEntry {
    type Envelope = AABB<[f32; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

impl rstar::PointDistance for SpatialEntry {
    fn distance_2(&self, point: &[f32; 2]) -> f32 {
        self.envelope.distance_2(point)
    }
}

impl PartialEq for SpatialEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// R*-tree spatial index over node bounding boxes.
///
/// Provides efficient queries for:
/// - **Viewport culling**: find all nodes intersecting a rectangle
/// - **Point queries**: find nodes at a specific position (hit-testing)
/// - **Nearest neighbor**: find the closest node to a point
///
/// A side `HashMap<NodeId, AABB>` stores each node's envelope so that
/// `remove()` and `update()` can skip the O(n) scan that `rstar` would
/// otherwise require to locate an entry by ID.
pub struct SpatialIndex {
    tree: RTree<SpatialEntry>,
    envelopes: HashMap<NodeId, AABB<[f32; 2]>>,
}

impl SpatialIndex {
    pub fn new() -> Self {
        Self {
            tree: RTree::new(),
            envelopes: HashMap::new(),
        }
    }

    /// Bulk-load entries (faster than repeated individual inserts).
    pub fn from_entries(entries: Vec<SpatialEntry>) -> Self {
        let envelopes = entries.iter().map(|e| (e.id, e.envelope)).collect();
        Self {
            tree: RTree::bulk_load(entries),
            envelopes,
        }
    }

    pub fn insert(&mut self, id: NodeId, min: Vec2, max: Vec2) {
        let envelope = AABB::from_corners([min.x, min.y], [max.x, max.y]);
        self.envelopes.insert(id, envelope);
        self.tree.insert(SpatialEntry { id, envelope });
    }

    /// Remove a node by ID. Returns whether it was found.
    ///
    /// O(1) envelope lookup + O(log n) tree removal thanks to the side map.
    pub fn remove(&mut self, id: NodeId) -> bool {
        if let Some(envelope) = self.envelopes.remove(&id) {
            self.tree.remove(&SpatialEntry { id, envelope });
            true
        } else {
            false
        }
    }

    /// Update a node's bounding box (remove + re-insert).
    pub fn update(&mut self, id: NodeId, min: Vec2, max: Vec2) {
        self.remove(id);
        self.insert(id, min, max);
    }

    /// All nodes whose AABB intersects the given rectangle.
    pub fn query_rect(&self, min: Vec2, max: Vec2) -> Vec<NodeId> {
        let envelope = AABB::from_corners([min.x, min.y], [max.x, max.y]);
        self.tree
            .locate_in_envelope_intersecting(&envelope)
            .map(|entry| entry.id)
            .collect()
    }

    /// All nodes whose AABB contains the given point (hit-testing).
    pub fn query_point(&self, point: Vec2) -> Vec<NodeId> {
        let p = [point.x, point.y];
        self.tree
            .locate_all_at_point(&p)
            .map(|entry| entry.id)
            .collect()
    }

    /// Nearest node to a point.
    pub fn nearest(&self, point: Vec2) -> Option<NodeId> {
        self.tree
            .nearest_neighbor(&[point.x, point.y])
            .map(|entry| entry.id)
    }

    pub fn len(&self) -> usize {
        self.tree.size()
    }

    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0
    }

    /// Rebuild from scratch (useful after many individual mutations).
    pub fn rebuild(&mut self, entries: Vec<SpatialEntry>) {
        self.envelopes = entries.iter().map(|e| (e.id, e.envelope)).collect();
        self.tree = RTree::bulk_load(entries);
    }
}

impl Default for SpatialIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_and_query() {
        let mut index = SpatialIndex::new();
        let id1 = NodeId::new();
        let id2 = NodeId::new();

        index.insert(id1, Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0));
        index.insert(id2, Vec2::new(100.0, 100.0), Vec2::new(110.0, 110.0));

        let results = index.query_rect(Vec2::new(-5.0, -5.0), Vec2::new(15.0, 15.0));
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], id1);
    }

    #[test]
    fn point_query() {
        let mut index = SpatialIndex::new();
        let id = NodeId::new();
        index.insert(id, Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0));

        assert_eq!(index.query_point(Vec2::new(5.0, 5.0)).len(), 1);
        assert!(index.query_point(Vec2::new(20.0, 20.0)).is_empty());
    }

    #[test]
    fn remove_entry() {
        let mut index = SpatialIndex::new();
        let id = NodeId::new();
        index.insert(id, Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0));
        assert_eq!(index.len(), 1);

        assert!(index.remove(id));
        assert_eq!(index.len(), 0);
    }

    #[test]
    fn nearest_neighbor() {
        let mut index = SpatialIndex::new();
        let id1 = NodeId::new();
        let id2 = NodeId::new();
        index.insert(id1, Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0));
        index.insert(id2, Vec2::new(100.0, 100.0), Vec2::new(101.0, 101.0));

        assert_eq!(index.nearest(Vec2::new(2.0, 2.0)), Some(id1));
    }

    #[test]
    fn bulk_load_1k_entries() {
        let entries: Vec<_> = (0..1000)
            .map(|i| {
                let x = (i % 100) as f32 * 10.0;
                let y = (i / 100) as f32 * 10.0;
                SpatialEntry {
                    id: NodeId::new(),
                    envelope: AABB::from_corners([x, y], [x + 5.0, y + 5.0]),
                }
            })
            .collect();

        let index = SpatialIndex::from_entries(entries);
        assert_eq!(index.len(), 1000);

        let results = index.query_rect(Vec2::new(0.0, 0.0), Vec2::new(15.0, 15.0));
        assert!(!results.is_empty());
    }
}
