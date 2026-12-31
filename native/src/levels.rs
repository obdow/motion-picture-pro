//! Measures sound for the meters: true peak, loudness range, spectrum and stereo width, live and for a whole timeline.
use crate::dsp::{Fft, Loudness};
use crate::media::RATE;
use crate::mixer::{BLOCK, Ctx, Mixer};
use crate::model::Sequence;
use crate::work::{CANCELED, Res, Task};
use std::collections::VecDeque;
use std::sync::Arc;

/// Between two samples, the finished wave can be higher than both. This is the filter of ITU-R BS.1770 for finding such peaks.
const FIR: [[f32; 12]; 2] = [
    [
        0.0017089844,
        0.010986328,
        -0.01965332,
        0.033203125,
        -0.059448242,
        0.1373291,
        0.97216797,
        -0.10229492,
        0.047607422,
        -0.026611328,
        0.014892578,
        -0.008300781,
    ],
    [
        -0.029174805,
        0.029296875,
        -0.05175781,
        0.08911133,
        -0.16650391,
        0.46508789,
        0.77978516,
        -0.20031738,
        0.1015625,
        -0.05822754,
        0.033081055,
        -0.018920898,
    ],
];
#[derive(Default, Clone)]
pub struct TruePeak {
    old: [[f32; 11]; 2],
    /// The highest so far, left and right.
    pub top: [f32; 2],
}
impl TruePeak {
    /// Returns the highest of these samples.
    pub fn push(&mut self, l: &[f32], r: &[f32]) -> [f32; 2] {
        let mut now = [0f32; 2];
        let mut b = vec![];
        for (c, x) in [l, r].into_iter().enumerate() {
            b.clear();
            b.extend_from_slice(&self.old[c]);
            b.extend_from_slice(x);
            for w in b.windows(12) {
                let sum = |f: &[f32; 12], back: bool| -> f32 {
                    if back { f.iter().zip(w).map(|(a, b)| a * b).sum() } else { f.iter().zip(w.iter().rev()).map(|(a, b)| a * b).sum() }
                };
                let m = [sum(&FIR[0], false), sum(&FIR[1], false), sum(&FIR[1], true), sum(&FIR[0], true), w[11]];
                now[c] = m.iter().fold(now[c], |a, x| a.max(x.abs()));
            }
            self.old[c].copy_from_slice(&b[b.len() - 11..]);
            self.top[c] = self.top[c].max(now[c]);
        }
        now
    }
}
/// How far quiet and loud parts lie apart, in LU (EBU Tech 3342). Takes the loudness of every three seconds.
pub fn range(short: &[f32]) -> f64 {
    let p = |l: &[f32]| l.iter().map(|v| 10f64.powf(*v as f64 / 10.0)).sum::<f64>() / l.len().max(1) as f64;
    let l: Vec<f32> = short.iter().copied().filter(|v| *v > -70.0).collect();
    if l.is_empty() {
        return 0.0;
    }
    let gate = 10.0 * p(&l).log10() - 20.0;
    let mut l: Vec<f32> = l.into_iter().filter(|v| *v as f64 > gate).collect();
    if l.len() < 2 {
        return 0.0;
    }
    l.sort_by(f32::total_cmp);
    let at = |k: f64| l[((l.len() - 1) as f64 * k).round() as usize] as f64;
    at(0.95) - at(0.1)
}

