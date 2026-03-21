//! Engine scenario tests: apply command sequences and snapshot events + final state.
//!
//! These tests ensure the raw data engine produces exact, deterministic event
//! sequences and final state. All IDs are fixed so snapshots are stable.

mod common;

use canwas_core::canvas::Canvas;
use canwas_core::edge::Edge;
use canwas_core::events::{Command, Event};
use common::{apply_sequence, edge_id, rect_node, StateSummary};
/// Snapshot-friendly event summary (variant name + IDs) for stable ordering.
#[derive(Debug, Clone, serde::Serialize)]
struct EventSummary {
    kind: String,
    node_id: Option<String>,
    edge_id: Option<String>,
}

fn summarize_events(events: &[Event]) -> Vec<EventSummary> {
    events
        .iter()
        .map(|e| {
            let (kind, node_id, edge_id) = match e {
                Event::NodeInserted { id } => ("NodeInserted", Some(id.to_string()), None),
                Event::NodeRemoved { id } => ("NodeRemoved", Some(id.to_string()), None),
                Event::NodeTransformChanged { id } => {
                    ("NodeTransformChanged", Some(id.to_string()), None)
                }
                Event::NodeContentChanged { id } => {
                    ("NodeContentChanged", Some(id.to_string()), None)
                }
                Event::NodeStyleChanged { id } => ("NodeStyleChanged", Some(id.to_string()), None),
                Event::NodeVisibilityChanged { id, .. } => {
                    ("NodeVisibilityChanged", Some(id.to_string()), None)
                }
                Event::NodeLockChanged { id, .. } => {
                    ("NodeLockChanged", Some(id.to_string()), None)
                }
                Event::NodeZIndexChanged { id, .. } => {
                    ("NodeZIndexChanged", Some(id.to_string()), None)
                }
                Event::NodeReparented { id, .. } => ("NodeReparented", Some(id.to_string()), None),
                Event::EdgeInserted { id } => ("EdgeInserted", None, Some(id.to_string())),
                Event::EdgeRemoved { id } => ("EdgeRemoved", None, Some(id.to_string())),
                Event::SelectionChanged => ("SelectionChanged", None, None),
            };
            EventSummary {
                kind: kind.to_string(),
                node_id,
                edge_id,
            }
        })
        .collect()
}

#[test]
fn scenario_insert_two_nodes_then_remove_one() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 0.0, 0.0, 100.0, 50.0);
    let n2 = rect_node(2, 200.0, 0.0, 100.0, 50.0);
    let id1 = n1.id;

    let events = apply_sequence(
        &mut canvas,
        vec![
            Command::InsertNode { node: n1 },
            Command::InsertNode { node: n2 },
            Command::RemoveNode { id: id1 },
        ],
    )
    .unwrap();

    let summary = summarize_events(&events);
    insta::assert_yaml_snapshot!("insert_two_remove_one__events", summary);

    let state = StateSummary::from_canvas(&canvas);
    insta::assert_yaml_snapshot!("insert_two_remove_one__state", state);

    let snapshot = canvas.snapshot();
    insta::assert_yaml_snapshot!("insert_two_remove_one__snapshot", snapshot);
}

#[test]
fn scenario_undo_redo_chain() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 0.0, 0.0, 80.0, 40.0);
    let n2 = rect_node(2, 100.0, 0.0, 80.0, 40.0);
    let id1 = n1.id;
    let _id2 = n2.id;

    apply_sequence(
        &mut canvas,
        vec![
            Command::InsertNode { node: n1 },
            Command::InsertNode { node: n2 },
        ],
    )
    .unwrap();

    let events_undo: Vec<_> = canvas.undo().unwrap();
    let events_redo: Vec<_> = canvas.redo().unwrap();

    assert_eq!(canvas.node_count(), 2);
    assert!(canvas.get_node(id1).is_some());

    let undo_summary = summarize_events(&events_undo);
    insta::assert_yaml_snapshot!("undo_redo_chain__undo_events", undo_summary);

    let redo_summary = summarize_events(&events_redo);
    insta::assert_yaml_snapshot!("undo_redo_chain__redo_events", redo_summary);
}

