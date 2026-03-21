//! SVG-based infinite canvas component for Dioxus.
//!
//! Renders all canvas nodes, edges, and a dot grid as a single inline SVG.
//! Interaction is handled via pointer events on the containing `<div>`; the
//! SVG itself lives in a child `<div>` using `dangerous_inner_html` so that
//! an HTML `<input>` overlay can coexist for inline text editing.
//!
//! ## Interactions
//!
//! | Gesture         | Effect                                    |
//! |-----------------|-------------------------------------------|
//! | Drag background | Pan the viewport                          |
//! | Drag node       | Move the node (commits on pointer-up)     |
//! | Scroll wheel    | Zoom toward viewport center               |
//! | Click node      | Select it                                 |
//! | Click canvas    | Deselect                                  |
//! | Double-click    | Open inline text editor on the hit node   |
//! | Enter           | Commit inline edit                        |
//! | Escape          | Cancel inline edit                        |

use canwas_core::canvas::Canvas;
use canwas_core::color::Color;
use canwas_core::edge::{Edge, EdgeType};
use canwas_core::events::Command;
use canwas_core::id::NodeId;
use canwas_core::node::{Node, NodeContent};
use canwas_core::viewport::Viewport;
use dioxus::prelude::*;
use glam::Vec2;

// ── Internal state ───────────────────────────────────────────────────────────

/// Pointer drag state machine.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Idle,
    Panning {
        start_screen: Vec2,
        start_center: Vec2,
    },
    MovingNode {
        id: NodeId,
        start_screen: Vec2,
        start_pos: Vec2,
    },
}

/// Inline text-editing state shown as an HTML `<input>` overlay.
#[derive(Debug, Clone, PartialEq)]
struct EditState {
    node_id: NodeId,
    text: String,
    screen_pos: Vec2,
    width: f32,
    font_size: f32,
}

// ── Component ────────────────────────────────────────────────────────────────

