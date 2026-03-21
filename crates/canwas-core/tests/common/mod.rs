//! Shared helpers for deterministic engine scenario tests.
//! Use fixed UUIDs so snapshots (events + final state) are stable.

use canwas_core::canvas::Canvas;
use canwas_core::events::{Command, Event};
use canwas_core::node::{NodeBuilder, NodeContent};
use glam::Vec2;
use uuid::Uuid;

pub fn node_id(n: u8) -> canwas_core::id::NodeId {
    canwas_core::id::NodeId::from_uuid(Uuid::from_bytes([
        n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]))
}

pub fn edge_id(n: u8) -> canwas_core::id::EdgeId {
    canwas_core::id::EdgeId::from_uuid(Uuid::from_bytes([
        n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]))
}

pub fn rect_node(id: u8, x: f32, y: f32, w: f32, h: f32) -> canwas_core::node::Node {
    NodeBuilder::new(NodeContent::rect(w, h))
        .id(node_id(id))
        .position(Vec2::new(x, y))
        .label(format!("node-{id}"))
        .build()
}

pub fn apply_sequence(
    canvas: &mut Canvas,
    commands: Vec<Command>,
) -> Result<Vec<Event>, canwas_core::error::CanvasError> {
    let mut out = Vec::with_capacity(commands.len());
    for cmd in commands {
        let events = canvas.apply(cmd)?;
        out.extend(events);
    }
    Ok(out)
}

#[derive(Debug, serde::Serialize)]
pub struct StateSummary {
    pub node_count: usize,
    pub edge_count: usize,
    pub selection_nodes: usize,
    pub selection_edges: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl StateSummary {
    pub fn from_canvas(canvas: &Canvas) -> Self {
        Self {
            node_count: canvas.node_count(),
            edge_count: canvas.edge_count(),
            selection_nodes: canvas.selection().nodes.len(),
            selection_edges: canvas.selection().edges.len(),
            can_undo: canvas.can_undo(),
            can_redo: canvas.can_redo(),
        }
    }
}
