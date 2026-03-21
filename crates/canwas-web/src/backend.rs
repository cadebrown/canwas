//! WebGPU render backend via `wgpu`.
//!
//! Implements [`RenderBackend`] to draw the canvas onto a browser `<canvas>`
//! element using the WebGPU API (through wgpu's WASM support).
//!
//! ## Current Implementation
//!
//! This is a **batch-rect** renderer: it collects filled and stroked rectangles,
//! ellipses, and lines from the render command buffer and draws them as instanced
//! quads in a single draw call per frame. Text and images are drawn as colored
//! rectangles (placeholders) until glyph/texture support is added.
//!
//! ## Architecture
//!
//! ```text
//! RenderCommand buffer
//!       │
//!       ▼
//! WgpuBackend::execute()
//!       │  translates to GPU vertices
//!       ▼
//! wgpu render pass  (single instanced draw)
//!       │
//!       ▼
//! WebGPU surface (presented)
//! ```

use canwas_core::color::Color;
use canwas_renderer::backend::RenderBackend;
use canwas_renderer::command::RenderCommand;
use glam::Vec2;
use std::fmt;
use wgpu::util::DeviceExt;

/// Error type for WebGPU backend operations.
#[derive(Debug)]
pub enum WgpuError {
    SurfaceError(wgpu::SurfaceError),
    DeviceLost(String),
}

impl fmt::Display for WgpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SurfaceError(e) => write!(f, "wgpu surface error: {e}"),
            Self::DeviceLost(msg) => write!(f, "wgpu device lost: {msg}"),
        }
    }
}

impl std::error::Error for WgpuError {}

/// Vertex layout for the GPU: position + color.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
}

impl Vertex {
    const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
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

/// Uniform buffer: viewport transform (world → clip space).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniforms {
    view_proj: [f32; 16],
}

/// WebGPU render backend.
pub struct WgpuBackend {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    vertices: Vec<Vertex>,
    clear_color: Color,
    viewport_center: Vec2,
    viewport_zoom: f32,
    screen_size: Vec2,
}

