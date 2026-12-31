//! Mixes the timeline's sound. Preview and export use the same code, with the rules of version 1.
use crate::dsp::{Chain, Place, SR, db, noise_print};
use crate::media::AudioReader;
use crate::model::*;
use crate::stretch::{Stretch, tape};
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex, RwLock, TryLockError};

pub const BLOCK: usize = 1024;
const SECOND: i64 = 48000;

/// A recording, or a nested sequence, as one long piece of sound. Keeps the last seconds that were used.
struct Source {
    from: From,
    chunks: Vec<(i64, Arc<Vec<f32>>)>,
}
enum From {
    File(Box<AudioReader>),
    Nested(Box<Mixer>, Arc<Sequence>),
}
impl Source {
    fn chunk(&mut self, k: i64, ctx: &Ctx) -> Arc<Vec<f32>> {
        if let Some(i) = self.chunks.iter().position(|c| c.0 == k) {
            let c = self.chunks.remove(i);
            self.chunks.push(c);
            return self.chunks.last().unwrap().1.clone();
        }
        let mut d = vec![0f32; SECOND as usize * 2];
        if k >= 0 {
            match &mut self.from {
                From::File(r) => r.read(k * SECOND, &mut d),
                From::Nested(m, s) => {
                    let s = s.clone();
                    for (i, d) in d.chunks_mut(BLOCK * 2).enumerate() {
                        m.mix(ctx, &s, k * SECOND + (i * BLOCK) as i64, d);
                    }
                }
            }
        }
        if self.chunks.len() >= 24 {
            self.chunks.remove(0);
        }
        self.chunks.push((k, Arc::new(d)));
        self.chunks.last().unwrap().1.clone()
    }
}
/// A look into a source, for reading single samples anywhere.
struct Window<'a> {
    src: &'a Mutex<Source>,
    ctx: &'a Ctx,
    k: i64,
    data: Arc<Vec<f32>>,
}
impl<'a> Window<'a> {
    fn new(src: &'a Mutex<Source>, ctx: &'a Ctx) -> Self {
        Window { src, ctx, k: i64::MIN, data: Arc::new(vec![]) }
    }
    fn load(&mut self, k: i64) {
        self.k = k;
        self.data = match self.src.try_lock() {
            Ok(mut s) => s.chunk(k, self.ctx),
            // Someone else is reading it: wait. A sequence that contains itself would wait forever, but such projects cannot be made.
            Err(TryLockError::WouldBlock) => self.src.lock().map_or_else(|_| Arc::new(vec![]), |mut s| s.chunk(k, self.ctx)),
            Err(_) => Arc::new(vec![]),
        };
    }
    #[inline]
    fn at(&mut self, i: i64) -> [f32; 2] {
        let k = i.div_euclid(SECOND);
        if k != self.k {
            self.load(k);
        }
        let o = i.rem_euclid(SECOND) as usize * 2;
        self.data.get(o..o + 2).map_or([0.0; 2], |s| [s[0], s[1]])
    }
}
type Print = Arc<Vec<f64>>;
/// What the mixers share: open files, and what is known about them.
#[derive(Default)]
pub struct Ctx {
    pub project: RwLock<Arc<Project>>,
    /// Recordings whose voices were cleaned by the AI, by media.
    pub clean: RwLock<HashMap<Id, String>>,
    files: Mutex<Vec<(String, Option<Arc<Mutex<Source>>>)>>,
    nested: Mutex<Vec<(Arc<Sequence>, usize, Arc<Mutex<Source>>)>>,
    prints: Arc<Mutex<HashMap<String, Option<Print>>>>,
    /// Wait for everything, instead of starting without it. For exports.
    pub patient: bool,
}
impl Ctx {
    pub fn new(p: Arc<Project>, patient: bool) -> Self {
        Ctx { project: RwLock::new(p), patient, ..Default::default() }
    }
    pub fn project(&self) -> Arc<Project> {
        self.project.read().unwrap().clone()
    }
    fn file(&self, path: &str, stream: usize) -> Option<Arc<Mutex<Source>>> {
        let key = format!("{stream}|{path}");
        let mut l = self.files.lock().unwrap();
        if let Some(i) = l.iter().position(|f| f.0 == key) {
            let f = l.remove(i);
            l.push(f);
        } else {
            if l.len() >= 24 {
                l.remove(0);
            }
            let r = AudioReader::open_stream(path, stream).ok();
            l.push((key, r.map(|r| Arc::new(Mutex::new(Source { from: From::File(Box::new(r)), chunks: vec![] })))));
        }
        l.last().unwrap().1.clone()
    }
    fn source(&self, p: &Project, c: &Clip, m: &Media) -> Option<Arc<Mutex<Source>>> {
        if let Some(q) = &m.sequence_id {
            let s = p.sequences.get(q)?;
            let angle = if m.kind == MediaKind::Multicam { c.angle.unwrap_or(0) + 1 } else { 0 };
            let mut l = self.nested.lock().unwrap();
            if let Some(x) = l.iter().find(|x| Arc::ptr_eq(&x.0, s) && x.1 == angle) {
                return Some(x.2.clone());
            }
            if l.len() >= 12 {
                l.remove(0);
            }
            let from = From::Nested(Box::new(Mixer { only: angle.checked_sub(1), ..Default::default() }), s.clone());
            l.push((s.clone(), angle, Arc::new(Mutex::new(Source { from, chunks: vec![] }))));
            return Some(l.last().unwrap().2.clone());
        }
        let clean = if c.audio.use_clean { self.clean.read().unwrap().get(&m.id).cloned() } else { None };
        match clean {
            Some(f) => self.file(&f, 0),
            None if m.has_audio => self.file(&m.path, m.audio_stream.max(0.0) as usize),
            None => None,
        }
    }
    /// The noise of a recording. Learned once, in the background while playing.
    fn print(&self, p: &Project, c: &Clip, m: &Media) -> Option<Print> {
        if m.sequence_id.is_some() {
            return None;
        }
        let clean = if c.audio.use_clean { self.clean.read().unwrap().get(&m.id).cloned() } else { None };
        let stream = if clean.is_some() { 0 } else { m.audio_stream.max(0.0) as usize };
        let path = clean.unwrap_or_else(|| m.path.clone());
        let key = format!("{stream}|{path}");
        {
            let mut l = self.prints.lock().unwrap();
            match l.get(&key) {
                Some(Some(p)) => return Some(p.clone()),
                Some(None) if !self.patient => return None,
                _ => _ = l.insert(key.clone(), None),
            }
        }
        let (total, prints) = ((p.length(m) * SR) as i64, self.prints.clone());
        let learn = move || {
            let secs = (total / SECOND).min(24);
            let mut r = AudioReader::open_stream(&path, stream).ok();
            let mut pieces = vec![];
            for i in 0..secs {
                let mut d = vec![0f32; SECOND as usize * 2];
                if let Some(r) = &mut r {
                    r.read(i * (total - SECOND) / (secs - 1).max(1), &mut d);
                }
                for o in (0..SECOND as usize - 2048 + 1).step_by(2400) {
                    pieces.push(d[o * 2..(o + 2048) * 2].chunks_exact(2).map(|s| (s[0] + s[1]) / 2.0).collect());
                }
            }
            let q: Print = Arc::new(noise_print(pieces.into_iter()));
            prints.lock().unwrap().insert(key, Some(q.clone()));
            q
        };
        if self.patient {
            return Some(learn());
        }
        _ = std::thread::Builder::new().name("noise".into()).spawn(learn);
        None
    }
    /// How far the noise of all recordings is known: a number that changes when there is more.
    fn printed(&self) -> usize {
        self.prints.lock().unwrap().values().flatten().count()
    }
}

