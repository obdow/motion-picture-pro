//! Playback. Three threads work ahead of the screen: one decodes, one draws, one mixes the sound.
//! The sound device is the clock. A late picture is skipped, so picture and sound never drift apart.
use crate::gpu::{Gpu, Picture, Renderer, SCREEN};
use crate::media::{AudioReader, Color, Frame, RATE, ReadStats, Res, VideoReader};
use crate::timeline::{Clip, Project};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use eframe::wgpu::Texture;
use std::collections::VecDeque;
use std::sync::atomic::{
    AtomicBool, AtomicI64, AtomicU64,
    Ordering::{AcqRel, Acquire, Release},
};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Keeps the files used last open, because opening one takes a moment.
pub struct Readers {
    list: Vec<(u64, VideoReader)>,
    hw: bool,
    max: usize,
}
impl Readers {
    pub fn new(hw: bool, max: usize) -> Self {
        Self { list: vec![], hw, max }
    }
    pub fn get(&mut self, p: &Project, media: u64) -> Res<&mut VideoReader> {
        if let Some(i) = self.list.iter().position(|r| r.0 == media) {
            let r = self.list.remove(i);
            self.list.push(r);
        } else {
            let m = p.media(media).ok_or("The file is not in the project")?;
            if self.list.len() >= self.max {
                self.list.remove(0);
            }
            self.list.push((media, VideoReader::open(&m.path, self.hw)?));
        }
        Ok(&mut self.list.last_mut().unwrap().1)
    }
    pub fn stats(&self) -> ReadStats {
        self.list.iter().fold(ReadStats::default(), |a, r| ReadStats {
            decode: a.decode + r.1.stats.decode,
            copy: a.copy + r.1.stats.copy,
            frames: a.frames + r.1.stats.frames,
        })
    }
}

/// Mixes the timeline's sound. Preview and export use the same code.
#[derive(Default)]
pub struct Mixer {
    list: Vec<(u64, Option<AudioReader>)>,
}
impl Mixer {
    fn reader(&mut self, p: &Project, media: u64) -> Option<&mut AudioReader> {
        if let Some(i) = self.list.iter().position(|r| r.0 == media) {
            let r = self.list.remove(i);
            self.list.push(r);
        } else {
            let m = p.media(media)?;
            if self.list.len() >= 6 {
                self.list.remove(0);
            }
            self.list.push((media, m.has_audio.then(|| AudioReader::open(&m.path).ok()).flatten()));
        }
        self.list.last_mut()?.1.as_mut()
    }
    /// Stereo sound from a sample position of the timeline on.
    pub fn mix(&mut self, p: &Project, from: i64, out: &mut [f32]) {
        out.fill(0.0);
        let end = from + out.len() as i64 / 2;
        let f = p.fps;
        for c in &p.clips {
            let (a, b) = (sample_of(c.start, f), sample_of(c.end(), f));
            if b <= from || a >= end {
                continue;
            }
            let (x, y) = (a.max(from), b.min(end));
            let src = (c.src_in * RATE as f64).round() as i64 + x - a;
            if let Some(r) = self.reader(p, c.media) {
                r.read(src, &mut out[(x - from) as usize * 2..(y - from) as usize * 2]);
            }
        }
    }
}
pub fn sample_of(frame: i64, f: crate::timeline::Fps) -> i64 {
    (frame as i128 * RATE as i128 * f.den as i128 / f.num as i128) as i64
}

/// The position of the sound that is audible right now.
struct Clock {
    /// Sample where this playback started.
    from: AtomicI64,
    /// The moment `from` was heard, in microseconds since `born`. Moves later when the sound had to wait.
    zero: AtomicI64,
    /// The device has no sound after this sample yet, so the clock stops there.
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
        let t = from + (self.us() - self.zero.load(Acquire)).max(0) * RATE as i64 / 1_000_000;
        t.min(self.limit.load(Acquire))
    }
    /// Without a sound device, time passes by itself.
    fn free_run(&self) {
        self.limit.store(i64::MAX, Release);
        self.zero.store(self.us(), Release);
        self.running.store(true, Release);
    }
}

