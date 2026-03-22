# canwas

An infinite canvas rendering engine for Rust. canwas replaces systems like
Excalidraw, tldraw, and Figma's canvas layer — it owns the entire rendering
pipeline from spatial queries to pixels on screen.

Data-driven. Render-agnostic. Built for scale.

## Repository structure

```
canwas/
├── Cargo.toml                 # Workspace root
├── ARCHITECTURE.md
├── README.md
├── crates/
│   ├── canwas-core/           # Pure engine (no rendering deps)
│   │   ├── src/               # Library source
│   │   │   ├── lib.rs
│   │   │   ├── canvas.rs      # State machine, undo/redo
│   │   │   ├── events.rs      # Command, Event
│   │   │   └── node.rs, edge.rs, spatial.rs, viewport.rs, ...
│   │   └── tests/             # Integration tests
│   │       ├── common/        # Shared helpers (fixed IDs, apply_sequence)
│   │       ├── engine_scenarios.rs   # Command-sequence → events + state
│   │       └── snapshots/     # insta snapshots from scenario tests
│   ├── canwas-renderer/       # Render trait, LOD, pipeline
│   ├── canwas/                # Umbrella crate
│   ├── canwas-cli/            # CLI (validate, inspect, stats)
│   ├── canwas-dioxus/         # Dioxus `CanvasView` (Canvas2D / WebGPU / DOM)
│   └── canwas-wgpu/           # WebGPU backend (WASM)
└── examples/
    ├── smokecheck/            # Minimal Dioxus widget smokecheck (no canwas)
    ├── canvas-app/            # Minimal CanvasView debug shell — see examples/canvas-app/README.md
    └── wgpu-pan-minimal/      # Tiny WebGPU + pan isolation harness
```

Source lives under `crates/<name>/src/`. The engine is fully testable without any frontend.

## Goals

- **Own the pipeline** — canwas is the rendering engine, not a wrapper around one. Culling, LOD, command generation, and output are all canwas code. Browser APIs are just output surfaces.
- **Pure Rust, WASM-first** — runs natively and in the browser via WebAssembly
- **Backend-swappable** — same engine drives Canvas 2D, WebGPU, terminal, or headless backends via `impl RenderBackend`
- **Data & event driven** — canvas state is a pure data model mutated only through serializable commands; fully testable without a frontend
- **Scale** — spatial indexing and LOD system designed for 1M+ objects
- **Modular** — use the pieces you need; `canwas-core` has zero rendering dependencies

## Workspace

| Crate | Description |
|-------|-------------|
| `canwas-core` | Pure engine: data model, spatial index, events, undo/redo, state machine |
| `canwas-renderer` | Render backend trait, command buffer, LOD policy, pipeline |
| `canwas` | Umbrella crate re-exporting core + renderer |
| `canwas-cli` | CLI for snapshot inspection, validation, and diagnostics |
| `canwas-dioxus` | Dioxus `CanvasView` — pan, zoom, drag, inline edit; backends: Canvas2D, WebGPU, DOM |
| `canwas-wgpu` | WebGPU renderer for WASM (`wgpu`) |

### Future crates (planned)

| Crate | Description |
|-------|-------------|
| `canwas-render-tui` | Terminal renderer via ratatui |
| `canwas-collab` | Multi-user collaboration (CRDT-based) |

## Quick start

```rust
use canwas::prelude::*;

let mut canvas = Canvas::new();

// Create a blue rectangle
let node = NodeBuilder::new(NodeContent::rect(200.0, 120.0))
    .position(Vec2::new(400.0, 300.0))
    .style(Style::default().with_fill(Color::BLUE))
    .build();

// Commands are the only way to mutate state
canvas.apply(Command::InsertNode { node }).unwrap();

// Query what's visible in a viewport
let viewport = Viewport::new(Vec2::ZERO, 1.0, Vec2::new(1920.0, 1080.0));
let visible = canvas.query_viewport(&viewport);

// Render pipeline produces backend-agnostic draw commands
let pipeline = RenderPipeline::new();
let commands = pipeline.render(&canvas, &viewport);
```

## Running the web app

The example Dioxus app is a pure Rust web application — no JavaScript, no HTML templates.

```bash
cargo install dioxus-cli
cd examples/canvas-app
dx serve
```

Open the printed URL (often **http://127.0.0.1:8080**). The app compiles to WASM and draws
via [`RenderPipeline`](crates/canwas-renderer) with default **WebGPU** on web (see
[`BackendKind`](crates/canwas-dioxus)). The example is intentionally minimal — no toolbar —
to avoid extra Dioxus UI work while debugging pan/zoom.

More detail: [`examples/canvas-app/README.md`](examples/canvas-app/README.md). For WebGPU + pan
**without** `CanvasView`, see **`examples/wgpu-pan-minimal`**.

## Architecture

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full design document.

The core design principle is **command–event separation**:

```
User Input → Command → Canvas::apply() → State Change + Events
                              │
                              ▼
                        Undo Stack
```

- **Commands** are serializable, undoable mutations (`InsertNode`, `UpdateTransform`, `Batch`, etc.)
- **Events** are notifications emitted after application (`NodeInserted`, `NodeTransformChanged`, etc.)
- **The render pipeline** (`RenderPipeline`) culls, LODs, sorts, and emits `Vec<RenderCommand>` — this is canwas's own rendering system
- **Backends** (`impl RenderBackend`) translate commands into platform-native draw calls (Canvas 2D, WebGPU, terminal, etc.)

## Testing

```bash
cargo test --workspace          # run all tests
cargo test -p canwas-core       # core engine only (unit + integration + doc)
cargo insta test --review       # review snapshot changes (after edits)
INSTA_UPDATE=always cargo test -p canwas-core   # accept new snapshots
```

**Layers of tests:**

1. **Unit tests** (next to the code) — Every module has `#[cfg(test)] mod tests`: `id`, `color`, `style`, `transform`, `viewport`, `node`, `edge`, `spatial`, `events`, `error`, `canvas`. These check invariants, serde roundtrips, and error paths (e.g. `NodeNotFound`, `NothingToUndo`, `DanglingEdgeReference`).

2. **Snapshot tests** (data engine) — `insta` is used to lock exact outputs.
   All snapshots live in `canwas-core/tests/snapshots/`. Scenario tests apply a **sequence of commands**, collect the **event stream**, and snapshot both the **event list** and the **final canvas state**. IDs are fixed so snapshots are deterministic. Any change to command semantics or event ordering will fail until snapshots are reviewed or updated.

3. **Scenario tests** (`canwas-core/tests/engine_scenarios.rs`) — Cover flows such as: insert two nodes then remove one; undo/redo chain; batch then undo (atomic); edges and cascade on node remove; selection flow; mixed ops final state. They assert that the event sequence and final state match the snapshots.

4. **Doc tests** — All public API examples in doc comments are compiled and run.

TDD workflow: add a new scenario test (or unit test), run it to see it fail, implement or fix behavior, then run again (and run `INSTA_UPDATE=always` once if you added new snapshots).

## License

MIT OR Apache-2.0
