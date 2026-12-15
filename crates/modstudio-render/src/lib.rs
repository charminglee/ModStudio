//! wgpu 离屏 2D 渲染管线（用于 Spine 2D 蒙皮网格与线框预览，输出 BGRA8 帧缓冲）。

use anyhow::{Context, Result, anyhow};
use bytemuck::{Pod, Zeroable};

const SHADER_SOURCE: &str = r#"
struct VertexInput {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = vec4<f32>(input.pos, 0.0, 1.0);
    out.color = input.color;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SpineVertex {
    pub pos: [f32; 2],
    pub color: [f32; 4],
}

/// 离屏 2D 渲染结果（BGRA8 格式可直接交由 GPUI `RenderImage` 显示）。
#[derive(Debug, Clone)]
pub struct OffscreenBgraFrame {
    pub width: u32,
    pub height: u32,
    pub bgra_pixels: Vec<u8>,
}

/// 基于 wgpu 的轻量离屏 2D 渲染器。
pub struct SpineOffscreenRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    adapter_name: String,
    target: Option<RenderTarget>,
    vertices: Option<wgpu::Buffer>,
}

struct RenderTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
}

impl SpineOffscreenRenderer {
    /// 初始化离屏 wgpu 设备与 2D 渲染管线（优先硬解适配器，无硬件 GPU 时自动回退软件适配器）。
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster_block(async {
            let preferred = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                    ..Default::default()
                })
                .await;
            match preferred {
                Ok(adapter) => Ok(adapter),
                Err(_) => {
                    instance
                        .request_adapter(&wgpu::RequestAdapterOptions {
                            power_preference: wgpu::PowerPreference::LowPower,
                            compatible_surface: None,
                            force_fallback_adapter: true,
                            ..Default::default()
                        })
                        .await
                }
            }
        })
        .map_err(|error| anyhow!("无法获取可用的 wgpu 图形适配器：{error}"))?;

        let adapter_name = adapter.get_info().name;
        let (device, queue) = pollster_block(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("modstudio-spine-2d"),
            ..Default::default()
        }))
        .context("创建 wgpu 逻辑设备失败")?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("spine-2d-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SOURCE.into()),
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("spine-2d-layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("spine-2d-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<SpineVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            pipeline,
            adapter_name,
            target: None,
            vertices: None,
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// 将给定 2D 三角形顶点列表离屏渲染并回读为紧密排列的 BGRA8 像素数组。
    pub fn render_triangles(
        &mut self,
        width: u32,
        height: u32,
        vertices: &[SpineVertex],
    ) -> Result<OffscreenBgraFrame> {
        let width = width.max(1);
        let height = height.max(1);

        let unpadded_bytes_per_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.texture.width() != width || t.texture.height() != height)
        {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("spine-offscreen-target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

            let readback_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("spine-readback"),
                size: u64::from(padded_bytes_per_row) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            self.target = Some(RenderTarget {
                texture,
                view,
                readback: readback_buffer,
            });
        }
        let RenderTarget {
            texture,
            view,
            readback: readback_buffer,
        } = self.target.as_ref().unwrap();
        let vertex_bytes = bytemuck::cast_slice(vertices);
        if self
            .vertices
            .as_ref()
            .is_none_or(|b| b.size() < vertex_bytes.len() as u64)
        {
            let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("spine-vertices"),
                size: vertex_bytes.len().max(std::mem::size_of::<SpineVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vertices = Some(vertex_buffer);
        }
        let vertex_buffer = self.vertices.as_ref().unwrap();
        if !vertex_bytes.is_empty() {
            self.queue.write_buffer(vertex_buffer, 0, vertex_bytes);
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("spine-2d-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("spine-2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.125,
                            g: 0.125,
                            b: 0.118,
                            a: 1.0,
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
            if !vertices.is_empty() {
                pass.set_pipeline(&self.pipeline);
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                pass.draw(0..vertices.len() as u32, 0..1);
            }
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: readback_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));

        let slice = readback_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("等待 wgpu 设备失败")?;
        rx.recv()
            .context("等待 wgpu 回读信号失败")?
            .context("映射 wgpu 回读缓冲区失败")?;

        let mapped = slice.get_mapped_range().context("读取 wgpu 映射内存失败")?;
        let mut pixels = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
        for row in 0..height {
            let start = (row * padded_bytes_per_row) as usize;
            let end = start + unpadded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        readback_buffer.unmap();

        Ok(OffscreenBgraFrame {
            width,
            height,
            bgra_pixels: pixels,
        })
    }
}

/// 极简同步执行单步 Future，避免强依赖外层异步运行时。
fn pollster_block<F: std::future::Future>(future: F) -> F::Output {
    use std::pin::pin;
    use std::task::{Context, Poll, Wake, Waker};

    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(std::sync::Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut pinned = pin!(future);
    loop {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_vermilion_triangle_to_bgra_frame() {
        let mut renderer = SpineOffscreenRenderer::new().expect("wgpu 离屏初始化失败");
        let vertices = [
            SpineVertex {
                pos: [0.0, 0.7],
                color: [0.808, 0.243, 0.208, 1.0],
            },
            SpineVertex {
                pos: [-0.7, -0.7],
                color: [0.808, 0.243, 0.208, 1.0],
            },
            SpineVertex {
                pos: [0.7, -0.7],
                color: [0.808, 0.243, 0.208, 1.0],
            },
        ];
        let started = std::time::Instant::now();
        let frame = renderer
            .render_triangles(320, 180, &vertices)
            .expect("离屏渲染失败");
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(frame.bgra_pixels.len(), 320 * 180 * 4);

        let texture = renderer.target.as_ref().unwrap().texture.clone();
        let again = renderer
            .render_triangles(320, 180, &vertices.repeat(3))
            .unwrap();
        assert_eq!(frame.bgra_pixels, again.bgra_pixels);
        assert_eq!(texture, renderer.target.as_ref().unwrap().texture);
        let resized = renderer.render_triangles(17, 25, &[]).unwrap();
        assert_eq!(resized.bgra_pixels.len(), 17 * 25 * 4);
        assert_ne!(texture, renderer.target.as_ref().unwrap().texture);
        // 检查画布中心像素确为朱红色（BGRA 布局：R > B）。
        let center_offset = ((90 * 320) + 160) * 4;
        let b = frame.bgra_pixels[center_offset];
        let g = frame.bgra_pixels[center_offset + 1];
        let r = frame.bgra_pixels[center_offset + 2];
        assert!(r > 180 && r > b && g < 100, "中心像素 BGRA=({b},{g},{r})");
        println!(
            "wgpu 2D 离屏渲染验证通过（适配器：{}，单帧耗时：{:.2}ms）",
            renderer.adapter_name(),
            elapsed_ms
        );
    }
}
