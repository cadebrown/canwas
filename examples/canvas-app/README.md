# canvas-app — minimal debug shell

Stripped-down **`CanvasView`** harness: fullscreen canvas, six colored shapes (no edges, no toolbar).

Use this to judge **pan/zoom smoothness** without extra Dioxus UI re-rendering every frame.

## Run

```bash
cargo install dioxus-cli   # once
cd examples/canvas-app
dx serve
```

## Full demo

The richer toolbar / stress test / perf HUD / backend switcher lived in earlier revisions; restore from git history if you need it again.

## Compare

- **`examples/wgpu-pan-minimal`** — Dioxus mounts DOM only; `requestAnimationFrame` + `web_sys` pointers (no `CanvasView`).
- **`canvas-app` (this)** — real **`CanvasView`** + same style of simple scene.

## Check (WASM)

```bash
cargo check -p canvas-app --target wasm32-unknown-unknown
```

Engine regression coverage (no browser):

```bash
cargo test -p canwas-core --lib
```

## Automated UI / drag (optional)

`CanvasView` exposes a stable hook for tools:

- **`[data-testid="canwas-interaction"]`** — full-size pointer layer (pan / zoom / node drag).

**Playwright** (install `playwright` / `@playwright/test` yourself) sketch:

```ts
await page.goto('http://127.0.0.1:8080');
const surface = page.getByTestId('canwas-interaction');
await surface.hover({ position: { x: 400, y: 300 } });
await page.mouse.down();
await page.mouse.move(500, 320);
await page.mouse.up();
// Screenshot: await page.screenshot({ path: 'after-pan.png' });
```

**Cursor Browser MCP** can navigate and screenshot; accessibility snapshots often show few “interactive” nodes because the scene is canvas/WebGPU — prefer **testid + mouse** APIs for drag, not snapshot refs.

## Debugging “glitchy” pan/zoom

1. **Compare harnesses** — If [`wgpu-pan-minimal`](../wgpu-pan-minimal/) is smooth but this app is not, the issue is in **Dioxus / `CanvasView` integration** (signals, frame loop), not raw WebGPU.
2. **Chrome Performance** — Record while panning; look for long tasks, forced layout (`getBoundingClientRect`), and GPU work per frame.
3. **Implementation knobs** (see `canwas-dioxus` / `canwas-wgpu`):
   - WASM rAF skips a full draw when **nothing changed** (fingerprint: `Canvas::content_epoch`, viewport, selection, layout, DPR).
   - WebGPU prefers **`PresentMode::Fifo`** (vsync) before Mailbox to reduce compositor tearing.
   - `FrameStats` updates are **throttled** on WASM so Dioxus isn’t pinged every frame.