pub const BANDS: usize = 72;
const LOW: f64 = 20.0;
const HIGH: f64 = 20000.0;
/// The frequency of a place in the spectrum, from 0 to 1.
#[cfg(test)]
fn hertz(u: f64) -> f64 {
    LOW * (HIGH / LOW).powf(u)
}
/// The place of a frequency in the spectrum, from 0 to 1.
pub fn place(hz: f64) -> f32 {
    ((hz / LOW).ln() / (HIGH / LOW).ln()) as f32
}
/// What the large meters show at one moment.
#[derive(Clone, Debug, Default)]
pub struct Detail {
    /// The highest true peak since playback began, left and right.
    pub peak: [f32; 2],
    pub range: f64,
    /// The loudness of the last minute, ten values a second.
    pub past: Vec<f32>,
    /// 1 when both sides are the same, 0 when they have nothing in common, -1 when they cancel each other out.
    pub alike: f32,
    /// Left and right of some samples.
    pub dots: Vec<[f32; 2]>,
    /// Decibels from low to high.
    pub bands: Vec<f32>,
}
const N: usize = 4096;
pub struct Watcher {
    peak: TruePeak,
    fft: Fft,
    past: VecDeque<[f32; 2]>,
    sums: [f64; 3],
}
impl Default for Watcher {
    fn default() -> Self {
        Watcher { peak: Default::default(), fft: Fft::new(N), past: VecDeque::from(vec![[0.0; 2]; N]), sums: [0.0; 3] }
    }
}
impl Watcher {
    /// The true peak is followed all the time, because it can't be made up for later.
    pub fn push(&mut self, l: &[f32], r: &[f32]) {
        self.peak.push(l, r);
        // About a third of a second counts.
        let k = (-(l.len() as f64) / (0.3 * RATE as f64)).exp();
        let mut s = [0f64; 3];
        for (l, r) in l.iter().zip(r) {
            let (a, b) = (*l as f64, *r as f64);
            s = [s[0] + a * b, s[1] + a * a, s[2] + b * b];
            self.past.push_back([*l, *r]);
        }
        self.sums = std::array::from_fn(|i| self.sums[i] * k + s[i]);
        self.past.drain(..self.past.len().saturating_sub(N));
    }
    pub fn detail(&self, loud: &Loudness) -> Detail {
        let win = |i: usize| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos();
        let mut re: Vec<f64> = self.past.iter().enumerate().map(|(i, x)| (x[0] + x[1]) as f64 * 0.5 * win(i)).collect();
        let mut im = vec![0.0; N];
        self.fft.run(&mut re, &mut im, false);
        let step = RATE as f64 / N as f64;
        let edge = |i: usize| LOW * (HIGH / LOW).powf(i as f64 / BANDS as f64) / step;
        let bands = (0..BANDS).map(|i| {
            let (a, b) = (edge(i), edge(i + 1));
            let power = |k: usize| re[k.min(N / 2)].powi(2) + im[k.min(N / 2)].powi(2);
            // Low bands are narrower than one line of the spectrum, so they lie between two.
            let p = if b - a < 1.0 {
                let (m, k) = ((a + b) / 2.0, ((a + b) / 2.0).floor());
                power(k as usize) * (1.0 - (m - k)) + power(k as usize + 1) * (m - k)
            } else {
                (a.ceil() as usize..=b.floor() as usize).map(power).fold(0.0, f64::max)
            };
            // A full sine wave is 0 dB.
            (10.0 * (p / (N as f64 / 4.0).powi(2) + 1e-12).log10()) as f32
        });
        let [ab, aa, bb] = self.sums;
        let short = &loud.shorts;
        Detail {
            peak: self.peak.top,
            range: range(short),
            past: short[short.len().saturating_sub(600)..].to_vec(),
            alike: if aa * bb > 1e-12 { (ab / (aa * bb).sqrt()) as f32 } else { 0.0 },
            dots: self.past.iter().rev().step_by(6).take(400).copied().collect(),
            bands: bands.collect(),
        }
    }
}

