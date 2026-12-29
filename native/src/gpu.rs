//! Drawing. Preview and export both use `Renderer`, so they show the same picture.
use crate::media::{Color, Frame, Layout, Res};
use eframe::wgpu::{self, *};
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
struct Fx {
    dir: [f32; 2],
    sigma: f32,
    pad: f32,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Pk {
    w: u32,
    h: u32,
    stride: u32,
    planar: u32,
    wide: u32,
    seed: u32,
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
    blur: RenderPipeline,
    copy: [RenderPipeline; 2],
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
            blur: draw("blur", WORK),
            copy: [draw("copy", SCREEN), draw("copy", WORK)],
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

pub struct Picture<'a> {
    pub frame: &'a Arc<Frame>,
    pub rotation: u32,
    pub color: Color,
    pub blur: f32,
}
struct Planes {
    key: (i32, u32, u32),
    layout: Layout,
    tex: Vec<Texture>,
    views: Vec<TextureView>,
    holds: *const Frame,
}
/// Draws frames. Each thread that draws has its own, because it keeps textures to use again.
pub struct Renderer {
    pub gpu: Gpu,
    planes: Option<Planes>,
    temp: Vec<Texture>,
    keep: Option<Arc<Frame>>,
}
unsafe impl Send for Renderer {}

impl Renderer {
    pub fn new(gpu: Gpu) -> Self {
        Self { gpu, planes: None, temp: vec![], keep: None }
    }
    fn upload(&mut self, f: &Arc<Frame>) -> Res<()> {
        let g = f.get();
        let key = (g.format, f.width(), f.height());
        if self.planes.as_ref().is_some_and(|p| p.holds == Arc::as_ptr(f) && p.key == key) {
            return Ok(());
        }
        let layout = Layout::of(g.format as _).ok_or("This kind of picture is not supported")?;
        let (cw, ch) = (key.1.div_ceil(layout.sub[0]), key.2.div_ceil(layout.sub[1]));
        let sizes: &[(u32, u32)] = if layout.paired { &[(key.1, key.2), (cw, ch)] } else { &[(key.1, key.2), (cw, ch), (cw, ch)] };
        if self.planes.as_ref().is_none_or(|p| p.key != key) {
            let deep = self.gpu.device.features().contains(Features::TEXTURE_FORMAT_16BIT_NORM);
            if layout.wide && !deep {
                return Err("This graphics chip cannot show 10-bit video".into());
            }
            let tex: Vec<_> = sizes
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    self.gpu.device.create_texture(&TextureDescriptor {
                        label: Some("plane"),
                        size: Extent3d { width: s.0, height: s.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format: match (layout.wide, layout.paired && i == 1) {
                            (false, false) => TextureFormat::R8Unorm,
                            (false, true) => TextureFormat::Rg8Unorm,
                            (true, false) => TextureFormat::R16Unorm,
                            (true, true) => TextureFormat::Rg16Unorm,
                        },
                        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                        view_formats: &[],
                    })
                })
                .collect();
            let views = tex.iter().map(|t| t.create_view(&Default::default())).collect();
            self.planes = Some(Planes { key, layout, tex, views, holds: std::ptr::null() });
        }
        let p = self.planes.as_mut().unwrap();
        for (i, (t, s)) in p.tex.iter().zip(sizes).enumerate() {
            let (data, row) = f.plane(i, s.1).ok_or("The picture is incomplete")?;
            self.gpu.queue.write_texture(
                t.as_image_copy(),
                data,
                TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
                t.size(),
            );
        }
        p.holds = Arc::as_ptr(f);
        self.keep = Some(f.clone()); // the pointer above stays valid as long as this does
        Ok(())
    }
    fn temp(&mut self, i: usize, w: u32, h: u32) -> TextureView {
        while self.temp.len() <= i {
            self.temp.push(self.gpu.target(1, 1, WORK));
        }
        if (self.temp[i].width(), self.temp[i].height()) != (w, h) {
            self.temp[i] = self.gpu.target(w, h, WORK);
        }
        self.temp[i].create_view(&Default::default())
    }
    /// Draws one frame of the project. `size` is the size of the project; the picture is scaled to the target.
    pub fn draw(&mut self, pic: Option<&Picture>, size: (u32, u32), to: &Texture) -> Res<()> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let out = to.create_view(&Default::default());
        let (tw, th) = (to.width(), to.height());
        let deep = (to.format() == WORK) as usize;
        let Some(pic) = pic else {
            pass(&mut enc, &out, None);
            self.gpu.queue.submit([enc.finish()]);
            return Ok(());
        };
        self.upload(pic.frame)?;
        // The picture keeps its shape and is centered, with black around it.
        let (fw, fh) = (pic.frame.width() as f32, pic.frame.height() as f32);
        let turned = pic.rotation % 180 == 90;
        let (dw, dh) = if turned { (fh, fw) } else { (fw, fh) };
        let k = (size.0 as f32 / dw).min(size.1 as f32 / dh);
        let zoom = (tw as f32 / size.0 as f32, th as f32 / size.1 as f32);
        let (mut bw, mut bh) = (dw * k * zoom.0, dh * k * zoom.1);
        // Less than half a pixel off is a rounding difference, not a bar.
        if (bw - tw as f32).abs() < 1.0 {
            bw = tw as f32;
        }
        if (bh - th as f32).abs() < 1.0 {
            bh = th as f32;
        }
        let area = [(tw as f32 - bw) / 2.0, (th as f32 - bh) / 2.0, bw, bh];
        let sigma = pic.blur * 0.5 * zoom.1;
        let down = if sigma > 48.0 {
            8.0
        } else if sigma > 24.0 {
            4.0
        } else if sigma > 10.0 {
            2.0
        } else {
            1.0
        };
        let (rw, rh) = ((bw / down).ceil().max(1.0), (bh / down).ceil().max(1.0));
        let blurred = pic.blur > 0.0;
        let tmp = blurred.then(|| [self.temp(0, rw as u32, rh as u32), self.temp(1, rw as u32, rh as u32)]);
        let g = &self.gpu;
        let p = self.planes.as_ref().unwrap();
        let l = p.layout;
        let foot = if turned { [fw / rh, fh / rw] } else { [fw / rw, fh / rh] };
        let src = g.uniform(&Src {
            size: [fw, fh],
            sub: [l.sub[0] as f32, l.sub[1] as f32],
            k: pic.color.k,
            foot,
            unit: if l.wide { 65535.0 / 256.0 * l.scale as f32 } else { 255.0 },
            full: if !pic.color.full_range {
                0.0
            } else if l.wide {
                255.75
            } else {
                255.0
            },
            rot: pic.rotation,
            hdr: pic.color.hdr,
            paired: l.paired as u32,
            pad: [0; 3],
        });
        let bind = |pipe: &RenderPipeline, list: &[BindingResource]| {
            g.device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipe.get_bind_group_layout(0),
                entries: &list
                    .iter()
                    .enumerate()
                    .map(|(i, r)| BindGroupEntry { binding: i as u32, resource: r.clone() })
                    .collect::<Vec<_>>(),
            })
        };
        let pipe = &g.p.source[if blurred { 1 } else { deep }];
        let last = p.views.last().unwrap();
        let bg = bind(
            pipe,
            &[
                src.as_entire_binding(),
                BindingResource::Sampler(&g.p.linear),
                BindingResource::TextureView(&p.views[0]),
                BindingResource::TextureView(&p.views[1]),
                BindingResource::TextureView(last),
            ],
        );
        if let Some([a, b]) = &tmp {
            pass(&mut enc, a, Some((pipe, &bg, [0.0, 0.0, rw, rh])));
            for (dir, from, to) in [([1.0, 0.0], a, b), ([0.0, 1.0], b, a)] {
                let u = g.uniform(&Fx { dir, sigma: sigma / down, pad: 0.0 });
                let bg =
                    bind(&g.p.blur, &[u.as_entire_binding(), BindingResource::Sampler(&g.p.linear), BindingResource::TextureView(from)]);
                pass(&mut enc, to, Some((&g.p.blur, &bg, [0.0, 0.0, rw, rh])));
            }
            let pipe = &g.p.copy[deep];
            let bg = g.device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&g.p.linear) },
                    BindGroupEntry { binding: 2, resource: BindingResource::TextureView(a) },
                ],
            });
            pass(&mut enc, &out, Some((pipe, &bg, area)));
        } else {
            pass(&mut enc, &out, Some((pipe, &bg, area)));
        }
        g.queue.submit([enc.finish()]);
        Ok(())
    }
}
fn pass(e: &mut CommandEncoder, to: &TextureView, draw: Option<(&RenderPipeline, &BindGroup, [f32; 4])>) {
    let mut r = e.begin_render_pass(&RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(RenderPassColorAttachment {
            view: to,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Clear(wgpu::Color::BLACK), store: StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some((p, b, a)) = draw {
        r.set_viewport(a[0], a[1], a[2], a[3], 0.0, 1.0);
        r.set_pipeline(p);
        r.set_bind_group(0, b, &[]);
        r.draw(0..3, 0..1);
    }
}

/// How the encoder wants its pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub w: u32,
    pub h: u32,
    pub wide: bool,
    pub planar: bool,
}
impl Shape {
    /// Samples per row. The graphics chip writes four bytes at a time.
    pub fn stride(&self) -> u32 {
        self.w.next_multiple_of(64)
    }
    pub fn bytes(&self) -> u64 {
        self.stride() as u64 * self.h as u64 * 3 / 2 * if self.wide { 2 } else { 1 }
    }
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
    pub fn pack(&mut self, frame: &Texture, buf: Buffer) -> Packed {
        let (g, s) = (&self.gpu, self.shape);
        let u = g.uniform(&Pk {
            w: s.w,
            h: s.h,
            stride: s.stride(),
            planar: s.planar as u32,
            wide: s.wide as u32,
            seed: self.n % 64,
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
            let words = s.stride() / if s.wide { 2 } else { 4 };
            c.dispatch_workgroups(words.div_ceil(8), (s.h * 3 / 2).div_ceil(8), 1);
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
