//! The canvas state machine — the heart of the engine.
//!
//! [`Canvas`] holds all nodes, edges, spatial index, selection state, and
//! undo/redo history. It is the single source of truth for canvas state.
//!
//! ## Mutation Contract
//!
//! State is **only** mutated through [`Canvas::apply`]. Direct field mutation
//! is impossible because fields are private. This ensures:
//!
//! 1. The spatial index stays in sync with node positions
//! 2. Undo/redo history is maintained automatically
//! 3. Events are emitted for every change
//!
//! ## Example
//!
//! ```rust
//! use canwas_core::prelude::*;
//!
//! let mut canvas = Canvas::new();
//!
//! let node = NodeBuilder::new(NodeContent::rect(100.0, 60.0))
//!     .position(Vec2::new(200.0, 150.0))
//!     .build();
//! let id = node.id;
//! canvas.apply(Command::InsertNode { node }).unwrap();
//!
//! assert!(canvas.get_node(id).is_some());
//!
//! canvas.undo().unwrap();
//! assert!(canvas.get_node(id).is_none());
//!
//! canvas.redo().unwrap();
//! assert!(canvas.get_node(id).is_some());
//! ```

use std::collections::{HashMap, HashSet};

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::edge::Edge;
use crate::error::CanvasError;
use crate::events::{Command, Event};
use crate::id::{EdgeId, NodeId};
use crate::node::Node;
use crate::spatial::SpatialIndex;
use crate::viewport::Viewport;

/// Current selection state.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub nodes: HashSet<NodeId>,
    pub edges: HashSet<EdgeId>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.edges.clear();
    }
}

