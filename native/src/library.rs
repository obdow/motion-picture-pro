//! Files in the project: importing, waveforms, proxies and small pictures.
use crate::app::App;
use crate::media::{self, AudioReader, RATE, RGBA, VideoReader, convert};
use crate::model::*;
use crate::prefs::cache_key;
use crate::work::Ask as _;
use crate::work::{Lane, Res, Task};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

/// What is known about a file on this PC. Not part of the project.
#[derive(Clone, Default)]
pub struct Status {
    pub offline: bool,
    pub peaks: Option<Arc<Peaks>>,
    pub proxy: Option<String>,
    /// Sound with only the voice in it.
    pub clean: Option<String>,
}
pub const MEDIA: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mts", "m2ts", "ts", "mxf", "wmv", "flv", "mpg", "mpeg", "3gp", "ogv", "mp3", "wav", "aac",
    "m4a", "flac", "ogg", "opus", "wma", "aiff", "aif", "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "heic", "avif", "psd",
    "exr", "dpx", "tga", "svg", "mgpro",
];
const NOT_MEDIA: &[&str] = &["srt", "vtt", "cube", "rwproj", "txt", "json", "xml", "fcpxml", "db", "ini", "ds_store"];
pub fn ext(p: &str) -> String {
    Path::new(p).extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase())
}
pub fn short(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}
/// Every file in the folders that were given.
pub fn expand(l: Vec<String>) -> Vec<String> {
    fn walk(p: &Path, deep: u32, out: &mut Vec<String>) {
        if !p.is_dir() {
            out.push(p.to_string_lossy().into_owned());
            return;
        }
        let Ok(l) = std::fs::read_dir(p) else { return };
        let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
        l.sort();
        for q in l {
            let hidden = q.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if !hidden && (!q.is_dir() || deep > 0) && (q.is_dir() || MEDIA.contains(&ext(&q.to_string_lossy()).as_str())) {
                walk(&q, deep.saturating_sub(1), out);
            }
        }
    }
    let mut out = vec![];
    l.iter().for_each(|p| walk(Path::new(p), 8, &mut out));
    out
}
/// Hard to play as it is, so a smaller copy is made. The graphics chip helps with big files, but not on every PC.
fn wants_proxy(m: &Media) -> bool {
    let hard = ["prores", "dnxhd", "ffv1", "rawvideo", "v210", "mjpeg", "cfhd", "qtrle", "huffyuv", "utvideo", "jpeg2000", "mpeg2video"];
    let hdr = matches!(m.color.trc.as_str(), "arib-std-b67" | "smpte2084");
    let deep = m.codec == "h264" && m.bit_depth > 8.0;
    (hard.contains(&m.codec.as_str()) && m.height > 720.0) || m.height > 1440.0 || hdr || deep
}