#[derive(Default)]
struct Voice {
    chain: Chain,
    next: Option<i64>,
    stretch: Stretch,
    src: usize,
    prints: usize,
    used: bool,
}
struct Bus {
    chain: Chain,
    l: Vec<f32>,
    r: Vec<f32>,
    duck: f64,
    env: f64,
}
impl Default for Bus {
    fn default() -> Self {
        Bus { chain: Chain::default(), l: vec![0.0; BLOCK], r: vec![0.0; BLOCK], duck: 0.0, env: 0.0 }
    }
}
#[derive(Default)]
pub struct Mixer {
    voices: HashMap<Id, Voice>,
    buses: HashMap<Id, Bus>,
    master: Chain,
    pos: Option<i64>,
    /// Only this track, for one angle of a multicam clip.
    only: Option<usize>,
    /// The loudest moment by track, since somebody took these values.
    pub meters: HashMap<Id, [f32; 2]>,
    pub out: [f32; 2],
    tl: Vec<f32>,
    tr: Vec<f32>,
}
impl Mixer {
    pub fn reset(&mut self) {
        *self = Mixer { only: self.only, ..Default::default() };
    }
    /// Stereo sound, left and right alternating, from a sample position of the sequence on.
    pub fn mix(&mut self, ctx: &Ctx, s: &Sequence, from: i64, out: &mut [f32]) {
        let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
        let p = ctx.project();
        if self.pos != Some(from) {
            self.reset();
            // Starts a little early, so that effects have settled when the first sample is heard.
            for i in (1..=8).rev() {
                self.block(ctx, &p, s, from - i * BLOCK as i64, &mut l, &mut r);
            }
            // Nobody hears that.
            self.meters.clear();
            self.out = [0.0; 2];
        }
        let mut t = from;
        for o in out.chunks_mut(BLOCK * 2) {
            let n = o.len() / 2;
            self.block(ctx, &p, s, t, &mut l[..n], &mut r[..n]);
            for (o, (l, r)) in o.chunks_exact_mut(2).zip(l.iter().zip(&r)) {
                (o[0], o[1]) = (*l, *r);
            }
            t += n as i64;
        }
        self.pos = Some(t);
    }
    fn block(&mut self, ctx: &Ctx, p: &Project, s: &Sequence, t: i64, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        l.fill(0.0);
        r.fill(0.0);
        let fps = s.fps.val();
        fn place(owner: &str, at: i64, fps: f64, len: usize, patient: bool) -> Place<'_> {
            Place { owner, frame: at as f64 / SR * fps, per: fps / SR, len, patient }
        }
        self.master.sync(&s.master_fx, place(&s.id, t, fps, n, ctx.patient));
        let lm = self.master.lat as i64;
        let tracks: Vec<&Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
        let solo = tracks.iter().any(|t| t.solo);
        let pick: Vec<_> = match self.only {
            Some(i) => tracks.get(i).into_iter().copied().collect(),
            None => tracks,
        };
        let ducks = |t: &Track| t.duck.on && !t.duck.source.is_empty();
        let sources: Vec<&Id> = pick.iter().filter(|t| ducks(t)).map(|t| &t.duck.source).collect();
        let f0 = (t + lm) as f64 / SR * fps;
        let secs = n as f64 / SR;
        // Tracks that follow another one come last, when that one is known.
        let (a, b): (Vec<&Arc<Track>>, Vec<&Arc<Track>>) = pick.iter().copied().partition(|t| !ducks(t));
        for tk in a.into_iter().chain(b) {
            let on = self.only.is_some() || if solo { tk.solo } else { !tk.muted };
            if !on && !sources.contains(&&tk.id) {
                continue;
            }
            let mut b = self.buses.remove(&tk.id).unwrap_or_default();
            b.l.fill(0.0);
            b.r.fill(0.0);
            b.chain.sync(&tk.fx, place(&tk.id, t + lm, fps, n, ctx.patient));
            self.clips(ctx, p, s, tk, t + lm + b.chain.lat as i64, &mut b.l[..n], &mut b.r[..n]);
            b.chain.run(&mut b.l[..n], &mut b.r[..n], t + lm);
            let (g0, g1) = (db(tk.gain.at(f0)), db(tk.gain.at(f0 + secs * fps)));
            let (pl, pr) = ((1.0f64 - tk.pan / 100.0).min(1.0) as f32, (1.0f64 + tk.pan / 100.0).min(1.0) as f32);
            let mut d0 = b.duck;
            if ducks(tk) {
                let e: f64 =
                    self.buses.get(&tk.duck.source).map_or(0.0, |q| q.l[..n].iter().chain(&q.r[..n]).map(|v| (*v as f64).powi(2)).sum());
                let level = 10.0 * (e / (2 * n) as f64 + 1e-10).log10();
                b.env = if level > tk.duck.threshold { 0.22 * SR } else { (b.env - n as f64).max(0.0) };
                let to = if b.env > 0.0 { tk.duck.amount } else { 0.0 };
                let tc = if to > b.duck { tk.duck.attack } else { tk.duck.release };
                b.duck += (to - b.duck) * (1.0 - (-secs / (tc.max(1.0) / 1000.0)).exp());
            } else {
                (d0, b.duck) = (0.0, 0.0);
            }
            let (k0, k1) = ((g0 * db(-d0)) as f32, (g1 * db(-b.duck)) as f32);
            let mut most = [0f32; 2];
            for i in 0..n {
                let g = k0 + (k1 - k0) * i as f32 / n as f32;
                let (x, y) = (b.l[i] * g * pl, b.r[i] * g * pr);
                if on {
                    l[i] += x;
                    r[i] += y;
                }
                most = [most[0].max(x.abs()), most[1].max(y.abs())];
            }
            let m = self.meters.entry(tk.id.clone()).or_default();
            *m = [m[0].max(most[0]), m[1].max(most[1])];
            self.buses.insert(tk.id.clone(), b);
        }
        self.master.run(l, r, t);
        let g = db(s.master_gain) as f32;
        l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= g);
        let most = |x: &[f32]| x.iter().fold(0f32, |m, v| m.max(v.abs()));
        self.out = [self.out[0].max(most(l)), self.out[1].max(most(r))];
        self.voices.retain(|_, v| std::mem::take(&mut v.used));
    }
    #[allow(clippy::too_many_arguments)]
    fn clips(&mut self, ctx: &Ctx, p: &Project, s: &Sequence, tk: &Track, t: i64, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        let (fps, spf) = (s.fps.val(), SR / s.fps.val());
        for c in &tk.clips {
            if c.kind != ClipKind::Media || !c.enabled {
                continue;
            }
            // Clips far away are out of the question, whatever their transitions.
            let (mut a, mut b) = (c.start, c.end());
            let near = 600 * fps.ceil() as i64;
            if (((a - near) as f64) * spf) as i64 > t + n as i64 || (((b + near) as f64) * spf) as i64 <= t {
                continue;
            }
            let xs: Vec<(&Transition, (i64, i64))> = tk
                .transitions
                .iter()
                .filter(|x| x.left.as_ref() == Some(&c.id) || x.right.as_ref() == Some(&c.id))
                .filter_map(|x| Some((x, tk.trans_range(x)?)))
                .collect();
            for (x, range) in &xs {
                if x.left.is_some() && x.right.is_some() {
                    if x.right.as_ref() == Some(&c.id) { a = a.min(range.0) } else { b = b.max(range.1) }
                }
            }
            let (sa, sb) = ((a as f64 * spf).round() as i64, (b as f64 * spf).round() as i64);
            if t + n as i64 <= sa || t >= sb {
                continue;
            }
            let Some(m) = p.media_of(c) else { continue };
            let Some(src) = ctx.source(p, c, m) else { continue };
            let noise = c.audio.fx.iter().any(|f| f.enabled && f.kind == "denoise");
            let print = if noise { ctx.print(p, c, m) } else { None };
            let known = if noise { ctx.printed() } else { 0 };
            let who = Arc::as_ptr(&src) as usize;
            let mut v = self.voices.remove(&c.id).filter(|v| v.src == who && (!noise || v.prints == known)).unwrap_or_else(|| Voice {
                chain: Chain::new(print),
                src: who,
                prints: known,
                ..Default::default()
            });
            v.used = true;
            let zero = c.start as f64 * spf;
            let place =
                |at: i64, len: usize| Place { owner: &c.id, frame: (at as f64 - zero) / spf, per: 1.0 / spf, len, patient: ctx.patient };
            let changed = v.chain.sync(&c.audio.fx, place(t, n));
            let lat = v.chain.lat as i64;
            let mut win = Window::new(&src, ctx);
            let (mut x, mut y) = (std::mem::take(&mut self.tl), std::mem::take(&mut self.tr));
            if (changed || v.next != Some(t)) && !v.chain.is_empty() {
                x.resize(BLOCK, 0.0);
                y.resize(BLOCK, 0.0);
                for i in (1..=(lat + 3 * BLOCK as i64).div_ceil_(BLOCK as i64)).rev() {
                    let at = t - i * BLOCK as i64;
                    v.chain.sync(&c.audio.fx, place(at, BLOCK));
                    source(&mut v, p, c, m, &mut win, ((at + lat) as f64 - zero).round() as i64, fps, &mut x, &mut y);
                    v.chain.run(&mut x, &mut y, at);
                }
                v.chain.sync(&c.audio.fx, place(t, n));
            }
            x.resize(n, 0.0);
            y.resize(n, 0.0);
            source(&mut v, p, c, m, &mut win, ((t + lat) as f64 - zero).round() as i64, fps, &mut x, &mut y);
            v.chain.run(&mut x, &mut y, t);
            v.next = Some(t + n as i64);
            let at = |k: i64| k as f64 / spf - c.start as f64;
            let (g0, g1) = (db(c.audio.gain.at(at(t))), db(c.audio.gain.at(at(t + n as i64))));
            let pan = c.audio.pan.at(at(t)) / 100.0;
            let (pl, pr) = ((1.0f64 - pan).min(1.0) as f32, (1.0f64 + pan).min(1.0) as f32);
            let (fi, fo, len) = (c.audio.fade_in * spf, c.audio.fade_out * spf, c.dur as f64 * spf);
            let fades: Vec<(bool, f64, f64, bool)> = xs
                .iter()
                .map(|(x, q)| (x.left.as_ref() == Some(&c.id), (q.0 - c.start) as f64 * spf, (q.1 - q.0) as f64 * spf, x.kind != "xgain"))
                .collect();
            let bend = |u: f64| (u.clamp(0.0, 1.0) * FRAC_PI_2).sin();
            for i in 0..n {
                let q = t + i as i64;
                if q < sa || q >= sb {
                    continue;
                }
                let o = q as f64 - zero;
                let mut g = g0 + (g1 - g0) * i as f64 / n as f64;
                if fi > 0.0 && o < fi {
                    g *= bend(o / fi);
                }
                if fo > 0.0 && o > len - fo {
                    g *= bend((len - o) / fo);
                }
                for (out, a, d, power) in &fades {
                    let u = ((o - a) / d).clamp(0.0, 1.0);
                    let u = if *out { 1.0 - u } else { u };
                    g *= if *power { bend(u) } else { u };
                }
                // A millisecond at each end, so that a cut never clicks.
                g *= 1f64.min((q - sa) as f64 / 48.0).min((sb - q) as f64 / 48.0);
                l[i] += x[i] * g as f32 * pl;
                r[i] += y[i] * g as f32 * pr;
            }
            (self.tl, self.tr) = (x, y);
            self.voices.insert(c.id.clone(), v);
        }
    }
}
trait DivCeil {
    fn div_ceil_(self, b: Self) -> Self;
}
impl DivCeil for i64 {
    fn div_ceil_(self, b: i64) -> i64 {
        (self + b - 1).div_euclid(b)
    }
}
/// The sound of a clip after changes of speed, before its effects. `o` counts samples from the start of the clip.
#[allow(clippy::too_many_arguments)]
fn source(v: &mut Voice, p: &Project, c: &Clip, m: &Media, w: &mut Window, o: i64, fps: f64, l: &mut [f32], r: &mut [f32]) {
    let n = l.len();
    let spf = SR / fps;
    let speed = c.speed.num();
    if speed == Some(1.0) && !c.reverse {
        let a = (c.src_in * SR).round() as i64 + o;
        let end = (p.length(m) * SR) as i64;
        for i in 0..n {
            [l[i], r[i]] = if a + (i as i64) < end { w.at(a + i as i64) } else { [0.0; 2] };
        }
    } else if speed.is_some_and(|s| s <= 0.0001) {
        l.fill(0.0);
        r.fill(0.0);
    } else {
        let end = (p.length(m) * SR) as i64;
        let mut at = |i: i64| if i < end { w.at(i) } else { [0.0; 2] };
        let map = |x: f64| c.source_time(x / spf, fps) * SR;
        let (a, b) = (map(o as f64), map((o + n as i64) as f64));
        let rate = (b - a) / n as f64;
        if c.audio.preserve_pitch && rate.abs() < 32.0 {
            let mut read = |from: i64, back: bool, d: &mut [[f32; 2]]| {
                let dir = if back { -1 } else { 1 };
                d.iter_mut().enumerate().for_each(|(i, d)| *d = at(from + dir * i as i64));
            };
            v.stretch.run(&mut read, &map, o, l, r);
            // A picture that almost stands still makes no sound.
            let g = (rate.abs() as f32 / 0.03).min(1.0);
            if g < 1.0 {
                l.iter_mut().chain(r.iter_mut()).for_each(|s| *s *= g);
            }
        } else {
            for i in 0..n {
                [l[i], r[i]] = tape(&mut at, a + rate * i as f64, rate);
            }
        }
    }
    if c.audio.channel != Channel::Stereo {
        for (l, r) in l.iter_mut().zip(r) {
            let x = match c.audio.channel {
                Channel::Left => *l,
                Channel::Right => *r,
                _ => (*l + *r) / 2.0,
            };
            (*l, *r) = (x, x);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::stretch::Tape;
    use std::f64::consts::TAU;
    const LONG: usize = 6;
    /// Writes a recording of six seconds and plays it as one clip. Returns the left channel.
    fn play(name: &str, sound: &dyn Fn(f64) -> f64, change: &dyn Fn(&mut Clip), rate: f64) -> Vec<f64> {
        let file = std::env::temp_dir().join(format!("mpp-speed-{name}-{}.wav", std::process::id()));
        let data: Vec<u8> =
            (0..LONG * 48000).flat_map(|i| ((sound(i as f64 / SR).clamp(-1.0, 1.0) * 32000.0) as i16).to_le_bytes()).collect();
        let mut w = b"RIFF".to_vec();
        w.extend((data.len() as u32 + 36).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        w.extend(48000u32.to_le_bytes());
        w.extend(96000u32.to_le_bytes());
        w.extend(b"\x02\0\x10\0data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        std::fs::write(&file, w).unwrap();
        let mut p = Project::new("x");
        let mut m = crate::media::probe(&file.to_string_lossy()).unwrap();
        m.id = "m".into();
        p.media.insert(m.id.clone(), Arc::new(m));
        let mut c = Clip { id: "c".into(), media_id: Some("m".into()), dur: LONG as i64 * 30, ..Default::default() };
        change(&mut c);
        let total = c.dur as f64 / 30.0 * SR;
        let t = p.seq_mut().tracks.iter_mut().find(|t| t.kind == TrackKind::Audio).unwrap();
        Arc::make_mut(t).clips.push(Arc::new(c));
        let s = p.seq().clone();
        let ctx = Ctx::new(Arc::new(p), true);
        let (mut x, mut tape, mut pos, mut out) = (Mixer::default(), Tape::default(), 0.0, vec![]);
        while pos < total {
            out.extend(tape.next(pos, rate, BLOCK, &mut |f, d| x.mix(&ctx, &s, f, d)).iter().map(|s| s[0] as f64));
            pos += BLOCK as f64 * rate;
        }
        _ = std::fs::remove_file(file);
        out
    }
    fn at_speed(v: f64) -> impl Fn(&mut Clip) {
        move |c| {
            c.speed = v.into();
            c.dur = (LONG as f64 * 30.0 / v).floor() as i64;
        }
    }
    /// How much of a second of sound is something else than the wanted tones, in dB.
    fn dirt(x: &[f64], tones: &[f64]) -> f64 {
        const N: usize = 32768;
        let from = x.len() / 2 - N / 2;
        let mut re: Vec<f64> =
            x[from..from + N].iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (TAU * i as f64 / N as f64).cos())).collect();
        let mut im = vec![0.0; N];
        crate::dsp::Fft::new(N).run(&mut re, &mut im, false);
        let (mut good, mut bad) = (1e-12, 1e-12);
        for k in 0..N / 2 {
            let (f, e) = (k as f64 * SR / N as f64, re[k] * re[k] + im[k] * im[k]);
            if tones.iter().any(|t| (t - f).abs() < 12.0) { good += e } else { bad += e }
        }
        10.0 * f64::log10(bad / good)
    }
    #[test]
    fn changed_speed_keeps_music_clean() {
        const CHORD: [f64; 5] = [110.0, 164.8, 261.6, 329.6, 523.3];
        let chord = |t: f64| CHORD.iter().map(|f| (TAU * f * t).sin()).sum::<f64>() * 0.12;
        for v in [0.25, 0.5, 0.8, 1.25, 2.0, 3.0] {
            let d = dirt(&play("chord", &chord, &at_speed(v), 1.0), &CHORD);
            assert!(d < -20.0, "at speed {v}: {d:.1} dB");
        }
        let back = |c: &mut Clip| {
            at_speed(0.5)(c);
            c.reverse = true;
        };
        let d = dirt(&play("back", &chord, &back, 1.0), &CHORD);
        assert!(d < -20.0, "backward: {d:.1} dB");
    }
    #[test]
    fn changed_speed_keeps_every_beat_in_place() {
        // A short knock four times a second.
        let knock = |t: f64| {
            let u = (t - 0.04).rem_euclid(0.25);
            (TAU * 900.0 * u).sin() * (-u * 200.0).exp() * 0.8
        };
        for v in [0.25, 0.5, 0.8, 1.25, 2.0, 3.0] {
            let x = play("knock", &knock, &at_speed(v), 1.0);
            let (mut got, mut last): (Vec<usize>, usize) = (vec![], 0);
            for i in (0..x.len()).filter(|i| x[*i].abs() > 0.12) {
                if got.is_empty() || i - last > 500 {
                    got.push(i);
                }
                last = i;
            }
            let want: Vec<f64> = (0..LONG * 4).map(|i| (0.04 + i as f64 * 0.25) / v * SR).collect();
            assert_eq!(got.len(), want.len(), "beats at speed {v}");
            for (g, w) in got.iter().zip(&want) {
                assert!((*g as f64 - w).abs() < 0.004 * SR, "at speed {v}: a beat at {g}, not {w:.0}");
            }
        }
    }
    #[test]
    fn ramps_and_fast_playback_do_not_click() {
        let tone = |t: f64| (TAU * 440.0 * t).sin() * 0.4;
        // A sudden jump would stand out in the second difference.
        let rough = |x: &[f64]| x[4800..x.len() - 9600].windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max);
        for name in ["hero", "bullet", "montage", "jump"] {
            let ramp = |c: &mut Clip| {
                c.dur = 60;
                c.ramp(name);
            };
            let r = rough(&play(name, &tone, &ramp, 1.0));
            assert!(r < 0.03, "{name}: {r:.3}");
        }
        for rate in [2.0, 4.0] {
            let x = play("fast", &tone, &at_speed(0.5), rate);
            assert!(rough(&x) < 0.4 * rate, "played at {rate}: {:.3}", rough(&x));
            let d = dirt(&x, &[440.0 * rate]);
            assert!(d < -30.0, "played at {rate}: {d:.1} dB");
        }
    }
    fn moved(kind: &str, set: &[(&str, f64)], k: &str, a: f64, b: f64) -> AudioFx {
        let mut f = crate::looks::new_audio_fx(kind);
        set.iter().for_each(|(k, v)| _ = f.params.insert(k.to_string(), Param::Num(*v)));
        let key = |t, v| Key { t, v, e: Ease::Linear, s: None };
        f.params.insert(k.into(), Param::Keys(Arc::new(vec![key(15.0, a), key(150.0, b)])));
        f
    }
    /// Keyframes on sound effects do what they say, and moving settings make no clicks.
    #[test]
    fn sound_effects_can_move() {
        let tone = |t: f64| (t * 440.0 * TAU).sin() * 0.08;
        let level = |o: &[f64], t: f64| {
            let o = &o[(t * SR) as usize..][..4800];
            (o.iter().map(|v| v * v).sum::<f64>() / 4800.0).sqrt() * 2f64.sqrt() / 0.08
        };
        // The edge of a wave: a click bends it far more than the tone itself does.
        let bend = |o: &[f64]| o[9600..270000].windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max);
        let own = (440.0 * TAU / SR).powi(2) * 0.08;
        // One channel in the middle of two is a little quieter.
        let plain = level(&play("move-none", &tone, &|_| {}, 1.0), 1.0);
        for (n, f, loud) in [
            ("makeup", moved("comp", &[("threshold", 0.0), ("ratio", 1.0)], "makeup", 0.0, 12.0), 4.0),
            ("eq", moved("eq", &[("p1f", 440.0)], "p1g", 0.0, 12.0), 4.0),
            ("drive", moved("limiter", &[("ceiling", 0.0)], "drive", 0.0, 12.0), 4.0),
            ("echo", moved("delay", &[("feedback", 0.0)], "mix", 0.0, 100.0), 0.0),
            ("echo time", moved("delay", &[("mix", 100.0), ("feedback", 0.0)], "time", 100.0, 600.0), 0.0),
            ("hall", moved("reverb", &[], "mix", 0.0, 100.0), 0.0),
        ] {
            let o = play(&format!("move-{}", n.replace(' ', "-")), &tone, &|c| c.audio.fx.push(f.clone()), 1.0);
            let (from, to) = (level(&o, 0.3) / plain, level(&o, 5.6) / plain);
            assert!((from - 1.0).abs() < 0.05 || n == "echo time", "{n} begins at {from}");
            assert!(loud == 0.0 || (to / loud - 1.0).abs() < 0.05, "{n} ends at {to}");
            let b = bend(&o) / own / plain / to.max(1.0);
            assert!(b < 1.6, "{n} clicks: {b}");
        }
    }
    /// A plug-in that is not on this PC changes nothing and stops nothing.
    #[test]
    fn missing_plug_in_is_left_out() {
        let tone = |t: f64| (t * 440.0 * TAU).sin() * 0.5;
        let plug = Plug { uid: "nobody has this".into(), name: "Gone".into(), ..Default::default() };
        let f = AudioFx { kind: "vst3".into(), enabled: true, plug: Some(Arc::new(plug)), ..crate::looks::new_audio_fx("comp") };
        let (a, b) = (play("with", &tone, &|c| c.audio.fx.push(f.clone()), 1.0), play("without", &tone, &|_| {}, 1.0));
        assert_eq!(a, b);
        let t = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<AudioFx>(&t).unwrap(), f);
    }
    #[test]
    fn tape_speed_makes_no_false_tones() {
        let tape = |c: &mut Clip| {
            at_speed(2.0)(c);
            c.audio.preserve_pitch = false;
        };
        let x = play("high", &|t| (TAU * 15000.0 * t).sin() * 0.4, &tape, 1.0);
        let most = x[4800..100000].iter().fold(0f64, |a, b| a.max(b.abs()));
        assert!(most < 0.002, "{most}");
        let x = play("low", &|t| (TAU * 440.0 * t).sin() * 0.4, &tape, 1.0);
        let d = dirt(&x, &[880.0]);
        assert!(d < -60.0, "{d:.1} dB");
    }
}
