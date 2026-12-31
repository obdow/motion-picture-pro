//! Sound effects. The formulas are the ones of version 1. Everything runs at 48 kHz in stereo.
use crate::model::{AudioFx, Id};
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, LazyLock};

pub const SR: f64 = 48000.0;
pub fn db(v: f64) -> f64 {
    10f64.powf(v / 20.0)
}
pub fn to_db(v: f64) -> f64 {
    20.0 * v.max(1e-9).log10()
}
/// How fast a level follows, for a time in milliseconds.
fn co(ms: f64) -> f64 {
    (-1.0 / (ms.max(0.05) * 0.001 * SR)).exp()
}
/// The settings of an effect. A missing one has its usual value.
pub struct Set<'a> {
    pub fx: &'a AudioFx,
    /// The frames that this piece of sound goes from and to, counted like the keyframes.
    pub from: f64,
    pub to: f64,
}
impl Set<'_> {
    fn get(&self, k: &str) -> f64 {
        self.fx.params.get(k).map(|p| p.at(self.from)).filter(|v| v.is_finite()).unwrap_or_else(|| usual(&self.fx.kind, k))
    }
}
pub fn usual(kind: &str, k: &str) -> f64 {
    let d = crate::looks::LOOKS.audio_fx.iter().find(|d| d.kind == kind).and_then(|d| d.params.iter().find(|p| p.k == k));
    match d.map(|d| &d.def) {
        Some(crate::looks::Def::Num(v)) => *v,
        _ => 0.0,
    }
}
/// One effect at work.
pub trait Proc: Send {
    /// By how many samples it delays the sound.
    fn lat(&self) -> usize {
        0
    }
    fn set(&mut self, s: &Set);
    fn run(&mut self, l: &mut [f32], r: &mut [f32]);
    /// Where the next piece of sound lies, in samples of the sequence.
    fn place(&mut self, _at: i64) {}
}
/// Which effects a chain belongs to, and where its next piece of sound lies.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    /// The clip, track or sequence.
    pub owner: &'a str,
    /// The first frame of the piece, counted like the keyframes, and how many frames a sample has.
    pub frame: f64,
    pub per: f64,
    pub len: usize,
    /// Wait for plug-ins, instead of starting without them. For exports.
    pub patient: bool,
}

