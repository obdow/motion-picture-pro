//! Turns finished frames into bytes for the encoder: on the graphics chip, and on the processor when the chip gets it wrong.
//! Some pictures of every export are compared, because a driver can return wrong ones without an error.
use crate::gpu::{Gpu, WORK};
use crate::media::Res;
use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use eframe::wgpu::*;
use half::f16;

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
/// The error when the graphics chip and the processor disagree.
pub const WRONG: &str = "The graphics driver returned wrong pictures";

/// The share of samples that may be clearly off.
const ALLOWED: f64 = 0.005;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Pk {
    bg: [f32; 4],
    w: u32,
    h: u32,
    words: u32,
    start: u32,
    second: u32,
    seed: u32,
    rows: u32,
    pad: u32,
}
/// One of the programs that a format needs, and where its bytes go.
struct Part {
    pipe: ComputePipeline,
    words: u32,
    rows: u32,
    start: u32,
    second: u32,
}
struct Chip {
    group: BindGroupLayout,
    parts: Vec<Part>,
    store: Buffer,
}
pub struct Packer {
    gpu: Gpu,
    shape: Shape,
    tone: Tone,
    /// Nothing when the processor does the work.
    chip: Option<Chip>,
    n: u32,
}
/// A picture on its way back from the graphics chip.
pub struct Packed {
    buf: Buffer,
    ready: Receiver<bool>,
    /// The unpacked picture, when the processor packs it or compares.
    raw: Option<(Buffer, Receiver<bool>)>,
    chip: bool,
    seed: u32,
    shape: Shape,
    tone: Tone,
    gpu: Gpu,
}
fn row_of(w: u32) -> u32 {
    (w * 8).next_multiple_of(256)
}
impl Chip {
    fn new(gpu: &Gpu, s: Shape, tone: Tone) -> Self {
        let d = &gpu.device;
        let store = d.create_buffer(&BufferDescriptor {
            label: Some("pack"),
            size: s.bytes(),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let entry = |binding, ty| BindGroupLayoutEntry { binding, visibility: ShaderStages::COMPUTE, ty, count: None };
        let buffer = |ty| BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let group = d.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("pack"),
            entries: &[
                entry(0, buffer(BufferBindingType::Uniform)),
                entry(1, BindingType::Sampler(SamplerBindingType::Filtering)),
                entry(
                    2,
                    BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(3, buffer(BufferBindingType::Storage { read_only: false })),
            ],
        });
        let layout = d.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("pack"),
            bind_group_layouts: &[Some(&group)],
            ..Default::default()
        });
        let module = d.create_shader_module(ShaderModuleDescriptor {
            label: Some("pack"),
            source: ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("pack.wgsl")).into()),
        });
        let part = |id: u32, words: u32, rows: u32, start: u32, second: u32| {
            let c = [("PART", id), ("BITS", s.bits), ("SX", s.sub[0]), ("SY", s.sub[1]), ("ALPHA", s.alpha as u32), ("MAP", tone.map)];
            let pipe = d.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("pack"),
                layout: Some(&layout),
                module: &module,
                entry_point: Some("pack"),
                compilation_options: PipelineCompilationOptions { constants: &c.map(|(k, v)| (k, v as f64)), ..Default::default() },
                cache: None,
            });
            Part { pipe, words, rows, start, second }
        };
        let row = s.stride() * s.sample() as u32 / 4;
        let y = row * s.h;
        let (cr, ch) = (row / s.sub[0], s.h / s.sub[1]);
        let mut parts = match s.kind {
            Planes::Rgba => vec![part(4, row, s.h, 0, 0)],
            Planes::Separate => vec![part(0, row, s.h, 0, 0), part(1, cr, ch, y, y + cr * ch)],
            Planes::Paired => vec![part(0, row, s.h, 0, 0), part(2, row, ch, y, 0)],
        };
        if s.alpha && s.kind != Planes::Rgba {
            parts.push(part(3, row, s.h, y + 2 * cr * ch, 0));
        }
        Self { group, parts, store }
    }
}
impl Packer {
    pub fn new(gpu: Gpu, shape: Shape, tone: Tone, chip: bool) -> Self {
        let chip = chip.then(|| Chip::new(&gpu, shape, tone));
        Self { gpu, shape, tone, chip, n: 0 }
    }
    fn back(&self, size: u64) -> Buffer {
        self.gpu.device.create_buffer(&BufferDescriptor {
            label: Some("readback"),
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    fn raw(&self) -> Buffer {
        self.back(row_of(self.shape.w) as u64 * self.shape.h as u64)
    }
    pub fn buffer(&self) -> Buffer {
        if self.chip.is_some() { self.back(self.shape.bytes()) } else { self.raw() }
    }
    /// Starts to pack a picture. `compare` lets the processor do the same.
    pub fn pack(&mut self, frame: &Texture, buf: Buffer, compare: bool) -> Packed {
        let (g, s, seed) = (&self.gpu, self.shape, self.n % 64);
        self.n += 1;
        debug_assert!(frame.format() == WORK && (frame.width(), frame.height()) == (s.w, s.h));
        let mut e = g.device.create_command_encoder(&Default::default());
        let copy = |e: &mut CommandEncoder, buffer: &Buffer| {
            let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_of(s.w)), rows_per_image: None };
            e.copy_texture_to_buffer(frame.as_image_copy(), TexelCopyBufferInfo { buffer, layout }, frame.size());
        };
        let mut raw = None;
        if let Some(c) = &self.chip {
            let view = frame.create_view(&Default::default());
            let groups: Vec<_> = c
                .parts
                .iter()
                .map(|p| {
                    let u = g.uniform(&Pk {
                        bg: [self.tone.bg[0], self.tone.bg[1], self.tone.bg[2], 1.0],
                        w: s.w,
                        h: s.h,
                        words: p.words,
                        start: p.start,
                        second: p.second,
                        seed,
                        rows: p.rows,
                        pad: 0,
                    });
                    let r = [
                        u.as_entire_binding(),
                        BindingResource::Sampler(&g.p.linear),
                        BindingResource::TextureView(&view),
                        c.store.as_entire_binding(),
                    ];
                    g.device.create_bind_group(&BindGroupDescriptor {
                        label: None,
                        layout: &c.group,
                        entries: &std::array::from_fn::<_, 4, _>(|i| BindGroupEntry { binding: i as u32, resource: r[i].clone() }),
                    })
                })
                .collect();
            {
                let mut pass = e.begin_compute_pass(&Default::default());
                for (p, b) in c.parts.iter().zip(&groups) {
                    pass.set_pipeline(&p.pipe);
                    pass.set_bind_group(0, b, &[]);
                    pass.dispatch_workgroups(p.words.div_ceil(8), p.rows.div_ceil(8), 1);
                }
            }
            e.copy_buffer_to_buffer(&c.store, 0, &buf, 0, s.bytes());
            if compare {
                let b = self.raw();
                copy(&mut e, &b);
                raw = Some(b);
            }
        } else {
            copy(&mut e, &buf);
        }
        g.queue.submit([e.finish()]);
        let ask = |b: &Buffer| {
            let (tx, ready) = bounded(1);
            b.map_async(MapMode::Read, .., move |r| _ = tx.send(r.is_ok()));
            ready
        };
        let ready = ask(&buf);
        let raw = raw.map(|b| {
            let r = ask(&b);
            (b, r)
        });
        Packed { buf, ready, raw, chip: self.chip.is_some(), seed, shape: s, tone: self.tone, gpu: g.clone() }
    }
}
impl Packed {
    fn wait(&self, ready: &Receiver<bool>) -> Res<()> {
        loop {
            self.gpu.device.poll(PollType::Poll).map_err(|_| "The graphics driver stopped")?;
            match ready.recv_timeout(std::time::Duration::from_micros(300)) {
                Ok(true) => return Ok(()),
                Ok(false) => return Err("The graphics driver stopped during the export".into()),
                Err(RecvTimeoutError::Disconnected) => return Err("The graphics driver stopped".into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    /// How far the graphics chip and the processor are apart: the largest difference, and the share that is clearly off.
    pub fn compare(&self) -> Res<Option<(u32, f64)>> {
        let Some((raw, ready)) = &self.raw else { return Ok(None) };
        self.wait(&self.ready)?;
        self.wait(ready)?;
        let want = {
            let m = raw.get_mapped_range(..).map_err(|e| e.to_string())?;
            on_processor(&self.shape, &self.tone, self.seed, &m)
        };
        let got = self.buf.get_mapped_range(..).map_err(|e| e.to_string())?;
        Ok(Some(apart(&self.shape, &got, &want)))
    }
    /// Waits for the graphics chip, then lends the bytes.
    pub fn with<T>(self, f: impl FnOnce(&[u8]) -> T) -> Res<(T, Buffer)> {
        // The last digit differs often, because chips round in their own way.
        match self.compare()? {
            Some((_, off)) if off > ALLOWED => return Err(WRONG.into()),
            Some(_) => {}
            None => self.wait(&self.ready)?,
        }
        let r = {
            let m = self.buf.get_mapped_range(..).map_err(|e| e.to_string())?;
            if self.chip { f(&m) } else { f(&on_processor(&self.shape, &self.tone, self.seed, &m)) }
        };
        self.buf.unmap();
        Ok((r, self.buf))
    }
}
fn apart(s: &Shape, a: &[u8], b: &[u8]) -> (u32, f64) {
    let (mut most, mut off, n) = (0, 0usize, a.len() / s.sample());
    let mut see = |a: u32, b: u32, fine: u32| {
        most = most.max(a.abs_diff(b));
        off += (a.abs_diff(b) > fine) as usize;
    };
    if s.sample() == 1 {
        a.iter().zip(b).for_each(|(a, b)| see(*a as u32, *b as u32, 3));
    } else {
        let v = |x: &[u8]| match s.bits {
            16 => u16::from_be_bytes([x[0], x[1]]) as u32,
            11 => (u16::from_le_bytes([x[0], x[1]]) >> 6) as u32,
            _ => u16::from_le_bytes([x[0], x[1]]) as u32,
        };
        let fine = if s.bits == 16 { 771 } else { 12 };
        a.chunks_exact(2).zip(b.chunks_exact(2)).for_each(|(a, b)| see(v(a), v(b), fine));
    }
    (most, off as f64 / n.max(1) as f64)
}

// ---- the same on the processor. Keep the formulas equal to pack.wgsl and common.wgsl. ----
type C = [f32; 3];
const Y20: C = [0.2627, 0.678, 0.0593];
fn dot(a: C, b: C) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn hash(x: f32, y: f32) -> f32 {
    let mut q = [x, y, x].map(|v| (v * 0.1031).fract());
    let d = dot(q, [q[1] + 33.33, q[2] + 33.33, q[0] + 33.33]);
    q = q.map(|v| v + d);
    ((q[0] + q[1]) * q[2]).fract()
}
fn light(c: C) -> C {
    let e = c.map(|x| {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.5 { x * x / 3.0 } else { (((x - 0.55991073) / 0.17883277).exp() + 0.28466892) / 12.0 }
    });
    let k = dot(e, Y20).max(1e-5).powf(0.2);
    e.map(|v| v * k)
}
fn knee(c: C) -> C {
    let (m, k) = (c[0].max(c[1]).max(c[2]), 0.6);
    if m <= k {
        return c.map(|v| v.max(0.0));
    }
    let t = k + (1.0 - k) * (1.0 - (-(m - k) / (1.0 - k)).exp());
    let w = ((m - 1.0) / 6.0).clamp(0.0, 0.7);
    c.map(|v| (v * t / m * (1.0 - w) + t * w).max(0.0))
}
fn mapped(c: C, map: u32) -> C {
    match map {
        1 => {
            let l = light(c).map(|v| v * 1000.0 / 203.0);
            let m = [[1.660491, -0.587641, -0.07285], [-0.12455, 1.1329, -0.008349], [-0.018151, -0.100579, 1.11873]];
            knee(m.map(|r| dot(r, l))).map(|v| v.powf(1.0 / 2.2))
        }
        3 => light(c).map(|v| {
            let p = (v * 0.1).clamp(0.0, 1.0).powf(0.1593017578125);
            ((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p)).powf(78.84375)
        }),
        _ => c,
    }
}
/// Packs one picture. `px` has four half floats per pixel, and rows that start at multiples of 256 bytes.
fn on_processor(s: &Shape, tone: &Tone, seed: u32, px: &[u8]) -> Vec<u8> {
    let (w, h, row, b) = (s.w as usize, s.h as usize, row_of(s.w) as usize, s.sample());
    let texel = |x: usize, y: usize| -> [f32; 4] {
        let at = y * row + x * 8;
        std::array::from_fn(|i| f16::from_le_bytes([px[at + i * 2], px[at + i * 2 + 1]]).to_f32())
    };
    let done = |c: [f32; 4]| -> [f32; 4] {
        let a = c[3];
        let v = std::array::from_fn(|i| match s.alpha {
            true if a > 0.0 => c[i] / a.max(1e-6),
            true => 0.0,
            false => c[i] + tone.bg[i] * (1.0 - a),
        });
        let v = mapped(v, tone.map).map(|v| v.clamp(0.0, 1.0));
        [v[0], v[1], v[2], if s.alpha { a.clamp(0.0, 1.0) } else { 1.0 }]
    };
    let wide = tone.map >= 2;
    let luma = |c: C| dot(c, if wide { Y20 } else { [0.2126, 0.7152, 0.0722] });
    let whole = |v: f32, x: f32, y: f32| -> u16 {
        let d = hash(x + seed as f32 * 17.0, y + seed as f32 * 31.0) - 0.5;
        match s.bits {
            8 => (v + d * 0.9 + 0.5).floor().clamp(0.0, 255.0) as u16,
            n => ((v * 4.0 + d + 0.5).floor().clamp(0.0, 1023.0) as u16) << if n == 11 { 6 } else { 0 },
        }
    };
    let put = |o: &mut [u8], i: usize, v: u16| {
        if b == 1 {
            o[i] = v as u8
        } else {
            o[i * 2..i * 2 + 2].copy_from_slice(&if s.bits == 16 { v.to_be_bytes() } else { v.to_le_bytes() })
        }
    };
    let color = |x: usize, y: usize| -> [u16; 2] {
        // The mean of the pixels that share this color, softened sideways when the width is halved.
        let col = |x: usize| -> C {
            let (y0, y1) = (y * s.sub[1] as usize, y * s.sub[1] as usize + s.sub[1] as usize - 1);
            let (l, r) = if s.sub[0] == 2 { ((x).saturating_sub(1), x.min(w - 1)) } else { (x, x) };
            let c = [texel(l, y0), texel(r, y0), texel(l, y1), texel(r, y1)];
            let c = done(std::array::from_fn(|i| (c[0][i] + c[1][i] + c[2][i] + c[3][i]) / 4.0));
            [c[0], c[1], c[2]]
        };
        let r = if s.sub[0] == 2 {
            let (a, b) = (col(x * 2), col(x * 2 + 1));
            std::array::from_fn(|i| (a[i] + b[i]) / 2.0)
        } else {
            col(x)
        };
        let (l, at) = (luma(r), (x as f32, y as f32 + 8192.0));
        [
            whole(128.0 + 224.0 * (r[2] - l) / if wide { 1.8814 } else { 1.8556 }, at.0, at.1),
            whole(128.0 + 224.0 * (r[0] - l) / if wide { 1.4746 } else { 1.5748 }, at.0 + 4096.0, at.1),
        ]
    };
    let mut out = vec![0u8; s.bytes() as usize];
    let step = s.stride() as usize * b;
    let (cw, ch) = (w / s.sub[0] as usize, h / s.sub[1] as usize);
    // Every plane is a list of rows, and the processor's cores share them.
    let rows = |to: &mut [u8], step: usize, f: &(dyn Fn(usize, &mut [u8]) + Sync)| {
        let n = std::thread::available_parallelism().map_or(2, |n| n.get());
        let some = (to.len() / step).div_ceil(n).max(1);
        std::thread::scope(|sc| {
            for (i, part) in to.chunks_mut(some * step).enumerate() {
                sc.spawn(move || part.chunks_mut(step).enumerate().for_each(|(y, r)| f(i * some + y, r)));
            }
        });
    };
    if s.kind == Planes::Rgba {
        rows(&mut out, step, &|y, r| {
            for x in 0..w {
                let c = done(texel(x, y));
                (0..4).for_each(|i| put(r, x * 4 + i, (c[i] * if s.bits == 16 { 65535.0 } else { 255.0 } + 0.5) as u16));
            }
        });
        return out;
    }
    let (ys, rest) = out.split_at_mut(step * h);
    rows(ys, step, &|y, r| {
        for x in 0..w {
            let c = done(texel(x, y));
            put(r, x, whole(16.0 + 219.0 * luma([c[0], c[1], c[2]]), x as f32, y as f32));
        }
    });
    let one = step / s.sub[0] as usize;
    let (cs, alpha) = rest.split_at_mut(one * ch * 2);
    if s.kind == Planes::Paired {
        rows(cs, step, &|y, r| (0..cw).for_each(|x| color(x, y).into_iter().enumerate().for_each(|(i, v)| put(r, x * 2 + i, v))));
    } else {
        let (u, v) = cs.split_at_mut(one * ch);
        rows(u, one, &|y, r| (0..cw).for_each(|x| put(r, x, color(x, y)[0])));
        rows(v, one, &|y, r| (0..cw).for_each(|x| put(r, x, color(x, y)[1])));
    }
    if s.alpha {
        rows(alpha, step, &|y, r| {
            (0..w).for_each(|x| put(r, x, (done(texel(x, y))[3] * if b == 2 { 1023.0 } else { 255.0 } + 0.5) as u16))
        });
    }
    out
}

/// Packs a test picture both ways in every format, and says how far apart they are. For --selftest.
pub fn check(gpu: &Gpu, say: &mut dyn FnMut(String, bool, String)) {
    let (w, h) = (320u32, 180u32);
    let size = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let t = gpu.device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: WORK,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut l: Vec<(Shape, u32)> = vec![];
    for bits in [8, 10] {
        for sub in [[2, 2], [2, 1], [1, 1]] {
            l.push((Shape { w, h, sub, kind: Planes::Separate, bits, alpha: false }, 0));
        }
    }
    let s = l[0].0;
    l.push((Shape { sub: [1, 1], bits: 10, alpha: true, ..s }, 0));
    l.push((Shape { kind: Planes::Paired, ..s }, 0));
    l.push((Shape { kind: Planes::Paired, bits: 11, ..s }, 0));
    l.push((Shape { kind: Planes::Rgba, sub: [1, 1], alpha: true, ..s }, 0));
    l.push((Shape { kind: Planes::Rgba, sub: [1, 1], alpha: true, bits: 16, ..s }, 0));
    l.extend([(s, 1), (Shape { bits: 10, ..s }, 2), (Shape { kind: Planes::Paired, bits: 11, ..s }, 3)]);
    for (s, map) in l {
        let started = std::time::Instant::now();
        let mut p = Packer::new(gpu.clone(), s, Tone { bg: [0.2, 0.4, 0.1], map }, true);
        let mut worst = (0, 0.0f64);
        let mut bad = None;
        let mut buf = p.buffer();
        // Two different pictures, so that an old one that comes back is noticed.
        for n in 0..2u32 {
            let px: Vec<u8> = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                    let a = if s.alpha { 0.25 + 0.75 * v } else { 1.0 };
                    let c = if n == 0 { [u, v, 1.0 - u] } else { [v, 1.0 - u, ((x / 8 + y / 8) % 2) as f32] };
                    [c[0] * a, c[1] * a, c[2] * a, a].map(|v| f16::from_f32(v).to_le_bytes())
                })
                .flatten()
                .collect();
            let layout = TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: None };
            gpu.queue.write_texture(t.as_image_copy(), &px, layout, size);
            let x = p.pack(&t, buf, true);
            match x.compare() {
                Ok(Some((most, off))) => worst = (worst.0.max(most), worst.1.max(off)),
                r => bad = Some(format!("{r:?}")),
            }
            x.buf.unmap();
            buf = x.buf;
        }
        let name = format!("Packing {:?} {:?} {} bits{}, colors {map}", s.kind, s.sub, s.bits, if s.alpha { " alpha" } else { "" });
        let more = bad.clone().unwrap_or(format!(
            "at most {} off, {:.3} % clearly, {} ms",
            worst.0,
            worst.1 * 100.0,
            started.elapsed().as_millis()
        ));
        say(name, bad.is_none() && worst.1 <= ALLOWED, more);
    }
}