#[derive(Clone)]
struct Want {
    /// Changes when everything prepared so far is useless.
    turn: u64,
    project: Arc<Project>,
    frame: i64,
    playing: bool,
    size: (u32, u32),
    hw: bool,
    quit: bool,
}
struct Shared {
    want: Mutex<Want>,
    wake: Condvar,
    clock: Clock,
    stats: Mutex<Stats>,
    /// Sound turns: raised with every start and stop.
    sound: AtomicU64,
}
#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub how: &'static str,
    /// Milliseconds per picture, smoothed.
    pub decode: f64,
    pub copy: f64,
    pub draw: f64,
    pub shown: u64,
    pub skipped: u64,
    pub error: Option<String>,
    pub no_sound: Option<String>,
}
struct Decoded {
    turn: u64,
    /// Not part of playback. Shown even when it is no longer the newest, so that fast scrubbing keeps moving.
    still: bool,
    frame: i64,
    pic: Option<(Clip, Arc<Frame>, u32, Color)>,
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
    last_shown: i64,
    last_project: Arc<Project>,
    sound: Sender<Sound>,
}
enum Sound {
    Play(u64, i64),
    Stop,
}

impl Player {
    pub fn new(gpu: Gpu, ctx: eframe::egui::Context, hw: bool) -> Self {
        let project = Arc::new(Project::default());
        let s = Arc::new(Shared {
            want: Mutex::new(Want { turn: 1, project: project.clone(), frame: 0, playing: false, size: (640, 360), hw, quit: false }),
            wake: Condvar::new(),
            clock: Clock { from: 0.into(), zero: 0.into(), limit: 0.into(), running: false.into(), born: Instant::now() },
            stats: Default::default(),
            sound: 0.into(),
        });
        let (dt, dr) = bounded(5);
        let (rt, ready) = unbounded();
        let (free, fr) = unbounded();
        for _ in 0..5 {
            _ = free.send(Slot { tex: gpu.target(16, 16, SCREEN), id: None, fresh: true });
        }
        let (sound, sr) = unbounded();
        let a = s.clone();
        thread("decode", move || decode_loop(&a, &dt));
        let (a, back, c) = (s.clone(), free.clone(), ctx.clone());
        thread("draw", move || draw_loop(&a, gpu, &dr, &fr, &back, &rt, &c));
        let a = s.clone();
        thread("sound", move || sound_loop(&a, &sr, &ctx));
        Self { s, ready, free, line: VecDeque::new(), shown: None, playing: false, last_shown: -1, last_project: project, sound }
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
    pub fn set_project(&mut self, p: &Arc<Project>) {
        if Arc::ptr_eq(p, &self.last_project) {
            return;
        }
        // While playing, a new blur amount is picked up on the way. New cuts need new pictures.
        let bare = |p: &Project| p.clips.iter().map(|c| Clip { blur: 0.0, ..c.clone() }).collect::<Vec<_>>();
        let cuts = bare(p) != bare(&self.last_project) || p.fps != self.last_project.fps;
        self.last_project = p.clone();
        let here = self.frame();
        self.change(!self.playing || cuts, |w| {
            w.project = p.clone();
            w.frame = here;
        });
    }
    pub fn set_size(&mut self, size: (u32, u32)) {
        if self.s.want.lock().unwrap().size != size {
            let here = self.frame();
            self.change(!self.playing, |w| {
                w.size = size;
                w.frame = here;
            });
        }
    }
    pub fn seek(&mut self, frame: i64) {
        let same = !self.playing && self.s.want.lock().unwrap().frame == frame;
        if same {
            return;
        }
        let playing = self.playing;
        if playing {
            self.stop();
        }
        self.change(true, |w| w.frame = frame.max(0));
        if playing {
            self.play();
        }
    }
    pub fn play(&mut self) {
        let from = self.s.want.lock().unwrap().frame;
        self.last_shown = from;
        self.playing = true;
        let n = self.s.sound.fetch_add(1, AcqRel) + 1;
        self.s.clock.running.store(false, Release);
        self.s.clock.from.store(sample_of(from, self.last_project.fps), Release);
        self.change(true, |w| w.playing = true);
        _ = self.sound.send(Sound::Play(n, sample_of(from, self.last_project.fps)));
    }
    pub fn stop(&mut self) {
        let here = self.frame();
        self.playing = false;
        self.s.sound.fetch_add(1, AcqRel);
        self.s.clock.running.store(false, Release);
        _ = self.sound.send(Sound::Stop);
        self.change(true, |w| {
            w.playing = false;
            w.frame = here;
        });
    }
    /// The sound is on its way, and with it the clock.
    pub fn running(&self) -> bool {
        self.playing && self.s.clock.running.load(Acquire)
    }
    /// The frame at the playhead.
    pub fn frame(&self) -> i64 {
        if self.playing {
            frame_at(&self.s.clock, self.last_project.fps).clamp(0, self.last_project.len())
        } else {
            self.s.want.lock().unwrap().frame
        }
    }
    /// Seconds until the next frame is due.
    pub fn next_in(&self) -> f64 {
        let f = self.last_project.fps.val();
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
        while self.line.front().is_some_and(|x| !self.playing || x.frame <= now) {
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
                s.skipped += (x.frame - self.last_shown - 1).max(0) as u64;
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
fn frame_at(c: &Clock, f: crate::timeline::Fps) -> i64 {
    (c.now() as f64 / RATE as f64 * f.val() + 1e-6).floor() as i64
}
fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).spawn(f).expect("Windows could not start a thread");
}
fn smooth(old: &mut f64, new: f64) {
    *old = if *old == 0.0 { new } else { *old * 0.85 + new * 0.15 };
}

fn decode_loop(s: &Shared, out: &Sender<Decoded>) {
    let mut readers = Readers::new(true, 4);
    let mut hw = true;
    let (mut turn, mut next) = (0, 0);
    loop {
        let w = {
            let mut w = s.want.lock().unwrap();
            // Done with this turn: sleep until something changes.
            while !w.quit && w.turn == turn && !(w.playing && next < w.project.len()) {
                w = s.wake.wait(w).unwrap();
            }
            w.clone()
        };
        if w.quit {
            return;
        }
        if w.hw != hw {
            hw = w.hw;
            readers = Readers::new(hw, 4);
        }
        if w.turn != turn {
            (turn, next) = (w.turn, w.frame);
        }
        if w.playing && s.clock.running.load(Acquire) {
            // Too slow for this footage: go on where the sound will be when the picture is ready.
            let now = frame_at(&s.clock, w.project.fps);
            if next < now {
                let st = s.stats.lock().unwrap();
                next = now + ((st.decode + st.copy + st.draw) * w.project.fps.val() / 1e3).ceil().min(15.0) as i64;
            }
        }
        let mut pic = None;
        if let Some(c) = w.project.at(next)
            && w.project.media(c.media).is_some_and(|m| m.has_video)
        {
            let t = w.project.src_time(c, next);
            let r = readers.get(&w.project, c.media).and_then(|r| {
                let old = r.stats;
                let f = r.at(t)?;
                let mut st = s.stats.lock().unwrap();
                if r.stats.frames > old.frames {
                    smooth(&mut st.decode, (r.stats.decode - old.decode) * 1e3 / (r.stats.frames - old.frames) as f64);
                    smooth(&mut st.copy, (r.stats.copy - old.copy) * 1e3);
                }
                st.how = r.how();
                Ok((f, r.rotation, r.color))
            });
            match r {
                Ok((f, rot, col)) => pic = Some((c.clone(), f, rot, col)),
                Err(e) => s.stats.lock().unwrap().error = Some(e),
            }
        }
        if out.send(Decoded { turn, still: !w.playing, frame: next, pic }).is_err() {
            return;
        }
        next += 1;
    }
}

fn draw_loop(
    s: &Shared,
    gpu: Gpu,
    from: &Receiver<Decoded>,
    free: &Receiver<Slot>,
    back: &Sender<Slot>,
    to: &Sender<Ready>,
    ctx: &eframe::egui::Context,
) {
    let mut r = Renderer::new(gpu.clone());
    while let Ok(d) = from.recv() {
        let old = |w: &Want| w.turn != d.turn && !(d.still && !w.playing);
        if old(&s.want.lock().unwrap()) {
            continue;
        }
        let Ok(mut slot) = free.recv() else { return };
        // Drawing falls behind: leave out pictures whose moment has passed, if a newer one is waiting.
        if !d.still && s.clock.running.load(Acquire) && !from.is_empty() {
            let f = s.want.lock().unwrap().project.fps;
            let takes = (s.stats.lock().unwrap().draw * f.val() / 1e3) as i64;
            if d.frame < frame_at(&s.clock, f) + takes.min(15) {
                _ = back.send(slot);
                continue;
            }
        }
        let w = s.want.lock().unwrap().clone();
        if w.quit {
            return;
        }
        if old(&w) {
            _ = back.send(slot);
            continue;
        }
        if (slot.tex.width(), slot.tex.height()) != w.size {
            slot.tex = gpu.target(w.size.0, w.size.1, SCREEN);
            slot.fresh = true;
        }
        let t = Instant::now();
        let p = d.pic.as_ref().map(|(c, f, rot, col)| Picture {
            frame: f,
            rotation: *rot,
            color: *col,
            blur: w.project.clip(c.id).map_or(c.blur, |c| c.blur),
        });
        let res = r.draw(p.as_ref(), (w.project.width, w.project.height), &slot.tex);
        {
            let mut st = s.stats.lock().unwrap();
            smooth(&mut st.draw, t.elapsed().as_secs_f64() * 1e3);
            if let Err(e) = res {
                st.error = Some(e);
            }
        }
        if to.send(Ready { turn: d.turn, still: d.still, frame: d.frame, slot }).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// Sound that is on its way to the device.
struct Feed {
    turn: u64,
    start: i64,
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
                for o in out.chunks_exact_mut(ch) {
                    // With nothing ready, the clock waits too, and with it the picture.
                    let (Ok(l), Ok(r)) = (f.from.pop(), f.from.pop()) else { break };
                    if ch == 1 {
                        o[0] = (l + r) * 0.5;
                    } else {
                        (o[0], o[1]) = (l, r);
                    }
                    n += 1;
                }
                if n == 0 {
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
                c.limit.store(f.start + f.sent, Release);
                c.running.store(true, Release);
            },
            move |_| broken.store(true, Release),
            None,
        )
        .map_err(|e| e.to_string())?;
    st.play().map_err(|e| e.to_string())?;
    Ok((st, tx))
}

fn sound_loop(s: &Arc<Shared>, orders: &Receiver<Sound>, ctx: &eframe::egui::Context) {
    const PIECE: usize = 1024;
    let broken = Arc::new(AtomicBool::new(false));
    // Opening the device can take a second, so do it before it is needed.
    let mut dev: Option<Device> = open_device(s, &broken).ok();
    if let Some(d) = &dev {
        _ = d.0.pause();
    }
    let mut mixer = Mixer::default();
    let mut job: Option<(rtrb::Producer<f32>, i64)> = None;
    let mut buf = vec![0f32; PIECE * 2];
    let mut turn = 0;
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
            Some(Sound::Play(n, from)) => {
                turn = n;
                start = Some(from);
            }
            None => {}
        }
        // Headphones were unplugged, or another device was chosen: go on where we were.
        if broken.swap(false, AcqRel) {
            dev = None;
            if job.is_some() && start.is_none() {
                start = Some(s.clock.now());
            }
        }
        if let Some(from) = start {
            let t0 = Instant::now();
            let mut why = None;
            if dev.is_none() {
                match open_device(s, &broken) {
                    Ok(d) => dev = Some(d),
                    Err(e) => why = Some(e),
                }
            }
            s.stats.lock().unwrap().no_sound = why;
            let (mut tx, rx) = rtrb::RingBuffer::new(PIECE * 2 * 12);
            let mut pos = from;
            let p = s.want.lock().unwrap().project.clone();
            // Enough to start with. The rest follows while it plays.
            for _ in 0..3 {
                mixer.mix(&p, pos, &mut buf);
                buf.iter().for_each(|x| _ = tx.push(*x));
                pos += PIECE as i64;
            }
            s.clock.from.store(from, Release);
            match &dev {
                Some(d) => {
                    _ = d.0.play();
                    _ = d.1.send(Feed { turn, start: from, sent: 0, made: t0, from: rx });
                    job = Some((tx, pos));
                }
                None => {
                    job = None;
                    if s.sound.load(Acquire) == turn {
                        s.clock.free_run();
                    }
                }
            }
            ctx.request_repaint();
        }
        if let Some((tx, pos)) = &mut job {
            let p = s.want.lock().unwrap().project.clone();
            while tx.slots() >= PIECE * 2 {
                mixer.mix(&p, *pos, &mut buf);
                buf.iter().for_each(|x| _ = tx.push(*x));
                *pos += PIECE as i64;
            }
        }
    }
}
