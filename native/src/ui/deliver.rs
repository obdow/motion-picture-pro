//! The Deliver workspace: what the file should be, and the list of exports.
use super::dialogs::bytes;
use super::inspector::little;
use super::pre::*;
use crate::export::{CANCELED, Job, Order, Report, start, working_encoders};
use crate::settings::*;
use crate::work::Ask as _;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

enum Now {
    Waiting,
    Running(Arc<Job>, Instant),
    Done(Report),
    Failed(String),
}
struct Export {
    id: Id,
    name: String,
    order: Order,
    now: Now,
}
#[derive(Default)]
pub struct Exports {
    list: Vec<Export>,
    preset: Option<String>,
    s: Option<Settings>,
    pub encoders: Arc<OnceLock<Vec<String>>>,
    asked: bool,
}
impl Exports {
    pub fn busy(&self) -> bool {
        self.list.iter().any(|x| matches!(x.now, Now::Waiting | Now::Running(..)))
    }
    /// Frames per second of the export that runs now.
    pub fn speed(&self) -> Option<f64> {
        self.list.iter().find_map(|x| {
            if let Now::Running(j, t) = &x.now { Some(j.done.load(Relaxed) as f64 / t.elapsed().as_secs_f64().max(0.1)) } else { None }
        })
    }
    /// The ones that run or wait, for the list of jobs.
    pub fn jobs(&self) -> Vec<super::jobs::Row> {
        let row = |x: &Export| {
            let (at, about) = match &x.now {
                Now::Waiting => (None, "Starts when the export before it has ended."),
                Now::Running(j, t) => (Some((j, t)), "Saves the finished video. You can keep editing: changes from now on are not in it."),
                _ => return None,
            };
            let mut r = super::jobs::Row {
                id: x.id.clone(),
                export: true,
                title: format!("Exporting {}", x.name),
                about: about.into(),
                running: at.is_some(),
                ..Default::default()
            };
            if let Some((j, t)) = at {
                let (n, all, sec) = (j.done.load(Relaxed) as f64, j.total.load(Relaxed).max(1) as f64, t.elapsed().as_secs_f64());
                (r.part, r.since, r.held) = ((n / all) as f32, Some(sec), j.hold.load(Relaxed));
                if n > 1.0 && sec > 1.0 {
                    (r.left, r.extra) = (Some(sec / n * (all - n)), format!("{:.0} fps", n / sec));
                }
            }
            Some(r)
        };
        self.list.iter().filter_map(row).collect()
    }
    pub fn cancel(&mut self, id: &Id) {
        for x in self.list.iter_mut().filter(|x| x.id == *id) {
            match &x.now {
                Now::Running(j, _) => j.cancel.store(true, Relaxed),
                Now::Waiting => x.now = Now::Failed(CANCELED.into()),
                _ => {}
            }
        }
    }
    pub fn stop(&mut self) {
        for x in &mut self.list {
            match &x.now {
                Now::Running(j, _) => j.cancel.store(true, Relaxed),
                Now::Waiting => {}
                _ => continue,
            }
            x.now = Now::Failed(CANCELED.into());
        }
    }
}
const RATES: [(u32, u32, &str); 11] = [
    (24000, 1001, "23.976"),
    (24, 1, "24"),
    (25, 1, "25"),
    (30000, 1001, "29.97"),
    (30, 1, "30"),
    (48, 1, "48"),
    (50, 1, "50"),
    (60000, 1001, "59.94"),
    (60, 1, "60"),
    (120, 1, "120"),
    (15, 1, "15"),
];
/// Trying the encoders takes a moment, so it happens beside the window.
pub fn ask_encoders(a: &mut App) {
    if !a.exports.asked {
        a.exports.asked = true;
        let (l, ctx) = (a.exports.encoders.clone(), a.ctx.clone());
        std::thread::spawn(move || {
            _ = l.set(working_encoders().clone());
            ctx.request_repaint();
        });
    }
}
pub fn settings(a: &mut App, ui: &mut Ui) {
    ask_encoders(a);
    let q = a.seq().clone();
    let list = presets();
    if a.exports.s.is_none() {
        let last = a
            .prefs
            .export
            .clone()
            .and_then(|v| Some((v["preset"].as_str()?.to_string(), serde_json::from_value(v["settings"].clone()).ok()?)));
        let (p, s) = last.unwrap_or_else(|| ("master".into(), list[0].s.clone()));
        (a.exports.preset, a.exports.s) = (Some(p), Some(s));
    }
    let old = a.exports.s.clone().unwrap();
    let mut s = old.clone();
    let before = a.exports.preset.clone();
    let foot = 58.0;
    let h = (ui.available_height() - foot).max(60.0);
    ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(9, 4)).show(ui, |ui| {
            for p in list.iter().filter(|p| q.hdr || p.s.hdr.is_none()) {
                let on = a.exports.preset.as_deref() == Some(p.id);
                let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let edge = if on { MARK } else { Color32::TRANSPARENT };
                ui.painter().rect(
                    r,
                    3.0,
                    if e.hovered() || e.has_focus() { RAISE2 } else { RAISE },
                    Stroke::new(1.0, edge),
                    StrokeKind::Inside,
                );
                let t = ui.painter().with_clip_rect(r);
                t.text(r.min + vec2(9.0, 4.0), Align2::LEFT_TOP, p.name, FontId::proportional(13.0), Color32::WHITE);
                t.text(r.min + vec2(9.0, 21.0), Align2::LEFT_TOP, p.note, FontId::proportional(11.0), DIM);
                e.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("{}, {}", p.name, p.note)));
                if e.clicked() {
                    s = Settings { range: s.range, ..p.s.clone() };
                    a.exports.preset = Some(p.id.into());
                }
            }
            ui.add_space(4.0);
            let enc = a.exports.encoders.get().cloned().unwrap_or_default();
            if s.vc != Vc::None {
                section(a, ui, "Picture", |_, _| (), |_, ui| picture(ui, &q, &mut s, &enc));
            }
            if s.ac != Ac::None {
                section(a, ui, "Sound", |_, _| (), |_, ui| sound(ui, &mut s));
            }
            section(
                a,
                ui,
                "Options",
                |_, _| (),
                |a, ui| {
                    let on = |ui: &mut Ui, l: &str, v: &mut bool, t: &str| {
                        if let Some(x) = row(ui, l, |ui| toggle(ui, *v, t)) {
                            *v = x;
                        }
                    };
                    on(ui, "Range", &mut s.range, "Only between in and out");
                    if s.vc != Vc::None {
                        on(ui, "Captions", &mut s.captions, "Draw into the picture");
                        on(ui, "", &mut s.srt, "Also save an SRT file");
                    }
                    if !q.markers.is_empty() && ui.button("Copy YouTube chapters from markers").clicked() {
                        ui.ctx().copy_text(chapters(&q));
                        a.done("Chapter list copied, ready to paste into a YouTube description");
                    }
                },
            );
        });
    });
    hr(ui);
    let d = q.duration();
    let (from, to) = span_of(&q, s.range);
    Frame::new().inner_margin(Margin::symmetric(9, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let (w, h) = s.size(q.width, q.height);
                let size = if s.vc != Vc::None { format!("{w} × {h}, ") } else { String::new() };
                ui.label(format!("{size}{}", timecode((to - from).max(0), q.fps)));
                let fps = s.fps.unwrap_or(q.fps).val();
                let n = s.estimate(w, h, fps, (to - from).max(0) as f64 / q.fps.val());
                ui.label(dim(format!("about {}", bytes(n))).size(11.0));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding = vec2(16.0, 7.0);
                if primary(ui, d > 0, "Export…").clicked() {
                    a.ask_export(s.clone());
                }
            });
        });
    });
    if s != old || a.exports.preset != before {
        a.prefs.export = Some(serde_json::json!({ "preset": a.exports.preset, "settings": s }));
        a.exports.s = Some(s);
        a.prefs.save();
    }
}
fn span_of(q: &Sequence, range: bool) -> (i64, i64) {
    let d = q.duration();
    if range { (q.mark_in.unwrap_or(0), q.mark_out.unwrap_or(d)) } else { (0, d) }
}
fn chapters(q: &Sequence) -> String {
    let f = q.fps.val();
    let mut l: Vec<String> =
        q.markers.iter().map(|m| format!("{} {}", length(m.t as f64 / f), if m.name.is_empty() { "Chapter" } else { &m.name })).collect();
    if q.markers[0].t as f64 > f {
        l.insert(0, "0:00 Intro".into());
    }
    l.join("\n")
}
fn picture(ui: &mut Ui, q: &Sequence, s: &mut Settings, enc: &[String]) {
    let w = (ui.available_width() - LABEL - 8.0).clamp(80.0, 220.0);
    macro_rules! pick {
        ($l:expr, $k:ident, $o:expr) => {
            if let Some(v) = row(ui, $l, |ui| choose(ui, ("export", $l), &s.$k, &$o, w)) {
                s.$k = v;
            }
        };
    }
    let mut l = vec![(0, format!("{} ({} × {})", crate::suite::words("Sequence"), q.width, q.height))];
    for h in [4320, 2880, 2160, 1440, 1080, 720, 480, 360] {
        let (x, y) = Settings { height: h, ..s.clone() }.size(q.width, q.height);
        l.push((h, format!("{x} × {y}")));
    }
    pick!("Size", height, l);
    let num = |v: f64| format!("{v:.3}").trim_end_matches('0').trim_end_matches('.').to_string();
    let mut l = vec![(None, format!("{} ({})", crate::suite::words("Sequence"), num(q.fps.val())))];
    l.extend(RATES.iter().map(|r| (Some(Fps { num: r.0 as _, den: r.1 as _ }), r.2.to_string())));
    pick!("Frame rate", fps, l);
    if !s.compresses() {
        return;
    }
    let l: &[(Vc, &str)] = if s.ext == "webm" {
        &[(Vc::Vp9, "VP9"), (Vc::Av1, "AV1")]
    } else {
        &[(Vc::H264, "H.264"), (Vc::Hevc, "H.265 (HEVC)"), (Vc::Av1, "AV1")]
    };
    pick!("Format", vc, options(l));
    if q.hdr && matches!(s.vc, Vc::Hevc | Vc::Av1) {
        let l = [(None, "Standard (converted)"), (Some(Hdr::Hlg), "HDR, HLG"), (Some(Hdr::Pq), "HDR10, PQ")];
        pick!("Color", hdr, options(&l));
        s.ten_bit |= s.hdr.is_some();
    }
    let base = match s.vc {
        Vc::H264 => "h264",
        Vc::Hevc => "hevc",
        Vc::Av1 => "av1",
        _ => "vp9",
    };
    let has = |x: &str| enc.iter().any(|e| *e == format!("{base}_{x}"));
    let first = Settings { encoder: Encoder::Auto, ..s.clone() }.for_sequence(q.hdr).encoders();
    let first = first.iter().find(|e| !is_hw(e) || enc.contains(e)).map_or("", |e| e.as_str());
    let mut l = vec![(Encoder::Auto, format!("Automatic ({})", plain_name(first)))];
    for (e, x) in [(Encoder::Nvenc, "nvenc"), (Encoder::Amf, "amf"), (Encoder::Qsv, "qsv")] {
        if has(x) || s.encoder == e {
            l.push((e, plain_name(&format!("_{x}")).to_string()));
        }
    }
    l.push((Encoder::Cpu, "Processor (slow, best quality)".into()));
    pick!("Encoder", encoder, l);
    let l = [(Effort::Fast, "Fast"), (Effort::Balanced, "Balanced"), (Effort::Best, "Best")];
    if let Some(v) = row(ui, "Effort", |ui| seg(ui, s.effort, &l)) {
        s.effort = v;
    }
    if s.effort == Effort::Best && !is_hw(first) {
        note(ui, "Best uses the processor and can take several times longer.");
    }
    pick!("Aim for", mode, options(&[(Mode::Quality, "Constant quality"), (Mode::Bitrate, "Target bitrate")]));
    if s.mode == Mode::Quality {
        s.quality = sld(ui, "Quality", s.quality, span(0.0, 100.0).def(88.0)).unwrap_or(s.quality);
    } else if let Some(v) = row(ui, "Bitrate", |ui| number(ui, s.mbps, span(0.5, 800.0).step(0.5).unit(" Mbps"), 90.0, "Bitrate")) {
        s.mbps = v;
    }
    if matches!(s.vc, Vc::H264 | Vc::Hevc) && s.hdr.is_none() {
        let l = [(Chroma::C420, "Standard (4:2:0)"), (Chroma::C422, "High (4:2:2, 10-bit)"), (Chroma::C444, "Full (4:4:4, 10-bit)")];
        pick!("Color detail", chroma, options(&l));
    }
    if s.chroma() != Chroma::C420 {
        note(ui, "For editing and grading in other apps. Many phones, TVs and browsers cannot play it.");
    } else if matches!(s.vc, Vc::Hevc | Vc::Av1)
        && let Some(v) = row(ui, "Depth", |ui| toggle(ui, s.ten_bit, "10-bit color"))
    {
        s.ten_bit = v;
    }
}
fn sound(ui: &mut Ui, s: &mut Settings) {
    let w = (ui.available_width() - LABEL - 8.0).clamp(80.0, 220.0);
    if matches!(s.ac, Ac::Aac | Ac::Opus | Ac::Mp3) {
        let more: &[i64] = if s.ac == Ac::Aac { &[448, 512] } else { &[] };
        let l: Vec<(i64, String)> = [96, 128, 160, 192, 256, 320].iter().chain(more).map(|k| (*k, format!("{k} kbps"))).collect();
        if let Some(v) = row(ui, "Bitrate", |ui| choose(ui, "sound rate", &(s.akbps as i64), &l, w)) {
            s.akbps = v as f64;
        }
    }
    let l = [
        (0, "Leave as mixed"),
        (-14, "−14 LUFS (YouTube, Spotify)"),
        (-16, "−16 LUFS (podcasts)"),
        (-23, "−23 LUFS (European TV)"),
        (-24, "−24 LUFS (US TV)"),
    ];
    if let Some(v) = row(ui, "Loudness", |ui| choose(ui, "loudness", &(s.lufs.unwrap_or(0.0) as i64), &options(&l), w)) {
        s.lufs = (v != 0).then_some(v as f64);
    }
}
impl App {
    fn ask_export(&mut self, s: Settings) {
        let q = self.seq().clone();
        let dir = self.prefs.export_dir.clone();
        self.work.aside(
            {
                let ext = s.ext.clone();
                move || {
                    let bad = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
                    let mut d = rfd::FileDialog::new().set_title("Export").set_file_name(format!("{}.{ext}", q.name.replace(bad, "-")));
                    if let Some(x) = dir.filter(|x| std::path::Path::new(x).is_dir()) {
                        d = d.set_directory(x);
                    }
                    let f = d.add_filter(ext.to_uppercase(), &[&ext]).ask_save()?;
                    let right = f.extension().is_some_and(|e| e.eq_ignore_ascii_case(&ext));
                    Some(if right { f } else { std::path::PathBuf::from(format!("{}.{ext}", f.display())) })
                }
            },
            move |a, f| {
                if let Some(f) = f {
                    a.prefs.export_dir = f.parent().map(|p| p.to_string_lossy().into_owned());
                    a.prefs.save();
                    a.queue_export(s, f.to_string_lossy().into_owned());
                }
            },
        );
    }
    pub fn queue_export(&mut self, s: Settings, out: String) -> bool {
        let (p, q) = (self.doc.p.clone(), self.seq().clone());
        let (from, to) = span_of(&q, s.range);
        if to <= from {
            self.error("This sequence is empty");
            return false;
        }
        // Everything that will be seen or heard, inside nested sequences too.
        let (mut seen, mut todo) = (vec![q.id.clone()], vec![q.clone()]);
        while let Some(x) = todo.pop() {
            for (_, p) in super::plugins::plugs_in(&x) {
                // One that crashed gets another chance.
                crate::plugs::again(&p.uid);
                if crate::plugs::trouble(&p).is_some() {
                    self.error(format!("The plug-in {} is not installed. Install it, or turn it off before exporting.", p.name));
                    return false;
                }
            }
            for c in x.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.enabled) {
                for e in c.effects.iter().filter(|e| e.enabled && crate::films::is(e)) {
                    if crate::looks::effect(&e.kind).is_none() {
                        let n = crate::films::name(e);
                        self.error(format!("The plug-in {n} on {} is not installed. Install it, or turn it off before exporting.", c.name));
                        return false;
                    }
                    // One that crashed gets another chance.
                    if crate::films::failed(e).is_some() {
                        crate::films::again(e);
                    }
                }
                let Some(m) = p.media_of(c) else { continue };
                if self.offline(&m.id) {
                    self.error(format!("{} is missing. Relink it before exporting.", m.name));
                    return false;
                }
                let t = c.src_in + 0.05;
                if c.matte.as_ref().is_some_and(|x| x.on) && p.matte_at(c, m, t).is_none() {
                    self.error(format!(
                        "{} needs its background removed again before exporting. Open it in the inspector, or turn that off.",
                        c.name
                    ));
                    return false;
                }
                if let Some(s) = m.sequence_id.as_ref().filter(|s| !seen.contains(s)).and_then(|s| p.sequences.get(s)) {
                    seen.push(s.id.clone());
                    todo.push(s.clone());
                }
            }
        }
        if p.media.values().any(|m| !m.path.is_empty() && same_file(&m.path, &out)) {
            self.error("This file is used in the project. Choose another name for the export.");
            return false;
        }
        self.pause();
        let clean = self.program.mix.clean.read().unwrap().clone();
        let name = std::path::Path::new(&out).file_name().map_or(out.clone(), |n| n.to_string_lossy().into_owned());
        let order = Order { project: p, seq: q.id.clone(), from, to, s, out, hw: !self.prefs.no_hw, clean };
        self.exports.list.push(Export { id: crate::model::uid(), name, order, now: Now::Waiting });
        true
    }
    /// One export at a time. They pause while something plays.
    pub fn watch_exports(&mut self) {
        let playing = self.playing();
        let mut news = None;
        let mut busy = false;
        for x in &mut self.exports.list {
            let Now::Running(j, t) = &x.now else { continue };
            j.hold.store(playing, Relaxed);
            let r = j.result.lock().unwrap().take();
            match r {
                None => busy = true,
                Some(Ok(mut r)) => {
                    r.seconds = t.elapsed().as_secs_f64();
                    news = Some(Ok(format!("{} is ready", x.name)));
                    x.now = Now::Done(r);
                }
                Some(Err(e)) => {
                    if e != CANCELED {
                        news = Some(Err(format!("Export failed: {e}")));
                    }
                    x.now = Now::Failed(e);
                }
            }
        }
        match news {
            Some(Ok(t)) => self.done(t),
            Some(Err(t)) => self.error(t),
            None => {}
        }
        if !busy && let Some(x) = self.exports.list.iter_mut().find(|x| matches!(x.now, Now::Waiting)) {
            x.now = Now::Running(start(self.progs.clone(), x.order.clone()), Instant::now());
            busy = true;
        }
        awake(busy);
        if busy {
            self.ctx.request_repaint_after_secs(0.2);
        }
    }
}
fn same_file(a: &str, b: &str) -> bool {
    a == b || std::fs::canonicalize(a).is_ok_and(|a| std::fs::canonicalize(b).is_ok_and(|b| a == b))
}
/// The PC doesn't go to sleep during an export.
fn awake(_on: bool) {
    #[cfg(windows)]
    {
        use std::sync::atomic::AtomicBool;
        use windows_sys::Win32::System::Power::*;
        static WAS: AtomicBool = AtomicBool::new(false);
        if WAS.swap(_on, Relaxed) != _on {
            unsafe { SetThreadExecutionState(if _on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
        }
    }
}
/// In the title of the queue.
pub fn queue_choices(a: &mut App, ui: &mut Ui) {
    let over = |x: &Export| matches!(x.now, Now::Done(_) | Now::Failed(_));
    if a.exports.list.iter().any(over) && link(ui, "Clear finished").clicked() {
        a.exports.list.retain(|x| !over(x));
    }
}
pub fn queue(a: &mut App, ui: &mut Ui) {
    if a.exports.list.is_empty() {
        return empty(ui, "Exports appear here. You can keep editing while they run.");
    }
    let mut again = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            for x in &mut a.exports.list {
                ui.push_id(&x.id, |ui| {
                    Frame::new().fill(RAISE).corner_radius(4).inner_margin(9).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        fonts_for(ui.ctx(), &x.name);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match &x.now {
                                    Now::Running(j, _) => {
                                        if ib(ui, "x", "Cancel", false) {
                                            j.cancel.store(true, Relaxed);
                                        }
                                    }
                                    Now::Waiting => {
                                        if ib(ui, "x", "Cancel", false) {
                                            x.now = Now::Failed(CANCELED.into());
                                        }
                                    }
                                    Now::Done(_) => {
                                        if little(ui, "Show in folder") {
                                            crate::app::show_in_folder(&x.order.out);
                                        }
                                        if !x.order.s.images() && little(ui, "Play") {
                                            crate::app::open_path(&x.order.out);
                                        }
                                    }
                                    Now::Failed(_) => {
                                        if little(ui, "Try again") {
                                            again = Some(x.id.clone());
                                        }
                                    }
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    line(ui, bold(&x.name)).on_hover_text(&x.order.out)
                                });
                            });
                        });
                        match &x.now {
                            Now::Waiting => _ = ui.label(dim("Waiting")),
                            Now::Failed(e) => _ = ui.add(Label::new(RichText::new(e).color(if e == CANCELED { DIM } else { BAD })).wrap()),
                            Now::Done(r) => {
                                let size = if r.size > 0 { bytes(r.size as f64) } else { "Finished".into() };
                                ui.label(dim(format!("{size} in {}", length(r.seconds.ceil()))));
                                if !r.refused.is_empty() {
                                    note(ui, format!("Your graphics chip could not encode this, so {} did it.", plain_name(&r.encoder)))
                                        .on_hover_text(r.refused.join("\n"));
                                }
                            }
                            Now::Running(j, t) => {
                                let (n, all) = (j.done.load(Relaxed) as f32, j.total.load(Relaxed).max(1) as f32);
                                let p = (n / all).clamp(0.0, 1.0);
                                let w = ui.available_width();
                                super::shell::bar(ui, &format!("{:.0}%", p * 100.0), p, w);
                                let sec = t.elapsed().as_secs_f32();
                                let mut s = j.note.lock().unwrap().clone();
                                if s.is_empty() {
                                    s = "Starting".into();
                                }
                                if j.hold.load(Relaxed) {
                                    s += ", waiting for playback to end";
                                } else if n > 1.0 && sec > 1.0 {
                                    s += &format!(", {:.0} fps, {} left", n / sec, length((sec / n * (all - n)) as f64));
                                }
                                ui.label(dim(s));
                            }
                        }
                    });
                });
                ui.add_space(6.0);
            }
        });
    });
    if let Some(x) = again.and_then(|id| a.exports.list.iter_mut().find(|x| x.id == id)) {
        x.now = Now::Waiting;
    }
}
