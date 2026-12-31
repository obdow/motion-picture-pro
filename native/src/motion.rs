//! How a picture moves from one frame to the next, and what is made with it: steady footage and frames in between.
//! Movement is searched in small gray pictures. The footage itself is only moved, with all its bits.
use crate::media::cstr;
use crate::model::Media;
use crate::work::{Res, Task, ffmpeg, quiet};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

/// A small gray picture, from 0 to 255.
#[derive(Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}
impl Gray {
    fn half(&self) -> Gray {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            let (a, b) = (&self.v[y * 2 * self.w..], &self.v[(y * 2 + 1) * self.w..]);
            v.extend((0..w).map(|x| (a[x * 2] + a[x * 2 + 1] + b[x * 2] + b[x * 2 + 1]) * 0.25));
        }
        Gray { w, h, v }
    }
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (i, j) = ((x as usize).min(self.w - 2), (y as usize).min(self.h - 2));
        let (fx, fy, o) = (x - i as f32, y - j as f32, j * self.w + i);
        let (a, b) = (&self.v[o..o + 2], &self.v[o + self.w..o + self.w + 2]);
        (a[0] + (a[1] - a[0]) * fx) * (1.0 - fy) + (b[0] + (b[1] - b[0]) * fx) * fy
    }
}
/// The same picture in halves of its size, and how it changes across and down.
pub struct Levels(Vec<(Gray, Vec<[f32; 2]>)>);
impl Levels {
    pub fn new(g: Gray) -> Self {
        let mut l = vec![];
        let mut g = Some(g);
        while let Some(p) = g {
            let (w, h) = (p.w, p.h);
            let mut d = vec![[0f32; 2]; w * h];
            for y in 0..h {
                let (up, down) = (y.saturating_sub(1) * w, (y + 1).min(h - 1) * w);
                for x in 0..w {
                    let (a, b) = (x.saturating_sub(1), (x + 1).min(w - 1));
                    d[y * w + x] = [(p.v[y * w + b] - p.v[y * w + a]) * 0.5, (p.v[down + x] - p.v[up + x]) * 0.5];
                }
            }
            g = (w.min(h) >= 48).then(|| p.half());
            l.push((p, d));
        }
        Levels(l)
    }
    fn top(&self) -> &Gray {
        &self.0[0].0
    }
}
/// For every pixel, how far it moves.
pub struct Flow {
    pub w: usize,
    pub h: usize,
    pub v: Vec<[f32; 2]>,
}
impl Flow {
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (i, j) = ((x as usize).min(self.w - 2), (y as usize).min(self.h - 2));
        let (fx, fy, o) = (x - i as f32, y - j as f32, j * self.w + i);
        let l = |a: f32, b: f32, c: f32, d: f32| (a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy;
        let (a, b, c, d) = (self.v[o], self.v[o + 1], self.v[o + self.w], self.v[o + self.w + 1]);
        [l(a[0], b[0], c[0], d[0]), l(a[1], b[1], c[1], d[1])]
    }
}
/// Cuts work into rows for all cores but one.
fn rows<T: Send>(v: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).max(1);
    let count = v.len() / row;
    let part = count.div_ceil(n * 2).max(1);
    let list = std::sync::Mutex::new(v.chunks_mut(row * part).enumerate());
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                loop {
                    let Some((i, c)) = list.lock().unwrap().next() else { break };
                    c.chunks_mut(row).enumerate().for_each(|(k, r)| f(i * part + k, r));
                }
            });
        }
    });
}
const PATCH: usize = 8;
const STEP: usize = 4;
/// Finds the way of one small square by following the slopes of the picture. Brightness changes don't matter.
fn follow(a: &(Gray, Vec<[f32; 2]>), b: &Gray, px: usize, py: usize, start: [f32; 2]) -> ([f32; 2], f32) {
    let (g, d) = a;
    let (mut t, mut gx, mut gy) = ([0f32; PATCH * PATCH], [0f32; PATCH * PATCH], [0f32; PATCH * PATCH]);
    for y in 0..PATCH {
        let o = (py + y) * g.w + px;
        for x in 0..PATCH {
            let i = y * PATCH + x;
            (t[i], gx[i], gy[i]) = (g.v[o + x], d[o + x][0], d[o + x][1]);
        }
    }
    let n = (PATCH * PATCH) as f32;
    let mean = |l: &[f32; PATCH * PATCH]| l.iter().sum::<f32>() / n;
    let (mt, mx, my) = (mean(&t), mean(&gx), mean(&gy));
    // Where nothing can be seen, the square stays where its surroundings go.
    let (mut xx, mut xy, mut yy) = (4.0, 0.0, 4.0);
    for i in 0..PATCH * PATCH {
        t[i] -= mt;
        gx[i] -= mx;
        gy[i] -= my;
        xx += gx[i] * gx[i];
        xy += gx[i] * gy[i];
        yy += gy[i] * gy[i];
    }
    let det = xx * yy - xy * xy;
    let (limit_x, limit_y) = ((g.w - PATCH) as f32, (g.h - PATCH) as f32);
    // What is left of the difference, and the sums that say where to go.
    let look = |u: [f32; 2]| {
        let (x, y) = ((px as f32 + u[0]).clamp(0.0, limit_x - 0.01), (py as f32 + u[1]).clamp(0.0, limit_y - 0.01));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let k = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        let mut r = [0f32; PATCH * PATCH];
        let mut m = 0.0;
        for y in 0..PATCH {
            let o = (j + y) * b.w + i;
            let (p, q) = (&b.v[o..o + PATCH + 1], &b.v[o + b.w..o + b.w + PATCH + 1]);
            for x in 0..PATCH {
                let v = p[x] * k[0] + p[x + 1] * k[1] + q[x] * k[2] + q[x + 1] * k[3];
                r[y * PATCH + x] = v;
                m += v;
            }
        }
        m /= n;
        let (mut e, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for i in 0..PATCH * PATCH {
            let v = r[i] - m - t[i];
            e += v * v;
            sx += v * gx[i];
            sy += v * gy[i];
        }
        (e, sx, sy)
    };
    let mut u = start;
    let (mut e, mut sx, mut sy) = look(u);
    for _ in 0..12 {
        let s = [(yy * sx - xy * sy) / det, (xx * sy - xy * sx) / det];
        let next = [u[0] - s[0], u[1] - s[1]];
        let far = (next[0] - start[0]).abs().max((next[1] - start[1]).abs()) > PATCH as f32;
        if far || !next[0].is_finite() || !next[1].is_finite() {
            break;
        }
        let r = look(next);
        if r.0 >= e {
            break;
        }
        (u, e, sx, sy) = (next, r.0, r.1, r.2);
        if s[0] * s[0] + s[1] * s[1] < 0.0004 {
            break;
        }
    }
    (u, e)
}
/// Where everything in `a` is in `b`. It starts with tiny pictures, where even wide movements are short.
pub fn flow(a: &Levels, b: &Levels) -> Flow {
    let mut last: Option<Flow> = None;
    for (la, lb) in a.0.iter().zip(&b.0).rev() {
        let (w, h) = (la.0.w, la.0.h);
        let (nx, ny) = ((w - PATCH).div_ceil(STEP) + 1, (h - PATCH).div_ceil(STEP) + 1);
        let (px, py) = (|i: usize| (i * STEP).min(w - PATCH), |j: usize| (j * STEP).min(h - PATCH));
        let mut found = vec![([0f32; 2], 0f32); nx * ny];
        rows(&mut found, nx, |j, row| {
            let mut beside: Option<[f32; 2]> = None;
            for (i, o) in row.iter_mut().enumerate() {
                let (x, y) = (px(i), py(j));
                let from = |dx: f32, dy: f32| {
                    let c = (PATCH / 2) as f32;
                    let v = last.as_ref().map_or([0.0; 2], |l| l.at((x as f32 + c + dx) * 0.5, (y as f32 + c + dy) * 0.5));
                    [v[0] * 2.0, v[1] * 2.0]
                };
                let mut best = follow(la, &lb.0, x, y, from(0.0, 0.0));
                // At the edge of something, its neighbors may know better.
                let r = PATCH as f32 * 1.5;
                let near = [Some(from(-r, 0.0)), Some(from(r, 0.0)), Some(from(0.0, -r)), Some(from(0.0, r)), beside];
                for s in near.into_iter().flatten() {
                    if (s[0] - best.0[0]).abs().max((s[1] - best.0[1]).abs()) > 0.75 {
                        let t = follow(la, &lb.0, x, y, s);
                        if t.1 < best.1 * 0.9 {
                            best = t;
                        }
                    }
                }
                beside = Some(best.0);
                *o = best;
            }
        });
        // Every pixel listens to the squares it lies in, most of all to those that fit it.
        let mut v = vec![[0f32; 2]; w * h];
        rows(&mut v, w, |y, row| {
            let (j0, j1) = ((y.saturating_sub(PATCH - 1)).div_ceil(STEP), (y / STEP).min(ny - 1));
            for (x, o) in row.iter_mut().enumerate() {
                let (i0, i1) = ((x.saturating_sub(PATCH - 1)).div_ceil(STEP), (x / STEP).min(nx - 1));
                let (mut s, mut k) = ([0f32; 2], 0f32);
                let here = la.0.v[y * w + x];
                for j in j0.min(j1)..=j1.max(ny - 1).min(j1 + 1) {
                    for i in i0.min(i1)..=(i1 + 1).min(nx - 1) {
                        let (qx, qy) = (px(i), py(j));
                        if x < qx || y < qy || x >= qx + PATCH || y >= qy + PATCH {
                            continue;
                        }
                        let (u, e) = found[j * nx + i];
                        let d = (lb.0.at(x as f32 + u[0], y as f32 + u[1]) - here).abs();
                        let g = 1.0 / ((1.0 + d * d) * (4.0 + e / 16.0));
                        s = [s[0] + u[0] * g, s[1] + u[1] * g];
                        k += g;
                    }
                }
                *o = [s[0] / k.max(1e-12), s[1] / k.max(1e-12)];
            }
        });
        last = Some(Flow { w, h, v: middle(&v, w, h) });
    }
    last.unwrap()
}
/// The middle value of 3 by 3, across and down on their own. Removes single wrong ones and keeps edges.
fn middle(v: &[[f32; 2]], w: usize, h: usize) -> Vec<[f32; 2]> {
    let mut out = v.to_vec();
    rows(&mut out, w, |y, row| {
        if y == 0 || y + 1 >= h {
            return;
        }
        for x in 1..w - 1 {
            for c in 0..2 {
                let mut l = [0f32; 9];
                for k in 0..9 {
                    l[k] = v[(y + k / 3 - 1) * w + x + k % 3 - 1][c];
                }
                l.select_nth_unstable_by(4, f32::total_cmp);
                row[x][c] = l[4];
            }
        }
    });
    out
}

// ---- reading and writing footage ------------------------------------------------------
/// FFmpeg on the other end of a pipe. It ends with this.
struct Pipe(Child);
impl Drop for Pipe {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}
/// The size and kind of pictures that go through the pipes.
#[derive(Clone, Copy, Debug)]
struct Kind {
    w: usize,
    h: usize,
    /// How much smaller the color is.
    sub: [usize; 2],
    bits: u32,
    alpha: bool,
    full: bool,
    rgb: bool,
}
impl Kind {
    fn of(m: &Media) -> Self {
        let f = m.pix_fmt.as_str();
        let rgb = ["rgb", "bgr", "gbr", "pal", "argb", "abgr"].iter().any(|k| f.contains(k));
        let sub = if f.contains("444") || rgb && !m.has_alpha {
            [1, 1]
        } else if f.contains("422") || f.starts_with("y210") || f.starts_with("p210") {
            [2, 1]
        } else {
            [2, 2]
        };
        let bits = if m.has_alpha || m.bit_depth > 8.0 { 10 } else { 8 };
        Kind {
            w: (m.width as usize & !1).max(16),
            h: (m.height as usize & !1).max(16),
            sub: if m.has_alpha { [1, 1] } else { sub },
            bits,
            alpha: m.has_alpha,
            full: m.color.range == "pc",
            rgb,
        }
    }
    fn name(&self) -> String {
        let s = match self.sub {
            [1, 1] => "444",
            [2, 1] => "422",
            _ => "420",
        };
        format!("yuv{}{s}p{}", if self.alpha { "a" } else { "" }, if self.bits > 8 { "10le" } else { "" })
    }
    fn planes(&self) -> Vec<(usize, usize)> {
        let c = (self.w / self.sub[0], self.h / self.sub[1]);
        let mut l = vec![(self.w, self.h), c, c];
        if self.alpha {
            l.push((self.w, self.h));
        }
        l
    }
    fn len(&self) -> usize {
        self.planes().iter().map(|(w, h)| w * h).sum()
    }
    /// Black without light, and see-through where that is possible.
    fn empty(&self, plane: usize) -> f32 {
        let one = (1u32 << (self.bits - 8)) as f32;
        match plane {
            0 if self.full => 0.0,
            0 => 16.0 * one,
            3 => 0.0,
            _ => 128.0 * one,
        }
    }
}
type Pic = Vec<u16>;
struct Source {
    p: Pipe,
    k: Kind,
    raw: Vec<u8>,
}
fn start(c: &mut Command) -> Res<Child> {
    quiet(c);
    c.spawn().map_err(|e| format!("FFmpeg could not start: {e}"))
}
impl Source {
    /// The frames of a file at an even pace. `part` is where to start and how long, in seconds.
    fn open(m: &Media, k: Kind, part: Option<(f64, f64)>) -> Res<Self> {
        if !std::path::Path::new(&m.path).exists() {
            return Err("The file of this clip is missing. Choose File > Find missing files".into());
        }
        let mut c = Command::new(ffmpeg());
        c.args(["-hide_banner", "-nostdin", "-v", "error"]);
        if let Some((a, d)) = part {
            c.args(["-ss", &format!("{a:.4}"), "-t", &format!("{d:.4}")]);
        }
        c.args(["-i", &m.path, "-map", "0:v:0", "-an", "-fps_mode", "cfr", "-r", &rate(m)]);
        // The numbers stay as they are. Only red, green and blue are turned into brightness and color.
        let color = if k.rgb { ":out_color_matrix=bt709" } else { "" };
        let range = if k.full { "pc" } else { "tv" };
        let fit = format!("scale={}:{}:flags=bicubic+accurate_rnd:out_range={range}{color}", k.w, k.h);
        c.args(["-vf", &fit, "-pix_fmt", &k.name(), "-f", "rawvideo", "pipe:1"]);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        Ok(Source { p: Pipe(start(&mut c)?), k, raw: vec![0; k.len() * if k.bits > 8 { 2 } else { 1 }] })
    }
    fn next(&mut self) -> Option<Pic> {
        self.p.0.stdout.as_mut()?.read_exact(&mut self.raw).ok()?;
        Some(if self.k.bits > 8 {
            self.raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
        } else {
            self.raw.iter().map(|b| *b as u16).collect()
        })
    }
}
fn rate(m: &Media) -> String {
    format!("{}/{}", m.fps.num, m.fps.den)
}
/// Writes down what the colors of the pictures mean. The numbers stand for names that FFmpeg's options don't always know,
/// and only a filter reaches the file in every version of FFmpeg.
fn tags(m: &Media) -> String {
    use rusty_ffmpeg::ffi::*;
    let c = [&m.color.matrix, &m.color.trc, &m.color.prim].map(|s| cstr(s));
    let [a, b, c] = unsafe {
        [av_color_space_from_name(c[0].as_ptr()), av_color_transfer_from_name(c[1].as_ptr()), av_color_primaries_from_name(c[2].as_ptr())]
    }
    .map(|n| if n < 0 { 2 } else { n });
    format!("setparams=range={}:colorspace={a}:color_trc={b}:color_primaries={c}", m.color.range)
}
struct Target {
    p: Pipe,
    k: Kind,
    raw: Vec<u8>,
}
impl Target {
    /// `sound` takes the sound of the original along.
    fn create(m: &Media, k: Kind, rate: &str, to: &str, sound: bool) -> Res<Self> {
        let mut c = Command::new(ffmpeg());
        c.args([
            "-hide_banner",
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            &k.name(),
            "-s",
            &format!("{}x{}", k.w, k.h),
            "-r",
            rate,
        ]);
        c.args(["-i", "pipe:0"]);
        if sound {
            c.args(["-i", &m.path, "-map", "0:v:0", "-map", "1:a?", "-c:a", "aac", "-b:a", "384k"]);
        }
        c.args(["-vf", &tags(m), "-pix_fmt", &k.name()]);
        if k.alpha {
            c.args(["-c:v", "prores_ks", "-profile:v", "4444", "-alpha_bits", "16", "-vendor", "apl0", "-f", "mov"]);
        } else {
            if k.bits > 8 && k.sub == [2, 2] {
                // Graphics chips decode this kind of 10-bit video, and not the older one.
                c.args(["-c:v", "libx265", "-preset", "fast", "-crf", "9", "-tag:v", "hvc1", "-x265-params", "log-level=error"]);
            } else {
                c.args(["-c:v", "libx264", "-preset", "medium", "-crf", "9"]);
            }
            c.args(["-movflags", "+faststart", "-f", "mp4"]);
        }
        c.arg(to).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        Ok(Target { p: Pipe(start(&mut c)?), k, raw: vec![] })
    }
    fn put(&mut self, p: &Pic) -> Res<()> {
        self.raw.clear();
        if self.k.bits > 8 {
            self.raw.extend(p.iter().flat_map(|v| v.to_le_bytes()));
        } else {
            self.raw.extend(p.iter().map(|v| *v as u8));
        }
        let ok = self.p.0.stdin.as_mut().is_some_and(|i| i.write_all(&self.raw).is_ok());
        if ok { Ok(()) } else { Err(self.trouble()) }
    }
    fn trouble(&mut self) -> String {
        _ = self.p.0.stdin.take();
        let mut s = String::new();
        if let Some(e) = self.p.0.stderr.as_mut() {
            _ = e.read_to_string(&mut s);
        }
        s.trim().lines().last().filter(|l| !l.is_empty()).unwrap_or("FFmpeg stopped early").into()
    }
    fn finish(mut self) -> Res<()> {
        let e = self.trouble();
        if self.p.0.wait().is_ok_and(|s| s.success()) { Ok(()) } else { Err(e) }
    }
}
/// Which kind of file the result becomes. Transparency needs another one.
pub fn ending(m: &Media) -> &'static str {
    if m.has_alpha { "mov" } else { "mp4" }
}
/// The brightness of a picture, `by` times smaller.
fn gray(p: &Pic, k: &Kind, by: usize) -> Gray {
    let (w, h) = (k.w / by, k.h / by);
    let s = 1.0 / ((by * by) as f32 * (1u32 << (k.bits - 8)) as f32);
    let mut v = vec![0f32; w * h];
    rows(&mut v, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let sum: u32 = (0..by).map(|j| p[(y * by + j) * k.w + x * by..][..by].iter().map(|v| *v as u32).sum::<u32>()).sum();
            *o = sum as f32 * s;
        }
    });
    Gray { w, h, v }
}