/// An interactive infinite canvas rendered as inline SVG.
///
/// The parent owns the three signal props so it can build toolbars, info
/// panels, or any other chrome that reacts to canvas state.
///
/// # Props
///
/// * `canvas`   – the [`Canvas`] state (nodes, edges, undo history)
/// * `viewport` – current pan/zoom; written by scroll & drag handlers
/// * `selected` – the currently selected node, if any
///
/// # Inline editing
///
/// Double-click a node to open a text `<input>` centered on it.
/// For [`NodeContent::Text`] nodes the text content is edited via
/// [`Command::UpdateContent`]; for all other shapes the display label
/// is edited via [`Command::UpdateLabel`].  Both are undoable.
#[component]
pub fn CanvasView(
    canvas: Signal<Canvas>,
    viewport: Signal<Viewport>,
    selected: Signal<Option<NodeId>>,
) -> Element {
    let mut drag = use_signal(|| Drag::Idle);
    let mut drag_offset = use_signal(|| (Option::<NodeId>::None, Vec2::ZERO));
    let mut editing: Signal<Option<EditState>> = use_signal(|| None);

    // ── Read reactive state ──────────────────────────────────────────────

    let vp = viewport.read();
    let cvs = canvas.read();
    let (dragged_id, world_delta) = *drag_offset.read();
    let _ = editing.read(); // subscribe so we re-render when editing toggles

    let mut visible: Vec<Node> = cvs.query_viewport(&vp).into_iter().cloned().collect();
    let edges: Vec<_> = cvs.edges().cloned().collect();

    // Apply in-flight drag offset so the moved node tracks the pointer.
    if let Some(did) = dragged_id {
        for node in &mut visible {
            if node.id == did {
                node.transform.position += world_delta;
            }
        }
    }

    let zoom = vp.zoom;
    let center = vp.center;
    let screen = vp.screen_size;
    let sel = *selected.read();

    // ── Build SVG string ─────────────────────────────────────────────────

    let mut svg = String::with_capacity(16384);
    svg.push_str(&format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" style="position:absolute;inset:0;">"##,
        screen.x, screen.y,
    ));

    emit_defs(&mut svg, zoom);
    emit_grid(&mut svg, center, zoom, screen);

    for edge in &edges {
        let from_node = cvs.get_node(edge.from).cloned().map(|mut n| {
            if Some(n.id) == dragged_id {
                n.transform.position += world_delta;
            }
            n
        });
        let to_node = cvs.get_node(edge.to).cloned().map(|mut n| {
            if Some(n.id) == dragged_id {
                n.transform.position += world_delta;
            }
            n
        });
        if let (Some(a), Some(b)) = (from_node, to_node) {
            emit_edge(&mut svg, edge, &a, &b, center, zoom, screen);
        }
    }

    visible.sort_by_key(|n| n.z_index);
    for node in &visible {
        emit_node(&mut svg, node, sel == Some(node.id), center, zoom, screen);
    }

    svg.push_str("</svg>");

    // Release borrows before entering the event-handler closures.
    drop(vp);
    drop(cvs);

    let mut viewport = viewport;
    let mut selected = selected;

    // Pre-compute overlay props outside the RSX macro for readability.
    let edit_overlay = editing.read().as_ref().map(|e| {
        (
            e.screen_pos.x,
            e.screen_pos.y,
            e.width,
            e.font_size,
            e.text.clone(),
        )
    });

    // ── RSX ──────────────────────────────────────────────────────────────

    rsx! {
        div {
            style: "position:relative;width:100%;height:100%;overflow:hidden;\
                    background:rgb(248,250,252);cursor:grab;user-select:none;",

            // ── Double-click → open inline editor ────────────────────────
            ondoubleclick: move |evt| {
                let c = evt.data().page_coordinates();
                let sp = Vec2::new(c.x as f32, c.y as f32);
                let vp = viewport.read();
                let wp = s2w(sp, vp.center, vp.zoom, vp.screen_size);
                let (z, c, sc) = (vp.zoom, vp.center, vp.screen_size);
                drop(vp);

                let hit = {
                    let cvs = canvas.read();
                    cvs.hit_test(wp).first().map(|n| (*n).clone())
                };
                if let Some(node) = hit {
                    drag.set(Drag::Idle);
                    drag_offset.set((None, Vec2::ZERO));
                    let (text, width, font_size) = node_edit_info(&node, z);
                    let screen_pos = w2s(node.transform.position, c, z, sc);
                    editing.set(Some(EditState {
                        node_id: node.id, text, screen_pos, width, font_size,
                    }));
                    selected.set(Some(node.id));
                }
            },

            // ── Pointer down → select / start drag / commit edit ─────────
            onpointerdown: move |evt| {
                // Click outside the input commits the current edit.
                if editing.read().is_some() {
                    let mut canvas = canvas;
                    commit_edit(&mut editing, &mut canvas);
                    return;
                }

                let sp = page_pos(&evt);
                let vp = viewport.read();
                let wp = s2w(sp, vp.center, vp.zoom, vp.screen_size);
                drop(vp);

                let hit = canvas.read().hit_test(wp).first().map(|n| n.id);
                if let Some(node_id) = hit {
                    evt.stop_propagation();
                    let pos = canvas.read().get_node(node_id)
                        .map(|n| n.transform.position)
                        .unwrap_or(Vec2::ZERO);
                    drag.set(Drag::MovingNode {
                        id: node_id, start_screen: sp, start_pos: pos,
                    });
                    selected.set(Some(node_id));
                } else {
                    let center = viewport.read().center;
                    drag.set(Drag::Panning { start_screen: sp, start_center: center });
                    selected.set(None);
                }
            },

            // ── Pointer move → pan / drag node ──────────────────────────
            onpointermove: move |evt| {
                let d = *drag.read();
                let sp = page_pos(&evt);
                match d {
                    Drag::Panning { start_screen, start_center } => {
                        let delta = sp - start_screen;
                        let mut vp = viewport.write();
                        vp.center = start_center - delta / vp.zoom;
                    }
                    Drag::MovingNode { id, start_screen, .. } => {
                        let z = viewport.read().zoom;
                        drag_offset.set((Some(id), (sp - start_screen) / z));
                    }
                    Drag::Idle => {}
                }
            },

            // ── Pointer up → commit node move ───────────────────────────
            onpointerup: move |_| {
                if let Drag::MovingNode { id, start_pos, .. } = *drag.read() {
                    let (_, wd) = *drag_offset.read();
                    let final_pos = start_pos + wd;
                    let transform = canvas.read().get_node(id).map(|n| {
                        let mut t = n.transform;
                        t.position = final_pos;
                        t
                    });
                    if let Some(t) = transform {
                        let _ = canvas.write().apply(
                            Command::UpdateTransform { id, transform: t },
                        );
                    }
                }
                drag.set(Drag::Idle);
                drag_offset.set((None, Vec2::ZERO));
            },

            // ── Scroll → zoom ───────────────────────────────────────────
            onwheel: move |evt| {
                let dy = evt.data().delta().strip_units().y;
                let factor = if dy > 0.0 { 0.9 } else { 1.1 };
                let mut vp = viewport.write();
                let mid = vp.screen_size / 2.0;
                vp.zoom_toward(mid, factor);
            },

            // ── Mounted → measure container size ────────────────────────
            onmounted: move |evt| async move {
                if let Ok(rect) = evt.data().get_client_rect().await {
                    let (w, h) = (rect.width() as f32, rect.height() as f32);
                    if w > 0.0 && h > 0.0 {
                        viewport.write().screen_size = Vec2::new(w, h);
                    }
                }
            },

            // SVG layer — lives in its own div so that `dangerous_inner_html`
            // doesn't clobber the `<input>` overlay which is a sibling.
            div {
                style: "position:absolute;inset:0;",
                dangerous_inner_html: "{svg}",
            }

            // Inline text editor overlay.
            if let Some((x, y, w, fs, val)) = edit_overlay {
                input {
                    r#type: "text",
                    style: "position:absolute;\
                            left:{x}px;top:{y}px;\
                            transform:translate(-50%,-50%);\
                            width:{w}px;\
                            font-size:{fs}px;\
                            font-family:system-ui,sans-serif;\
                            font-weight:500;\
                            text-align:center;\
                            border:2px solid rgb(99,102,241);\
                            border-radius:4px;\
                            outline:none;\
                            padding:2px 6px;\
                            background:white;\
                            color:rgb(30,41,59);\
                            z-index:20;\
                            box-shadow:0 0 0 3px rgba(99,102,241,0.15);",
                    value: "{val}",
                    autofocus: true,
                    // Prevent pointer events from bubbling to the canvas handlers.
                    onpointerdown: move |evt| { evt.stop_propagation(); },
                    ondoubleclick: move |evt| { evt.stop_propagation(); },
                    oninput: move |evt| {
                        if let Some(e) = editing.write().as_mut() {
                            e.text = evt.value();
                        }
                    },
                    onkeydown: move |evt| {
                        if evt.key() == Key::Enter {
                            let mut canvas = canvas;
                            commit_edit(&mut editing, &mut canvas);
                        } else if evt.key() == Key::Escape {
                            editing.set(None);
                        }
                    },
                }
            }
        }
    }
}

