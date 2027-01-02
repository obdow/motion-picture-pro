//! Puts a frame together: footage, titles, color, effects, masks, blending and transitions. Preview and export use this same code.
//! The formulas are those of version 1. Pictures are 16-bit float, with colors multiplied by their transparency.
use crate::films;
use crate::glsl::{self, Kind};
use crate::gpu::{Gpu, SCREEN, Src, WORK};
use crate::graphic;
use crate::looks;
use crate::media::{self, Color, Frame, Layout, Res};
use crate::model::*;
use crate::paint;
use crate::plan::{Layer as Ref, View, Which, past_key};
use eframe::wgpu::{self, *};
use half::f16;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use tiny_skia::{Pixmap, PixmapMut};

// ---- small matrices, row by row ----------------------------------------------------
pub type M3 = [f64; 9];
pub fn mul(a: M3, b: M3) -> M3 {
    std::array::from_fn(|i| (0..3).map(|k| a[i / 3 * 3 + k] * b[k * 3 + i % 3]).sum())
}
pub fn inv3(m: M3) -> M3 {
    let [a, b, c, d, e, f, g, h, i] = m;
    let (x, y, z) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let det = a * x + b * y + c * z;
    let det = if det == 0.0 { 1e-12 } else { det };
    [x, c * h - b * i, b * f - c * e, y, a * i - c * g, c * d - a * f, z, b * g - a * h, a * e - b * d].map(|v| v / det)
}
fn shift(x: f64, y: f64) -> M3 {
    [1.0, 0.0, x, 0.0, 1.0, y, 0.0, 0.0, 1.0]
}
pub fn zoom(x: f64, y: f64) -> M3 {
    [x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]
}
const SAME: M3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
/// From the corners of the content (0 to 1) to pixels of the sequence.
pub fn clip_matrix(c: &Clip, f: f64, cw: f64, ch: f64, sw: f64, sh: f64) -> M3 {
    let t = &c.tf;
    let k = t.scale.at(f) / 100.0;
    let (sx, sy) = (k * t.scale_x.at(f) / 100.0, k * t.scale_y.at(f) / 100.0);
    let (s, co) = t.rotation.at(f).to_radians().sin_cos();
    let (tx, ty) = (t.tilt_x.at(f).to_radians(), t.tilt_y.at(f).to_radians());
    let (ax, ay) = (t.anchor_x.at(f), t.anchor_y.at(f));
    let mut m = mul(zoom(sx, sy), mul(shift(-ax, -ay), mul(zoom(cw, ch), shift(-0.5, -0.5))));
    m = mul([co, -s, 0.0, s, co, 0.0, 0.0, 0.0, 1.0], m);
    if tx != 0.0 || ty != 0.0 {
        let d = sh * 1.5;
        let ((sx, cx), (sy, cy)) = (tx.sin_cos(), ty.sin_cos());
        m = mul([cy, 0.0, 0.0, sx * sy, cx, 0.0, -cx * sy / d, sx / d, 1.0], m);
    }
    let [x, y] = t.pos(f);
    mul(shift(sw / 2.0 + x + ax, sh / 2.0 + y + ay), m)
}
/// How large a clip is in the sequence before it is moved and scaled.
pub fn content_size(c: &Clip, m: Option<&Media>, p: &Project, sw: f64, sh: f64) -> (f64, f64) {
    let Some(m) = m.filter(|_| c.kind == ClipKind::Media) else { return (sw, sh) };
    let q = m.sequence_id.as_ref().and_then(|q| p.sequences.get(q));
    let or = |v: f64, d: f64| if v > 0.0 { v } else { d };
    let (w, h) = q.map_or_else(|| (or(m.width, sw), or(m.height, sh)), |q| (q.width as f64, q.height as f64));
    let k = match c.fit {
        Fit::Stretch => return (sw, sh),
        Fit::Native => return (w, h),
        Fit::Fill => (sw / w).max(sh / h),
        Fit::Fit => (sw / w).min(sh / h),
    };
    (w * k, h * k)
}

// ---- camera colors -----------------------------------------------------------------
fn to_xyz(p: [f64; 6]) -> M3 {
    let [rx, ry, gx, gy, bx, by] = p;
    let w = [0.3127 / 0.329, 1.0, (1.0 - 0.3127 - 0.329) / 0.329];
    let m = [rx / ry, gx / gy, bx / by, 1.0, 1.0, 1.0, (1.0 - rx - ry) / ry, (1.0 - gx - gy) / gy, (1.0 - bx - by) / by];
    let i = inv3(m);
    let s: [f64; 3] = std::array::from_fn(|r| (0..3).map(|c| i[r * 3 + c] * w[c]).sum());
    std::array::from_fn(|k| m[k] * s[k % 3])
}
const P709: [f64; 6] = [0.64, 0.33, 0.3, 0.6, 0.15, 0.06];
const P2020: [f64; 6] = [0.708, 0.292, 0.17, 0.797, 0.131, 0.046];
/// The number that the program knows it by, its primary colors, and whether it uses the TV range inside a full-range signal.
fn camera(t: InputTransform) -> Option<(i32, [f64; 6], bool)> {
    use InputTransform::*;
    Some(match t {
        Hlg => (1, P2020, false),
        Pq => (2, P2020, false),
        Slog3 => (3, [0.766, 0.275, 0.225, 0.8, 0.089, -0.087], true),
        Vlog => (4, [0.73, 0.28, 0.165, 0.84, 0.1, -0.03], true),
        Logc3 => (5, [0.684, 0.313, 0.221, 0.848, 0.0861, -0.102], false),
        Clog3 => (6, [0.74, 0.27, 0.17, 1.14, 0.08, -0.1], true),
        AppleLog => (7, P2020, false),
        Dlog => (8, [0.71, 0.31, 0.21, 0.88, 0.09, -0.08], true),
        Flog => (9, P2020, true),
        _ => return Option::None,
    })
}
pub fn auto_transform(m: &Media) -> InputTransform {
    match m.input_transform {
        InputTransform::Auto if m.color.trc.contains("arib-std-b67") => InputTransform::Hlg,
        InputTransform::Auto if m.color.trc.contains("smpte2084") => InputTransform::Pq,
        InputTransform::Auto => InputTransform::None,
        t => t,
    }
}
pub fn sdr_to_hlg(c: [f64; 3]) -> [f64; 3] {
    let l = c.map(|v| v.max(0.0).powf(2.2));
    let m = [0.627404, 0.329283, 0.043313, 0.069097, 0.91954, 0.011362, 0.016391, 0.088013, 0.895595];
    let r: [f64; 3] = std::array::from_fn(|i| (0..3).map(|k| m[i * 3 + k] * l[k]).sum::<f64>() * 0.203);
    let y = (0.2627 * r[0] + 0.678 * r[1] + 0.0593 * r[2]).max(1e-6).powf(-1.0 / 6.0);
    r.map(|v| if v * y <= 1.0 / 12.0 { (3.0 * v * y).sqrt() } else { 0.17883277 * (12.0 * v * y - 0.28466892).ln() + 0.55991073 })
}
fn rgb(h: &str) -> [f64; 3] {
    paint::rgb(h).map(|v| v as f64 / 255.0)
}
fn wheel(w: &Wheel) -> [f64; 3] {
    let (a, m) = (w.y.atan2(w.x), w.x.hypot(w.y).min(1.0));
    [a.cos() * m, (a - 2.0944).cos() * m, (a + 2.0944).cos() * m]
}