// ---- steady footage -----------------------------------------------------------------------
/// Sideways, down, turn and size, each around the middle of the picture. Lengths are parts of its width.
type Pose = [f64; 4];
/// Moves a point, measured from the middle.
fn moved(p: &Pose, x: f64, y: f64) -> [f64; 2] {
    let (s, c) = p[2].sin_cos();
    let z = p[3].exp();
    [z * (c * x - s * y) + p[0], z * (s * x + c * y) + p[1]]
}
/// The movement of the camera: what most of the picture agrees on. Nothing when it doesn't agree, as at a cut.
pub fn camera(a: &Levels, b: &Levels) -> Option<Pose> {
    let f = flow(a, b);
    let (g, d) = &a.0[0];
    let (w, h) = (f.w as f64, f.h as f64);
    let mut l: Vec<[f64; 4]> = vec![];
    for y in (8..f.h - 8).step_by(8) {
        for x in (8..f.w - 8).step_by(8) {
            // Only places that can be recognized.
            let (mut xx, mut xy, mut yy) = (0f32, 0f32, 0f32);
            for j in y - 3..y + 4 {
                for i in x - 3..x + 4 {
                    let q = d[j * f.w + i];
                    (xx, xy, yy) = (xx + q[0] * q[0], xy + q[0] * q[1], yy + q[1] * q[1]);
                }
            }
            let least = (xx + yy) * 0.5 - (((xx - yy) * 0.5).powi(2) + xy * xy).sqrt();
            let v = f.v[y * f.w + x];
            if least > 4.0 && (g.v[y * f.w + x] - b.top().at(x as f32 + v[0], y as f32 + v[1])).abs() < 24.0 {
                let (px, py) = ((x as f64 - w / 2.0) / w, (y as f64 - h / 2.0) / w);
                l.push([px, py, px + v[0] as f64 / w, py + v[1] as f64 / w]);
            }
        }
    }
    if l.len() < 12 {
        return None;
    }
    // Two points say how a picture was moved, turned and sized. The pair that most others agree with wins.
    let fit = |l: &mut dyn Iterator<Item = (&[f64; 4], f64)>| -> Option<[f64; 4]> {
        let l: Vec<_> = l.collect();
        let n: f64 = l.iter().map(|p| p.1).sum();
        let m = l.iter().fold([0.0; 4], |a, (p, k)| std::array::from_fn(|i| a[i] + p[i] * k / n));
        let (mut re, mut im, mut q) = (0.0, 0.0, 0.0);
        for (p, k) in &l {
            let (x, y, u, v) = (p[0] - m[0], p[1] - m[1], p[2] - m[2], p[3] - m[3]);
            (re, im, q) = (re + k * (x * u + y * v), im + k * (x * v - y * u), q + k * (x * x + y * y));
        }
        let (a, b) = (re / q, im / q);
        (q > 1e-9).then(|| [a, b, m[2] - a * m[0] + b * m[1], m[3] - b * m[0] - a * m[1]])
    };
    let off = |t: &[f64; 4], p: &[f64; 4]| (t[0] * p[0] - t[1] * p[1] + t[2] - p[2]).hypot(t[1] * p[0] + t[0] * p[1] + t[3] - p[3]);
    let (mut best, mut most) = (None, 0);
    let mut r = 0x2545_f491_4f6c_dd1du64;
    let mut dice = || {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        (r >> 16) as usize % l.len()
    };
    let near = 1.2 / w;
    for _ in 0..160 {
        let (i, j) = (dice(), dice());
        let Some(t) = fit(&mut [(&l[i], 1.0), (&l[j], 1.0)].into_iter()) else { continue };
        let n = l.iter().filter(|p| off(&t, p) < near).count();
        if n > most {
            (best, most) = (Some(t), n);
        }
    }
    let mut t = best.filter(|_| most * 4 > l.len())?;
    // Things at different distances move a little differently. All of them count, less the more they differ. Following
    // only the largest group would jump from one group to another.
    for _ in 0..12 {
        t = fit(&mut l.iter().map(|p| (p, (1.0 + (off(&t, p) / near / 1.5).powi(2)).powi(-2)))).unwrap_or(t);
    }
    let p = [t[2], t[3], t[1].atan2(t[0]), t[0].hypot(t[1]).ln()];
    (p[2].abs() < 0.35 && p[3].abs() < 0.25).then_some(p)
}
/// How much smaller the visible part must be so that it lies inside the moved picture. `tall` is its height by its width.
fn room(p: &Pose, tall: f64) -> f64 {
    let fits = |s: f64| {
        [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].iter().all(|(x, y)| {
            let q = moved(p, x * s, y * tall * s);
            q[0].abs() <= 0.5 && q[1].abs() <= tall * 0.5
        })
    };
    if fits(1.0) {
        return 1.0;
    }
    let (mut a, mut b) = (0.0, 1.0);
    for _ in 0..24 {
        let m = (a + b) * 0.5;
        if fits(m) { a = m } else { b = m }
    }
    a
}
/// Softens a row of numbers with a straight line through what lies around each, so that a steady pan stays as it is,
/// also at the start and at the end.
fn soften(v: &[f64], reach: usize) -> Vec<f64> {
    let sigma = (reach as f64 * 0.5).max(0.1);
    let one = |i: usize| {
        let (mut n, mut x, mut y, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        // Near the ends there is less to see on one side, so it looks further on the other.
        let r = reach + reach.saturating_sub(i).max((reach + i + 1).saturating_sub(v.len()));
        for (j, q) in v.iter().enumerate().take(i + r + 1).skip(i.saturating_sub(r)) {
            let d = j as f64 - i as f64;
            let k = (-0.5 * (d / (sigma * r as f64 / reach as f64)).powi(2)).exp();
            (n, x, y, xx, xy) = (n + k, x + k * d, y + k * q, xx + k * d * d, xy + k * d * q);
        }
        let det = n * xx - x * x;
        if det > 1e-9 { (y * xx - x * xy) / det } else { y / n }
    };
    (0..v.len()).map(one).collect()
}
/// The most that a clip is enlarged to hide the edges. Frames that need more are steadied less.
const LARGEST: f64 = 1.3;
/// How every frame must be moved so that the camera glides, and how large the visible part is.
pub fn path(steps: &[Pose], reach: usize, zoom: bool, tall: f64) -> (Vec<Pose>, f64) {
    let mut c = vec![[0.0; 4]; steps.len()];
    for i in 1..steps.len() {
        c[i] = std::array::from_fn(|k| c[i - 1][k] + steps[i][k]);
    }
    let soft: [Vec<f64>; 4] = std::array::from_fn(|k| soften(&c.iter().map(|p| p[k]).collect::<Vec<_>>(), reach));
    let mut fix: Vec<Pose> = c.iter().enumerate().map(|(i, p)| std::array::from_fn(|k| p[k] - soft[k][i])).collect();
    if !zoom {
        return (fix, 1.0);
    }
    let mut all: Vec<f64> = fix.iter().map(|p| room(p, tall)).collect();
    all.sort_by(f64::total_cmp);
    // One wild jolt alone does not enlarge the whole clip.
    let size = all[0].max(all[all.len() / 50] * 0.95).max(1.0 / LARGEST);
    // The few frames that still show an edge are moved less, together with those around them.
    let less = |p: &Pose, k: f64| -> Pose { p.map(|v| v * k) };
    let fits = |p: &Pose| room(p, tall) >= size;
    let share: Vec<f64> = fix
        .iter()
        .map(|p| {
            let (mut a, mut b) = (0.0, 1.0);
            if fits(p) {
                return 1.0;
            }
            for _ in 0..16 {
                let m = (a + b) * 0.5;
                if fits(&less(p, m)) { a = m } else { b = m }
            }
            a
        })
        .collect();
    let (n, r) = (share.len(), reach.max(1));
    let around = |i: usize| i.saturating_sub(r)..(i + r + 1).min(n);
    let low: Vec<f64> = (0..n).map(|i| share[around(i)].iter().copied().fold(1.0, f64::min)).collect();
    for (i, p) in fix.iter_mut().enumerate() {
        let l = &low[around(i)];
        *p = less(p, l.iter().sum::<f64>() / l.len() as f64);
    }
    (fix, size)
}
/// Weights for four neighbors, for a sharp picture without rings.
fn cubic(f: f32) -> [f32; 4] {
    const A: f32 = -0.6;
    let w = |x: f32| {
        if x < 1.0 { ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0 } else { ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A }
    };
    [w(1.0 + f), w(f), w(1.0 - f), w(2.0 - f)]
}
/// One plane of a picture.
struct Plane<'a> {
    v: &'a [u16],
    w: usize,
    h: usize,
    top: f32,
}
impl Plane<'_> {
    fn sharp(&self, x: f32, y: f32) -> f32 {
        let (i, j) = (x.floor(), y.floor());
        let (kx, ky) = (cubic(x - i), cubic(y - j));
        let (i, j) = (i as i64, j as i64);
        let inside = i >= 1 && j >= 1 && i + 2 < self.w as i64 && j + 2 < self.h as i64;
        let mut s = 0.0;
        for (n, ky) in ky.iter().enumerate() {
            let r = if inside {
                let l = &self.v[(j as usize + n - 1) * self.w + i as usize - 1..][..4];
                l[0] as f32 * kx[0] + l[1] as f32 * kx[1] + l[2] as f32 * kx[2] + l[3] as f32 * kx[3]
            } else {
                let y = (j + n as i64 - 1).clamp(0, self.h as i64 - 1) as usize;
                let at = |k: i64| self.v[y * self.w + (i + k).clamp(0, self.w as i64 - 1) as usize] as f32;
                at(-1) * kx[0] + at(0) * kx[1] + at(1) * kx[2] + at(2) * kx[3]
            };
            s += r * ky;
        }
        s.clamp(0.0, self.top)
    }
}
/// Calls `f` for each plane: its number, its pixels, where they go and how much smaller it is.
fn planes(k: &Kind, out: &mut Pic, mut f: impl FnMut(usize, std::ops::Range<usize>, &mut [u16], (usize, usize), [usize; 2])) {
    let mut o = 0;
    let mut rest = &mut out[..];
    for (n, (w, h)) in k.planes().into_iter().enumerate() {
        let (now, after) = rest.split_at_mut(w * h);
        f(n, o..o + w * h, now, (w, h), if n == 1 || n == 2 { k.sub } else { [1, 1] });
        rest = after;
        o += w * h;
    }
}
/// Color samples of smaller planes lie on the left pixel of a pair, and between two rows.
fn seat(sub: [usize; 2]) -> [f32; 2] {
    [0.0, if sub[1] == 2 { 0.5 } else { 0.0 }]
}
fn shifted(p: &Pic, k: &Kind, pose: &Pose, size: f64) -> Pic {
    let mut out = vec![0u16; p.len()];
    let top = ((1u32 << k.bits) - 1) as f32;
    let (w, h) = (k.w as f64, k.h as f64);
    // From a pixel of the result to one of the footage.
    let o = moved(pose, 0.0, 0.0);
    let (ex, ey) = (moved(pose, 1.0, 0.0), moved(pose, 0.0, 1.0));
    let (ax, ay, bx, by) = ((ex[0] - o[0]) * size, (ex[1] - o[1]) * size, (ey[0] - o[0]) * size, (ey[1] - o[1]) * size);
    planes(k, &mut out, |n, from, to, (pw, ph), sub| {
        let s = Plane { v: &p[from], w: pw, h: ph, top };
        let (sx, sy, seat, empty) = (sub[0] as f64, sub[1] as f64, seat(sub), k.empty(n));
        rows(to, pw, |y, row| {
            let ly = y as f64 * sy + seat[1] as f64 + 0.5 - h / 2.0;
            for (x, v) in row.iter_mut().enumerate() {
                let lx = x as f64 * sx + seat[0] as f64 + 0.5 - w / 2.0;
                let (qx, qy) = (ax * lx + bx * ly + o[0] * w + w / 2.0, ay * lx + by * ly + o[1] * w + h / 2.0);
                *v = if qx < 0.0 || qy < 0.0 || qx > w || qy > h {
                    empty
                } else {
                    s.sharp(((qx - 0.5 - seat[0] as f64) / sx) as f32, ((qy - 0.5 - seat[1] as f64) / sy) as f32)
                }
                .round() as u16;
            }
        });
    });
    out
}
/// The camera's movement in every frame of a file.
fn steps(m: &Media, t: &Task, span: (f64, f64)) -> Res<Vec<Pose>> {
    let (w, h) = (m.width.max(16.0), m.height.max(16.0));
    let s = (720.0 / w.max(h)).min(1.0);
    let small = |v: f64| ((v * s) as usize & !1).max(64);
    let k = Kind { w: small(w), h: small(h), sub: [2, 2], bits: 8, alpha: false, ..Kind::of(m) };
    let mut from = Source::open(m, k, None)?;
    let mut last: Option<Levels> = None;
    let mut l = vec![];
    let total = (m.duration * m.fps.val()).max(1.0);
    while let Some(p) = from.next() {
        t.check()?;
        let g = Levels::new(gray(&p, &k, 1));
        l.push(last.as_ref().and_then(|a| camera(a, &g)).unwrap_or_default());
        last = Some(g);
        t.set(span.0 + (span.1 - span.0) * (l.len() as f64 / total).min(1.0));
    }
    if l.len() < 2 { Err("This clip is too short to stabilize".into()) } else { Ok(l) }
}
/// Writes a steady copy of a file.
pub fn stabilize(m: &Media, to: &str, reach: usize, zoom: bool, t: &Task) -> Res<()> {
    let k = Kind::of(m);
    let l = steps(m, t, (0.0, 0.35))?;
    let (fix, size) = path(&l, reach, zoom, k.h as f64 / k.w as f64);
    let mut from = Source::open(m, k, None)?;
    let mut out = Target::create(m, k, &rate(m), to, true)?;
    for (i, p) in fix.iter().enumerate() {
        t.check()?;
        let Some(pic) = from.next() else { break };
        out.put(&shifted(&pic, &k, p, size))?;
        t.set(0.35 + 0.65 * i as f64 / fix.len() as f64);
    }
    out.finish()
}

