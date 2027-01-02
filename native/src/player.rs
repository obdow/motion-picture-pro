//! Playback. Three threads work ahead of the screen: one decodes, one draws, one mixes the sound.
//! The sound device is the clock. A late picture is skipped, so picture and sound never drift apart.
use crate::compose::{Compositor, Opts, Pictures, Programs};
use crate::dsp::Loudness;
use crate::feed::{FeedOpts, Feeder};
use crate::gpu::SCREEN;
use crate::levels::{Detail, Watcher};
use crate::media::{RATE, ReadStats, Res};
use crate::mixer::{Ctx, Mixer};
use crate::model::{Fps, Id, Project, Sequence};
use crate::plan::Which;
use crate::stretch::Tape;
use crate::time::sample_of;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use eframe::wgpu::Texture;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{
    AtomicBool, AtomicI64, AtomicU32, AtomicU64,
    Ordering::{AcqRel, Acquire, Release},
};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The position of the sound that is audible right now.
struct Clock {
    /// Sample of the timeline where this playback started.
    from: AtomicI64,
    /// How fast it plays, times 1000. Below zero is backward.
    rate: AtomicI64,
    /// The moment `from` was heard, in microseconds since `born`. Moves later when the sound had to wait.
    zero: AtomicI64,
    /// The device has no more sound than this many samples yet, so the clock stops there.
    limit: AtomicI64,
    running: AtomicBool,
    born: Instant,
}
impl Clock {
    fn us(&self) -> i64 {
        self.born.elapsed().as_micros() as i64
    }
    fn now(&self) -> i64 {
        let from = self.from.load(Acquire);
        if !self.running.load(Acquire) {
            return from;
        }
        let t = (self.us() - self.zero.load(Acquire)).max(0) * RATE as i64 / 1_000_000;
        from + (t.min(self.limit.load(Acquire)) as i128 * self.rate.load(Acquire) as i128 / 1000) as i64
    }
    /// Without a sound device, time passes by itself.
    fn free_run(&self) {
        self.limit.store(i64::MAX, Release);
        self.zero.store(self.us(), Release);
        self.running.store(true, Release);
    }
    fn frame(&self, f: Fps) -> i64 {
        (self.now() as f64 / RATE as f64 * f.val() + 1e-6).floor() as i64
    }
}

/// What the monitor shows.
#[derive(Clone)]
pub struct View {
    pub project: Arc<Project>,
    pub seq: Arc<Sequence>,
    pub size: (u32, u32),
    pub opts: Opts,
    pub feed: FeedOpts,
    /// Finished previews of slow parts: first frame, end, file.
    pub previews: Arc<Vec<(i64, i64, String)>>,
    /// Keeps a small copy of the picture for the scopes and the color picker.
    pub sample: bool,
}
#[derive(Clone)]
struct Want {
    /// Changes when everything prepared so far is useless.
    turn: u64,
    view: View,
    frame: i64,
    rate: f64,
    playing: bool,
    quit: bool,
}
struct Shared {
    want: Mutex<Want>,
    wake: Condvar,
    clock: Arc<Clock>,
    stats: Mutex<Stats>,
    /// Sound turns: raised with every start and stop.
    sound: AtomicU64,
    volume: AtomicU32,
    /// A number of `Solo`.
    solo: AtomicU32,
    /// When the large meters last asked for numbers, in microseconds.
    asked: AtomicI64,
    meters: Mutex<VecDeque<(i64, Meter)>>,
    sample: Mutex<Option<Arc<Sample>>>,
}
/// A small copy of the picture on screen.
pub struct Sample {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub n: u64,
}
/// How loud it is at one moment.
#[derive(Clone, Default, Debug)]
pub struct Meter {
    pub tracks: HashMap<Id, [f32; 2]>,
    pub out: [f32; 2],
    /// Momentary, short term and integrated loudness in LUFS.
    pub lufs: [f64; 3],
    /// Only while the large meters are open.
    pub detail: Option<Arc<Detail>>,
}
/// What to listen to. It changes nothing in the project or in an export.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Solo {
    Stereo = 0,
    Mono,
    Left,
    Right,
    /// What differs between left and right.
    Sides,
}
#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub how: Option<&'static str>,
    /// Milliseconds per picture, smoothed.
    pub decode: f64,
    pub copy: f64,
    pub draw: f64,
    pub shown: u64,
    pub skipped: u64,
    pub error: Option<String>,
    pub no_sound: Option<String>,
    /// Files that could not be read.
    pub bad: HashMap<Id, String>,
}
struct Decoded {
    turn: u64,
    /// Not part of playback. Shown even when it is no longer the newest, so that fast scrubbing keeps moving.
    still: bool,
    frame: i64,
    view: View,
    got: Pictures,
}
pub struct Slot {
    tex: Texture,
    pub id: Option<eframe::egui::TextureId>,
    fresh: bool,
}
struct Ready {
    turn: u64,
    still: bool,
    frame: i64,
    slot: Slot,
}

