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
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Pk {
    bg: [f32; 4],
    w: u32,
    h: u32,
    stride: u32,
    sx: u32,
    sy: u32,
    kind: u32,
    bits: u32,
    alpha: u32,
    seed: u32,
    map: u32,
    pad: [u32; 2],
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
    pack: ComputePipeline,
    pub linear: Sampler,
}
impl Gpu {
    pub fn new(device: Device, queue: Queue, info: AdapterInfo) -> Self {
        let m = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("shaders"),
            source: ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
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
            pack: device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("pack"),
                layout: None,
                module: &m,
                entry_point: Some("pack"),
                compilation_options: Default::default(),
                cache: None,
            }),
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
        self.queue.submit([e.finish()]);
        b.map_async(MapMode::Read, .., |_| ());
        self.device.poll(PollType::wait_indefinitely()).unwrap();
        let m = b.get_mapped_range(..).unwrap();
        (0..h).flat_map(|y| m[(y * row) as usize..][..(w * 4) as usize].to_vec()).collect()
    }
}

/// How the encoder wants its pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub w: u32,
    pub h: u32,
    pub sub: [u32; 2],
    pub kind: Planes,
    /// 8, 10, 11 (10 bits at the upper end of 16) or 16.
    pub bits: u32,
    pub alpha: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Planes {
    Separate,
    Paired,
    Rgba,
}
impl Shape {
    /// Samples per row. The graphics chip writes four bytes at a time.
    pub fn stride(&self) -> u32 {
        if self.kind == Planes::Rgba { self.w * 4 } else { self.w.next_multiple_of(64) }
    }
    pub fn sample(&self) -> usize {
        if self.bits > 8 { 2 } else { 1 }
    }
    pub fn bytes(&self) -> u64 {
        let y = self.stride() as u64 * self.h as u64;
        let c = if self.kind == Planes::Rgba { 0 } else { 2 * y / (self.sub[0] * self.sub[1]) as u64 };
        (y + c + if self.alpha && self.kind != Planes::Rgba { y } else { 0 }) * self.sample() as u64
    }
    /// Rows, bytes used per row, and bytes from row to row of each plane.
    pub fn planes(&self) -> Vec<(usize, usize, usize)> {
        let b = self.sample();
        let (w, h, row) = (self.w as usize, self.h as usize, self.stride() as usize);
        let (x, y) = (self.sub[0] as usize, self.sub[1] as usize);
        let mut l = match self.kind {
            Planes::Rgba => return vec![(h, w * 4 * b, row * b)],
            Planes::Paired => vec![(h, w * b, row * b), (h / y, w / x * 2 * b, row * b)],
            Planes::Separate => vec![(h, w * b, row * b), (h / y, w / x * b, row / x * b), (h / y, w / x * b, row / x * b)],
        };
        if self.alpha {
            l.push(l[0]);
        }
        l
    }
}
/// What happens to colors on the way to the file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tone {
    pub bg: [f32; 3],
    /// 0 as they are, 1 HLG to standard, 2 HLG, 3 HLG to PQ.
    pub map: u32,
}
/// Turns finished frames into bytes for the encoder. Three are under way at a time, so nobody waits.
pub struct Packer {
    gpu: Gpu,
    pub shape: Shape,
    store: Buffer,
    n: u32,
}
pub struct Packed {
    pub buf: Buffer,
    ready: crossbeam_channel::Receiver<bool>,
    gpu: Gpu,
}
impl Packer {
    pub fn new(gpu: Gpu, shape: Shape) -> Self {
        let store = gpu.device.create_buffer(&BufferDescriptor {
            label: Some("pack"),
            size: shape.bytes(),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Self { gpu, shape, store, n: 0 }
    }
    pub fn buffer(&self) -> Buffer {
        self.gpu.device.create_buffer(&BufferDescriptor {
            label: Some("readback"),
            size: self.shape.bytes(),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    pub fn pack(&mut self, frame: &Texture, tone: Tone, buf: Buffer) -> Packed {
        let (g, s) = (&self.gpu, self.shape);
        let u = g.uniform(&Pk {
            bg: [tone.bg[0], tone.bg[1], tone.bg[2], 1.0],
            w: s.w,
            h: s.h,
            stride: s.stride(),
            sx: s.sub[0],
            sy: s.sub[1],
            kind: s.kind as u32,
            bits: s.bits,
            alpha: s.alpha as u32,
            seed: self.n % 64,
            map: tone.map,
            pad: [0; 2],
        });
        self.n += 1;
        let view = frame.create_view(&Default::default());
        let r = [
            u.as_entire_binding(),
            BindingResource::Sampler(&g.p.linear),
            BindingResource::TextureView(&view),
            self.store.as_entire_binding(),
        ];
        let bg = g.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &g.p.pack.get_bind_group_layout(0),
            entries: &std::array::from_fn::<_, 4, _>(|i| BindGroupEntry { binding: i as u32, resource: r[i].clone() }),
        });
        let mut e = g.device.create_command_encoder(&Default::default());
        {
            let mut c = e.begin_compute_pass(&Default::default());
            c.set_pipeline(&g.p.pack);
            c.set_bind_group(0, &bg, &[]);
            let words = s.stride() * s.sample() as u32 / 4;
            let rows = (s.bytes() / 4).div_ceil(words as u64) as u32;
            c.dispatch_workgroups(words.div_ceil(8), rows.div_ceil(8), 1);
        }
        e.copy_buffer_to_buffer(&self.store, 0, &buf, 0, s.bytes());
        g.queue.submit([e.finish()]);
        let (tx, ready) = crossbeam_channel::bounded(1);
        buf.map_async(MapMode::Read, .., move |r| _ = tx.send(r.is_ok()));
        Packed { buf, ready, gpu: g.clone() }
    }
}
impl Packed {
    /// Waits for the graphics chip, then lends the bytes.
    pub fn with<T>(self, f: impl FnOnce(&[u8]) -> T) -> Res<(T, Buffer)> {
        loop {
            match self.ready.try_recv() {
                Ok(true) => break,
                Ok(false) => return Err("The graphics driver stopped during the export".into()),
                Err(crossbeam_channel::TryRecvError::Disconnected) => return Err("The graphics driver stopped".into()),
                Err(_) => {
                    if self.gpu.device.poll(PollType::Poll).is_err() {
                        return Err("The graphics driver stopped".into());
                    }
                    if let Ok(ok) = self.ready.recv_timeout(std::time::Duration::from_micros(300)) {
                        if ok { break } else { return Err("The graphics driver stopped during the export".into()) }
                    }
                }
            }
        }
        let r = {
            let m = self.buf.get_mapped_range(..).map_err(|e| e.to_string())?;
            f(&m)
        };
        self.buf.unmap();
        Ok((r, self.buf))
    }
}