// ---- frames in between ---------------------------------------------------------------------
/// What is known about two frames that follow each other.
pub struct Pair {
    a: Gray,
    b: Gray,
    there: Flow,
    back: Flow,
    /// What can only be seen in the first, and only in the second.
    gone: Vec<bool>,
    new: Vec<bool>,
    /// The frames show different things, so nothing lies between them.
    pub cut: bool,
}
impl Pair {
    pub fn new(a: &Levels, b: &Levels) -> Self {
        let (mut there, mut back) = (flow(a, b), flow(b, a));
        let lost = |f: &Flow, g: &Flow| -> Vec<bool> {
            let mut l = vec![false; f.v.len()];
            rows(&mut l, f.w, |y, row| {
                for (x, o) in row.iter_mut().enumerate() {
                    let u = f.v[y * f.w + x];
                    let (qx, qy) = (x as f32 + u[0], y as f32 + u[1]);
                    let r = g.at(qx, qy);
                    let e = (u[0] + r[0]).powi(2) + (u[1] + r[1]).powi(2);
                    let out = qx < -0.5 || qy < -0.5 || qx > f.w as f32 - 0.5 || qy > f.h as f32 - 0.5;
                    *o = out || e > 0.8 + 0.02 * (u[0] * u[0] + u[1] * u[1] + r[0] * r[0] + r[1] * r[1]);
                }
            });
            l
        };
        let (gone, new) = (lost(&there, &back), lost(&back, &there));
        let (a, b) = (a.top().clone(), b.top().clone());
        let part = gone.iter().filter(|x| **x).count() as f32 / gone.len() as f32;
        let off = (0..a.v.len()).step_by(3).map(|i| {
            let (x, y, u) = (i % a.w, i / a.w, there.v[i]);
            (a.v[i] - b.at(x as f32 + u[0], y as f32 + u[1])).abs()
        });
        let off = off.sum::<f32>() / (a.v.len() / 3) as f32;
        let cut = part > 0.6 && off > 8.0;
        // What disappears has no counterpart, so it moves like the part of its surroundings that looks like it.
        lend(&a, &mut there, &gone);
        lend(&b, &mut back, &new);
        Pair { a, b, there, back, gone, new, cut }
    }
}
fn lend(g: &Gray, f: &mut Flow, lost: &[bool]) {
    let (w, h, old) = (f.w, f.h, f.v.clone());
    rows(&mut f.v, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            if !lost[y * w + x] {
                continue;
            }
            let mut best = (f32::MAX, *o);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                for n in 1..64 {
                    let (i, j) = (x as i32 + dx * n, y as i32 + dy * n);
                    if i < 0 || j < 0 || i >= w as i32 || j >= h as i32 {
                        break;
                    }
                    let q = j as usize * w + i as usize;
                    if !lost[q] {
                        // One step further, because the border itself is often a mixture.
                        let (i2, j2) = ((i + dx * 2).clamp(0, w as i32 - 1), (j + dy * 2).clamp(0, h as i32 - 1));
                        let q2 = j2 as usize * w + i2 as usize;
                        let q = if lost[q2] { q } else { q2 };
                        let c = (g.v[q] - g.v[y * w + x]).abs() + n as f32 * 0.6;
                        if c < best.0 {
                            best = (c, old[q]);
                        }
                        break;
                    }
                }
            }
            *o = best.1;
        }
    });
}
/// What a pixel of the new frame is made of: the way from the first frame to the second, and how much of each it shows.
#[derive(Clone, Copy, Default)]
struct Cell {
    v: [f32; 2],
    a: f32,
    b: f32,
    cost: f32,
}
fn between(p: &Pair, t: f32) -> Vec<Cell> {
    let (w, h) = (p.a.w, p.a.h);
    let mut l = vec![Cell { cost: f32::MAX, ..Default::default() }; w * h];
    let mut lay = |x: usize, y: usize, by: [f32; 2], c: Cell| {
        let (qx, qy) = (x as f32 + by[0], y as f32 + by[1]);
        let (i, j) = (qx.floor(), qy.floor());
        for (di, dj) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (tx, ty) = (i + di, j + dj);
            if tx < 0.0 || ty < 0.0 || tx >= w as f32 || ty >= h as f32 {
                continue;
            }
            let far = (tx - qx).abs().max((ty - qy).abs());
            let o = &mut l[ty as usize * w + tx as usize];
            let cost = c.cost + far * 1.5;
            if cost < o.cost {
                *o = Cell { cost, ..c };
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let u = p.there.v[i];
            let e = (p.a.v[i] - p.b.at(x as f32 + u[0], y as f32 + u[1])).abs();
            let lost = p.gone[i];
            lay(x, y, [u[0] * t, u[1] * t], Cell { v: u, a: 1.0, b: if lost { 0.0 } else { 1.0 }, cost: if lost { 60.0 } else { e } });
            let u = p.back.v[i];
            let e = (p.b.v[i] - p.a.at(x as f32 + u[0], y as f32 + u[1])).abs();
            let lost = p.new[i];
            let s = 1.0 - t;
            lay(
                x,
                y,
                [u[0] * s, u[1] * s],
                Cell { v: [-u[0], -u[1]], a: if lost { 0.0 } else { 1.0 }, b: 1.0, cost: if lost { 60.0 } else { e } },
            );
        }
    }
    // Gaps between things that move apart belong to what lies around them.
    for turn in 0..2 {
        for y in 0..h {
            let mut last: Option<Cell> = None;
            for x in 0..w {
                let x = if turn == 0 { x } else { w - 1 - x };
                let o = &mut l[y * w + x];
                if o.cost < f32::MAX {
                    last = Some(*o);
                } else if let (1, Some(c)) = (turn, last) {
                    *o = c;
                } else if let Some(c) = last {
                    // Filled for now from the left. The way back decides when it finds less movement.
                    *o = Cell { cost: f32::MAX, ..c };
                }
            }
        }
    }
    l
}
/// Both frames must agree about a place in the new one. Small squares of it look for a movement that explains them,
/// and hold on to their neighbors. A pixel only chooses between the squares around it, so nothing becomes grainy.
fn choose(p: &Pair, l: &mut [Cell], t: f32) {
    const HALF: i32 = 5;
    const COST: f32 = 0.6;
    let (w, h) = (p.a.w, p.a.h);
    let off = |x: f32, y: f32, v: [f32; 2]| (p.a.at(x - v[0] * t, y - v[1] * t) - p.b.at(x + v[0] * (1.0 - t), y + v[1] * (1.0 - t))).abs();
    let (nx, ny) = (w.div_ceil(STEP) + 1, h.div_ceil(STEP) + 1);
    let square = |i: usize, j: usize, v: [f32; 2]| {
        let (x, y) = ((i * STEP) as i32, (j * STEP) as i32);
        let mut s = 0.0;
        for dy in (-HALF..=HALF).step_by(2) {
            for dx in (-HALF..=HALF).step_by(2) {
                s += off((x + dx) as f32, (y + dy) as f32, v).min(40.0);
            }
        }
        s / ((HALF + 1) * (HALF + 1)) as f32
    };
    let cells = &*l;
    let mut node = vec![([0f32; 2], 0f32); nx * ny];
    rows(&mut node, nx, |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            let at = |dx: i32, dy: i32| {
                let (x, y) = ((i * STEP) as i32 + dx, (j * STEP) as i32 + dy);
                cells[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize].v
            };
            *o = (at(0, 0), square(i, j, at(0, 0)));
            if o.1 < 0.5 {
                continue;
            }
            for v in [[0.0; 2], at(-4, 0), at(4, 0), at(0, -4), at(0, 4), at(-10, 0), at(10, 0), at(0, -10), at(0, 10)] {
                if (v[0] - o.0[0]).abs() + (v[1] - o.0[1]).abs() > 0.2 {
                    let e = square(i, j, v);
                    if e < o.1 {
                        *o = (v, e);
                    }
                }
            }
        }
    });
    for _ in 0..3 {
        let old = node.clone();
        rows(&mut node, nx, |j, row| {
            for (i, o) in row.iter_mut().enumerate() {
                let mut near = [[0f32; 2]; 8];
                for (k, n) in near.iter_mut().enumerate() {
                    let k = if k < 4 { k } else { k + 1 };
                    let (x, y) = ((i + k % 3).saturating_sub(1).min(nx - 1), (j + k / 3).saturating_sub(1).min(ny - 1));
                    *n = old[y * nx + x].0;
                }
                let apart =
                    |v: [f32; 2]| near.iter().map(|n| ((v[0] - n[0]).abs() + (v[1] - n[1]).abs()).min(3.0)).sum::<f32>() / 8.0 * COST;
                let mut best = o.1 + apart(o.0);
                if best < 0.3 {
                    continue;
                }
                for v in near {
                    let d = apart(v);
                    if d < best && (v[0] - o.0[0]).abs() + (v[1] - o.0[1]).abs() > 0.05 {
                        let e = square(i, j, v);
                        if e + d < best {
                            (best, *o) = (e + d, (v, e));
                        }
                    }
                }
            }
        });
    }
    rows(l, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (i, j) = (x / STEP, y / STEP);
            let look = |v: [f32; 2]| {
                let (x, y) = (x as f32, y as f32);
                (off(x, y, v) * 2.0 + off(x - 1.0, y, v) + off(x + 1.0, y, v) + off(x, y - 1.0, v) + off(x, y + 1.0, v)) / 6.0
            };
            let mut best = (f32::MAX, [0f32; 2]);
            for k in [j * nx + i, j * nx + i + 1, (j + 1) * nx + i, (j + 1) * nx + i + 1] {
                let (v, e) = node[k];
                let e = e + look(v);
                if e < best.0 {
                    best = (e, v);
                }
            }
            // Something that only one frame shows stays that way, unless both agree very well about something else.
            let one = o.a < 1.0 || o.b < 1.0;
            if !one || best.0 < 14.0 {
                *o = Cell { v: best.1, a: 1.0, b: 1.0, cost: best.0 };
            }
        }
    });
}
/// The frame at `t` between two others, from 0 to 1. `by` is how much smaller the pictures in `p` are.
fn tween(a: &Pic, b: &Pic, k: &Kind, p: &Pair, by: usize, t: f32) -> Pic {
    let mut l = between(p, t);
    choose(p, &mut l, t);
    let (lw, lh) = (p.a.w, p.a.h);
    let top = ((1u32 << k.bits) - 1) as f32;
    let mut out = vec![0u16; a.len()];
    let s = 1.0 / by as f32;
    planes(k, &mut out, |_, from, to, (pw, ph), sub| {
        let (pa, pb) = (Plane { v: &a[from.clone()], w: pw, h: ph, top }, Plane { v: &b[from], w: pw, h: ph, top });
        let (sx, sy, seat) = (sub[0] as f32, sub[1] as f32, seat(sub));
        rows(to, pw, |y, row| {
            let gy = ((y as f32 * sy + seat[1] + 0.5) * s - 0.5).clamp(0.0, (lh - 1) as f32);
            let j = (gy as usize).min(lh - 2);
            for (x, o) in row.iter_mut().enumerate() {
                let gx = ((x as f32 * sx + seat[0] + 0.5) * s - 0.5).clamp(0.0, (lw - 1) as f32);
                let i = (gx as usize).min(lw - 2);
                let (fx, fy, q) = (gx - i as f32, gy - j as f32, j * lw + i);
                let c = [&l[q], &l[q + 1], &l[q + lw], &l[q + lw + 1]];
                let g = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
                let look = |v: [f32; 2], wa: f32, wb: f32| {
                    let (vx, vy) = (v[0] * by as f32 / sx, v[1] * by as f32 / sy);
                    let (ka, kb) = (wa * (1.0 - t), wb * t);
                    let sum = ka + kb;
                    let mut r = 0.0;
                    if ka > 0.0 {
                        r += ka * pa.sharp(x as f32 - vx * t, y as f32 - vy * t);
                    }
                    if kb > 0.0 {
                        r += kb * pb.sharp(x as f32 + vx * (1.0 - t), y as f32 + vy * (1.0 - t));
                    }
                    r / sum.max(1e-6)
                };
                let wide = |n: usize| c.iter().map(|c| c.v[n]).fold(f32::MIN, f32::max) - c.iter().map(|c| c.v[n]).fold(f32::MAX, f32::min);
                let same = c.iter().all(|d| d.a == c[0].a && d.b == c[0].b);
                let v = if same && wide(0) < 1.0 && wide(1) < 1.0 {
                    let m = |n: usize| (0..4).map(|k| c[k].v[n] * g[k]).sum::<f32>();
                    look([m(0), m(1)], c[0].a, c[0].b)
                } else {
                    // At the edge of something, each neighbor paints its own picture.
                    (0..4).filter(|k| g[*k] > 0.0).map(|k| g[k] * look(c[k].v, c[k].a, c[k].b)).sum()
                };
                *o = v.clamp(0.0, top).round() as u16;
            }
        });
    });
    out
}
/// Writes a part of a file with more frames, so that it stays fluent when it is slowed down.
pub fn smooth(m: &Media, to: &str, start: f64, len: f64, fps: f64, t: &Task) -> Res<()> {
    let k = Kind::of(m);
    let by = (k.w.max(k.h) as f64 / 1000.0).round().max(1.0) as usize;
    let mut from = Source::open(m, k, Some((start, len)))?;
    let mut out = Target::create(m, k, &format!("{fps}"), to, false)?;
    let old = m.fps.val();
    let total = (len * fps).max(1.0);
    let see = |p: &Pic| Levels::new(gray(p, &k, by));
    let mut a = from.next().ok_or("This part of the clip has no pictures")?;
    let mut la = see(&a);
    let mut n = 0i64;
    // The number of the first of the two frames.
    let mut i = 0i64;
    while let Some(b) = from.next() {
        let lb = see(&b);
        let mut pair: Option<Pair> = None;
        loop {
            t.check()?;
            let at = n as f64 / fps * old - i as f64;
            if at >= 1.0 - 1e-6 {
                break;
            }
            if at < 1e-3 {
                out.put(&a)?;
            } else {
                let p = pair.get_or_insert_with(|| Pair::new(&la, &lb));
                if p.cut {
                    out.put(if at < 0.5 { &a } else { &b })?;
                } else {
                    out.put(&tween(&a, &b, &k, p, by, at as f32))?;
                }
            }
            n += 1;
            t.set(n as f64 / total);
        }
        (a, la) = (b, lb);
        i += 1;
    }
    // The last frame stays for as long as it did.
    while (n as f64) < ((i + 1) as f64 * fps / old).round() {
        out.put(&a)?;
        n += 1;
    }
    out.finish()
}