pub struct Player {
    s: Arc<Shared>,
    ready: Receiver<Ready>,
    free: Sender<Slot>,
    line: VecDeque<Ready>,
    shown: Option<Ready>,
    pub playing: bool,
    pub rate: f64,
    last_shown: i64,
    fps: Fps,
    end: i64,
    sound: Sender<Sound>,
    pub mix: Arc<Ctx>,
    meter: Meter,
    /// How often playback began.
    pub starts: u64,
    /// The start of the leading player that this one goes along with.
    lead: Option<u64>,
}
enum Sound {
    /// Turn, first sample, speed, and for scrubbing how many samples to play.
    Play(u64, i64, f64, Option<i64>),
    Stop,
}

impl Player {
    pub fn new(progs: Arc<Programs>, ctx: eframe::egui::Context, project: Arc<Project>) -> Self {
        Self::make(progs, ctx, project, None)
    }
    /// A silent player that shows other pictures for the same moments as `lead`. Call `follow` before every refresh.
    pub fn beside(progs: Arc<Programs>, ctx: eframe::egui::Context, project: Arc<Project>, lead: &Player) -> Self {
        Self::make(progs, ctx, project, Some(lead))
    }
    pub fn follow(&mut self, lead: &Player) {
        let n = lead.s.sound.load(Acquire);
        let (playing, rate, f) = (lead.playing, lead.rate, lead.frame());
        let now = self.s.want.lock().unwrap().frame;
        if playing != self.playing || (playing && self.lead != Some(n)) || (!playing && now != f) {
            (self.lead, self.playing, self.rate, self.last_shown) = (Some(n), playing, rate, f);
            self.change(true, |w| (w.playing, w.rate, w.frame) = (playing, rate, f));
        }
    }
    pub fn view_seq(&self) -> Option<Arc<Sequence>> {
        Some(self.s.want.lock().unwrap().view.seq.clone()).filter(|s| s.name == "Angles")
    }
    fn make(progs: Arc<Programs>, ctx: eframe::egui::Context, project: Arc<Project>, lead: Option<&Player>) -> Self {
        let gpu = progs.gpu.clone();
        let seq = project.seq().clone();
        let fps = seq.fps;
        let mix = Arc::new(Ctx::new(project.clone(), false));
        let view = View {
            project,
            seq,
            size: (640, 360),
            opts: Opts::default(),
            feed: FeedOpts::default(),
            previews: Default::default(),
            sample: false,
        };
        let s = Arc::new(Shared {
            want: Mutex::new(Want { turn: 1, view, frame: 0, rate: 1.0, playing: false, quit: false }),
            wake: Condvar::new(),
            clock: lead.map(|l| l.s.clock.clone()).unwrap_or_else(|| {
                Arc::new(Clock {
                    from: 0.into(),
                    rate: 1000.into(),
                    zero: 0.into(),
                    limit: 0.into(),
                    running: false.into(),
                    born: Instant::now(),
                })
            }),
            stats: Default::default(),
            sound: 0.into(),
            volume: 1f32.to_bits().into(),
            solo: 0.into(),
            asked: i64::MIN.into(),
            meters: Default::default(),
            sample: Default::default(),
        });
        let (dt, dr) = bounded(4);
        let (rt, ready) = unbounded();
        let (free, fr) = unbounded();
        for _ in 0..5 {
            _ = free.send(Slot { tex: gpu.target(16, 16, SCREEN), id: None, fresh: true });
        }
        let (sound, sr) = unbounded();
        let a = s.clone();
        thread("decode", move || decode_loop(&a, &dt));
        let (a, back, c) = (s.clone(), free.clone(), ctx.clone());
        thread("draw", move || draw_loop(&a, progs, &dr, &fr, &back, &rt, &c));
        let (a, m) = (s.clone(), mix.clone());
        if lead.is_none() {
            thread("sound", move || sound_loop(&a, &m, &sr, &ctx));
        }
        Self {
            s,
            ready,
            free,
            line: VecDeque::new(),
            shown: None,
            playing: false,
            rate: 1.0,
            last_shown: -1,
            fps,
            end: 0,
            sound,
            mix,
            meter: Meter::default(),
            starts: 0,
            lead: None,
        }
    }
    fn change(&mut self, flush: bool, f: impl FnOnce(&mut Want)) {
        {
            let mut w = self.s.want.lock().unwrap();
            f(&mut w);
            if flush {
                w.turn += 1;
            }
        }
        if flush {
            for r in self.line.drain(..) {
                _ = self.free.send(r.slot);
            }
        }
        self.s.wake.notify_all();
    }
    /// Shows something else, or the same thing after an edit. While it plays, the change is picked up on the way.
    pub fn set_view(&mut self, v: View) {
        let old = self.s.want.lock().unwrap().view.clone();
        let seq = Arc::ptr_eq(&old.seq, &v.seq);
        let project = Arc::ptr_eq(&old.project, &v.project);
        let feed = old.feed.hw == v.feed.hw && Arc::ptr_eq(&old.feed.proxies, &v.feed.proxies);
        if seq
            && project
            && feed
            && old.size == v.size
            && old.opts == v.opts
            && old.sample == v.sample
            // Without previews there is a new empty list each time.
            && (Arc::ptr_eq(&old.previews, &v.previews) || old.previews.is_empty() && v.previews.is_empty())
        {
            return;
        }
        if !project {
            *self.mix.project.write().unwrap() = v.project.clone();
        }
        let other = old.seq.id != v.seq.id;
        if self.playing && self.lead.is_none() && (other || old.seq.fps != v.seq.fps) {
            self.stop();
        }
        (self.fps, self.end) = (v.seq.fps, v.seq.duration());
        let playing = self.playing;
        self.change(!playing, |w| w.view = v);
    }
    pub fn seek(&mut self, frame: i64) {
        let frame = frame.max(0);
        if !self.playing && self.s.want.lock().unwrap().frame == frame {
            return;
        }
        let playing = self.playing;
        if playing {
            self.stop();
        }
        self.change(true, |w| w.frame = frame);
        if playing {
            self.play(self.rate);
        }
    }
    /// A short bit of sound at the playhead, while it is dragged.
    pub fn scrub(&mut self) {
        if !self.playing {
            let n = self.s.sound.fetch_add(1, AcqRel) + 1;
            let from = sample_of(self.frame(), self.fps);
            _ = self.sound.send(Sound::Play(n, from, 1.0, Some(RATE as i64 * 7 / 100)));
        }
    }
    pub fn play(&mut self, rate: f64) {
        if self.playing {
            self.stop();
        }
        let from = self.s.want.lock().unwrap().frame;
        self.last_shown = from;
        self.starts += 1;
        (self.playing, self.rate) = (true, rate);
        let n = self.s.sound.fetch_add(1, AcqRel) + 1;
        let c = &self.s.clock;
        c.running.store(false, Release);
        c.from.store(sample_of(from, self.fps), Release);
        c.rate.store((rate * 1000.0) as i64, Release);
        self.s.meters.lock().unwrap().clear();
        self.change(true, |w| (w.playing, w.rate) = (true, rate));
        _ = self.sound.send(Sound::Play(n, sample_of(from, self.fps), rate, None));
    }
    pub fn stop(&mut self) {
        let here = self.frame();
        self.playing = false;
        self.s.sound.fetch_add(1, AcqRel);
        self.s.clock.running.store(false, Release);
        _ = self.sound.send(Sound::Stop);
        self.s.meters.lock().unwrap().clear();
        self.meter = Meter { lufs: self.meter.lufs, detail: self.meter.detail.take(), ..Default::default() };
        self.change(true, |w| (w.playing, w.frame) = (false, here));
    }
    /// The frame at the playhead.
    pub fn frame(&self) -> i64 {
        if self.playing { self.s.clock.frame(self.fps).clamp(0, self.end) } else { self.s.want.lock().unwrap().frame }
    }
    pub fn set_volume(&self, v: f32) {
        self.s.volume.store(v.to_bits(), Release);
    }
    /// How loud it is right now.
    pub fn meter(&mut self) -> &Meter {
        let now = self.s.clock.now();
        let mut l = self.s.meters.lock().unwrap();
        let mut first = true;
        while l.front().is_some_and(|m| if self.rate < 0.0 { m.0 >= now } else { m.0 <= now }) {
            let mut m = l.pop_front().unwrap().1;
            // No peak gets lost when the window is drawn less often than numbers arrive.
            if !std::mem::take(&mut first) {
                let max = |a: [f32; 2], b: [f32; 2]| [a[0].max(b[0]), a[1].max(b[1])];
                m.out = max(m.out, self.meter.out);
                for (k, v) in &self.meter.tracks {
                    let x = m.tracks.entry(k.clone()).or_default();
                    *x = max(*x, *v);
                }
            }
            m.detail = m.detail.or(self.meter.detail.take());
            self.meter = m;
        }
        &self.meter
    }
    /// The same with everything that the large meters show.
    pub fn detail(&mut self) -> &Meter {
        self.s.asked.store(self.s.clock.us(), Release);
        self.meter()
    }
    pub fn listen(&self, s: Solo) {
        self.s.solo.store(s as u32, Release);
    }
    pub fn sample(&self) -> Option<Arc<Sample>> {
        self.s.sample.lock().unwrap().clone()
    }
    /// Seconds until the next frame is due.
    pub fn next_in(&self) -> f64 {
        let f = self.fps.val() * self.rate.abs().max(0.1);
        let t = self.s.clock.now() as f64 / RATE as f64;
        (((t * f).floor() + 1.0) / f - t).clamp(0.001, 0.05)
    }
    /// The picture for this moment. Call once per screen refresh.
    pub fn picture(&mut self, r: &eframe::egui_wgpu::RenderState) -> Option<eframe::egui::TextureId> {
        let turn = self.s.want.lock().unwrap().turn;
        while let Ok(x) = self.ready.try_recv() {
            if x.turn == turn || (x.still && !self.playing) {
                self.line.push_back(x);
            } else {
                _ = self.free.send(x.slot);
            }
        }
        let now = self.frame();
        let due = |f: i64| if self.rate < 0.0 { f >= now } else { f <= now };
        while self.line.front().is_some_and(|x| !self.playing || due(x.frame)) {
            let mut x = self.line.pop_front().unwrap();
            if x.slot.fresh {
                let view = x.slot.tex.create_view(&Default::default());
                let mut g = r.renderer.write();
                match x.slot.id {
                    Some(id) => g.update_egui_texture_from_wgpu_texture(&r.device, &view, eframe::wgpu::FilterMode::Linear, id),
                    None => x.slot.id = Some(g.register_native_texture(&r.device, &view, eframe::wgpu::FilterMode::Linear)),
                }
                x.slot.fresh = false;
            }
            if self.playing {
                let mut s = self.s.stats.lock().unwrap();
                s.shown += 1;
                s.skipped += ((x.frame - self.last_shown).abs() - 1).max(0) as u64;
                self.last_shown = x.frame;
            }
            if let Some(old) = self.shown.replace(x) {
                _ = self.free.send(old.slot);
            }
        }
        self.shown.as_ref().and_then(|s| s.slot.id)
    }
    /// The timeline frame of the picture on screen.
    pub fn shown_frame(&self) -> Option<i64> {
        self.shown.as_ref().map(|s| s.frame)
    }
    /// The project that is shown at the moment.
    pub fn project(&self) -> Option<Arc<Project>> {
        Some(self.s.want.lock().unwrap().view.project.clone())
    }
    pub fn stats(&self) -> Stats {
        self.s.stats.lock().unwrap().clone()
    }
    pub fn take_error(&self) -> Option<String> {
        self.s.stats.lock().unwrap().error.take()
    }
    pub fn reset_stats(&self) {
        let mut s = self.s.stats.lock().unwrap();
        (s.shown, s.skipped) = (0, 0);
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.change(true, |w| w.quit = true);
    }
}
fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).spawn(f).expect("Windows could not start a thread");
}
fn smooth(old: &mut f64, new: f64) {
    *old = if *old == 0.0 { new } else { *old * 0.85 + new * 0.15 };
}

