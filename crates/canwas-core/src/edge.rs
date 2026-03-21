//! Edges connecting nodes on the canvas.
//!
//! Edges represent relationships between nodes: flowchart arrows, dependency
//! links, mind-map branches, or any connection visualization. Each edge
//! references a source and target [`NodeId`](crate::id::NodeId).

use crate::color::Color;
use crate::id::{EdgeId, NodeId};
use crate::style::Stroke;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// A directed edge between two nodes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub label: Option<String>,
    pub stroke: Stroke,
    pub edge_type: EdgeType,
    pub routing: EdgeRouting,
}

impl Edge {
    pub fn new(from: NodeId, to: NodeId) -> Self {
        Self {
            id: EdgeId::new(),
            from,
            to,
            label: None,
            stroke: Stroke::new(Color::BLACK, 1.0),
            edge_type: EdgeType::default(),
            routing: EdgeRouting::default(),
        }
    }

    pub fn with_id(mut self, id: EdgeId) -> Self {
        self.id = id;
        self
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_stroke(mut self, stroke: Stroke) -> Self {
        self.stroke = stroke;
        self
    }

    pub fn with_edge_type(mut self, edge_type: EdgeType) -> Self {
        self.edge_type = edge_type;
        self
    }

    pub fn with_routing(mut self, routing: EdgeRouting) -> Self {
        self.routing = routing;
        self
    }
}

/// Visual type of the edge, controlling endpoint markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeType {
    Line,
    Arrow,
    Bidirectional,
    Dependency,
}

impl Default for EdgeType {
    fn default() -> Self {
        Self::Arrow
    }
}

/// How the edge path is routed between its endpoints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EdgeRouting {
    Direct,
    Orthogonal,
    Bezier { control1: Vec2, control2: Vec2 },
    Waypoints(Vec<Vec2>),
}

impl Default for EdgeRouting {
    fn default() -> Self {
        Self::Direct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construction() {
        let from = NodeId::new();
        let to = NodeId::new();
        let edge = Edge::new(from, to)
            .with_label("depends on")
            .with_edge_type(EdgeType::Dependency);

        assert_eq!(edge.from, from);
        assert_eq!(edge.to, to);
        assert_eq!(edge.label.as_deref(), Some("depends on"));
        assert_eq!(edge.edge_type, EdgeType::Dependency);
    }

    #[test]
    fn serde_roundtrip() {
        let edge = Edge::new(NodeId::new(), NodeId::new())
            .with_label("test")
            .with_routing(EdgeRouting::Bezier {
                control1: Vec2::new(10.0, 20.0),
                control2: Vec2::new(30.0, 40.0),
            });

        let json = serde_json::to_string_pretty(&edge).unwrap();
        let recovered: Edge = serde_json::from_str(&json).unwrap();
        assert_eq!(edge, recovered);
    }
}