/// Makes shaky 10-bit footage, steadies it and gives it more frames. Says whether that went well, and what came out.
pub fn test(dir: &std::path::Path) -> Res<(bool, String)> {
    let [from, still, more] = ["shaky.mp4", "steady.mp4", "fluent.mp4"].map(|n| dir.join(n).to_string_lossy().into_owned());
    let t = Task::new("motion", "", None);
    let look = "geq=lum='300+(X+Y)/4+30*sin(X/19+Y/31)+30*sin(X/11-Y/27+1)+30*sin(Y/13+X/41)+30*sin(X*Y/3000)':cb=512:cr=512,loop=-1:1:0,trim=end_frame=40,setpts=N/25/TB,\
        setparams=color_trc=arib-std-b67,crop=640:360:x='40+16*sin(n*0.9)+6*sin(n*2.3)':y='40+10*sin(n*1.7)'";
    let make = ["-f", "lavfi", "-i", "color=gray:s=720x440:r=25:d=0.04,format=yuv420p10le", "-vf", look, "-c:v", "libx265"];
    let log = ["-x265-params", "log-level=error", "-crf", "4", &from];
    t.ffmpeg(&[&make[..], &log[..]].concat(), 1.6, (0.0, 1.0), |_| ())?;
    let m = crate::media::probe(&from)?;
    stabilize(&m, &still, 12, true, &t)?;
    smooth(&m, &more, 0.0, m.duration, 50.0, &t)?;
    let shake = |f: &str| -> Res<(f64, usize, usize)> {
        let m = crate::media::probe(f)?;
        let (k, mut s) = (Kind::of(&m), Source::open(&m, Kind::of(&m), None)?);
        let (mut last, mut l, mut levels): (Option<Levels>, Vec<f64>, _) = (None, vec![], 0);
        let mut n = 0;
        while let Some(p) = s.next() {
            if n == 20 {
                let mut v = p[..k.w * k.h].to_vec();
                v.sort_unstable();
                v.dedup();
                levels = v.len();
            }
            let g = Levels::new(gray(&p, &k, 1));
            if let Some(c) = last.as_ref().and_then(|a| camera(a, &g)) {
                l.push(c[0].hypot(c[1]) * k.w as f64);
            }
            last = Some(g);
            n += 1;
        }
        l.sort_by(f64::total_cmp);
        Ok((*l.get(l.len() / 2).ok_or("No movement was found")?, n, levels))
    };
    let (a, b, c) = (shake(&from)?, shake(&still)?, shake(&more)?);
    let kept = crate::media::probe(&still)?;
    for f in [&from, &still, &more] {
        _ = std::fs::remove_file(f);
    }
    let ok = a.0 > 8.0 && b.0 < 0.8 && (c.0 / a.0 - 0.5).abs() < 0.1 && (b.1, c.1) == (40, 80);
    let deep = b.2 > 300 && c.2 > 300 && kept.bit_depth == 10.0 && kept.color.trc == "arib-std-b67";
    let s = format!("shake {:.1} to {:.2} px, half of it with twice the frames {:.1} px, {} and {} frames, ", a.0, b.0, c.0, b.1, c.1);
    Ok((
        ok && deep,
        s + &format!("{} and {} levels of {}, {} bits, colors {} from {}", b.2, c.2, a.2, kept.bit_depth, kept.color.trc, m.color.trc),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cloudy picture that can be looked at from anywhere.
    fn cloud(x: f64, y: f64) -> f32 {
        let s = |a: f64, b: f64, c: f64| ((x * a + y * b + c).sin() + (x * b - y * a * 1.3 + c * 2.0).cos()) * 0.5;
        (120.0 + 45.0 * s(0.11, 0.05, 1.0) + 30.0 * s(0.23, -0.31, 2.0) + 20.0 * s(0.47, 0.39, 0.5)) as f32
    }
    fn seen(w: usize, h: usize, f: impl Fn(f64, f64) -> f32) -> Levels {
        Levels::new(Gray { w, h, v: (0..w * h).map(|i| f((i % w) as f64, (i / w) as f64)).collect() })
    }
    #[test]
    fn finds_movement() {
        let (a, b) = (seen(320, 180, cloud), seen(320, 180, |x, y| cloud(x - 9.3, y + 4.6)));
        let f = flow(&a, &b);
        let mut worst = 0f32;
        for y in 20..160 {
            for x in 20..300 {
                let v = f.v[y * 320 + x];
                worst = worst.max((v[0] - 9.3).abs().max((v[1] + 4.6).abs()));
            }
        }
        assert!(worst < 0.3, "{worst}");
    }
    #[test]
    fn finds_the_camera() {
        let want: Pose = [0.012, -0.02, 0.015, 0.01];
        // The second picture shows at the moved place what the first one had.
        let (w, h) = (480.0, 270.0);
        let b = seen(480, 270, |x, y| {
            let (px, py) = ((x - w / 2.0) / w - want[0], (y - h / 2.0) / w - want[1]);
            let (s, c) = (-want[2]).sin_cos();
            let z = (-want[3]).exp();
            cloud(z * (c * px - s * py) * w + w / 2.0, z * (s * px + c * py) * w + h / 2.0)
        });
        let got = camera(&seen(480, 270, cloud), &b).unwrap();
        for k in 0..4 {
            assert!((got[k] - want[k]).abs() < 0.0006, "{got:?}");
        }
        assert!(camera(&seen(480, 270, cloud), &seen(480, 270, |x, y| cloud(y * 3.7 + 900.0, x * 2.9))).is_none());
    }
    #[test]
    fn a_steady_pan_stays() {
        let pan = vec![[0.01, 0.0, 0.0, 0.0]; 60];
        let (fix, size) = path(&pan, 18, true, 0.5625);
        assert!(size > 0.999 && fix.iter().all(|p| p[0].abs() < 1e-9));
        // One jolt disappears, and the edges stay hidden.
        let mut jolt = vec![[0.0; 4]; 60];
        (jolt[30][0], jolt[31][0]) = (0.02, -0.02);
        let (fix, size) = path(&jolt, 18, true, 0.5625);
        assert!((fix[30][0] - 0.02).abs() < 0.002 && size > 0.95);
        assert!(fix.iter().all(|p| room(p, 0.5625) >= size - 1e-6));
    }
    #[test]
    fn a_frame_between() {
        let k = Kind { w: 320, h: 180, sub: [2, 2], bits: 10, alpha: false, full: false, rgb: false };
        // A disk that moves in front of clouds, in 10 bits.
        let draw = |d: f64| -> Pic {
            let at = |x: f64, y: f64| {
                let inside = (28.0 - (x - 120.0 - d).hypot(y - 90.0)).clamp(-0.5, 0.5) as f32 + 0.5;
                (cloud(x, y) * (1.0 - inside) + (cloud(x * 1.7 - d * 1.7, y * 1.7) * 0.3 + 170.0) * inside) * 4.0
            };
            let mut p: Pic = (0..320 * 180).map(|i| at((i % 320) as f64, (i / 320) as f64).round() as u16).collect();
            p.extend(vec![512; 160 * 90 * 2]);
            p
        };
        let (a, b, want) = (draw(0.0), draw(12.0), draw(6.0));
        let pair = Pair::new(&Levels::new(gray(&a, &k, 1)), &Levels::new(gray(&b, &k, 1)));
        assert!(!pair.cut);
        let got = tween(&a, &b, &k, &pair, 1, 0.5);
        let e = |p: &Pic| p[..320 * 180].iter().zip(&want).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / 57600.0;
        let mix: Pic = a.iter().zip(&b).map(|(a, b)| (a + b) / 2).collect();
        assert!(e(&got) < e(&mix) / 12.0, "{} against {}", e(&got), e(&mix));
        assert!(got[320 * 180..].iter().all(|v| *v == 512));
    }
}
