//! Changes the speed of sound but not its pitch, along any curve.
//!
//! The sound is put together again from overlapping pieces. Where the next piece simply continues the last one, as with
//! a voice, it is used as it is. Where it does not, as with music, every note is turned until it fits. Each hit of a drum
//! and each hard consonant starts afresh at the right moment, so that none is heard twice and none is lost.
use crate::dsp::{Fft, SR};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::LazyLock;

/// The length of a piece, and the way from one to the next, in samples.
const N: usize = 4096;
const HOP: usize = 1024;
const H: f64 = N as f64 / 2.0;
/// How far around a hit the timing is adapted, in pieces.
const REACH: i64 = 12;
/// One old sound ends and the next one starts within two milliseconds.
const EDGE: f64 = 96.0;
/// Hits are looked for in steps of five milliseconds.
const STEP: usize = 240;
const SECOND: i64 = SR as i64;
static HANN: LazyLock<Vec<f64>> = LazyLock::new(|| (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f64 / N as f64).cos()).collect());

/// Reads the recording: from this sample on, forward or backward.
pub type Read<'a> = &'a mut dyn FnMut(i64, bool, &mut [[f32; 2]]);
/// The sample of the recording that belongs to a sample of the clip.
pub type Map<'a> = &'a dyn Fn(f64) -> f64;

