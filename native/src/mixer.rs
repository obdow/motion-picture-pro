//! Mixes the timeline's sound. Preview and export use the same code, with the rules of version 1.
use crate::dsp::{Chain, SR, db, noise_print};
use crate::media::AudioReader;
use crate::model::*;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, LazyLock, Mutex, RwLock, TryLockError};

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
    fn mono(&mut self, i: i64) -> f64 {
        let [a, b] = self.at(i);
        (a + b) as f64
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

const W: usize = 2048;
const HS: i64 = 1024;
static HANN: LazyLock<Vec<f32>> = LazyLock::new(|| (0..W).map(|i| (0.5 - 0.5 * (TAU * i as f64 / W as f64).cos()) as f32).collect());
/// Changes the speed but not the pitch, along any curve. Overlaps short pieces where they fit together best.
struct Stretch {
    out: Vec<[f32; 2]>,
    k: Option<i64>,
    prev: Option<i64>,
}
impl Default for Stretch {
    fn default() -> Self {
        Stretch { out: vec![[0.0; 2]; W], k: None, prev: None }
    }
}
impl Stretch {
    fn run(&mut self, src: &mut Window, map: &dyn Fn(i64) -> f64, t: i64, l: &mut [f32], r: &mut [f32]) {
        for i in 0..l.len() {
            let s = t + i as i64;
            let k = s.div_euclid(HS);
            if self.k != Some(k) {
                if self.k != Some(k - 1) {
                    self.out.fill([0.0; 2]);
                    self.prev = None;
                    self.hop(src, map, k - 1);
                }
                self.hop(src, map, k);
                self.k = Some(k);
            }
            [l[i], r[i]] = self.out[(s - k * HS) as usize];
        }
    }
    fn hop(&mut self, src: &mut Window, map: &dyn Fn(i64) -> f64, k: i64) {
        let x = k * HS;
        let a = map(x + HS);
        let dir = if map(x + HS + 64) >= a { 1 } else { -1 };
        let mut base = a.round() as i64 - dir * HS;
        if let Some(prev) = self.prev {
            // How the last piece would go on, compared with places near the wanted one.
            let nat = prev + dir * HS;
            let mut want = [0f64; HS as usize / 6 + 1];
            for (n, w) in want.iter_mut().enumerate() {
                *w = src.mono(nat + dir * n as i64 * 6);
            }
            let (mut best, mut at) = (f64::MIN, 0);
            for (range, step, every) in [(480, 24, 2), (24, 3, 1)] {
                let c = at;
                let mut o = c - range;
                while o <= c + range {
                    let (mut xy, mut yy) = (0.0, 1e-6);
                    for (n, u) in want.iter().enumerate().step_by(every).filter(|(n, _)| (*n as i64) * 6 < HS) {
                        let v = src.mono(base + o + dir * n as i64 * 6);
                        xy += u * v;
                        yy += v * v;
                    }
                    let q = xy / f64::sqrt(yy);
                    if q > best {
                        (best, at) = (q, o);
                    }
                    o += step;
                }
            }
            base += at;
        }
        self.prev = Some(base);
        self.out.copy_within(HS as usize.., 0);
        self.out[HS as usize..].fill([0.0; 2]);
        for (j, o) in self.out.iter_mut().enumerate() {
            let [a, b] = src.at(base + dir * j as i64);
            o[0] += a * HANN[j];
            o[1] += b * HANN[j];
        }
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
    /// The loudest moment of the last block, by track.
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
        self.master.sync(&s.master_fx);
        let lm = self.master.lat as i64;
        let tracks: Vec<&Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
        let solo = tracks.iter().any(|t| t.solo);
        let pick: Vec<_> = match self.only {
            Some(i) => tracks.get(i).into_iter().copied().collect(),
            None => tracks,
        };
        let ducks = |t: &Track| t.duck.on && !t.duck.source.is_empty();
        let sources: Vec<&Id> = pick.iter().filter(|t| ducks(t)).map(|t| &t.duck.source).collect();
        let fps = s.fps.val();
        let f0 = (t + lm) as f64 / SR * fps;
        let secs = n as f64 / SR;
        // Tracks that follow another one come last, when that one is known.
        let (a, b): (Vec<&Arc<Track>>, Vec<&Arc<Track>>) = pick.iter().copied().partition(|t| !ducks(t));
        for tk in a.into_iter().chain(b) {
            let on = self.only.is_some() || if solo { tk.solo } else { !tk.muted };
            if !on && !sources.contains(&&tk.id) {
                self.meters.insert(tk.id.clone(), [0.0; 2]);
                continue;
            }
            let mut b = self.buses.remove(&tk.id).unwrap_or_default();
            b.l.fill(0.0);
            b.r.fill(0.0);
            b.chain.sync(&tk.fx);
            self.clips(ctx, p, s, tk, t + lm + b.chain.lat as i64, &mut b.l[..n], &mut b.r[..n]);
            b.chain.run(&mut b.l[..n], &mut b.r[..n]);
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
            self.meters.insert(tk.id.clone(), most);
            self.buses.insert(tk.id.clone(), b);
        }
        self.master.run(l, r);
        let g = db(s.master_gain) as f32;
        l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= g);
        let most = |x: &[f32]| x.iter().fold(0f32, |m, v| m.max(v.abs()));
        self.out = [most(l), most(r)];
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
            let changed = v.chain.sync(&c.audio.fx);
            let lat = v.chain.lat as i64;
            let zero = c.start as f64 * spf;
            let mut win = Window::new(&src, ctx);
            let (mut x, mut y) = (std::mem::take(&mut self.tl), std::mem::take(&mut self.tr));
            if (changed || v.next != Some(t)) && !v.chain.is_empty() {
                x.resize(BLOCK, 0.0);
                y.resize(BLOCK, 0.0);
                for i in (1..=(lat + 3 * BLOCK as i64).div_ceil_(BLOCK as i64)).rev() {
                    let at = t - i * BLOCK as i64;
                    source(&mut v, p, c, m, &mut win, ((at + lat) as f64 - zero).round() as i64, fps, &mut x, &mut y);
                    v.chain.run(&mut x, &mut y);
                }
            }
            x.resize(n, 0.0);
            y.resize(n, 0.0);
            source(&mut v, p, c, m, &mut win, ((t + lat) as f64 - zero).round() as i64, fps, &mut x, &mut y);
            v.chain.run(&mut x, &mut y);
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
        let map = |x: i64| c.source_time(x as f64 / spf, fps) * SR;
        let (a, b) = (map(o), map(o + n as i64));
        let rate = (b - a).abs() / n as f64;
        if c.audio.preserve_pitch && rate > 0.2 && rate < 5.0 {
            v.stretch.run(w, &map, o, l, r);
        } else {
            for i in 0..n {
                let q = a + (b - a) * i as f64 / n as f64;
                let j = q.floor();
                let f = (q - j) as f32;
                let (x, y) = (w.at(j as i64), w.at(j as i64 + 1));
                l[i] = x[0] * (1.0 - f) + y[0] * f;
                r[i] = x[1] * (1.0 - f) + y[1] * f;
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
