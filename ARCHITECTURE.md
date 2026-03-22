# Architecture

## What canwas IS

canwas is an **infinite canvas rendering engine**. It replaces systems like
Excalidraw, tldraw, and Figma's canvas layer. The entire rendering pipeline —
culling, LOD, command generation, output — is owned by canwas. Browser drawing
APIs (Canvas 2D, WebGPU) are output surfaces; canwas decides what to draw,
when, and how.

## Design Principles

1. **canwas owns the render pipeline** — every pixel flows through `RenderPipeline::render()` → `Vec<RenderCommand>` → `impl RenderBackend`. No ad-hoc rendering. No `innerHTML` shortcuts. No third-party drawing libraries.

2. **Engine ≠ Frontend** — the core engine has zero rendering or UI dependencies. It can drive a web app, a terminal, a spreadsheet, or a headless test harness.

3. **Commands are the only mutation path** — every state change goes through `Canvas::apply(Command)`, which validates, applies, computes the undo inverse, updates the spatial index, and emits events. No backdoors.

4. **Serializable everything** — commands, events, nodes, edges, snapshots — all implement `serde::Serialize + Deserialize`. This enables persistence, collaboration, replay, and snapshot testing.

5. **Spatial-first performance** — an R\*-tree indexes every node by its world-space AABB. Viewport queries are O(log n + k), making it practical to have 1M nodes with sub-millisecond culling.

6. **LOD is mandatory** — at scale, most nodes are dots or hidden. The LOD system ensures rendering cost is proportional to what's actually visible at the current detail level, not total canvas size.

## Crate Dependency Graph

```
canwas (umbrella)
├── canwas-core         ← pure engine, zero rendering deps
└── canwas-renderer     ← render traits + pipeline
    └── canwas-core

canwas-cli
└── canwas-core

canwas-dioxus           ← Dioxus component
├── canwas-core
├── canwas-renderer
└── canwas-wgpu (WASM only) ← WebGPU `RenderBackend`

canwas-wgpu (WASM)
├── canwas-core
└── canwas-renderer

examples/canvas-app     ← Dioxus web app binary
├── canwas-core
└── canwas-dioxus

examples/wgpu-pan-minimal ← tiny WebGPU + pan (no Signals on input path; isolation harness)
├── canwas-core
├── canwas-renderer
├── canwas-wgpu
└── dioxus (mount only)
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
    fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), Self::Error>;
    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error>;
    fn end_frame(&mut self) -> Result<(), Self::Error>;
    fn name(&self) -> &str;
}
```

Built-in backends: `NullBackend` (benchmarking), `RecordingBackend` (test assertions).

## Coordinate spaces (web, anti-stretch)

Rendering must not mix **CSS logical pixels**, **canvas / surface physical pixels**,
and the **camera uniform** inconsistently.

| Quantity | Meaning |
| -------- | ------- |
| `Viewport.screen_size` | **CSS px** (layout), same as hit-testing / pointer math |
| `<canvas>` CSS size | Typically `width/height: 100%` of the host container |
| Backing store / `SurfaceConfiguration` | `(screen_size * device_pixel_ratio).round()` as `u32`, minimum 1 |
| World → clip transform (`begin_frame`) | Built from **`Viewport`** using **logical** `screen_size` — **not** physical pixel dimensions |

`resize` / `configure` must run when DPR or layout size changes (same triggers as
the Dioxus paint path and pointer-driven `screen_size` sync).

## Web Integration (`canwas-dioxus`)

The `canwas-dioxus` crate provides a Dioxus component that hosts the canvas
in a web application. It has two distinct responsibilities:

1. **Rendering** — delegates to `canwas-renderer`'s `RenderPipeline`, which
   produces `Vec<RenderCommand>`. A web backend (`impl RenderBackend`) draws
   these commands to a `<canvas>` or `<div>` using Canvas 2D, **WebGPU** (`wgpu`,
   WASM), or an HTML/CSS DOM backend. The pipeline handles culling, LOD, and sorting;
   the backend handles draw calls.

2. **Interaction** — manages pointer events, drag state, zoom, selection,
   and inline text editing. Hit-testing uses `canwas-core`'s spatial index,
   not DOM events on rendered elements.

