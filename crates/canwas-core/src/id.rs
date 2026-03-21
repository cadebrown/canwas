//! Entity identifiers for canvas objects.
//!
//! All identifiers use UUID v4 for global uniqueness, which is essential for:
//! - Multi-user collaboration (no ID conflicts between clients)
//! - Serialization stability (IDs survive save/load cycles)
//! - Cross-session identity (references in undo history, metadata, etc.)

use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Creates a new random identifier.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Creates an identifier from an existing UUID.
            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Returns the underlying UUID.
            pub fn as_uuid(&self) -> &Uuid {
                &self.0
            }

            /// Nil (zero) identifier, useful as a sentinel value.
            pub const NIL: Self = Self(Uuid::nil());
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.0.cmp(&other.0)
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), &self.0.to_string()[..8])
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

define_id! {
    /// Unique identifier for a [`Node`](crate::node::Node) on the canvas.
    NodeId
}

define_id! {
    /// Unique identifier for an [`Edge`](crate::edge::Edge) connecting nodes.
    EdgeId
}

define_id! {
    /// Unique identifier for a layer in the canvas layer stack.
    LayerId
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let a = NodeId::new();
        let b = NodeId::new();
        assert_ne!(a, b);
    }

    #[test]
    fn id_roundtrip_serde() {
        let id = NodeId::new();
        let json = serde_json::to_string(&id).unwrap();
        let recovered: NodeId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, recovered);
    }

    #[test]
    fn nil_id_is_zero() {
        let nil = NodeId::NIL;
        assert_eq!(nil.as_uuid(), &Uuid::nil());
    }

    #[test]
    fn debug_format_is_truncated() {
        let id = NodeId::new();
        let debug = format!("{:?}", id);
        assert!(debug.starts_with("NodeId("));
        assert!(debug.len() < 20);
    }

    #[test]
    fn ids_are_ordered() {
        let mut ids: Vec<NodeId> = (0..10).map(|_| NodeId::new()).collect();
        ids.sort();
        for pair in ids.windows(2) {
            assert!(pair[0] <= pair[1]);
        }
    }
}