// ── Inline editing helpers ───────────────────────────────────────────────────

/// Compute the initial text, input width, and font size for the edit overlay.
fn node_edit_info(node: &Node, zoom: f32) -> (String, f32, f32) {
    match &node.content {
        NodeContent::Text {
            content, font_size, ..
        } => {
            let fs = (font_size * zoom).clamp(10.0, 48.0);
            let w = (content.len() as f32 * fs * 0.65 + 40.0).max(120.0);
            (content.clone(), w, fs)
        }
        _ => {
            let label = node.label.clone().unwrap_or_default();
            let shape_width = match &node.content {
                NodeContent::Rect { width, .. } => *width,
                NodeContent::Ellipse { radius_x, .. } => radius_x * 2.0,
                _ => 100.0,
            };
            let w = (shape_width * zoom).max(80.0);
            let fs = (13.0 * zoom).clamp(10.0, 24.0);
            (label, w, fs)
        }
    }
}

/// Take the current [`EditState`] and apply it back to the canvas.
///
/// For [`NodeContent::Text`] nodes the text body is replaced via
/// [`Command::UpdateContent`]; for everything else the display label
/// is set via [`Command::UpdateLabel`].
fn commit_edit(editing: &mut Signal<Option<EditState>>, canvas: &mut Signal<Canvas>) {
    let Some(e) = editing.write().take() else {
        return;
    };
    let Some(node) = canvas.read().get_node(e.node_id).cloned() else {
        return;
    };

    match &node.content {
        NodeContent::Text {
            font_size,
            font_family,
            ..
        } => {
            let _ = canvas.write().apply(Command::UpdateContent {
                id: e.node_id,
                content: NodeContent::Text {
                    content: e.text,
                    font_size: *font_size,
                    font_family: font_family.clone(),
                    max_width: None,
                },
            });
        }
        _ => {
            let label = if e.text.is_empty() {
                None
            } else {
                Some(e.text)
            };
            let _ = canvas.write().apply(Command::UpdateLabel {
                id: e.node_id,
                label,
            });
        }
    }
}