```
┌──────────────────────────────────────────────────────────┐
│  App (Dioxus)                                            │
│  ┌────────────────────────────────────────────────────┐  │
│  │  CanvasView component                              │  │
│  │                                                    │  │
│  │  ┌──────────┐  ┌───────────┐  ┌───────────────┐   │  │
│  │  │ Viewport │  │  Canvas   │  │  Selected     │   │  │
│  │  │ (Signal) │  │  (Signal) │  │  (Signal)     │   │  │
│  │  └──────────┘  └───────────┘  └───────────────┘   │  │
│  │        │              │                            │  │
│  │        ▼              ▼                            │  │
│  │  ┌──────────────────────────────────────────┐      │  │
│  │  │  RenderPipeline::render(canvas, viewport)│      │  │
│  │  │    → Cull (spatial index)                │      │  │
│  │  │    → LOD  (screen-space area)            │      │  │
│  │  │    → Sort (z-index)                      │      │  │
│  │  │    → Emit (Vec<RenderCommand>)           │      │  │
│  │  └──────────────────────────────────────────┘      │  │
│  │        │                                           │  │
│  │        ▼                                           │  │
│  │  ┌──────────────────────────────┐                  │  │
│  │  │  Web RenderBackend           │                  │  │
│  │  │  <canvas> element            │                  │  │
│  │  │  Canvas2D / WebGPU context   │                  │  │
│  │  └──────────────────────────────┘                  │  │
│  │                                                    │  │
│  │  ┌──────────────────────────────┐                  │  │
│  │  │  Interaction layer           │                  │  │
│  │  │  Pointer events → Drag FSM  │                  │  │
│  │  │  Wheel → zoom               │                  │  │
│  │  │  Dblclick → inline edit     │                  │  │
│  │  └──────────────────────────────┘                  │  │
│  │                                                    │  │
│  │  ┌──────────────────────────────┐                  │  │
│  │  │  HTML overlays (Dioxus DOM) │                  │  │
│  │  │  <input> for text editing   │                  │  │
│  │  │  Selection handles          │                  │  │
│  │  └──────────────────────────────┘                  │  │
│  └────────────────────────────────────────────────────┘  │
│                                                          │
│  Toolbar, InfoPanel, PerfPanel — normal Dioxus UI chrome │
└──────────────────────────────────────────────────────────┘
```

Key points:

- Dioxus manages UI chrome (toolbar, panels, overlays) — not canvas content.
- Canvas content is rendered by the backend to a `<canvas>` element, outside
  the virtual DOM. No `innerHTML`. No SVG string building.
- The backend calls `begin_frame(viewport)` → `execute(commands)` → `end_frame()`
  each time the canvas or viewport changes.
- Interaction uses `canwas-core`'s spatial index for hit-testing and
  `Viewport` for coordinate transforms — no reliance on DOM hit-testing.

**`canwas-dioxus` layout:** [`CanvasView`](crates/canwas-dioxus/src/view.rs) is a thin shell (DOM + input).
The **`CanvasRuntime`** ([`crates/canwas-dioxus/src/runtime/`](crates/canwas-dioxus/src/runtime/)) owns backend
switching, WebGPU async init with a **generation token**, and (WASM) the **single** `requestAnimationFrame`
loop that calls the shared paint path. See [`crates/canwas-dioxus/docs/canvas-runtime.md`](crates/canwas-dioxus/docs/canvas-runtime.md).

**Example app** (`examples/canvas-app`):

```bash
cd examples/canvas-app
dx serve
```

**WebGPU / input isolation** (`examples/wgpu-pan-minimal`): minimal Dioxus shell; pointer listeners are
`web_sys` + `Rc<RefCell<…>>`; render runs in `requestAnimationFrame`. Use this to separate **Dioxus
signal re-entrancy** issues from **wgpu** issues (see example `README.md` and Dioxus
[#4124](https://github.com/DioxusLabs/dioxus/issues/4124)).

```bash
cd examples/wgpu-pan-minimal
dx serve
```

The example seeds a small scene (a few shapes) and fullscreen `CanvasView` only — no toolbar
or perf HUD — to keep the render path easy to compare with `wgpu-pan-minimal`.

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