/// A finished preview takes the place of the clips that it was made from.
fn with_preview(v: &View, f: i64) -> Option<View> {
    let (a, b, path) = v.previews.iter().find(|p| (p.0..p.1).contains(&f))?;
    let mut p = Project::default();
    let mut m = crate::media::probe(path).ok()?;
    m.input_transform = crate::model::InputTransform::None;
    let id = m.id.clone();
    let mut c = crate::model::Clip::new(crate::model::ClipKind::Media, *a, b - a);
    c.media_id = Some(id.clone());
    p.media.insert(id, Arc::new(m));
    let mut t = crate::model::Track::new(crate::model::TrackKind::Video, "V1");
    t.clips = vec![Arc::new(c)];
    // Captions are not part of the preview, so they can still be changed.
    let mut tracks = vec![Arc::new(t)];
    tracks.extend(v.seq.tracks.iter().filter(|t| t.kind == crate::model::TrackKind::Caption).cloned());
    let seq = Arc::new(Sequence { tracks, ..(*v.seq).clone() });
    Some(View { project: Arc::new(p), seq, opts: Opts { no_captions: v.opts.no_captions, ..Default::default() }, ..v.clone() })
}
fn decode_loop(s: &Shared, out: &Sender<Decoded>) {
    let mut feed = Feeder::new(6);
    let (mut turn, mut next) = (0, 0);
    let mut before = ReadStats::default();
    let mut preview: Option<((i64, i64, String), Arc<Sequence>, View)> = None;
    loop {
        let w = {
            let mut w = s.want.lock().unwrap();
            // Done with this turn: sleep until something changes.
            while !w.quit && w.turn == turn && !(w.playing && next >= 0 && next < w.view.seq.duration()) {
                w = s.wake.wait(w).unwrap();
            }
            w.clone()
        };
        if w.quit {
            return;
        }
        if w.turn != turn {
            (turn, next) = (w.turn, w.frame);
        }
        let fps = w.view.seq.fps;
        let back = w.rate < 0.0;
        if w.playing && s.clock.running.load(Acquire) {
            // Too slow for this footage: go on where the sound will be when the picture is ready.
            let now = s.clock.frame(fps);
            if if back { next > now } else { next < now } {
                let st = s.stats.lock().unwrap();
                let takes = (st.decode + st.copy + st.draw) * fps.val() * w.rate.abs() / 1e3;
                next = now + takes.ceil().min(15.0 * w.rate.abs()) as i64 * if back { -1 } else { 1 };
            }
        }
        let at = next.max(0);
        let mut view = w.view;
        if let Some(p) = view.previews.iter().find(|p| (p.0..p.1).contains(&at)) {
            if preview.as_ref().is_none_or(|x| x.0 != *p || !Arc::ptr_eq(&x.1, &view.seq)) {
                preview = with_preview(&view, at).map(|v| (p.clone(), view.seq.clone(), v));
            }
            if let Some(x) = &preview {
                view = View { size: view.size, sample: view.sample, ..x.2.clone() };
            }
        }
        let got = feed.get(&view.project.needs(&view.seq, at, Which::All), &view.feed);
        {
            let mut st = s.stats.lock().unwrap();
            let now = feed.stats();
            if now.frames > before.frames {
                smooth(&mut st.decode, (now.decode - before.decode) * 1e3 / (now.frames - before.frames) as f64);
                smooth(&mut st.copy, (now.copy - before.copy) * 1e3);
            }
            before = now;
            st.how = feed.how();
            if st.bad.len() != feed.errors.len() {
                st.error = feed.errors.iter().find(|e| !st.bad.contains_key(e.0)).map(|(m, e)| {
                    let name = view.project.media.get(m).map_or("A file", |m| &m.name);
                    format!("{name} could not be read: {e}")
                });
                st.bad = feed.errors.clone();
            }
        }
        if out.send(Decoded { turn, still: !w.playing, frame: at, view, got }).is_err() {
            return;
        }
        // At high speed, only the pictures that will be seen are made.
        next += (w.rate.abs().round() as i64).max(1) * if back { -1 } else { 1 };
    }
}