/// The sound of a whole timeline in numbers.
#[derive(Clone, Debug, Default)]
pub struct Measured {
    pub lufs: f64,
    pub range: f64,
    pub peak: f32,
    /// The loudest three seconds, in LUFS, and the frame where they are.
    pub loudest: (f64, i64),
    /// Frames where the sound is too loud for a file, one for each place.
    pub over: Vec<i64>,
}
/// Mixes everything without playing it.
pub fn measure(ctx: &Ctx, s: &Arc<Sequence>, t: &Task) -> Res<Measured> {
    let len = crate::time::sample_of(s.duration(), s.fps);
    let (mut mixer, mut loud, mut peak) = (Mixer::default(), Loudness::default(), TruePeak::default());
    let mut b = vec![0f32; BLOCK * 2];
    let mut m = Measured { loudest: (-70.0, 0), ..Default::default() };
    let frame = |pos: i64| (pos as f64 / RATE as f64 * s.fps.val()) as i64;
    let (mut pos, mut last) = (0, i64::MIN / 2);
    while pos < len {
        if t.stopped() {
            return Err(CANCELED.into());
        }
        mixer.mix(ctx, s, pos, &mut b);
        if let Some(e) = crate::plugs::lost() {
            return Err(e);
        }
        let l: Vec<f32> = b.iter().step_by(2).copied().collect();
        let r: Vec<f32> = b.iter().skip(1).step_by(2).copied().collect();
        loud.push(&l, &r);
        let now = peak.push(&l, &r);
        if now[0].max(now[1]) > 1.0 {
            // Places within a second are one.
            if pos - last > RATE as i64 {
                m.over.push(frame(pos));
            }
            last = pos;
        }
        if let Some(v) = loud.shorts.last().filter(|v| **v as f64 > m.loudest.0) {
            m.loudest = (*v as f64, frame((pos - 3 * RATE as i64).max(0)));
        }
        pos += BLOCK as i64;
        t.set(pos as f64 / len as f64);
    }
    (m.lufs, m.range, m.peak) = (loud.integrated(), range(&loud.shorts), peak.top[0].max(peak.top[1]));
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hz: f64, a: f64, turn: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| ((std::f64::consts::TAU * hz * i as f64 / RATE as f64 + turn).sin() * a) as f32).collect()
    }
    #[test]
    fn peaks_between_the_samples() {
        // A quarter of the rate, caught at 45 degrees: the samples reach 0.707, the wave 1.
        let s = tone(12000.0, 1.0, std::f64::consts::FRAC_PI_4, 48000);
        assert!(s.iter().all(|v| v.abs() < 0.708));
        let mut p = TruePeak::default();
        s[4800..].chunks(333).for_each(|c| _ = p.push(c, &vec![0.0; c.len()]));
        assert!((20.0 * p.top[0].log10()).abs() < 0.4, "{:?}", p.top);
        assert_eq!(p.top[1], 0.0);
    }
    #[test]
    fn range_of_a_quiet_and_a_loud_half() {
        // The first test of EBU Tech 3342: 20 seconds each at -20 and -30 dB are 10 LU.
        let mut l = Loudness::default();
        for a in [-20.0, -30.0] {
            let s = tone(1000.0, 10f64.powf(a / 20.0), 0.0, 48000 * 20);
            s.chunks(1024).for_each(|c| l.push(c, c));
        }
        assert!((range(&l.shorts) - 10.0).abs() < 1.0, "{}", range(&l.shorts));
    }
    #[test]
    fn spectrum_and_width() {
        for hz in [60.0, 1000.0, 9000.0] {
            let (mut w, s) = (Watcher::default(), tone(hz, 1.0, 0.0, 48000));
            s.chunks(1024).for_each(|c| w.push(c, c));
            let d = w.detail(&Loudness::default());
            let (i, v) = d.bands.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
            assert!((i as f32 + 0.5 - place(hz) * BANDS as f32).abs() < 1.6 && v.abs() < 1.6, "{hz} {i} {v}");
            assert!((hertz(place(hz) as f64) - hz).abs() < 0.1);
            assert!(d.alike > 0.99 && d.dots.len() == 400);
            // One side upside down.
            let mut w = Watcher::default();
            s.chunks(1024).for_each(|c| w.push(c, &c.iter().map(|v| -v).collect::<Vec<_>>()));
            assert!(w.detail(&Loudness::default()).alike < -0.99);
        }
    }
}
