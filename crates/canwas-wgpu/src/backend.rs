//! WebGPU surface backend: world-space tessellation + clip transform uniform (matches WebGL path).

use std::fmt;

use bytemuck::{Pod, Zeroable};
use canwas_core::viewport::Viewport;
use canwas_renderer::command::RenderCommand;
use canwas_renderer::RenderBackend;
use glam::Vec2;
use wasm_bindgen::JsCast;
use wgpu::util::DeviceExt;

use crate::tessellate::Tessellator;

/// Column vectors of `Viewport::world_to_clip_column_major3`, packed as `vec4` rows for WGSL alignment.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniformGpu {
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
}

fn view_uniform_from_viewport(vp: &Viewport) -> ViewUniformGpu {
    let m = vp.world_to_clip_column_major3();
    ViewUniformGpu {
        c0: [m[0], m[1], m[2], 0.0],
        c1: [m[3], m[4], m[5], 0.0],
        c2: [m[6], m[7], m[8], 0.0],
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 2],
    color: [f32; 4],
}

impl GpuVertex {
    const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 8,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
        ],
    };
}

/// WebGPU canvas backend (WASM): `RenderPipeline` → tessellation → one surface pass per frame.
pub struct WgpuCanvasBackend {
    canvas: web_sys::HtmlCanvasElement,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    css_width: f64,
    css_height: f64,
    tess: Tessellator,
    /// Grows as needed; avoids per-frame `create_buffer` allocation on the browser path.
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_capacity: u64,
}

#[derive(Debug)]
pub enum WgpuError {
    Surface(wgpu::SurfaceError),
    Adapter,
    RequestDevice(String),
    Init(String),
}

impl fmt::Display for WgpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Surface(e) => write!(f, "wgpu surface: {e}"),
            Self::Adapter => write!(f, "no suitable wgpu adapter"),
            Self::RequestDevice(s) => write!(f, "wgpu device: {s}"),
            Self::Init(s) => write!(f, "wgpu init: {s}"),
        }
    }
}

impl std::error::Error for WgpuError {}

const SHADER_WGSL: &str = r#"
struct ViewUniform {
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
};
@group(0) @binding(0) var<uniform> view_u: ViewUniform;

struct VertexInput {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let m = mat3x3<f32>(view_u.c0.xyz, view_u.c1.xyz, view_u.c2.xyz);
    let p = m * vec3<f32>(in.pos, 1.0);
    var out: VertexOutput;
    out.clip_position = vec4<f32>(p.xy, 0.0, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

impl WgpuCanvasBackend {
    /// Async init from a `<canvas>` (browser WebGPU). `css_width` / `css_height` are layout (CSS) pixels.
    pub async fn new_async(
        canvas: web_sys::HtmlCanvasElement,
        css_width: f32,
        css_height: f32,
    ) -> Result<Self, WgpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|e| WgpuError::Init(format!("create_surface: {e}")))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .map_err(|_| WgpuError::Adapter)?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        // Prefer Fifo (vsync) in the browser — Mailbox can tear / feel "glitchy" with the
        // compositor on some setups; fall back to Mailbox only if Fifo is unavailable.
        let present_mode = if caps
            .present_modes
            .iter()
            .any(|m| *m == wgpu::PresentMode::Fifo)
        {
            wgpu::PresentMode::Fifo
        } else if caps
            .present_modes
            .iter()
            .any(|m| *m == wgpu::PresentMode::Mailbox)
        {
            wgpu::PresentMode::Mailbox
        } else {
            caps.present_modes[0]
        };

        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0);
        let pw = ((css_width as f64 * dpr).round() as u32).max(1);
        let ph = ((css_height as f64 * dpr).round() as u32).max(1);
        canvas.set_width(pw);
        canvas.set_height(ph);

        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let mut desc = wgpu::DeviceDescriptor::default();
        desc.label = Some("canwas-wgpu");
        desc.required_limits = limits;