/// The canvas state machine.
///
/// See [module-level documentation](self) for the mutation contract and examples.
pub struct Canvas {
    nodes: HashMap<NodeId, Node>,
    edges: HashMap<EdgeId, Edge>,
    adjacency: HashMap<NodeId, Vec<EdgeId>>,
    spatial_index: SpatialIndex,
    selection: Selection,
    undo_stack: Vec<Command>,
    redo_stack: Vec<Command>,
    /// Bumps on every successful `apply` / `undo` / `redo` — cheap dirty flag for render loops.
    content_epoch: u64,
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            edges: HashMap::new(),
            adjacency: HashMap::new(),
            spatial_index: SpatialIndex::new(),
            selection: Selection::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            content_epoch: 0,
        }
    }

    /// Monotonic counter incremented whenever graph data changes (`apply` / `undo` / `redo`).
    ///
    /// Use this to skip redundant renders when the viewport is unchanged.
    #[must_use]
    pub fn content_epoch(&self) -> u64 {
        self.content_epoch
    }

    // ── Queries ──────────────────────────────────────────────────────────

    pub fn get_node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn get_edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.get(&id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.edges.values()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Edge IDs connected to a node (O(1) lookup via adjacency map).
    pub fn edges_for_node(&self, id: NodeId) -> &[EdgeId] {
        self.adjacency.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// All visible nodes in the given viewport, via spatial index.
    pub fn query_viewport(&self, viewport: &Viewport) -> Vec<&Node> {
        let (min, max) = viewport.world_bounds();
        self.spatial_index
            .query_rect(min, max)
            .iter()
            .filter_map(|id| self.nodes.get(id))
            .filter(|node| node.visible)
            .collect()
    }

    /// Edges with at least one visible endpoint, deduplicated.
    ///
    /// Uses the adjacency index to avoid scanning all edges. O(V_visible + E_visible).
    pub fn visible_edges(&self, viewport: &Viewport) -> Vec<&Edge> {
        let visible_ids: HashSet<NodeId> =
            self.query_viewport(viewport).iter().map(|n| n.id).collect();

        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for &node_id in &visible_ids {
            for &edge_id in self.edges_for_node(node_id) {
                if seen.insert(edge_id) {
                    if let Some(edge) = self.edges.get(&edge_id) {
                        result.push(edge);
                    }
                }
            }
        }
        result
    }

    /// Hit-test at a world-space point, sorted by z-index (top first).
    ///
    /// Uses the spatial index as a broad phase, then [`Node::hit_contains_world`] for
    /// accurate geometry (ellipses, lines, paths, rounded rects, etc.).
    pub fn hit_test(&self, world_point: Vec2) -> Vec<&Node> {
        let mut hits: Vec<&Node> = self
            .spatial_index
            .query_point(world_point)
            .iter()
            .filter_map(|id| self.nodes.get(id))
            .filter(|node| node.visible && node.hit_contains_world(world_point))
            .collect();
        hits.sort_by(|a, b| b.z_index.cmp(&a.z_index));
        hits
    }

    // ── Command Application ─────────────────────────────────────────────

    /// Apply a command, returning the resulting events.
    ///
    /// This is the **only** public mutation method. It validates the command,
    /// computes the inverse for undo, applies the mutation, updates the spatial
    /// index, clears the redo stack, and returns events.
    pub fn apply(&mut self, command: Command) -> Result<Vec<Event>, CanvasError> {
        let (inverse, events) = self.apply_inner(&command)?;
        self.undo_stack.push(inverse);
        self.redo_stack.clear();
        self.content_epoch = self.content_epoch.wrapping_add(1);
        Ok(events)
    }

    /// Undo the last command.
    pub fn undo(&mut self) -> Result<Vec<Event>, CanvasError> {
        let command = self.undo_stack.pop().ok_or(CanvasError::NothingToUndo)?;
        let (inverse, events) = self.apply_inner(&command)?;
        self.redo_stack.push(inverse);
        self.content_epoch = self.content_epoch.wrapping_add(1);
        Ok(events)
    }

    /// Redo the last undone command.
    pub fn redo(&mut self) -> Result<Vec<Event>, CanvasError> {
        let command = self.redo_stack.pop().ok_or(CanvasError::NothingToRedo)?;
        let (inverse, events) = self.apply_inner(&command)?;
        self.undo_stack.push(inverse);
        self.content_epoch = self.content_epoch.wrapping_add(1);
        Ok(events)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Core mutation logic. Returns `(inverse_command, events)`.
    fn apply_inner(&mut self, command: &Command) -> Result<(Command, Vec<Event>), CanvasError> {
        match command {
            Command::InsertNode { node } => {
                if self.nodes.contains_key(&node.id) {
                    return Err(CanvasError::DuplicateNode(node.id));
                }
                let id = node.id;
                let (min, max) = node.spatial_envelope();

                self.nodes.insert(id, node.clone());
                self.spatial_index.insert(id, min, max);

                debug!(?id, "node inserted");
                Ok((Command::RemoveNode { id }, vec![Event::NodeInserted { id }]))
            }

            Command::RemoveNode { id } => {
                let node = self
                    .nodes
                    .remove(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;
                self.spatial_index.remove(*id);
                self.selection.nodes.remove(id);

                let connected_edges: Vec<EdgeId> = self
                    .edges
                    .values()
                    .filter(|e| e.from == *id || e.to == *id)
                    .map(|e| e.id)
                    .collect();

                let mut events = vec![Event::NodeRemoved { id: *id }];
                let mut inverse_commands = vec![Command::InsertNode { node }];

                for edge_id in connected_edges {
                    if let Some(edge) = self.edges.remove(&edge_id) {
                        events.push(Event::EdgeRemoved { id: edge_id });
                        inverse_commands.push(Command::InsertEdge { edge });
                    }
                }

                let inverse = if inverse_commands.len() == 1 {
                    inverse_commands.pop().unwrap()
                } else {
                    Command::Batch {
                        commands: inverse_commands,
                    }
                };

                Ok((inverse, events))
            }

            Command::UpdateTransform { id, transform } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                if node.locked {
                    return Err(CanvasError::NodeLocked(*id));
                }

                let old_transform = node.transform;
                node.transform = *transform;

                let (min, max) = node.spatial_envelope();
                self.spatial_index.update(*id, min, max);

                Ok((
                    Command::UpdateTransform {
                        id: *id,
                        transform: old_transform,
                    },
                    vec![Event::NodeTransformChanged { id: *id }],
                ))
            }

            Command::UpdateContent { id, content } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old_content = node.content.clone();
                node.content = content.clone();

                let (min, max) = node.spatial_envelope();
                self.spatial_index.update(*id, min, max);

                Ok((
                    Command::UpdateContent {
                        id: *id,
                        content: old_content,
                    },
                    vec![Event::NodeContentChanged { id: *id }],
                ))
            }

            Command::UpdateLabel { id, label } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old_label = node.label.clone();
                node.label = label.clone();

                Ok((
                    Command::UpdateLabel {
                        id: *id,
                        label: old_label,
                    },
                    vec![Event::NodeContentChanged { id: *id }],
                ))
            }

            Command::UpdateStyle { id, style } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old_style = node.style.clone();
                node.style = style.clone();

                Ok((
                    Command::UpdateStyle {
                        id: *id,
                        style: old_style,
                    },
                    vec![Event::NodeStyleChanged { id: *id }],
                ))
            }

            Command::SetVisibility { id, visible } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old = node.visible;
                node.visible = *visible;

                Ok((
                    Command::SetVisibility {
                        id: *id,
                        visible: old,
                    },
                    vec![Event::NodeVisibilityChanged {
                        id: *id,
                        visible: *visible,
                    }],
                ))
            }

            Command::SetLock { id, locked } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old = node.locked;
                node.locked = *locked;

                Ok((
                    Command::SetLock {
                        id: *id,
                        locked: old,
                    },
                    vec![Event::NodeLockChanged {
                        id: *id,
                        locked: *locked,
                    }],
                ))
            }

            Command::SetZIndex { id, z_index } => {
                let node = self
                    .nodes
                    .get_mut(id)
                    .ok_or(CanvasError::NodeNotFound(*id))?;

                let old_z = node.z_index;
                node.z_index = *z_index;

                Ok((
                    Command::SetZIndex {
                        id: *id,
                        z_index: old_z,
                    },
                    vec![Event::NodeZIndexChanged {
                        id: *id,
                        z_index: *z_index,
                    }],
                ))
            }

            Command::ReparentNode { id, new_parent } => {
                let old_parent = {
                    let node = self.nodes.get(id).ok_or(CanvasError::NodeNotFound(*id))?;
                    node.parent
                };

                if let Some(old_pid) = old_parent {
                    if let Some(parent) = self.nodes.get_mut(&old_pid) {
                        parent.children.retain(|c| c != id);
                    }
                }

                if let Some(new_pid) = new_parent {
                    let parent = self
                        .nodes
                        .get_mut(new_pid)
                        .ok_or(CanvasError::NodeNotFound(*new_pid))?;
                    parent.children.push(*id);
                }

                self.nodes.get_mut(id).unwrap().parent = *new_parent;

                Ok((
                    Command::ReparentNode {
                        id: *id,
                        new_parent: old_parent,
                    },
                    vec![Event::NodeReparented {
                        id: *id,
                        old_parent,
                        new_parent: *new_parent,
                    }],
                ))
            }

            Command::InsertEdge { edge } => {
                if self.edges.contains_key(&edge.id) {
                    return Err(CanvasError::DuplicateEdge(edge.id));
                }
                if !self.nodes.contains_key(&edge.from) {
                    return Err(CanvasError::DanglingEdgeReference(edge.from));
                }
                if !self.nodes.contains_key(&edge.to) {
                    return Err(CanvasError::DanglingEdgeReference(edge.to));
                }

                let id = edge.id;
                self.adjacency.entry(edge.from).or_default().push(id);
                self.adjacency.entry(edge.to).or_default().push(id);
                self.edges.insert(id, edge.clone());

                Ok((Command::RemoveEdge { id }, vec![Event::EdgeInserted { id }]))
            }

            Command::RemoveEdge { id } => {
                let edge = self
                    .edges
                    .remove(id)
                    .ok_or(CanvasError::EdgeNotFound(*id))?;
                self.selection.edges.remove(id);

                if let Some(v) = self.adjacency.get_mut(&edge.from) {
                    v.retain(|&e| e != *id);
                }
                if let Some(v) = self.adjacency.get_mut(&edge.to) {
                    v.retain(|&e| e != *id);
                }

                Ok((
                    Command::InsertEdge { edge },
                    vec![Event::EdgeRemoved { id: *id }],
                ))
            }

            Command::Select { nodes, edges } => {
                let old_nodes: Vec<NodeId> = self.selection.nodes.iter().copied().collect();
                let old_edges: Vec<EdgeId> = self.selection.edges.iter().copied().collect();

                self.selection.nodes = nodes.iter().copied().collect();
                self.selection.edges = edges.iter().copied().collect();

                Ok((
                    Command::Select {
                        nodes: old_nodes,
                        edges: old_edges,
                    },
                    vec![Event::SelectionChanged],
                ))
            }

            Command::AddToSelection { nodes, edges } => {
                let old_nodes: Vec<NodeId> = self.selection.nodes.iter().copied().collect();
                let old_edges: Vec<EdgeId> = self.selection.edges.iter().copied().collect();

                self.selection.nodes.extend(nodes);
                self.selection.edges.extend(edges);

                Ok((
                    Command::Select {
                        nodes: old_nodes,
                        edges: old_edges,
                    },
                    vec![Event::SelectionChanged],
                ))
            }

            Command::ClearSelection => {
                let old_nodes: Vec<NodeId> = self.selection.nodes.iter().copied().collect();
                let old_edges: Vec<EdgeId> = self.selection.edges.iter().copied().collect();

                self.selection.clear();

                Ok((
                    Command::Select {
                        nodes: old_nodes,
                        edges: old_edges,
                    },
                    vec![Event::SelectionChanged],
                ))
            }

            Command::Batch { commands } => {
                let mut all_events = Vec::new();
                let mut inverse_commands = Vec::new();

                for cmd in commands {
                    let (inv, events) = self.apply_inner(cmd)?;
                    inverse_commands.push(inv);
                    all_events.extend(events);
                }

                inverse_commands.reverse();

                Ok((
                    Command::Batch {
                        commands: inverse_commands,
                    },
                    all_events,
                ))
            }
        }
    }

    // ── Snapshots ───────────────────────────────────────────────────────

    /// Serializable snapshot of the full canvas state.
    pub fn snapshot(&self) -> CanvasSnapshot {
        let mut nodes: Vec<Node> = self.nodes.values().cloned().collect();
        nodes.sort_by_key(|n| (n.z_index, n.id));

        let mut edges: Vec<Edge> = self.edges.values().cloned().collect();
        edges.sort_by_key(|e| e.id);

        CanvasSnapshot { nodes, edges }
    }

    /// Restore canvas state from a snapshot, clearing all history.
    pub fn restore(&mut self, snapshot: CanvasSnapshot) {
        self.nodes.clear();
        self.edges.clear();
        self.adjacency.clear();
        self.spatial_index = SpatialIndex::new();
        self.selection.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();

        for node in snapshot.nodes {
            let id = node.id;
            let (min, max) = node.spatial_envelope();
            self.spatial_index.insert(id, min, max);
            self.nodes.insert(id, node);
        }

        for edge in snapshot.edges {
            self.adjacency.entry(edge.from).or_default().push(edge.id);
            self.adjacency.entry(edge.to).or_default().push(edge.id);
            self.edges.insert(edge.id, edge);
        }
    }
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

