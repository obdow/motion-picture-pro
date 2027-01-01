//! The state of the whole app, and what happens between two screen refreshes.
use crate::cmd::{Attrs, Copied};
use crate::compose::{Opts, Programs};
use crate::doc::Doc;
use crate::feed::FeedOpts;
use crate::library::{Status, Thumbs};
use crate::masks::{MaskTool, MaskView};
use crate::model::*;
use crate::ops::Ids;
use crate::player::{Player, View};
use crate::prefs::{self, Prefs, Saved};
use crate::previews::Previews;
use crate::smart::{Follow, Pace};
use crate::ui::desk::Panel;
use crate::work::Work;
use eframe::egui::{self, ViewportCommand, ViewportId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

macro_rules! plain {
    ($($(#[$d:meta])* $n:ident { $($v:ident),* })*) => { $($(#[$d])* #[derive(Clone, Copy, PartialEq, Debug)] pub enum $n { $($v),* })* };
}
plain! {
    /// The part of the window that the keys work on.
    Focus { Timeline, Source, Bin, Nodes }
    /// The handles in the picture.
    Overlay { Transform, Path, Crop, Mask, None }
    Tab { Video, Text, Effects, Masks, Audio, Speed }
    Tool { Select, Forward, Razor, Ripple, Roll, Slip, Slide, Hand }
    Workspace { Edit, Color, Audio, Captions, Deliver }
    Mood { Info, Good, Bad }
}
/// What is being dragged from a panel.
#[derive(Clone, PartialEq)]
pub enum Dnd {
    Media(Vec<Id>),
    Effect(String),
    /// The second value says that it is for sound.
    Trans(String, bool),
    /// A title, shape or layer, with its settings.
    Made(ClipKind, Option<Box<Clip>>),
    /// Panels of the window, and the window where they were.
    Panels(Vec<crate::ui::desk::Panel>, crate::ui::desk::Key),
}
pub type Go<T = ()> = Box<dyn FnOnce(&mut App, T) + Send>;
pub struct SeqForm {
    pub id: Option<Id>,
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub fps: Fps,
    pub bg: String,
    pub hdr: bool,
    /// Seconds, for compositions.
    pub secs: Option<f64>,
}
pub enum Dialog {
    Welcome,
    News { seen: bool },
    Update(crate::update::Offer),
    Recover(Saved),
    Autosaves(Vec<Saved>),
    Confirm { title: String, body: String, ok: String, then: Go },
    Unsaved(crate::work::Then),
    Match { media: Arc<Media>, then: Go<bool> },
    Rename { title: String, value: String, then: Go<String> },
    Sequence(SeqForm),
    Speed { v: f64, ripple: bool },
    Silence { id: Id, limit: f64, min: f64, pad: f64, auto: bool, found: Result<Vec<(i64, i64)>, String>, stale: bool },
    Stabilize { id: Id, smooth: f64, zoom: bool },
    Attrs(Attrs),
    Template { name: String, kind: crate::share::Part },
    Collect { used: bool },
    Shots { id: Id, sens: f64, min: f64 },
    Reframe { id: Option<Id>, shape: usize, follow: Follow, pace: Pace },
    Faces { id: Id, how: Option<&'static str> },
    Matte { id: Id, best: bool },
    Erase { id: Id, masks: Vec<Id>, best: bool, grow: f64 },
    Switch { listen: usize, min: f64, map: Vec<usize> },
    Beat { every: usize },
    Marker(Marker),
    GoTo(String),
    Relink { busy: bool },
    Interpret { ids: Vec<Id>, transform: InputTransform, lut: Option<Id>, fps: Option<Fps> },
    Details(Id),
    Report { title: String, lines: Vec<String>, skip_title: String, skip: Vec<String>, show: Option<String> },
    Shortcuts { find: String, wait: Option<&'static str> },
    Prefs { cache: Option<u64> },
    History,
    About,
    Record,
    VoiceOver,
    Plugins(crate::ui::plugins::Shop),
}
/// Everything about the window that is not part of the project.
pub struct Ui {
    pub sel: Vec<Id>,
    pub sel_trans: Option<Id>,
    pub sel_media: HashSet<Id>,
    pub sel_mask: Option<Id>,
    /// The effect whose handles are in the picture.
    pub sel_fx: Option<Id>,
    /// An effect that was just added: the panel scrolls to it.
    pub new_fx: Option<Id>,
    pub copied_fx: Vec<Effect>,
    /// The title that is written on the picture right now.
    pub typing: Option<crate::ui::typing::Typing>,
    /// Chosen letters of a title: where the choice began, and where the cursor is.
    pub letters: Option<(Id, usize, usize)>,
    pub cap: crate::ui::captions::State,
    pub mask_tool: MaskTool,
    pub mask_view: MaskView,
    /// Size in percent of the picture, and hardness from 0 to 1.
    pub brush: (f64, f64),
    /// Counts the clicks of magic select.
    pub asking: u64,
    /// The clip whose colors others should get.
    pub match_ref: Option<Id>,
    pub grade: Option<Arc<Grade>>,
    pub nodes: crate::ui::nodes::State,
    pub turned: Option<crate::ui::plugins::Turned>,
    /// The project whose plug-ins are ready.
    pub plugs_of: Option<Arc<Project>>,
    /// The plug-ins of the open sequence with their settings, and where their clips begin.
    pub plugs: Vec<(String, AudioFx, i64)>,
    /// Whether it looks for missing plug-ins, or has already.
    pub looked: Option<bool>,
    pub plugs_at: Option<Instant>,
    pub sel_color: Option<Id>,
    /// The track, or "master", that the sound settings show. Without one they show the selected clip.
    pub strip: Option<Id>,
    /// The clip that was selected when that was last looked at.
    pub heard: Option<Id>,
    /// What is heard while editing.
    pub solo: crate::player::Solo,
    /// The last check of a whole timeline, and which one it was.
    pub measured: Option<(Arc<Sequence>, crate::levels::Measured)>,
    /// Waits for a click into the picture and gives its color away.
    pub picking: Option<Arc<dyn Fn(&mut App, [f64; 2], [u8; 3]) + Send + Sync>>,
    pub focus: Focus,
    pub workspace: Workspace,
    pub tool: Tool,
    /// Pixels per frame.
    pub zoom: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub snap: bool,
    pub link_sel: bool,
    pub looped: bool,
    pub compare: bool,
    pub safe: bool,
    /// The panel that takes a whole window right now.
    pub fill: Option<(crate::ui::desk::Key, crate::ui::desk::Panel)>,
    pub overlay: Overlay,
    pub tab: Tab,
    pub dialog: Option<Dialog>,
    /// The folder that the media panel shows.
    pub bin: String,
    pub find: String,
    pub list: bool,
    /// Width of the timeline without the track names.
    pub lane: f32,
    pub curves: crate::ui::curves::Curves,
    pub draw: crate::ui::draw::State,
    /// Transparent places show a pattern.
    pub grid: bool,
    /// The composition that fits into the timeline already.
    pub fitted: Option<Id>,
    /// How large the picture is in its monitor, and how far it was pushed aside.
    pub look: (f32, egui::Vec2),
    /// What is open in the list of layers.
    pub layers: crate::ui::layers::State,
    /// The timeline scrolls to this clip.
    pub reveal: Option<Id>,
    /// Keyframes that are selected in the timeline or in the graph.
    pub keys: Vec<crate::anim::Dot>,
    /// Tracks that show a row for every setting with keyframes.
    pub lanes: HashSet<Id>,
    /// Ranges that a dialog shows in red on the timeline.
    /// How often to draw again after a dialog closed.
    pub behind: u8,
    pub red: Vec<(i64, i64)>,
    pub dnd: Option<Dnd>,
    /// Displayed size of the monitors, in pixels of the screen.
    pub monitor: [f32; 2],
    pub monitor2: [f32; 2],
    pub last_media: Option<Id>,
}
impl Default for Ui {
    fn default() -> Self {
        Ui {
            sel: vec![],
            sel_trans: None,
            sel_media: HashSet::new(),
            sel_mask: None,
            sel_fx: None,
            new_fx: None,
            copied_fx: vec![],
            typing: None,
            letters: None,
            cap: Default::default(),
            mask_tool: MaskTool::Edit,
            mask_view: MaskView::Off,
            brush: (6.0, 0.7),
            asking: 0,
            match_ref: None,
            grade: None,
            nodes: Default::default(),
            turned: None,
            plugs_of: None,
            plugs: vec![],
            looked: None,
            plugs_at: None,
            sel_color: None,
            strip: None,
            heard: None,
            solo: crate::player::Solo::Stereo,
            measured: None,
            picking: None,
            focus: Focus::Timeline,
            workspace: Workspace::Edit,
            tool: Tool::Select,
            zoom: 6.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            snap: true,
            link_sel: true,
            looped: false,
            compare: false,
            safe: false,
            fill: None,
            reveal: None,
            overlay: Overlay::Transform,
            tab: Tab::Video,
            dialog: None,
            bin: String::new(),
            find: String::new(),
            list: false,
            lane: 800.0,
            curves: Default::default(),
            layers: Default::default(),
            draw: Default::default(),
            grid: false,
            fitted: None,
            look: (1.0, egui::Vec2::ZERO),
            keys: vec![],
            lanes: HashSet::new(),
            behind: 0,
            red: vec![],
            dnd: None,
            monitor: [960.0, 540.0],
            monitor2: [640.0, 360.0],
            last_media: None,
        }
    }
}
impl Ui {
    /// For another project. What the user chose about the window itself stays.
    pub fn reset(&mut self) {
        let o = std::mem::take(self);
        *self = Ui {
            workspace: o.workspace,
            snap: o.snap,
            link_sel: o.link_sel,
            safe: o.safe,
            fill: o.fill,
            list: o.list,
            lane: o.lane,
            brush: o.brush,
            asking: o.asking,
            grade: o.grade,
            monitor: o.monitor,
            monitor2: o.monitor2,
            ..Ui::default()
        };
    }
}
/// The monitor for single files.
pub struct Source {
    pub player: Player,
    pub media: Arc<Media>,
    pub seq: Arc<Sequence>,
}
pub struct App {
    pub doc: Doc,
    pub ui: Ui,
    pub prefs: Prefs,
    pub win: crate::ui::windows::Windows,
    pub work: Work,
    pub status: HashMap<Id, Status>,
    pub thumbs: Thumbs,
    pub proxies: Arc<HashMap<Id, String>>,
    pub previews: Previews,
    pub perf: crate::perf::Perf,
    pub templates: crate::share::Templates,
    pub recorder: crate::record::Recorder,
    pub program: Player,
    pub source: Option<Source>,
    /// All cameras of a multicam clip side by side.
    pub angles: Option<Player>,
    pub ai: Arc<crate::ai::Ai>,
    pub exports: crate::ui::deliver::Exports,
    /// Where files have cuts, as far as somebody asked.
    pub scenes: HashMap<Id, Result<Arc<Vec<(f64, f64)>>, String>>,
    pub copied: Option<Copied>,
    /// Keyframes that were copied. Whatever was copied last is pasted.
    pub copied_keys: Vec<crate::anim::Copied>,
    /// What this program put on the clipboard of the suite.
    pub offered: Option<Id>,
    pub links: crate::link::Watch,
    pub seat: Option<crate::link::Seat>,
    pub ctx: egui::Context,
    pub progs: Arc<Programs>,
    /// How many things are happening that need a moment, such as reading files.
    pub busy: u32,
    pub saving: bool,
    /// Background work waits while something plays.
    pub hold: Arc<AtomicBool>,
    pub toast: Option<(String, Mood, Instant)>,
    /// What the last autosave looked like, and when it was looked at.
    autosaved: Option<Arc<Project>>,
    autosave_at: Instant,
    closing: bool,
    /// The installer that starts when the window has closed.
    install: Option<std::path::PathBuf>,
    pub updates: crate::update::Updates,
    title: String,
    pub probe: Option<Probe>,
    /// The missing sound device was mentioned already.
    told_silent: bool,
    pub started: Instant,
    pub ready: bool,
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

impl App {
    fn new(cc: &eframe::CreationContext, files: Vec<String>, started: Instant, probe: Option<Probe>) -> Self {
        let ctx = cc.egui_ctx.clone();
        crate::ui::kit::style(&ctx);
        let r = cc.wgpu_render_state.as_ref().expect("no graphics");
        let gpu = crate::gpu::Gpu::new(r.device.clone(), r.queue.clone(), r.adapter.get_info());
        let progs = Programs::new(gpu);
        let doc = Doc::new(Project::start("Untitled"));
        let prefs = Prefs::load();
        let news = ctx.clone();
        crate::plugs::on_news(move || news.request_repaint());
        let program = Player::new(progs.clone(), ctx.clone(), doc.p.clone());
        program.set_volume(prefs.volume);
        let mut a = App {
            ui: Ui::default(),
            win: crate::ui::windows::Windows::new(cc),
            work: Work::new(ctx.clone()),
            status: HashMap::new(),
            thumbs: Thumbs::new(&ctx),
            proxies: Default::default(),
            previews: Previews::default(),
            perf: Default::default(),
            templates: Default::default(),
            recorder: Default::default(),
            program,
            source: None,
            angles: None,
            ai: Default::default(),
            exports: Default::default(),
            scenes: HashMap::new(),
            copied: None,
            copied_keys: vec![],
            offered: None,
            links: Default::default(),
            seat: None,
            progs: progs.clone(),
            busy: 0,
            saving: false,
            hold: Default::default(),
            toast: None,
            autosaved: None,
            autosave_at: Instant::now(),
            closing: false,
            install: None,
            updates: Default::default(),
            title: String::new(),
            probe,
            told_silent: false,
            started,
            ready: false,
            doc,
            prefs,
            ctx,
        };
        a.load_previews();
        a.load_templates();
        // The graphics programs are prepared ahead of time, so that the first use of an effect does not stutter.
        std::thread::spawn(move || progs.warm_all());
        a.begin(files);
        a
    }
    /// What is shown first: a file that was opened, a rescue, the news or the start page.
    fn begin(&mut self, files: Vec<String>) {
        let (open, media): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| crate::suite::opens(f));
        let quiet = self.probe.is_some();
        if let Some(f) = open.into_iter().next() {
            self.open_file(f, None);
        } else if !media.is_empty() {
            self.import(media, |a, ids| a.add_clips(ids, 0, None, None, crate::ops::Place::Top));
        } else if let Some(s) = prefs::crashed().filter(|_| !quiet) {
            self.ui.dialog = Some(Dialog::Recover(s));
        } else if self.prefs.seen != VERSION && !quiet && !crate::suite::graphics() {
            self.ui.dialog = Some(Dialog::News { seen: false });
        } else if !quiet {
            self.ui.dialog = Some(Dialog::Welcome);
        }
    }

    // ---- messages ------------------------------------------------------------------
    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((crate::suite::words(&s.into()), Mood::Info, Instant::now()));
    }
    pub fn done(&mut self, s: impl Into<String>) {
        self.toast = Some((crate::suite::words(&s.into()), Mood::Good, Instant::now()));
    }
    pub fn error(&mut self, s: impl Into<String>) {
        self.toast = Some((crate::suite::words(&s.into()), Mood::Bad, Instant::now()));
    }
    /// A task that did not work out. Canceling is not a failure.
    pub fn failed(&mut self, label: &str, e: &str) {
        if e != crate::work::CANCELED {
            self.work.failed.push((label.into(), e.into()));
            self.error(format!("{label} failed: {e}"));
        }
    }
    pub fn confirm(&mut self, title: &str, body: &str, ok: &str, then: impl FnOnce(&mut App) + Send + 'static) {
        self.ui.dialog = Some(Dialog::Confirm {
            title: crate::suite::words(title),
            body: crate::suite::words(body),
            ok: ok.into(),
            then: Box::new(move |a, ()| then(a)),
        });
    }
    pub fn rename(&mut self, title: &str, value: &str, then: impl FnOnce(&mut App, String) + Send + 'static) {
        self.ui.dialog = Some(Dialog::Rename { title: crate::suite::words(title), value: value.into(), then: Box::new(then) });
    }

    // ---- opening things ------------------------------------------------------------
    pub fn open_source(&mut self, id: &Id) {
        let Some(m) = self.doc.p.media.get(id).cloned() else { return };
        self.pause();
        self.ui.focus = Focus::Source;
        self.reveal(Panel::Source, Workspace::Edit);
        if self.source.as_ref().is_some_and(|s| s.media.id == *id) {
            return;
        }
        let p = &self.doc.p;
        let q = m.sequence_id.as_ref().and_then(|q| p.sequences.get(q));
        let (w, h) = match q {
            Some(q) => (q.width, q.height),
            None if m.width > 0.0 => (m.width as u32, m.height as u32),
            None => (1280, 720),
        };
        let fps = q.map_or(if m.kind == MediaKind::Video { m.fps.snap() } else { Fps::default() }, |q| q.fps);
        let mut s = Sequence::new("Source", w, h, fps, 1, 1);
        s.id = format!("src:{}", m.id).into();
        s.master_fx.clear();
        let len = if m.kind == MediaKind::Image { 5.0 } else { p.length(&m) };
        let d = ((len * fps.val()).round() as i64).max(1);
        let clip = || Arc::new(Clip { media_id: Some(m.id.clone()), name: m.name.clone(), ..Clip::new(ClipKind::Media, 0, d) });
        if m.kind != MediaKind::Audio {
            Arc::make_mut(&mut s.tracks[0]).clips.push(clip());
        }
        if m.has_audio {
            Arc::make_mut(&mut s.tracks[1]).clips.push(clip());
        }
        let player = match self.source.take() {
            Some(s) => s.player,
            None => Player::new(self.progs.clone(), self.ctx.clone(), self.doc.p.clone()),
        };
        player.set_volume(self.prefs.volume);
        *player.mix.clean.write().unwrap() = Default::default();
        let mut src = Source { player, media: m, seq: Arc::new(s) };
        src.player.seek(0);
        self.source = Some(src);
    }
    pub fn open_relink(&mut self) {
        self.ui.dialog = Some(Dialog::Relink { busy: false });
    }
    pub fn open_speed(&mut self) {
        if let Some(c) = self.first(None) {
            self.ui.dialog = Some(Dialog::Speed { v: c.speed.num().unwrap_or(1.0) * 100.0, ripple: true });
        }
    }
    pub fn open_attrs(&mut self) {
        if self.has_attrs() && !self.ui.sel.is_empty() {
            let w = Attrs { motion: true, opacity: true, effects: true, grade: true, masks: true, audio: true };
            self.ui.dialog = Some(Dialog::Attrs(w));
        }
    }
    pub fn open_sequence(&mut self, id: Option<Id>) {
        let o = id.as_ref().and_then(|i| self.doc.p.sequences.get(i));
        let graphic = o.map_or(crate::suite::graphics(), |s| s.graphic);
        // A new composition is like the one that is open.
        let like = Some(self.seq()).filter(|_| graphic && o.is_none());
        let (word, n) = (if graphic { "Composition" } else { "Sequence" }, self.doc.p.seq_order.len() + 1);
        let of = o.or(like);
        self.ui.dialog = Some(Dialog::Sequence(SeqForm {
            name: o.map_or_else(|| format!("{word} {n}"), |s| s.name.clone()),
            secs: graphic.then(|| of.map_or(10.0, |s| s.duration() as f64 / s.fps.val())),
            w: of.map_or(1920.0, |s| s.width as f64),
            h: of.map_or(1080.0, |s| s.height as f64),
            fps: of.map_or(Fps::default(), |s| s.fps),
            bg: o.map_or("#000000".into(), |s| s.bg.clone()),
            hdr: o.is_some_and(|s| s.hdr),
            id,
        }));
    }
    pub fn open_silence(&mut self, id: Id) {
        self.ui.dialog = Some(Dialog::Silence { id, limit: -40.0, min: 0.5, pad: 0.12, auto: true, found: Ok(vec![]), stale: true });
    }
    /// The guide is a set of pages next to the app. They open in the browser.
    pub fn open_guide(&mut self, page: &str) {
        if !show_guide(page) {
            self.error("The guide was not found. Installing the app again brings it back.");
        }
    }

    // ---- between two refreshes --------------------------------------------------------
    /// Size at which a monitor is drawn: no more than the screen shows.
    fn size_of(s: &Sequence, quality: f64, shown: [f32; 2]) -> (u32, u32) {
        let (w, h) = (s.width.max(2) as f64, s.height.max(2) as f64);
        let k = quality.min((shown[0] as f64 / w).max(shown[1] as f64 / h)).clamp(16.0 / w.min(h), 1.0);
        (((w * k / 2.0).round() * 2.0).max(16.0) as u32, ((h * k / 2.0).round() * 2.0).max(16.0) as u32)
    }
    fn show_monitors(&mut self) {
        let feed = FeedOpts { hw: !self.prefs.no_hw, proxies: self.proxies.clone() };
        let p = self.doc.p.clone();
        let mut opts = Opts { turn: crate::films::TURN.load(Relaxed), grid: self.ui.grid, ..Default::default() };
        if self.ui.compare {
            opts.no_fx = self.first(Some(TrackKind::Video)).or_else(|| self.video_here()).map(|c| c.id.clone());
        }
        if let (true, Overlay::Mask, MaskView::Tint | MaskView::Bw) = (self.seen(Panel::Inspector), self.ui.overlay, self.ui.mask_view) {
            opts.mask_view = self.first(Some(TrackKind::Video)).map(|c| {
                let one = c.masks.iter().find(|m| Some(&m.id) == self.ui.sel_mask.as_ref()).map(|m| m.id.clone());
                (c.id.clone(), one, self.ui.mask_view == MaskView::Bw)
            });
        }
        let bare = self.ui.compare || self.doc.dragging();
        self.program.set_view(View {
            size: Self::size_of(p.seq(), self.live_quality(), self.ui.monitor),
            seq: p.seq().clone(),
            project: p.clone(),
            opts,
            feed: feed.clone(),
            previews: if bare { Default::default() } else { self.previews.files.clone() },
            sample: self.seen(Panel::Scopes) || self.ui.picking.is_some() || self.probe.is_some(),
        });
        if let Some(s) = &mut self.source {
            if let Some(m) = p.media.get(&s.media.id) {
                s.media = m.clone();
            }
            // The sound follows the sequence that is open in the project it gets.
            let same = s
                .player
                .project()
                .is_some_and(|q| q.sequences.get(&s.seq.id).is_some_and(|x| Arc::ptr_eq(x, &s.seq)) && q.media == p.media);
            let project = if same {
                s.player.project().unwrap()
            } else {
                let mut q = (*p).clone();
                q.sequences.insert(s.seq.id.clone(), s.seq.clone());
                q.active = s.seq.id.clone();
                Arc::new(q)
            };
            s.player.set_view(View {
                size: Self::size_of(&s.seq, 1.0, self.ui.monitor2),
                seq: s.seq.clone(),
                project,
                opts: Opts::default(),
                feed,
                previews: Default::default(),
                sample: false,
            });
        }
    }
    /// The grid with all cameras of the multicam clip under the playhead.
    fn show_angles(&mut self) {
        let seen = self.seen(Panel::Angles);
        let cam = self.multicam().filter(|_| seen);
        let Some(x) = cam else {
            self.angles = self.angles.take().filter(|_| seen);
            return;
        };
        let p = self.doc.p.clone();
        let (s, c, n) = (self.seq().clone(), &x.clip, x.names.len().max(1));
        let g = (n as f64).sqrt().ceil() as usize;
        let rows = n.div_ceil(g);
        let old = self.angles.as_ref().and_then(|a| a.view_seq()).filter(|o| {
            let t = &o.tracks[0].clips[0];
            o.tracks.len() == n
                && (t.start, t.dur, t.src_in) == (c.start, c.dur, c.src_in)
                && t.media_id == c.media_id
                && t.speed == c.speed
                && o.fps == s.fps
        });
        let seq = old.unwrap_or_else(|| {
            let (w, h) = (s.width as f64, s.height as f64);
            let mut q = Sequence::new("Angles", s.width * g as u32, s.height * rows as u32, s.fps, n, 0);
            let (mw, mh) = (x.seq.width as f64, x.seq.height as f64);
            for (i, t) in q.tracks.iter_mut().enumerate() {
                let mut k = Clip {
                    media_id: c.media_id.clone(),
                    src_in: c.src_in,
                    speed: c.speed.clone(),
                    angle: Some(i),
                    fit: Fit::Native,
                    ..Clip::new(ClipKind::Media, c.start, c.dur)
                };
                k.tf.scale = (100.0 * (w / mw).min(h / mh) * 0.98).into();
                k.tf.x = (((i % g) as f64 + 0.5) * w - w * g as f64 / 2.0).into();
                k.tf.y = (((i / g) as f64 + 0.5) * h - h * rows as f64 / 2.0).into();
                Arc::make_mut(t).clips.push(Arc::new(k));
            }
            Arc::new(q)
        });
        let feed = FeedOpts { hw: !self.prefs.no_hw, proxies: self.proxies.clone() };
        let size = Self::size_of(&seq, 1.0, self.ui.monitor2);
        let a = self.angles.get_or_insert_with(|| Player::beside(self.progs.clone(), self.ctx.clone(), p.clone(), &self.program));
        a.set_view(View { size, seq, project: p, opts: Opts::default(), feed, previews: Default::default(), sample: false });
        a.follow(&self.program);
    }
    /// Playback stops at the end, or starts over.
    fn watch_end(&mut self) {
        let looped = self.ui.looped;
        let seq = self.doc.p.seq().clone();
        let source = self.source.as_mut().map(|s| (&mut s.player, s.seq.clone()));
        for (p, s) in [Some((&mut self.program, seq)), source].into_iter().flatten().filter(|x| x.0.playing) {
            let (f, d) = (p.frame(), s.duration());
            let marks = looped && (s.mark_in.is_some() || s.mark_out.is_some());
            let (a, b) = if marks { (s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(d).min(d)) } else { (0, d) };
            if p.rate > 0.0 && f >= b {
                if looped && b > a {
                    p.seek(a);
                } else {
                    p.stop();
                    p.seek((d - 1).max(0));
                }
            } else if p.rate < 0.0 && f <= 0 {
                p.stop();
            }
        }
    }
    fn autosave(&mut self) {
        if self.autosave_at.elapsed().as_secs() < 45 {
            return;
        }
        self.autosave_at = Instant::now();
        let seen = self.autosaved.as_ref().is_some_and(|p| Arc::ptr_eq(p, &self.doc.p));
        if !self.doc.dirty || seen || self.doc.dragging() || self.probe.is_some() {
            return;
        }
        let p = self.doc.p.clone();
        self.autosaved = Some(p.clone());
        self.work.aside(
            move || prefs::autosave(&p.id, &p.name, &p.to_json()),
            |a, r| {
                if let Err(e) = r {
                    a.autosaved = None;
                    a.error(format!("Autosave did not work: {e}"));
                }
            },
        );
    }
    pub fn quit(&mut self) {
        self.quit_for(None);
    }
    /// Closes the app, and starts an installer then.
    pub fn quit_for(&mut self, install: Option<std::path::PathBuf>) {
        if self.recorder.busy() {
            return self.error("Stop the recording first, so that its files are saved");
        }
        if self.exports.busy() {
            let t = "An export is still running. If you close the app now, that file will not be finished.";
            return self.confirm("Stop the export?", t, "Stop and close", |a| {
                a.exports.stop();
                a.quit_for(install);
            });
        }
        self.guard(move |a| {
            (a.closing, a.install) = (true, install);
            a.ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        });
    }
    fn watch_window(&mut self) {
        let t = format!("{}{} - {}", self.doc.p.name, if self.doc.dirty { " (unsaved)" } else { "" }, crate::suite::name());
        if t != self.title {
            self.ctx.send_viewport_cmd(ViewportCommand::Title(t.clone()));
            self.title = t;
        }
        let close = self.ctx.input(|i| i.viewport().close_requested());
        if close && !self.closing {
            if (self.doc.dirty || self.exports.busy() || self.recorder.busy()) && self.probe.is_none() {
                self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.quit();
            } else {
                self.closing = true;
            }
        }
        if close && self.closing {
            if let Some((at, max)) = crate::ui::windows::main_place(self, &self.ctx) {
                (self.prefs.window, self.prefs.maximized) = (Some(at), max);
            }
            if self.probe.is_none() {
                self.prefs.save();
                prefs::autosave_done();
            }
            self.work.list.iter().for_each(|t| t.stop());
            if let Some(f) = self.install.take() {
                crate::update::install(&f);
            }
        }
    }
    /// The part of the timeline that is shown follows the playhead.
    fn follow(&mut self) {
        if self.program.playing && self.ui.dnd.is_none() && !self.doc.dragging() {
            let (x, w) = (self.playhead() as f64 * self.ui.zoom - self.ui.scroll_x, self.ui.lane as f64);
            if x > w - 30.0 || x < 0.0 {
                self.ui.scroll_x = (self.playhead() as f64 * self.ui.zoom - w * 0.1).max(0.0);
            }
        }
    }
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(f) = self.work.rx.try_recv() {
            f(self);
        }
        self.watch_window();
        self.watch_end();
        self.follow();
        self.autosave();
        self.watch_previews();
        self.idle_previews();
        self.hold.store(self.playing(), Relaxed);
        self.ai.hold(self.playing() && self.prefs.perf.hold);
        self.ai.tidy();
        self.watch_exports();
        self.watch_perf();
        self.watch_recorder();
        self.watch_plugins();
        self.watch_updates();
        self.watch_films();
        self.watch_graphics();
        self.thumbs.update(ctx);
        self.show_monitors();
        self.show_angles();
        self.run_probe();
        if self.program.playing && !self.told_silent {
            if let Some(e) = self.program.stats().no_sound {
                self.told_silent = true;
                self.error(format!("{e}. Playing without sound."));
            }
        }
        for e in [self.program.take_error(), self.source.as_ref().and_then(|s| s.player.take_error())].into_iter().flatten() {
            self.error(e);
        }
        let wait =
            [Some(&self.program), self.source.as_ref().map(|s| &s.player)].into_iter().flatten().filter(|p| p.playing).map(|p| p.next_in());
        if let Some(t) = wait.reduce(f64::min) {
            ctx.request_repaint_after_secs(t as f32);
        } else if self.doc.dirty {
            ctx.request_repaint_after_secs(20.0);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let r = frame.wgpu_render_state().unwrap().clone();
        crate::ui::shell::show(self, ui, &r);
        self.ready = true;
    }
}

// ---- helpers for Windows -------------------------------------------------------------
/// Opens a page of the guide in the browser. Says no when it is missing.
pub fn show_guide(page: &str) -> bool {
    let page = if page.is_empty() { "index" } else { page };
    let f = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("guide").join(format!("{page}.html"))));
    let f = f.filter(|f| f.exists());
    if let Some(f) = &f {
        open_path(&f.to_string_lossy());
    }
    f.is_some()
}
/// Windows' own programs take a path with a slash for something else, and open the wrong folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn for_windows(path: &str) -> String {
    path.replace('/', "\\")
}
/// Opens a file or folder with the program that is set for it.
pub fn open_path(path: &str) {
    open(&for_windows(path));
}
/// Opens a page in the browser.
pub fn open_web(address: &str) {
    open(address);
}
fn open(what: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(what));
        // This can take a moment, and the window should not wait for it.
        std::thread::spawn(move || unsafe {
            let none = std::ptr::null();
            let r = ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), none, none, SW_SHOWNORMAL);
            println!("Windows answered {} when it was asked to open a file", r as isize);
        });
    }
    #[cfg(not(windows))]
    {
        _ = std::process::Command::new("xdg-open").arg(what).spawn();
    }
}
pub fn show_in_folder(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", for_windows(path))).spawn();
    }
    #[cfg(not(windows))]
    if let Some(d) = std::path::Path::new(path).parent() {
        _ = std::process::Command::new("xdg-open").arg(d).spawn();
    }
}
/// Where the mouse is while files are dragged over the window. Windows does not say it in the usual way then.
pub fn mouse(ctx: &egui::Context) -> Option<egui::Pos2> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
        let mut p = POINT { x: 0, y: 0 };
        let r = ctx.input(|i| i.viewport().inner_rect)?;
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        let k = ctx.pixels_per_point();
        return Some(egui::pos2(p.x as f32 / k - r.min.x, p.y as f32 / k - r.min.y));
    }
    #[cfg(not(windows))]
    ctx.input(|i| i.pointer.latest_pos())
}
/// The app's own picture, 256 pixels wide.
pub fn logo() -> egui::IconData {
    let mut r = png::Decoder::new(std::io::Cursor::new(if crate::suite::graphics() {
        &include_bytes!("../assets/graphics.png")[..]
    } else {
        &include_bytes!("../assets/icon.png")[..]
    }))
    .read_info()
    .expect("the icon is a picture");
    let mut rgba = vec![0; r.output_buffer_size().expect("the icon is small")];
    let i = r.next_frame(&mut rgba).expect("the icon is a picture");
    egui::IconData { rgba, width: i.width, height: i.height }
}
pub fn ids(l: &[Id]) -> Ids {
    l.iter().cloned().collect()
}