impl WgpuBackend {
    /// Create a new backend attached to a wgpu surface.
    ///
    /// Call this after obtaining a device and surface from wgpu initialization
    /// (see [`crate::runner`] for the full setup).
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: wgpu::Surface<'static>,
        surface_config: wgpu::SurfaceConfiguration,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("canwas shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SRC.into()),
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("view uniforms"),
            contents: bytemuck::cast_slice(&[ViewUniforms {
                view_proj: glam::Mat4::IDENTITY.to_cols_array(),
            }]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view bind group layout"),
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

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view bind group"),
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
            label: Some("canwas render pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Vertex::LAYOUT],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let screen_size = Vec2::new(surface_config.width as f32, surface_config.height as f32);

        Self {
            device,
            queue,
            surface,
            surface_config,
            pipeline,
            uniform_buffer,
            uniform_bind_group,
            vertices: Vec::with_capacity(4096),
            clear_color: Color::WHITE,
            viewport_center: Vec2::ZERO,
            viewport_zoom: 1.0,
            screen_size,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface_config.width = width.max(1);
        self.surface_config.height = height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
        self.screen_size = Vec2::new(width as f32, height as f32);
    }

    pub fn set_viewport(&mut self, center: Vec2, zoom: f32) {
        self.viewport_center = center;
        self.viewport_zoom = zoom;
    }

    fn world_to_clip(&self, world: Vec2) -> [f32; 2] {
        let screen = (world - self.viewport_center) * self.viewport_zoom;
        let ndc_x = screen.x / (self.screen_size.x / 2.0);
        let ndc_y = -screen.y / (self.screen_size.y / 2.0);
        [ndc_x, ndc_y]
    }

    fn push_quad(&mut self, min: Vec2, max: Vec2, color: Color) {
        let tl = self.world_to_clip(min);
        let tr = self.world_to_clip(Vec2::new(max.x, min.y));
        let bl = self.world_to_clip(Vec2::new(min.x, max.y));
        let br = self.world_to_clip(max);
        let c = [color.r, color.g, color.b, color.a];
        self.vertices.extend_from_slice(&[
            Vertex {
                position: tl,
                color: c,
            },
            Vertex {
                position: bl,
                color: c,
            },
            Vertex {
                position: tr,
                color: c,
            },
            Vertex {
                position: tr,
                color: c,
            },
            Vertex {
                position: bl,
                color: c,
            },
            Vertex {
                position: br,
                color: c,
            },
        ]);
    }

    fn push_line(&mut self, from: Vec2, to: Vec2, width: f32, color: Color) {
        let dir = (to - from).normalize_or_zero();
        let perp = Vec2::new(-dir.y, dir.x) * (width / 2.0);
        let a = from + perp;
        let b = from - perp;
        let c = to + perp;
        let d = to - perp;
        let col = [color.r, color.g, color.b, color.a];
        let pa = self.world_to_clip(a);
        let pb = self.world_to_clip(b);
        let pc = self.world_to_clip(c);
        let pd = self.world_to_clip(d);
        self.vertices.extend_from_slice(&[
            Vertex {
                position: pa,
                color: col,
            },
            Vertex {
                position: pb,
                color: col,
            },
            Vertex {
                position: pc,
                color: col,
            },
            Vertex {
                position: pc,
                color: col,
            },
            Vertex {
                position: pb,
                color: col,
            },
            Vertex {
                position: pd,
                color: col,
            },
        ]);
    }
}

impl RenderBackend for WgpuBackend {
    type Error = WgpuError;

    fn begin_frame(&mut self) -> Result<(), Self::Error> {
        self.vertices.clear();
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        for cmd in commands {
            match cmd {
                RenderCommand::Clear { color } => {
                    self.clear_color = *color;
                }
                RenderCommand::DrawRect { min, max, fill, .. } => {
                    if let Some(f) = fill {
                        self.push_quad(*min, *max, f.color);
                    }
                }
                RenderCommand::DrawEllipse {
                    center,
                    radius,
                    fill,
                    ..
                } => {
                    if let Some(f) = fill {
                        self.push_quad(*center - *radius, *center + *radius, f.color);
                    }
                }
                RenderCommand::DrawLine { from, to, stroke } => {
                    self.push_line(*from, *to, stroke.width, stroke.color);
                }
                RenderCommand::DrawDot {
                    center,
                    radius,
                    color,
                } => {
                    let half = Vec2::splat(*radius);
                    self.push_quad(*center - half, *center + half, *color);
                }
                RenderCommand::DrawText {
                    position,
                    color,
                    font_size,
                    ..
                } => {
                    let half = Vec2::new(*font_size * 2.0, *font_size * 0.6);
                    self.push_quad(*position - half, *position + half, *color);
                }
                RenderCommand::DrawImage { min, max, .. } => {
                    self.push_quad(*min, *max, Color::GRAY);
                }
                RenderCommand::DrawPath { points, fill, .. } if points.len() >= 3 => {
                    if let Some(f) = fill {
                        let anchor = points[0];
                        for pair in points[1..].windows(2) {
                            let a = self.world_to_clip(anchor);
                            let b = self.world_to_clip(pair[0]);
                            let c = self.world_to_clip(pair[1]);
                            let col = [f.color.r, f.color.g, f.color.b, f.color.a];
                            self.vertices.extend_from_slice(&[
                                Vertex {
                                    position: a,
                                    color: col,
                                },
                                Vertex {
                                    position: b,
                                    color: col,
                                },
                                Vertex {
                                    position: c,
                                    color: col,
                                },
                            ]);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        let output = self
            .surface
            .get_current_texture()
            .map_err(WgpuError::SurfaceError)?;
        let view = output.texture.create_view(&Default::default());

        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vertex buffer"),
                contents: bytemuck::cast_slice(&self.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let view_proj = glam::Mat4::IDENTITY;
        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::cast_slice(&[ViewUniforms {
                view_proj: view_proj.to_cols_array(),
            }]),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("canwas encoder"),
            });

        {
            let cc = &self.clear_color;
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
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.draw(0..self.vertices.len() as u32, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();

        Ok(())
    }

    fn name(&self) -> &str {
        "wgpu-webgpu"
    }
}

const SHADER_SRC: &str = r#"
struct ViewUniforms {
    view_proj: mat4x4<f32>,
};
@binding(0) @group(0) var<uniform> view: ViewUniforms;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = view.view_proj * vec4<f32>(in.position, 0.0, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
"#;