#[derive(Clone, Copy)]
enum Shape {
    LowCut,
    HighCut,
    Low,
    High,
    Peak,
}
#[derive(Clone, Default)]
pub struct Biquad {
    c: [f64; 5],
    z: [f64; 4],
    on: bool,
}
impl Biquad {
    fn set(&mut self, k: Shape, f: f64, g: f64, q: f64) {
        let a = 10f64.powf(g / 40.0);
        let w = TAU * f.clamp(5.0, SR * 0.49) / SR;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        let r = 2.0 * a.sqrt() * al;
        let (b0, b1, b2, a0, a1, a2) = match k {
            Shape::LowCut => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
            Shape::HighCut => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
            Shape::Peak => (1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a),
            Shape::Low => (
                a * (a + 1.0 - (a - 1.0) * c + r),
                2.0 * a * (a - 1.0 - (a + 1.0) * c),
                a * (a + 1.0 - (a - 1.0) * c - r),
                a + 1.0 + (a - 1.0) * c + r,
                -2.0 * (a - 1.0 + (a + 1.0) * c),
                a + 1.0 + (a - 1.0) * c - r,
            ),
            Shape::High => (
                a * (a + 1.0 + (a - 1.0) * c + r),
                -2.0 * a * (a - 1.0 + (a + 1.0) * c),
                a * (a + 1.0 + (a - 1.0) * c - r),
                a + 1.0 - (a - 1.0) * c + r,
                2.0 * (a - 1.0 - (a + 1.0) * c),
                a + 1.0 - (a - 1.0) * c - r,
            ),
        };
        self.c = [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
        self.on = true;
    }
    fn run(&mut self, x: &mut [f32], ch: usize) {
        if !self.on {
            return;
        }
        let [b0, b1, b2, a1, a2] = self.c;
        let (mut p, mut q) = (self.z[ch * 2], self.z[ch * 2 + 1]);
        for x in x {
            let v = *x as f64;
            let y = b0 * v + p;
            p = b1 * v - a1 * y + q;
            q = b2 * v - a2 * y;
            *x = y as f32;
        }
        self.z[ch * 2] = if p.abs() < 1e-18 { 0.0 } else { p };
        self.z[ch * 2 + 1] = if q.abs() < 1e-18 { 0.0 } else { q };
    }
    fn mag(&self, f: f64) -> f64 {
        if !self.on {
            return 1.0;
        }
        let w = TAU * f / SR;
        let ((s, c), (s2, c2)) = (w.sin_cos(), (2.0 * w).sin_cos());
        let [b0, b1, b2, a1, a2] = self.c;
        let n = (b0 + b1 * c + b2 * c2).hypot(b1 * s + b2 * s2);
        n / (1.0 + a1 * c + a2 * c2).hypot(a1 * s + a2 * s2)
    }
}
#[derive(Default)]
pub struct Eq([Biquad; 6]);
impl Eq {
    /// How much a frequency is raised, for the curve in the interface.
    pub fn response(fx: &AudioFx, t: f64, f: impl Iterator<Item = f64>) -> Vec<f64> {
        let mut e = Eq::default();
        e.set(&Set { fx, from: t, to: t });
        f.map(|f| e.0.iter().map(|q| q.mag(f)).product()).collect()
    }
}
impl Proc for Eq {
    fn set(&mut self, p: &Set) {
        self.0.iter_mut().for_each(|b| b.on = false);
        let g = |k| p.get(k);
        let b = &mut self.0;
        if g("hp") > 12.0 {
            b[0].set(Shape::LowCut, g("hp"), 0.0, 0.707);
        }
        if g("lsg") != 0.0 {
            b[1].set(Shape::Low, g("lsf"), g("lsg"), 0.707);
        }
        if g("p1g") != 0.0 {
            b[2].set(Shape::Peak, g("p1f"), g("p1g"), g("p1q"));
        }
        if g("p2g") != 0.0 {
            b[3].set(Shape::Peak, g("p2f"), g("p2g"), g("p2q"));
        }
        if g("hsg") != 0.0 {
            b[4].set(Shape::High, g("hsf"), g("hsg"), 0.707);
        }
        if g("lp") < 21500.0 {
            b[5].set(Shape::HighCut, g("lp"), 0.0, 0.707);
        }
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        for q in &mut self.0 {
            q.run(l, 0);
            q.run(r, 1);
        }
    }
}
fn peak(l: f32, r: f32) -> f64 {
    l.abs().max(r.abs()) as f64
}
#[derive(Default)]
struct Comp {
    e: f64,
    /// threshold, ratio, knee, make-up, attack, release
    p: [f64; 6],
}
impl Proc for Comp {
    fn set(&mut self, p: &Set) {
        self.p = ["threshold", "ratio", "knee", "makeup", "attack", "release"].map(|k| p.get(k));
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let [t, ratio, knee, makeup, at, re] = self.p;
        let (a, b, k, m) = (co(at), co(re), 1.0 - 1.0 / ratio.max(1.0), db(makeup));
        for (l, r) in l.iter_mut().zip(r) {
            let o = to_db(peak(*l, *r)) - t;
            let g = if knee > 0.0 && o.abs() < knee / 2.0 {
                k * (o + knee / 2.0).powi(2) / (2.0 * knee)
            } else if o > 0.0 {
                k * o
            } else {
                0.0
            };
            let c = if g > self.e { a } else { b };
            self.e = c * self.e + (1.0 - c) * g;
            let v = (db(-self.e) * m) as f32;
            *l *= v;
            *r *= v;
        }
    }
}
struct Gate {
    g: f64,
    env: f64,
    hold: u32,
    /// threshold, range, attack, release
    p: [f64; 4],
}
impl Proc for Gate {
    fn set(&mut self, p: &Set) {
        self.p = ["threshold", "range", "attack", "release"].map(|k| p.get(k));
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let (t, f, a, b, er) = (db(self.p[0]), db(-self.p[1]), co(self.p[2]), co(self.p[3]), co(12.0));
        for (l, r) in l.iter_mut().zip(r) {
            self.env = peak(*l, *r).max(self.env * er);
            if self.env > t {
                self.hold = (SR * 0.06) as u32;
            } else {
                self.hold = self.hold.saturating_sub(1);
            }
            let to = if self.hold > 0 { 1.0 } else { f };
            let c = if to > self.g { a } else { b };
            self.g = c * self.g + (1.0 - c) * to;
            *l *= self.g as f32;
            *r *= self.g as f32;
        }
    }
}
#[derive(Default)]
struct DeEss {
    h: Biquad,
    e: f64,
    t: f64,
    most: f64,
    a: Vec<f32>,
    b: Vec<f32>,
}
impl Proc for DeEss {
    fn set(&mut self, p: &Set) {
        self.t = p.get("threshold");
        self.most = p.get("amount").max(0.0);
        self.h.set(Shape::LowCut, p.get("freq"), 0.0, 0.707);
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.a.clear();
        self.a.extend_from_slice(l);
        self.b.clear();
        self.b.extend_from_slice(r);
        self.h.run(&mut self.a, 0);
        self.h.run(&mut self.b, 1);
        let (a, b) = (co(1.0), co(60.0));
        for i in 0..l.len() {
            let g = (to_db(peak(self.a[i], self.b[i])) - self.t).clamp(0.0, self.most);
            let k = if g > self.e { a } else { b };
            self.e = k * self.e + (1.0 - k) * g;
            let c = (1.0 - db(-self.e)) as f32;
            l[i] -= self.a[i] * c;
            r[i] -= self.b[i] * c;
        }
    }
}
const AHEAD: usize = 240;
/// Looks 5 ms ahead, so a loud moment is turned down before it arrives.
pub struct Limiter {
    bl: [f64; AHEAD],
    br: [f64; AHEAD],
    pk: [f64; AHEAD],
    i: usize,
    g: f64,
    ceiling: f64,
    drive: f64,
    release: f64,
}
impl Limiter {
    pub fn new(ceiling: f64, release: f64, drive: f64) -> Self {
        Limiter { bl: [0.0; AHEAD], br: [0.0; AHEAD], pk: [0.0; AHEAD], i: 0, g: 1.0, ceiling, drive, release }
    }
}
impl Proc for Limiter {
    fn lat(&self) -> usize {
        AHEAD
    }
    fn set(&mut self, p: &Set) {
        (self.ceiling, self.drive, self.release) = (p.get("ceiling"), p.get("drive"), p.get("release"));
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let (c, d, b) = (db(self.ceiling), db(self.drive), co(self.release));
        let most = |p: &[f64]| p.iter().copied().fold(0.0, f64::max);
        let mut need = most(&self.pk);
        for (l, r) in l.iter_mut().zip(r) {
            let (x, y, k) = (*l as f64 * d, *r as f64 * d, self.i);
            let a = x.abs().max(y.abs());
            let old = std::mem::replace(&mut self.pk[k], a);
            let ol = std::mem::replace(&mut self.bl[k], x);
            let or = std::mem::replace(&mut self.br[k], y);
            if a >= need {
                need = a;
            } else if old >= need {
                need = most(&self.pk);
            }
            self.i = (k + 1) % AHEAD;
            let t = if need > c { c / need } else { 1.0 };
            self.g = if t < self.g { t.max(self.g - (1.0 - t) / 200.0 * 1.6) } else { b * self.g + (1.0 - b) * t };
            let v = ol.abs().max(or.abs());
            let f = if v * self.g > c { c / v } else { self.g };
            *l = (ol * f) as f32;
            *r = (or * f) as f32;
        }
    }
}
struct Comb {
    b: Vec<f32>,
    i: usize,
    s: f32,
}
struct Reverb {
    combs: [Vec<Comb>; 2],
    passes: [Vec<Comb>; 2],
    /// size, damping, mix
    p: [f64; 3],
}
impl Reverb {
    fn new() -> Self {
        let line = |x: usize| Comb { b: vec![0.0; (x as f64 * SR / 44100.0).round() as usize], i: 0, s: 0.0 };
        let make = |l: &[usize]| [0, 23].map(|o| l.iter().map(|x| line(x + o)).collect());
        Reverb { combs: make(&[1557, 1617, 1491, 1422, 1277, 1356, 1188, 1116]), passes: make(&[225, 556, 441, 341]), p: [0.0; 3] }
    }
}
impl Proc for Reverb {
    fn set(&mut self, p: &Set) {
        self.p = ["size", "damp", "mix"].map(|k| p.get(k) / 100.0);
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let fb = (0.7 + self.p[0] * 0.28) as f32;
        let d = (self.p[1] * 0.6) as f32;
        let m = self.p[2] as f32;
        for (l, r) in l.iter_mut().zip(r) {
            let x = (*l + *r) * 0.015;
            let mut o = [0f32; 2];
            for ((o, combs), passes) in o.iter_mut().zip(&mut self.combs).zip(&mut self.passes) {
                let mut y = 0.0;
                for c in combs {
                    let v = c.b[c.i];
                    y += v;
                    c.s = v * (1.0 - d) + c.s * d;
                    c.b[c.i] = x + c.s * fb + 1e-20;
                    c.i = if c.i + 1 == c.b.len() { 0 } else { c.i + 1 };
                }
                for a in passes {
                    let v = a.b[a.i];
                    let u = v - y;
                    a.b[a.i] = y + v * 0.5;
                    y = u;
                    a.i = if a.i + 1 == a.b.len() { 0 } else { a.i + 1 };
                }
                *o = y;
            }
            *l = *l * (1.0 - m * 0.6) + o[0] * m * 3.0;
            *r = *r * (1.0 - m * 0.6) + o[1] * m * 3.0;
        }
    }
}
struct Echo {
    l: Vec<f32>,
    r: Vec<f32>,
    i: usize,
    /// time in ms, feedback, mix
    p: [f64; 3],
    /// The time in samples that it has now. It glides to a new one, like tape that runs faster for a moment.
    d: Option<f64>,
}
impl Proc for Echo {
    fn set(&mut self, p: &Set) {
        self.p = ["time", "feedback", "mix"].map(|k| p.get(k));
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = self.l.len();
        let to = (self.p[0] / 1000.0 * SR).clamp(2.0, n as f64 - 2.0);
        let mut d = self.d.unwrap_or(to);
        let (f, m) = ((self.p[1] / 100.0) as f32, (self.p[2] / 100.0) as f32);
        for (l, r) in l.iter_mut().zip(r) {
            let left = to - d;
            d = if left.abs() < 1e-4 { to } else { d + (left * 0.002).clamp(-0.5, 0.5) };
            let (whole, part) = (d as usize, d.fract() as f32);
            let (j, k) = ((self.i + n - whole) % n, (self.i + n - whole - 1) % n);
            let read = |x: &[f32]| x[j] * (1.0 - part) + x[k] * part;
            let (a, b) = (read(&self.l), read(&self.r));
            self.l[self.i] = *l + a * f;
            self.r[self.i] = *r + b * f;
            *l += a * m;
            *r += b * m;
            self.i = (self.i + 1) % n;
        }
        self.d = Some(d);
    }
}
/// Two readers that fade into each other.
struct Pitch {
    l: Vec<f32>,
    r: Vec<f32>,
    i: usize,
    ph: f64,
    k: f64,
}
impl Proc for Pitch {
    fn lat(&self) -> usize {
        1024
    }
    fn set(&mut self, p: &Set) {
        self.k = 2f64.powf(p.get("semi") / 12.0);
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        const W: f64 = 2048.0;
        let inc = (1.0 - self.k) / W;
        let plain = (self.k - 1.0).abs() < 1e-4;
        for (l, r) in l.iter_mut().zip(r) {
            let i = self.i;
            self.l[i] = *l;
            self.r[i] = *r;
            let a = self.ph;
            let b = (a + 0.5) % 1.0;
            let ga = (PI * a).sin().powi(2);
            let read = |b: &[f32], d: f64| {
                let x = i as f64 - d + 16384.0;
                let j = x as usize;
                let f = x - j as f64;
                b[j & 8191] as f64 * (1.0 - f) + b[(j + 1) & 8191] as f64 * f
            };
            let get = |x: &[f32]| {
                if plain { x[(i + 8192 - 1024) & 8191] } else { (read(x, a * W + 1.0) * ga + read(x, b * W + 1.0) * (1.0 - ga)) as f32 }
            };
            (*l, *r) = (get(&self.l), get(&self.r));
            self.ph = (a + inc + 1.0) % 1.0;
            self.i = (i + 1) & 8191;
        }
    }
}

// ---- noise reduction ---------------------------------------------------------------
pub struct Fft {
    n: usize,
    c: Vec<f64>,
    s: Vec<f64>,
    rv: Vec<u32>,
}
impl Fft {
    pub fn new(n: usize) -> Self {
        let b = n.trailing_zeros();
        let a = |i: usize| TAU * i as f64 / n as f64;
        Fft {
            n,
            c: (0..n / 2).map(|i| a(i).cos()).collect(),
            s: (0..n / 2).map(|i| a(i).sin()).collect(),
            rv: (0..n as u32).map(|i| i.reverse_bits() >> (32 - b)).collect(),
        }
    }
    pub fn run(&self, re: &mut [f64], im: &mut [f64], inverse: bool) {
        let n = self.n;
        for i in 0..n {
            let j = self.rv[i] as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let (h, st) = (size / 2, n / size);
            for (re, im) in re.chunks_exact_mut(size).zip(im.chunks_exact_mut(size)) {
                let ((ra, rb), (ia, ib)) = (re.split_at_mut(h), im.split_at_mut(h));
                for j in 0..h {
                    let w = self.c[j * st];
                    let v = if inverse { self.s[j * st] } else { -self.s[j * st] };
                    let xr = rb[j] * w - ib[j] * v;
                    let xi = rb[j] * v + ib[j] * w;
                    rb[j] = ra[j] - xr;
                    ib[j] = ia[j] - xi;
                    ra[j] += xr;
                    ia[j] += xi;
                }
            }
            size *= 2;
        }
        if inverse {
            re.iter_mut().chain(im).for_each(|x| *x /= n as f64);
        }
    }
}
const N: usize = 2048;
const HOP: usize = 512;
const H: usize = N / 2;
static FFT: LazyLock<Fft> = LazyLock::new(|| Fft::new(N));
static WIN: LazyLock<Vec<f64>> = LazyLock::new(|| (0..N).map(|i| (0.5 - 0.5 * (TAU * i as f64 / N as f64).cos()).sqrt()).collect());
/// What the noise of a recording sounds like, learned from its quietest moments. Each piece has 2048 samples.
pub fn noise_print(pieces: impl Iterator<Item = Vec<f32>>) -> Vec<f64> {
    let mut all: Vec<(f64, Vec<f64>)> = vec![];
    for f in pieces {
        if f.iter().map(|x| x.abs()).sum::<f32>() < 1e-4 {
            continue;
        }
        let mut re: Vec<f64> = f.iter().zip(&*WIN).map(|(x, w)| *x as f64 * w).collect();
        let mut im = vec![0.0; N];
        FFT.run(&mut re, &mut im, false);
        let p: Vec<f64> = (0..=H).map(|i| re[i] * re[i] + im[i] * im[i]).collect();
        all.push((p.iter().sum(), p));
    }
    let mut o = vec![0.0; H + 1];
    if all.is_empty() {
        return o;
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let q = ((all.len() as f64 * 0.12).ceil() as usize).max(1);
    for (_, p) in &all[..q] {
        o.iter_mut().zip(p).for_each(|(o, p)| *o += p / q as f64);
    }
    o
}
struct Denoise {
    print: Option<Arc<Vec<f64>>>,
    il: Vec<f64>,
    ir: Vec<f64>,
    ol: Vec<f64>,
    or: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
    g: Vec<f64>,
    low: Vec<f64>,
    sm: Vec<f64>,
    k: usize,
    first: bool,
    amount: f64,
    sens: f64,
}
impl Denoise {
    fn new(print: Option<Arc<Vec<f64>>>) -> Self {
        let z = || vec![0.0; N];
        Denoise {
            print,
            il: z(),
            ir: z(),
            ol: z(),
            or: z(),
            re: z(),
            im: z(),
            g: vec![1.0; H + 1],
            low: vec![1e9; H + 1],
            sm: vec![0.0; H + 1],
            k: 0,
            first: true,
            amount: 0.0,
            sens: 1.0,
        }
    }
    fn frame(&mut self) {
        let (re, im) = (&mut self.re, &mut self.im);
        for i in 0..N {
            re[i] = self.il[i] * WIN[i];
            im[i] = self.ir[i] * WIN[i];
        }
        FFT.run(re, im, false);
        let floor = db(-self.amount);
        for i in 0..=H {
            let j = (N - i) % N;
            let pw = (re[i] * re[i] + im[i] * im[i] + re[j] * re[j] + im[j] * im[j]) / 4.0;
            self.sm[i] = if self.first { pw } else { self.sm[i] * 0.6 + pw * 0.4 };
            let nz = match &self.print {
                Some(p) => p[i],
                None => {
                    self.low[i] = (self.low[i] * 1.006).min(self.sm[i]);
                    self.low[i] * 2.2
                }
            };
            let t = floor.max(1.0 - self.sens * (nz / (self.sm[i] + 1e-12)).sqrt());
            let g = &mut self.g[i];
            *g = if t > *g { *g * 0.35 + t * 0.65 } else { *g * 0.82 + t * 0.18 };
        }
        self.first = false;
        let mut a = self.g[0];
        for i in 0..=H {
            let b = self.g[i];
            let c = if i < H { self.g[i + 1] } else { b };
            let v = (a + 2.0 * b + c) / 4.0;
            a = b;
            re[i] *= v;
            im[i] *= v;
            if i > 0 && i < H {
                re[N - i] *= v;
                im[N - i] *= v;
            }
        }
        FFT.run(re, im, true);
        for i in 0..N {
            self.ol[i] += re[i] * WIN[i] / 2.0;
            self.or[i] += im[i] * WIN[i] / 2.0;
        }
    }
}
impl Proc for Denoise {
    fn lat(&self) -> usize {
        N
    }
    fn set(&mut self, p: &Set) {
        (self.amount, self.sens) = (p.get("amount"), p.get("sens"));
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (l, r) in l.iter_mut().zip(r) {
            let p = N - HOP + self.k;
            self.il[p] = *l as f64;
            self.ir[p] = *r as f64;
            *l = self.ol[self.k] as f32;
            *r = self.or[self.k] as f32;
            self.k += 1;
            if self.k == HOP {
                self.k = 0;
                for o in [&mut self.ol, &mut self.or] {
                    o.copy_within(HOP.., 0);
                    o[N - HOP..].fill(0.0);
                }
                self.frame();
                self.il.copy_within(HOP.., 0);
                self.ir.copy_within(HOP.., 0);
            }
        }
    }
}

// ---- effects in a row --------------------------------------------------------------
fn make(f: &AudioFx, print: &Option<Arc<Vec<f64>>>, at: Place) -> Option<Box<dyn Proc>> {
    let long = || vec![0.0; SR as usize * 2];
    Some(match f.kind.as_str() {
        "vst3" => Box::new(crate::plugs::Plugged::new(f, at.owner, at.patient)?),
        "denoise" => Box::new(Denoise::new(print.clone())),
        "gate" => Box::new(Gate { g: 1.0, env: 0.0, hold: 0, p: [0.0; 4] }),
        "eq" => Box::new(Eq::default()),
        "deess" => Box::new(DeEss::default()),
        "comp" => Box::new(Comp::default()),
        "reverb" => Box::new(Reverb::new()),
        "delay" => Box::new(Echo { l: long(), r: long(), i: 0, p: [0.0; 3], d: None }),
        "pitch" => Box::new(Pitch { l: vec![0.0; 8192], r: vec![0.0; 8192], i: 0, ph: 0.0, k: 1.0 }),
        "limiter" => Box::new(Limiter::new(-1.0, 80.0, 0.0)),
        _ => return None,
    })
}
const STEP: usize = 8;
#[derive(Default)]
pub struct Chain {
    now: Vec<AudioFx>,
    /// The effects at work, with their number in the list.
    procs: Vec<(usize, Box<dyn Proc>)>,
    print: Option<Arc<Vec<f64>>>,
    pub lat: usize,
    /// How far plug-ins had come when they were looked at last.
    seen: u64,
    started: bool,
    /// The frame of the next sound for each effect whose settings move, and how many frames a sample has.
    moving: Vec<Option<f64>>,
    per: f64,
}
impl Chain {
    pub fn new(print: Option<Arc<Vec<f64>>>) -> Self {
        Chain { print, ..Default::default() }
    }
    pub fn is_empty(&self) -> bool {
        self.procs.is_empty()
    }
    /// Takes over changed settings. True when effects came or went, so the sound starts anew.
    /// `at` is where the sound leaves the chain. Every effect gets its settings of the moment when the sound reaches it.
    pub fn sync(&mut self, fx: &[AudioFx], at: Place) -> bool {
        let seen = crate::plugs::seen();
        let news = seen != self.seen && fx.iter().any(|f| f.plug.is_some());
        self.seen = seen;
        let new = fx != self.now;
        let who = |l: &[AudioFx]| -> Vec<(Id, String, Option<String>)> {
            let on = l.iter().filter(|f| f.enabled);
            on.map(|f| (f.id.clone(), f.kind.clone(), f.plug.as_ref().map(|p| p.uid.clone()))).collect()
        };
        let mut changed = false;
        if new && (!self.started || who(fx) != who(&self.now)) || news && self.lat != self.procs.iter().map(|p| p.1.lat()).sum::<usize>() {
            // The old ones go first, so that plug-ins at work can be used again.
            self.procs.clear();
            self.procs = fx.iter().enumerate().filter(|f| f.1.enabled).filter_map(|(i, f)| Some((i, make(f, &self.print, at)?))).collect();
            changed = true;
        }
        let mut late: usize = self.procs.iter().map(|p| p.1.lat()).sum();
        self.lat = late;
        self.per = at.per;
        self.moving.clear();
        for (i, p) in &mut self.procs {
            let f = &fx[*i];
            let moves = f.params.values().any(|p| p.animated());
            let from = at.frame + late as f64 * at.per;
            // Plug-ins get the way of a setting within the piece, and follow it by themselves.
            self.moving.push((moves && f.plug.is_none()).then_some(from));
            if changed || new || news || moves {
                p.set(&Set { fx: f, from, to: from + at.len as f64 * at.per });
            }
            late -= p.lat();
        }
        if new {
            self.now = fx.to_vec();
        }
        self.started = true;
        changed
    }
    pub fn run(&mut self, l: &mut [f32], r: &mut [f32], at: i64) {
        for ((i, p), m) in self.procs.iter_mut().zip(&self.moving) {
            p.place(at);
            let (Some(from), Some(fx)) = (m, self.now.get(*i)) else {
                p.run(l, r);
                continue;
            };
            // In steps so small that nobody hears them.
            for (k, (l, r)) in l.chunks_mut(STEP).zip(r.chunks_mut(STEP)).enumerate() {
                let from = from + (k * STEP) as f64 * self.per;
                p.set(&Set { fx, from, to: from + STEP as f64 * self.per });
                p.run(l, r);
            }
        }
    }
}

/// Loudness as television and streaming services measure it (ITU-R BS.1770).
pub struct Loudness {
    a: Biquad,
    b: Biquad,
    acc: f64,
    n: usize,
    q: Vec<f64>,
    blocks: Vec<f64>,
    /// The loudness of the last three seconds, for every tenth of a second.
    pub shorts: Vec<f32>,
    pub peak: f32,
    x: Vec<f32>,
    y: Vec<f32>,
}
impl Default for Loudness {
    fn default() -> Self {
        let f = |c| Biquad { c, z: [0.0; 4], on: true };
        Loudness {
            a: f([1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585]),
            b: f([1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]),
            acc: 0.0,
            n: 0,
            q: vec![],
            blocks: vec![],
            shorts: vec![],
            peak: 0.0,
            x: vec![],
            y: vec![],
        }
    }
}
impl Loudness {
    pub fn push(&mut self, l: &[f32], r: &[f32]) {
        self.peak = l.iter().chain(r).fold(self.peak, |m, x| m.max(x.abs()));
        self.x.clear();
        self.x.extend_from_slice(l);
        self.y.clear();
        self.y.extend_from_slice(r);
        for f in [&mut self.a, &mut self.b] {
            f.run(&mut self.x, 0);
            f.run(&mut self.y, 1);
        }
        for (x, y) in self.x.iter().zip(&self.y) {
            self.acc += (*x as f64).powi(2) + (*y as f64).powi(2);
            self.n += 1;
            if self.n == 4800 {
                self.q.push(self.acc / 4800.0);
                (self.acc, self.n) = (0.0, 0);
                if let [.., a, b, c, d] = self.q[..] {
                    self.blocks.push((a + b + c + d) / 4.0);
                    self.q.drain(..self.q.len() - 3);
                    // Before three seconds have passed, the number says nothing.
                    if self.blocks.len() >= 27 {
                        self.shorts.push(self.short() as f32);
                    }
                }
            }
        }
    }
    fn lufs(p: f64) -> f64 {
        -0.691 + 10.0 * (p + 1e-12).log10()
    }
    fn mean(b: &[f64]) -> f64 {
        if b.is_empty() { -70.0 } else { Self::lufs(b.iter().sum::<f64>() / b.len() as f64) }
    }
    pub fn momentary(&self) -> f64 {
        Self::mean(&self.blocks[self.blocks.len().saturating_sub(1)..])
    }
    pub fn short(&self) -> f64 {
        Self::mean(&self.blocks[self.blocks.len().saturating_sub(27)..])
    }
    pub fn integrated(&self) -> f64 {
        let over = |t: f64| self.blocks.iter().copied().filter(|b| Self::lufs(*b) > t).collect::<Vec<_>>();
        let g = Self::mean(&over(-70.0));
        if g <= -70.0 { -70.0 } else { Self::mean(&over((g - 10.0).max(-70.0))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sine(f: f64, a: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| ((TAU * f * i as f64 / SR).sin() * a) as f32).collect()
    }
    fn fx(kind: &str, p: &[(&str, f64)]) -> AudioFx {
        AudioFx {
            id: "x".into(),
            kind: kind.into(),
            enabled: true,
            params: p.iter().map(|(k, v)| (k.to_string(), (*v).into())).collect(),
            plug: None,
        }
    }
    const AT: Place = Place { owner: "", frame: 0.0, per: 0.0, len: 1024, patient: false };
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
    #[test]
    fn loudness_of_a_known_tone() {
        // By definition, a 1 kHz tone at -23 dBFS in both channels measures -23 LUFS.
        let s = sine(997.0, db(-23.0), 480000);
        let mut l = Loudness::default();
        s.chunks(1024).for_each(|c| l.push(c, c));
        assert!((l.integrated() + 23.0).abs() < 0.1, "{}", l.integrated());
        assert!((l.short() + 23.0).abs() < 0.1);
    }
    #[test]
    fn the_limiter_never_lets_a_peak_through() {
        let mut x: Vec<f32> = sine(220.0, 0.4, 48000);
        x[20000..20400].iter_mut().for_each(|v| *v *= 6.0);
        x[30000] = 3.0;
        let mut y = x.clone();
        let mut c = Chain::default();
        c.sync(&[fx("limiter", &[("ceiling", -1.0), ("release", 80.0), ("drive", 3.0)])], AT);
        assert_eq!(c.lat, 240);
        for (a, b) in x.chunks_mut(777).zip(y.chunks_mut(777)) {
            c.run(a, b, 0);
        }
        assert!(x.iter().all(|v| v.abs() as f64 <= db(-1.0) + 1e-6));
        assert!(rms(&x[..10000]) > 0.3);
    }
    #[test]
    fn noise_goes_and_the_tone_stays() {
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8388608.0 - 1.0
        };
        let n = 48000 * 3;
        let mut x: Vec<f32> = (0..n).map(|_| noise() * 0.02).collect();
        for (i, v) in sine(440.0, 0.3, n / 2).into_iter().enumerate() {
            x[n / 2 + i] += v;
        }
        let print = noise_print(x[..n / 2].chunks_exact(2048).map(|c| c.to_vec()));
        let before = rms(&x[20000..60000]);
        let mut y = x.clone();
        let mut c = Chain::new(Some(Arc::new(print)));
        c.sync(&[fx("denoise", &[("amount", 20.0)])], AT);
        c.run(&mut x, &mut y, 0);
        assert!(rms(&x[20000..60000]) < before * 0.25, "quiet part {} of {before}", rms(&x[20000..60000]));
        assert!((rms(&x[100000..140000]) - 0.3 / 2f64.sqrt()).abs() < 0.02);
    }
    #[test]
    fn effects_stay_finite_with_any_setting() {
        for d in &crate::looks::LOOKS.audio_fx {
            for pick in [0, 1, 2] {
                let p: Vec<(&str, f64)> = d.params.iter().map(|q| (q.k.as_str(), [q.min, q.max, usual(&d.kind, &q.k)][pick])).collect();
                let mut x = sine(300.0, 0.9, 24000);
                let mut y = sine(5000.0, 0.9, 24000);
                let mut c = Chain::default();
                c.sync(&[fx(&d.kind, &p)], AT);
                for (a, b) in x.chunks_mut(1024).zip(y.chunks_mut(1024)) {
                    c.run(a, b, 0);
                }
                assert!(x.iter().chain(&y).all(|v| v.is_finite() && v.abs() < 200.0), "{} {pick}", d.name);
            }
        }
    }
}
