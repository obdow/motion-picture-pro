//! Runs in the helper: finding faces, cutting out people, and selecting and following any object.
use crate::ai::*;
use crate::lut::{from_base64, to_base64};
use crate::media::Res;
use crate::model::Fps;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom, Write};

/// A click: 1 adds, 0 takes away, 2 and 3 are the corners of a box.
#[derive(Clone, Copy, Deserialize, Serialize, Debug)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
    pub l: i32,
}
pub fn sig(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-30.0, 30.0)).exp())
}
fn pack(a: &[f32], th: f32) -> String {
    let mut b = vec![0u8; a.len().div_ceil(8)];
    a.iter().enumerate().filter(|v| *v.1 > th).for_each(|(i, _)| b[i >> 3] |= 1 << (i & 7));
    to_base64(&b)
}
fn unpack(s: &str, n: usize) -> Vec<f32> {
    let b = from_base64(s).unwrap_or_default();
    (0..n).map(|i| (b.get(i >> 3).copied().unwrap_or(0) >> (i & 7) & 1) as f32).collect()
}
/// Resizes one plane, or a part of it, smoothly.
pub fn plane(a: &[f32], w: usize, h: usize, to: (usize, usize)) -> Vec<f32> {
    part(a, w, h, to, [0.0, 0.0, w as f32, h as f32])
}
fn part(a: &[f32], w: usize, h: usize, (tw, th): (usize, usize), [x0, y0, sw, sh]: [f32; 4]) -> Vec<f32> {
    let at = |i: usize, o: f32, s: f32, n: usize, lim: usize| {
        let u = (o + (i as f32 + 0.5) * s / n as f32 - 0.5).clamp(0.0, (lim as f32 - 1.001).max(0.0));
        (u as usize, (u as usize + 1).min(lim - 1), u.fract())
    };
    let xs: Vec<_> = (0..tw).map(|x| at(x, x0, sw, tw, w)).collect();
    let mut o = Vec::with_capacity(tw * th);
    for y in 0..th {
        let (p, q, g) = at(y, y0, sh, th, h);
        let (p, q) = (p * w, q * w);
        o.extend(xs.iter().map(|&(j, k, f)| (a[p + j] * (1.0 - f) + a[p + k] * f) * (1.0 - g) + (a[q + j] * (1.0 - f) + a[q + k] * f) * g));
    }
    o
}
/// Part of a picture as the square that a model wants. Averages when it shrinks.
fn input(p: &Pic, n: usize, [x0, y0, sw, sh]: [f32; 4]) -> Vec<f32> {
    let (kx, ky) = (sw / n as f32, sh / n as f32);
    let times = |k: f32| (k.round() as usize).clamp(1, 4);
    let (nx, ny) = (times(kx), times(ky));
    let area = n * n;
    let mut o = vec![0f32; 3 * area];
    for y in 0..n {
        for x in 0..n {
            let mut c = [0f32; 3];
            if nx > 1 || ny > 1 {
                for j in 0..ny {
                    for i in 0..nx {
                        let u = (x0 + (x as f32 + (i as f32 + 0.5) / nx as f32) * kx).clamp(0.0, p.w as f32 - 1.0) as usize;
                        let v = (y0 + (y as f32 + (j as f32 + 0.5) / ny as f32) * ky).clamp(0.0, p.h as f32 - 1.0) as usize;
                        let q = (v * p.w + u) * 3;
                        (0..3).for_each(|k| c[k] += p.d[q + k] as f32);
                    }
                }
            } else {
                let u = (x0 + (x as f32 + 0.5) * kx - 0.5).clamp(0.0, p.w as f32 - 1.001);
                let v = (y0 + (y as f32 + 0.5) * ky - 0.5).clamp(0.0, p.h as f32 - 1.001);
                let (f, e, q) = (u.fract(), v.fract(), (v as usize * p.w + u as usize) * 3);
                let z = q + p.w * 3;
                for k in 0..3 {
                    let g = |i: usize| p.d[i + k] as f32;
                    c[k] = (g(q) * (1.0 - f) + g(q + 3) * f) * (1.0 - e) + (g(z) * (1.0 - f) + g(z + 3) * f) * e;
                }
            }
            (0..3).for_each(|k| o[y * n + x + k * area] = c[k] / (255 * nx * ny) as f32);
        }
    }
    o
}
/// What the model saw in a picture.
#[derive(Clone)]
struct Feats([Tensor; 3]);
struct Found {
    m: Vec<f32>,
    ptr: Vec<f32>,
    seen: bool,
    iou: f32,
    level: i32,
}
/// The parts of the selection model at one working size: 1024 (best) or 512 (fast).
struct Select<'a> {
    models: &'a mut Models,
    dir: String,
    best: bool,
    nomem: Vec<f32>,
    /// Sides of the features, the picture and the mask.
    g: usize,
    z: usize,
    m: usize,
}
impl<'a> Select<'a> {
    fn new(models: &'a mut Models, dir: &str, best: bool) -> Res<Self> {
        let b = std::fs::read(format!("{dir}/nomem.bin")).map_err(|e| format!("A model file is missing: {e}"))?;
        let nomem = b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let g = if best { 64 } else { 32 };
        Ok(Select { models, dir: dir.into(), best, nomem, g, z: g * 16, m: g * 4 })
    }
    fn run(&mut self, name: &str, feed: &Named) -> Res<Out> {
        self.models.run(&format!("{}/{name}-{}.onnx", self.dir, if self.best { "best" } else { "fast" }), feed)
    }
    fn encode(&mut self, img: Vec<f32>) -> Res<Feats> {
        let z = self.z as i64;
        let mut o = self.run("encoder", &[("image", &tensor(img, &[1, 3, z, z]))])?;
        let mut take = |k: &str| o.remove(k).ok_or("The model gave no answer".to_string());
        Ok(Feats([take("f0")?, take("f1")?, take("f2")?]))
    }
    fn blank(&self, f: &Feats) -> Tensor {
        let n = self.g * self.g;
        let d = f.0[2].d.iter().enumerate().map(|(i, v)| v + self.nomem[i / n]).collect();
        tensor(d, &[1, 256, self.g as i64, self.g as i64])
    }
    /// `level`: none picks the most confident guess, 0 to 2 pick by size from small to large.
    fn decode(&mut self, feat: &Tensor, f: &Feats, pts: &[Pt], mask: Option<&[f32]>, multi: bool, level: Option<usize>) -> Res<Found> {
        let n = pts.len().max(1);
        let (mut p, mut l) = (vec![0f32; n * 2], vec![-1f32; n]);
        for (i, q) in pts.iter().enumerate() {
            (p[i * 2], p[i * 2 + 1], l[i]) = ((q.x * self.z as f64) as f32, (q.y * self.z as f64) as f32, q.l as f32);
        }
        let (m, s) = (self.m as i64, self.m * self.m);
        let n = n as i64;
        let feed = [
            ("feat", feat),
            ("f0", &f.0[0]),
            ("f1", &f.0[1]),
            ("points", &tensor(p, &[1, n, 2])),
            ("labels", &tensor(l, &[1, n])),
            ("mask", &tensor(mask.map_or_else(|| vec![0.0; s], |m| m.to_vec()), &[1, 1, m, m])),
            ("blank", &tensor(vec![if mask.is_some() { 0.0 } else { 1.0 }], &[1])),
        ];
        let r = self.run("decoder", &feed)?;
        let (m, iou, ptr, obj) = (&r["masks"].d, &r["iou"].d, &r["ptr"].d, r["obj"].d[0]);
        let area = |i: usize, th: f32| m[i * s..(i + 1) * s].iter().filter(|v| **v > th).count();
        let mut by_size = [1, 2, 3];
        by_size.sort_by_key(|i| area(*i, 0.0));
        let top = [1usize, 2, 3].into_iter().max_by(|a, b| iou[*a].total_cmp(&iou[*b])).unwrap();
        let i = if multi {
            level.map_or(top, |l| by_size[l.min(2)])
        } else {
            let b = area(0, -0.05);
            if b > 0 && (area(0, 0.05) as f32) / (b as f32) < 0.98 { top } else { 0 }
        };
        let q = if multi { i } else { 0 };
        Ok(Found {
            m: if obj > 0.0 { m[i * s..(i + 1) * s].to_vec() } else { vec![-1024.0; s] },
            ptr: ptr[q * 256..q * 256 + 256].to_vec(),
            seen: obj > 0.0,
            iou: iou[i],
            level: if multi { by_size.iter().position(|x| *x == i).unwrap() as i32 } else { -1 },
        })
    }
    /// Looks again, closer: runs the model on just the area around the object, so its edge gets far more
    /// detail. Gives back 0 to 1 at the size of the picture.
    fn sharpen(&mut self, p: &Pic, logit: &[f32], w: usize, h: usize) -> Res<Vec<f32>> {
        let s = self.m;
        let mut out = plane(logit, s, s, (w, h));
        let (mut b, mut n) = ([s, s, 0, 0], 0);
        for (i, _) in logit.iter().enumerate().filter(|v| *v.1 > 0.0) {
            let (x, y) = (i % s, i / s);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            n += 1;
        }
        if n >= 6 {
            let (sf, pw, ph) = (s as f32, p.w as f32, p.h as f32);
            let b = b.map(|v| v as f32);
            let side = ((b[2] - b[0] + 1.0) / sf * pw).max((b[3] - b[1] + 1.0) / sf * ph) * 1.35 + 24.0;
            let (cw, ch) = (side.min(pw), side.min(ph));
            let cx = ((b[0] + b[2] + 1.0) / 2.0 / sf * pw - cw / 2.0).clamp(0.0, pw - cw);
            let cy = ((b[1] + b[3] + 1.0) / 2.0 / sf * ph - ch / 2.0).clamp(0.0, ph - ch);
            if cw * ch < pw * ph * 0.6 {
                let f = self.encode(input(p, self.z, [cx, cy, cw, ch]))?;
                let mut pr = part(logit, s, s, (s, s), [cx / pw * sf, cy / ph * sf, cw / pw * sf, ch / ph * sf]);
                pr.iter_mut().for_each(|v| *v = v.clamp(-10.0, 10.0));
                let blank = self.blank(&f);
                let r = self.decode(&blank, &f, &[], Some(&pr), false, None)?;
                let both = pr.iter().zip(&r.m).filter(|(a, b)| **a > 0.0 && **b > 0.0).count();
                let any = pr.iter().zip(&r.m).filter(|(a, b)| **a > 0.0 || **b > 0.0).count();
                if r.seen && both as f32 / any.max(1) as f32 > 0.8 {
                    let (wf, hf) = (w as f32, h as f32);
                    let (x0, y0) = ((cx / pw * wf).ceil() as usize, (cy / ph * hf).ceil() as usize);
                    let (qw, qh) = (((cw / pw * wf) as usize).min(w - x0), ((ch / ph * hf) as usize).min(h - y0));
                    let q = plane(&r.m, s, s, (qw, qh));
                    for y in 0..qh {
                        out[(y + y0) * w + x0..][..qw].copy_from_slice(&q[y * qw..][..qw]);
                    }
                }
            }
        }
        out.iter_mut().for_each(|v| *v = sig(*v));
        Ok(out)
    }
}
/// Remembers what the object looked like in other pictures.
#[derive(Default)]
struct Memory {
    mem: BTreeMap<i64, Vec<f32>>,
    ptr: BTreeMap<i64, Vec<f32>>,
    clicked: Vec<i64>,
}
impl Memory {
    fn add(&mut self, s: &mut Select, i: i64, f: &Feats, logit: &[f32], ptr: Vec<f32>, hard: bool) -> Res<()> {
        let p = logit.iter().map(|v| if hard { (*v > 0.0) as u8 as f32 } else { sig(*v) }).collect();
        let m = s.m as i64;
        let o = s.run("remember", &[("f2", &f.0[2]), ("mask", &tensor(p, &[1, 1, m, m]))])?;
        self.mem.insert(i, o["memory"].d.to_vec());
        self.ptr.insert(i, ptr);
        if hard {
            self.clicked.push(i);
        }
        Ok(())
    }
    fn seed(&mut self, s: &mut Select, i: i64, f: &Feats, bits: &[f32]) -> Res<Vec<f32>> {
        let m: Vec<f32> = plane(bits, 256, 256, (s.m, s.m)).into_iter().map(|v| v * 20.0 - 10.0).collect();
        let r = s.decode(&f.0[2], f, &[], Some(&m), false, None)?;
        self.add(s, i, f, &m, r.ptr, true)?;
        Ok(m)
    }
    fn step(&mut self, s: &mut Select, i: i64, f: &Feats, dir: i64) -> Res<Found> {
        const N: usize = 512;
        let (mut mem, mut when, mut pt) = (vec![0f32; 7 * N * 64], vec![0f32; 49], vec![0f32; 16 * 256]);
        let mut bias = vec![-1e4f32; 7 * N + 64];
        (0..7).for_each(|k| when[k * 7] = 1.0);
        let mut near = self.clicked.clone();
        near.sort_by_key(|q| (q - i).abs());
        near.truncate(2);
        let mut l: Vec<(usize, i64)> = near.iter().map(|q| (0, *q)).collect();
        for k in 1..7 {
            let q = i - dir * (7 - k as i64);
            if l.len() < 7 && self.mem.contains_key(&q) && !l.iter().any(|u| u.1 == q) {
                l.push((k, q));
            }
        }
        for (n, (k, q)) in l.iter().enumerate() {
            mem[n * N * 64..(n + 1) * N * 64].copy_from_slice(&self.mem[q]);
            when[n * 7] = 0.0;
            when[n * 7 + 6 - k] = 1.0;
            bias[n * N..(n + 1) * N].fill(0.0);
        }
        let mut p = near;
        for d in 1..16 {
            let q = i - dir * d;
            if p.len() < 16 && self.ptr.contains_key(&q) && !p.contains(&q) {
                p.push(q);
            }
        }
        for (n, q) in p.iter().enumerate() {
            pt[n * 256..(n + 1) * 256].copy_from_slice(&self.ptr[q]);
            bias[7 * N + n * 4..7 * N + n * 4 + 4].fill(0.0);
        }
        let feed = [
            ("f2", &f.0[2]),
            ("memory", &tensor(mem, &[1, 7, 512, 64])),
            ("when", &tensor(when, &[7, 7])),
            ("pointers", &tensor(pt, &[1, 16, 256])),
            ("bias", &tensor(bias, &[1, 7 * 512 + 64])),
        ];
        let o = s.run("recall", &feed)?;
        let r = s.decode(&o["feat"], f, &[], None, true, None)?;
        self.add(s, i, f, &r.m, r.ptr.clone(), false)?;
        let c = &self.clicked;
        self.mem.retain(|k, _| c.contains(k) || (k - i).abs() <= 8);
        self.ptr.retain(|k, _| c.contains(k) || (k - i).abs() <= 17);
        Ok(r)
    }
}
/// Spreads the bright parts of a mask by some pixels, so that nothing thin is left behind at an edge.
fn widen(a: &mut [f32], w: usize, h: usize, r: usize) {
    let t: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w * w);
            a[y + x.saturating_sub(r)..=y + (x + r).min(w - 1)].iter().fold(0.0, |m: f32, v| m.max(*v))
        })
        .collect();
    for (i, o) in a.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *o = (y.saturating_sub(r)..=(y + r).min(h - 1)).fold(0.0, |m: f32, k| m.max(t[k * w + x]));
    }
}
fn bytes(a: &[f32]) -> Vec<u8> {
    a.iter().map(|v| (v * 255.0 + 0.5) as u8).collect()
}
fn fit(w: f64, h: f64, big: f64) -> (usize, usize) {
    let k = (big / w.max(h)).min(1.0);
    let even = |v: f64| ((v * k / 2.0).round() as usize * 2).max(2);
    (even(w), even(h))
}
/// The part of a file that an order is about.
#[derive(Deserialize)]
struct Span {
    file: String,
    #[serde(default)]
    out: String,
    w: f64,
    h: f64,
    fps: Fps,
    #[serde(default)]
    a: f64,
    #[serde(default)]
    b: f64,
}
impl Span {
    fn of(j: &Json) -> Res<Self> {
        serde_json::from_value(j.clone()).map_err(|e| e.to_string())
    }
    fn count(&self) -> usize {
        (((self.b - self.a) * self.fps.val()).round() as usize).max(1)
    }
}
#[derive(Default)]
pub struct Vision {
    models: Models,
    /// The last pictures that were clicked on, so that more clicks are answered at once.
    seen: Vec<(String, Pic, Feats)>,
}
impl Vision {
    pub fn run(&mut self, cmd: &str, j: &Json) -> Res<Json> {
        match cmd {
            "segment" => self.segment(j),
            "follow" => self.follow(j),
            "focus" => self.focus(j),
            "matte" => self.matte(j),
            _ => Err("Unknown order".into()),
        }
    }
    /// One picture, a few clicks: finds the object.
    fn segment(&mut self, j: &Json) -> Res<Json> {
        let o = Span::of(j)?;
        let (w, h) = fit(o.w, o.h, 1920.0);
        let t: f64 = field(j, "t")?;
        let pts: Vec<Pt> = field(j, "pts")?;
        let level: Option<f64> = field(j, "level")?;
        let base: Option<String> = field(j, "base")?;
        let mut m = Select::new(&mut self.models, j["dir"].as_str().unwrap_or(""), true)?;
        let key = format!("{}|{t:.4}", o.file);
        if !self.seen.iter().any(|s| s.0 == key) {
            let p = Reel::open(&o.file, t, o.fps.val(), w, h, j["still"].as_bool().unwrap_or(false))?.pic(0)?;
            let f = m.encode(input(&p, m.z, [0.0, 0.0, w as f32, h as f32]))?;
            self.seen.insert(0, (key.clone(), p, f));
            self.seen.truncate(3);
        }
        let (_, p, f) = self.seen.iter().find(|s| s.0 == key).unwrap();
        let last = *pts.last().ok_or("Click the object first")?;
        let blank = m.blank(f);
        let (mut lv, mut sure) = (-1, 1.0);
        let out = if let Some(b) = base.filter(|_| last.l < 2) {
            // A further click: finds what is under it by itself, then adds it or takes it away. What was
            // chosen before stays as it was.
            let was: Vec<f32> = plane(&unpack(&b, 65536), 256, 256, (m.m, m.m)).into_iter().map(|v| v * 20.0 - 10.0).collect();
            let size = |a: &[f32]| a.iter().filter(|v| **v > 0.0).count() as f32;
            let w0 = size(&was);
            let mut best: (f32, Option<Vec<f32>>) = (-1.0, None);
            for l in 0..3 {
                let r = m.decode(&blank, f, &[Pt { l: 1, ..last }], None, true, Some(l))?;
                if !r.seen {
                    continue;
                }
                let n = size(&r.m);
                let both = r.m.iter().zip(&was).filter(|(a, b)| **a > 0.0 && **b > 0.0).count() as f32;
                let fits = if last.l == 0 {
                    (if w0 - both > w0 * 0.12 { 1.0 } else { 0.15 }) * if n > 0.0 { both / n } else { 0.0 }
                } else if n > both {
                    1.0 - 0.5 * both / n
                } else {
                    0.05
                };
                if r.iou * fits > best.0 {
                    best = (r.iou * fits, Some(r.m));
                    sure = r.iou;
                }
            }
            let mut a = m.sharpen(p, &was, w, h)?;
            if let Some(b) = best.1 {
                let mut b = m.sharpen(p, &b, w, h)?;
                if last.l == 0 {
                    widen(&mut b, w, h, (w as f32 / 320.0).round() as usize + 1);
                }
                a.iter_mut().zip(&b).for_each(|(a, b)| *a = if last.l == 0 { a.min(1.0 - b) } else { a.max(*b) });
            }
            a
        } else {
            let r = m.decode(&blank, f, &pts, None, pts.len() == 1, level.map(|l| l.max(0.0) as usize))?;
            (lv, sure) = (r.level, r.iou);
            m.sharpen(p, &r.m, w, h)?
        };
        let mut film = Film::new(&o.out, w, h, Fps { num: 25, den: 1 }, 8)?;
        film.gray(&bytes(&out))?;
        film.end()?;
        let s = plane(&out, w, h, (256, 256));
        let area = s.iter().filter(|v| **v > 0.5).count() as f64 / 65536.0;
        Ok(json!({ "bits": pack(&s, 0.5), "area": area, "sure": sure, "level": lv }))
    }
    /// Follows a selection through a part of a file, forward and backward from the clicked pictures.
    fn follow(&mut self, j: &Json) -> Res<Json> {
        let o = Span::of(j)?;
        let best = j["quality"] == "best";
        let mut m = Select::new(&mut self.models, j["dir"].as_str().unwrap_or(""), best)?;
        let (fps, n) = (o.fps.val(), o.count());
        let (w, h) = fit(o.w, o.h, if best { 1920.0 } else { 1280.0 });
        let px = w * h;
        let mut seeds: BTreeMap<usize, Vec<f32>> = BTreeMap::new();
        for p in j["prompts"].as_array().into_iter().flatten() {
            if let (Some(b), Some(t)) = (p["m"].as_str(), p["t"].as_f64()) {
                seeds.insert((((t - o.a) * fps).round().max(0.0) as usize).min(n - 1), unpack(b, 65536));
            }
        }
        let first = *seeds.keys().next().ok_or("Click the object first")?;
        // The masks come out of order, so they wait in a file until all of them are there.
        let raw = Raw::new(format!("{}.raw", o.out))?;
        let (mut mem, mut done, mut lost) = (Memory::default(), 0usize, 0);
        let whole = [0.0, 0.0, w as f32, h as f32];
        let mut tick = || {
            done += 1;
            if done % 2 == 0 {
                progress(done as f64 / n as f64);
            }
            hold();
        };
        let open = || Reel::open(&o.file, o.a, fps, w, h, false);
        let mut reel = open()?;
        for (i, bits) in &seeds {
            let p = reel.pic(*i)?;
            let f = m.encode(input(&p, m.z, whole))?;
            let s = mem.seed(&mut m, *i as i64, &f, bits)?;
            raw.put(*i * px, &bytes(&m.sharpen(&p, &s, w, h)?))?;
            tick();
        }
        let mut one = |m: &mut Select, i: usize, p: &Pic, dir: i64| -> Res<()> {
            let f = m.encode(input(p, m.z, whole))?;
            let r = mem.step(m, i as i64, &f, dir)?;
            lost += !r.seen as usize;
            raw.put(i * px, &bytes(&m.sharpen(p, &r.m, w, h)?))?;
            tick();
            Ok(())
        };
        let mut last = n;
        for i in first + 1..n {
            // The end of a file is sometimes a little earlier than it says.
            let p = match reel.pic(i) {
                Ok(p) => p,
                Err(_) => {
                    last = i;
                    break;
                }
            };
            if !seeds.contains_key(&i) {
                one(&mut m, i, &p, 1)?;
            }
        }
        // Backward in pieces, because files can only be read forward.
        let piece = (400_000_000 / (px * 3)).clamp(8, 48);
        let mut hi = first;
        while hi > 0 {
            let lo = hi.saturating_sub(piece);
            let l: Vec<Pic> = (lo..hi).map(|i| reel.pic(i)).collect::<Res<_>>()?;
            for (k, p) in l.iter().enumerate().rev() {
                one(&mut m, lo + k, p, -1)?;
            }
            hi = lo;
        }
        let mut film = Film::new(&o.out, w, h, o.fps, 14)?;
        for i in 0..last {
            film.gray(&raw.get(i * px, px)?)?;
        }
        film.end()?;
        Ok(json!({ "frames": last, "lost": lost }))
    }
    /// Where to look, a few times a second: faces, the center of movement, and hard cuts.
    fn focus(&mut self, j: &Json) -> Res<Json> {
        const N: usize = 640;
        const G: usize = 48;
        let o = Span::of(j)?;
        let rate = j["rate"].as_f64().unwrap_or(5.0);
        let k = (N as f64 / o.w).min(N as f64 / o.h);
        let (w, h) = (((o.w * k / 2.0).round() * 2.0) as usize, ((o.h * k / 2.0).round() * 2.0) as usize);
        let gh = ((G * h) as f64 / w as f64).round().max(8.0) as usize;
        let total = (((o.b - o.a) * rate).ceil() as usize).max(1);
        let mut reel = Reel::open(&o.file, o.a, rate, w, h, false)?;
        let faces = format!("{}/yunet.onnx", j["dir"].as_str().unwrap_or(""));
        let (mut out, mut before): (Vec<Json>, Option<Vec<f32>>) = (vec![], None);
        for i in 0..total {
            hold();
            let p = match reel.pic(i) {
                Ok(p) => p,
                Err(e) if out.is_empty() => return Err(e),
                Err(_) => break,
            };
            let mut inp = vec![0f32; 3 * N * N];
            for y in 0..h {
                for x in 0..w {
                    let (p2, q) = ((y * w + x) * 3, y * N + x);
                    (0..3).for_each(|c| inp[q + c * N * N] = p.d[p2 + 2 - c] as f32);
                }
            }
            let r = self.models.run(&faces, &[("input", &tensor(inp, &[1, 3, N as i64, N as i64]))])?;
            let round = |v: f32| (v as f64 * 1e4).round() / 1e4;
            let (wf, hf) = (w as f32, h as f32);
            let f: Vec<[f64; 5]> =
                boxes(&r, N, 0.6).iter().map(|f| [f[0] / wf, f[1] / hf, f[2] / wf, f[3] / hf, f[4]].map(round)).collect();
            let mut g = vec![0f32; G * gh];
            for (c, o) in g.iter_mut().enumerate() {
                let (x, y) = (c % G, c / G);
                let (mut v, mut n) = (0.0, 0.0f32);
                for yy in (y * h / gh..(y + 1) * h / gh).step_by(2) {
                    for xx in (x * w / G..(x + 1) * w / G).step_by(2) {
                        let q = (yy * w + xx) * 3;
                        v += p.d[q] as f32 * 0.3 + p.d[q + 1] as f32 * 0.59 + p.d[q + 2] as f32 * 0.11;
                        n += 1.0;
                    }
                }
                *o = v / n.max(1.0);
            }
            let (mut mx, mut my, mut e, mut d) = (0f32, 0f32, 0f32, 0f32);
            if let Some(b) = &before {
                let l: Vec<f32> = g.iter().zip(b).map(|(a, b)| (a - b).abs()).collect();
                d = l.iter().sum::<f32>() / l.len() as f32;
                let mut s = l.clone();
                s.sort_by(f32::total_cmp);
                let med = s[s.len() / 2];
                for (c, v) in l.iter().enumerate() {
                    let q = (v - med * 1.5 - 3.0).max(0.0);
                    e += q;
                    mx += q * ((c % G) as f32 + 0.5) / G as f32;
                    my += q * ((c / G) as f32 + 0.5) / gh as f32;
                }
                if e > 0.0 {
                    (mx, my) = (mx / e, my / e);
                }
            }
            let m = [round(mx), round(my), round(e / g.len() as f32)];
            before = Some(g);
            out.push(json!({ "t": ((o.a + i as f64 / rate) * 1e3).round() / 1e3, "f": f, "m": m, "cut": d > 28.0 }));
            if i % 5 == 4 {
                progress((i + 1) as f64 / total as f64);
            }
        }
        Ok(Json::Array(out))
    }
    /// Cuts out people, as a mask video with the same pictures as the part of the file.
    fn matte(&mut self, j: &Json) -> Res<Json> {
        let o = Span::of(j)?;
        let (height, inner): (f64, f64) = (field(j, "height")?, field(j, "inner")?);
        let (w, h) = fit(o.w, o.h, o.w.max(o.h) * (height / o.h).min(1.0));
        let file = format!("{}/rvm_mobilenetv3_fp32.onnx", j["dir"].as_str().unwrap_or(""));
        let ratio = tensor(vec![(inner / w.max(h) as f64).min(1.0) as f32], &[1]);
        // The model remembers the pictures before. It starts with nothing.
        let mut mem: Vec<Tensor> = vec![tensor(vec![0.0], &[1, 1, 1, 1]); 4];
        let (n, px) = (o.count(), w * h);
        let mut reel = Reel::open(&o.file, o.a, o.fps.val(), w, h, false)?;
        let mut film = Film::new(&o.out, w, h, o.fps, 14)?;
        let mut done = 0;
        for i in 0..n {
            hold();
            let p = match reel.pic(i) {
                Ok(p) => p,
                Err(e) if i == 0 => return Err(e),
                Err(_) => break,
            };
            let mut d = vec![0f32; 3 * px];
            for (q, c) in p.d.as_chunks::<3>().0.iter().enumerate() {
                (0..3).for_each(|k| d[q + k * px] = c[k] as f32 / 255.0);
            }
            let src = tensor(d, &[1, 3, h as i64, w as i64]);
            let feed =
                [("src", &src), ("r1i", &mem[0]), ("r2i", &mem[1]), ("r3i", &mem[2]), ("r4i", &mem[3]), ("downsample_ratio", &ratio)];
            let mut r = self.models.run(&file, &feed)?;
            film.gray(&bytes(&r["pha"].d.iter().map(|v| v.clamp(0.0, 1.0)).collect::<Vec<_>>()))?;
            mem = ["r1o", "r2o", "r3o", "r4o"].iter().filter_map(|k| r.remove(*k)).collect();
            done += 1;
            if done % 4 == 0 {
                progress(done as f64 / n as f64);
            }
        }
        film.end()?;
        Ok(json!({ "frames": done }))
    }
}
/// Faces as center, size and certainty.
fn boxes(out: &HashMap<String, Tensor>, side: usize, th: f32) -> Vec<[f32; 5]> {
    let mut l: Vec<[f32; 5]> = vec![];
    for s in [8usize, 16, 32] {
        let (cls, obj, bb) = (&out[&format!("cls_{s}")].d, &out[&format!("obj_{s}")].d, &out[&format!("bbox_{s}")].d);
        let n = side / s;
        for i in 0..n * n {
            let sc = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
            if sc >= th {
                let (q, r, s) = ((i % n) as f32, (i / n) as f32, s as f32);
                l.push([(q + bb[i * 4]) * s, (r + bb[i * 4 + 1]) * s, bb[i * 4 + 2].exp() * s, bb[i * 4 + 3].exp() * s, sc]);
            }
        }
    }
    l.sort_by(|a, b| b[4].total_cmp(&a[4]));
    let mut k: Vec<[f32; 5]> = vec![];
    for f in l {
        let over = |g: &[f32; 5]| {
            let side = |i: usize| {
                ((f[i] + f[i + 2] / 2.0).min(g[i] + g[i + 2] / 2.0) - (f[i] - f[i + 2] / 2.0).max(g[i] - g[i + 2] / 2.0)).max(0.0)
            };
            let v = side(0) * side(1);
            v / (f[2] * f[3] + g[2] * g[3] - v) > 0.35
        };
        if !k.iter().any(over) {
            k.push(f);
        }
    }
    k.truncate(8);
    k
}
/// A file for numbers that don't fit into memory. It is deleted at the end.
pub struct Raw(std::sync::Mutex<std::fs::File>, String);
impl Raw {
    pub fn new(path: String) -> Res<Self> {
        let f = std::fs::File::options().read(true).write(true).create(true).truncate(true).open(&path).map_err(|e| e.to_string())?;
        Ok(Raw(f.into(), path))
    }
    pub fn put(&self, at: usize, d: &[u8]) -> Res<()> {
        let mut f = self.0.lock().unwrap();
        f.seek(SeekFrom::Start(at as u64)).and_then(|_| f.write_all(d)).map_err(|e| format!("The disk may be full: {e}"))
    }
    pub fn get(&self, at: usize, n: usize) -> Res<Vec<u8>> {
        let mut f = self.0.lock().unwrap();
        let mut b = vec![0; n];
        f.seek(SeekFrom::Start(at as u64)).and_then(|_| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
        Ok(b)
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.1);
    }
}
