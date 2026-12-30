//! Listening without AI: finding the beat of music, and lining up recordings of the same moment.
use crate::dsp::Fft;
use crate::media::{AudioReader, RATE, Res};
use crate::work::Task;

const HOP: usize = 480;
/// One channel of a file, read in order.
struct Mono {
    r: AudioReader,
    from: i64,
    b: Vec<f32>,
}
impl Mono {
    fn open(f: &Source) -> Res<Self> {
        Ok(Mono { r: AudioReader::open_stream(&f.0, f.1)?, from: 0, b: vec![] })
    }
    /// `n` samples from `a` on. What is before the start is silent.
    fn get(&mut self, a: i64, n: usize) -> &[f32] {
        if a < self.from || a + n as i64 > self.from + self.b.len() as i64 {
            let k = n + RATE as usize;
            let mut s = vec![0f32; k * 2];
            let skip = ((-a).max(0) as usize * 2).min(s.len());
            self.r.read(a.max(0), &mut s[skip..]);
            self.b = s.chunks_exact(2).map(|c| (c[0] + c[1]) * 0.5).collect();
            self.from = a;
        }
        &self.b[(a - self.from) as usize..][..n]
    }
}
/// File, number of the sound track, length in seconds.
pub type Source = (String, usize, f64);

/// Loudness, 100 values a second, in dB.
fn envelope(f: &Source, t: &Task) -> Res<Vec<f32>> {
    let mut p = Mono::open(f)?;
    let n = (f.2 * RATE as f64) as usize / HOP;
    let mut o = Vec::with_capacity(n);
    for i in 0..n {
        if i % 1000 == 0 {
            t.check()?;
        }
        let e: f32 = p.get((i * HOP) as i64, HOP).iter().step_by(2).map(|v| v * v).sum();
        o.push(10.0 * (e / (HOP / 2) as f32 + 1e-10).log10());
    }
    Ok(o)
}
/// How much later `b` started than `a`, in seconds, and how sure that is. Below 6 it is a guess.
pub fn align(a: &Source, b: &Source, t: &Task) -> Res<(f64, f64)> {
    // Only where it gets louder counts, so that different microphones don't matter.
    let on = |e: Vec<f32>| {
        let mut o: Vec<f32> = std::iter::once(0.0).chain(e.windows(2).map(|w| (w[1].max(-60.0) - w[0].max(-60.0)).max(0.0))).collect();
        o.truncate(e.len());
        let m = o.iter().sum::<f32>() / o.len().max(1) as f32;
        o.iter_mut().for_each(|v| *v -= m);
        o
    };
    let (ea, eb) = (on(envelope(a, t)?), on(envelope(b, t)?));
    let n = (ea.len() + eb.len()).max(2).next_power_of_two();
    let f = Fft::new(n);
    let wide = |e: &[f32]| {
        let mut v: Vec<f64> = e.iter().map(|v| *v as f64).collect();
        v.resize(n, 0.0);
        v
    };
    let (mut ar, mut ai, mut br, mut bi) = (wide(&ea), vec![0.0; n], wide(&eb), vec![0.0; n]);
    f.run(&mut ar, &mut ai, false);
    f.run(&mut br, &mut bi, false);
    for i in 0..n {
        (ar[i], ai[i]) = (ar[i] * br[i] + ai[i] * bi[i], ai[i] * br[i] - ar[i] * bi[i]);
    }
    f.run(&mut ar, &mut ai, true);
    let (at, best) = ar.iter().copied().enumerate().fold((0, f64::MIN), |m, v| if v.1 > m.1 { v } else { m });
    let score = best / (ar.iter().map(|v| v * v).sum::<f64>() / n as f64 + 1e-9).sqrt();
    let lag = if at > n / 2 { at as i64 - n as i64 } else { at as i64 };
    // To a fraction of a millisecond, at the liveliest two seconds that both have.
    let hop = HOP as i64;
    let (lo, hi) = ((lag * hop).max(0), (a.2.min(b.2 + lag as f64 / 100.0) * RATE as f64) as i64);
    let (mut start, mut most) = (lo, -1.0);
    let mut i = (lo + hop - 1) / hop;
    while i < hi / hop - 200 {
        let s: f32 = (0..200).step_by(4).map(|j| ea.get(i as usize + j).copied().unwrap_or(0.0).max(0.0)).sum();
        if s > most {
            (most, start) = (s, i * hop);
        }
        i += 50;
    }
    let len = (RATE as i64 * 2).min(hi - start).max(0) as usize;
    if len < RATE as usize / 4 {
        return Ok((lag as f64 / 100.0, score));
    }
    const R: i64 = 1440;
    let (mut pa, mut pb) = (Mono::open(a)?, Mono::open(b)?);
    let u = pa.get(start, len).to_vec();
    let v = pb.get(start - lag * hop - R - 6, len + 2 * R as usize + 12).to_vec();
    let fits = |o: i64, step: usize| {
        let (mut s, mut q) = (0f64, 1e-9);
        for i in (0..len).step_by(step) {
            let w = v[(i as i64 + o + R + 6) as usize] as f64;
            s += u[i] as f64 * w;
            q += w * w;
        }
        s / q.sqrt()
    };
    let top =
        |l: &mut dyn Iterator<Item = i64>, step| l.map(|o| (o, fits(o, step))).fold((0, f64::MIN), |m, v| if v.1 > m.1 { v } else { m }).0;
    let o = top(&mut (-R..=R).step_by(6), 7);
    let o = top(&mut (o - 6..=o + 6), 5);
    Ok(((lag * hop - o) as f64 / RATE as f64, score))
}
fn norm(a: &[f32]) -> Vec<f32> {
    let n = a.len().max(1) as f64;
    let m = a.iter().map(|v| *v as f64).sum::<f64>() / n;
    let d = (a.iter().map(|v| (*v as f64 - m).powi(2)).sum::<f64>() / n).sqrt();
    let d = if d == 0.0 { 1.0 } else { d };
    a.iter().map(|v| ((*v as f64 - m) / d) as f32).collect()
}
/// How much the sound changes, and how hard something was hit, 100 times a second.
fn flux(f: &Source, t: &Task) -> Res<(Vec<f32>, Vec<f32>)> {
    const N: usize = 1024;
    let mut p = Mono::open(f)?;
    let n = (f.2 * RATE as f64) as usize / HOP;
    let (mut o, mut hit, mut bass) = (vec![0f32; n], vec![0f32; n], vec![0f32; n]);
    let win: Vec<f64> = (0..N).map(|j| 0.5 - 0.5 * (std::f64::consts::TAU * j as f64 / N as f64).cos()).collect();
    let fft = Fft::new(N);
    let (mut pv, mut pe) = (vec![0f64; N / 2], vec![0f64; N / 2]);
    for i in 0..n {
        if i % 200 == 0 {
            t.check()?;
            t.set(i as f64 / n as f64);
        }
        let mut re: Vec<f64> = p.get((i * HOP) as i64 - N as i64 / 2, N).iter().zip(&win).map(|(a, b)| *a as f64 * b).collect();
        let mut im = vec![0f64; N];
        fft.run(&mut re, &mut im, false);
        let (mut s, mut b, mut l) = (0.0, 0.0, 0.0);
        for j in 1..N / 2 {
            let e = re[j] * re[j] + im[j] * im[j];
            let v = (20.0 * e.sqrt()).ln_1p();
            let d = (v - pv[j]).max(0.0);
            s += d;
            if j <= 3 {
                l += d;
            }
            b += (e - pe[j]).max(0.0);
            (pv[j], pe[j]) = (v, e);
        }
        if i > 0 {
            (o[i], hit[i], bass[i]) = (s as f32, b.sqrt() as f32, l as f32);
        }
    }
    Ok((norm(&o).iter().zip(norm(&bass)).map(|(a, b)| a + 1.6 * b).collect(), hit))
}
pub fn beats_of(path: &str, stream: usize, dur: f64, t: &Task) -> Res<(Vec<f64>, f64)> {
    let (on, hit) = flux(&(path.into(), stream, dur), t)?;
    Ok(find_beats(&on, &hit, 100.0))
}
/// The tempo comes from how the sound changes, the position also from how hard something was hit: hats and bass
/// lines change the sound as much as a kick or snare, but have far less power.
fn find_beats(on: &[f32], hit: &[f32], rate: f64) -> (Vec<f64>, f64) {
    let n = on.len();
    if (n as f64) < rate * 3.0 {
        return (vec![], 0.0);
    }
    let m = on.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    let sd = (on.iter().map(|v| (*v as f64 - m).powi(2)).sum::<f64>() / n as f64).sqrt();
    if sd < 1e-6 {
        return (vec![], 0.0);
    }
    let x: Vec<f64> = on.iter().map(|v| ((*v as f64 - m) / sd).max(-0.5)).collect();
    // How alike the music is to itself a moment later, with a preference for about 120 beats a minute.
    let (lo, hi) = ((rate * 60.0 / 210.0) as usize, (rate * 60.0 / 55.0).ceil() as usize);
    let mut ac = vec![0f64; hi * 2 + 2];
    for l in lo..ac.len().min(n) {
        ac[l] = x[l..].iter().zip(&x).map(|(a, b)| a * b).sum::<f64>() / (n - l) as f64;
    }
    let (mut best, mut p) = (f64::MIN, lo);
    for l in lo..=hi {
        let like = (-0.5 * ((l as f64 / (rate * 0.5)).log2() / 0.9).powi(2)).exp();
        let v = (ac[l] + 0.5 * ac[2 * l].max(ac[2 * l - 1]).max(ac[2 * l + 1]).max(0.0)) * like;
        if v > best {
            (best, p) = (v, l);
        }
    }
    let mut per = p as f64;
    if p > lo && p < hi {
        let (a, b, c) = (ac[p - 1], ac[p], ac[p + 1]);
        let d = a - 2.0 * b + c;
        if d < 0.0 {
            per += 0.5 * (a - c) / d;
        }
    }
    let hs = norm(hit);
    let mix: Vec<f64> = x.iter().zip(&hs).map(|(v, h)| v + 1.6 * (*h as f64).max(-0.5)).collect();
    let w = ((per / 32.0).round() as i64).max(1);
    let smooth: Vec<f64> = (0..n as i64)
        .map(|i| {
            let (mut s, mut k) = (0.0, 0.0);
            for j in -2 * w..=2 * w {
                if i + j >= 0 && i + j < n as i64 {
                    let g = (-0.5 * (j as f64 / w as f64).powi(2)).exp();
                    s += g * mix[(i + j) as usize];
                    k += g;
                }
            }
            s / k
        })
        .collect();
    let track = |sm: &[f64]| {
        let (mut c, mut b) = (vec![0f64; n], vec![usize::MAX; n]);
        let (a0, b0) = ((per / 2.0).round() as usize, (per * 2.0).round() as usize);
        for i in 0..n {
            let (mut bv, mut bi) = (0.0, usize::MAX);
            for j in i.saturating_sub(b0)..(i + 1).saturating_sub(a0) {
                let v = c[j] - 100.0 * ((i - j) as f64 / per).ln().powi(2);
                if v > bv {
                    (bv, bi) = (v, j);
                }
            }
            (c[i], b[i]) = (sm[i] + bv, bi);
        }
        let mut e = n - 1;
        for i in n.saturating_sub((per * 1.2).ceil() as usize)..n {
            if c[i] > c[e] {
                e = i;
            }
        }
        let mut t = vec![];
        while e != usize::MAX {
            t.push(e);
            e = b[e];
        }
        t.reverse();
        t
    };
    let mut t = track(&smooth);
    // Beat or off-beat? The one with the harder hits.
    let (h, r) = ((per / 2.0).round() as usize, ((rate * 0.03).round() as usize).max(2));
    let peak = |i: usize| (i.saturating_sub(r)..(i + r + 1).min(n)).map(|j| hs[j]).fold(0f32, f32::max).min(4.0) as f64;
    let (a, b) = (t.iter().map(|i| peak(*i)).sum::<f64>(), t.iter().map(|i| peak(*i + h)).sum::<f64>());
    if b > a * 1.1 {
        let mut g = smooth.clone();
        for i in &t {
            for j in 0..=2 * r {
                if let Some(v) = (i + j).checked_sub(r).and_then(|k| g.get_mut(k)) {
                    *v = v.min(0.0);
                }
                if let Some(v) = (i + h + j).checked_sub(r).and_then(|k| g.get_mut(k)) {
                    *v += 1.5;
                }
            }
        }
        t = track(&g);
    }
    let loud = t.iter().map(|i| smooth[*i]).fold(f64::MIN, f64::max) * 0.08;
    while t.len() > 2 && smooth[t[0]] < loud {
        t.remove(0);
    }
    while t.len() > 2 && smooth[t[t.len() - 1]] < loud {
        t.pop();
    }
    let mean = if t.len() > 8 { (t[t.len() - 1] - t[0]) as f64 / (t.len() - 1) as f64 } else { per };
    let bpm = 60.0 * rate / if (mean / per - 1.0).abs() < 0.02 { mean } else { per };
    (t.into_iter().map(|i| i as f64 / rate).collect(), bpm)
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_steady_beat_is_found() {
        // A hit every half second, and a softer change of sound in between.
        let on: Vec<f32> = (0..3000)
            .map(|i| {
                if i % 50 == 20 {
                    8.0
                } else if i % 50 == 45 {
                    7.0
                } else {
                    0.1
                }
            })
            .collect();
        let hit: Vec<f32> = (0..3000).map(|i| if i % 50 == 20 { 9.0 } else { 0.0 }).collect();
        let (t, bpm) = super::find_beats(&on, &hit, 100.0);
        assert!((bpm - 120.0).abs() < 1.0, "{bpm}");
        assert!(t.len() > 55 && t.iter().all(|t| ((t - 0.2 + 0.25).rem_euclid(0.5) - 0.25).abs() < 0.03), "{t:?}");
    }
}
