//! What the computer is doing, and why playback is slow. Numbers are collected only while something on screen shows them.
use crate::app::App;
use crate::compose::{Compositor, Opts, Programs};
use crate::feed::{FeedOpts, Feeder};
use crate::gpu::SCREEN;
use crate::model::*;
use crate::ops::Ids;
use crate::plan::{View, Which};
use eframe::wgpu;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The names are the same as in version 1, whose settings are taken over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub readout: bool,
    /// Lower the preview quality while playback falls behind, down to `min`.
    pub auto: bool,
    pub min: f64,
    pub hold: bool,
    pub hints: bool,
    pub proxies: bool,
    pub memory: bool,
}
impl Default for Rules {
    fn default() -> Self {
        Rules { readout: true, auto: true, min: 0.25, hold: true, hints: true, proxies: false, memory: true }
    }
}
/// One second. Percent, and bytes.
#[derive(Clone, Default, Debug)]
pub struct Sample {
    pub cpu: f64,
    pub app: f64,
    pub mem: f64,
    pub mem_app: f64,
    pub mem_total: f64,
    pub gpu: Option<f64>,
    pub gpu_app: Option<f64>,
    pub dec: Option<f64>,
    pub enc: Option<f64>,
    pub disk: Option<f64>,
    pub disk_rate: f64,
    pub free: Option<f64>,
    /// Pictures shown per second while playing, and how many there should be.
    pub fps: Option<f64>,
    pub want: f64,
    pub export: Option<f64>,
}
pub struct Computer {
    pub cpu: String,
    pub threads: usize,
    pub os: String,
    pub gpu: String,
    pub driver: String,
    pub software: bool,
}
pub enum Fix {
    EffectOff(Id, Id),
    UseProxies,
    MakeProxy(Id),
    Render,
}
pub struct Finding {
    pub title: String,
    pub ms: Option<f64>,
    pub detail: String,
    pub bad: bool,
    pub fix: Option<(&'static str, Fix)>,
}
impl Finding {
    fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Finding { title: title.into(), ms: None, detail: detail.into(), bad: false, fix: None }
    }
}
#[derive(PartialEq, Clone, Copy)]
pub enum Page {
    Live,
    Computer,
    Rules,
}
pub struct Perf {
    pub history: VecDeque<Sample>,
    pub open: bool,
    pub page: Page,
    /// Part of the chosen preview quality that is used while playing.
    pub mul: f64,
    pub slow: bool,
    pub findings: Option<(i64, Vec<Finding>)>,
    pub busy: bool,
    pub computer: Option<Arc<Computer>>,
    collecting: Option<Arc<AtomicBool>>,
    warned: Option<Instant>,
    second: (Instant, u64),
    watch: Watch,
}
struct Watch {
    playing: bool,
    since: Instant,
    at: Instant,
    shown: u64,
    low: u32,
    tried: bool,
}
impl Default for Perf {
    fn default() -> Self {
        let now = Instant::now();
        Perf {
            history: VecDeque::new(),
            open: false,
            page: Page::Live,
            mul: 1.0,
            slow: false,
            findings: None,
            busy: false,
            computer: None,
            collecting: None,
            warned: None,
            second: (now, 0),
            watch: Watch { playing: false, since: now, at: now, shown: 0, low: 0, tried: false },
        }
    }
}
impl Drop for Perf {
    fn drop(&mut self) {
        if let Some(q) = &self.collecting {
            q.store(true, Relaxed);
        }
    }
}