// ── Coordinate helpers ───────────────────────────────────────────────────────

/// World → screen-pixel coordinate transform.
fn w2s(world: Vec2, center: Vec2, zoom: f32, screen: Vec2) -> Vec2 {
    screen / 2.0 + (world - center) * zoom
}

/// Screen-pixel → world coordinate transform.
fn s2w(screen_pt: Vec2, center: Vec2, zoom: f32, screen: Vec2) -> Vec2 {
    center + (screen_pt - screen / 2.0) / zoom
}

/// Extract page coordinates from any pointer-like event.
fn page_pos(evt: &Event<PointerData>) -> Vec2 {
    let c = evt.data().page_coordinates();
    Vec2::new(c.x as f32, c.y as f32)
}

/// Format a [`Color`] as a CSS `rgb()` or `rgba()` string.
fn css(c: &Color) -> String {
    let (r, g, b) = (
        (c.r * 255.0) as u8,
        (c.g * 255.0) as u8,
        (c.b * 255.0) as u8,
    );
    if (c.a - 1.0).abs() < 1e-4 {
        format!("rgb({r},{g},{b})")
    } else {
        format!("rgba({r},{g},{b},{:.2})", c.a)
    }
}

/// Format a [`Color`] as a CSS `rgba()` string with a custom alpha.
fn css_alpha(c: &Color, a: f32) -> String {
    let (r, g, b) = (
        (c.r * 255.0) as u8,
        (c.g * 255.0) as u8,
        (c.b * 255.0) as u8,
    );
    format!("rgba({r},{g},{b},{a:.2})")
}

// ── SVG generation ───────────────────────────────────────────────────────────
//
// All `emit_*` functions append SVG fragments to a pre-allocated `String`.
// Coordinates are in screen-pixel space (already transformed from world space).

/// Shared SVG `<defs>` — arrowhead marker and drop-shadow / selection filters.
fn emit_defs(svg: &mut String, zoom: f32) {
    let ms = (8.0 * zoom).clamp(4.0, 16.0);
    svg.push_str(&format!(
        r##"<defs>
  <marker id="ah" viewBox="0 0 10 10" refX="10" refY="5"
          markerWidth="{ms:.1}" markerHeight="{ms:.1}"
          orient="auto-start-reverse" markerUnits="userSpaceOnUse">
    <path d="M0,1 L10,5 L0,9" fill="none" stroke="rgb(148,163,184)"
          stroke-width="1.2" stroke-linejoin="round"/>
  </marker>
  <filter id="shadow" x="-20%" y="-20%" width="140%" height="140%">
    <feDropShadow dx="0" dy="1" stdDeviation="3" flood-color="rgba(0,0,0,0.08)"/>
  </filter>
  <filter id="sel-glow" x="-30%" y="-30%" width="160%" height="160%">
    <feDropShadow dx="0" dy="0" stdDeviation="4" flood-color="rgba(99,102,241,0.45)"/>
  </filter>
</defs>"##
    ));
}

