//! Slow parts of the timeline are drawn once into small files, so that they play smoothly.
use crate::app::App;
use crate::export::{self, Order};
use crate::looks;
use crate::model::*;
use crate::settings::{Effort, Encoder, Settings};
use crate::work::{CANCELED, Lane, Task};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    /// The marked range if there is one, otherwise the slow parts.
    Usual,
    Heavy,
    All,
}
#[derive(Clone)]
pub struct Chunk {
    pub a: i64,
    pub b: i64,
    pub key: String,
    pub heavy: bool,
    pub empty: bool,
}
#[derive(Default)]
pub struct Previews {
    pub have: HashSet<String>,
    pub list: Vec<Chunk>,
    pub seq: Option<Id>,
    pub busy: bool,
    /// The project that `list` was made for.
    seen: Option<Arc<Project>>,
    changed: Option<Instant>,
    /// What the player gets.
    pub files: Arc<Vec<(i64, i64, String)>>,
    pub quiet_since: Option<Instant>,
}
/// Two different sums over the same text, so that accidental matches are practically impossible.
#[derive(Clone)]
struct Sum(u64, u64);
impl Sum {
    fn new() -> Self {
        Sum(0xcbf2_9ce4_8422_2325, 0x9e37_79b9_7f4a_7c15)
    }
    fn add(&mut self, s: &str) {
        for b in s.bytes() {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100_0000_01b3);
            self.1 = (self.1.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn name(&self) -> String {
        format!("{:016x}{:016x}", self.0, self.1)
    }
}
fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
fn media_key(p: &Project, m: &Media, s: &mut Sum, depth: u32) {
    match m.sequence_id.as_ref().and_then(|q| p.sequences.get(q)) {
        Some(q) if depth < 8 => {
            s.add(&format!("{}x{}@{}/{}", q.width, q.height, q.fps.num, q.fps.den));
            for t in q.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.muted) {
                for c in &t.clips {
                    s.add(&json(&**c));
                    if let Some(m) = p.media_of(c) {
                        media_key(p, m, s, depth + 1);
                    }
                }
                s.add(&json(&t.transitions));
                s.add(&json(&t.caption));
            }
        }
        _ => s.add(&format!("{}|{}|{}|{:?}|{}", m.path, m.mtime, m.input_transform.name(), m.input_lut, json(&m.mattes))),
    }
}
/// A rough guess of how much work a clip is for the graphics chip.
fn weight(a: &App, p: &Project, c: &Clip, depth: u32) -> f64 {
    if !c.enabled {
        return 0.0;
    }
    let mut w = match c.kind {
        ClipKind::Adjustment => 0.6,
        ClipKind::Media => 1.0,
        _ => 0.4,
    };
    if let Some(m) = p.media_of(c) {
        if let Some(q) = m.sequence_id.as_ref().and_then(|q| p.sequences.get(q)) {
            if depth < 5 {
                let tracks = q.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.muted);
                w += tracks.map(|t| t.clips.iter().map(|c| weight(a, p, c, depth + 1)).fold(0.0, f64::max)).sum::<f64>();
            }
        } else if m.kind == MediaKind::Video && !a.proxies.contains_key(&m.id) {
            let raw = ["prores", "dnxhd", "ffv1", "rawvideo", "v210", "mjpeg", "cfhd", "qtrle"].contains(&m.codec.as_str());
            w += if raw {
                3.0
            } else if m.width * m.height > 5e6 {
                1.5
            } else {
                0.0
            };
            w += if m.fps.val() > 50.0 { 0.5 } else { 0.0 };
        }
    }
    w += c
        .effects
        .iter()
        .filter(|e| e.enabled)
        .map(|e| {
            0.35 * looks::effect(&e.kind)
                .map_or(2, |d| d.passes.len() + d.heavy as usize * 4 + d.past.is_some() as usize * 3 + d.plug.is_some() as usize * 7)
                as f64
        })
        .sum::<f64>();
    w += c.grade.as_ref().filter(|g| g.enabled).map_or(0.0, |g| 0.4 * g.order().len() as f64);
    w += if c.masks.iter().any(|m| m.enabled) { 0.5 } else { 0.0 };
    w += c.matte.as_ref().filter(|m| m.on).map_or(0.0, |m| if m.mode == MatteMode::Blur { 2.2 } else { 1.2 });
    w += if c.tf.motion_blur > 0.0 { 0.6 } else { 0.0 };
    w += if c.reverse { 1.5 } else { 0.0 };
    w + if c.speed.num().is_none_or(|s| s > 1.5) { 0.8 } else { 0.0 }
}
/// The timeline in fixed sections, each named by everything that changes its picture.
fn chunks(a: &App, p: &Project, s: &Sequence) -> Vec<Chunk> {
    let n = ((s.fps.val() * 4.0).round() as i64).max(24);
    let end = s.duration();
    let mut memo: HashMap<*const Clip, String> = HashMap::new();
    (0..end)
        .step_by(n as usize)
        .map(|from| {
            let to = (from + n).min(end);
            let mut k = Sum::new();
            k.add(&format!("{}x{}|{}/{}|{}|{}|{}|1", s.width, s.height, s.fps.num, s.fps.den, s.bg, s.hdr, to - from));
            let (mut w, mut any) = (0.0, false);
            for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.muted) {
                let hit = |x: &&Transition| t.trans_range(x).is_some_and(|r| r.0 < to && r.1 > from);
                let xs: Vec<&Transition> = t.transitions.iter().filter(hit).collect();
                let near = |c: &Clip| xs.iter().any(|x| x.left.as_ref() == Some(&c.id) || x.right.as_ref() == Some(&c.id));
                k.add("#");
                let mut most = 0.0f64;
                for c in t.clips.iter().filter(|c| near(c) || c.start < to && c.end() > from) {
                    any = true;
                    k.add(&(c.start - from).to_string());
                    k.add(memo.entry(Arc::as_ptr(c)).or_insert_with(|| {
                        let bare = Clip {
                            start: 0,
                            link_id: None,
                            label: None,
                            name: String::new(),
                            audio: ClipAudio::default(),
                            words: None,
                            ..(**c).clone()
                        };
                        json(&bare)
                    }));
                    // A preview without a missing plug-in is of no use once it is there.
                    for e in c.effects.iter().filter(|e| crate::films::is(e)) {
                        k.add(looks::effect(&e.kind).and_then(|d| d.plug.as_ref()).map_or("-", |p| &p.version));
                    }
                    if let Some(m) = p.media_of(c) {
                        media_key(p, m, &mut k, 0);
                    }
                    most = most.max(weight(a, p, c, 0));
                }
                for x in xs {
                    k.add(&json(x));
                    most = most * 2.0 + 0.5;
                }
                w += most;
            }
            Chunk { a: from, b: to, key: k.name(), heavy: w >= 3.2, empty: !any }
        })
        .collect()
}
impl App {
    fn preview_file(&self, key: &str) -> PathBuf {
        self.prefs.cache().join(format!("pv2_{key}.mp4"))
    }
    pub fn load_previews(&mut self) {
        let l = std::fs::read_dir(self.prefs.cache()).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
        self.previews.have = l.filter_map(|n| Some(n.strip_prefix("pv2_")?.strip_suffix(".mp4")?.to_string())).collect();
        self.previews.seen = None;
    }
    /// Follows changes of the project, a moment later, because comparing everything takes time.
    pub fn watch_previews(&mut self) {
        let old = self.previews.seen.as_ref().is_some_and(|p| Arc::ptr_eq(p, &self.doc.p));
        if self.doc.dragging() || old {
            return;
        }
        if !self.previews.files.is_empty() {
            // Shows the edit itself until it is clear which files still fit.
            self.previews.files = Default::default();
        }
        let since = *self.previews.changed.get_or_insert_with(Instant::now);
        if since.elapsed().as_millis() < 250 {
            return self.ctx.request_repaint_after(std::time::Duration::from_millis(260));
        }
        self.refresh_previews();
    }
    pub fn refresh_previews(&mut self) {
        let p = self.doc.p.clone();
        let l = chunks(self, &p, p.seq());
        self.previews.list = l;
        (self.previews.seq, self.previews.seen, self.previews.changed) = (Some(p.active.clone()), Some(p), None);
        self.list_preview_files();
    }
    fn list_preview_files(&mut self) {
        let have = |c: &&Chunk| self.previews.have.contains(&c.key);
        let l =
            self.previews.list.iter().filter(have).map(|c| (c.a, c.b, self.preview_file(&c.key).to_string_lossy().into_owned())).collect();
        self.previews.files = Arc::new(l);
    }
    pub fn render_previews(&mut self, what: What) {
        self.start_previews(what, false);
    }
    fn start_previews(&mut self, what: What, silent: bool) {
        self.refresh_previews();
        if self.previews.busy {
            if !silent {
                self.say("Previews are already rendering");
            }
            return;
        }
        let s = self.seq().clone();
        let ranged = what == What::Usual && (s.mark_in.is_some() || s.mark_out.is_some());
        let want = |c: &Chunk| {
            !c.empty
                && !self.previews.have.contains(&c.key)
                && if ranged { c.b > s.mark_in.unwrap_or(0) && c.a < s.mark_out.unwrap_or(i64::MAX) } else { what == What::All || c.heavy }
        };
        let mut l: Vec<Chunk> = self.previews.list.iter().filter(|c| want(c)).cloned().collect();
        if l.is_empty() {
            if !silent {
                self.done(if ranged || what == What::All {
                    "These sections are already rendered"
                } else {
                    "Nothing here needs rendering. Use Render whole timeline to do it anyway."
                });
            }
            return;
        }
        let f = self.playhead();
        l.sort_by_key(|c| (c.a - f).abs());
        self.previews.busy = true;
        let plural = if l.len() > 1 { "s" } else { "" };
        let t = Task::new("preview", &format!("Rendering previews ({} section{plural})", l.len()), None);
        let l: Vec<(Chunk, String)> =
            l.into_iter().map(|c| (c.clone(), self.preview_file(&c.key).to_string_lossy().into_owned())).collect();
        let (progs, project, seq, hw) = (self.progs.clone(), self.doc.p.clone(), s.id.clone(), !self.prefs.no_hw);
        let (post, hold) = (self.work.post(), self.hold.clone());
        let set = Settings {
            height: 720.min(s.width.min(s.height)),
            encoder: Encoder::default(),
            effort: Effort::Fast,
            ac: crate::settings::Ac::None,
            captions: false,
            ..Settings::default()
        };
        self.work.task_or(
            t,
            Lane::Heavy,
            move |t| {
                let n = l.len() as f64;
                let mut seen = HashSet::new();
                for (i, (c, file)) in l.iter().enumerate() {
                    if !seen.insert(c.key.clone()) {
                        continue;
                    }
                    let o = Order {
                        project: project.clone(),
                        seq: seq.clone(),
                        from: c.a,
                        to: c.b,
                        s: set.clone(),
                        out: file.clone(),
                        hw,
                        clean: HashMap::new(),
                    };
                    let j = export::start(progs.clone(), o);
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                        j.cancel.store(t.stopped(), Relaxed);
                        j.hold.store(hold.load(Relaxed), Relaxed);
                        t.held.store(hold.load(Relaxed), Relaxed);
                        let part = j.done.load(Relaxed) as f64 / (j.total.load(Relaxed) as f64).max(1.0);
                        t.set((i as f64 + part) / n);
                        if let Some(r) = j.result.lock().unwrap().take() {
                            r?;
                            break;
                        }
                    }
                    let k = c.key.clone();
                    post(Box::new(move |a| {
                        a.previews.have.insert(k);
                        a.list_preview_files();
                    }));
                }
                Ok(())
            },
            move |a, _, r| {
                a.previews.busy = false;
                a.previews.quiet_since = None;
                match r {
                    Ok(()) if !silent => a.done("Previews are ready. Green sections now play from files."),
                    Err(e) if e != CANCELED => a.error(format!("Preview rendering stopped: {e}")),
                    _ => {}
                }
            },
        );
    }
    /// After a few quiet seconds, slow parts are prepared by themselves when that option is on.
    pub fn idle_previews(&mut self) {
        if !self.prefs.auto_previews || self.playing() || self.previews.busy || !self.work.list.is_empty() || self.doc.dragging() {
            self.previews.quiet_since = None;
            return;
        }
        let t = *self.previews.quiet_since.get_or_insert_with(Instant::now);
        let left = 6.0 - t.elapsed().as_secs_f32();
        if left <= 0.0 {
            self.previews.quiet_since = None;
            if self.previews.list.iter().any(|c| c.heavy && !c.empty && !self.previews.have.contains(&c.key)) {
                self.start_previews(What::Heavy, true);
            }
        } else {
            self.ctx.request_repaint_after(std::time::Duration::from_secs_f32(left));
        }
    }
    pub fn clear_previews(&mut self) {
        for k in std::mem::take(&mut self.previews.have) {
            _ = std::fs::remove_file(self.preview_file(&k));
        }
        self.list_preview_files();
        self.done("Rendered previews deleted");
    }
}
