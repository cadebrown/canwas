# Canvas runtime (`canwas-dioxus`)

## Goals

- **One paint entry:** all pixels go through [`paint_canvas_frame`](crate::runtime::paint_canvas_frame) (`canwas_dioxus::runtime` module).
- **Auditable lifecycle:** backend init and WASM WebGPU async work are centralized in [`CanvasRuntime`](crate::CanvasRuntime).
- **Dioxus stays thin:** [`CanvasView`](crate::CanvasView) mounts DOM and forwards input; it does not embed ad-hoc `wgpu` or rAF logic.

## WASM

| Piece | Responsibility |
|-------|------------------|
| `CanvasRuntime::start_wasm_render_loop` | Single `requestAnimationFrame` loop; peeks signals; optional dirty skip; calls `paint_canvas_frame`. |
| `CanvasRuntime::wasm_apply_backend_kind` | DOM cleanup, sync Canvas2D/DOM init, or `spawn_local` WebGPU init with **generation token**. |
| `wgpu_init_generation` | Bumped on every backend switch and on view `use_drop`. Async completion **must** compare token before writing `Signal<Option<WebBackend>>`. |

## Native (non-WASM)

| Piece | Responsibility |
|-------|------------------|
| `CanvasRuntime::run_native_paint_effect` | After `backend_kind` / model subscription, (re)init backend if needed, then `paint_canvas_frame`. |

## Tracing

Enable `RUST_LOG=canwas_runtime=trace` (or `canwas=trace`) to see rAF ticks and init bumps. Spans: `canwas.paint_frame`, `canwas.runtime.raf_tick`, `canwas.runtime.wgpu_init`.

## Frame stats

`FrameStats` is pushed to a Dioxus `Signal` **throttled on WASM** to avoid reactive churn at 60 Hz.
