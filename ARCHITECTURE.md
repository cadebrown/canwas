# Architecture

## Design Principles

1. **Engine ≠ Frontend** — the core engine has zero rendering or UI dependencies. It can drive a web app, a terminal, a spreadsheet, or a headless test harness.

2. **Commands are the only mutation path** — every state change goes through `Canvas::apply(Command)`, which validates, applies, computes the undo inverse, updates the spatial index, and emits events. No backdoors.

3. **Serializable everything** — commands, events, nodes, edges, snapshots — all implement `serde::Serialize + Deserialize`. This enables persistence, collaboration, replay, and snapshot testing.

4. **Spatial-first performance** — an R\*-tree indexes every node by its world-space AABB. Viewport queries are O(log n + k), making it practical to have 1M nodes with sub-millisecond culling.

## Crate Dependency Graph

```
canwas (umbrella)
├── canwas-core         ← pure engine, zero rendering deps
└── canwas-renderer     ← render traits + pipeline
    └── canwas-core

canwas-cli
└── canwas-core

canwas-dioxus           ← Dioxus component (SVG canvas)
└── canwas-core

examples/canvas-app     ← Dioxus web app binary
├── canwas-core
└── canwas-dioxus
```

## Core Data Model (`canwas-core`)

### Entity IDs

Every entity gets a UUID-backed newtype ID (`NodeId`, `EdgeId`, `LayerId`). UUIDs ensure global uniqueness for multi-user collaboration.

### Node

A `Node` is the fundamental canvas element:

```
Node
├── id: NodeId              (identity)
├── transform: Transform2D  (position, rotation, scale)
├── content: NodeContent     (Rect, Ellipse, Text, Image, Group, Frame, ...)
├── style: Style             (fill, stroke, opacity)
├── z_index: i32             (draw order)
├── visible / locked         (interaction flags)
├── parent / children        (hierarchy for groups)
└── metadata: HashMap        (app-specific extensions)
```

### NodeContent

Type-tagged enum defining intrinsic geometry:

| Variant | Parameters | Use case |
|---------|-----------|----------|
| `Rect` | width, height, corner_radius | Boxes, cards, buttons |
| `Ellipse` | radius_x, radius_y | Circles, ovals |
| `Line` | start, end | Connectors |
| `Path` | points, closed | Freeform shapes |
| `Text` | content, font_size, font_family | Labels, annotations |
| `Image` | source, width, height | Raster content |
| `Group` | (children on Node) | Logical grouping |
| `Frame` | width, height, clip_content | Artboards |

### Transform2D

Decomposed 2D affine: `(position: Vec2, rotation: f32, scale: Vec2)`. Applied in TRS order (Scale → Rotate → Translate). Converts to `glam::Affine2` for matrix math.

### Edges

`Edge` connects two nodes by ID, with configurable `EdgeType` (Arrow, Bidirectional, etc.) and `EdgeRouting` (Direct, Orthogonal, Bezier, Waypoints).

## State Machine (`Canvas`)

```
┌───────────────────────────────────────────────┐
│                    Canvas                      │
│                                               │
│  nodes: HashMap<NodeId, Node>                 │
│  edges: HashMap<EdgeId, Edge>                 │
│  spatial_index: SpatialIndex  (R*-tree)       │
│  selection: Selection                         │
│  undo_stack: Vec<Command>                     │
│  redo_stack: Vec<Command>                     │
│                                               │
│  apply(Command) → Result<Vec<Event>>          │
│  undo()         → Result<Vec<Event>>          │
│  redo()         → Result<Vec<Event>>          │
│  query_viewport(&Viewport) → Vec<&Node>       │
│  hit_test(Vec2)            → Vec<&Node>       │
│  snapshot()                → CanvasSnapshot    │
│  restore(CanvasSnapshot)                       │
└───────────────────────────────────────────────┘
```

### Command Flow

```
Command ──► validate ──► compute inverse ──► mutate state ──► update spatial index ──► emit events
                              │
                              ▼
                         undo_stack.push(inverse)
                         redo_stack.clear()
```

### Undo/Redo

Each command produces its own inverse at apply time:

| Command | Inverse |
|---------|---------|
| `InsertNode { node }` | `RemoveNode { id }` |
| `RemoveNode { id }` | `InsertNode { captured_node }` + `InsertEdge` for connected edges |
| `UpdateTransform { id, new }` | `UpdateTransform { id, old }` |
| `Batch { commands }` | `Batch { reversed_inverses }` |

## Render Pipeline (`canwas-renderer`)

```
Canvas + Viewport
       │
       ▼
  ┌─────────┐
  │  Cull    │  spatial index query → visible nodes
  ├─────────┤
  │  LOD     │  screen-space area → Hidden / Dot / Simplified / Full
  ├─────────┤
  │  Sort    │  z-index ordering
  ├─────────┤
  │  Emit    │  node → Vec<RenderCommand>
  └─────────┘
       │
       ▼
  Vec<RenderCommand>
       │
       ▼
  impl RenderBackend
```

### LOD System

