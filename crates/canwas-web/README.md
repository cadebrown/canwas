# canwas-web

**Not a workspace member.** This crate holds an older browser runner and a partial
`wgpu` backend sketch. The supported web path is **`canwas-dioxus`** with
**`canwas-wgpu`** for GPU rendering (`RenderBackend` + `Viewport::begin_frame`).

If you revive this crate, align it with `canwas-renderer`’s current
`RenderPipeline::render` / `begin_frame(&Viewport)` contract and delegate GPU work
to `canwas-wgpu` rather than duplicating camera math.