/// Serializable snapshot of the entire canvas state.
///
/// Used for persistence, snapshot testing, and initial state loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasSnapshot {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{NodeBuilder, NodeContent};
    use crate::transform::Transform2D;

    fn test_rect(pos: Vec2) -> Node {
        NodeBuilder::new(NodeContent::rect(100.0, 60.0))
            .position(pos)
            .build()
    }

    #[test]
    fn insert_and_retrieve() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::new(100.0, 100.0));
        let id = node.id;

        let events = canvas.apply(Command::InsertNode { node }).unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], Event::NodeInserted { .. }));
        assert!(canvas.get_node(id).is_some());
        assert_eq!(canvas.node_count(), 1);
    }

    #[test]
    fn remove_node() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        let id = node.id;

        canvas.apply(Command::InsertNode { node }).unwrap();
        let events = canvas.apply(Command::RemoveNode { id }).unwrap();

        assert!(matches!(events[0], Event::NodeRemoved { .. }));
        assert!(canvas.get_node(id).is_none());
        assert_eq!(canvas.node_count(), 0);
    }

    #[test]
    fn remove_nonexistent_fails() {
        let mut canvas = Canvas::new();
        let result = canvas.apply(Command::RemoveNode { id: NodeId::new() });
        assert!(matches!(result, Err(CanvasError::NodeNotFound(_))));
    }

    #[test]
    fn undo_empty_fails() {
        let mut canvas = Canvas::new();
        let result = canvas.undo();
        assert!(matches!(result, Err(CanvasError::NothingToUndo)));
    }

    #[test]
    fn redo_empty_fails() {
        let mut canvas = Canvas::new();
        let result = canvas.redo();
        assert!(matches!(result, Err(CanvasError::NothingToRedo)));
    }

    #[test]
    fn edge_dangling_from_fails() {
        let mut canvas = Canvas::new();
        let from_id = NodeId::new();
        let to_node = test_rect(Vec2::ZERO);
        let to_id = to_node.id;
        canvas.apply(Command::InsertNode { node: to_node }).unwrap();
        let edge = Edge::new(from_id, to_id);
        let result = canvas.apply(Command::InsertEdge { edge });
        assert!(matches!(result, Err(CanvasError::DanglingEdgeReference(_))));
    }

    #[test]
    fn edge_dangling_to_fails() {
        let mut canvas = Canvas::new();
        let from_node = test_rect(Vec2::ZERO);
        let from_id = from_node.id;
        canvas
            .apply(Command::InsertNode { node: from_node })
            .unwrap();
        let to_id = NodeId::new();
        let edge = Edge::new(from_id, to_id);
        let result = canvas.apply(Command::InsertEdge { edge });
        assert!(matches!(result, Err(CanvasError::DanglingEdgeReference(_))));
    }

    #[test]
    fn duplicate_insert_fails() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        canvas
            .apply(Command::InsertNode { node: node.clone() })
            .unwrap();
        let result = canvas.apply(Command::InsertNode { node });
        assert!(matches!(result, Err(CanvasError::DuplicateNode(_))));
    }

    #[test]
    fn undo_insert() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        let id = node.id;

        canvas.apply(Command::InsertNode { node }).unwrap();
        assert_eq!(canvas.node_count(), 1);

        canvas.undo().unwrap();
        assert_eq!(canvas.node_count(), 0);
        assert!(canvas.get_node(id).is_none());
    }

    #[test]
    fn redo_after_undo() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        let id = node.id;

        canvas.apply(Command::InsertNode { node }).unwrap();
        canvas.undo().unwrap();
        canvas.redo().unwrap();

        assert_eq!(canvas.node_count(), 1);
        assert!(canvas.get_node(id).is_some());
    }

    #[test]
    fn new_command_clears_redo() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(100.0, 0.0));

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.undo().unwrap();
        assert!(canvas.can_redo());

        canvas.apply(Command::InsertNode { node: n2 }).unwrap();
        assert!(!canvas.can_redo());
    }

    #[test]
    fn update_transform() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        let id = node.id;

        canvas.apply(Command::InsertNode { node }).unwrap();
        let new_t = Transform2D::from_position(Vec2::new(500.0, 500.0));
        canvas
            .apply(Command::UpdateTransform {
                id,
                transform: new_t,
            })
            .unwrap();

        assert_eq!(canvas.get_node(id).unwrap().transform, new_t);
    }

    #[test]
    fn undo_transform_restores_original() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::new(10.0, 20.0));
        let id = node.id;
        let original = node.transform;

        canvas.apply(Command::InsertNode { node }).unwrap();
        canvas
            .apply(Command::UpdateTransform {
                id,
                transform: Transform2D::from_position(Vec2::new(999.0, 999.0)),
            })
            .unwrap();
        canvas.undo().unwrap();

        assert_eq!(canvas.get_node(id).unwrap().transform, original);
    }

    #[test]
    fn locked_node_rejects_transform() {
        let mut canvas = Canvas::new();
        let node = test_rect(Vec2::ZERO);
        let id = node.id;

        canvas.apply(Command::InsertNode { node }).unwrap();
        canvas.apply(Command::SetLock { id, locked: true }).unwrap();

        let result = canvas.apply(Command::UpdateTransform {
            id,
            transform: Transform2D::from_position(Vec2::new(100.0, 0.0)),
        });
        assert!(matches!(result, Err(CanvasError::NodeLocked(_))));
    }

    #[test]
    fn viewport_query() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::new(100.0, 100.0));
        let n2 = test_rect(Vec2::new(5000.0, 5000.0));
        let id1 = n1.id;

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.apply(Command::InsertNode { node: n2 }).unwrap();

        let vp = Viewport::new(Vec2::new(100.0, 100.0), 1.0, Vec2::new(400.0, 300.0));
        let visible = canvas.query_viewport(&vp);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, id1);
    }

    #[test]
    fn edge_insert_and_remove() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(200.0, 0.0));
        let id1 = n1.id;
        let id2 = n2.id;

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.apply(Command::InsertNode { node: n2 }).unwrap();

        let edge = Edge::new(id1, id2);
        let eid = edge.id;
        canvas.apply(Command::InsertEdge { edge }).unwrap();
        assert_eq!(canvas.edge_count(), 1);

        canvas.apply(Command::RemoveEdge { id: eid }).unwrap();
        assert_eq!(canvas.edge_count(), 0);
    }

    #[test]
    fn removing_node_cascades_to_edges() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(200.0, 0.0));
        let id1 = n1.id;
        let id2 = n2.id;

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.apply(Command::InsertNode { node: n2 }).unwrap();

        let edge = Edge::new(id1, id2);
        canvas.apply(Command::InsertEdge { edge }).unwrap();

        canvas.apply(Command::RemoveNode { id: id1 }).unwrap();
        assert_eq!(canvas.edge_count(), 0);
    }

    #[test]
    fn batch_command_atomic_undo() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(100.0, 0.0));

        canvas
            .apply(Command::Batch {
                commands: vec![
                    Command::InsertNode { node: n1 },
                    Command::InsertNode { node: n2 },
                ],
            })
            .unwrap();
        assert_eq!(canvas.node_count(), 2);

        canvas.undo().unwrap();
        assert_eq!(canvas.node_count(), 0);
    }

    #[test]
    fn selection_commands() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(100.0, 0.0));
        let id1 = n1.id;
        let id2 = n2.id;

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.apply(Command::InsertNode { node: n2 }).unwrap();

        canvas
            .apply(Command::Select {
                nodes: vec![id1],
                edges: vec![],
            })
            .unwrap();
        assert_eq!(canvas.selection().nodes.len(), 1);

        canvas
            .apply(Command::AddToSelection {
                nodes: vec![id2],
                edges: vec![],
            })
            .unwrap();
        assert_eq!(canvas.selection().nodes.len(), 2);

        canvas.apply(Command::ClearSelection).unwrap();
        assert!(canvas.selection().is_empty());
    }

    #[test]
    fn snapshot_roundtrip() {
        let mut canvas = Canvas::new();
        let n1 = test_rect(Vec2::ZERO);
        let n2 = test_rect(Vec2::new(200.0, 0.0));
        let id1 = n1.id;
        let id2 = n2.id;

        canvas.apply(Command::InsertNode { node: n1 }).unwrap();
        canvas.apply(Command::InsertNode { node: n2 }).unwrap();

        let edge = Edge::new(id1, id2);
        canvas.apply(Command::InsertEdge { edge }).unwrap();

        let snapshot = canvas.snapshot();
        let json = serde_json::to_string_pretty(&snapshot).unwrap();

        let mut canvas2 = Canvas::new();
        let recovered: CanvasSnapshot = serde_json::from_str(&json).unwrap();
        canvas2.restore(recovered);

        assert_eq!(canvas2.node_count(), 2);
        assert_eq!(canvas2.edge_count(), 1);
    }
}
