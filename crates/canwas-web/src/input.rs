//! Browser event → canvas Command translation.
//!
//! Listens to pointer, wheel, and keyboard events on the canvas element and
//! produces [`InputAction`]s that the runner converts into engine commands.
//!
//! This module is decoupled from the canvas state so it can be tested or
//! replaced without touching the engine.

use canwas_core::events::Command;
use canwas_core::id::NodeId;
use canwas_core::viewport::Viewport;
use glam::Vec2;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, PointerEvent, WheelEvent};

/// High-level input actions produced from raw browser events.
#[derive(Debug, Clone)]
pub enum InputAction {
    Pan { delta: Vec2 },
    ZoomAtPoint { screen_point: Vec2, factor: f32 },
    PointerDown { world_pos: Vec2 },
    PointerMove { world_pos: Vec2 },
    PointerUp { world_pos: Vec2 },
    KeyPressed { key: String },
}

/// Tracks pointer state for drag disambiguation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragMode {
    None,
    Panning { last_screen: Vec2 },
    MovingNode { node_id: NodeId, offset: Vec2 },
}

/// Translates browser events into [`InputAction`]s.
///
/// Attached to a canvas element; produces actions via a shared queue.
pub struct WebInputHandler {
    actions: Rc<RefCell<Vec<InputAction>>>,
    _closures: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl WebInputHandler {
    pub fn attach(canvas: &HtmlCanvasElement) -> Self {
        let actions: Rc<RefCell<Vec<InputAction>>> = Rc::new(RefCell::new(Vec::new()));
        let mut closures: Vec<Closure<dyn FnMut(JsValue)>> = Vec::new();

        // Pointer down
        {
            let q = actions.clone();
            let cb = Closure::wrap(Box::new(move |evt: JsValue| {
                let evt: PointerEvent = evt.unchecked_into();
                let pos = Vec2::new(evt.client_x() as f32, evt.client_y() as f32);
                q.borrow_mut()
                    .push(InputAction::PointerDown { world_pos: pos });
            }) as Box<dyn FnMut(JsValue)>);
            canvas
                .add_event_listener_with_callback("pointerdown", cb.as_ref().unchecked_ref())
                .unwrap();
            closures.push(cb);
        }

        // Pointer move
        {
            let q = actions.clone();
            let cb = Closure::wrap(Box::new(move |evt: JsValue| {
                let evt: PointerEvent = evt.unchecked_into();
                let pos = Vec2::new(evt.client_x() as f32, evt.client_y() as f32);
                q.borrow_mut()
                    .push(InputAction::PointerMove { world_pos: pos });
            }) as Box<dyn FnMut(JsValue)>);
            canvas
                .add_event_listener_with_callback("pointermove", cb.as_ref().unchecked_ref())
                .unwrap();
            closures.push(cb);
        }

        // Pointer up
        {
            let q = actions.clone();
            let cb = Closure::wrap(Box::new(move |evt: JsValue| {
                let evt: PointerEvent = evt.unchecked_into();
                let pos = Vec2::new(evt.client_x() as f32, evt.client_y() as f32);
                q.borrow_mut()
                    .push(InputAction::PointerUp { world_pos: pos });
            }) as Box<dyn FnMut(JsValue)>);
            canvas
                .add_event_listener_with_callback("pointerup", cb.as_ref().unchecked_ref())
                .unwrap();
            closures.push(cb);
        }

        // Wheel (zoom)
        {
            let q = actions.clone();
            let cb = Closure::wrap(Box::new(move |evt: JsValue| {
                let evt: WheelEvent = evt.unchecked_into();
                evt.prevent_default();
                let point = Vec2::new(evt.client_x() as f32, evt.client_y() as f32);
                let factor = if evt.delta_y() > 0.0 { 0.9 } else { 1.1 };
                q.borrow_mut().push(InputAction::ZoomAtPoint {
                    screen_point: point,
                    factor,
                });
            }) as Box<dyn FnMut(JsValue)>);
            canvas
                .add_event_listener_with_callback("wheel", cb.as_ref().unchecked_ref())
                .unwrap();
            closures.push(cb);
        }

        Self {
            actions,
            _closures: closures,
        }
    }

    /// Drain all pending actions since last call.
    pub fn drain(&self) -> Vec<InputAction> {
        self.actions.borrow_mut().drain(..).collect()
    }
}

/// Process input actions against current viewport and canvas state.
///
/// Returns commands to apply and a new viewport (if changed).
pub fn process_actions(
    actions: &[InputAction],
    viewport: &mut Viewport,
    drag: &mut DragMode,
    canvas: &canwas_core::canvas::Canvas,
) -> Vec<Command> {
    let mut commands = Vec::new();

    for action in actions {
        match action {
            InputAction::PointerDown { world_pos } => {
                let screen_pos = *world_pos;
                let world = viewport.screen_to_world(screen_pos);
                let hits = canvas.hit_test(world);
                if let Some(node) = hits.first() {
                    let offset = world - node.transform.position;
                    *drag = DragMode::MovingNode {
                        node_id: node.id,
                        offset,
                    };
                    commands.push(Command::Select {
                        nodes: vec![node.id],
                        edges: vec![],
                    });
                } else {
                    *drag = DragMode::Panning {
                        last_screen: screen_pos,
                    };
                    commands.push(Command::ClearSelection);
                }
            }
            InputAction::PointerMove { world_pos } => {
                let screen_pos = *world_pos;
                match drag {
                    DragMode::Panning { last_screen } => {
                        let delta = screen_pos - *last_screen;
                        viewport.pan(delta);
                        *last_screen = screen_pos;
                    }
                    DragMode::MovingNode { node_id, offset } => {
                        let world = viewport.screen_to_world(screen_pos);
                        let new_pos = world - *offset;
                        if let Some(node) = canvas.get_node(*node_id) {
                            let mut t = node.transform;
                            t.position = new_pos;
                            commands.push(Command::UpdateTransform {
                                id: *node_id,
                                transform: t,
                            });
                        }
                    }
                    DragMode::None => {}
                }
            }
            InputAction::PointerUp { .. } => {
                *drag = DragMode::None;
            }
            InputAction::ZoomAtPoint {
                screen_point,
                factor,
            } => {
                viewport.zoom_toward(*screen_point, *factor);
            }
            InputAction::Pan { delta } => {
                viewport.pan(*delta);
            }
            InputAction::KeyPressed { .. } => {}
        }
    }

    commands
}