impl App {
    /// The size of the preview in parts of the full picture: what was chosen, or less while playback catches up.
    pub fn live_quality(&self) -> f64 {
        let q = self.prefs.preview as f64;
        if self.program.playing { (q * self.perf.mul).max(q.min(self.prefs.perf.min)) } else { q }
    }
    /// Once per screen refresh.
    pub fn watch_perf(&mut self) {
        let r = &self.prefs.perf;
        let want = r.readout || r.memory || self.perf.open;
        match &self.perf.collecting {
            None if want && self.probe.is_none() => {
                let quit = Arc::new(AtomicBool::new(false));
                self.perf.collecting = Some(quit.clone());
                let (post, cache) = (self.work.post(), self.prefs.cache());
                std::thread::spawn(move || {
                    let mut m = Machine::new(cache);
                    loop {
                        std::thread::sleep(Duration::from_secs(1));
                        if quit.load(Relaxed) {
                            return;
                        }
                        let s = m.sample();
                        post(Box::new(move |a| a.take_sample(s)));
                    }
                });
            }
            Some(q) if !want => {
                q.store(true, Relaxed);
                self.perf.collecting = None;
            }
            _ => {}
        }
        if self.perf.open && self.perf.computer.is_none() {
            let i = &self.progs.gpu.info;
            self.perf.computer = Some(Arc::new(computer(i)));
        }
        self.watch_playback();
    }
    fn take_sample(&mut self, mut s: Sample) {
        let (shown, now) = (self.program.stats().shown, Instant::now());
        if self.program.playing {
            let (t, n) = self.perf.second;
            s.fps = Some(shown.saturating_sub(n) as f64 / (now - t).as_secs_f64().max(0.01));
            s.want = self.wanted_fps();
        }
        self.perf.second = (now, shown);
        s.export = self.exports.speed();
        if self.prefs.perf.memory
            && s.mem_total > 0.0
            && s.mem / s.mem_total > 0.93
            && self.perf.warned.is_none_or(|t| t.elapsed().as_secs() > 120)
        {
            self.perf.warned = Some(now);
            self.thumbs.clear();
            self.say("Memory is almost full. Saved pictures were cleared to make room. Closing other apps would help.");
        }
        self.perf.history.push_back(s);
        while self.perf.history.len() > 120 {
            self.perf.history.pop_front();
        }
    }
    /// Screens show 60 pictures a second at most.
    fn wanted_fps(&self) -> f64 {
        self.fps().min(60.0)
    }
    /// Steps in when the picture can't keep up with the sound.
    fn watch_playback(&mut self) {
        let (shown, now, playing) = (self.program.stats().shown, Instant::now(), self.program.playing);
        let want = self.wanted_fps();
        let steady = playing && self.program.rate == 1.0;
        let w = &mut self.perf.watch;
        if playing != w.playing {
            *w = Watch { playing, since: now, at: now, shown, low: 0, tried: false };
            if playing {
                self.perf.slow = false;
            }
            return;
        }
        if !steady || (now - w.since).as_millis() < 1200 {
            (w.at, w.shown) = (now, shown);
            return;
        }
        let dt = (now - w.at).as_secs_f64();
        if dt < 0.7 {
            return;
        }
        let got = shown.saturating_sub(w.shown) as f64 / dt;
        (w.at, w.shown) = (now, shown);
        if got >= want * 0.87 {
            w.low = 0;
            return;
        }
        w.low += 1;
        if w.low < 2 {
            return;
        }
        w.low = 0;
        let r = self.prefs.perf.clone();
        if r.auto && self.prefs.preview as f64 * self.perf.mul > r.min + 1e-3 {
            self.perf.mul /= 2.0;
            return;
        }
        self.perf.slow = true;
        if r.proxies && !std::mem::replace(&mut self.perf.watch.tried, true) {
            for m in self.heavy_here() {
                self.make_proxy(&m, true);
            }
        }
    }
    /// Files under the playhead that are hard to decode and have no stand-in.
    fn heavy_here(&self) -> Vec<Arc<Media>> {
        let (p, s) = (&self.doc.p, self.seq());
        let mut seen = HashSet::new();
        let big = |m: &Media| m.bit_depth > 8.0 || m.width * m.height > 2.3e6 || m.fps.val() > 50.0;
        p.needs(s, self.playhead(), Which::All)
            .into_iter()
            .filter(|n| !n.side && n.media.kind == MediaKind::Video && !n.media.path.is_empty() && big(&n.media))
            .filter(|n| !self.proxies.contains_key(&n.media.id) && seen.insert(n.media.id.clone()))
            .map(|n| n.media)
            .collect()
    }
    /// Draws the frame under the playhead with and without each part, and times how fast each file can be read.
    pub fn analyze(&mut self) {
        if std::mem::replace(&mut self.perf.busy, true) {
            return;
        }
        self.pause();
        self.perf.findings = None;
        let (p, s, f) = (self.doc.p.clone(), self.seq().clone(), self.playhead());
        let q = self.prefs.preview as f64;
        let size = (((s.width as f64 * q) as u32).max(16), ((s.height as f64 * q) as u32).max(16));
        let feed = FeedOpts { hw: !self.prefs.no_hw, proxies: self.proxies.clone() };
        let (progs, on, exists) = (
            self.progs.clone(),
            self.prefs.use_proxies,
            self.status.iter().filter(|x| x.1.proxy.is_some()).map(|x| x.0.clone()).collect::<HashSet<Id>>(),
        );
        self.work.aside(
            move || find(progs, &p, &s, f, size, &feed, on, &exists),
            move |a, mut l| {
                let label = a.work.list.iter().find(|t| t.running.load(Relaxed)).map(|t| t.label.clone());
                if let Some(t) = label {
                    let more = if a.work.list.len() > 1 { format!(" and {} more", a.work.list.len() - 1) } else { String::new() };
                    l.1.push(Finding::new("Background work is running", format!("{t}{more}. Playback is smoother when it finishes.")));
                }
                if let Some(s) = a.perf.history.back() {
                    if s.mem / s.mem_total.max(1.0) > 0.9 {
                        l.1.push(Finding {
                            bad: true,
                            ..Finding::new("Memory is almost full", "Closing other apps, especially browsers, gives the editor more room.")
                        });
                    }
                    if let Some(n) = s.free.filter(|n| *n < 5e9) {
                        let t = format!("{:.1} GB is left. Clear the media cache in Preferences or move it to another drive.", n / 1e9);
                        l.1.push(Finding { bad: true, ..Finding::new("The cache drive is almost full", t) });
                    }
                }
                if l.1.is_empty() {
                    let t = format!("It takes {:.0} ms to draw, and there are {:.0} ms for each frame.", l.0, budget(a.fps()));
                    l.1.push(Finding::new("Nothing is slowing this frame down", t));
                }
                (a.perf.findings, a.perf.busy) = (Some((f, l.1)), false);
            },
        );
    }
    pub fn fix(&mut self, f: &Fix) {
        match f {
            Fix::EffectOff(c, e) => self.patch("Turn off effect", &[c.clone()], false, |c| {
                c.effects.iter_mut().filter(|x| x.id == *e).for_each(|x| x.enabled = false)
            }),
            Fix::UseProxies => {
                self.prefs.use_proxies = true;
                self.prefs.save();
                self.update_proxies();
            }
            Fix::MakeProxy(m) => {
                if let Some(m) = self.doc.p.media.get(m).cloned() {
                    self.make_proxy(&m, false);
                    self.say("Making a proxy. Playback switches to it when it is ready.");
                }
            }
            Fix::Render => self.render_previews(crate::previews::What::Heavy),
        }
    }
}
/// Milliseconds for each frame.
fn budget(fps: f64) -> f64 {
    1000.0 / fps.min(60.0)
}
fn change(s: &Sequence, id: &Id, f: impl Fn(&mut Clip)) -> Sequence {
    let mut s = s.clone();
    for t in s.tracks.iter_mut().filter(|t| t.clips.iter().any(|c| c.id == *id)) {
        Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == *id).for_each(|c| f(Arc::make_mut(c)));
    }
    s
}
#[allow(clippy::too_many_arguments)]
fn find(
    progs: Arc<Programs>,
    p: &Project,
    s: &Sequence,
    f: i64,
    (w, h): (u32, u32),
    feed: &FeedOpts,
    use_proxies: bool,
    has: &HashSet<Id>,
) -> (f64, Vec<Finding>) {
    let budget = budget(s.fps.val());
    let mut out = vec![];
    let gpu = progs.gpu.clone();
    if gpu.info.device_type == wgpu::DeviceType::Cpu {
        let t = format!(
            "Pictures are being drawn by the processor ({}). Installing the latest graphics driver from AMD, Intel or NVIDIA usually fixes this.",
            gpu.info.name
        );
        out.push(Finding { bad: true, ..Finding::new("The graphics chip is not being used", t) });
    }
    let mut c = Compositor::new(progs);
    let mut fd = Feeder::new(8);
    let get = fd.get(&p.needs(s, f, Which::All), feed);
    let target = gpu.target(16, 16, SCREEN);
    let mut time = |s: &Sequence| {
        let mut l: Vec<f64> = (0..6)
            .map(|_| {
                let t = Instant::now();
                let pic = c.frame(p, s, f, w, h, &get, &Opts::default(), Which::All);
                c.finish(&pic, &target, "#000000", false, false);
                c.submit();
                // Reading a picture back waits until the chip is done.
                gpu.read(&target);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .skip(1)
            .collect();
        l.sort_by(f64::total_cmp);
        l[l.len() / 2]
    };
    let full = time(s);
    let mut clips: Vec<Arc<Clip>> = vec![];
    for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.muted) {
        match t.view(f) {
            Some(View::Clip(l)) => clips.push(l.clip),
            Some(View::Trans { a, b, .. }) => clips.extend([a, b].into_iter().flatten().map(|l| l.clip)),
            None => {}
        }
    }
    for c in &clips {
        let name: String = match &c.text {
            Some(t) => t.text.lines().next().unwrap_or("").chars().take(40).collect(),
            None => c.name.clone(),
        };
        for e in c.effects.iter().filter(|e| e.enabled) {
            let Some(k) = crate::looks::effect(&e.kind) else { continue };
            let d = full - time(&change(s, &c.id, |c| c.effects.retain(|x| x.id != e.id)));
            if d > budget * 0.12 {
                out.push(Finding {
                    ms: Some(d),
                    fix: Some(("Turn the effect off", Fix::EffectOff(c.id.clone(), e.id.clone()))),
                    ..Finding::new(format!("{} on {name}", k.name), "This effect takes a large share of the time for each frame.")
                });
            }
        }
        if c.grade.as_ref().is_some_and(|g| g.enabled) {
            let d = full - time(&change(s, &c.id, |c| c.grade = None));
            if d > budget * 0.15 {
                let t = "Color selections and LUTs add to the work for each frame.";
                out.push(Finding { ms: Some(d), ..Finding::new(format!("Color grade on {name}"), t) });
            }
        }
        if c.masks.iter().any(|m| m.enabled) {
            let d = full - time(&change(s, &c.id, |c| c.masks.clear()));
            if d > budget * 0.15 {
                out.push(Finding {
                    ms: Some(d),
                    ..Finding::new(format!("Masks on {name}"), "Masks that move are drawn again for every frame.")
                });
            }
        }
    }
    let mut seen = Ids::new();
    for c in &clips {
        let Some(m) = p.media_of(c).filter(|m| m.kind == MediaKind::Video && m.sequence_id.is_none() && Path::new(&m.path).exists()) else {
            continue;
        };
        if !seen.insert(m.id.clone()) {
            continue;
        }
        let mut only = change(s, &c.id, |c| {
            (c.masks, c.effects, c.matte, c.erase) = (vec![], vec![], None, None);
        });
        for t in &mut only.tracks {
            let t = Arc::make_mut(t);
            t.transitions.clear();
            t.clips.retain(|x| x.id == c.id);
        }
        let mut fd = Feeder::new(4);
        let end = (c.end() - 1).min(f + 24);
        fd.get(&p.needs(&only, f.min(end), Which::All), feed);
        let (t, n) = (Instant::now(), (end - f).max(1));
        for i in 1..=n {
            fd.get(&p.needs(&only, f + i, Which::All), feed);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        if ms <= budget * 0.8 {
            continue;
        }
        let why = if m.width * m.height > 2.3e6 {
            format!("It is {} × {}, which is a lot to decode.", m.width, m.height)
        } else if m.bit_depth > 8.0 {
            "10-bit footage takes longer to decode.".into()
        } else {
            "It takes longer to decode than there is time for.".into()
        };
        let made = has.contains(&m.id);
        let (more, fix) = if made && !use_proxies {
            ("It has a proxy, but proxies are turned off.", Some(("Turn on proxies", Fix::UseProxies)))
        } else if made {
            ("It is slow even with its proxy.", None)
        } else {
            (
                "A proxy is a smaller stand-in for editing. Exports still use the original.",
                Some(("Make a proxy", Fix::MakeProxy(m.id.clone()))),
            )
        };
        out.push(Finding { ms: Some(ms), bad: true, fix, ..Finding::new(format!("Reading {}", m.name), format!("{why} {more}")) });
    }
    out.sort_by(|a, b| b.ms.unwrap_or(1e9).total_cmp(&a.ms.unwrap_or(1e9)));
    if full > budget * 0.8 {
        let fps = s.fps.val();
        let t = format!(
            "All the layers together take {full:.0} ms for each frame. At {} fps there are {budget:.0} ms.",
            (fps * 100.0).round() / 100.0
        );
        out.push(Finding {
            ms: Some(full),
            bad: true,
            fix: Some(("Render this section", Fix::Render)),
            ..Finding::new("Drawing the picture", t)
        });
    }
    (full, out)
}

pub fn cpu_name() -> String {
    system::cpu_name()
}
/// Seconds that the processor has worked for the thread that calls this.
pub fn thread_time() -> f64 {
    system::thread_time()
}
/// Seconds that the processor has worked for this app.
pub fn own_time() -> f64 {
    system::family().iter().find(|p| p.id == std::process::id()).map_or(0.0, |p| p.time)
}

// ---- reading the computer ------------------------------------------------------------------
fn computer(i: &wgpu::AdapterInfo) -> Computer {
    let driver = format!("{} {}", i.driver, i.driver_info).trim().to_string();
    Computer {
        cpu: system::cpu_name(),
        threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
        os: system::os_name(),
        gpu: i.name.clone(),
        driver,
        software: i.device_type == wgpu::DeviceType::Cpu,
    }
}
pub fn free_space(p: &Path) -> Option<u64> {
    // The folder itself may not exist yet.
    system::free_space(p.ancestors().find(|a| a.exists())?)
}
struct Machine {
    cache: PathBuf,
    /// Busy and total time of all processors, and of this app.
    last: (f64, f64, HashMap<u32, f64>),
    counters: Option<system::Counters>,
    n: u32,
    free: Option<f64>,
}
impl Machine {
    fn new(cache: PathBuf) -> Self {
        let (busy, total) = system::cpu();
        let own = system::family().into_iter().map(|p| (p.id, p.time)).collect();
        Machine { cache, last: (busy, total, own), counters: system::Counters::new(), n: 0, free: None }
    }
    fn sample(&mut self) -> Sample {
        let ((busy, total), own) = (system::cpu(), system::family());
        let d = (total - self.last.1).max(1e-6);
        // What a process that started in between used before is small, so it counts from zero.
        let app: f64 = own.iter().map(|p| (p.time - self.last.2.get(&p.id).copied().unwrap_or(0.0)).max(0.0)).sum();
        let (mem, mem_total) = system::memory();
        let mut s = Sample {
            cpu: ((busy - self.last.0) / d * 100.0).clamp(0.0, 100.0),
            app: (app / d * 100.0).clamp(0.0, 100.0),
            mem,
            mem_total,
            mem_app: own.iter().map(|p| p.memory).sum(),
            ..Default::default()
        };
        if self.n.is_multiple_of(10) {
            self.free = free_space(&self.cache).map(|n| n as f64);
        }
        self.n += 1;
        s.free = self.free;
        self.last = (busy, total, own.iter().map(|p| (p.id, p.time)).collect());
        if let Some(c) = &mut self.counters {
            let pids: Vec<u32> = own.iter().map(|p| p.id).collect();
            c.read(&pids, &mut s);
        }
        s
    }
}
/// A program that belongs to the app: itself and its helpers. Seconds of processor time, and bytes.
struct Process {
    id: u32,
    time: f64,
    memory: f64,
}
/// Adds up the engines of the graphics chip per kind, the way Task Manager does. Names look like
/// `pid_1234_luid_0x00000000_0x0000C5A1_phys_0_eng_3_engtype_VideoDecode`.
fn engines(l: &[(String, f64)], pids: &[u32], s: &mut Sample) {
    if l.is_empty() {
        return;
    }
    let (mut all, mut mine): (HashMap<String, f64>, HashMap<String, f64>) = Default::default();
    for (n, v) in l {
        let Some((pid, rest)) = n.strip_prefix("pid_").and_then(|n| n.split_once('_')) else { continue };
        let Some((chip, kind)) = rest.split_once("_engtype_") else { continue };
        let chip = chip.split("_phys").next().unwrap_or("");
        let k = format!("{chip}|{}", kind.to_lowercase());
        if pid.parse().is_ok_and(|p| pids.contains(&p)) {
            *mine.entry(k.clone()).or_default() += v;
        }
        *all.entry(k).or_default() += v;
    }
    let top = |m: &HashMap<String, f64>, w: &[&str]| {
        Some(m.iter().filter(|x| w.is_empty() || w.iter().any(|w| x.0.contains(w))).map(|x| *x.1).fold(0.0, f64::max).min(100.0))
    };
    (s.gpu, s.gpu_app) = (top(&all, &[]), top(&mine, &[]));
    (s.dec, s.enc) = (top(&all, &["decode", "codec"]), top(&all, &["encode"]));
}
#[cfg(windows)]
mod system {
    use super::{Process, Sample, engines};
    use std::path::Path;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Performance::*;
    use windows_sys::Win32::System::ProcessStatus::*;
    use windows_sys::Win32::System::Registry::*;
    use windows_sys::Win32::System::SystemInformation::*;
    use windows_sys::Win32::System::Threading::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn secs(t: FILETIME) -> f64 {
        (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) as f64 / 1e7
    }
    fn registry(key: &str, name: &str) -> Option<String> {
        let mut b = [0u16; 256];
        let mut n = size_of_val(&b) as u32;
        let (k, v) = (wide(key), wide(name));
        // SAFETY: the buffer and its size in bytes belong together, and the names end with zero.
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut n)
        };
        let t = String::from_utf16_lossy(&b[..(n as usize / 2).min(b.len())]);
        (r == ERROR_SUCCESS).then(|| t.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
    }
    pub fn thread_time() -> f64 {
        // SAFETY: plain values that the call fills in.
        unsafe {
            let (mut a, mut b, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut k, &mut u);
            secs(k) + secs(u)
        }
    }
    pub fn cpu_name() -> String {
        registry("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").unwrap_or_else(|| "Unknown".into())
    }
    pub fn os_name() -> String {
        let b = registry("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuild").unwrap_or_default();
        format!("Windows {} (build {b})", if b.parse().unwrap_or(0) >= 22000 { "11" } else { "10" })
    }
    pub fn free_space(p: &Path) -> Option<u64> {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: the path ends with zero, and the other pointers may be empty.
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
    pub fn cpu() -> (f64, f64) {
        // SAFETY: plain values that the call fills in.
        unsafe {
            let (mut i, mut k, mut u): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            GetSystemTimes(&mut i, &mut k, &mut u);
            let total = secs(k) + secs(u);
            (total - secs(i), total)
        }
    }
    pub fn memory() -> (f64, f64) {
        // SAFETY: the struct says how big it is.
        unsafe {
            let mut s: MEMORYSTATUSEX = std::mem::zeroed();
            s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            GlobalMemoryStatusEx(&mut s);
            ((s.ullTotalPhys - s.ullAvailPhys) as f64, s.ullTotalPhys as f64)
        }
    }
    pub fn family() -> Vec<Process> {
        // SAFETY: every handle is checked and closed, and the structs say how big they are.
        unsafe {
            let me = GetCurrentProcessId();
            let mut ids = vec![me];
            let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if h != INVALID_HANDLE_VALUE {
                let mut e: PROCESSENTRY32W = std::mem::zeroed();
                e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
                let mut ok = Process32FirstW(h, &mut e);
                while ok != 0 {
                    if e.th32ParentProcessID == me {
                        ids.push(e.th32ProcessID);
                    }
                    ok = Process32NextW(h, &mut e);
                }
                CloseHandle(h);
            }
            ids.into_iter()
                .filter_map(|id| {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
                    if h.is_null() {
                        return None;
                    }
                    let (mut a, mut b, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
                    GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u);
                    let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                    K32GetProcessMemoryInfo(h, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
                    CloseHandle(h);
                    Some(Process { id, time: secs(k) + secs(u), memory: m.WorkingSetSize as f64 })
                })
                .collect()
        }
    }
    /// Windows' own counters for the graphics chip and the disk. The English names work in every language.
    pub struct Counters {
        query: PDH_HQUERY,
        gpu: PDH_HCOUNTER,
        idle: PDH_HCOUNTER,
        rate: PDH_HCOUNTER,
    }
    impl Counters {
        pub fn new() -> Option<Self> {
            // SAFETY: the handles are used by this thread only, and closed when the struct goes.
            unsafe {
                let mut query = std::mem::zeroed();
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                let add = |n: &str| {
                    let mut c = std::mem::zeroed();
                    PdhAddEnglishCounterW(query, wide(n).as_ptr(), 0, &mut c);
                    c
                };
                let c = Counters {
                    query,
                    gpu: add("\\GPU Engine(*)\\Utilization Percentage"),
                    idle: add("\\PhysicalDisk(_Total)\\% Idle Time"),
                    rate: add("\\PhysicalDisk(_Total)\\Disk Bytes/sec"),
                };
                PdhCollectQueryData(query);
                Some(c)
            }
        }
        fn one(&self, c: PDH_HCOUNTER) -> Option<f64> {
            // SAFETY: a counter that could not be added is empty, and gives an error.
            unsafe {
                let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
                let r = PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v);
                (r == 0 && v.CStatus <= 1).then(|| v.Anonymous.doubleValue)
            }
        }
        fn all(&self, c: PDH_HCOUNTER) -> Vec<(String, f64)> {
            // SAFETY: the first call tells how many bytes are needed. The names lie in the same buffer, which is aligned for the items.
            unsafe {
                let (mut size, mut n) = (0, 0);
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, std::ptr::null_mut()) != PDH_MORE_DATA {
                    return vec![];
                }
                let mut b = vec![0u64; size as usize / 8 + 1];
                let p = b.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, p) != 0 {
                    return vec![];
                }
                std::slice::from_raw_parts(p, n as usize)
                    .iter()
                    .filter(|i| i.FmtValue.CStatus <= 1)
                    .map(|i| {
                        let len = (0..).take_while(|k| *i.szName.add(*k) != 0).count();
                        (String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len)), i.FmtValue.Anonymous.doubleValue)
                    })
                    .collect()
            }
        }
        pub fn read(&mut self, pids: &[u32], s: &mut Sample) {
            // SAFETY: the query is open for as long as the struct lives.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return;
            }
            engines(&self.all(self.gpu), pids, s);
            s.disk = self.one(self.idle).map(|v| (100.0 - v).clamp(0.0, 100.0));
            s.disk_rate = self.one(self.rate).unwrap_or(0.0);
        }
    }
    impl Drop for Counters {
        fn drop(&mut self) {
            // SAFETY: closed once.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}
/// For development. The app itself is for Windows.
#[cfg(not(windows))]
mod system {
    use super::{Process, Sample, engines};
    use std::path::Path;
    fn text(f: &str) -> String {
        std::fs::read_to_string(f).unwrap_or_default()
    }
    fn after(f: &str, k: &str) -> Option<String> {
        text(f).lines().find(|l| l.starts_with(k)).and_then(|l| Some(l.split_once([':', '='])?.1.trim().trim_matches('"').to_string()))
    }
    /// The kernel counts in hundredths of a second.
    pub fn thread_time() -> f64 {
        let t = text("/proc/thread-self/stat");
        let v: Vec<f64> = t.rsplit(')').next().unwrap_or("").split_whitespace().skip(11).take(2).filter_map(|x| x.parse().ok()).collect();
        v.iter().sum::<f64>() / 100.0
    }
    pub fn cpu_name() -> String {
        after("/proc/cpuinfo", "model name").unwrap_or_default()
    }
    pub fn os_name() -> String {
        after("/etc/os-release", "PRETTY_NAME").unwrap_or_default()
    }
    pub fn free_space(p: &Path) -> Option<u64> {
        let o = std::process::Command::new("df").args(["-B1", "--output=avail"]).arg(p).output().ok()?;
        String::from_utf8_lossy(&o.stdout).lines().nth(1)?.trim().parse().ok()
    }
    pub fn cpu() -> (f64, f64) {
        let l: Vec<f64> =
            text("/proc/stat").lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|v| v.parse().ok()).collect();
        let total: f64 = l.iter().sum::<f64>() / 100.0;
        (total - (l.get(3).unwrap_or(&0.0) + l.get(4).unwrap_or(&0.0)) / 100.0, total)
    }
    pub fn memory() -> (f64, f64) {
        let kb = |k| after("/proc/meminfo", k).and_then(|v| v.split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0) * 1024.0;
        (kb("MemTotal") - kb("MemAvailable"), kb("MemTotal"))
    }
    pub fn family() -> Vec<Process> {
        let me = std::process::id();
        let l = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
        l.filter_map(|id| {
            let t = text(&format!("/proc/{id}/stat"));
            let v: Vec<&str> = t.rsplit_once(')')?.1.split_whitespace().collect();
            let n = |i: usize| v.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            (id == me || n(1) == me as f64).then(|| Process { id, time: (n(11) + n(12)) / 100.0, memory: n(21) * 4096.0 })
        })
        .collect()
    }
    pub struct Counters;
    impl Counters {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn read(&mut self, pids: &[u32], s: &mut Sample) {
            engines(&[], pids, s);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graphics_engines_add_up_per_kind() {
        let l = [
            ("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 30.0),
            ("pid_20_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 25.0),
            ("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_VideoDecode", 12.0),
            ("nonsense", 99.0),
        ];
        let mut s = Sample::default();
        engines(&l.map(|(n, v)| (n.to_string(), v)), &[10], &mut s);
        assert_eq!((s.gpu, s.gpu_app, s.dec, s.enc), (Some(55.0), Some(30.0), Some(12.0), Some(0.0)));
    }
    #[test]
    fn the_computer_answers() {
        let mut m = Machine::new(std::env::temp_dir());
        std::thread::sleep(Duration::from_millis(50));
        let s = m.sample();
        assert!(s.mem > 0.0 && s.mem < s.mem_total && s.mem_app > 0.0 && s.free.is_some(), "{s:?}");
    }
}
