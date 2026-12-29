//! The window: media on the left, the picture in the middle, settings on the right, the timeline below.
use crate::bench;
use crate::export::{self, Codec, Encoder, Job, Settings, plain_name};
use crate::gpu::Gpu;
use crate::media;
use crate::player::Player;
use crate::timeline::{History, Media, Project, timecode};
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::*;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

const BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
const PANEL: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
const RAISE: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
const RAISE2: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
const LINE: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
const INK: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe4);
const DIM: Color32 = Color32::from_rgb(0xa2, 0xa2, 0xa2);
const MARK: Color32 = Color32::from_rgb(0xf2, 0xc7, 0x44);
const RED: Color32 = Color32::from_rgb(0xd6, 0x48, 0x3c);
const VIDEO: Color32 = Color32::from_rgb(0x3f, 0x5f, 0x7f);
const AUDIO: Color32 = Color32::from_rgb(0x3d, 0x6b, 0x4c);

enum News {
    Imported(Res<Media>, bool),
    Files(Vec<String>),
    SaveTo(String),
    Measured(String),
    MeasureDone,
}
type Res<T> = Result<T, String>;

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Move,
    Start,
    End,
}
struct Drag {
    clip: u64,
    grab: Grab,
    /// Frames between the pointer and the clip's start when the drag began.
    offset: i64,
    base: Arc<Project>,
    moved: bool,
}
#[derive(PartialEq)]
enum Running {
    No,
    Yes,
}