/// Adaptive dot grid.  Step size snaps to 1-2-5 multiples so density stays
/// consistent across zoom levels.  The origin gets a larger, tinted dot.
fn emit_grid(svg: &mut String, center: Vec2, zoom: f32, screen: Vec2) {
    let raw = 40.0 / zoom;
    let mag = 10f32.powf(raw.log10().floor());
    let ratio = raw / mag;
    let step = if ratio > 5.0 {
        10.0
    } else if ratio > 2.0 {
        5.0
    } else {
        2.0
    } * mag;

    let half = screen / (2.0 * zoom);
    let wmin = center - half;
    let wmax = center + half;
    let dot_r = (1.0 * zoom).clamp(0.4, 1.8);

    let mut x = (wmin.x / step).floor() * step;
    while x <= wmax.x {
        let mut y = (wmin.y / step).floor() * step;
        while y <= wmax.y {
            let sp = w2s(Vec2::new(x, y), center, zoom, screen);
            svg.push_str(&format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="{dot_r:.1}" fill="rgba(148,163,184,0.25)"/>"##,
                sp.x, sp.y,
            ));
            y += step;
        }
        x += step;
    }

    let origin = w2s(Vec2::ZERO, center, zoom, screen);
    let origin_r = dot_r * 2.5;
    svg.push_str(&format!(
        r##"<circle cx="{:.1}" cy="{:.1}" r="{origin_r:.1}" fill="rgba(99,102,241,0.2)"/>"##,
        origin.x, origin.y,
    ));
}

// ── Edge rendering ───────────────────────────────────────────────────────────

/// Compute the point where an edge exits a node's boundary toward `toward`.
///
/// For rects the intersection with the bounding box is computed; for
/// ellipses the parametric boundary point is used.
fn node_boundary_point(node: &Node, toward: Vec2) -> Vec2 {
    let c = node.transform.position;
    let d = toward - c;
    if d.length_squared() < 1e-6 {
        return c;
    }

    match &node.content {
        NodeContent::Rect { width, height, .. } => {
            let (hw, hh) = (width / 2.0, height / 2.0);
            if hw < 1e-6 || hh < 1e-6 {
                return c;
            }
            let tx = if d.x.abs() > 1e-6 {
                hw / d.x.abs()
            } else {
                f32::MAX
            };
            let ty = if d.y.abs() > 1e-6 {
                hh / d.y.abs()
            } else {
                f32::MAX
            };
            c + d * tx.min(ty)
        }
        NodeContent::Ellipse { radius_x, radius_y } => {
            let angle = d.y.atan2(d.x);
            c + Vec2::new(radius_x * angle.cos(), radius_y * angle.sin())
        }
        _ => {
            let (min, max) = node.world_bounds();
            let (hw, hh) = ((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
            if hw < 1e-6 || hh < 1e-6 {
                return c;
            }
            let tx = if d.x.abs() > 1e-6 {
                hw / d.x.abs()
            } else {
                f32::MAX
            };
            let ty = if d.y.abs() > 1e-6 {
                hh / d.y.abs()
            } else {
                f32::MAX
            };
            c + d * tx.min(ty)
        }
    }
}

/// Emit an edge as a subtle cubic Bézier curve with optional arrowheads and label.
fn emit_edge(
    svg: &mut String,
    edge: &Edge,
    from: &Node,
    to: &Node,
    center: Vec2,
    zoom: f32,
    screen: Vec2,
) {
    let sp_start = w2s(
        node_boundary_point(from, to.transform.position),
        center,
        zoom,
        screen,
    );
    let sp_end = w2s(
        node_boundary_point(to, from.transform.position),
        center,
        zoom,
        screen,
    );

    let color = css(&edge.stroke.color);
    let lw = (edge.stroke.width * zoom).clamp(0.8, 4.0);

    let marker = match edge.edge_type {
        EdgeType::Arrow | EdgeType::Dependency => r##" marker-end="url(#ah)""##,
        EdgeType::Bidirectional => r##" marker-start="url(#ah)" marker-end="url(#ah)""##,
        EdgeType::Line => "",
    };

    let dx = sp_end.x - sp_start.x;
    let dy = sp_end.y - sp_start.y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return;
    }

    // Perpendicular offset for a gentle curve.
    let (nx, ny) = (-dy / dist, dx / dist);
    let curve = dist * 0.03;
    let cp1 = (
        sp_start.x + dx * 0.3 + nx * curve,
        sp_start.y + dy * 0.3 + ny * curve,
    );
    let cp2 = (
        sp_start.x + dx * 0.7 + nx * curve,
        sp_start.y + dy * 0.7 + ny * curve,
    );

    svg.push_str(&format!(
        r##"<path d="M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{color}" stroke-width="{lw:.1}" stroke-linecap="round"{marker}/>"##,
        sp_start.x, sp_start.y, cp1.0, cp1.1, cp2.0, cp2.1, sp_end.x, sp_end.y,
    ));

    if let Some(label) = &edge.label {
        let mid = (sp_start + sp_end) / 2.0;
        let fs = (11.0 * zoom).clamp(7.0, 14.0);
        let pad = fs * 0.4;
        let tw = label.len() as f32 * fs * 0.42;
        svg.push_str(&format!(
            r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3" fill="rgb(248,250,252)" fill-opacity="0.9"/>"##,
            mid.x - tw / 2.0 - pad, mid.y - fs / 2.0 - pad * 0.6, tw + pad * 2.0, fs + pad * 1.2,
        ));
        svg.push_str(&format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-family="system-ui,sans-serif" font-size="{fs:.1}" fill="rgb(100,116,139)" font-weight="500">{label}</text>"##,
            mid.x, mid.y,
        ));
    }
}