fn draw_loop(
    s: &Shared,
    progs: Arc<Programs>,
    from: &Receiver<Decoded>,
    free: &Receiver<Slot>,
    back: &Sender<Slot>,
    to: &Sender<Ready>,
    ctx: &eframe::egui::Context,
) {
    let gpu = progs.gpu.clone();
    let mut r = Compositor::new(progs);
    let (mut count, mut sampled) = (0, Instant::now());
    let small = gpu.target(320, 180, SCREEN);
    while let Ok(d) = from.recv() {
        let old = |w: &Want| w.turn != d.turn && !(d.still && !w.playing);
        if old(&s.want.lock().unwrap()) {
            continue;
        }
        let Ok(mut slot) = free.recv() else { return };
        // Drawing falls behind: leave out pictures whose moment has passed, if a newer one is waiting.
        if !d.still && s.clock.running.load(Acquire) && !from.is_empty() {
            let w = s.want.lock().unwrap().rate;
            let f = d.view.seq.fps;
            let takes = ((s.stats.lock().unwrap().draw * f.val() / 1e3) as i64).min(15);
            let now = s.clock.frame(f);
            if if w < 0.0 { d.frame > now - takes } else { d.frame < now + takes } {
                _ = back.send(slot);
                continue;
            }
        }
        let (gone, quit) = {
            let w = s.want.lock().unwrap();
            (old(&w), w.quit)
        };
        if quit {
            return;
        }
        if gone {
            _ = back.send(slot);
            continue;
        }
        let v = &d.view;
        if (slot.tex.width(), slot.tex.height()) != v.size {
            slot.tex = gpu.target(v.size.0, v.size.1, SCREEN);
            slot.fresh = true;
        }
        let t = Instant::now();
        let pic = r.frame(&v.project, &v.seq, d.frame, v.size.0, v.size.1, &d.got, &v.opts, Which::All);
        r.finish(&pic, &slot.tex, &v.seq.bg, v.seq.hdr, v.opts.grid);
        // Reading the picture back takes a moment, so while playing it happens a few times per second.
        let sample = v.sample && (d.still || sampled.elapsed() > Duration::from_millis(120));
        if sample {
            r.finish(&pic, &small, &v.seq.bg, v.seq.hdr, false);
        }
        r.submit();
        {
            let mut st = s.stats.lock().unwrap();
            smooth(&mut st.draw, t.elapsed().as_secs_f64() * 1e3);
            if let Some(e) = r.trouble.take() {
                st.error = Some(e);
            }
        }
        if to.send(Ready { turn: d.turn, still: d.still, frame: d.frame, slot }).is_err() {
            return;
        }
        if sample {
            count += 1;
            sampled = Instant::now();
            *s.sample.lock().unwrap() = Some(Arc::new(Sample { w: 320, h: 180, rgba: gpu.read(&small), n: count }));
        }
        ctx.request_repaint();
    }
}