#[test]
fn scenario_batch_atomic_then_undo() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 0.0, 0.0, 50.0, 50.0);
    let n2 = rect_node(2, 60.0, 0.0, 50.0, 50.0);
    let n3 = rect_node(3, 120.0, 0.0, 50.0, 50.0);

    let events = apply_sequence(
        &mut canvas,
        vec![Command::Batch {
            commands: vec![
                Command::InsertNode { node: n1 },
                Command::InsertNode { node: n2 },
                Command::InsertNode { node: n3 },
            ],
        }],
    )
    .unwrap();

    assert_eq!(events.len(), 3);
    assert_eq!(canvas.node_count(), 3);

    let undo_events = canvas.undo().unwrap();
    assert_eq!(undo_events.len(), 3);
    assert_eq!(canvas.node_count(), 0);

    let state_after_undo = StateSummary::from_canvas(&canvas);
    insta::assert_yaml_snapshot!(
        "batch_atomic_then_undo__state_after_undo", state_after_undo);
}

#[test]
fn scenario_edges_and_cascade_on_node_remove() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 0.0, 0.0, 60.0, 40.0);
    let n2 = rect_node(2, 150.0, 0.0, 60.0, 40.0);
    let id1 = n1.id;
    let id2 = n2.id;

    let edge = Edge::new(id1, id2).with_id(edge_id(1));
    let eid = edge.id;

    let events = apply_sequence(
        &mut canvas,
        vec![
            Command::InsertNode { node: n1 },
            Command::InsertNode { node: n2 },
            Command::InsertEdge { edge },
            Command::RemoveNode { id: id1 },
        ],
    )
    .unwrap();

    let summary = summarize_events(&events);
    insta::assert_yaml_snapshot!("edges_cascade_on_remove__events", summary);

    assert_eq!(canvas.node_count(), 1);
    assert_eq!(canvas.edge_count(), 0);
    assert!(canvas.get_edge(eid).is_none());
}

#[test]
fn scenario_selection_flow() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 0.0, 0.0, 40.0, 40.0);
    let n2 = rect_node(2, 80.0, 0.0, 40.0, 40.0);
    let id1 = n1.id;
    let id2 = n2.id;

    let events = apply_sequence(
        &mut canvas,
        vec![
            Command::InsertNode { node: n1 },
            Command::InsertNode { node: n2 },
            Command::Select {
                nodes: vec![id1],
                edges: vec![],
            },
            Command::AddToSelection {
                nodes: vec![id2],
                edges: vec![],
            },
            Command::ClearSelection,
        ],
    )
    .unwrap();

    let event_summary = summarize_events(&events);
    insta::assert_yaml_snapshot!("selection_flow__events", event_summary);

    let state = StateSummary::from_canvas(&canvas);
    assert!(state.selection_nodes == 0 && state.selection_edges == 0);
    insta::assert_yaml_snapshot!("selection_flow__state", state);
}

#[test]
fn scenario_final_state_snapshot_after_mixed_ops() {
    let mut canvas = Canvas::new();
    let n1 = rect_node(1, 10.0, 20.0, 100.0, 60.0);
    let n2 = rect_node(2, 200.0, 20.0, 80.0, 50.0);
    let id1 = n1.id;
    let id2 = n2.id;
    let edge = Edge::new(id1, id2).with_id(edge_id(1));

    apply_sequence(
        &mut canvas,
        vec![
            Command::InsertNode { node: n1 },
            Command::InsertNode { node: n2 },
            Command::InsertEdge { edge },
            Command::Select {
                nodes: vec![id1, id2],
                edges: vec![],
            },
        ],
    )
    .unwrap();

    let snapshot = canvas.snapshot();
    insta::assert_yaml_snapshot!("mixed_ops__final_snapshot", snapshot);
}