        let (device, queue) = adapter
            .request_device(&desc)
            .await
            .map_err(|e| WgpuError::RequestDevice(e.to_string()))?;

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: pw,
            height: ph,
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &surface_config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("canwas-wgpu shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("canwas view uniform"),
            contents: bytemuck::bytes_of(&view_uniform_from_viewport(&Viewport::new(
                Vec2::ZERO,
                1.0,
                Vec2::new(css_width.max(1.0), css_height.max(1.0)),
            ))),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("canwas view bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("canwas view bg"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("canwas pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("canwas pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[GpuVertex::LAYOUT],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            canvas,
            device,
            queue,
            surface,
            surface_config,
            pipeline,
            uniform_buffer,
            bind_group,
            css_width: css_width as f64,
            css_height: css_height as f64,
            tess: Tessellator::new(),
            vertex_buffer: None,
            vertex_capacity: 0,
        })
    }

    /// CSS layout size of the surface element (`getBoundingClientRect`), in **logical px**.
    ///
    /// Use this to align [`Viewport::screen_size`] with the bitmap the browser scales — avoids
    /// stretch when layout and `Viewport` drift apart.
    pub fn layout_css_pixels(&self) -> (f32, f32) {
        let r = self
            .canvas
            .unchecked_ref::<web_sys::Element>()
            .get_bounding_client_rect();
        (r.width() as f32, r.height() as f32)
    }

    /// Update CSS layout size hint (logical px). Prefer matching [`Self::layout_css_pixels`].
    /// Physical backing store + surface size are applied in `begin_frame` from DPR.
    pub fn resize(&mut self, css_width: f64, css_height: f64) {
        self.css_width = css_width;
        self.css_height = css_height;
    }

    fn sync_surface_and_canvas(&mut self) {
        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0);
        let pw = ((self.css_width * dpr).round() as u32).max(1);
        let ph = ((self.css_height * dpr).round() as u32).max(1);

        if self.canvas.width() != pw || self.canvas.height() != ph {
            self.canvas.set_width(pw);
            self.canvas.set_height(ph);
        }

        if self.surface_config.width != pw || self.surface_config.height != ph {
            self.surface_config.width = pw;
            self.surface_config.height = ph;
            self.surface.configure(&self.device, &self.surface_config);
        }
    }
}

impl RenderBackend for WgpuCanvasBackend {
    type Error = WgpuError;

    fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), Self::Error> {
        // Keep CPU hint aligned with real layout (handles late layout / DPR changes).
        let (lw, lh) = self.layout_css_pixels();
        if lw > 0.0 && lh > 0.0 {
            self.css_width = lw as f64;
            self.css_height = lh as f64;
        }
        self.sync_surface_and_canvas();
        let u = view_uniform_from_viewport(viewport);
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&u));
        self.tess.clear_for_frame();
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        for cmd in commands {
            self.tess.apply_command(cmd);
        }
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        let output = loop {
            match self.surface.get_current_texture() {
                Ok(t) => break t,
                Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                    self.surface.configure(&self.device, &self.surface_config);
                }
                Err(e) => return Err(WgpuError::Surface(e)),
            }
        };

        let view = output.texture.create_view(&Default::default());
        let n_verts = self.tess.vertices.len() / 6;
        let raw: &[u8] = bytemuck::cast_slice(&self.tess.vertices);
        let byte_len = raw.len() as u64;

        if byte_len > self.vertex_capacity {
            self.vertex_capacity = byte_len.next_power_of_two().max(1024);
            self.vertex_buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("canwas frame vb"),
                size: self.vertex_capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if byte_len > 0 {
            if let Some(ref buf) = self.vertex_buffer {
                self.queue.write_buffer(buf, 0, raw);
            }
        }

        let cc = &self.tess.clear_color;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("canwas frame"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("canwas pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: cc.r as f64,
                            g: cc.g as f64,
                            b: cc.b as f64,
                            a: cc.a as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            if n_verts > 0 {
                if let Some(ref buf) = self.vertex_buffer {
                    pass.set_vertex_buffer(0, buf.slice(0..byte_len));
                    pass.draw(0..n_verts as u32, 0..1);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        // WASM: progress queued work so the frame shows up promptly with the rest of the page.
        let _ = self.device.poll(wgpu::PollType::Poll);
        Ok(())
    }

    fn name(&self) -> &str {
        "wgpu"
    }
}

/// Async init from a `<canvas>` (browser WebGPU).
pub async fn init_from_canvas(
    canvas: web_sys::HtmlCanvasElement,
    css_width: f32,
    css_height: f32,
) -> Result<WgpuCanvasBackend, WgpuError> {
    WgpuCanvasBackend::new_async(canvas, css_width, css_height).await
}
