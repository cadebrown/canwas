# wgpu-pan-minimal

**Purpose:** isolate **browser WebGPU + pan/zoom** from the full `CanvasView` / Dioxus `Signal` stack.

## Why this exists

Dioxus **signals use interior mutability** (`RefCell`-style). Updating signals and reading them again **inside the same event handler** (or synchronously from nested callbacks) can panic on WASM with errors like **`RefCell already borrowed`** — see discussion in [Dioxus #4124](https://github.com/DioxusLabs/dioxus/issues/4124) and [Dioxus #1951](https://github.com/DioxusLabs/dioxus/issues/1951).

This demo **does not use `Signal` on the pointer/render hot path**:

- **Dioxus** only lays out a host `<div>` + `<canvas>` and starts async init once (`onmounted` → `spawn_local`).
- **Pointer events** are attached with **`web_sys`** + **`Closure`** on the host element (with **`setPointerCapture`**).
- **State** lives in **`Rc<RefCell<DemoState>>`** (plain Rust, no Dioxus runtime).
- **Drawing** runs from a **`requestAnimationFrame`** loop that calls `canwas-wgpu` + `RenderPipeline`.

If panning works here but not in `canvas-app`, the bug is likely in **`canwas-dioxus` integration** (signals, effect ordering, deferred paints), not in WebGPU itself.

## Run

```bash
cd examples/wgpu-pan-minimal
dx serve
```

Then open the printed URL (usually `http://127.0.0.1:8080`). **Drag** on the canvas to pan. The demo **seeds several colored shapes** off the origin (plus a small circle at `(0,0)`) so motion is obvious, not just the grid.

## Check (WASM)

```bash
cargo check -p wgpu-pan-minimal --target wasm32-unknown-unknown
```

On the host target, `main` is a stub so `cargo check -p wgpu-pan-minimal` still succeeds without WebGPU.
