//! The graphics chip: starting it, making pictures on it, and getting finished frames back.
use crate::media::Res;
use eframe::wgpu::*;
use std::sync::Arc;

pub const WORK: TextureFormat = TextureFormat::Rgba16Float;
pub const SCREEN: TextureFormat = TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Src {
    pub size: [f32; 2],
    pub sub: [f32; 2],
    pub k: [f32; 2],
    pub foot: [f32; 2],
    pub unit: f32,
    pub full: f32,
    pub rot: u32,
    pub hdr: u32,
    pub paired: u32,
    pub pad: [u32; 3],
}

/// What to ask of the graphics chip. Works with everything from about 2012 on.
pub fn device_descriptor(a: &Adapter) -> DeviceDescriptor<'static> {
    let l = a.limits();
    DeviceDescriptor {
        label: Some("Motion Picture Pro"),
        required_features: a.features() & Features::TEXTURE_FORMAT_16BIT_NORM,
        required_limits: Limits {
            max_texture_dimension_2d: l.max_texture_dimension_2d,
            max_buffer_size: l.max_buffer_size,
            max_storage_buffer_binding_size: l.max_storage_buffer_binding_size,
            ..Limits::downlevel_defaults().using_resolution(l)
        },
        memory_hints: MemoryHints::MemoryUsage,
        ..Default::default()
    }
}
/// Lower is better. DirectX 12 comes first on Windows: its drivers are the best tested ones, above all on integrated chips.
pub fn rank(a: &AdapterInfo) -> u32 {
    let b = match a.backend {
        Backend::Dx12 => 0,
        Backend::Vulkan | Backend::Metal => 1,
        _ => 2,
    };
    let d = match a.device_type {
        DeviceType::DiscreteGpu => 0,
        DeviceType::IntegratedGpu => 1,
        DeviceType::VirtualGpu | DeviceType::Other => 2,
        DeviceType::Cpu => 3,
    };
    d * 10 + b
}

#[derive(Clone)]
pub struct Gpu {
    pub device: Device,
    pub queue: Queue,
    pub info: AdapterInfo,
    pub p: Arc<Pipes>,
}
pub struct Pipes {
    pub source: [RenderPipeline; 2],
    pub plain: RenderPipeline,
    pub linear: Sampler,
}
impl Gpu {
    /// Sends work to the graphics chip. Never do this without the gate: a window may be changing its size.
    pub fn submit(&self, c: CommandBuffer) {
        let _gate = eframe::egui_wgpu::GATE.read().unwrap_or_else(|e| e.into_inner());
        self.queue.submit([c]);
    }
    pub fn new(device: Device, queue: Queue, info: AdapterInfo) -> Self {
        let m = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("shaders"),
            source: ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("shaders.wgsl")).into()),
        });
        let draw = |entry: &str, format| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: VertexState { module: &m, entry_point: Some("full"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(FragmentState {
                    module: &m,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let p = Pipes {
            source: [draw("source", SCREEN), draw("source", WORK)],
            plain: draw("plain", WORK),
            linear: device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }),
        };
        Self { device, queue, info, p: Arc::new(p) }
    }
    /// Without a window, for tests and measurements.
    pub fn headless() -> Res<Self> {
        let i = Instance::new(InstanceDescriptor::new_without_display_handle());
        let mut l = pollster::block_on(i.enumerate_adapters(Backends::all()));
        l.sort_by_key(|a| rank(&a.get_info()));
        let mut why = "No graphics driver was found".to_string();
        for a in l {
            match pollster::block_on(a.request_device(&device_descriptor(&a))) {
                Ok((d, q)) => return Ok(Self::new(d, q, a.get_info())),
                Err(e) => why = e.to_string(),
            }
        }
        Err(why)
    }
    pub fn target(&self, w: u32, h: u32, format: TextureFormat) -> Texture {
        self.device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }
    /// A picture that comes from normal memory.
    pub fn loaded(&self, w: u32, h: u32, format: TextureFormat, data: &[u8], row: u32) -> Texture {
        let t = self.device.create_texture(&TextureDescriptor {
            label: Some("plug-in"),
            size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let l = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        self.queue.write_texture(t.as_image_copy(), data, l, t.size());
        t
    }
    pub fn uniform<T: bytemuck::Pod>(&self, v: &T) -> Buffer {
        let b = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: size_of::<T>() as u64,
            usage: BufferUsages::UNIFORM,
            mapped_at_creation: true,
        });
        b.get_mapped_range_mut(..).unwrap().copy_from_slice(bytemuck::bytes_of(v));
        b.unmap();
        b
    }
    /// Reads a screen-format texture back. For tests.
    pub fn read(&self, t: &Texture) -> Vec<u8> {
        let (w, h) = (t.width(), t.height());
        let row = (w * 4).next_multiple_of(256);
        let b = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            t.as_image_copy(),
            TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            t.size(),
        );
        self.submit(e.finish());
        b.map_async(MapMode::Read, .., |_| ());
        self.device.poll(PollType::wait_indefinitely()).unwrap();
        let m = b.get_mapped_range(..).unwrap();
        (0..h).flat_map(|y| m[(y * row) as usize..][..(w * 4) as usize].to_vec()).collect()
    }
}