| Level | Screen Area | Rendering |
|-------|-------------|-----------|
| Hidden | < 1 px² | Skip entirely |
| Dot | 1–25 px² | Single colored dot |
| Simplified | 25–400 px² | Basic shape, no text/images |
| Full | > 400 px² | Complete rendering |

Thresholds are configurable via `LodPolicy` trait.

### RenderBackend trait

```rust
trait RenderBackend {
    fn begin_frame(&mut self) -> Result<(), Self::Error>;
    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error>;
    fn end_frame(&mut self) -> Result<(), Self::Error>;
}
```

Built-in backends: `NullBackend` (benchmarking), `RecordingBackend` (test assertions).

## Dioxus Integration (`canwas-dioxus`)

The `canwas-dioxus` crate provides a pure Rust `CanvasView` component for [Dioxus](https://dioxuslabs.com) 0.7. No JavaScript, no Canvas2D, no WebGPU — the entire canvas is rendered as inline SVG built from a `String` and injected via `dangerous_inner_html`.

```
┌──────────────────────────────────────────┐
│  App (Dioxus)                            │
│  ┌────────────────────────────────────┐  │
│  │  CanvasView component              │  │
│  │  ┌──────────┐  ┌───────────────┐   │  │
│  │  │ Viewport │  │  Canvas       │   │  │
│  │  │ (Signal) │  │  (Signal)     │   │  │
│  │  └──────────┘  └───────────────┘   │  │
│  │         │                │         │  │
│  │     pointer/wheel    query_viewport│  │
│  │     + dblclick       + edges()     │  │
│  │         │                │         │  │
│  │         ▼                ▼         │  │
│  │  ┌──────────────────────────────┐  │  │
│  │  │  Inline SVG: dot grid,      │  │  │
│  │  │  Bézier edges, nodes with   │  │  │
│  │  │  drop shadows, labels       │  │  │
│  │  ├──────────────────────────────┤  │  │
│  │  │  HTML <input> overlay for   │  │  │
│  │  │  inline text editing        │  │  │
│  │  └──────────────────────────────┘  │  │
│  └────────────────────────────────────┘  │
└──────────────────────────────────────────┘
```

**How it works:**

1. `Canvas`, `Viewport`, and `selected` are held as Dioxus `Signal`s — reactive state that triggers re-renders on mutation.
2. Pointer events (down/move/up) drive a `Drag` state machine: `Idle`, `Panning`, or `MovingNode`.
3. Wheel events adjust `Viewport::zoom_toward()`.
4. Each frame, the component queries visible nodes via the R\*-tree (`canvas.query_viewport`), builds an SVG string with dot grid, edges (boundary-clipped Bézier curves with arrowheads), and nodes (layered fill + selection glow), then injects it as `dangerous_inner_html`.
5. Double-click on a node opens an inline `<input>` overlay (a sibling div, not inside the SVG) for editing labels or text content. Enter commits via `Command::UpdateLabel` or `Command::UpdateContent`; Escape cancels.
6. The SVG and `<input>` live in separate child divs to avoid `dangerous_inner_html` clobbering the overlay.

**Example app** (`examples/canvas-app`):

```bash
cd examples/canvas-app
dx serve
```

The example seeds a scene with an architecture diagram and provides a toolbar to create shapes, undo/redo, delete, and zoom. Info and performance panels show canvas stats and frame timing.

## Testing Strategy

1. **Unit tests** — Every module has inline `#[cfg(test)] mod tests` (id, color, style, transform, viewport, node, edge, spatial, events, error, canvas). They cover serde roundtrips, math/viewport invariants, and error paths (e.g. `NodeNotFound`, `NothingToUndo`, `DanglingEdgeReference`).

2. **Snapshot tests** — `insta` YAML snapshots lock exact data.
   Snapshots are integration-level only and live in `crates/canwas-core/tests/snapshots/`. Scenario tests apply command sequences and snapshot the **event sequence** and **final canvas state**. Fixed IDs (via `tests/common/mod.rs`) keep snapshots deterministic.

3. **Scenario tests** (`crates/canwas-core/tests/engine_scenarios.rs`) — Apply a list of commands, collect events, then `insta::insta::assert_yaml_snapshot!` on event summaries and/or `CanvasSnapshot`. Scenarios include: insert/remove, undo/redo, batch atomic undo, edge cascade on node remove, selection flow, mixed-ops final state. These are the first line of defence for regressions in command semantics and event ordering.

4. **Doc tests** — All public API examples in doc comments are compiled and run.

5. **TDD workflow** — Write failing tests first, human reviews that they assert the right thing, then implement until they pass.

## Future Work

- **TUI renderer** — `canwas-render-tui` via ratatui for terminal visualization
- **Text rendering** — glyph rasterization in the WebGPU backend (currently text → colored rect placeholder)
- **Image/texture support** — texture atlas and GPU texture sampling for `DrawImage` commands
- **Collaboration** — CRDT-based multi-user editing in `canwas-collab`
- **Plugin system** — runtime-injectable node types, behaviors, and renderers
- **Benchmarks** — criterion benchmarks for spatial queries, command throughput, render pipeline