/// Sound that is on its way to the device.
struct Feed {
    turn: u64,
    /// Playback, and not just a bit of sound while scrubbing.
    clock: bool,
    sent: i64,
    made: Instant,
    from: rtrb::Consumer<f32>,
}
type Device = (cpal::Stream, Sender<Feed>);
fn open_device(s: &Arc<Shared>, broken: &Arc<AtomicBool>) -> Res<Device> {
    let dev = cpal::default_host().default_output_device().ok_or("No sound device was found")?;
    let ch = dev.default_output_config().map_err(|e| e.to_string())?.channels().max(1) as usize;
    let config = cpal::StreamConfig { channels: ch as _, sample_rate: RATE as _, buffer_size: cpal::BufferSize::Default };
    let (tx, feeds) = unbounded::<Feed>();
    let (s, broken, mut feed) = (s.clone(), broken.clone(), None::<Feed>);
    broken.store(false, Release);
    let log = std::env::var_os("MPP_LOG").is_some();
    let st = dev
        .build_output_stream(
            config,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                while let Ok(f) = feeds.try_recv() {
                    feed = Some(f);
                }
                out.fill(0.0);
                let turn = s.sound.load(Acquire);
                let Some(f) = feed.as_mut().filter(|f| f.turn == turn) else { return };
                let mut n = 0;
                let v = f32::from_bits(s.volume.load(Acquire));
                let solo = s.solo.load(Acquire);
                for o in out.chunks_exact_mut(ch) {
                    // With nothing ready, the clock waits too, and with it the picture.
                    let (Ok(l), Ok(r)) = (f.from.pop(), f.from.pop()) else { break };
                    let (l, r) = match solo {
                        1 => ((l + r) * 0.5, (l + r) * 0.5),
                        2 => (l, l),
                        3 => (r, r),
                        4 => ((l - r) * 0.5, (l - r) * 0.5),
                        _ => (l, r),
                    };
                    let (l, r) = ((l * v).clamp(-1.0, 1.0), (r * v).clamp(-1.0, 1.0));
                    if ch == 1 {
                        o[0] = (l + r) * 0.5;
                    } else {
                        (o[0], o[1]) = (l, r);
                    }
                    n += 1;
                }
                if n == 0 || !f.clock {
                    return;
                }
                let t = info.timestamp();
                let late = (t.playback.saturating_duration_since(t.callback).as_micros() as i64).min(500_000);
                if f.sent == 0 && log {
                    eprintln!("sound: first {n} samples after {:?}, heard {} ms later", f.made.elapsed(), late / 1000);
                }
                let c = &s.clock;
                let mut zero = c.us() + late - f.sent * 1_000_000 / RATE as i64;
                if f.sent > 0 {
                    // The device calls a little early or late. Follow slowly, so that the picture runs evenly.
                    let old = c.zero.load(Acquire);
                    if (zero - old).abs() < 20_000 {
                        zero = old + (zero - old) / 16;
                    }
                }
                f.sent += n;
                c.zero.store(zero, Release);
                c.limit.store(f.sent, Release);
                c.running.store(true, Release);
            },
            move |e| {
                if !crate::record::harmless(&e) {
                    broken.store(true, Release);
                }
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    st.play().map_err(|e| e.to_string())?;
    Ok((st, tx))
}

/// Sound that is being made: where to put it, the next sample, speed, and how much is left when scrubbing.
struct Task {
    out: rtrb::Producer<f32>,
    pos: f64,
    rate: f64,
    left: Option<i64>,
    tape: Tape,
}
const PIECE: usize = 1024;
/// A device that plays nothing for this long is given up.
const SILENT: Duration = Duration::from_millis(2500);
fn sound_loop(s: &Arc<Shared>, ctx: &Arc<Ctx>, orders: &Receiver<Sound>, ui: &eframe::egui::Context) {
    let broken = Arc::new(AtomicBool::new(false));
    // Opening the device can take a second, so do it before it is needed.
    let mut dev: Option<Device> = open_device(s, &broken).ok();
    if let Some(d) = &dev {
        _ = d.0.pause();
    }
    let mut mixer = Mixer::default();
    let mut loud = (Loudness::default(), Watcher::default());
    let mut job: Option<Task> = None;
    let mut turn = 0;
    // Where the clock was last seen, and since when.
    let mut seen = (-1i64, Instant::now());
    let mut wide = vec![];
    let mut fill = |t: &mut Task, mixer: &mut Mixer, loud: &mut (Loudness, Watcher)| {
        let seq = s.want.lock().unwrap().view.seq.clone();
        while t.out.slots() >= PIECE * 2 && t.left.is_none_or(|l| l > 0) {
            // Faster or slower playback changes the pitch, like tape.
            let span = PIECE as f64 * t.rate;
            let first = t.pos.floor() as i64;
            let sound = t.tape.next(t.pos, t.rate, PIECE, &mut |from, d| {
                wide.resize(d.len(), 0f32);
                mixer.mix(ctx, &seq, from, d);
                wide.copy_from_slice(d);
            });
            if t.left.is_none() {
                let l: Vec<f32> = wide.iter().step_by(2).copied().collect();
                let r: Vec<f32> = wide.iter().skip(1).step_by(2).copied().collect();
                let (loud, watch) = loud;
                loud.push(&l, &r);
                watch.push(&l, &r);
                let m = Meter {
                    tracks: std::mem::take(&mut mixer.meters),
                    out: std::mem::take(&mut mixer.out),
                    lufs: [loud.momentary(), loud.short(), loud.integrated()],
                    detail: (s.clock.us() - s.asked.load(Acquire).max(0) < 1_000_000).then(|| Arc::new(watch.detail(loud))),
                };
                let mut q = s.meters.lock().unwrap();
                q.push_back((first, m));
                if q.len() > 200 {
                    q.pop_front();
                }
            }
            for (i, s) in sound.iter().enumerate() {
                for v in s {
                    // A bit of scrubbed sound fades in and out, so that it does not click.
                    let fade = t.left.map_or(1.0, |l| {
                        let left = (l - i as i64).max(0) as f32;
                        (left / 480.0).min(1.0)
                    });
                    _ = t.out.push(v * fade);
                }
            }
            t.pos += span;
            if let Some(l) = &mut t.left {
                *l -= PIECE as i64;
            }
        }
    };
    loop {
        let order = if job.is_some() {
            match orders.recv_timeout(Duration::from_millis(8)) {
                Ok(o) => Some(o),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            match orders.recv() {
                Ok(o) => Some(o),
                Err(_) => return,
            }
        };
        let mut start = None;
        match order {
            Some(Sound::Stop) => {
                job = None;
                if let Some(d) = &dev {
                    _ = d.0.pause();
                }
            }
            Some(Sound::Play(n, from, rate, only)) => {
                // Only the newest place matters when the playhead is dragged quickly.
                if only.is_some() && !orders.is_empty() {
                    continue;
                }
                turn = n;
                start = Some((from, rate, only));
            }
            None => {}
        }
        // Headphones were unplugged, or another device was chosen: go on where we were.
        if broken.swap(false, AcqRel) {
            dev = None;
            if let (Some(j), None) = (&job, start) {
                start = Some((s.clock.now(), j.rate, j.left));
            }
        }
        if let Some((from, rate, only)) = start {
            let t0 = Instant::now();
            job = None;
            // Backward and very fast playback is silent.
            if rate <= 0.0 || rate > 4.0 {
                if s.sound.load(Acquire) == turn {
                    s.clock.free_run();
                }
                ui.request_repaint();
                continue;
            }
            let mut why = None;
            if dev.is_none() {
                match open_device(s, &broken) {
                    Ok(d) => dev = Some(d),
                    Err(e) => why = Some(e),
                }
            }
            s.stats.lock().unwrap().no_sound = why;
            seen = (-1, Instant::now());
            // Enough to start with. The rest follows while it plays.
            let (tx, rx) = rtrb::RingBuffer::new(PIECE * 2 * 3);
            let mut t = Task { out: tx, pos: from as f64, rate, left: only, tape: Tape::default() };
            if only.is_none() {
                loud = Default::default();
            }
            fill(&mut t, &mut mixer, &mut loud);
            if only.is_none() {
                s.clock.from.store(from, Release);
            }
            match &dev {
                Some(d) => {
                    // The bigger buffer takes over with what is already mixed.
                    let (mut tx, big) = rtrb::RingBuffer::new(PIECE * 2 * 12);
                    let mut rx = rx;
                    while let Ok(v) = rx.pop() {
                        _ = tx.push(v);
                    }
                    t.out = tx;
                    _ = d.0.play();
                    _ = d.1.send(Feed { turn, clock: only.is_none(), sent: 0, made: t0, from: big });
                    job = Some(t);
                }
                None if only.is_none() && s.sound.load(Acquire) == turn => s.clock.free_run(),
                None => {}
            }
            ui.request_repaint();
        }
        if let Some(t) = &mut job {
            fill(t, &mut mixer, &mut loud);
            let now = s.clock.now();
            if now != seen.0 || t.left.is_some() {
                seen = (now, Instant::now());
            } else if seen.1.elapsed() > SILENT && s.sound.load(Acquire) == turn {
                // The device took the sound but does not play it. The picture goes on without.
                job = None;
                s.stats.lock().unwrap().no_sound = Some("The sound device does not respond".into());
                s.clock.from.store(now, Release);
                s.clock.free_run();
                if let Some(d) = dev.take() {
                    // Closing it may hang as well.
                    std::thread::spawn(move || drop(d));
                }
                ui.request_repaint();
            }
        }
    }
}
