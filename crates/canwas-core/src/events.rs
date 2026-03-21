//! Commands and events for the canvas state machine.
//!
//! ## Architecture
//!
//! ```text
//! Input  ──►  Command  ──►  Canvas::apply()  ──►  Events
//!                                 │
//!                                 ▼
//!                           Undo Stack
//! ```
//!
//! **Commands** are the _only_ way to mutate canvas state. This guarantees:
//! 1. Every mutation is serializable (for collaboration, persistence, replay)
//! 2. Every mutation is undoable (via automatic inverse computation)
//! 3. Every mutation is testable (apply command, assert resulting events + state)
//!
//! **Events** are emitted _after_ a command is applied, notifying renderers,
//! collaboration layers, and other consumers about what changed.

use crate::edge::Edge;
use crate::id::{EdgeId, NodeId};
use crate::node::{Node, NodeContent};
use crate::style::Style;
use crate::transform::Transform2D;
use serde::{Deserialize, Serialize};

/// An atomic, undoable mutation to the canvas.
///
/// Commands carry all data needed to apply the change. The canvas engine
/// computes inverse commands automatically for undo/redo support.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    InsertNode {
        node: Node,
    },
    RemoveNode {
        id: NodeId,
    },
    UpdateTransform {
        id: NodeId,
        transform: Transform2D,
    },
    UpdateContent {
        id: NodeId,
        content: NodeContent,
    },
    /// Update a node's display label without replacing its geometry.
    UpdateLabel {
        id: NodeId,
        label: Option<String>,
    },
    UpdateStyle {
        id: NodeId,
        style: Style,
    },
    SetVisibility {
        id: NodeId,
        visible: bool,
    },
    SetLock {
        id: NodeId,
        locked: bool,
    },
    SetZIndex {
        id: NodeId,
        z_index: i32,
    },
    ReparentNode {
        id: NodeId,
        new_parent: Option<NodeId>,
    },

    InsertEdge {
        edge: Edge,
    },
    RemoveEdge {
        id: EdgeId,
    },

    Select {
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
    },
    AddToSelection {
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
    },
    ClearSelection,

    /// A batch of commands applied atomically (single undo step).
    Batch {
        commands: Vec<Command>,
    },
}

/// Notification emitted after a command is successfully applied.
///
/// Consumers (renderers, collaboration, UI) subscribe to events to react
/// to state changes without coupling to the command dispatch logic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    NodeInserted {
        id: NodeId,
    },
    NodeRemoved {
        id: NodeId,
    },
    NodeTransformChanged {
        id: NodeId,
    },
    NodeContentChanged {
        id: NodeId,
    },
    NodeStyleChanged {
        id: NodeId,
    },
    NodeVisibilityChanged {
        id: NodeId,
        visible: bool,
    },
    NodeLockChanged {
        id: NodeId,
        locked: bool,
    },
    NodeZIndexChanged {
        id: NodeId,
        z_index: i32,
    },
    NodeReparented {
        id: NodeId,
        old_parent: Option<NodeId>,
        new_parent: Option<NodeId>,
    },
    EdgeInserted {
        id: EdgeId,
    },
    EdgeRemoved {
        id: EdgeId,
    },
    SelectionChanged,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{NodeBuilder, NodeContent};

    #[test]
    fn command_serde_roundtrip() {
        let cmd = Command::InsertNode {
            node: NodeBuilder::new(NodeContent::rect(100.0, 60.0)).build(),
        };
        let json = serde_json::to_string_pretty(&cmd).unwrap();
        let recovered: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd, recovered);
    }

    #[test]
    fn batch_command_is_recursive() {
        let batch = Command::Batch {
            commands: vec![
                Command::InsertNode {
                    node: NodeBuilder::new(NodeContent::circle(10.0)).build(),
                },
                Command::ClearSelection,
                Command::Batch {
                    commands: vec![Command::ClearSelection],
                },
            ],
        };
        let json = serde_json::to_string(&batch).unwrap();
        let recovered: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(batch, recovered);
    }
}