pub struct App {
    gpu: Gpu,
    h: History,
    player: Player,
    news: (Sender<News>, Receiver<News>),
    selected: Option<u64>,
    /// Timeline zoom in points per frame, and the frame at the left edge.
    zoom: f32,
    left: f64,
    fit: bool,
    lane: f32,
    drag: Option<Drag>,
    scrub: bool,
    snap: bool,
    snapped: Option<i64>,
    message: Option<(String, Instant)>,
    // export
    export_open: bool,
    settings: Settings,
    save_to: String,
    job: Option<(Arc<Job>, Instant)>,
    // performance
    perf_open: bool,
    measured: String,
    measuring: Running,
    started: Instant,
    first: Option<f64>,
    /// `--probe`: play for some seconds, write down how it went, and close.
    probe: Option<Probe>,
}
pub struct Probe {
    pub out: String,
    pub seconds: f64,
    since: Option<Instant>,
    split: bool,
}
impl Probe {
    pub fn new(out: String, seconds: f64) -> Self {
        Self { out, seconds, since: None, split: false }
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<String>, started: Instant, probe: Option<Probe>) -> Self {
        style(&cc.egui_ctx);
        let r = cc.wgpu_render_state.as_ref().expect("the window was made without a graphics driver");
        let gpu = Gpu::new(r.device.clone(), r.queue.clone(), r.adapter.get_info());
        let mut a = Self {
            player: Player::new(gpu.clone(), cc.egui_ctx.clone(), true),
            gpu,
            h: History::default(),
            news: unbounded(),
            selected: None,
            zoom: 2.0,
            left: 0.0,
            fit: true,
            lane: 800.0,
            drag: None,
            scrub: false,
            snap: true,
            snapped: None,
            message: None,
            export_open: false,
            settings: Settings::default(),
            save_to: String::new(),
            job: None,
            perf_open: false,
            measured: String::new(),
            measuring: Running::No,
            started,
            first: None,
            probe,
        };
        a.import(files, true, &cc.egui_ctx);
        a
    }
    fn say(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), Instant::now()));
    }
    /// Work that takes a moment runs beside the window, and its result comes back as news.
    fn aside(&self, ctx: &Context, f: impl FnOnce(&Sender<News>) + Send + 'static) {
        let (tx, ctx) = (self.news.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            f(&tx);
            ctx.request_repaint();
        });
    }
    fn import(&mut self, files: Vec<String>, place: bool, ctx: &Context) {
        if !files.is_empty() {
            self.aside(ctx, move |tx| {
                for f in files {
                    let r = media::probe(&f).map_err(|e| format!("{} could not be opened. {e}", short(&f)));
                    _ = tx.send(News::Imported(r, place));
                }
            });
        }
    }
    fn import_dialog(&self, ctx: &Context) {
        self.aside(ctx, |tx| {
            let l = rfd::FileDialog::new()
                .set_title("Import media")
                .add_filter(
                    "Video and sound",
                    &[
                        "mp4", "mov", "mkv", "webm", "avi", "m4v", "mts", "m2ts", "ts", "mxf", "wmv", "flv", "mp3", "wav", "m4a", "aac",
                        "flac", "ogg", "opus",
                    ],
                )
                .add_filter("All files", &["*"])
                .pick_files();
            _ = tx.send(News::Files(l.unwrap_or_default().iter().map(|p| p.to_string_lossy().into_owned()).collect()));
        });
    }
    fn news(&mut self, ctx: &Context) {
        while let Ok(n) = self.news.1.try_recv() {
            match n {
                News::Files(f) => self.import(f, false, ctx),
                News::Imported(Err(e), _) => self.say(e),
                News::Imported(Ok(m), place) => {
                    let id = self.h.edit("Import", |p| p.add_media(m));
                    if place {
                        self.place(id, None);
                        self.fit = true;
                    }
                }
                News::SaveTo(f) => self.save_to = f,
                News::Measured(l) => {
                    self.measured.push_str(&l);
                    self.measured.push('\n');
                }
                News::MeasureDone => self.measuring = Running::No,
            }
        }
    }
    fn place(&mut self, media: u64, at: Option<i64>) {
        let first = self.h.now.clips.is_empty();
        let at = at.unwrap_or(self.h.now.len());
        match self.h.edit("Add clip", |p| p.place(media, at)) {
            Some(id) => self.selected = Some(id),
            None => {
                self.h.undo();
                self.say("This file is shorter than one frame");
            }
        }
        self.fit |= first;
    }
    fn split(&mut self) {
        let f = self.player.frame();
        if self.h.now.at(f).is_some_and(|c| c.start < f) {
            self.selected = self.h.edit("Split", |p| p.split(f));
        }
    }
    fn delete(&mut self, close_gap: bool) {
        if let Some(id) = self.selected.take().filter(|id| self.h.now.clip(*id).is_some()) {
            self.h.edit(if close_gap { "Ripple delete" } else { "Delete" }, |p| p.delete(id, close_gap));
        }
    }
    fn toggle(&mut self) {
        if self.player.playing {
            self.player.stop();
        } else if self.h.now.len() > 0 {
            if self.player.frame() >= self.h.now.len() - 1 {
                self.player.seek(0);
            }
            self.player.play();
        }
    }
    fn step(&mut self, by: i64) {
        if self.player.playing {
            self.player.stop();
        }
        self.go(self.player.frame() + by);
    }
    fn go(&mut self, f: i64) {
        self.player.seek(f.clamp(0, (self.h.now.len() - 1).max(0)));
    }
    fn next_cut(&mut self, forward: bool) {
        let f = self.player.frame();
        let cuts = self.h.now.clips.iter().flat_map(|c| [c.start, c.end()]);
        let to = if forward { cuts.filter(|c| *c > f).min() } else { cuts.filter(|c| *c < f).max() };
        if let Some(t) = to {
            self.go(t);
        }
    }
    fn undo(&mut self, back: bool) {
        let n = if back { self.h.undo() } else { self.h.redo() };
        if let Some(n) = n {
            self.say(format!("{}: {n}", if back { "Undone" } else { "Redone" }));
        }
    }
    fn zoom_at(&mut self, x: f32, by: f32) {
        let f = self.left + (x / self.zoom) as f64;
        self.zoom = (self.zoom * by).clamp(0.002, 60.0);
        self.left = (f - (x / self.zoom) as f64).max(0.0);
    }

    fn keys(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        const NO: Modifiers = Modifiers::NONE;
        const CTRL: Modifiers = Modifiers::COMMAND;
        let shift_ctrl = CTRL | Modifiers::SHIFT;
        if hit(shift_ctrl, Key::Z) || hit(CTRL, Key::Y) {
            self.undo(false);
        } else if hit(CTRL, Key::Z) {
            self.undo(true);
        } else if hit(CTRL, Key::I) {
            self.import_dialog(ctx);
        } else if hit(CTRL, Key::E) || hit(CTRL, Key::M) {
            self.open_export();
        } else if hit(CTRL, Key::K) || hit(NO, Key::S) {
            self.split();
        } else if hit(Modifiers::SHIFT, Key::Delete) || hit(Modifiers::SHIFT, Key::Backspace) {
            self.delete(true);
        } else if hit(NO, Key::Delete) || hit(NO, Key::Backspace) {
            self.delete(false);
        } else if hit(NO, Key::Space) {
            self.toggle();
        } else if hit(Modifiers::SHIFT, Key::ArrowLeft) {
            self.step(-10);
        } else if hit(Modifiers::SHIFT, Key::ArrowRight) {
            self.step(10);
        } else if hit(NO, Key::ArrowLeft) {
            self.step(-1);
        } else if hit(NO, Key::ArrowRight) {
            self.step(1);
        } else if hit(NO, Key::ArrowUp) {
            self.next_cut(false);
        } else if hit(NO, Key::ArrowDown) {
            self.next_cut(true);
        } else if hit(NO, Key::Home) {
            self.go(0);
        } else if hit(NO, Key::End) {
            self.go(i64::MAX);
        } else if hit(NO, Key::Equals) || hit(NO, Key::Plus) {
            self.zoom_at(self.lane / 2.0, 1.4);
        } else if hit(NO, Key::Minus) {
            self.zoom_at(self.lane / 2.0, 1.0 / 1.4);
        } else if hit(NO, Key::Backslash) || hit(Modifiers::SHIFT, Key::Z) {
            self.fit = true;
        } else if hit(NO, Key::N) {
            self.snap = !self.snap;
        } else if hit(NO, Key::Escape)
            && let Some(d) = self.drag.take()
            && d.moved
        {
            self.h.cancel();
        }
    }

    fn top(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if item(ui, "Import media…", "Ctrl+I", true) {
                    self.import_dialog(&ctx);
                }
                if item(ui, "Export…", "Ctrl+E", !self.h.now.clips.is_empty()) {
                    self.open_export();
                }
            });
            ui.menu_button("Edit", |ui| {
                let (u, r) = self.h.can();
                if item(ui, "Undo", "Ctrl+Z", u) {
                    self.undo(true);
                }
                if item(ui, "Redo", "Ctrl+Shift+Z", r) {
                    self.undo(false);
                }
                ui.separator();
                if item(ui, "Split at playhead", "S", true) {
                    self.split();
                }
                if item(ui, "Delete", "Delete", self.selected.is_some()) {
                    self.delete(false);
                }
                if item(ui, "Ripple delete", "Shift+Delete", self.selected.is_some()) {
                    self.delete(true);
                }
            });
            ui.menu_button("View", |ui| {
                if item(ui, "Fit timeline", "\\", true) {
                    self.fit = true;
                }
                if item(ui, "Performance…", "", true) {
                    self.perf_open = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!self.h.now.clips.is_empty(), Button::new("Export").fill(RAISE2)).clicked() {
                    self.open_export();
                }
                ui.label(RichText::new("Trial of version 2. Projects can't be saved yet.").color(DIM).size(12.0));
            });
        });
    }

    fn probe(&mut self, ctx: &Context) {
        let Some(p) = &mut self.probe else { return };
        ctx.request_repaint_after_secs(0.05);
        let late = self.started.elapsed().as_secs_f64() > 60.0;
        if let Some(t) = p.since {
            let s = t.elapsed().as_secs_f64();
            // A cut and a blur while playing, like a person would do it.
            if s > p.seconds / 2.0 && !p.split {
                p.split = true;
                self.split();
                if let Some(id) = self.selected {
                    self.h.edit("Blur", |p| p.set_blur(id, 30.0));
                }
                return;
            }
            if s < p.seconds {
                return;
            }
            let (at, st) = (self.player.frame(), self.player.stats());
            let due = s * self.h.now.fps.val();
            let text = format!(
                "Graphics: {} ({:?}) {}\nDecoding with: {}\nStart to first picture: {:.2} s\nPlayed {s:.2} s: at frame {at}, {due:.0} expected. {} shown, {} skipped\nPicture on screen: {:?}\nPer picture: decode {:.1} ms, copy {:.1} ms, draw {:.1} ms\nClips: {}\nSound: {}\nMemory: {:.0} MB\n",
                self.gpu.info.name,
                self.gpu.info.backend,
                self.gpu.info.driver_info,
                st.how,
                self.first.unwrap_or(-1.0),
                st.shown,
                st.skipped,
                self.player.shown_frame(),
                st.decode,
                st.copy,
                st.draw,
                self.h.now.clips.len(),
                st.no_sound.unwrap_or("plays".into()),
                bench::memory().0
            );
            let ok = (at as f64 - due).abs() < self.h.now.fps.val()
                && st.shown > 10
                && self.player.shown_frame().is_some_and(|f| (at - f).abs() as f64 <= self.h.now.fps.val() * 0.4)
                && self.h.now.clips.len() > 1;
            _ = std::fs::write(&p.out, format!("{text}{}\n", if ok { "OK" } else { "FAIL" }));
            std::process::exit(!ok as i32);
        } else if late {
            _ = std::fs::write(&p.out, format!("FAIL: no picture after 60 s. {:?}\n", self.message.as_ref().map(|m| &m.0)));
            std::process::exit(1);
        } else if self.player.running() {
            p.since = Some(Instant::now());
        } else if self.first.is_some() && !self.player.playing {
            self.player.seek(0);
            self.player.play();
        }
    }

    fn media_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Media").strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Import").clicked() {
                    self.import_dialog(ui.ctx());
                }
            });
        });
        ui.add_space(4.0);
        if self.h.now.media.is_empty() {
            ui.label(RichText::new("Import video or sound, or drop files from a folder onto this window.").color(DIM));
            return;
        }
        let p = self.h.now.clone();
        let mut add = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for m in &p.media {
                let r = ui
                    .push_id(m.id, |ui| {
                        Frame::new().fill(RAISE).corner_radius(3).inner_margin(6).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(Label::new(&m.name).truncate().selectable(false));
                            let size =
                                if m.has_video { format!("{}×{}, {:.2} fps, ", m.width, m.height, m.fps.val()) } else { String::new() };
                            let t = format!("{size}{}", timecode((m.duration * m.fps.val()) as i64, m.fps));
                            ui.add(Label::new(RichText::new(t).color(DIM).size(11.0)).truncate().selectable(false));
                        })
                    })
                    .inner
                    .response
                    .interact(Sense::click_and_drag());
                r.dnd_set_drag_payload(m.id);
                if r.double_clicked() {
                    add = Some(m.id);
                }
                r.on_hover_text("Drag to the timeline, or double-click to add it at the end");
            }
        });
        if let Some(id) = add {
            self.place(id, None);
        }
    }

    fn inspector(&mut self, ui: &mut Ui) {
        let p = self.h.now.clone();
        let Some(c) = self.selected.and_then(|id| p.clip(id)) else {
            ui.label(RichText::new("Clip").strong());
            ui.add_space(4.0);
            ui.label(RichText::new("Select a clip on the timeline to change it.").color(DIM));
            return;
        };
        let m = p.media(c.media);
        ui.add(Label::new(RichText::new(m.map_or("Clip", |m| &m.name)).strong()).truncate());
        ui.label(RichText::new(format!("{} long", timecode(c.dur, p.fps))).color(DIM).size(12.0));
        ui.add_space(8.0);
        if m.is_some_and(|m| m.has_video) {
            ui.label("Gaussian blur");
            let mut v = c.blur;
            let r = ui.add(Slider::new(&mut v, 0.0..=200.0).fixed_decimals(0).text("Amount"));
            if r.changed() {
                let id = c.id;
                // One undo step for the whole drag.
                if r.dragged() && !r.drag_started() && self.h.last() == Some("Blur") {
                    let mut p = (*p).clone();
                    p.set_blur(id, v);
                    self.h.amend(p);
                } else {
                    self.h.edit("Blur", |p| p.set_blur(id, v));
                }
            }
        }
        if ui.ctx().input(|i| i.pointer.any_released()) {
            self.h.seal();
        }
    }

    fn viewer(&mut self, ui: &mut Ui, r: &eframe::egui_wgpu::RenderState) {
        let p = self.h.now.clone();
        let full = ui.available_rect_before_wrap();
        let bar = 40.0;
        let area = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - bar)).shrink(6.0);
        let k = (area.width() / p.width as f32).min(area.height() / p.height as f32);
        let ppp = ui.ctx().pixels_per_point();
        // Whole pixels, so that the picture is not resampled twice.
        let px = ((p.width as f32 * k * ppp).round().max(16.0), (p.height as f32 * k * ppp).round().max(16.0));
        let size = vec2(px.0, px.1) / ppp;
        let min = ((area.center() - size / 2.0) * ppp).round() / ppp;
        let rect = Rect::from_min_size(min, size);
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        self.player.set_project(&p);
        self.player.set_size((px.0 as u32, px.1 as u32));
        if let Some(id) = self.player.picture(r).filter(|_| !p.clips.is_empty()) {
            ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            if self.first.is_none() && self.player.shown_frame().is_some() {
                self.first = Some(self.started.elapsed().as_secs_f64());
            }
        } else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Add a clip to the timeline to see it here",
                FontId::proportional(14.0),
                DIM,
            );
        }
        let line = Rect::from_min_max(pos2(full.min.x + 8.0, full.max.y - bar), full.max - vec2(8.0, 0.0));
        ui.scope_builder(UiBuilder::new().max_rect(line).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.label(RichText::new(timecode(self.player.frame(), p.fps)).monospace().size(15.0).color(MARK));
            ui.add_space(12.0);
            if icon(ui, Icon::First).on_hover_text("To the start (Home)").clicked() {
                self.go(0);
            }
            if icon(ui, Icon::Back).on_hover_text("Back one frame (Left)").clicked() {
                self.step(-1);
            }
            let name = if self.player.playing { "Pause" } else { "Play" };
            if ui.add(Button::new(name).min_size(vec2(60.0, 0.0))).on_hover_text("Space").clicked() {
                self.toggle();
            }
            if icon(ui, Icon::Next).on_hover_text("Forward one frame (Right)").clicked() {
                self.step(1);
            }
            if icon(ui, Icon::Last).on_hover_text("To the end (End)").clicked() {
                self.go(i64::MAX);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(timecode(p.len(), p.fps)).monospace().color(DIM));
                ui.label(RichText::new(format!("{}×{}, {:.2} fps", p.width, p.height, p.fps.val())).color(DIM).size(12.0));
            });
        });
    }

    fn timeline(&mut self, ui: &mut Ui) {
        let mut p = self.h.now.clone();
        ui.horizontal(|ui| {
            if ui.button("Split").on_hover_text("Cut the clip at the playhead (S)").clicked() {
                self.split();
            }
            if ui
                .add_enabled(self.selected.is_some(), Button::new("Delete"))
                .on_hover_text("Remove the clip and leave a gap (Delete)")
                .clicked()
            {
                self.delete(false);
            }
            if ui
                .add_enabled(self.selected.is_some(), Button::new("Ripple delete"))
                .on_hover_text("Remove the clip and close the gap (Shift+Delete)")
                .clicked()
            {
                self.delete(true);
            }
            ui.checkbox(&mut self.snap, "Snap")
                .on_hover_text("Edges catch on cuts and the playhead. Hold Shift to turn it off for a moment (N)");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Fit").on_hover_text("Show the whole timeline (\\)").clicked() {
                    self.fit = true;
                }
                if ui.button("+").on_hover_text("Zoom in (=)").clicked() {
                    self.zoom_at(self.lane / 2.0, 1.4);
                }
                if ui.button("−").on_hover_text("Zoom out (-)").clicked() {
                    self.zoom_at(self.lane / 2.0, 1.0 / 1.4);
                }
            });
        });
        let (resp, g) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let area = resp.rect;
        self.lane = area.width();
        if self.fit && self.drag.is_none() {
            self.fit = false;
            self.left = 0.0;
            self.zoom = (area.width() * 0.96 / p.len().max(1) as f32).clamp(0.002, 20.0);
        }
        // wheel
        if resp.hovered() || resp.contains_pointer() {
            let (d, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                self.zoom_at(at.map_or(0.0, |a| a.x - area.min.x), zoom);
            } else if d != Vec2::ZERO {
                self.left = (self.left - ((d.x + d.y) / self.zoom) as f64).max(0.0);
            }
        }
        // follow the playhead
        let now = self.player.frame();
        if self.player.playing {
            let x = (now as f64 - self.left) as f32 * self.zoom;
            if x > area.width() * 0.95 || x < 0.0 {
                self.left = (now as f64 - (area.width() * 0.1 / self.zoom) as f64).max(0.0);
            }
        }
        let (left, zoom) = (self.left, self.zoom);
        let x_of = |f: i64| area.min.x + (f as f64 - left) as f32 * zoom;
        let f_of = |x: f32| (left + ((x - area.min.x) / zoom) as f64).round() as i64;
        let ruler = 24.0;
        let v = Rect::from_min_max(pos2(area.min.x, area.min.y + ruler + 6.0), pos2(area.max.x, area.min.y + ruler + 66.0));
        let a = Rect::from_min_max(pos2(area.min.x, v.max.y + 3.0), pos2(area.max.x, v.max.y + 47.0));
        let hit = |p: &Project, at: Pos2| -> Option<(u64, Grab)> {
            if !(v.min.y..=a.max.y).contains(&at.y) {
                return None;
            }
            // Edges win over the middle, and the edge of the clip under the pointer over its neighbor's.
            p.clips.iter().find_map(|c| {
                let (x0, x1) = (x_of(c.start), x_of(c.end()));
                let e = ((x1 - x0) / 3.0).min(7.0);
                (at.x >= x0 && at.x < x1).then(|| {
                    (
                        c.id,
                        if at.x < x0 + e {
                            Grab::Start
                        } else if at.x > x1 - e {
                            Grab::End
                        } else {
                            Grab::Move
                        },
                    )
                })
            })
        };
        // pointer
        if let Some(at) = resp.interact_pointer_pos() {
            let down = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
            if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                if at.y < area.min.y + ruler {
                    self.scrub = true;
                } else if let Some((id, grab)) = hit(&p, at) {
                    self.selected = Some(id);
                    let start = p.clip(id).unwrap().start;
                    self.drag = Some(Drag { clip: id, grab, offset: f_of(at.x) - start, base: p.clone(), moved: false });
                } else {
                    self.selected = None;
                    self.scrub = true;
                }
            }
            if self.scrub && ui.input(|i| i.pointer.primary_down()) {
                self.go(f_of(at.x));
            }
            let free = ui.input(|i| i.modifiers.shift) || !self.snap;
            self.snapped = None;
            if let Some(d) = &mut self.drag
                && (d.moved || (at - down).length() > 4.0)
                && ui.input(|i| i.pointer.primary_down())
            {
                let c = d.base.clip(d.clip).unwrap().clone();
                // The nearest edge or the playhead, if one is close.
                let near = |f: i64| -> Option<(i64, i64)> {
                    let mut l: Vec<i64> = d.base.clips.iter().filter(|x| x.id != c.id).flat_map(|x| [x.start, x.end()]).collect();
                    l.extend([0, now]);
                    l.into_iter().map(|e| (e - f, e)).min_by_key(|e| e.0.abs()).filter(|e| !free && e.0.abs() as f32 * zoom < 9.0)
                };
                let mut n = (*d.base).clone();
                let f = f_of(at.x);
                match d.grab {
                    Grab::Move => {
                        let mut s = f - d.offset;
                        let best = [near(s), near(s + c.dur)].into_iter().flatten().min_by_key(|e| e.0.abs());
                        if let Some((by, e)) = best {
                            s += by;
                            self.snapped = Some(e);
                        }
                        n.move_to(c.id, s);
                    }
                    Grab::Start | Grab::End => {
                        let near = near(f);
                        self.snapped = near.map(|n| n.1);
                        let f = near.map_or(f, |n| n.1);
                        if d.grab == Grab::Start {
                            n.trim_start(c.id, f)
                        } else {
                            n.trim_end(c.id, f)
                        };
                    }
                }
                if n.clips != self.h.now.clips {
                    if d.moved {
                        self.h.amend(n);
                    } else {
                        d.moved = true;
                        self.h.edit(if d.grab == Grab::Move { "Move" } else { "Trim" }, |p| *p = n);
                    }
                    p = self.h.now.clone();
                }
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
            self.scrub = false;
            self.snapped = None;
        }
        // drop from the media panel
        let mut ghost = None;
        if let Some(at) = ui.ctx().pointer_interact_pos().filter(|a| area.contains(*a)) {
            if let Some(id) = resp.dnd_hover_payload::<u64>()
                && let Some(m) = p.media(*id)
            {
                let mut f = f_of(at.x).max(0);
                let len = (m.duration * if p.clips.is_empty() { m.fps } else { p.fps }.val()) as i64;
                if self.snap {
                    let l = p.clips.iter().flat_map(|c| [c.start, c.end()]).chain([0, now]);
                    if let Some(e) = l.min_by_key(|e| (e - f).abs()).filter(|e| (e - f).abs() as f32 * zoom < 12.0) {
                        f = e;
                    }
                }
                ghost = Some((f, len));
            }
            if let Some(id) = resp.dnd_release_payload::<u64>() {
                self.place(*id, Some(ghost.map_or(0, |g| g.0)));
                p = self.h.now.clone();
                ghost = None;
            }
        }
        if let Some(at) = resp.hover_pos()
            && let Some((_, g)) = hit(&p, at)
            && g != Grab::Move
        {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }

        // painting
        let g = g.with_clip_rect(area);
        g.rect_filled(area, 0.0, BG);
        g.rect_filled(Rect::from_min_size(area.min, vec2(area.width(), ruler)), 0.0, PANEL);
        for l in [v, a] {
            g.rect_filled(l, 0.0, Color32::from_rgb(0x20, 0x20, 0x20));
        }
        let fps = p.fps.val();
        let base = fps.round() as i64;
        let steps = [1, 5, base / 2, base, base * 2, base * 5, base * 10, base * 30, base * 60, base * 300, base * 600, base * 3600];
        let step = steps.into_iter().find(|s| *s > 0 && *s as f32 * zoom > 90.0).unwrap_or(base * 7200);
        let mut f = left as i64 / step * step;
        while x_of(f) < area.max.x {
            let x = x_of(f);
            g.line_segment([pos2(x, area.min.y + 15.0), pos2(x, area.min.y + ruler)], Stroke::new(1.0, DIM));
            g.text(pos2(x + 4.0, area.min.y + 4.0), Align2::LEFT_TOP, timecode(f, p.fps), FontId::proportional(11.0), DIM);
            f += step;
        }
        for c in &p.clips {
            let (x0, x1) = (x_of(c.start), x_of(c.end()));
            if x1 < area.min.x || x0 > area.max.x {
                continue;
            }
            let Some(m) = p.media(c.media) else { continue };
            for (lane, on, color) in [(v, m.has_video, VIDEO), (a, m.has_audio, AUDIO)] {
                if !on {
                    continue;
                }
                let r = Rect::from_min_max(pos2(x0, lane.min.y), pos2((x1 - 1.0).max(x0 + 1.0), lane.max.y));
                g.rect_filled(r, 2.0, color);
                let sel = self.selected == Some(c.id);
                g.rect_stroke(r, 2.0, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { MARK } else { LINE }), StrokeKind::Inside);
                let inside = g.with_clip_rect(r.shrink(3.0).intersect(area));
                let text = if c.blur > 0.0 && lane == v { format!("{}  (blur {:.0})", m.name, c.blur) } else { m.name.clone() };
                inside.text(pos2(x0.max(area.min.x) + 6.0, lane.min.y + 5.0), Align2::LEFT_TOP, text, FontId::proportional(12.0), INK);
            }
        }
        if let Some((f, len)) = ghost {
            let r = Rect::from_min_max(pos2(x_of(f), v.min.y), pos2(x_of(f + len), a.max.y));
            g.rect_stroke(r, 2.0, Stroke::new(2.0, MARK), StrokeKind::Inside);
        }
        if let Some(s) = self.snapped {
            g.line_segment([pos2(x_of(s), area.min.y + ruler), pos2(x_of(s), a.max.y)], Stroke::new(1.0, MARK));
        }
        let x = x_of(self.player.frame());
        g.line_segment([pos2(x, area.min.y), pos2(x, area.max.y)], Stroke::new(1.5, RED));
        g.add(Shape::convex_polygon(
            vec![pos2(x - 6.0, area.min.y), pos2(x + 6.0, area.min.y), pos2(x, area.min.y + 9.0)],
            RED,
            Stroke::NONE,
        ));
    }

    fn open_export(&mut self) {
        if self.h.now.clips.is_empty() {
            return;
        }
        if self.player.playing {
            self.player.stop();
        }
        if self.save_to.is_empty() {
            let c = &self.h.now.clips[0];
            let m = std::path::PathBuf::from(&self.h.now.media(c.media).unwrap().path);
            let name = m.file_stem().map_or("Export".into(), |s| s.to_string_lossy().into_owned());
            self.save_to = m.with_file_name(format!("{name} export.mp4")).to_string_lossy().into_owned();
        }
        self.export_open = true;
    }
    fn export_window(&mut self, ctx: &Context) {
        if !self.export_open {
            return;
        }
        let mut open = true;
        Window::new("Export")
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(Align2::CENTER_CENTER, [0.0, -40.0])
            .open(&mut open)
            .show(ctx, |ui| {
                let result = self.job.as_ref().and_then(|j| j.0.result.lock().unwrap().clone());
                if let (Some((j, t)), None) = (&self.job, &result) {
                    let (d, n) = (j.done.load(Relaxed), j.total.load(Relaxed).max(1));
                    let part = d as f32 / n as f32;
                    let s = t.elapsed().as_secs_f64();
                    ui.add(ProgressBar::new(part).show_percentage());
                    let rest = if d > 10 {
                        format!("{:.0} fps, about {:.0} s left", d as f64 / s, s / part as f64 - s)
                    } else {
                        "Starting…".into()
                    };
                    ui.label(rest);
                    if ui.button("Cancel").clicked() {
                        j.cancel.store(true, Relaxed);
                    }
                    ctx.request_repaint_after_secs(0.2);
                    return;
                }
                let mut s = self.settings.clone();
                Grid::new("export").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Format");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.codec, Codec::H264, "H.264");
                        ui.selectable_value(&mut s.codec, Codec::H265, "H.265");
                        if s.codec == Codec::H265 {
                            ui.checkbox(&mut s.ten_bit, "10-bit");
                        }
                    });
                    ui.end_row();
                    ui.label("Encode with");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.encoder, Encoder::Auto, "Graphics chip if possible");
                        ui.selectable_value(&mut s.encoder, Encoder::Cpu, "Processor");
                    });
                    ui.end_row();
                    ui.label("Size");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.height, 0, "Same as timeline");
                        for h in [720, 1080, 2160] {
                            ui.selectable_value(&mut s.height, h, format!("{h}p"));
                        }
                    });
                    ui.end_row();
                    ui.label("Quality");
                    ui.add(Slider::new(&mut s.quality, 40.0..=100.0).fixed_decimals(0));
                    ui.end_row();
                    ui.label("Save as");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.save_to).desired_width(230.0));
                        if ui.button("Browse…").clicked() {
                            let old = std::path::PathBuf::from(&self.save_to);
                            self.aside(ctx, move |tx| {
                                let mut d = rfd::FileDialog::new().set_title("Save the video as").add_filter("MP4 video", &["mp4"]);
                                if let Some(p) = old.parent() {
                                    d = d.set_directory(p);
                                }
                                if let Some(n) = old.file_name() {
                                    d = d.set_file_name(n.to_string_lossy());
                                }
                                if let Some(f) = d.save_file() {
                                    _ = tx.send(News::SaveTo(f.to_string_lossy().into_owned()));
                                }
                            });
                        }
                    });
                    ui.end_row();
                });
                self.settings = s;
                ui.add_space(6.0);
                let used = self.h.now.media.iter().any(|m| std::path::Path::new(&m.path) == std::path::Path::new(&self.save_to));
                let there = !used && self.job.is_none() && std::path::Path::new(&self.save_to).exists();
                if used {
                    ui.label(RichText::new("This file is used in the project. Choose another name.").color(RED));
                } else if there {
                    ui.label(RichText::new("This file exists and will be replaced.").color(MARK));
                }
                if ui.add_enabled(!used && !self.save_to.trim().is_empty(), Button::new("Start export").fill(RAISE2)).clicked() {
                    if !self.save_to.to_lowercase().ends_with(".mp4") {
                        self.save_to.push_str(".mp4");
                    }
                    self.job = Some((
                        export::start(self.gpu.clone(), self.h.now.clone(), self.settings.clone(), self.save_to.clone()),
                        Instant::now(),
                    ));
                }
                match result {
                    Some(Ok(r)) => {
                        ui.separator();
                        let real = r.frames as f64 / self.h.now.fps.val() / r.seconds;
                        ui.label(format!(
                            "Finished in {:.1} s with the {}. That is {:.0} fps, or {real:.1}× real time.",
                            r.seconds,
                            plain_name(&r.encoder),
                            r.fps()
                        ));
                        if ui.button("Show in folder").clicked() {
                            show(&self.save_to);
                        }
                    }
                    Some(Err(e)) => {
                        ui.separator();
                        ui.label(RichText::new(e).color(MARK));
                    }
                    None => {}
                }
            });
        if !open {
            self.export_open = false;
            if self.job.as_ref().is_some_and(|j| j.0.result.lock().unwrap().is_some()) {
                self.job = None;
            }
        }
    }

    fn perf_window(&mut self, ctx: &Context) {
        let mut open = self.perf_open;
        Window::new("Performance").open(&mut open).default_width(520.0).show(ctx, |ui| {
            let s = self.player.stats();
            let (now, _, _) = bench::memory();
            ui.label(format!("Graphics: {} ({:?})", self.gpu.info.name, self.gpu.info.backend));
            let how = if s.how.is_empty() { "nothing yet" } else { s.how };
            ui.label(format!("Decoding with: {how}"));
            ui.label(format!(
                "Per picture: decode {:.1} ms, copy {:.1} ms, draw {:.1} ms. {:.1} ms are available.",
                s.decode,
                s.copy,
                s.draw,
                1e3 / self.h.now.fps.val()
            ));
            ui.label(format!("Playback: {} pictures shown, {} skipped", s.shown, s.skipped));
            ui.label(format!("Memory: {now:.0} MB"));
            if let Some(f) = self.first {
                ui.label(format!("Start to first picture: {f:.2} s"));
            }
            ui.horizontal(|ui| {
                if ui.button("Reset counters").clicked() {
                    self.player.reset_stats();
                }
                let m = self.selected.and_then(|id| self.h.now.clip(id)).map(|c| c.media);
                let m = m.or(self.h.now.clips.first().map(|c| c.media)).and_then(|id| self.h.now.media(id));
                if ui
                    .add_enabled(m.is_some() && self.measuring == Running::No, Button::new("Measure this PC"))
                    .on_hover_text("Uses the selected clip. Takes up to a few minutes.")
                    .clicked()
                {
                    let m = m.unwrap().clone();
                    self.measuring = Running::Yes;
                    self.measured = match self.first {
                        Some(f) => format!("Start to first picture: {f:.2} s. Playback so far: {} shown, {} skipped\n", s.shown, s.skipped),
                        None => String::new(),
                    };
                    if self.player.playing {
                        self.player.stop();
                    }
                    let (gpu, c2) = (self.gpu.clone(), ctx.clone());
                    self.aside(ctx, move |tx| {
                        let mut say = |l: String| {
                            _ = tx.send(News::Measured(l));
                            c2.request_repaint();
                        };
                        if let Err(e) = bench::measure(&gpu, &m.path, &std::env::temp_dir(), &mut say) {
                            say(e);
                        }
                        _ = tx.send(News::MeasureDone);
                    });
                }
                if self.measuring == Running::Yes {
                    ui.spinner();
                    ui.label("Measuring…");
                } else if !self.measured.is_empty() && ui.button("Copy results").clicked() {
                    ctx.copy_text(self.measured.clone());
                }
            });
            if !self.measured.is_empty() {
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.add(Label::new(RichText::new(&self.measured).monospace().size(11.0)).wrap());
                });
            }
        });
        self.perf_open = open;
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let exporting = self.job.as_ref().is_some_and(|j| j.0.result.lock().unwrap().is_none());
        if exporting && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.export_open = true;
            self.say("An export is running. Wait for it, or cancel it before you close the app.");
        }
        self.news(ctx);
        self.probe(ctx);
        if self.player.playing {
            if self.player.frame() >= self.h.now.len() {
                self.player.stop();
                self.go(i64::MAX);
            }
            ctx.request_repaint_after_secs(self.player.next_in() as f32);
        }
    }
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dropped: Vec<String> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).filter(|f| !f.is_empty()).collect());
        self.import(dropped, false, &ctx);
        self.keys(&ctx);
        let fill = |m: i8| Frame::new().fill(PANEL).inner_margin(m);
        Panel::top("top").frame(fill(4)).show(ui, |ui| self.top(ui));
        Panel::bottom("timeline").frame(fill(6)).resizable(true).default_size(210.0).min_size(180.0).show(ui, |ui| self.timeline(ui));
        Panel::left("media").frame(fill(8)).resizable(true).default_size(230.0).show(ui, |ui| self.media_panel(ui));
        Panel::right("clip").frame(fill(8)).resizable(true).default_size(240.0).show(ui, |ui| self.inspector(ui));
        let r = frame.wgpu_render_state().unwrap().clone();
        CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| self.viewer(ui, &r));
        self.export_window(&ctx);
        self.perf_window(&ctx);
        if let Some(e) = self.player.take_error() {
            self.say(e);
        }
        if let Some((m, t)) = &self.message {
            let age = t.elapsed().as_secs_f32();
            if age < 6.0 {
                Area::new(Id::unique("message")).anchor(Align2::CENTER_BOTTOM, [0.0, -230.0]).show(&ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| ui.label(m));
                });
                ctx.request_repaint_after_secs(6.1 - age);
            } else {
                self.message = None;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    First,
    Back,
    Next,
    Last,
}
/// A small button with a drawn sign, because fonts differ between PCs.
fn icon(ui: &mut Ui, i: Icon) -> Response {
    let r = ui.add(Button::new("").min_size(vec2(26.0, 22.0)));
    let c = r.rect.center();
    let d = if matches!(i, Icon::First | Icon::Back) { -1.0 } else { 1.0 };
    let color = ui.style().interact(&r).fg_stroke.color;
    ui.painter().add(Shape::convex_polygon(
        vec![c + vec2(-3.5 * d, -5.0), c + vec2(4.5 * d, 0.0), c + vec2(-3.5 * d, 5.0)],
        color,
        Stroke::NONE,
    ));
    if matches!(i, Icon::First | Icon::Last) {
        ui.painter().line_segment([c + vec2(6.0 * d, -5.0), c + vec2(6.0 * d, 5.0)], Stroke::new(1.5, color));
    }
    r
}
fn item(ui: &mut Ui, name: &str, keys: &str, on: bool) -> bool {
    let c = ui.add_enabled(on, Button::new(name).shortcut_text(keys)).clicked();
    if c {
        ui.close();
    }
    c
}
fn short(p: &str) -> String {
    std::path::Path::new(p).file_name().map_or(p.into(), |n| n.to_string_lossy().into_owned())
}
fn show(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn();
    }
    #[cfg(not(windows))]
    if let Some(d) = std::path::Path::new(path).parent() {
        _ = std::process::Command::new("xdg-open").arg(d).spawn();
    }
}
fn style(ctx: &Context) {
    // The font Windows itself uses, if it is there.
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        let mut f = FontDefinitions::default();
        f.font_data.insert("ui".into(), Arc::new(FontData::from_owned(b)));
        f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
        ctx.set_fonts(f);
    }
    ctx.set_theme(Theme::Dark);
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = Color32::from_rgb(0x6b, 0x5a, 0x24);
    v.selection.stroke = Stroke::new(1.0, MARK);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.weak_bg_fill = RAISE;
    v.widgets.inactive.bg_fill = RAISE2;
    v.widgets.hovered.weak_bg_fill = RAISE2;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        for (t, n) in [
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Small, 11.0),
            (TextStyle::Monospace, 13.0),
            (TextStyle::Heading, 15.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&t) {
                f.size = n;
            }
        }
        s.spacing.button_padding = vec2(8.0, 3.0);
    });
}

pub fn run(files: Vec<String>, started: Instant, probe: Option<Probe>) -> Result<(), String> {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
    setup.native_adapter_selector = Some(Arc::new(|l, surface| {
        let mut l: Vec<_> = l.iter().filter(|a| surface.is_none_or(|s| a.is_surface_supported(s))).collect();
        l.sort_by_key(|a| crate::gpu::rank(&a.get_info()));
        l.first().map(|a| (*a).clone()).ok_or("No graphics driver was found".into())
    }));
    setup.device_descriptor = Arc::new(crate::gpu::device_descriptor);
    let o = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Motion Picture Pro 2 (trial)")
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([900.0, 560.0]),
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        ..Default::default()
    };
    eframe::run_native("Motion Picture Pro 2", o, Box::new(move |cc| Ok(Box::new(App::new(cc, files, started, probe)))))
        .map_err(|e| e.to_string())
}