#[derive(Clone, Copy)]
struct Hit {
    /// When it is heard, and where it is in the recording.
    t: f64,
    o: f64,
}
/// A spectrum of both channels.
struct Spectrum {
    re: [Vec<f64>; 2],
    im: [Vec<f64>; 2],
}
pub struct Stretch {
    fft: Fft,
    /// What is already put together, and how much each sample was counted.
    sum: Vec<[f64; 2]>,
    weight: Vec<f64>,
    next: Option<i64>,
    last: Option<Spectrum>,
    /// Hits by second of the recording, and by piece.
    found: HashMap<i64, Vec<i64>>,
    cells: HashMap<i64, Option<Hit>>,
}
impl Default for Stretch {
    fn default() -> Self {
        Stretch {
            fft: Fft::new(N),
            sum: vec![[0.0; 2]; N],
            weight: vec![0.0; N],
            next: None,
            last: None,
            found: HashMap::new(),
            cells: HashMap::new(),
        }
    }
}
/// The places in one second of the recording where something starts suddenly.
fn hits(read: Read, second: i64) -> Vec<i64> {
    // A little more before and after, so that nothing is missed between two seconds.
    const BEFORE: usize = 12;
    let steps = SECOND as usize / STEP;
    let from = second * SECOND - (BEFORE * STEP) as i64;
    let mut d = vec![[0f32; 2]; (steps + BEFORE + 4) * STEP];
    read(from, false, &mut d);
    // Differences between neighbors favor high tones, where hits stand out.
    let e: Vec<f64> = d
        .chunks(STEP)
        .map(|c| c.windows(2).map(|w| (((w[1][0] - w[0][0]) as f64).powi(2)) + ((w[1][1] - w[0][1]) as f64).powi(2)).sum::<f64>())
        .collect();
    let most = e.iter().fold(0f64, |a, b| a.max(*b));
    let mut l: Vec<i64> = vec![];
    for i in BEFORE..steps + BEFORE {
        let before = e[i - 8..i].iter().sum::<f64>() / 8.0;
        let now = e[i].max(e[i + 1]);
        if e[i] > before * 5.0 && now > before * 9.0 && now > most * 0.002 && now > 1e-5 {
            // The exact sample is where it first gets clearly louder than before.
            let piece = &d[(i - 1) * STEP..(i + 1) * STEP];
            let steps: Vec<f64> = piece.windows(2).map(|w| ((w[1][0] - w[0][0]).abs() + (w[1][1] - w[0][1]).abs()) as f64).collect();
            let top = steps.iter().fold(0f64, |a, b| a.max(*b));
            let at = steps.iter().position(|v| *v > top * 0.25).unwrap_or(STEP);
            let o = from + ((i - 1) * STEP + at) as i64 - 24;
            if l.last().is_none_or(|p| o - p > 2000) {
                l.push(o);
            }
        }
    }
    l
}
impl Stretch {
    pub fn run(&mut self, read: Read, map: Map, t: i64, l: &mut [f32], r: &mut [f32]) {
        let hop = HOP as i64;
        for i in 0..l.len() {
            let s = t + i as i64;
            let k = s.div_euclid(hop);
            if self.next != Some(k + 1) {
                if self.next != Some(k) {
                    // Somewhere else: start afresh, with everything that reaches into this piece.
                    self.sum.fill([0.0; 2]);
                    self.weight.fill(0.0);
                    self.last = None;
                    self.cells.clear();
                    for j in k - 3..k {
                        self.piece(read, map, j);
                    }
                }
                self.piece(read, map, k);
                self.next = Some(k + 1);
            }
            let o = (s - k * hop) as usize;
            let w = self.weight[o].max(0.02);
            (l[i], r[i]) = ((self.sum[o][0] / w) as f32, (self.sum[o][1] / w) as f32);
        }
    }
    /// The hit that starts between the middle of the last piece and the middle of this one.
    fn cell(&mut self, read: Read, map: Map, j: i64) -> Option<Hit> {
        if let Some(h) = self.cells.get(&j) {
            return *h;
        }
        let c1 = (j * HOP as i64) as f64 + H;
        let c0 = c1 - HOP as f64;
        let (a, b) = (map(c0), map(c1));
        let mut h = None;
        // Backward, a hit is a sudden end, which needs no care.
        if b > a {
            'all: for s in (a as i64).div_euclid(SECOND)..=(b as i64).div_euclid(SECOND) {
                for o in self.found.entry(s).or_insert_with(|| hits(read, s)) {
                    let o = *o as f64;
                    if o > a && o <= b {
                        // The moment at which the clip gets there.
                        let (mut x, mut y) = (c0, c1);
                        for _ in 0..20 {
                            let m = (x + y) / 2.0;
                            if map(m) < o { x = m } else { y = m }
                        }
                        h = Some(Hit { t: y, o });
                        break 'all;
                    }
                }
            }
        }
        if self.cells.len() > 200 {
            self.cells.retain(|k, _| (k - j).abs() < 40);
        }
        if self.found.len() > 64 {
            self.found.clear();
        }
        self.cells.insert(j, h);
        h
    }
    fn spectrum(&self, d: &[[f32; 2]]) -> Spectrum {
        // Both channels in one go, as the two halves of complex numbers.
        let mut re: Vec<f64> = d.iter().zip(HANN.iter()).map(|(s, w)| s[0] as f64 * w).collect();
        let mut im: Vec<f64> = d.iter().zip(HANN.iter()).map(|(s, w)| s[1] as f64 * w).collect();
        self.fft.run(&mut re, &mut im, false);
        let half = N / 2 + 1;
        let mut s = Spectrum { re: [vec![0.0; half], vec![0.0; half]], im: [vec![0.0; half], vec![0.0; half]] };
        for k in 0..half {
            let q = (N - k) % N;
            s.re[0][k] = (re[k] + re[q]) / 2.0;
            s.im[0][k] = (im[k] - im[q]) / 2.0;
            s.re[1][k] = (im[k] + im[q]) / 2.0;
            s.im[1][k] = (re[q] - re[k]) / 2.0;
        }
        s
    }
    fn sound(&self, s: &Spectrum) -> Vec<[f64; 2]> {
        let (mut re, mut im) = (vec![0.0; N], vec![0.0; N]);
        for k in 0..=N / 2 {
            let q = (N - k) % N;
            let (a, b, c, d) = (s.re[0][k], s.im[0][k], s.re[1][k], s.im[1][k]);
            (re[k], im[k]) = (a - d, b + c);
            if q != k {
                (re[q], im[q]) = (a + d, c - b);
            }
        }
        self.fft.run(&mut re, &mut im, true);
        re.into_iter().zip(im).map(|(a, b)| [a, b]).collect()
    }
    fn piece(&mut self, read: Read, map: Map, j: i64) {
        self.sum.copy_within(HOP.., 0);
        self.sum[N - HOP..].fill([0.0; 2]);
        self.weight.copy_within(HOP.., 0);
        self.weight[N - HOP..].fill(0.0);
        let start = (j * HOP as i64) as f64;
        let c = start + H;
        let back = map(c + 64.0) < map(c);
        let dir = if back { -1.0 } else { 1.0 };
        // The hits before and after this moment.
        let before = (0..REACH).find_map(|i| Some((i, self.cell(read, map, j - i)?)));
        let after = (1..=REACH).find_map(|i| self.cell(read, map, j + i));
        let fresh = matches!(before, Some((0, _)));
        let before = before.map(|b| b.1);
        // Around a hit, time runs as in the recording. The difference is made up for where it is quiet.
        let half = match (before, after) {
            (Some(a), Some(b)) => (b.t - a.t) / 2.0,
            _ => REACH as f64 * HOP as f64 - H,
        };
        let real = map(c);
        let mut a = real;
        if let Some(h) = before {
            let d = c - h.t;
            if d < H.min(half) {
                a = h.o + d;
            } else if d < half {
                let e = h.o + H - map(h.t + H);
                a += e * (half - d) / (half - H);
            }
        }
        if let Some(h) = after {
            let d = h.t - c;
            // Only when it is slower: otherwise the hit would already be heard before its time.
            let at = |d: f64| (h.o - d - map(h.t - d)).min(0.0);
            if d < H.min(half) {
                a += if before.is_some_and(|b| c - b.t < H) { 0.0 } else { at(d) };
            } else if d < half {
                a += at(H) * (half - d) / (half - H);
            }
        }
        let base = (a - dir * H).round() as i64;
        let mut d = vec![[0f32; 2]; N];
        let mut turned = None;
        if !fresh && self.last.is_some() {
            const LOOK: usize = 480;
            // Compares with what is already there, in steps of 6 samples.
            let to = 2 * HOP;
            let want: Vec<f64> = (0..to / 6).map(|i| (self.sum[i * 6][0] + self.sum[i * 6][1]) / self.weight[i * 6].max(1e-3)).collect();
            let mut near = vec![[0f32; 2]; N + 2 * LOOK];
            read(base - dir as i64 * LOOK as i64, back, &mut near);
            let mono: Vec<f64> = near.iter().map(|s| (s[0] + s[1]) as f64).collect();
            let xx: f64 = want.iter().map(|v| v * v).sum();
            let like = |o: usize, every: usize| {
                let (mut xy, mut yy) = (0.0, 1e-9);
                for (i, u) in want.iter().enumerate().step_by(every) {
                    let v = mono[o + i * 6];
                    xy += u * v;
                    yy += v * v;
                }
                xy / f64::sqrt(yy)
            };
            let mut best = (f64::MIN, LOOK);
            for o in (0..=2 * LOOK).step_by(12) {
                let q = like(o, 2);
                if q > best.0 {
                    best = (q, o);
                }
            }
            let c = best.1;
            best.0 = f64::MIN;
            for o in c.saturating_sub(12)..=(c + 12).min(2 * LOOK) {
                let q = like(o, 1);
                if q > best.0 {
                    best = (q, o);
                }
            }
            let quiet = xx < 1e-7 * want.len() as f64;
            if quiet || best.0 > ENOUGH * f64::sqrt(xx) {
                d.copy_from_slice(&near[best.1..best.1 + N]);
            } else {
                d.copy_from_slice(&near[LOOK..LOOK + N]);
                let mut p = vec![[0f32; 2]; N];
                read(base - dir as i64 * HOP as i64, back, &mut p);
                turned = Some(self.spectrum(&p));
            }
        } else {
            read(base, back, &mut d);
        }
        // Each stream of sound ends where the next hit starts.
        let gate = |i: usize| {
            let x = start + i as f64;
            let up = before.map_or(1.0, |h| ((x - h.t + EDGE) / EDGE).clamp(0.0, 1.0));
            let down = after.map_or(1.0, |h| ((h.t - x) / EDGE).clamp(0.0, 1.0));
            up * down
        };
        let mut now = self.spectrum(&d);
        let sound = match turned {
            None => None,
            Some(p) => {
                turn(&mut now, &p, self.last.as_ref().unwrap());
                Some(self.sound(&now))
            }
        };
        for i in 0..N {
            let g = gate(i) * HANN[i];
            let w = g * HANN[i];
            let v = match &sound {
                Some(s) => [s[i][0] * g, s[i][1] * g],
                None => [d[i][0] as f64 * w, d[i][1] as f64 * w],
            };
            self.sum[i][0] += v[0];
            self.sum[i][1] += v[1];
            self.weight[i] += w;
        }
        self.last = Some(now);
    }
}
/// Sound at another speed and pitch, like a tape: the sample at place `q`. `rate` is how many samples pass each time.
/// Tones that would become too high to be heard are left out, because they would come back as wrong ones.
pub fn tape(at: &mut dyn FnMut(i64) -> [f32; 2], q: f64, rate: f64) -> [f32; 2] {
    const FINE: usize = 256;
    /// Half of a sinc that fades out, with 256 values for each time it crosses zero.
    static SINC: LazyLock<Vec<f32>> = LazyLock::new(|| {
        let n = CROSS * FINE;
        (0..=n + 1)
            .map(|i| {
                let x = i as f64 / FINE as f64 * std::f64::consts::PI;
                let fade = 0.5 + 0.5 * (std::f64::consts::PI * (i as f64 / n as f64).min(1.0)).cos();
                (if i == 0 { 1.0 } else { x.sin() / x } * fade) as f32
            })
            .collect()
    });
    let cut = cutoff(rate);
    let wide = CROSS as f64 / cut;
    let (mut l, mut r) = (0f32, 0f32);
    for i in (q - wide).ceil() as i64..=(q + wide).floor() as i64 {
        let x = (i as f64 - q).abs() * cut * FINE as f64;
        let (k, u) = (x as usize, x.fract() as f32);
        let g = SINC[k] * (1.0 - u) + SINC[(k + 1).min(SINC.len() - 1)] * u;
        let s = at(i);
        l += s[0] * g;
        r += s[1] * g;
    }
    [l * cut as f32, r * cut as f32]
}
const CROSS: usize = 16;
fn cutoff(rate: f64) -> f64 {
    (0.96 / rate.abs().max(1e-9)).clamp(1.0 / 32.0, 1.0)
}
/// Plays a mix faster or slower. The mix goes on without a gap, because effects and changed speeds remember what came before.
#[derive(Default)]
pub struct Tape {
    mixed: Vec<f32>,
    start: i64,
}
impl Tape {
    /// The next `n` samples, from place `pos` of the mix on. `mix` makes the mix from a place on.
    pub fn next(&mut self, pos: f64, rate: f64, n: usize, mix: &mut dyn FnMut(i64, &mut [f32])) -> Vec<[f32; 2]> {
        let more = if rate == 1.0 { 0 } else { around(rate) };
        let from = pos.floor() as i64 - more;
        let to = (pos + n as f64 * rate).ceil() as i64 + more;
        let have = self.start + self.mixed.len() as i64 / 2;
        if from < self.start || from > have {
            self.mixed.clear();
        } else {
            self.mixed.drain(..(from - self.start) as usize * 2);
        }
        self.start = from;
        let old = self.mixed.len();
        self.mixed.resize(old.max((to - from) as usize * 2), 0.0);
        mix(from + old as i64 / 2, &mut self.mixed[old..]);
        let mut at = |i: i64| {
            let k = (i - from) as usize * 2;
            self.mixed.get(k..k + 2).map_or([0.0; 2], |s| [s[0], s[1]])
        };
        (0..n).map(|i| if rate == 1.0 { at(from + i as i64) } else { tape(&mut at, pos + i as f64 * rate, rate) }).collect()
    }
}
/// How many samples `tape` needs before and after a place.
fn around(rate: f64) -> i64 {
    (CROSS as f64 / cutoff(rate)).ceil() as i64 + 1
}
/// How alike two pieces have to be to follow each other unchanged.
const ENOUGH: f64 = 0.9;
/// Turns every note of `now` so that it goes on from `last`, as far as it goes on from `before` in the recording.
fn turn(now: &mut Spectrum, before: &Spectrum, last: &Spectrum) {
    let half = N / 2 + 1;
    let size = |s: &Spectrum, c: usize, k: usize| s.re[c][k] * s.re[c][k] + s.im[c][k] * s.im[c][k];
    let m: Vec<f64> = (0..half).map(|k| size(now, 0, k) + size(now, 1, k)).collect();
    let peaks: Vec<usize> = (0..half)
        .filter(|&k| {
            let near = |i: i64| m.get((k as i64 + i) as usize).copied().unwrap_or(0.0);
            m[k] > 0.0 && m[k] >= near(-1) && m[k] > near(1) && m[k] >= near(-2) && m[k] > near(2)
        })
        .collect();
    let mut from = 0;
    for (i, &p) in peaks.iter().enumerate() {
        // A note reaches to the quietest place before the next one.
        let to = match peaks.get(i + 1) {
            Some(&q) => (p..q).min_by(|a, b| m[*a].total_cmp(&m[*b])).unwrap() + 1,
            None => half,
        };
        // Measured in the louder channel and used for both, so that the sound stays where it is between left and right.
        let c = (size(now, 1, p) > size(now, 0, p)) as usize;
        // last * conj(before): how much the last piece was already turned.
        let (a, b, x, y) = (last.re[c][p], last.im[c][p], before.re[c][p], -before.im[c][p]);
        let (re, im) = (a * x - b * y, a * y + b * x);
        let n = f64::hypot(re, im);
        let (re, im) = if n > 1e-12 { (re / n, im / n) } else { (1.0, 0.0) };
        for k in from..to {
            for c in 0..2 {
                let (u, v) = (now.re[c][k], now.im[c][k]);
                (now.re[c][k], now.im[c][k]) = (u * re - v * im, u * im + v * re);
            }
        }
        from = to;
    }
}