// ---- programs ----------------------------------------------------------------------
enum V<'a> {
    F(f64),
    L(&'a [f64]),
    I(i32),
    M(&'a [M3]),
}
struct Prog {
    module: ShaderModule,
    slots: HashMap<String, glsl::Slot>,
    size: usize,
    textures: Vec<glsl::Tex>,
    group: BindGroupLayout,
    layout: PipelineLayout,
    pipes: Mutex<HashMap<TextureFormat, RenderPipeline>>,
}
/// All graphics programs, made when they are needed first and then shared by everything that draws.
pub struct Programs {
    pub gpu: Gpu,
    vertex: ShaderModule,
    sources: HashMap<String, String>,
    made: Mutex<HashMap<String, Arc<Prog>>>,
    clamp: Sampler,
    white: TextureView,
    white3: TextureView,
}
impl Programs {
    pub fn new(gpu: Gpu) -> Arc<Self> {
        let d = &gpu.device;
        let vertex = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("vertex"),
            source: ShaderSource::Wgsl(
                "struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn main(@builtin(vertex_index) i: u32) -> V {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return V(vec4f(p.x * 2. - 1., 1. - p.y * 2., 0., 1.), p);
}"
                .into(),
            ),
        });
        let clamp =
            d.create_sampler(&SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..Default::default() });
        let one = |dimension, view, v: u8| {
            let t = d.create_texture(&TextureDescriptor {
                label: Some("one"),
                size: Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension,
                format: SCREEN,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let l = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) };
            gpu.queue.write_texture(t.as_image_copy(), &[v; 4], l, t.size());
            t.create_view(&TextureViewDescriptor { dimension: Some(view), ..Default::default() })
        };
        let white = one(TextureDimension::D2, TextureViewDimension::D2, 255);
        let white3 = one(TextureDimension::D3, TextureViewDimension::D3, 0);
        let sources = looks::programs().into_iter().collect();
        Arc::new(Programs { vertex, sources, made: Mutex::default(), clamp, white, white3, gpu })
    }
    fn get(&self, name: &str) -> Arc<Prog> {
        if let Some(p) = self.made.lock().unwrap().get(name) {
            return p.clone();
        }
        let p = Arc::new(self.make(name));
        self.made.lock().unwrap().insert(name.into(), p.clone());
        p
    }
    fn make(&self, name: &str) -> Prog {
        let d = &self.gpu.device;
        let t = glsl::translate(&self.sources[name]);
        let module = d.create_shader_module(ShaderModuleDescriptor {
            label: Some(name),
            source: ShaderSource::Wgsl(glsl::to_wgsl(&t.source).unwrap_or_else(|e| panic!("{name}: {e}")).into()),
        });
        let mut entries = vec![BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        }];
        if t.size > 0 {
            entries.push(BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            });
        }
        for (i, x) in t.textures.iter().enumerate() {
            entries.push(BindGroupLayoutEntry {
                binding: i as u32 + 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: if x.cube { TextureViewDimension::D3 } else { TextureViewDimension::D2 },
                    multisampled: false,
                },
                count: None,
            });
        }
        let group = d.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some(name), entries: &entries });
        let layout = d.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &[Some(&group)],
            ..Default::default()
        });
        Prog { module, slots: t.slots, size: t.size, textures: t.textures, group, layout, pipes: Mutex::default() }
    }
    fn pipe(&self, p: &Prog, format: TextureFormat) -> RenderPipeline {
        let mut l = p.pipes.lock().unwrap();
        l.entry(format)
            .or_insert_with(|| {
                self.gpu.device.create_render_pipeline(&RenderPipelineDescriptor {
                    label: None,
                    layout: Some(&p.layout),
                    vertex: VertexState {
                        module: &self.vertex,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(FragmentState {
                        module: &p.module,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        targets: &[Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .clone()
    }
    /// Makes the most common programs ahead of time, so that the first use does not stutter.
    pub fn warm(&self, names: &[&str]) {
        for n in names {
            self.pipe(&self.get(n), WORK);
        }
    }
    pub fn warm_all(&self) {
        let mut l: Vec<&str> = self.sources.keys().map(|k| k.as_str()).collect();
        // The short ones are needed most and quick to make. Windows takes seconds for all of them.
        l.sort_by_key(|k| self.sources[*k].len());
        self.warm(&l);
    }
}

// ---- pictures on the graphics chip -------------------------------------------------
pub struct Rt {
    pub tex: Texture,
    pub view: TextureView,
    pub w: u32,
    pub h: u32,
}
/// A picture that goes back to the pool when nothing uses it any more.
pub type Pic = Rc<Rt>;
/// A decoded picture for one place in the plan.
#[derive(Clone)]
pub struct Got {
    pub a: Arc<Frame>,
    /// The picture after it, and how much of it to mix in.
    pub b: Option<(Arc<Frame>, f64)>,
    pub color: Color,
    pub rotation: u32,
}
pub type Pictures = HashMap<String, Got>;
#[derive(Clone, Default, PartialEq)]
pub struct Opts {
    /// Shows this clip without its effects.
    pub no_fx: Option<Id>,
    pub no_captions: bool,
    /// The best resizing, for exports and saved frames.
    pub hq: bool,
    /// Shows the masks of a clip instead of using them: clip, mask, black and white.
    pub mask_view: Option<(Id, Option<Id>, bool)>,
    /// Another number means that plug-ins have come or gone.
    pub turn: u64,
    /// Shows transparent places as a pattern.
    pub grid: bool,
}
struct Planes {
    frame: Option<Arc<Frame>>,
    key: (i32, u32, u32),
    layout: Layout,
    tex: Vec<Texture>,
    views: Vec<TextureView>,
    used: u64,
}
struct Drawn {
    sig: String,
    pic: Pic,
    used: u64,
}
struct Layer {
    pic: Pic,
    edge: [f64; 4],
    cw: f64,
    ch: f64,
    /// How many pixels one step of an effect setting is.
    px: f64,
}
type Masks = HashMap<String, Option<Pic>>;

pub struct Compositor {
    pub gpu: Gpu,
    progs: Arc<Programs>,
    enc: Option<CommandEncoder>,
    free: Vec<Pic>,
    lent: Vec<Pic>,
    planes: HashMap<String, Planes>,
    drawn: HashMap<String, Drawn>,
    scaled: HashMap<String, Drawn>,
    luts: Vec<(Arc<Lut>, TextureView)>,
    curves: Vec<(Curves, TextureView)>,
    /// Settings of all steps of a frame, and the buffers they go to.
    block: Vec<u8>,
    blocks: Vec<Buffer>,
    at: usize,
    tick: u64,
    hdr: bool,
    /// The way back to normal memory, for plug-ins.
    back: Option<Buffer>,
    /// What went wrong while drawing. The rest of the picture is still drawn.
    pub trouble: Option<String>,
}
const BLOCK: usize = 1 << 16;
unsafe impl Send for Compositor {} // the counters inside never leave it

impl Compositor {
    pub fn new(progs: Arc<Programs>) -> Self {
        Compositor {
            gpu: progs.gpu.clone(),
            progs,
            enc: None,
            free: vec![],
            lent: vec![],
            planes: HashMap::new(),
            drawn: HashMap::new(),
            scaled: HashMap::new(),
            luts: vec![],
            curves: vec![],
            block: vec![],
            blocks: vec![],
            at: 0,
            tick: 0,
            hdr: false,
            back: None,
            trouble: None,
        }
    }
    fn target(&self, w: u32, h: u32, format: TextureFormat) -> Pic {
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        let (w, h) = (w.clamp(1, max), h.clamp(1, max));
        let tex = self.gpu.target(w, h, format);
        Rc::new(Rt { view: tex.create_view(&Default::default()), tex, w, h })
    }
    /// A picture to draw into. It may still hold something old.
    fn new_pic(&mut self, w: u32, h: u32) -> Pic {
        let (w, h) = (w.max(1), h.max(1));
        // Pictures that nobody holds any more are free again.
        let mut i = 0;
        while i < self.lent.len() {
            if Rc::strong_count(&self.lent[i]) == 1 { self.free.push(self.lent.swap_remove(i)) } else { i += 1 }
        }
        let p = match self.free.iter().position(|r| (r.w, r.h) == (w, h)) {
            Some(i) => self.free.remove(i),
            None => {
                if self.free.len() > 10 {
                    self.free.remove(0);
                }
                self.target(w, h, WORK)
            }
        };
        self.lent.push(p.clone());
        p
    }
    fn enc(&mut self) -> &mut CommandEncoder {
        let d = &self.gpu.device;
        self.enc.get_or_insert_with(|| d.create_command_encoder(&Default::default()))
    }
    fn begin<'a>(e: &'a mut CommandEncoder, to: &TextureView, c: [f64; 4], keep: bool) -> RenderPass<'a> {
        let clear = LoadOp::Clear(wgpu::Color { r: c[0], g: c[1], b: c[2], a: c[3] });
        e.begin_render_pass(&RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: Operations { load: if keep { LoadOp::Load } else { clear }, store: StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }
    fn clear(&mut self, p: &Pic, c: [f64; 4]) {
        drop(Self::begin(self.enc(), &p.view, c, false));
    }
    fn blank(&mut self, w: u32, h: u32) -> Pic {
        let p = self.new_pic(w, h);
        self.clear(&p, [0.0; 4]);
        p
    }
    /// Sends everything that was drawn so far to the graphics chip.
    pub fn submit(&mut self) {
        self.flush_block();
        self.at = 0;
        if let Some(e) = self.enc.take() {
            self.gpu.submit(e.finish());
        }
    }
    fn flush_block(&mut self) {
        if !self.block.is_empty() {
            self.gpu.queue.write_buffer(&self.blocks[self.at], 0, &self.block);
            self.block.clear();
            self.at += 1;
        }
    }
    /// Puts settings where the graphics chip finds them.
    fn settings(&mut self, p: &Prog, set: &[(&str, V)]) -> Option<(Buffer, u64)> {
        if p.size == 0 {
            return None;
        }
        if self.block.len() + p.size > BLOCK {
            self.flush_block();
        }
        if self.at == self.blocks.len() {
            self.blocks.push(self.gpu.device.create_buffer(&BufferDescriptor {
                label: Some("settings"),
                size: BLOCK as u64,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let from = self.block.len();
        self.block.resize((from + p.size).next_multiple_of(256), 0);
        let b = &mut self.block[from..];
        for (name, v) in set {
            let Some(s) = p.slots.get(*name) else { continue };
            let mut put = |at: usize, v: f64| {
                let v = if v.is_finite() { v } else { 0.0 };
                let raw = if matches!(s.kind, Kind::I | Kind::I2) { (v as i32).to_le_bytes() } else { (v as f32).to_le_bytes() };
                if at + 4 <= b.len() {
                    b[at..at + 4].copy_from_slice(&raw);
                }
            };
            match v {
                V::F(x) => put(s.at, *x),
                V::I(x) => put(s.at, *x as f64),
                V::L(l) => l.iter().enumerate().for_each(|(i, x)| put(s.at + i * 4, *x)),
                V::M(l) => {
                    for (n, m) in l.iter().enumerate().take(s.n) {
                        for (i, x) in m.iter().enumerate() {
                            put(s.at + n * 48 + i % 3 * 16 + i / 3 * 4, *x);
                        }
                    }
                }
            }
        }
        Some((self.blocks[self.at].clone(), from as u64))
    }
    /// One step: a program that fills a whole picture.
    fn pass(&mut self, name: &str, to: &Pic, tex: &[(&str, Option<&TextureView>)], set: &[(&str, V)]) {
        let progs = self.progs.clone();
        let p = progs.get(name);
        let pipe = progs.pipe(&p, to.tex.format());
        let buf = self.settings(&p, set);
        let mut entries = vec![BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&progs.clamp) }];
        if let Some((b, at)) = &buf {
            let r = BufferBinding { buffer: b, offset: *at, size: BufferSize::new(p.size as u64) };
            entries.push(BindGroupEntry { binding: 0, resource: BindingResource::Buffer(r) });
        }
        for (i, t) in p.textures.iter().enumerate() {
            let v = tex.iter().find(|x| x.0 == t.name).and_then(|x| x.1);
            let v = v.unwrap_or(if t.cube { &progs.white3 } else { &progs.white });
            entries.push(BindGroupEntry { binding: i as u32 + 2, resource: BindingResource::TextureView(v) });
        }
        let bg = self.gpu.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &p.group, entries: &entries });
        let mut r = Self::begin(self.enc(), &to.view, [0.0; 4], false);
        r.set_pipeline(&pipe);
        r.set_bind_group(0, &bg, &[]);
        r.draw(0..3, 0..1);
    }
    fn small_texture(&self, w: u32, h: u32, d: u32, format: TextureFormat, data: &[u8], row: u32) -> Texture {
        let t = self.gpu.device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d { width: w, height: h, depth_or_array_layers: d },
            mip_level_count: 1,
            sample_count: 1,
            dimension: if d > 1 { TextureDimension::D3 } else { TextureDimension::D2 },
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let l = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) };
        self.gpu.queue.write_texture(t.as_image_copy(), data, l, t.size());
        t
    }

    // ---- footage -------------------------------------------------------------------
    fn upload(&mut self, key: &str, f: &Arc<Frame>, color: &Color) -> Res<()> {
        if let Some(p) = self.planes.get_mut(key)
            && p.frame.as_ref().is_some_and(|o| Arc::ptr_eq(o, f))
        {
            p.used = self.tick;
            return Ok(());
        }
        let limits = self.gpu.device.limits();
        let max = limits.max_texture_dimension_2d;
        let mut now = f.clone();
        let layout = |f: &Frame| Layout::of(f.get().format as _).ok_or("This kind of picture is not supported");
        // Very old chips know no 16-bit pictures, and every chip has a largest size.
        if layout(f)?.wide && !self.gpu.device.features().contains(Features::TEXTURE_FORMAT_16BIT_NORM) {
            let to = if layout(f)?.rgba { media::RGBA } else { media::YUV444 };
            now = Arc::new(media::convert(f, f.width(), f.height(), to, Some(color))?);
        }
        if now.width().max(now.height()) > max {
            let k = max as f64 / now.width().max(now.height()) as f64;
            let (w, h) = ((now.width() as f64 * k) as u32 & !1, (now.height() as f64 * k) as u32 & !1);
            now = Arc::new(media::convert(&now, w.max(2), h.max(2), now.get().format as _, Some(color))?);
        }
        let l = layout(&now)?;
        let id = (now.get().format, now.width(), now.height());
        let (cw, ch) = (id.1.div_ceil(l.sub[0]), id.2.div_ceil(l.sub[1]));
        let sizes: Vec<(u32, u32)> = if l.rgba {
            vec![(id.1, id.2)]
        } else if l.paired {
            vec![(id.1, id.2), (cw, ch)]
        } else {
            vec![(id.1, id.2), (cw, ch), (cw, ch)]
        };
        if self.planes.get(key).is_none_or(|p| p.key != id) {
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
                        format: match (l.wide, l.rgba, l.paired && i == 1) {
                            (false, true, _) => TextureFormat::Rgba8Unorm,
                            (true, true, _) => TextureFormat::Rgba16Unorm,
                            (false, _, false) => TextureFormat::R8Unorm,
                            (false, _, true) => TextureFormat::Rg8Unorm,
                            (true, _, false) => TextureFormat::R16Unorm,
                            (true, _, true) => TextureFormat::Rg16Unorm,
                        },
                        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                        view_formats: &[],
                    })
                })
                .collect();
            let views = tex.iter().map(|t| t.create_view(&Default::default())).collect();
            self.planes.insert(key.into(), Planes { frame: None, key: id, layout: l, tex, views, used: 0 });
        }
        let p = self.planes.get_mut(key).unwrap();
        for (i, (t, s)) in p.tex.iter().zip(&sizes).enumerate() {
            let (data, row) = now.plane(i, s.1).ok_or("The picture is incomplete")?;
            let l = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
            self.gpu.queue.write_texture(t.as_image_copy(), data, l, t.size());
        }
        (p.frame, p.used) = (Some(f.clone()), self.tick);
        Ok(())
    }
    /// Footage, upright and at the size it is needed. Color conversion of the camera comes later.
    fn footage(&mut self, key: &str, f: &Arc<Frame>, g: &Got, w: u32, h: u32) -> Option<Pic> {
        let sig = format!("{:p} {w} {h} {}", Arc::as_ptr(f), g.rotation);
        if let Some(s) = self.scaled.get_mut(key).filter(|s| s.sig == sig) {
            s.used = self.tick;
            // The planes hold the decoded picture, whose address is part of the check above.
            if let Some(p) = self.planes.get_mut(key) {
                p.used = self.tick;
            }
            return Some(s.pic.clone());
        }
        // The planes are filled at once, but the steps that use them run at the end. So a second picture needs its own.
        if let Err(e) = self.upload(key, f, &g.color) {
            self.trouble = Some(e);
            return None;
        }
        self.scaled.remove(key);
        let out = self.new_pic(w, h);
        let p = &self.planes[key];
        let l = p.layout;
        let (fw, fh) = (p.key.1 as f32, p.key.2 as f32);
        let turned = g.rotation % 180 == 90;
        let (tw, th) = (out.w as f32, out.h as f32);
        let src = self.gpu.uniform(&Src {
            size: [fw, fh],
            sub: [l.sub[0] as f32, l.sub[1] as f32],
            k: g.color.k,
            foot: if turned { [fw / th, fh / tw] } else { [fw / tw, fh / th] },
            unit: if l.wide { 65535.0 / 256.0 * l.scale as f32 } else { 255.0 },
            full: match (g.color.full_range, l.wide) {
                (false, _) => 0.0,
                (true, true) => 255.75,
                (true, false) => 255.0,
            },
            rot: g.rotation,
            hdr: 0,
            paired: l.paired as u32,
            pad: [0; 3],
        });
        let pipes = self.gpu.p.clone();
        let pipe = if l.rgba { &pipes.plain } else { &pipes.source[1] };
        let mut entries = vec![
            BindGroupEntry { binding: 0, resource: src.as_entire_binding() },
            BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&pipes.linear) },
            BindGroupEntry { binding: 2, resource: BindingResource::TextureView(&p.views[0]) },
        ];
        if !l.rgba {
            entries.push(BindGroupEntry { binding: 3, resource: BindingResource::TextureView(&p.views[1]) });
            entries.push(BindGroupEntry { binding: 4, resource: BindingResource::TextureView(p.views.last().unwrap()) });
        }
        let layout = pipe.get_bind_group_layout(0);
        let bg = self.gpu.device.create_bind_group(&BindGroupDescriptor { label: None, layout: &layout, entries: &entries });
        {
            let mut r = Self::begin(self.enc(), &out.view, [0.0; 4], false);
            r.set_pipeline(pipe);
            r.set_bind_group(0, &bg, &[]);
            r.draw(0..3, 0..1);
        }
        self.scaled.insert(key.into(), Drawn { sig, pic: out.clone(), used: self.tick });
        Some(out)
    }
    /// A helper picture in black and white, in its own size.
    fn side(&mut self, key: &str, get: &Pictures) -> Option<Pic> {
        let g = get.get(key)?;
        let (w, h) = if g.rotation % 180 == 90 { (g.a.height(), g.a.width()) } else { (g.a.width(), g.a.height()) };
        self.footage(key, &g.a.clone(), g, w, h)
    }

    // ---- drawings ------------------------------------------------------------------
    fn draw(&mut self, key: &str, sig: String, w: u32, h: u32, f: impl FnOnce(&mut PixmapMut)) -> Pic {
        if let Some(d) = self.drawn.get_mut(key).filter(|d| d.sig == sig) {
            d.used = self.tick;
            return d.pic.clone();
        }
        let mut p = Pixmap::new(w, h).expect("a drawing has a size");
        f(&mut p.as_mut());
        let tex = self.small_texture(w, h, 1, SCREEN, p.data(), w * 4);
        self.keep_drawing(key, sig, tex)
    }
    fn keep_drawing(&mut self, key: &str, sig: String, tex: Texture) -> Pic {
        let pic = Rc::new(Rt { view: tex.create_view(&Default::default()), w: tex.width(), h: tex.height(), tex });
        self.drawn.insert(key.into(), Drawn { sig, pic: pic.clone(), used: self.tick });
        pic
    }
    fn flat_masks(&mut self, key: &str, l: &[&Mask], f: f64, w: u32, h: u32) -> Pic {
        let when = if paint::masks_move(l) { f } else { 0.0 };
        let sig = format!("{when} {w} {h} {l:?}");
        if let Some(d) = self.drawn.get_mut(key).filter(|d| d.sig == sig) {
            d.used = self.tick;
            return d.pic.clone();
        }
        let tex = self.small_texture(w, h, 1, TextureFormat::R8Unorm, &paint::masks(l, f, w, h), w);
        self.keep_drawing(key, sig, tex)
    }

    // ---- masks ---------------------------------------------------------------------
    /// One mask from a list of masks. Shapes are drawn, selections and ranges are worked out on the graphics chip.
    #[allow(clippy::too_many_arguments)]
    fn mask_of(&mut self, key: &str, what: &str, l: &Layer, list: &[Mask], f: f64, get: &Pictures, hq: bool, c: &Clip) -> Pic {
        let k = ((if hq { 3840.0 } else { 1280.0 }) / l.cw.max(l.ch)).min(1.0);
        let (w, h) = (((l.cw * k).round() as u32).max(2), ((l.ch * k).round() as u32).max(2));
        let name = format!("{key}#mask{what}");
        let refs: Vec<&Mask> = list.iter().collect();
        if list.iter().all(paint::drawable) {
            return self.flat_masks(&name, &refs, f, w, h);
        }
        let u = h as f64 / 1080.0;
        let flip = [c.tf.flip_h as u8 as f64, c.tf.flip_v as u8 as f64];
        let mut acc = self.new_pic(w, h);
        self.clear(&acc, if list[0].mode == MaskMode::Add { [0.0, 0.0, 0.0, 1.0] } else { [1.0; 4] });
        for m in list {
            let drawn = paint::drawable(m);
            let one = if drawn {
                let alone = Mask { mode: MaskMode::Add, opacity: 100.0.into(), ..m.clone() };
                self.flat_masks(&format!("{name}#{}", m.id), &[&alone], f, w, h)
            } else {
                let mut one = self.new_pic(w, h);
                if m.kind == MaskKind::Magic {
                    let sel = self.side(&format!("{key}#s{}", m.id), get);
                    let snap = m.sel.as_ref().and_then(|s| s.snap).unwrap_or(50.0) / 100.0;
                    match sel {
                        Some(s) => self.pass(
                            "M_MAGIC",
                            &one,
                            &[("u_sel", Some(&s.view)), ("u_pic", Some(&l.pic.view))],
                            &[("u_box", V::L(&l.edge)), ("u_flip", V::L(&flip)), ("u_snap", V::F(snap)), ("u_lim", V::L(&[0.12, 0.88]))],
                        ),
                        None => self.clear(&one, [0.0, 0.0, 0.0, 1.0]),
                    }
                } else {
                    let q = m.range.clone().unwrap_or_default();
                    let r1 = [q.hue / 360.0, q.hue_w / 180.0, q.sat_lo / 100.0, q.sat_hi / 100.0];
                    self.pass(
                        "M_RANGE",
                        &one,
                        &[("u_pic", Some(&l.pic.view))],
                        &[
                            ("u_box", V::L(&l.edge)),
                            ("u_r1", V::L(&r1)),
                            ("u_r2", V::L(&[q.lum_lo / 100.0, q.lum_hi / 100.0, q.soft / 100.0])),
                            ("u_lum", V::I((m.kind == MaskKind::Luma) as i32)),
                        ],
                    );
                }
                let grow = m.expand.as_ref().map_or(0.0, |e| e.at(f)) * u;
                let soft = m.feather.at(f) * u * 0.5;
                for (on, prog, r) in [(grow.abs() > 0.2, "M_GROW", grow), (soft > 0.3, "M_BLUR", soft)] {
                    for dir in [[1.0, 0.0], [0.0, 1.0]].iter().filter(|_| on) {
                        let o = self.new_pic(w, h);
                        self.pass(prog, &o, &[("u_tex", Some(&one.view))], &[("u_dir", V::L(dir)), ("u_r", V::F(r))]);
                        one = o;
                    }
                }
                one
            };
            let o = self.new_pic(w, h);
            let mode = match m.mode {
                MaskMode::Add => 0,
                MaskMode::Subtract => 1,
                MaskMode::Intersect => 2,
            };
            self.pass(
                "M_JOIN",
                &o,
                &[("u_a", Some(&acc.view)), ("u_b", Some(&one.view))],
                &[
                    ("u_mode", V::I(mode)),
                    ("u_inv", V::I((m.invert && !drawn) as i32)),
                    ("u_op", V::F((m.opacity.at(f) / 100.0).clamp(0.0, 1.0))),
                ],
            );
            acc = o;
        }
        acc
    }
    /// Works out every mask of a clip before anything changes its picture.
    fn mask_set(&mut self, key: &str, l: &Layer, c: &Clip, f: f64, get: &Pictures, opt: &Opts) -> Masks {
        let on: Vec<&Mask> = c
            .masks
            .iter()
            .filter(|m| m.enabled && (m.kind != MaskKind::Magic || m.sel.as_ref().is_some_and(|s| s.path.is_some())))
            .collect();
        let mut made = Masks::new();
        if on.is_empty() {
            return made;
        }
        let grade = c.grade.as_ref().filter(|g| g.enabled);
        // Projects from before masks could be chosen: a color area that used the mask took it away from the picture.
        let old = grade.is_some_and(|g| g.nodes.iter().flat_map(|n| &n.secondaries).any(|s| s.enabled && s.use_mask));
        let limits = |m: &Mask| m.usage.as_deref().map_or(old, |u| u == "limit");
        let mut want: Vec<String> = vec!["#cut".into()];
        want.extend(c.effects.iter().filter(|e| e.enabled).filter_map(|e| e.mask.as_ref().map(|m| m.to_string())));
        if let Some(g) = grade {
            for n in &g.nodes {
                want.extend(n.mask.as_ref().map(|m| m.to_string()));
                want.extend(n.secondaries.iter().filter(|s| s.enabled && s.use_mask).map(which));
            }
        }
        if let Some((_, m, _)) = opt.mask_view.as_ref().filter(|v| v.0 == c.id) {
            want.push(m.as_deref().unwrap_or("all").to_string());
        }
        for id in want {
            if made.contains_key(&id) {
                continue;
            }
            let list: Vec<Mask> = match id.as_str() {
                "#cut" => on.iter().filter(|m| !limits(m)).map(|m| (*m).clone()).collect(),
                "all" => {
                    let some = on.iter().any(|m| limits(m));
                    on.iter().filter(|m| !some || limits(m)).map(|m| (*m).clone()).collect()
                }
                _ => on
                    .iter()
                    .filter(|m| *m.id == *id)
                    .map(|m| {
                        if m.mode == MaskMode::Add {
                            (*m).clone()
                        } else {
                            Mask { mode: MaskMode::Add, opacity: 100.0.into(), ..(*m).clone() }
                        }
                    })
                    .collect(),
            };
            let r = (!list.is_empty()).then(|| self.mask_of(key, &id, l, &list, f, get, opt.hq, c));
            made.insert(id, r);
        }
        made
    }

    // ---- color ---------------------------------------------------------------------
    fn lut(&mut self, p: &Project, id: Option<&Id>) -> Option<(TextureView, Arc<Lut>)> {
        let l = p.luts.get(id?)?;
        if let Some(e) = self.luts.iter().find(|e| Arc::ptr_eq(&e.0, l)) {
            return Some((e.1.clone(), l.clone()));
        }
        let n = l.size;
        if !(2..=self.gpu.device.limits().max_texture_dimension_3d).contains(&n) {
            return None;
        }
        let data: Vec<u16> = l.values()?.iter().flat_map(|c| [c[0], c[1], c[2], 1.0].map(|v| f16::from_f32(v).to_bits())).collect();
        let t = self.small_texture(n, n, n, WORK, bytemuck::cast_slice(&data), n * 8);
        let v = t.create_view(&Default::default());
        if self.luts.len() > 12 {
            self.luts.remove(0);
        }
        self.luts.push((l.clone(), v.clone()));
        Some((v, l.clone()))
    }
    fn curve(&mut self, c: &Curves) -> TextureView {
        if let Some(e) = self.curves.iter().find(|e| e.0 == *c) {
            return e.1.clone();
        }
        let data: Vec<u16> = c.bake().iter().map(|v| f16::from_f32(*v).to_bits()).collect();
        let t = self.small_texture(256, 2, 1, WORK, bytemuck::cast_slice(&data), 256 * 8);
        let v = t.create_view(&Default::default());
        if self.curves.len() > 32 {
            self.curves.remove(0);
        }
        self.curves.push((c.clone(), v.clone()));
        v
    }
    /// Sends a picture through all nodes of a grade.
    fn grade(&mut self, src: &Pic, g: &Grade, f: f64, p: &Project, edge: &[f64; 4], masks: &Masks) -> Pic {
        let area = |n: &Node| n.mask.as_ref().and_then(|m| masks.get(m.as_ref())).and_then(|m| m.clone());
        let mut done: HashMap<Id, Pic> = HashMap::new();
        for n in g.order() {
            let of = |i: &Option<Id>| i.as_ref().and_then(|i| done.get(i)).unwrap_or(src).clone();
            let first = of(&n.from[0].node);
            let mut pic = first.clone();
            match n.kind {
                _ if n.idle() => {}
                NodeKind::Color => {
                    let new = self.node(&first, n, g.show.as_ref(), f, p, edge, masks);
                    if g.show.as_ref().is_some_and(|s| n.secondaries.iter().any(|x| x.id == *s)) {
                        // The selection is shown just as it is, whatever comes after it.
                        return new;
                    }
                    let new = self.blended(&first, new, n.strength.at(f) / 100.0, Blend::Normal);
                    pic = self.limited(&first, new, area(n), n.mask_invert, edge);
                }
                NodeKind::Together => {
                    // Every node adds what it changed, so their order doesn't matter.
                    let base = g.common(n).map_or(src.clone(), |i| of(&Some(i)));
                    pic = base.clone();
                    for i in &n.from {
                        let (one, k) = (of(&i.node), i.mix / 100.0);
                        if Rc::ptr_eq(&one, &base) || k == 0.0 {
                            continue;
                        }
                        let out = self.new_pic(src.w, src.h);
                        let t = [("u_a", Some(&pic.view)), ("u_b", Some(&one.view)), ("u_c", Some(&base.view))];
                        self.pass("M_ADD", &out, &t, &[("u_k", V::F(k))]);
                        pic = out;
                    }
                }
                NodeKind::Layers => {
                    for i in &n.from[1..] {
                        let new = self.blended(&pic, of(&i.node), i.mix / 100.0, i.blend);
                        // A layer covers only what its nodes change, so an empty one hides nothing.
                        let l: Vec<&Node> = g.branch(n, i).into_iter().filter(|n| !n.kind.joins() && !n.idle()).collect();
                        let everything = |n: &&Node| area(n).is_none() && !n.only_selected();
                        if l.iter().any(everything) {
                            pic = new;
                        } else if !l.is_empty() {
                            let mut all = self.new_pic(src.w, src.h);
                            self.clear(&all, [0.0, 0.0, 0.0, 1.0]);
                            for m in l {
                                let one = if m.only_selected() {
                                    self.node(&of(&m.from[0].node), m, Some(&"all".into()), f, p, edge, masks)
                                } else {
                                    let one = self.new_pic(src.w, src.h);
                                    self.clear(&one, [1.0; 4]);
                                    one
                                };
                                let one = self.limited(&all, one, area(m), m.mask_invert, edge);
                                let o = self.new_pic(src.w, src.h);
                                let set = [("u_mode", V::I(0)), ("u_inv", V::I(0)), ("u_op", V::F(1.0))];
                                self.pass("M_JOIN", &o, &[("u_a", Some(&all.view)), ("u_b", Some(&one.view))], &set);
                                all = o;
                            }
                            pic = self.limited(&pic, new, Some(all), false, &[0.0, 0.0, 1.0, 1.0]);
                        }
                    }
                }
            }
            done.insert(n.id.clone(), pic);
        }
        done.remove(&g.out).unwrap_or_else(|| src.clone())
    }
    /// What one node makes of a picture, everywhere and at full strength.
    #[allow(clippy::too_many_arguments)]
    fn node(&mut self, src: &Pic, g: &Node, show: Option<&Id>, f: f64, p: &Project, edge: &[f64; 4], masks: &Masks) -> Pic {
        let q = &g.primary;
        let e = |x: &Param| x.at(f) / 100.0;
        let lut = self.lut(p, g.lut.as_ref());
        let out = self.new_pic(src.w, src.h);
        let sec: Vec<&Secondary> = g.secondaries.iter().filter(|s| s.enabled).take(4).collect();
        let pick = |s: &Secondary| if s.use_mask { masks.get(&which(s)).and_then(|m| m.clone()) } else { None };
        let areas: Vec<Option<Pic>> = (0..4).map(|i| sec.get(i).and_then(|s| pick(s))).collect();
        let mut v = [[0f64; 16]; 4];
        for (i, s) in sec.iter().enumerate() {
            let rows = [
                [s.hue / 360.0, s.hue_w / 180.0, s.sat_lo / 100.0, s.sat_hi / 100.0],
                [s.lum_lo / 100.0, s.lum_hi / 100.0, s.exposure, s.saturation / 100.0],
                [s.soft / 100.0, s.hue_shift.to_radians(), s.temp / 100.0, s.contrast / 100.0],
                [s.invert as u8 as f64, areas[i].is_some() as u8 as f64, 0.0, 0.0],
            ];
            for (v, r) in v.iter_mut().zip(rows) {
                v[i * 4..i * 4 + 4].copy_from_slice(&r);
            }
        }
        let (t, ti) = (e(&q.temp), e(&q.tint));
        let wb = [2f64.powf(t * 0.55), 2f64.powf(-ti * 0.35), 2f64.powf(-t * 0.55)];
        let n = 0.2126 * wb[0] + 0.7152 * wb[1] + 0.0722 * wb[2];
        let add = |w: &Wheel| wheel(w).map(|x| x * 0.14 + w.l * 0.25);
        let times = |w: &Wheel| wheel(w).map(|x| 2f64.powf(x * 0.6 + w.l * 1.2));
        let (bent, hue) = (g.curves.any(), g.curves.any_hue());
        let curves = (bent || hue).then(|| self.curve(&g.curves));
        let show = match show {
            Some(s) if **s == *"all" => 4,
            s => s.and_then(|m| sec.iter().position(|s| s.id == *m)).map_or(-1, |i| i as i32),
        };
        let (lo, hi) = lut.as_ref().map_or(([0.0; 3], [1.0; 3]), |l| (l.1.domain_min, l.1.domain_max));
        let view = |i: usize| areas[i].as_ref().map(|p| &p.view);
        self.pass(
            "GRADE",
            &out,
            &[
                ("u_tex", Some(&src.view)),
                ("u_curves", curves.as_ref()),
                ("u_lut", lut.as_ref().map(|l| &l.0)),
                ("u_mask", view(0)),
                ("u_maskB", view(1)),
                ("u_maskC", view(2)),
                ("u_maskD", view(3)),
            ],
            &[
                ("u_hdr", V::I(self.hdr as i32)),
                ("u_exposure", V::F(q.exposure.at(f))),
                ("u_contrast", V::F(2f64.powf(e(&q.contrast)))),
                ("u_pivot", V::F(q.pivot.at(f))),
                ("u_sat", V::F(e(&q.saturation))),
                ("u_vib", V::F(e(&q.vibrance))),
                ("u_hi", V::F(e(&q.highlights))),
                ("u_sh", V::F(e(&q.shadows))),
                ("u_wh", V::F(e(&q.whites))),
                ("u_bl", V::F(e(&q.blacks))),
                ("u_hue", V::F(q.hue.at(f).to_radians())),
                ("u_wb", V::L(&wb.map(|x| x / n))),
                ("u_lift", V::L(&add(&q.lift))),
                ("u_gamma", V::L(&times(&q.gamma))),
                ("u_gain", V::L(&times(&q.gain))),
                ("u_offset", V::L(&add(&q.offset))),
                ("u_hasCurves", V::I(bent as i32)),
                ("u_hasHue", V::I(hue as i32)),
                ("u_ns", V::I(sec.len() as i32)),
                ("u_show", V::I(show)),
                ("u_s1", V::L(&v[0])),
                ("u_s2", V::L(&v[1])),
                ("u_s3", V::L(&v[2])),
                ("u_s4", V::L(&v[3])),
                ("u_hasMask", V::I(1)),
                ("u_box", V::L(edge)),
                ("u_lutN", V::I(lut.as_ref().map_or(0, |l| l.1.size as i32))),
                ("u_dmin", V::L(&lo)),
                ("u_dmax", V::L(&hi)),
                ("u_lutMix", V::F(g.lut_mix / 100.0)),
            ],
        );
        out
    }

    // ---- effects -------------------------------------------------------------------
    fn color(&self, h: &str) -> [f64; 3] {
        if self.hdr { sdr_to_hlg(rgb(h)) } else { rgb(h) }
    }
    fn effect(&mut self, src: &Pic, e: &Effect, f: f64, px: f64, edge: &[f64; 4], time: f64) -> Pic {
        self.effect_of(src, e, f, px, edge, time, &[])
    }
    /// `old` are pictures of other moments, the latest first, with their number.
    #[allow(clippy::too_many_arguments)]
    fn effect_of(&mut self, src: &Pic, e: &Effect, f: f64, px: f64, edge: &[f64; 4], time: f64, old: &[(usize, Pic)]) -> Pic {
        let Some(d) = looks::effect(&e.kind).filter(|d| !d.passes.is_empty()) else { return src.clone() };
        let vignette = d.kind == "vignette";
        let set: Vec<(String, Vec<f64>)> = d
            .params
            .iter()
            .map(|q| {
                let v = match (q.kind, e.params.get(&q.k)) {
                    (looks::PKind::Color, v) => self.color(&text_of(v, &q.def)).to_vec(),
                    (_, v) => vec![number(v, &q.def, f)],
                };
                (looks::setting(&q.k, vignette), v)
            })
            .collect();
        let r = d.params.iter().position(|q| q.k == "r").map_or(0.0, |i| set[i].1[0]);
        let mut cur = src.clone();
        if d.past == Some(looks::Past::Echo) {
            for (n, pic) in old {
                let out = self.new_pic(src.w, src.h);
                let (size, which) = ([src.w as f64, src.h as f64], [*n as f64 + 1.0, old.len() as f64]);
                let mut u: Vec<(&str, V)> = set.iter().map(|(k, v)| (k.as_str(), V::L(v))).collect();
                u.extend([
                    ("u_size", V::L(&size)),
                    ("u_time", V::F(time)),
                    ("u_px", V::F(px)),
                    ("u_down", V::F(1.0)),
                    ("u_dir", V::L(&which)),
                    ("u_box", V::L(edge)),
                ]);
                self.pass(&format!("fx-{}-0", d.kind), &out, &[("u_tex", Some(&cur.view)), ("u_orig", Some(&pic.view))], &u);
                cur = out;
            }
            return cur;
        }
        for (i, ps) in d.passes.iter().enumerate() {
            let s = r * 0.5 * px;
            let down = match ps.down {
                0 => 1.0,
                _ if s > 48.0 => 8.0,
                _ if s > 24.0 => 4.0,
                _ if s > 10.0 => 2.0,
                _ => 1.0,
            };
            let (w, h) = ((src.w as f64 / down).ceil(), (src.h as f64 / down).ceil());
            let out = self.new_pic(w as u32, h as u32);
            let (size, dir) = ([w, h], [ps.dir[0] as f64, ps.dir[1] as f64]);
            let mut u: Vec<(&str, V)> = set.iter().map(|(k, v)| (k.as_str(), V::L(v))).collect();
            u.extend([
                ("u_size", V::L(&size)),
                ("u_dir", V::L(&dir)),
                ("u_time", V::F(time)),
                ("u_px", V::F(px)),
                ("u_down", V::F(down)),
                ("u_box", V::L(edge)),
            ]);
            self.pass(&format!("fx-{}-{i}", d.kind), &out, &[("u_tex", Some(&cur.view)), ("u_orig", Some(&src.view))], &u);
            cur = out;
        }
        cur
    }
    /// Fades an effect, or blends it with the picture from before it.
    /// Lets a plug-in draw. It works with normal memory, so the picture makes a trip there and back.
    #[allow(clippy::too_many_arguments)]
    fn foreign(&mut self, l: &Layer, e: &Effect, f: f64, fps: f64, dur: f64, when: &[f64], old: &[(usize, Pic)]) -> Pic {
        let src = l.pic.clone();
        let (w, h) = (src.w, src.h);
        let (mut pics, mut times) = (vec![src.clone()], vec![f]);
        for (i, p) in old {
            // Another moment may have another size, when the clip zooms.
            let same = (p.w, p.h) == (w, h);
            let fit = |me: &mut Self| {
                let z = me.blank(w, h);
                me.over(&z, p, &[Self::whole(&z)], Blend::Normal, 1.0, &[0.0, 0.0, 1.0, 1.0], false)
            };
            pics.push(if same { p.clone() } else { fit(self) });
            times.push(when[*i]);
        }
        let row = (w * 8).next_multiple_of(256);
        let one = (row * h) as u64;
        let size = one * pics.len() as u64;
        let b = match self.back.take().filter(|b| b.size() >= size && b.size() < size * 4) {
            Some(b) => b,
            None => self.gpu.device.create_buffer(&BufferDescriptor {
                label: Some("plug-in"),
                size,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        };
        for (i, p) in pics.iter().enumerate() {
            let layout = TexelCopyBufferLayout { offset: i as u64 * one, bytes_per_row: Some(row), rows_per_image: None };
            self.enc().copy_texture_to_buffer(p.tex.as_image_copy(), TexelCopyBufferInfo { buffer: &b, layout }, p.tex.size());
        }
        self.submit();
        b.map_async(MapMode::Read, .., |_| ());
        if self.gpu.device.poll(PollType::wait_indefinitely()).is_err() {
            return src;
        }
        let edge = [l.edge[0] * w as f64, l.edge[3] * h as f64].map(|v| v.round() as i32);
        let inner = (l.edge[3] - l.edge[1]) * h as f64;
        let job = films::Job {
            t: f,
            dur,
            fps,
            size: [l.cw, l.ch],
            scale: inner / l.ch.max(1.0),
            w: w as usize,
            h: h as usize,
            off: [edge[0], h as i32 - edge[1]],
            times: &times,
        };
        let line = w as usize * 8;
        let mut out = None;
        let r = {
            let Ok(m) = b.get_mapped_range(..size) else { return src };
            let put = |to: &crate::filmhost::Shared| {
                for (y, from) in m.chunks_exact(row as usize).take(pics.len() * h as usize).enumerate() {
                    to.write(y * line, &from[..line]);
                }
            };
            let take = |from: &crate::filmhost::Shared, at: usize| {
                out = Some(self.gpu.loaded(w, h, WORK, from.read(at, line * h as usize), line as u32));
            };
            films::draw(e, &job, put, take)
        };
        b.unmap();
        self.back = Some(b);
        if let (Err(t), true) = (r, films::exporting()) {
            self.trouble = Some(format!("The plug-in {} did not work: {t}", films::name(e)));
        }
        out.map_or(src, |tex| Rc::new(Rt { view: tex.create_view(&Default::default()), tex, w, h }))
    }
    fn mixed(&mut self, src: &Pic, new: Pic, e: &Effect, f: f64) -> Pic {
        let (k, blend) = strength(e, f);
        self.blended(src, new, k, blend)
    }
    fn blended(&mut self, src: &Pic, new: Pic, k: f64, blend: Blend) -> Pic {
        if Rc::ptr_eq(src, &new) || (k >= 1.0 && blend == Blend::Normal) {
            return new;
        }
        if blend != Blend::Normal {
            return self.over(src, &new, &[Self::whole(src)], blend, k, &[0.0, 0.0, 1.0, 1.0], false);
        }
        let out = self.new_pic(src.w, src.h);
        self.pass("FX_MIX", &out, &[("u_a", Some(&src.view)), ("u_b", Some(&new.view))], &[("u_k", V::F(k))]);
        out
    }
    fn blur(&mut self, src: &Pic, r: f64, px: f64, edge: &[f64; 4]) -> Pic {
        let e = Effect {
            mask: None,
            mask_invert: false,
            id: "".into(),
            kind: "blur".into(),
            enabled: true,
            params: [("r".to_string(), Value::P(r.into()))].into_iter().collect(),
        };
        self.effect(src, &e, 0.0, px, edge, 0.0)
    }

    // ---- one clip ------------------------------------------------------------------
    /// Picture, color and effects of a clip, before it is placed in the frame.
    #[allow(clippy::too_many_arguments)]
    fn layer(&mut self, p: &Project, s: &Sequence, r: &Ref, tw: u32, get: &Pictures, key: &str, opt: &Opts, depth: u32) -> Option<Layer> {
        self.layer_until(p, s, r, tw, get, key, opt, depth, usize::MAX)
    }
    /// The same with the first `upto` effects only, for effects that show other moments.
    #[allow(clippy::too_many_arguments)]
    fn layer_until(
        &mut self,
        p: &Project,
        s: &Sequence,
        r: &Ref,
        tw: u32,
        get: &Pictures,
        key: &str,
        opt: &Opts,
        depth: u32,
        upto: usize,
    ) -> Option<Layer> {
        let (c, f) = (&*r.clip, r.local);
        let (sw, sh) = (s.width as f64, s.height as f64);
        let rs = tw as f64 / sw;
        let fps = s.fps.val();
        let every = effects_of(c, opt);
        let fx = until(c, &every, upto);
        let mut past = |me: &mut Self, e: &Effect, i: usize, t: f64| {
            let n = c.effects.iter().position(|x| x.id == e.id)?;
            let (r, opt) = (Ref { clip: r.clip.clone(), local: t }, Opts { mask_view: None, ..opt.clone() });
            me.layer_until(p, s, &r, tw, get, &past_key(key, e, i), &opt, depth + 1, n).map(|l| l.pic)
        };
        let crop = [&c.tf.crop_l, &c.tf.crop_t, &c.tf.crop_r, &c.tf.crop_b].map(|x| x.at(f) / 100.0);
        let flip = [c.tf.flip_h as u8 as f64, c.tf.flip_v as u8 as f64];
        let hdr = self.hdr as i32;
        let mut l;
        if c.kind == ClipKind::Media {
            let m = p.media_of(c)?.clone();
            let (cw, ch) = content_size(c, Some(&m), p, sw, sh);
            let k = c.tf.scale.at(f) / 100.0 * graphic::grown(s, c, f);
            let need = ((cw * k * c.tf.scale_x.at(f) / 100.0).abs()).max((ch * k * c.tf.scale_y.at(f) / 100.0).abs()) * rs;
            let (pic, mut second) = (None::<Pic>, None::<(Pic, f64)>);
            let mut pic = pic;
            if let Some(q) = &m.sequence_id {
                let q = p.sequences.get(q).filter(|_| depth <= 8)?.clone();
                let (qw, qh) = (q.width as f64, q.height as f64);
                let most = if opt.hq { (7680.0 / qw.max(qh)).clamp(1.0, 4.0) } else { 1.0 };
                let kq = (need / cw.max(ch) * (cw / qw).max(ch / qh)).max(0.05).min(most);
                let (w, h) = (((qw * kq).round() as u32).max(2), ((qh * kq).round() as u32).max(2));
                let at = (p.source_second(c, &m, f, fps) * q.fps.val() + 0.01).floor() as i64;
                let only = if m.kind == MediaKind::Multicam { Which::Angle(c.angle.unwrap_or(0)) } else { Which::All };
                let inner = Opts { no_fx: None, ..opt.clone() };
                pic = Some(self.sequence(p, &q, at, w, h, get, &inner, &format!("{key}/"), only, depth + 1));
            } else if let Some(g) = get.get(key) {
                let (mut w, mut h) = (g.a.width() as f64, g.a.height() as f64);
                if g.rotation % 180 == 90 {
                    (w, h) = (h, w);
                }
                let big = w.max(h);
                let shrink = big / need.max(1.0);
                let by = if opt.hq {
                    let lod = ((shrink / 3.0).log2() - 0.01).ceil().max(0.0);
                    2f64.powf(lod.max(if big > 4608.0 && shrink > 1.4 { 1.0 } else { 0.0 }))
                } else if c.tf.scale.animated() || c.tf.scale_x.animated() || c.tf.scale_y.animated() {
                    // While a clip zooms, its working size changes in steps, or every frame would need new pictures.
                    2f64.powf((shrink.log2() * 4.0 + 0.02).floor() / 4.0).max(1.0)
                } else {
                    shrink.max(1.0)
                };
                let (w, h) = (((w / by).round() as u32).max(1), ((h / by).round() as u32).max(1));
                pic = self.footage(key, &g.a.clone(), g, w, h);
                if let Some((b, mix)) = g.b.clone().filter(|b| b.1 > 0.02) {
                    second = self.footage(&format!("{key}#2"), &b, g, w, h).map(|p| (p, mix));
                }
            }
            let pic = pic?;
            let (w, h) = (pic.w as f64, pic.h as f64);
            let px = h / ch * sh / 1080.0;
            let far = |e: &&Effect| match films::is(e) {
                true => films::reach(e, f, fps, c.dur as f64, [cw, ch]) * h,
                false => room(e, f) * px,
            };
            let pad = every.iter().map(far).fold(0.0, f64::max);
            let pad = pad.ceil().min((h * 0.75).round());
            let rt = self.new_pic((w + 2.0 * pad) as u32, (h + 2.0 * pad) as u32);
            let (rw, rh) = (rt.w as f64, rt.h as f64);
            let edge = [pad / rw, pad / rh, 1.0 - pad / rw, 1.0 - pad / rh];
            let kind = auto_transform(&m);
            let cam = camera(kind);
            let lut = self.lut(p, m.input_lut.as_ref());
            let gm = cam.map_or(SAME, |x| mul(inv3(to_xyz(if self.hdr && lut.is_none() { P2020 } else { P709 })), to_xyz(x.1)));
            let erase = c.erase.as_ref().is_some_and(|e| e.on) && m.sequence_id.is_none();
            let fill = if erase { self.side(&format!("{key}#fill"), get).zip(self.side(&format!("{key}#hole"), get)) } else { None };
            let (lo, hi) = lut.as_ref().map_or(([0.0; 3], [1.0; 3]), |l| (l.1.domain_min, l.1.domain_max));
            self.pass(
                "SOURCE",
                &rt,
                &[
                    ("u_tex", Some(&pic.view)),
                    ("u_tex2", second.as_ref().map(|s| &s.0.view)),
                    ("u_lut", lut.as_ref().map(|l| &l.0)),
                    ("u_fill", fill.as_ref().map(|f| &f.0.view)),
                    ("u_hole", fill.as_ref().map(|f| &f.1.view)),
                ],
                &[
                    ("u_hasFill", V::I(fill.is_some() as i32)),
                    ("u_uv", V::M(&[SAME])),
                    ("u_box", V::L(&edge)),
                    ("u_crop", V::L(&crop)),
                    ("u_radius", V::F(c.tf.radius.at(f) * px)),
                    ("u_size", V::L(&[rw, rh])),
                    ("u_xf", V::I(cam.map_or(0, |x| x.0))),
                    ("u_hdr", V::I(hdr)),
                    ("u_gm", V::M(&[gm])),
                    ("u_tvcode", V::I(cam.is_some_and(|x| x.2 && m.color.range == "tv") as i32)),
                    ("u_lutN", V::I(lut.as_ref().map_or(0, |l| l.1.size as i32))),
                    ("u_dmin", V::L(&lo)),
                    ("u_dmax", V::L(&hi)),
                    ("u_blend", V::F(second.as_ref().map_or(0.0, |s| s.1))),
                    ("u_flip", V::L(&flip)),
                ],
            );
            l = Layer { pic: rt, edge, cw, ch, px };
            if let Some(q) = c.matte.as_ref().filter(|m| m.on)
                && let Some(a) = self.side(&format!("{key}#matte"), get)
            {
                self.cut_out(&mut l, q, &flip, &a);
            }
        } else {
            let big = c.tf.scale.at(f) / 100.0 * graphic::grown(s, c, f);
            let k = rs * if s.graphic { big.clamp(1.0, 4.0) } else { big.clamp(1.0, 2.0) };
            if c.kind == ClipKind::Vector {
                let mut l = self.shapes(c, f, [sw, sh], k, key)?;
                self.process(p, &mut l, c, f, &fx, fps, key, opt, get, true, &mut past);
                return Some(l);
            }
            let (w, h) = (((sw * k).round() as u32).clamp(1, 8192), ((sh * k).round() as u32).clamp(1, 8192));
            let edge = [0.0, 0.0, 1.0, 1.0];
            let px = h as f64 / 1080.0;
            let drawing = match c.kind {
                ClipKind::Solid => {
                    let [r, g, b] = self.color(c.color.as_deref().unwrap_or("#000000"));
                    let rt = self.new_pic(w, h);
                    self.clear(&rt, [r, g, b, 1.0]);
                    l = Layer { pic: rt, edge, cw: sw, ch: sh, px };
                    self.process(p, &mut l, c, f, &fx, fps, key, opt, get, true, &mut past);
                    return Some(l);
                }
                ClipKind::Text => {
                    let t = c.text.as_ref()?;
                    let when = if paint::text_moves(t, f, c.dur) { format!("{f} {}", c.dur) } else { String::new() };
                    self.draw(key, format!("{when} {w} {t:?}"), w, h, |x| paint::title(x, t, sw, sh, k, f, c.dur))
                }
                ClipKind::Shape => {
                    let q = c.shape.as_ref()?;
                    self.draw(key, format!("{w} {q:?}"), w, h, |x| paint::shape_clip(x, q, sw, sh, k))
                }
                _ => return None,
            };
            let rt = self.new_pic(w, h);
            self.pass(
                "SOURCE",
                &rt,
                &[("u_tex", Some(&drawing.view))],
                &[
                    ("u_uv", V::M(&[SAME])),
                    ("u_box", V::L(&edge)),
                    ("u_crop", V::L(&crop)),
                    ("u_size", V::L(&[w as f64, h as f64])),
                    ("u_hdr", V::I(hdr)),
                    ("u_gm", V::M(&[SAME])),
                    ("u_flip", V::L(&flip)),
                ],
            );
            l = Layer { pic: rt, edge, cw: sw, ch: sh, px };
        }
        self.process(p, &mut l, c, f, &fx, fps, key, opt, get, true, &mut past);
        Some(l)
    }
    /// The shapes of a layer. The picture is larger than the frame when they are, because another layer may bring them back into it.
    fn shapes(&mut self, c: &Clip, f: f64, [sw, sh]: [f64; 2], k: f64, key: &str) -> Option<Layer> {
        let v = c.vector.as_ref()?;
        let b = v.bounds(f).unwrap_or_default();
        // In steps, so that the size stays the same for a while.
        let wide = |lo: f64, hi: f64, n: f64| {
            let out = ((-lo).max(hi) / n - 0.5).max(0.0);
            (1.0 + 2.0 * (out * 4.0).ceil() / 4.0).min(5.0)
        };
        let (gw, gh) = (wide(b.x0, b.x1, sw), wide(b.y0, b.y1, sh));
        let k = k.min(8192.0 / (sw * gw)).min(8192.0 / (sh * gh));
        let (w, h) = (((sw * gw * k).round() as u32).max(1), ((sh * gh * k).round() as u32).max(1));
        let when = if v.moves() { f.to_string() } else { String::new() };
        let drawing = self.draw(key, format!("{when} {w} {h} {v:?}"), w, h, |x| {
            crate::vector::draw(x, v, f, k, (w as f64 / 2.0, h as f64 / 2.0));
        });
        let rt = self.new_pic(w, h);
        let (x, y) = ((1.0 - 1.0 / gw) / 2.0, (1.0 - 1.0 / gh) / 2.0);
        let crop = [&c.tf.crop_l, &c.tf.crop_t, &c.tf.crop_r, &c.tf.crop_b].map(|x| x.at(f) / 100.0);
        self.pass(
            "SOURCE",
            &rt,
            &[("u_tex", Some(&drawing.view))],
            &[
                ("u_uv", V::M(&[SAME])),
                ("u_box", V::L(&[0.0, 0.0, 1.0, 1.0])),
                ("u_crop", V::L(&crop)),
                ("u_size", V::L(&[w as f64, h as f64])),
                ("u_hdr", V::I(self.hdr as i32)),
                ("u_gm", V::M(&[SAME])),
                ("u_flip", V::L(&[c.tf.flip_h as u8 as f64, c.tf.flip_v as u8 as f64])),
            ],
        );
        Some(Layer { pic: rt, edge: [x, y, 1.0 - x, 1.0 - y], cw: sw, ch: sh, px: h as f64 / gh / 1080.0 })
    }
    /// Takes the background away, or blurs it.
    fn cut_out(&mut self, l: &mut Layer, m: &Matte, flip: &[f64; 2], matte: &Pic) {
        let mid = (0.5 + m.edge * 0.045).clamp(0.03, 0.97);
        let wd = 0.04 + m.feather / 100.0 * 0.46;
        let lim = [(mid - wd).max(0.0), (mid + wd).min(1.0)];
        let edge = l.edge;
        let src = l.pic.clone();
        let run = |me: &mut Self, mode: i32, bg: Option<&Pic>| {
            let out = me.new_pic(src.w, src.h);
            me.pass(
                "MATTE",
                &out,
                &[("u_tex", Some(&src.view)), ("u_bg", bg.map(|b| &b.view)), ("u_matte", Some(&matte.view))],
                &[("u_box", V::L(&edge)), ("u_flip", V::L(flip)), ("u_lim", V::L(&lim)), ("u_mode", V::I(mode))],
            );
            out
        };
        l.pic = match m.mode {
            MatteMode::Blur => {
                let b = run(self, 1, None);
                let b = self.blur(&b, m.blur, l.px, &edge);
                run(self, 2, Some(&b))
            }
            MatteMode::Person => run(self, 1, None),
            MatteMode::Remove => run(self, 0, None),
        };
    }
    /// Effects, color and masks, in their order. Gives back the mask that cuts the picture when it was not used yet.
    #[allow(clippy::too_many_arguments)]
    fn process(
        &mut self,
        p: &Project,
        l: &mut Layer,
        c: &Clip,
        f: f64,
        fx: &[&Effect],
        fps: f64,
        key: &str,
        opt: &Opts,
        get: &Pictures,
        cut: bool,
        past: &mut dyn FnMut(&mut Self, &Effect, usize, f64) -> Option<Pic>,
    ) -> Option<Pic> {
        let masks = self.mask_set(key, l, c, f, get, opt);
        let pick = |id: &str| masks.get(id).and_then(|m| m.clone());
        let early = |e: &Effect| looks::effect(&e.kind).is_some_and(|d| d.first);
        let mut done = false;
        let mut run = |me: &mut Self, l: &mut Layer, e: &Effect| {
            let old = looks::moments(e, f, fps, c.dur as f64);
            // Other moments are cut out by the mask of their own moment, so this one is too.
            if !old.is_empty()
                && cut
                && !done
                && let Some(m) = pick("#cut")
            {
                me.masked(l, &m);
                done = true;
            }
            let whole = l.pic.clone();
            let when = old.clone();
            let old: Vec<(usize, Pic)> = old
                .into_iter()
                .enumerate()
                .filter_map(|(i, t)| Some((i, if t == f { whole.clone() } else { past(me, e, i, t)? })))
                .collect();
            let new = match looks::effect(&e.kind).and_then(|d| d.past) {
                _ if films::is(e) => me.foreign(l, e, f, fps, c.dur as f64, &when, &old),
                Some(looks::Past::Hold) => old.first().map_or(l.pic.clone(), |o| o.1.clone()),
                _ => me.effect_of(&l.pic, e, f, l.px, &l.edge, f / fps, &old),
            };
            let new = me.mixed(&l.pic, new, e, f);
            me.only(l, new, e.mask.as_ref().and_then(|m| pick(m)), e.mask_invert);
        };
        for e in fx.iter().filter(|e| early(e)) {
            run(self, l, e);
        }
        if let Some(g) = c.grade.as_ref().filter(|g| g.enabled && opt.no_fx.as_ref() != Some(&c.id)) {
            l.pic = self.grade(&l.pic, g, f, p, &l.edge, &masks);
        }
        for e in fx.iter().filter(|e| !early(e)) {
            run(self, l, e);
        }
        if let Some((_, m, bw)) = opt.mask_view.as_ref().filter(|v| v.0 == c.id)
            && let Some(m) = pick(m.as_deref().unwrap_or("all"))
        {
            let o = self.new_pic(l.pic.w, l.pic.h);
            let t = [("u_tex", Some(&l.pic.view)), ("u_mask", Some(&m.view))];
            self.pass("M_VIEW", &o, &t, &[("u_box", V::L(&l.edge)), ("u_bw", V::I(*bw as i32))]);
            l.pic = o;
            return None;
        }
        let m = pick("#cut")?;
        if !cut {
            return Some(m);
        }
        if !done {
            self.masked(l, &m);
        }
        None
    }
    fn masked(&mut self, l: &mut Layer, m: &Pic) {
        let o = self.new_pic(l.pic.w, l.pic.h);
        self.pass("MASK", &o, &[("u_tex", Some(&l.pic.view)), ("u_mask", Some(&m.view))], &[("u_box", V::L(&l.edge))]);
        l.pic = o;
    }
    /// Takes over a changed picture, but only where a mask allows it.
    fn only(&mut self, l: &mut Layer, new: Pic, mask: Option<Pic>, invert: bool) {
        l.pic = self.limited(&l.pic, new, mask, invert, &l.edge);
    }
    fn limited(&mut self, old: &Pic, new: Pic, mask: Option<Pic>, invert: bool, edge: &[f64; 4]) -> Pic {
        let Some(m) = mask.filter(|_| !Rc::ptr_eq(&new, old)) else { return new };
        let o = self.new_pic(old.w, old.h);
        self.pass(
            "M_MIX",
            &o,
            &[("u_a", Some(&old.view)), ("u_b", Some(&new.view)), ("u_mask", Some(&m.view))],
            &[("u_box", V::L(edge)), ("u_inv", V::I(invert as i32))],
        );
        o
    }

    // ---- the frame -----------------------------------------------------------------
    /// Lays a picture over another one. The matrices go from pixels back to the picture.
    fn over(&mut self, back: &Pic, top: &Pic, inv: &[M3], blend: Blend, opacity: f64, edge: &[f64; 4], hq: bool) -> Pic {
        let out = self.new_pic(back.w, back.h);
        let mode = Blend::ALL.iter().position(|b| *b == blend).unwrap_or(0) as i32;
        self.pass(
            "COMP",
            &out,
            &[("u_back", Some(&back.view)), ("u_layer", Some(&top.view))],
            &[
                ("u_blend", V::I(mode)),
                ("u_ns", V::I(inv.len() as i32)),
                ("u_inv", V::M(inv)),
                ("u_opacity", V::F(opacity)),
                ("u_size", V::L(&[back.w as f64, back.h as f64])),
                ("u_box", V::L(edge)),
                ("u_hq", V::I(hq as i32)),
            ],
        );
        out
    }
    fn whole(p: &Pic) -> M3 {
        inv3(zoom(p.w as f64, p.h as f64))
    }
    fn place(&mut self, acc: &Pic, s: &Sequence, l: &Layer, c: &Clip, f: f64, hq: bool) -> Pic {
        let rs = acc.w as f64 / s.width as f64;
        let t = &c.tf;
        let n = if t.motion_blur > 0.0 && graphic::moves(s, c) { 9 } else { 1 };
        let [bx, by, bz, bw] = l.edge;
        let full = [1.0 / (bz - bx), 0.0, -bx / (bz - bx), 0.0, 1.0 / (bw - by), -by / (bw - by), 0.0, 0.0, 1.0];
        let inv: Vec<M3> = (0..n)
            .map(|i| {
                let f = if n > 1 { f + (i as f64 / 8.0 - 0.5) * t.motion_blur / 100.0 } else { f };
                let m = graphic::stand(s, c, f, l.cw, l.ch);
                inv3(mul(mul(zoom(rs, rs), m), full))
            })
            .collect();
        let o = (t.opacity.at(f) / 100.0).clamp(0.0, 1.0);
        self.over(acc, &l.pic, &inv, c.blend, o, &[0.0, 0.0, 1.0, 1.0], hq && n == 1)
    }
    /// Effects of an adjustment layer. When they show other moments, everything below is drawn again for them.
    #[allow(clippy::too_many_arguments)]
    fn look_back(
        &mut self,
        p: &Project,
        s: &Sequence,
        l: &mut Layer,
        c: &Clip,
        f: f64,
        fx: &[&Effect],
        fps: f64,
        key: &str,
        opt: &Opts,
        get: &Pictures,
        depth: u32,
        below: Which,
    ) -> Option<Pic> {
        let (w, h) = (l.pic.w, l.pic.h);
        let mut past = |me: &mut Self, e: &Effect, i: usize, t: f64| {
            if depth > 8 {
                return None;
            }
            let n = c.effects.iter().position(|x| x.id == e.id)?;
            let (key, opt) = (past_key(key, e, i), Opts { mask_view: None, ..opt.clone() });
            let pic = me.sequence(p, s, c.start + t as i64, w, h, get, &opt, &format!("{key}/"), below, depth + 1);
            let mut l = Layer { pic, edge: [0.0, 0.0, 1.0, 1.0], cw: s.width as f64, ch: s.height as f64, px: h as f64 / 1080.0 };
            let fx: Vec<&Effect> =
                until(c, fx, n).into_iter().filter(|e| looks::effect(&e.kind).is_none_or(|d| d.past.is_none())).collect();
            me.process(p, &mut l, c, t, &fx, fps, &key, &opt, get, false, &mut |_, _, _, _| None);
            Some(l.pic)
        };
        self.process(p, l, c, f, fx, fps, key, opt, get, false, &mut past)
    }
    /// Fills the bars beside a clip with a large, soft version of itself.
    fn backfill(&mut self, acc: &Pic, s: &Sequence, l: &Layer, e: &Effect, f: f64) -> Pic {
        let d = looks::effect("bars").unwrap();
        let q = |k: &str| d.params.iter().find(|q| q.k == k).map_or(0.0, |q| number(e.params.get(k), &q.def, f));
        let (w, h) = ((acc.w as f64 / 4.0).round().max(1.0), (acc.h as f64 / 4.0).round().max(1.0));
        let (sw, sh) = (s.width as f64, s.height as f64);
        let k = (sw / l.cw).max(sh / l.ch) * q("z") / 100.0;
        let m = mul(zoom(w / sw, w / sw), mul(shift(sw / 2.0, sh / 2.0), mul(zoom(l.cw * k, l.ch * k), shift(-0.5, -0.5))));
        let z = self.blank(w as u32, h as u32);
        let a = self.over(&z, &l.pic, &[inv3(m)], Blend::Normal, 1.0, &l.edge, false);
        let b = self.blur(&a, q("r"), h / 1080.0, &[0.0, 0.0, 1.0, 1.0]);
        let dark = self.new_pic(b.w, b.h);
        self.pass("dim", &dark, &[("u_tex", Some(&b.view))], &[("u_d", V::F(q("dim") / 100.0))]);
        let (k, blend) = strength(e, f);
        self.over(acc, &dark, &[Self::whole(acc)], blend, k, &[0.0, 0.0, 1.0, 1.0], false)
    }
    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        acc: Pic,
        p: &Project,
        s: &Sequence,
        r: &Ref,
        blend: bool,
        get: &Pictures,
        prefix: &str,
        opt: &Opts,
        depth: u32,
        below: Which,
    ) -> Pic {
        let c = &*r.clip;
        let key = format!("{prefix}{}", c.id);
        if c.kind == ClipKind::Adjustment {
            let mut l =
                Layer { pic: acc.clone(), edge: [0.0, 0.0, 1.0, 1.0], cw: s.width as f64, ch: s.height as f64, px: acc.h as f64 / 1080.0 };
            let (every, fps) = (effects_of(c, opt), s.fps.val());
            let m = self.look_back(p, s, &mut l, c, r.local, &every, fps, &key, opt, get, depth, below);
            let o = self.new_pic(acc.w, acc.h);
            self.pass(
                "MIXM",
                &o,
                &[("u_a", Some(&acc.view)), ("u_b", Some(&l.pic.view)), ("u_mask", m.as_ref().map(|m| &m.view))],
                &[("u_hasMask", V::I(m.is_some() as i32)), ("u_opacity", V::F((c.tf.opacity.at(r.local) / 100.0).clamp(0.0, 1.0)))],
            );
            return o;
        }
        if let Some(w) = c.window.as_ref().filter(|_| depth <= 8) {
            // Both are drawn alone first.
            let z = self.blank(acc.w, acc.h);
            let own = Arc::new(Clip { window: None, blend: Blend::Normal, ..c.clone() });
            let top = self.put(z.clone(), p, s, &Ref { clip: own, local: r.local }, false, get, prefix, opt, depth + 1, below);
            let f = c.start + r.local as i64;
            let hole = match p.window(s, c, f).cloned() {
                Some(x) => {
                    let r = Ref { local: (f - x.start) as f64, clip: x };
                    self.put(z, p, s, &r, false, get, prefix, opt, depth + 1, below)
                }
                None => z,
            };
            let o = self.new_pic(acc.w, acc.h);
            let how = Through::ALL.iter().position(|h| *h == w.how).unwrap_or(0) as i32;
            self.pass("THROUGH", &o, &[("u_tex", Some(&top.view)), ("u_mask", Some(&hole.view))], &[("u_how", V::I(how))]);
            let blend = if blend { c.blend } else { Blend::Normal };
            return self.over(&acc, &o, &[Self::whole(&acc)], blend, 1.0, &[0.0, 0.0, 1.0, 1.0], false);
        }
        let Some(l) = self.layer(p, s, r, acc.w, get, &key, opt, depth) else { return acc };
        let mut acc = acc;
        if let Some(e) = c.effects.iter().find(|e| e.kind == "bars" && e.enabled && opt.no_fx.as_ref() != Some(&c.id)) {
            acc = self.backfill(&acc, s, &l, e, r.local);
        }
        if blend || c.blend == Blend::Normal {
            return self.place(&acc, s, &l, c, r.local, opt.hq);
        }
        let plain = Clip { blend: Blend::Normal, ..c.clone() };
        self.place(&acc, s, &l, &plain, r.local, opt.hq)
    }
    #[allow(clippy::too_many_arguments)]
    fn sequence(
        &mut self,
        p: &Project,
        s: &Sequence,
        frame: i64,
        w: u32,
        h: u32,
        get: &Pictures,
        opt: &Opts,
        prefix: &str,
        only: Which,
        depth: u32,
    ) -> Pic {
        let mut acc = self.blank(w, h);
        for (row, t) in s.visible(only).into_iter().enumerate() {
            let below = only.below(row);
            let (x, u, a, b) = match t.view(frame) {
                None => continue,
                Some(View::Clip(l)) => {
                    acc = self.put(acc, p, s, &l, true, get, prefix, opt, depth, below);
                    continue;
                }
                Some(View::Trans { x, p, a, b }) => (x, p, a, b),
            };
            let blend = b.as_ref().or(a.as_ref()).map_or(Blend::Normal, |l| l.clip.blend);
            let [a, b] = [a, b].map(|side| {
                let z = self.blank(w, h);
                match side {
                    Some(l) => self.put(z, p, s, &l, false, get, prefix, opt, depth, below),
                    None => z,
                }
            });
            let d = looks::transition(&x.kind);
            let set: Vec<(String, Vec<f64>)> = d
                .params
                .iter()
                .map(|q| {
                    let v = x.params.get(&q.k);
                    let v =
                        if q.kind == looks::PKind::Color { self.color(&text_of(v, &q.def)).to_vec() } else { vec![number(v, &q.def, 0.0)] };
                    (format!("u_{}", q.k), v)
                })
                .collect();
            let mut set: Vec<(&str, V)> = set.iter().map(|(k, v)| (k.as_str(), V::L(v))).collect();
            set.extend([("u_p", V::F(u)), ("u_ratio", V::F(w as f64 / h as f64)), ("u_time", V::F(frame as f64 / s.fps.val()))]);
            let o = self.new_pic(w, h);
            self.pass(&format!("tr-{}", d.kind), &o, &[("u_a_", Some(&a.view)), ("u_b_", Some(&b.view))], &set);
            acc = self.over(&acc, &o, &[Self::whole(&acc)], blend, 1.0, &[0.0, 0.0, 1.0, 1.0], false);
        }
        if only == Which::All && !opt.no_captions {
            for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Caption && !t.muted) {
                let (Some(style), Some(c)) = (&t.caption, t.clip_at(frame)) else { continue };
                let Some(text) = &c.text else { continue };
                let fps = s.fps.val();
                let (sec, dur) = ((frame - c.start) as f64 / fps, c.dur as f64 / fps);
                let words = c.words.as_deref().unwrap_or(&[]);
                let k = w as f64 / s.width as f64;
                // The look only changes with the word that is spoken, unless it moves.
                let word = words.iter().rposition(|w| sec >= w.t0 - 0.02).map_or(-1, |i| i as i64);
                let still = !paint::caption_moves(style, words, sec, dur);
                let sig = format!("{} {w} {word} {:?} {:?} {style:?}", if still { -1 } else { frame }, text.text, words);
                let (sw, sh) = (s.width as f64, s.height as f64);
                let mut pic = self.draw(&format!("{prefix}{}#cap", t.id), sig, w, h, |x| {
                    paint::caption(x, style, &text.text, Some(words), sw, sh, k, sec, dur);
                });
                if self.hdr {
                    let o = self.new_pic(w, h);
                    self.pass(
                        "SOURCE",
                        &o,
                        &[("u_tex", Some(&pic.view))],
                        &[
                            ("u_uv", V::M(&[SAME])),
                            ("u_box", V::L(&[0.0, 0.0, 1.0, 1.0])),
                            ("u_size", V::L(&[w as f64, h as f64])),
                            ("u_hdr", V::I(1)),
                            ("u_gm", V::M(&[SAME])),
                        ],
                    );
                    pic = o;
                }
                acc = self.over(&acc, &pic, &[Self::whole(&acc)], Blend::Normal, 1.0, &[0.0, 0.0, 1.0, 1.0], false);
            }
        }
        acc
    }
    /// Draws a frame of a sequence. The result still has its transparency.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, p: &Project, s: &Sequence, f: i64, w: u32, h: u32, get: &Pictures, opt: &Opts, only: Which) -> Pic {
        self.hdr = s.hdr;
        self.tick += 1;
        self.trouble = None;
        if self.tick % 30 == 0 {
            let old = self.tick.saturating_sub(90);
            self.planes.retain(|_, p| p.used > old);
            self.drawn.retain(|_, p| p.used > old);
            self.scaled.retain(|_, p| p.used > old);
        }
        self.sequence(p, s, f, w, h, get, opt, "", only, 0)
    }
    /// The finished picture on its background. `map` fits HDR to a normal screen, `check` shows transparency as a pattern.
    pub fn finish(&mut self, pic: &Pic, to: &Texture, bg: &str, map: bool, check: bool) {
        let to = Rc::new(Rt { view: to.create_view(&Default::default()), tex: to.clone(), w: to.width(), h: to.height() });
        let hdr = self.hdr;
        let set = [("u_bg", V::L(&rgb(bg))), ("u_map", V::I((map && hdr) as i32)), ("u_check", V::I(check as i32))];
        self.pass("flat", &to, &[("u_tex", Some(&pic.view))], &set);
    }
    /// The finished picture with its transparency, for exports that keep it.
    pub fn finish_alpha(&mut self, pic: &Pic, to: &Texture, straight: bool) {
        let to = Rc::new(Rt { view: to.create_view(&Default::default()), tex: to.clone(), w: to.width(), h: to.height() });
        self.pass("OUTRGBA", &to, &[("u_tex", Some(&pic.view))], &[("u_straight", V::I(straight as i32))]);
    }
}
fn which(s: &Secondary) -> String {
    s.mask.as_deref().unwrap_or("all").to_string()
}
fn effects_of<'a>(c: &'a Clip, opt: &Opts) -> Vec<&'a Effect> {
    if opt.no_fx.as_ref() == Some(&c.id) {
        return vec![];
    }
    let shown =
        |e: &&Effect| e.enabled && looks::effect(&e.kind).is_some_and(|d| !d.passes.is_empty() || d.past.is_some() || d.plug.is_some());
    c.effects.iter().filter(shown).collect()
}
/// The effects that come before number `upto` of the clip. Keying always comes first, wherever it is in the list.
fn until<'a>(c: &'a Clip, fx: &[&'a Effect], upto: usize) -> Vec<&'a Effect> {
    let before = |e: &&&Effect| {
        looks::effect(&e.kind).is_some_and(|d| d.first) || c.effects.iter().position(|x| x.id == e.id).is_some_and(|i| i < upto)
    };
    fx.iter().filter(before).copied().collect()
}
/// How much of an effect is seen, from 0 to 1, and how it is blended.
pub fn strength(e: &Effect, f: f64) -> (f64, Blend) {
    let k = number(e.params.get(looks::MIX), &looks::Def::Num(100.0), f) / 100.0;
    let blend = match e.params.get(looks::BLEND) {
        Some(Value::Text(t)) => Blend::of(t),
        _ => Blend::Normal,
    };
    (k.clamp(0.0, 1.0), blend)
}
/// The value of a setting at a frame, or its usual value.
pub fn number(v: Option<&Value>, def: &looks::Def, f: f64) -> f64 {
    match (v, def) {
        (Some(Value::P(p)), _) => p.at(f),
        (Some(Value::Bool(b)), _) | (None, looks::Def::Bool(b)) => *b as u8 as f64,
        (Some(Value::Text(t)), _) => t.parse().unwrap_or(0.0),
        (None, looks::Def::Num(n)) => *n,
        (None, looks::Def::Text(_)) => 0.0,
    }
}
pub fn text_of(v: Option<&Value>, def: &looks::Def) -> String {
    match (v, def) {
        (Some(Value::Text(t)), _) => t.clone(),
        (_, looks::Def::Text(t)) => t.clone(),
        _ => "#000000".into(),
    }
}
/// How far an effect reaches beyond the picture.
fn room(e: &Effect, f: f64) -> f64 {
    let Some(d) = looks::effect(&e.kind) else { return 0.0 };
    let q = |k: &str| d.params.iter().find(|q| q.k == k).map_or(0.0, |q| number(e.params.get(k), &q.def, f));
    match e.kind.as_str() {
        "glow" => q("r"),
        "shadow" => q("r") * 1.3 + q("dist"),
        "outline" => q("w") + 2.0,
        "corner" => ["x0", "y0", "x1", "y1", "x2", "y2", "x3", "y3"].iter().map(|k| q(k).abs()).fold(0.0, f64::max) * 10.8,
        "wave" => q("a"),
        "echo" => q("n") * q("dx").abs().max(q("dy").abs()),
        _ => d.reach.iter().map(|(k, by)| q(k).abs() * by).sum(),
    }
}
