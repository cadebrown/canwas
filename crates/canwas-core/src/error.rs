//! Error types for canvas operations.

use crate::id::{EdgeId, NodeId};
use thiserror::Error;

/// Errors that can occur when applying commands to the canvas.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CanvasError {
    #[error("node not found: {0}")]
    NodeNotFound(NodeId),

    #[error("edge not found: {0}")]
    EdgeNotFound(EdgeId),

    #[error("duplicate node ID: {0}")]
    DuplicateNode(NodeId),

    #[error("duplicate edge ID: {0}")]
    DuplicateEdge(EdgeId),

    #[error("node is locked: {0}")]
    NodeLocked(NodeId),

    #[error("nothing to undo")]
    NothingToUndo,

    #[error("nothing to redo")]
    NothingToRedo,

    #[error("would create a cycle in the node hierarchy")]
    CyclicHierarchy,

    #[error("edge references non-existent node: {0}")]
    DanglingEdgeReference(NodeId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_messages() {
        let nid = NodeId::new();
        let eid = EdgeId::new();
        assert!(CanvasError::NodeNotFound(nid)
            .to_string()
            .contains("node not found"));
        assert!(CanvasError::EdgeNotFound(eid)
            .to_string()
            .contains("edge not found"));
        assert!(CanvasError::DuplicateNode(nid)
            .to_string()
            .contains("duplicate"));
        assert!(CanvasError::NodeLocked(nid).to_string().contains("locked"));
        assert_eq!(CanvasError::NothingToUndo.to_string(), "nothing to undo");
        assert_eq!(CanvasError::NothingToRedo.to_string(), "nothing to redo");
        assert!(CanvasError::DanglingEdgeReference(nid)
            .to_string()
            .contains("non-existent"));
    }

    #[test]
    fn error_equality() {
        let nid = NodeId::new();
        assert_eq!(CanvasError::NothingToUndo, CanvasError::NothingToUndo);
        assert_ne!(CanvasError::NothingToUndo, CanvasError::NothingToRedo);
        assert_eq!(
            CanvasError::NodeNotFound(nid),
            CanvasError::NodeNotFound(nid)
        );
    }
}