// ── Node rendering ───────────────────────────────────────────────────────────

/// Emit a single node.  Each shape is rendered as a white card + translucent
/// colour fill + optional selection ring.
fn emit_node(svg: &mut String, node: &Node, selected: bool, center: Vec2, zoom: f32, screen: Vec2) {
    let filter = if selected {
        r##" filter="url(#sel-glow)""##
    } else {
        r##" filter="url(#shadow)""##
    };

    let fill_str = node
        .style
        .fill
        .as_ref()
        .map(|f| css_alpha(&f.color, 0.12))
        .unwrap_or_else(|| "rgba(255,255,255,0.9)".into());

    let stroke_str = node
        .style
        .fill
        .as_ref()
        .map(|f| css(&f.color))
        .or_else(|| node.style.stroke.as_ref().map(|s| css(&s.color)))
        .unwrap_or_else(|| "rgb(203,213,225)".into());

    let sel_stroke = if selected {
        "rgb(99,102,241)"
    } else {
        &stroke_str
    };

    match &node.content {
        NodeContent::Rect {
            width,
            height,
            corner_radius,
        } => {
            let tl = w2s(
                node.transform.position - Vec2::new(*width / 2.0, *height / 2.0),
                center,
                zoom,
                screen,
            );
            let (w, h) = (width * zoom, height * zoom);
            let r = (corner_radius * zoom).max(3.0);

            // Background card.
            svg.push_str(&format!(
                r##"<rect x="{:.1}" y="{:.1}" width="{w:.1}" height="{h:.1}" rx="{r:.1}" fill="rgba(255,255,255,0.95)" stroke="{sel_stroke}" stroke-width="1.5"{filter}/>"##,
                tl.x, tl.y,
            ));
            // Translucent colour overlay.
            svg.push_str(&format!(
                r##"<rect x="{:.1}" y="{:.1}" width="{w:.1}" height="{h:.1}" rx="{r:.1}" fill="{fill_str}" stroke="none"/>"##,
                tl.x, tl.y,
            ));
            if selected {
                svg.push_str(&format!(
                    r##"<rect x="{:.1}" y="{:.1}" width="{w:.1}" height="{h:.1}" rx="{r:.1}" fill="none" stroke="rgb(99,102,241)" stroke-width="2"/>"##,
                    tl.x, tl.y,
                ));
            }
            if let Some(label) = &node.label {
                let (cx, cy) = (tl.x + w / 2.0, tl.y + h / 2.0);
                let fs = (13.0 * zoom).clamp(7.0, 18.0);
                svg.push_str(&format!(
                    r##"<text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" dominant-baseline="central" font-family="system-ui,sans-serif" font-size="{fs:.1}" fill="rgb(30,41,59)" font-weight="500">{label}</text>"##,
                ));
            }
        }

        NodeContent::Ellipse { radius_x, radius_y } => {
            let cp = w2s(node.transform.position, center, zoom, screen);
            let (rx, ry) = (radius_x * zoom, radius_y * zoom);

            svg.push_str(&format!(
                r##"<ellipse cx="{:.1}" cy="{:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="rgba(255,255,255,0.95)" stroke="{sel_stroke}" stroke-width="1.5"{filter}/>"##,
                cp.x, cp.y,
            ));
            svg.push_str(&format!(
                r##"<ellipse cx="{:.1}" cy="{:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{fill_str}" stroke="none"/>"##,
                cp.x, cp.y,
            ));
            if selected {
                svg.push_str(&format!(
                    r##"<ellipse cx="{:.1}" cy="{:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="none" stroke="rgb(99,102,241)" stroke-width="2"/>"##,
                    cp.x, cp.y,
                ));
            }
            if let Some(label) = &node.label {
                let fs = (radius_x.min(*radius_y) * 0.4 * zoom).clamp(7.0, 16.0);
                svg.push_str(&format!(
                    r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-family="system-ui,sans-serif" font-size="{fs:.1}" fill="rgb(30,41,59)" font-weight="500">{label}</text>"##,
                    cp.x, cp.y,
                ));
            }
        }

        NodeContent::Text {
            content, font_size, ..
        } => {
            let sp = w2s(node.transform.position, center, zoom, screen);
            let fs = font_size * zoom;
            let color = node
                .style
                .fill
                .as_ref()
                .map(|f| css(&f.color))
                .unwrap_or_else(|| "rgb(30,41,59)".into());
            let weight = if fs > 16.0 { "600" } else { "400" };
            svg.push_str(&format!(
                r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-family="system-ui,sans-serif" font-size="{fs:.1}" fill="{color}" font-weight="{weight}">{content}</text>"##,
                sp.x, sp.y,
            ));
        }

        NodeContent::Line { start, end } => {
            let a = w2s(node.transform.transform_point(*start), center, zoom, screen);
            let b = w2s(node.transform.transform_point(*end), center, zoom, screen);
            let c = node
                .style
                .stroke
                .as_ref()
                .map(|s| css(&s.color))
                .unwrap_or_else(|| stroke_str.clone());
            let lw = node
                .style
                .stroke
                .as_ref()
                .map(|s| s.width * zoom)
                .unwrap_or(1.5);
            svg.push_str(&format!(
                r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{c}" stroke-width="{lw:.1}" stroke-linecap="round"/>"##,
                a.x, a.y, b.x, b.y,
            ));
        }

        NodeContent::Path { points, closed } => {
            if points.is_empty() {
                return;
            }
            let mut d = String::new();
            for (i, pt) in points.iter().enumerate() {
                let sp = w2s(node.transform.transform_point(*pt), center, zoom, screen);
                if i == 0 {
                    d.push_str(&format!("M{:.1},{:.1}", sp.x, sp.y));
                } else {
                    d.push_str(&format!(" L{:.1},{:.1}", sp.x, sp.y));
                }
            }
            if *closed {
                d.push('Z');
            }
            svg.push_str(&format!(
                r##"<path d="{d}" fill="{fill_str}" stroke="{stroke_str}" stroke-width="1.5" stroke-linejoin="round"{filter}/>"##,
            ));
        }

        _ => {
            let (min, max) = node.world_bounds();
            let tl = w2s(min, center, zoom, screen);
            let br = w2s(max, center, zoom, screen);
            let (w, h) = ((br.x - tl.x).max(1.0), (br.y - tl.y).max(1.0));
            svg.push_str(&format!(
                r##"<rect x="{:.1}" y="{:.1}" width="{w:.1}" height="{h:.1}" fill="rgba(241,245,249,0.8)" stroke="rgb(203,213,225)" stroke-width="1" stroke-dasharray="4"{filter}/>"##,
                tl.x, tl.y,
            ));
        }
    }
}
