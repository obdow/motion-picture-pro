//! Runs in the helper. Erases an object by showing what is really behind it, taken from other moments of the
//! clip. Only what the camera never saw is painted in by a model.
use crate::ai::*;
use crate::compose::{M3, inv3, mul};
use crate::media::Res;
use crate::model::Fps;
use crate::vision::{Raw, plane};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

const ONE: M3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
fn norm(m: M3) -> M3 {
    let k = if m[8] != 0.0 { m[8] } else { 1.0 };
    m.map(|v| v / k)
}
fn solve(m: &mut [[f64; 8]; 8], x: &mut [f64; 8]) -> bool {
    for c in 0..8 {
        let p = (c..8).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())).unwrap();
        if m[p][c].abs() < 1e-9 {
            return false;
        }
        m.swap(c, p);
        x.swap(c, p);
        for r in c + 1..8 {
            let f = m[r][c] / m[c][c];
            for k in c..8 {
                m[r][k] -= f * m[c][k];
            }
            x[r] -= f * x[c];
        }
    }
    for c in (0..8).rev() {
        for k in c + 1..8 {
            x[c] -= m[c][k] * x[k];
        }
        x[c] /= m[c][c];
    }
    true
}
/// A small gray picture, and where the background shows in it.
#[derive(Clone)]
struct Level {
    w: usize,
    h: usize,
    g: Vec<f32>,
    v: Vec<f32>,
}
fn half(a: &Level) -> Level {
    let (w, h) = (a.w / 2, a.h / 2);
    let four = |l: &[f32], i: usize| {
        let p = i / w * 2 * a.w + i % w * 2;
        [l[p], l[p + 1], l[p + a.w], l[p + a.w + 1]]
    };
    let g = (0..w * h).map(|i| four(&a.g, i).iter().sum::<f32>() / 4.0).collect();
    let v = (0..w * h).map(|i| four(&a.v, i).iter().fold(1.0, |m: f32, v| m.min(*v))).collect();
    Level { w, h, g, v }
}
fn blur3(a: &[f32], w: usize, h: usize) -> Vec<f32> {
    let t: Vec<f32> = (0..w * h)
        .map(|p| (a[p - (p % w > 0) as usize] + 2.0 * a[p] + a[p + (p % w < w - 1) as usize]) / 4.0)
        .collect();
    (0..w * h)
        .map(|p| (t[if p >= w { p - w } else { p }] + 2.0 * t[p] + t[if p + w < w * h { p + w } else { p }]) / 4.0)
        .collect()
}
fn pyramid(g: Vec<f32>, v: Vec<f32>, w: usize, h: usize) -> Vec<Level> {
    let mut l = vec![Level { w, h, g: blur3(&g, w, h), v }];
    while l.len() < 4 && l[l.len() - 1].w > 60 {
        l.push(half(&l[l.len() - 1]));
    }
    l
}
/// How the background moved: gives places of `a` (0 to 1) as places of `b`. `weight` favors the area around the object.
fn align(a: &[Level], b: &[Level], start: M3, weight: Option<&[f32]>, times: usize) -> (M3, f64) {
    let (mut m, mut err) = (start, 1e9f64);
    let top = a.len().min(b.len()) - 1;
    for n in (0..=top).rev() {
        let (la, lb) = (&a[n], &b[n]);
        let (w, h) = (la.w, la.h);
        let step = if n == 0 && w > 200 { 2 } else { 1 };
        let near = weight.map(|q| plane(q, a[0].w, a[0].h, (w, h)));
        let (bw, bh) = (lb.w as f64, lb.h as f64);
        for turn in 0..times {
            let (mut k, mut r) = ([[0f64; 8]; 8], [0f64; 8]);
            let (mut e, mut sum, mut got) = (0f64, 0f64, 0);
            let sig = if turn == 0 && n == top { 20.0 } else { (err * 1.5).clamp(2.0, 20.0) };
            for y in (1..h - 1).step_by(step) {
                for x in (1..w - 1).step_by(step) {
                    let p = y * w + x;
                    if la.v[p] < 0.99 {
                        continue;
                    }
                    let (px, py) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
                    let z = m[6] * px + m[7] * py + m[8];
                    let (qx, qy) = ((m[0] * px + m[1] * py + m[2]) / z, (m[3] * px + m[4] * py + m[5]) / z);
                    let (u, v) = (qx * bw - 0.5, qy * bh - 0.5);
                    if !(u >= 1.0 && v >= 1.0 && u < bw - 2.0 && v < bh - 2.0) {
                        continue;
                    }
                    let q = v as usize * lb.w + u as usize;
                    if lb.v[q] < 0.99 || lb.v[q + lb.w + 1] < 0.99 {
                        continue;
                    }
                    let (f, g) = (u.fract(), v.fract());
                    let at = |q: usize| {
                        let l = |i: usize| lb.g[i] as f64;
                        (l(q) * (1.0 - f) + l(q + 1) * f) * (1.0 - g) + (l(q + lb.w) * (1.0 - f) + l(q + lb.w + 1) * f) * g
                    };
                    let d = at(q) - la.g[p] as f64;
                    let t = (d / sig).powi(2);
                    if t > 9.0 {
                        continue;
                    }
                    let gx = (at(q + 1) - at(q - 1)) / 2.0 * bw;
                    let gy = (at(q + lb.w) - at(q - lb.w)) / 2.0 * bh;
                    let wt = near.as_ref().map_or(1.0, |n| n[p] as f64) / (1.0 + t).powi(2);
                    let s = -(gx * qx + gy * qy);
                    let j = [gx * px, gx * py, gx, gy * px, gy * py, gy, s * px, s * py].map(|v| v / z);
                    for i in 0..8 {
                        let ji = j[i] * wt;
                        r[i] -= ji * d;
                        for c in i..8 {
                            k[i][c] += ji * j[c];
                        }
                    }
                    e += d.abs() * wt;
                    sum += wt;
                    got += 1;
                }
            }
            if got < 60 || sum <= 0.0 {
                return (m, 1e9);
            }
            for i in 0..8 {
                for c in 0..i {
                    k[i][c] = k[c][i];
                }
                k[i][i] *= 1.001;
            }
            // Perspective changes little between two moments, so it is held back.
            k[6][6] += sum * 40.0;
            k[7][7] += sum * 40.0;
            err = e / sum;
            if !solve(&mut k, &mut r) {
                break;
            }
            (0..8).for_each(|i| m[i] += r[i]);
            let moved = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                .iter()
                .map(|(x, y)| ((r[0] * x + r[1] * y + r[2]).abs() * w as f64).max((r[3] * x + r[4] * y + r[5]).abs() * h as f64))
                .fold(0.0, f64::max);
            if moved < 0.01 {
                break;
            }
        }
    }
    (m, err)
}
/// Grows a mask by some pixels.
fn dilate(a: &[u8], w: usize, h: usize, r: i64) -> Vec<u8> {
    let run = |s: &[u8], n: usize, m: usize, sx: usize, sy: usize| {
        let mut d = vec![0u8; w * h];
        for j in 0..m {
            let mut last = -1_000_000_000i64;
            for i in 0..n {
                let p = j * sy + i * sx;
                if s[p] > 100 {
                    last = i as i64;
                }
                if i as i64 - last <= r {
                    d[p] = 255;
                }
            }
            last = 1_000_000_000;
            for i in (0..n).rev() {
                let p = j * sy + i * sx;
                if s[p] > 100 {
                    last = i as i64;
                }
                if last - i as i64 <= r {
                    d[p] = 255;
                }
            }
        }
        d
    };
    let t = run(a, w, h, 1, w);
    run(&t, h, w, w, 1)
}
/// Spreads three colors from where they are known into where they are not, smoothly.
fn spread(v: &[f32], k: &[f32], w: usize, h: usize) -> Vec<f32> {
    if w <= 2 || h <= 2 {
        let s: f32 = k.iter().sum();
        let mut c = [0f32; 3];
        for (i, k) in k.iter().enumerate() {
            (0..3).for_each(|q| c[q] += v[i * 3 + q] * k);
        }
        let c = if s > 0.0 { c.map(|c| c / s) } else { [0.0; 3] };
        return (0..w * h * 3).map(|i| c[i % 3]).collect();
    }
    let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
    let (mut sv, mut sk) = (vec![0f32; sw * sh * 3], vec![0f32; sw * sh]);
    for p in (0..w * h).filter(|p| k[*p] > 0.0) {
        let q = p / w / 2 * sw + p % w / 2;
        sk[q] += k[p];
        (0..3).for_each(|c| sv[q * 3 + c] += v[p * 3 + c] * k[p]);
    }
    for q in (0..sw * sh).filter(|q| sk[*q] > 0.0).collect::<Vec<_>>() {
        (0..3).for_each(|c| sv[q * 3 + c] /= sk[q]);
        sk[q] = sk[q].min(1.0);
    }
    let u = spread(&sv, &sk, sw, sh);
    let at = |i: usize, n: usize| {
        let v = ((i as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, n as f32 - 1.001);
        (v as usize, (v as usize + 1).min(n - 1), v.fract())
    };
    let mut o = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let (iy, jy, fy) = at(y, sh);
        for x in 0..w {
            let ((ix, jx, fx), p) = (at(x, sw), y * w + x);
            let z = k[p].min(1.0);
            for c in 0..3 {
                let g = |x: usize, y: usize| u[(y * sw + x) * 3 + c];
                let up = (g(ix, iy) * (1.0 - fx) + g(jx, iy) * fx) * (1.0 - fy) + (g(ix, jy) * (1.0 - fx) + g(jx, jy) * fx) * fy;
                o.push(v[p * 3 + c] * z + up * (1.0 - z));
            }
        }
    }
    o
}
/// The masks of the object, picture by picture. Several count as one.
enum Holes {
    Film(Reel, usize),
    Raw { f: Raw2, w: usize, h: usize, n: usize },
}
struct Raw2(std::fs::File);
impl Raw2 {
    fn get(&mut self, at: usize, n: usize) -> Res<Vec<f32>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut b = vec![0; n];
        self.0.seek(SeekFrom::Start(at as u64)).and_then(|_| self.0.read_exact(&mut b)).map_err(|e| e.to_string())?;
        Ok(b.into_iter().map(|v| v as f32).collect())
    }
}
fn holes(l: &mut [Holes], i: usize, w: usize, h: usize) -> Res<Vec<u8>> {
    let mut o = vec![0u8; w * h];
    for x in l {
        let b = match x {
            Holes::Film(r, last) => match r.gray(i) {
                Ok(b) => {
                    *last = i;
                    b
                }
                Err(_) => r.gray(*last)?,
            },
            Holes::Raw { f, w: mw, h: mh, n } => {
                let b = f.get(i.min(*n - 1) * *mw * *mh, *mw * *mh)?;
                plane(&b, *mw, *mh, (w, h)).into_iter().map(|v| v as u8).collect()
            }
        };
        o.iter_mut().zip(b).for_each(|(o, b)| *o = (*o).max(b));
    }
    Ok(o)
}
/// A moment that others borrow from.
struct Anchor {
    i: usize,
    d: Vec<u8>,
    hole: Vec<u8>,
    /// Where it was painted in.
    made: Vec<bool>,
    py: Vec<Level>,
    to0: M3,
}
#[derive(Clone, Copy)]
struct Bounds {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    n: usize,
}
struct Job {
    w: usize,
    h: usize,
    sw: usize,
    sh: usize,
    grow: usize,
    near: HashMap<(usize, usize), M3>,
}
fn dist(a: &[f32], b: &[f32]) -> f32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}
impl Job {
    fn small(&self, d: &[u8], hole: &[u8]) -> Vec<Level> {
        let (w, h, sw, sh) = (self.w, self.h, self.sw, self.sh);
        let (mut g, mut v) = (vec![0f32; sw * sh], vec![0f32; sw * sh]);
        for i in 0..sw * sh {
            let (x, y) = (i % sw, i / sw);
            let (x0, y0) = (x * w / sw, y * h / sh);
            let (x1, y1) = (((x + 1) * w / sw).max(x0 + 1), ((y + 1) * h / sh).max(y0 + 1));
            let (mut s, mut n, mut any) = (0f32, 0f32, false);
            for q in (y0..y1).step_by(2) {
                for p in (x0..x1).step_by(2).map(|p| q * w + p) {
                    s += d[p * 3] as f32 * 0.21 + d[p * 3 + 1] as f32 * 0.72 + d[p * 3 + 2] as f32 * 0.07;
                    any |= hole[p] > 0;
                    n += 1.0;
                }
            }
            (g[i], v[i]) = (s / n, if any { 0.0 } else { 1.0 });
        }
        pyramid(g, v, sw, sh)
    }
    fn ring(&self, hole: &[u8]) -> Vec<f32> {
        let (sw, sh) = (self.sw, self.sh);
        let one = |i: usize| (hole[(i / sw * 2 + 1) * self.h / (2 * sh) * self.w + (i % sw * 2 + 1) * self.w / (2 * sw)] > 0) as u8 as f32;
        let mut q: Vec<f32> = (0..sw * sh).map(one).collect();
        for _ in 0..24 {
            q = blur3(&q, sw, sh);
        }
        q.into_iter().map(|v| 0.08 + (v * 4.0).min(1.0)).collect()
    }
    fn bounds(&self, h: impl Fn(usize) -> bool) -> Option<Bounds> {
        let mut b = Bounds { x0: self.w, y0: self.h, x1: 0, y1: 0, n: 0 };
        for p in (0..self.w * self.h).filter(|p| h(*p)) {
            let (x, y) = (p % self.w, p / self.w);
            b = Bounds { x0: b.x0.min(x), y0: b.y0.min(y), x1: b.x1.max(x), y1: b.y1.max(y), n: b.n + 1 };
        }
        (b.n > 0).then_some(b)
    }
    /// The area around bounds with some room: left, top, width, height.
    fn room(&self, b: Bounds, pad: usize) -> [usize; 4] {
        let (x, y) = (b.x0.saturating_sub(pad), b.y0.saturating_sub(pad));
        [x, y, (b.x1 + pad + 1).min(self.w) - x, (b.y1 + pad + 1).min(self.h) - y]
    }
    /// Fills the hole of picture `i` from the anchors. `need` marks what is still missing afterwards.
    #[allow(clippy::too_many_arguments)]
    fn borrow(&mut self, l: &[Anchor], i: usize, d: &mut [u8], hole: &[u8], py: &[Level], to: M3, made: bool, need: &mut [bool]) -> usize {
        // Up to MAX looks at every pixel. The nearest moments come first, then ones spread across the clip,
        // so that something passing by can be outvoted.
        const MAX: usize = 7;
        let Some(b) = self.bounds(|p| hole[p] > 0) else { return 0 };
        let (w, h) = (self.w, self.h);
        let [x0, y0, bw, bh] = self.room(b, self.grow.max(6));
        let n = bw * bh;
        let ring = self.ring(hole);
        let at = |p: usize| (y0 + p / bw) * w + x0 + p % bw;
        let (mut cnt, mut open) = (vec![0u8; n], b.n);
        let (mut val, mut far, mut art) = (vec![0f32; n * MAX * 3], vec![0f32; n * MAX], vec![false; n * MAX]);
        let mut by: Vec<&Anchor> = l.iter().filter(|a| a.i != i || made).collect();
        by.sort_by_key(|a| a.i.abs_diff(i));
        let rest = by.split_off(by.len().min(4));
        let hop = (rest.len() / 10).max(1);
        by.extend((0..hop).flat_map(|o| rest.iter().skip(o).step_by(hop)));
        let mut used = 0;
        for a in by {
            if open == 0 || used >= 24 {
                break;
            }
            let m = match self.near.get(&(i, a.i)) {
                Some(m) => *m,
                None => {
                    let (m, err) = align(py, &a.py, norm(mul(inv3(a.to0), to)), Some(&ring), 8);
                    if err > 28.0 {
                        continue;
                    }
                    self.near.insert((i, a.i), m);
                    m
                }
            };
            let mut hit = 0;
            let (mut seam, mut sk, mut tmp, mut ok) = (vec![0f32; n * 3], vec![0f32; n], vec![0f32; n * 3], vec![0u8; n]);
            for p in 0..n {
                let whole = at(p);
                let inside = hole[whole] > 0;
                if inside && cnt[p] as usize >= MAX {
                    continue;
                }
                let (x, y) = (((p % bw + x0) as f64 + 0.5) / w as f64, ((p / bw + y0) as f64 + 0.5) / h as f64);
                let z = m[6] * x + m[7] * y + m[8];
                let u = (m[0] * x + m[1] * y + m[2]) / z * w as f64 - 0.5;
                let v = (m[3] * x + m[4] * y + m[5]) / z * h as f64 - 0.5;
                if !(u >= -0.5 && v >= -0.5 && u <= w as f64 - 0.5 && v <= h as f64 - 0.5) {
                    continue;
                }
                let (u, v) = (u.clamp(0.0, w as f64 - 1.001), v.clamp(0.0, h as f64 - 1.001));
                let q = v as usize * w + u as usize;
                if !made {
                    if [q, q + 1, q + w, q + w + 1].iter().any(|q| a.hole[*q] > 0) {
                        continue;
                    }
                } else if a.hole[q] > 0 && !a.made[q] || a.hole[q + w + 1] > 0 && !a.made[q + w + 1] {
                    continue;
                }
                let (f, g) = (u.fract() as f32, v.fract() as f32);
                for c in 0..3 {
                    let s = |i: usize| a.d[i * 3 + c] as f32;
                    tmp[p * 3 + c] = (s(q) * (1.0 - f) + s(q + 1) * f) * (1.0 - g) + (s(q + w) * (1.0 - f) + s(q + w + 1) * f) * g;
                }
                ok[p] = if made && a.made[q] { 2 } else { 1 };
                if inside {
                    hit += 1;
                } else {
                    let mut e = 0.0;
                    for c in 0..3 {
                        let v = d[whole * 3 + c] as f32 - tmp[p * 3 + c];
                        seam[p * 3 + c] = v;
                        e += v.abs();
                    }
                    sk[p] = (e < 75.0) as u8 as f32;
                }
            }
            if hit < 12 {
                continue;
            }
            used += 1;
            // The light may have changed between the two moments. The edge of the hole shows by how much.
            let sm = spread(&seam, &sk, bw, bh);
            for p in 0..n {
                if ok[p] == 0 || cnt[p] as usize >= MAX || hole[at(p)] == 0 {
                    continue;
                }
                let o = p * MAX + cnt[p] as usize;
                (0..3).for_each(|c| val[o * 3 + c] = (tmp[p * 3 + c] + sm[p * 3 + c].clamp(-30.0, 30.0)).clamp(0.0, 255.0).round());
                (far[o], art[o]) = (a.i.abs_diff(i) as f32, ok[p] == 2);
                cnt[p] += 1;
                open -= (cnt[p] as usize == MAX) as usize;
            }
        }
        let mut left = 0;
        for p in 0..n {
            let whole = at(p);
            need[whole] = false;
            if hole[whole] == 0 {
                continue;
            }
            let (k, o) = (cnt[p] as usize, p * MAX);
            let v = |a: usize| &val[(o + a) * 3..(o + a) * 3 + 3];
            let mut best: Option<(usize, f32)> = None;
            for a in 0..k {
                let s: f32 = (0..k).filter(|e| dist(v(a), v(*e)) < 60.0).map(|e| if art[o + e] { 0.6 } else { 1.0 }).sum();
                let s = s + 0.3 / (1.0 + far[o + a]);
                if s > best.map_or(0.0, |b| b.1) {
                    best = Some((a, s));
                }
            }
            // Seen only once, or nobody agrees: probably something passing in front, not the background.
            let Some((a, _)) = best.filter(|(a, s)| *s >= 1.9 || art[o + a]) else {
                need[whole] = true;
                left += 1;
                continue;
            };
            let (mut c, mut t) = ([0f32; 3], 0f32);
            for e in (0..k).filter(|e| dist(v(a), v(*e)) < 60.0) {
                let z = 1.0 / (1.0 + far[o + e]).powi(2);
                (0..3).for_each(|q| c[q] += v(e)[q] * z);
                t += z;
            }
            (0..3).for_each(|q| d[whole * 3 + q] = (c[q] / t + 0.5) as u8);
        }
        left
    }
    /// The model invents what was never visible.
    fn paint(&self, models: &mut Models, file: &str, d: &mut [u8], need: &[bool]) -> Res<()> {
        const N: usize = 512;
        let Some(b) = self.bounds(|p| need[p]) else { return Ok(()) };
        let (w, h) = (self.w, self.h);
        let s = ((((b.x1 - b.x0).max(b.y1 - b.y0)) as f64 * 1.8 + 48.0).round() as usize).min(w.max(h));
        let (sw, sh) = (s.min(w), s.min(h));
        let x0 = ((b.x0 + b.x1).saturating_sub(sw) / 2).min(w - sw);
        let y0 = ((b.y0 + b.y1).saturating_sub(sh) / 2).min(h - sh);
        let (mut im, mut mk) = (vec![0f32; 3 * N * N], vec![0f32; N * N]);
        for i in 0..N * N {
            let (x, y) = (i % N, i / N);
            let (a, b) = (x * sw / N, y * sh / N);
            let (a1, b1) = (((x + 1) * sw / N).max(a + 1), ((y + 1) * sh / N).max(b + 1));
            let (mut c, mut n) = ([0f32; 3], 0f32);
            for q in b..b1.min(sh) {
                for p in (a..a1.min(sw)).map(|p| (q + y0) * w + p + x0) {
                    (0..3).for_each(|k| c[k] += d[p * 3 + k] as f32 / 255.0);
                    if need[p] {
                        mk[i] = 1.0;
                    }
                    n += 1.0;
                }
            }
            (0..3).for_each(|k| im[k * N * N + i] = c[k] / n.max(1.0));
        }
        let n = N as i64;
        let r = models.run(file, &[("image", &tensor(im, &[1, 3, n, n])), ("mask", &tensor(mk, &[1, 1, n, n]))])?;
        let r = &r["fill"].d;
        for c in 0..3 {
            let q = plane(&r[c * N * N..(c + 1) * N * N], N, N, (sw, sh));
            for (i, v) in q.iter().enumerate() {
                let p = (i / sw + y0) * w + i % sw + x0;
                if need[p] {
                    d[p * 3 + c] = (v * 255.0 + 0.5) as u8;
                }
            }
        }
        Ok(())
    }
    /// A few stray pixels are left: they blend in from their surroundings.
    fn patch(&self, d: &mut [u8], need: &[bool]) {
        let Some(b) = self.bounds(|p| need[p]) else { return };
        let [x, y, w, h] = self.room(b, 8);
        let at = |p: usize| (y + p / w) * self.w + x + p % w;
        let k: Vec<f32> = (0..w * h).map(|p| (!need[at(p)]) as u8 as f32).collect();
        let v: Vec<f32> = (0..w * h * 3).map(|i| d[at(i / 3) * 3 + i % 3] as f32).collect();
        let o = spread(&v, &k, w, h);
        for i in (0..w * h * 3).filter(|i| k[i / 3] == 0.0) {
            d[at(i / 3) * 3 + i % 3] = (o[i] + 0.5) as u8;
        }
    }
}
pub fn erase(j: &Json) -> Res<Json> {
    let text = |k: &str| j[k].as_str().unwrap_or("").to_string();
    let (file, fps): (String, Fps) = (field(j, "file")?, field(j, "fps")?);
    let (a, b): (f64, f64) = (field(j, "a")?, field(j, "b")?);
    let (mw, mh): (f64, f64) = (field(j, "w")?, field(j, "h")?);
    let best = j["quality"] == "best";
    let f = fps.val();
    let n = (((b - a) * f).round() as usize).max(1);
    let k = (if best { 1920.0 } else { 1280.0 } / mw.max(mh)).min(1.0);
    let even = |v: f64| ((v * k / 2.0).round() as usize * 2).max(2);
    let (w, h) = (even(mw), even(mh));
    let px = w * h;
    let sw = (w.min(320) + 4) / 8 * 8;
    let sh = (((sw * h) as f64 / w as f64 / 8.0).round() as usize * 8).max(8);
    let grow = ((j["grow"].as_f64().unwrap_or(8.0) * h as f64 / 1080.0).round() as usize).max(2);
    // Not more moments than fit into memory.
    let step = (if best { 4 } else { 6 }).max((n * px * 3).div_ceil(1_100_000_000)).max(n.div_ceil(90));
    let mut job = Job { w, h, sw, sh, grow, near: HashMap::new() };
    let mut masks = || -> Res<Vec<Holes>> {
        let l = j["masks"].as_array().ok_or("Choose a mask first")?;
        l.iter()
            .map(|m| {
                Ok(if let Some(r) = m["raw"].as_str() {
                    let f = Raw2(std::fs::File::open(r).map_err(|e| e.to_string())?);
                    Holes::Raw { f, w: field(m, "w")?, h: field(m, "h")?, n: field(m, "n")? }
                } else {
                    let off = (a - m["a"].as_f64().unwrap_or(0.0)).max(0.0);
                    Holes::Film(Reel::open(m["path"].as_str().unwrap_or(""), off, f, w, h, false)?, 0)
                })
            })
            .collect()
    };
    // 1. Goes through the clip once: how the background moves, and a set of moments to borrow from.
    let (mut reel, mut ms) = (Reel::open(&file, a, f, w, h, false)?, masks()?);
    let (mut l, mut hs): (Vec<Anchor>, Vec<M3>) = (vec![], vec![]);
    let (mut prev, mut cur): (Option<Vec<Level>>, M3) = (None, ONE);
    let mut count = 0;
    for i in 0..n {
        hold();
        let p = match reel.pic(i) {
            Ok(p) => p,
            Err(e) if i == 0 => return Err(e),
            Err(_) => break,
        };
        let hole = dilate(&holes(&mut ms, i, w, h)?, w, h, grow as i64);
        let py = job.small(&p.d, &hole);
        if let Some(b) = &prev {
            cur = norm(mul(cur, align(&py, b, ONE, None, 12).0));
        }
        hs.push(cur);
        if i % step == 0 || i == n - 1 {
            l.push(Anchor { i, d: p.d, hole, made: vec![false; px], py: py.clone(), to0: cur });
        }
        prev = Some(py);
        count += 1;
        if i % 5 == 4 {
            progress(0.3 * i as f64 / n as f64);
        }
    }
    // 2. Completes these moments. Painted areas are passed along, so the same invented detail stays put for the whole clip.
    let mut models = Models::default();
    let fill = format!("{}/lama.onnx", text("dir"));
    let mid = l.len() / 2;
    let mut order: Vec<usize> = (0..l.len()).collect();
    order.sort_by_key(|i| i.abs_diff(mid));
    let (mut painted, mut seen, mut whole) = (0, 0usize, 0usize);
    let mut need = vec![false; px];
    for (z, q) in order.iter().enumerate() {
        hold();
        let (i, hole, py, to) = (l[*q].i, l[*q].hole.clone(), l[*q].py.clone(), l[*q].to0);
        let mut d = l[*q].d.clone();
        need.fill(false);
        let all = hole.iter().filter(|v| **v > 0).count();
        let mut left = job.borrow(&l, i, &mut d, &hole, &py, to, false, &mut need);
        whole += all;
        seen += all - left;
        if left > 0 {
            let still = need.clone();
            if z > 0 {
                let rest: Vec<u8> = still.iter().map(|v| *v as u8 * 255).collect();
                need.fill(false);
                left = job.borrow(&l, i, &mut d, &rest, &py, to, true, &mut need);
            }
            if left > 24 {
                job.paint(&mut models, &fill, &mut d, &need)?;
                painted += 1;
            } else {
                job.patch(&mut d, &need);
            }
            let t = &mut l[*q];
            for p in (0..px).filter(|p| still[*p]) {
                t.made[p] = true;
                t.d[p * 3..p * 3 + 3].copy_from_slice(&d[p * 3..p * 3 + 3]);
            }
        }
        progress(0.3 + 0.2 * (z + 1) as f64 / l.len() as f64);
    }
    // 3. Goes through again and fills every picture.
    let mut film = Film::new(&text("out"), w, h, fps, 12)?;
    let mut mask = Film::new(&text("hole"), w, h, fps, 14)?;
    let (mut reel, mut ms) = (Reel::open(&file, a, f, w, h, false)?, masks()?);
    for i in 0..count {
        hold();
        let mut p = reel.pic(i)?;
        let hole = dilate(&holes(&mut ms, i, w, h)?, w, h, grow as i64);
        let py = job.small(&p.d, &hole);
        if job.borrow(&l, i, &mut p.d, &hole, &py, hs[i], true, &mut need) > 0 {
            job.patch(&mut p.d, &need);
        }
        job.near.retain(|k, _| k.0 != i);
        film.rgb(&p.d)?;
        mask.gray(&hole)?;
        if i % 3 == 2 {
            progress(0.5 + 0.49 * i as f64 / count as f64);
        }
    }
    film.end()?;
    mask.end()?;
    Ok(json!({ "frames": count, "real": if whole > 0 { seen as f64 / whole as f64 } else { 1.0 }, "painted": painted }))
}