// ---- a check that runs by itself --------------------------------------------------------
/// Plays files in the real window and writes down how it went.
pub struct Probe {
    pub out: String,
    pub since: Option<Instant>,
    pub step: u32,
    pub lines: Vec<String>,
    pub busy: f64,
    pub window: f64,
    pub drawn: u64,
}
impl App {
    fn try_link(&mut self, p: &mut Probe, secs: f64) {
        let f = std::env::temp_dir().join(format!("motion-picture-pro-link-{}.mgpro", std::process::id()));
        let name = f.to_string_lossy().into_owned();
        let write = |red: f64| _ = std::fs::write(&f, crate::link::sample(red).to_json());
        let red = |a: &App| {
            let m = a.doc.p.media.values().find(|m| m.path == name)?;
            let s = a.doc.p.sequences.get(m.sequence_id.as_ref()?)?;
            s.clips().filter_map(|c| c.vector.as_ref()).map(|v| v.parts[0].at("r", 0.0)).find(|r| *r == 200.0 || *r == 100.0)
        };
        let done = match p.step {
            11 => {
                p.busy = 0.0;
                write(200.0);
                self.import(vec![name.clone()], |a, l| a.add_clips(l, 0, None, None, crate::ops::Place::Top));
                true
            }
            12 if red(self) == Some(200.0) && secs > 1.0 => {
                write(100.0);
                true
            }
            13 if p.busy == 0.0 && red(self) == Some(100.0) => {
                p.lines.push(format!("OK: a changed graphic is shown again after {secs:.1} s"));
                self.undo();
                let there = red(self);
                self.redo();
                p.lines.push(format!(
                    "{}: undo and redo keep the newest graphic",
                    if there.is_none_or(|r| r == 100.0) && red(self) == Some(100.0) { "OK" } else { "FAILED" }
                ));
                self.edit_graphic(&name);
                (p.busy, p.since) = (1.0, None);
                return;
            }
            13 if p.busy == 1.0 && crate::link::call(&name) => {
                p.lines.push(format!("OK: Motion Graphics Pro opened it after {secs:.1} s"));
                true
            }
            _ => false,
        };
        if done {
            (p.step, p.since) = (if p.step == 13 { 20 } else { p.step + 1 }, None);
        } else if secs > if p.busy == 1.0 { 60.0 } else { 15.0 } {
            p.lines.push(format!("FAILED: the graphic, at step {}, {:?}", p.step, self.toast.as_ref().map(|t| &t.0)));
            (p.step, p.since) = (20, None);
        }
        if p.step == 20 {
            _ = std::fs::remove_file(&f);
        }
    }
    fn run_probe(&mut self) {
        let Some(mut p) = self.probe.take() else { return };
        self.ctx.request_repaint_after_secs(match p.step {
            5 => 6.0,
            8 => 5.0,
            _ => 0.05,
        });
        let t = *p.since.get_or_insert_with(Instant::now);
        let secs = t.elapsed().as_secs_f64();
        let next = |p: &mut Probe| (p.step, p.since) = (p.step + 1, None);
        match p.step {
            0 if self.ready && self.seq().duration() > 0 && self.program.shown_frame().is_some() => {
                p.lines.push(format!("Start to first picture: {:.2} s", self.started.elapsed().as_secs_f64()));
                p.lines.push(format!("Graphics: {:?}", self.progs.gpu.info.name));
                self.program.reset_stats();
                self.play(1.0);
                next(&mut p);
            }
            0 if self.started.elapsed().as_secs() > 60 => {
                p.lines.push(format!("FAILED: no picture. {:?}", self.toast.as_ref().map(|t| &t.0)));
                p.step = 9;
            }
            1 if secs > 6.0 || !self.program.playing => {
                let (s, f) = (self.program.stats(), self.playhead());
                let want = (6.0 * self.fps()).min(self.seq().duration() as f64);
                let late = self.program.shown_frame().map_or(999, |x| (f - x).abs());
                p.lines.push(format!("Played to frame {f} of about {want:.0}, picture {late} frames behind the sound"));
                p.lines.push(format!(
                    "Pictures shown {}, skipped {}. Decoding {:.1} ms, copying {:.1} ms, drawing {:.1} ms",
                    s.shown, s.skipped, s.decode, s.copy, s.draw
                ));
                let slow = self.progs.gpu.info.device_type == eframe::wgpu::DeviceType::Cpu;
                // Drawn by the processor alone, this can take seconds per picture. The sound has to go on anyway.
                if (f as f64) < want * 0.75 || s.shown < if slow { 1 } else { 5 } {
                    p.lines.push("FAILED: playback".into());
                } else if late > 15 {
                    p.lines.push(if slow { "Slow, because there is no graphics chip" } else { "FAILED: the picture is late" }.into());
                }
                self.pause();
                let f = self.seq().duration() / 2;
                self.seek(f);
                next(&mut p);
            }
            2 if self.program.shown_frame() == Some(self.playhead()) => {
                p.lines.push(format!("Jump to the middle: {:.0} ms", secs * 1000.0));
                let n = self.seq().clips().count();
                self.split(true);
                let m = self.seq().clips().count();
                self.undo();
                let ok = m > n && self.seq().clips().count() == n;
                p.lines.push(format!("{}: split and undo", if ok { "OK" } else { "FAILED" }));
                self.seek(100);
                next(&mut p);
            }
            2 if secs > 20.0 => {
                p.lines.push("FAILED: no picture after a jump".into());
                p.step = 9;
            }
            // The test footage carries its frame numbers, so what is on screen can be read.
            3 if secs > 0.5 => {
                let got = self.program.sample().and_then(|s| crate::bench::number(&s.rgba, s.w as usize, s.h as usize));
                if got == Some(100) || secs > 15.0 {
                    p.lines.push(format!(
                        "{}: the picture on screen is number {got:?} of 100",
                        if got == Some(100) { "OK" } else { "FAILED" }
                    ));
                    next(&mut p);
                }
            }
            // The sound meter falls for a few seconds. After that nothing happens, so the app should have nothing to draw.
            4 if secs > 6.0 => {
                (p.busy, p.window, p.drawn) = (crate::perf::own_time(), crate::perf::thread_time(), self.ctx.cumulative_frame_nr());
                next(&mut p);
            }
            5 if secs > 6.0 => {
                let (busy, drawn) = (crate::perf::own_time() - p.busy, self.ctx.cumulative_frame_nr() - p.drawn);
                let window = crate::perf::thread_time() - p.window;
                p.lines.push(format!(
                    "Doing nothing: {:.0} % of one core, the window alone {:.0} %, drawn {drawn} times in {secs:.0} s",
                    busy / secs * 100.0,
                    window / secs * 100.0
                ));
                if drawn > 10 {
                    p.lines.push("FAILED: the app draws although nothing happens".into());
                }
                // The same with more windows: two panels and the picture on a whole screen.
                self.win.try_out(&mut self.prefs, true);
                self.seek(0);
                self.play(1.0);
                p.drawn = self.win.drawn;
                next(&mut p);
            }
            6 if secs > 5.0 => {
                let (n, of, own) = (self.win.drawn - p.drawn, self.win.count(), self.win.owned());
                let ok = n >= 9 && of == 3 && own.is_none_or(|n| n == 3) && self.playhead() > 60;
                p.lines.push(format!(
                    "{}: {of} more windows, drawn {n} times, {own:?} belong to the main one, at frame {}",
                    if ok { "OK" } else { "FAILED" },
                    self.playhead()
                ));
                self.pause();
                next(&mut p);
            }
            7 if secs > 7.0 => {
                p.drawn = self.win.drawn;
                (p.step, p.since) = (8, None);
            }
            8 if secs > 5.0 => {
                let n = (self.win.drawn - p.drawn) / 3;
                p.lines.push(format!("{}: with more windows, doing nothing draws {n} times", if n <= 10 { "OK" } else { "FAILED" }));
                self.win.try_out(&mut self.prefs, false);
                (p.step, p.since) = (9, None);
            }
            9 if secs > 1.0 => {
                if self.win.count() > 0 {
                    p.lines.push("FAILED: the other windows stay open".into());
                }
                next(&mut p);
            }
            // Every layout in every workspace, one after the other.
            10 if secs > 0.12 => {
                let (all, l) = (p.drawn as usize, crate::ui::desk::layouts());
                if (1..=l.len() * 5).contains(&all) {
                    let missing = self.missing_panels();
                    if !missing.is_empty() {
                        p.lines.push(format!("FAILED: {} in {:?} does not show {missing:?}", self.prefs.layout, self.ui.workspace));
                    }
                }
                if all < l.len() * 5 {
                    if all % 5 == 0 {
                        self.choose_layout(l[all / 5].0);
                    }
                    self.workspace(crate::ui::shell::spaces()[all % crate::ui::shell::spaces().len()].0);
                    (p.step, p.since, p.drawn) = (10, None, p.drawn + 1);
                    self.probe = Some(p);
                    return self.ctx.request_repaint_after(std::time::Duration::from_millis(30));
                }
                self.choose_layout("Standard");
                p.lines.push(format!("Showed {} layouts in every workspace", l.len()));
                (p.step, p.since) = (if crate::suite::graphics() { 20 } else { 11 }, None);
            }
            // A graphic that changes while it is used here, and the program that it is made with.
            11..14 => self.try_link(&mut p, secs),
            20 => {
                crate::suite::stop_last();
                if !p.lines.iter().any(|l| l.starts_with("FAILED")) {
                    p.lines.push("ALL PASSED".into());
                }
                _ = std::fs::write(&p.out, p.lines.join("\n"));
                self.closing = true;
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
                p.step = 21;
            }
            _ => {}
        }
        self.probe = Some(p);
    }
}