impl App {
    /// Finds out how loud the whole timeline is, without playing it.
    pub fn measure_sound(&mut self) {
        if self.exports.busy() {
            // Both would use the same copies of sound plug-ins.
            return self.say("Wait until the export is finished, then check again");
        }
        let (p, s) = (self.doc.p.clone(), self.seq().clone());
        if s.duration() == 0 {
            return self.say("The timeline is empty");
        }
        let ctx = crate::mixer::Ctx::new(p, true);
        *ctx.clean.write().unwrap() = self.program.mix.clean.read().unwrap().clone();
        let t = crate::work::Task::new("loudness", "Checking the sound", None);
        self.work.task(
            t,
            crate::work::Lane::Fast,
            {
                let s = s.clone();
                move |t| crate::levels::measure(&ctx, &s, t)
            },
            move |a, m| a.ui.measured = Some((s, m)),
        );
    }
    pub fn import(&mut self, files: Vec<String>, then: impl FnOnce(&mut App, Vec<Id>) + Send + 'static) {
        let mut have: HashMap<String, Vec<Id>> = HashMap::new();
        for m in self.doc.p.media.values().filter(|m| !m.path.is_empty() && m.owner.is_none()) {
            have.entry(m.path.clone()).or_default().push(m.id.clone());
        }
        // Inside of itself, a composition would never end.
        let own = self.doc.path.clone();
        let bin = self.ui.bin.clone();
        self.busy += 1;
        self.work.aside(
            move || {
                let l: Vec<String> = expand(files).into_iter().filter(|f| !NOT_MEDIA.contains(&ext(f).as_str())).collect();
                // Several at once: a slow drive answers better that way, and a folder of photos goes quickly.
                let next = std::sync::atomic::AtomicUsize::new(0);
                let out = Mutex::new(vec![]);
                let part = std::sync::atomic::AtomicBool::new(false);
                std::thread::scope(|s| {
                    for _ in 0..4.min(l.len()) {
                        s.spawn(|| {
                            loop {
                                let i = next.fetch_add(1, Relaxed);
                                let Some(f) = l.get(i) else { break };
                                let r = match have.get(f) {
                                    Some(id) => Ok(Err(id.clone())),
                                    None if own.as_ref() == Some(f) => {
                                        Err((short(f).to_string(), "A file cannot be used inside of itself".into()))
                                    }
                                    None if crate::link::is_graphic(f) => match crate::link::open(f, &bin) {
                                        Ok((l, less)) => {
                                            part.fetch_or(less, Relaxed);
                                            Ok(Ok(l.into_iter().map(|(m, g)| (m, Some(g))).collect()))
                                        }
                                        Err(e) => Err((short(f).to_string(), e)),
                                    },
                                    None => media::probe(f)
                                        .map(|m| Ok(vec![(Media { bin: bin.clone(), ..m }, None)]))
                                        .map_err(|e| (short(f).to_string(), e)),
                                };
                                out.lock().unwrap().push((i, r));
                            }
                        });
                    }
                });
                let mut l = out.into_inner().unwrap();
                l.sort_by_key(|x| x.0);
                (l, part.into_inner())
            },
            move |a, (l, part)| {
                if part {
                    a.say("Some of the drawing was left out: only shapes, text and simple gradients can be taken over");
                }
                a.busy -= 1;
                let (mut ids, mut added, mut bad, mut grafts) = (vec![], vec![], vec![], vec![]);
                for (_, r) in l {
                    match r {
                        Ok(Ok(l)) => {
                            for (m, g) in l {
                                ids.push(m.id.clone());
                                grafts.extend(g.map(|g| (m.id.clone(), g)));
                                added.push(Arc::new(m));
                            }
                        }
                        Ok(Err(l)) => ids.extend(l),
                        Err(e) => bad.push(e),
                    }
                }
                if !added.is_empty() {
                    let label =
                        if added.len() == 1 { format!("Import {}", added[0].name) } else { format!("Import {} files", added.len()) };
                    let new: Vec<Id> = grafts.iter().map(|g| g.0.clone()).collect();
                    a.doc.edit(&label, false, |p| {
                        added.iter().for_each(|m| _ = p.media.insert(m.id.clone(), m.clone()));
                        grafts.into_iter().for_each(|(id, g)| p.take_graphic(&id, g));
                    });
                    new.iter().for_each(|i| a.ready_graphic(i));
                    a.ui.sel_media = if added.len() == 1 { [added[0].id.clone()].into() } else { HashSet::new() };
                    added.iter().for_each(|m| a.prepare(m));
                }
                match &bad[..] {
                    [] => {}
                    [(n, e)] => a.error(format!("Could not import {n}: {e}")),
                    [(n, e), ..] => a.error(format!("{} files could not be imported. First: {n}: {e}", bad.len())),
                }
                then(a, ids);
            },
        );
    }
    pub fn import_dialog(&mut self, folder: bool) {
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new().set_title(if folder { "Import folder" } else { "Import media" });
                let l = if folder {
                    d.ask_folder().map(|f| vec![f])
                } else {
                    d.add_filter("Media", MEDIA).add_filter("All files", &["*"]).ask_files()
                };
                l.unwrap_or_default().iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>()
            },
            |a, l| {
                if !l.is_empty() {
                    a.import(l, |_, _| ());
                }
            },
        );
    }
    /// Waveform and, for files that are hard to play, a proxy.
    pub fn prepare(&mut self, m: &Arc<Media>) {
        if m.path.is_empty() || m.kind == MediaKind::Image || m.sequence_id.is_some() {
            return;
        }
        if m.has_audio {
            let t = Task::new("audio", &format!("Preparing sound for {}", m.name), Some(m.id.clone()));
            let (f, s) = (m.clone(), m.audio_stream as usize);
            let to = self.prefs.cache().join(format!("{}_a{s}.pk2", cache_key(&m.path, "")));
            let id = m.id.clone();
            self.work.task(
                t,
                Lane::Fast,
                move |t| Peaks::of(&f, s, &to, t),
                move |a, p| a.status.entry(id).or_default().peaks = Some(Arc::new(p)),
            );
        }
        if m.kind == MediaKind::Video && wants_proxy(m) && !m.has_alpha && self.prefs.use_proxies && m.duration > 1.0 {
            self.make_proxy(m, true);
        }
    }
    pub fn make_proxy(&mut self, m: &Arc<Media>, silent: bool) {
        let t = Task::new("proxy", &format!("Making a proxy for {}", m.name), Some(m.id.clone()));
        let (to, m) = (self.prefs.cache().join(format!("{}_px.mp4", cache_key(&m.path, ""))), m.clone());
        let id = m.id.clone();
        self.work.task_or(
            t,
            Lane::Heavy,
            move |t| {
                if !to.exists() {
                    proxy(&m, &to, t)?;
                }
                Ok(to.to_string_lossy().into_owned())
            },
            move |a, t, r| match r {
                Ok(f) => {
                    a.status.entry(id).or_default().proxy = Some(f);
                    a.update_proxies();
                }
                Err(e) if !silent => a.failed(&t.label, &e),
                Err(_) => {}
            },
        );
    }
    pub fn update_proxies(&mut self) {
        let l = if self.prefs.use_proxies {
            self.status.iter().filter_map(|(id, s)| Some((id.clone(), s.proxy.clone()?))).collect()
        } else {
            HashMap::new()
        };
        self.proxies = Arc::new(l);
        *self.program.mix.clean.write().unwrap() = self.status.iter().filter_map(|(id, s)| Some((id.clone(), s.clean.clone()?))).collect();
    }
    pub fn offline(&self, id: &str) -> bool {
        self.status.get(id).is_some_and(|s| s.offline)
    }
    /// After opening a project: find what is missing, and prepare the rest.
    pub fn check_media(&mut self) {
        let l: Vec<Arc<Media>> = self.doc.p.media.values().filter(|m| !m.path.is_empty()).cloned().collect();
        self.work.aside(
            move || {
                let there = |p: &String| Path::new(p).exists();
                l.into_iter()
                    .map(|m| (there(&m.path), m.mattes.iter().flatten().filter(|x| !there(&x.path)).count(), m))
                    .collect::<Vec<_>>()
            },
            |a, l| {
                let (mut missing, mut lost) = (false, 0);
                for (ok, gone, m) in &l {
                    // A graphic plays without its file, because all of it is in the project too.
                    let ok = &(*ok || m.comp.is_some() && m.owner.is_none());
                    a.status.entry(m.id.clone()).or_default().offline = !ok;
                    missing |= !ok;
                    if *ok {
                        a.prepare(m);
                    }
                    if *gone > 0 {
                        lost += 1;
                        a.doc.fact(&m.id, |m| m.mattes.iter_mut().for_each(|l| l.retain(|x| Path::new(&x.path).exists())));
                    }
                }
                if missing {
                    a.open_relink();
                }
                if lost > 0 {
                    let s = if lost > 1 { "s" } else { "" };
                    a.error(format!("Background removal for {lost} clip{s} must be made again, because the cache was cleared"));
                }
                a.check_sides();
            },
        );
    }
    /// Selections and erased areas whose files are gone keep their clicks, so they can be made again.
    fn check_sides(&mut self) {
        let gone = |p: &str| !p.is_empty() && !Path::new(p).exists();
        let bad = |c: &Clip| {
            c.masks.iter().any(|m| m.sel.as_ref().and_then(|s| s.path.as_ref()).is_some_and(|p| gone(p)))
                || c.erase.as_ref().is_some_and(|e| gone(&e.path) || gone(&e.hole))
        };
        if !self.doc.p.sequences.values().any(|s| s.clips().any(|c| bad(c))) {
            return;
        }
        self.doc.edit("Missing selections", false, |p| {
            for s in p.sequences.values_mut().filter(|s| s.clips().any(|c| bad(c))) {
                for t in &mut Arc::make_mut(s).tracks {
                    for c in Arc::make_mut(t).clips.iter_mut().filter(|c| bad(c)) {
                        let c = Arc::make_mut(c);
                        for m in &mut c.masks {
                            if let Some(s) = &mut m.sel
                                && s.path.as_ref().is_some_and(|p| gone(p))
                            {
                                s.path = None;
                            }
                        }
                        if c.erase.as_ref().is_some_and(|e| gone(&e.path) || gone(&e.hole)) {
                            c.erase = None;
                        }
                    }
                }
            }
        });
        self.error("Some selections must be made again, because the cache was cleared");
    }
    pub fn relink(&mut self, id: Id, path: String) {
        if crate::link::is_graphic(&path) {
            return self.relink_graphic(id, path);
        }
        self.work.aside(
            move || media::probe(&path),
            move |a, r| match r {
                Err(e) => a.error(format!("That file could not be used: {e}")),
                Ok(new) => {
                    let Some(old) = a.doc.p.media.get(&id).cloned() else { return };
                    let m = Media {
                        id: id.clone(),
                        name: old.name.clone(),
                        bin: old.bin.clone(),
                        input_transform: old.input_transform,
                        ..Media {
                            input_lut: old.input_lut.clone(),
                            mark_in: old.mark_in,
                            mark_out: old.mark_out,
                            transcript: old.transcript.clone(),
                            beats: old.beats.clone(),
                            speakers: old.speakers.clone(),
                            audio_stream: old.audio_stream,
                            ..new
                        }
                    };
                    let m = Arc::new(m);
                    a.doc.edit(&format!("Relink {}", old.name), false, |p| _ = p.media.insert(id.clone(), m.clone()));
                    a.status.insert(id.clone(), Status::default());
                    a.thumbs.forget(&id);
                    a.update_proxies();
                    a.prepare(&m);
                }
            },
        );
    }
}
/// A small copy where every moment is quick to reach. Colors stay as recorded, so grading matches the original.
fn proxy(m: &Media, to: &Path, t: &Task) -> Res<()> {
    let part = format!("{}.part", to.display());
    let run = |codec: &[&str], hw: bool| {
        let mut a: Vec<&str> = vec![];
        if hw {
            a.extend(["-hwaccel", "auto"]);
        }
        a.extend(["-i", &m.path, "-map", "0:v:0", "-an", "-vf"]);
        a.push("scale=-2:'min(720,ih)':flags=bilinear:out_color_matrix=bt709:out_range=tv,format=yuv420p");
        a.extend(codec);
        a.extend([
            "-g",
            "12",
            "-bf",
            "0",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
        ]);
        a.extend(["-video_track_timescale", "90000", "-movflags", "+faststart", "-f", "mp4", &part]);
        t.ffmpeg(&a, m.duration, (0.0, 1.0), |_| ())
    };
    let hw = crate::export::working_encoders().iter().find(|e| e.starts_with("h264")).cloned();
    let mut r = Err(String::new());
    if let Some(e) = hw {
        r = run(&["-c:v", &e, "-b:v", "12M"], true);
    }
    if r.is_err() {
        t.check()?;
        r = run(&["-c:v", "libx264", "-preset", "ultrafast", "-crf", "20", "-tune", "fastdecode"], cfg!(windows));
    }
    if r.is_err() {
        _ = std::fs::remove_file(&part);
    }
    r?;
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// A project that was moved together with its files still finds them: next to it, or in the folder they were in.
pub fn find_beside(mut p: Project, file: &str) -> Project {
    let Some(dir) = Path::new(file).parent() else { return p };
    for m in p.media.values_mut().filter(|m| !m.path.is_empty() && !Path::new(&m.path).exists()) {
        let mut parts = m.path.rsplit(['/', '\\']);
        let name = parts.next().unwrap_or_default();
        let folder = parts.next().unwrap_or_default();
        let to = [dir.join(folder).join(name), dir.join(name)].into_iter().find(|f| f.is_file());
        if let Some(f) = to {
            Arc::make_mut(m).path = f.to_string_lossy().into_owned();
        }
    }
    p
}

// ---- waveforms ---------------------------------------------------------------------
/// The lowest and highest sample of every 256, and the loudness of every hundredth of a second.
pub struct Peaks {
    pub low: Vec<i8>,
    pub high: Vec<i8>,
    /// In dB.
    pub env: Vec<f32>,
}
impl Peaks {
    pub const PER_SECOND: f64 = RATE as f64 / 256.0;
    fn of(m: &Media, stream: usize, file: &Path, t: &Task) -> Res<Self> {
        if let Some(p) = std::fs::read(file).ok().and_then(|b| Self::read(&b)) {
            return Ok(p);
        }
        let mut r = AudioReader::open_stream(&m.path, stream)?;
        let total = (m.duration * RATE as f64).ceil() as i64;
        const N: usize = 480 * 256 / 32; // 3840: a multiple of 256 and of 480
        let mut b = vec![0f32; N * 2];
        let (mut p, mut at) = (Peaks { low: vec![], high: vec![], env: vec![] }, 0);
        while at < total {
            if at % (N as i64 * 32) == 0 {
                t.check()?;
                t.set(at as f64 / total as f64);
            }
            r.read(at, &mut b);
            for c in b.chunks(512) {
                let (lo, hi) = c.chunks(2).fold((0f32, 0f32), |(a, z), v| {
                    let v = (v[0] + v[1]) * 0.5;
                    (a.min(v), z.max(v))
                });
                p.low.push((lo * 128.0).max(-128.0) as i8);
                p.high.push((hi * 127.0).min(127.0) as i8);
            }
            for c in b.chunks(960) {
                let s: f32 = c.iter().map(|v| v * v).sum();
                p.env.push(10.0 * (s / c.len() as f32 + 1e-9).log10());
            }
            at += N as i64;
        }
        let mut out = Vec::with_capacity(p.low.len() * 2 + p.env.len() + 8);
        out.extend((p.low.len() as u64).to_le_bytes());
        out.extend(p.low.iter().chain(&p.high).map(|v| *v as u8));
        out.extend(p.env.iter().map(|v| (-v * 2.0).clamp(0.0, 255.0) as u8));
        _ = crate::prefs::write_safely(file, &out);
        Ok(p)
    }
    fn read(b: &[u8]) -> Option<Self> {
        let n = u64::from_le_bytes(b.get(..8)?.try_into().ok()?) as usize;
        let b = &b[8..];
        let part = |a: usize| Some(b.get(a..a + n)?.iter().map(|v| *v as i8).collect::<Vec<_>>());
        Some(Peaks { low: part(0)?, high: part(n)?, env: b[2 * n..].iter().map(|v| -(*v as f32) / 2.0).collect() })
    }
}

// ---- small pictures ----------------------------------------------------------------
type Key = (Id, i64, u64);
struct Ask {
    key: Key,
    media: Arc<Media>,
    path: String,
    t: f64,
}
struct Line {
    asks: Mutex<Vec<Ask>>,
    wake: Condvar,
    quit: AtomicBool,
}
/// Pictures along the clips. Made in the background, newest wish first.
pub struct Thumbs {
    line: Arc<Line>,
    done: crossbeam_channel::Receiver<(Key, Option<ColorImage>)>,
    got: HashMap<Key, Option<TextureHandle>>,
    used: HashMap<Key, u64>,
    turn: u64,
}
pub const THUMB: u32 = 96;
impl Drop for Thumbs {
    fn drop(&mut self) {
        self.line.quit.store(true, Relaxed);
        self.line.wake.notify_all();
    }
}
impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let line = Arc::new(Line { asks: Mutex::new(vec![]), wake: Condvar::new(), quit: false.into() });
        let (tx, done) = crossbeam_channel::unbounded();
        for _ in 0..2 {
            let (l, tx, ctx) = (line.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut open: Vec<(String, VideoReader)> = vec![];
                loop {
                    let a = {
                        let mut q = l.asks.lock().unwrap();
                        while q.is_empty() && !l.quit.load(Relaxed) {
                            q = l.wake.wait(q).unwrap();
                        }
                        if l.quit.load(Relaxed) {
                            return;
                        }
                        let n = q.len();
                        if n > 160 {
                            // Scrolled past long ago. They are asked for again when they come back.
                            for old in q.drain(..n - 160) {
                                _ = tx.send((old.key, None));
                            }
                        }
                        q.pop().unwrap()
                    };
                    let r = Self::grab(&mut open, &a);
                    _ = tx.send((a.key, r.ok()));
                    ctx.request_repaint();
                }
            });
        }
        Thumbs { line, done, got: HashMap::new(), used: HashMap::new(), turn: 0 }
    }
    fn grab(open: &mut Vec<(String, VideoReader)>, a: &Ask) -> Res<ColorImage> {
        let i = open.iter().position(|o| o.0 == a.path);
        let mut r = match i {
            Some(i) => open.remove(i),
            None => (a.path.clone(), VideoReader::open(&a.path, false)?),
        };
        let g = r.1.key(a.t);
        let (col, rot) = (r.1.color, r.1.rotation);
        open.push(r);
        if open.len() > 3 {
            open.remove(0);
        }
        let g = g?;
        let (w, h) = (g.width().max(1), g.height().max(1));
        let side = rot % 180 == 90;
        let shape = if side { h as f64 / w as f64 } else { a.media.width.max(1.0) / a.media.height.max(1.0) };
        let (tw, th) = (((THUMB as f64 * shape).round() as u32).clamp(8, 512), THUMB);
        let (cw, ch) = if side { (th, tw) } else { (tw, th) };
        let x = convert(&g, cw, ch, RGBA, Some(&col))?;
        let (p, step) = x.plane(0, ch).ok_or("no picture")?;
        let at = |x: u32, y: u32| {
            let i = (y * step + x * 4) as usize;
            egui::Color32::from_rgba_unmultiplied(p[i], p[i + 1], p[i + 2], p[i + 3])
        };
        let mut px = Vec::with_capacity((tw * th) as usize);
        for y in 0..th {
            for x in 0..tw {
                px.push(match rot {
                    90 => at(y, ch - 1 - x),
                    180 => at(cw - 1 - x, ch - 1 - y),
                    270 => at(cw - 1 - y, x),
                    _ => at(x, y),
                });
            }
        }
        Ok(ColorImage::new([tw as usize, th as usize], px))
    }
    pub fn forget(&mut self, id: &str) {
        self.got.retain(|k, _| *k.0 != *id);
        self.used.retain(|k, _| *k.0 != *id);
    }
    pub fn clear(&mut self) {
        self.got.clear();
        self.used.clear();
    }
    /// Once per screen refresh.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.turn += 1;
        while let Ok((k, i)) = self.done.try_recv() {
            match i {
                Some(i) => {
                    let t = ctx.load_texture("thumb", i, TextureOptions::LINEAR);
                    self.got.insert(k, Some(t));
                }
                // A file that can't be read is not asked for again and again, but a forgotten wish is.
                None => _ = self.got.insert(k, None),
            }
        }
        if self.got.len() > 900 {
            let mut l: Vec<(u64, Key)> = self.got.keys().map(|k| (self.used.get(k).copied().unwrap_or(0), k.clone())).collect();
            l.sort_by_key(|x| x.0);
            for (_, k) in l.into_iter().take(250) {
                self.got.remove(&k);
                self.used.remove(&k);
            }
        }
    }
    /// The picture nearest to a moment. Missing ones arrive later.
    pub fn get(&mut self, m: &Arc<Media>, proxy: Option<&String>, length: f64, t: f64, step: f64) -> Option<(egui::TextureId, egui::Vec2)> {
        if m.sequence_id.is_some() || m.kind == MediaKind::Audio {
            return None;
        }
        let still = m.kind == MediaKind::Image;
        let step = if still { 1e9 } else { 2f64.powf(step.max(0.5).log2().ceil()) };
        let i = (t.min(length) / step).floor().max(0.0) as i64;
        let key = (m.id.clone(), i, step.to_bits());
        self.used.insert(key.clone(), self.turn);
        match self.got.get(&key) {
            Some(Some(x)) => return Some((x.id(), x.resolution_vec2())),
            Some(None) => {}
            None => {
                self.got.insert(key.clone(), None);
                let t = if still { 0.0 } else { (i as f64 * step + 0.05).min(length - 0.05).max(0.0) };
                let ask = Ask { key: key.clone(), media: m.clone(), path: proxy.unwrap_or(&m.path).clone(), t };
                self.line.asks.lock().unwrap().push(ask);
                self.line.wake.notify_one();
            }
        }
        (1..40).flat_map(|d| [i - d, i + d]).find_map(|j| {
            let x = self.got.get(&(key.0.clone(), j, key.2))?.as_ref()?;
            Some((x.id(), x.resolution_vec2()))
        })
    }
}