pub fn run(files: Vec<String>, started: Instant, probe: Option<Probe>) -> Result<(), String> {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetupCreateNew};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
    setup.native_adapter_selector = Some(Arc::new(|l, surface| {
        let mut l: Vec<_> = l.iter().filter(|a| surface.is_none_or(|s| a.is_surface_supported(s))).collect();
        l.sort_by_key(|a| crate::gpu::rank(&a.get_info()));
        l.first().map(|a| (*a).clone()).ok_or("No graphics driver was found".into())
    }));
    setup.device_descriptor = Arc::new(crate::gpu::device_descriptor);
    let p = Prefs::load();
    let mut v = egui::ViewportBuilder::default()
        .with_title(crate::suite::name())
        .with_icon(logo())
        .with_min_inner_size([980.0, 600.0])
        .with_inner_size([1440.0, 860.0]);
    if let Some([x, y, w, h]) = p.window.filter(|w| w[2] > 400.0 && w[3] > 300.0) {
        v = v.with_inner_size([w, h]).with_position([x, y]);
    }
    if p.maximized {
        v = v.with_maximized(true);
    }
    let o = eframe::NativeOptions {
        viewport: v,
        wgpu_options: WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        ..Default::default()
    };
    crate::films::for_window();
    eframe::run_native(crate::suite::name(), o, Box::new(move |cc| Ok(Box::new(App::new(cc, files, started, probe)))))
        .map_err(|e| e.to_string())
}
