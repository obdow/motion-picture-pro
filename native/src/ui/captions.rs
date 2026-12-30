//! The Captions workspace: footage edited like a document, the list of captions, and their style.
use super::inspector::{little, little_if, progress, style_rows, tab_bar};
use super::pre::*;
use crate::ai::Helper;
use crate::captions::{Rules, Spoken, group, is_filler, name_speakers, parse_srt, spoken, to_srt};
use crate::looks::LOOKS;
use crate::models::MODELS;
use crate::smart::{plural, speaker_at};
use crate::work::Ask as _;
use crate::work::{Lane, Task};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const LANGS: [(&str, &str); 26] = [
    ("", "Detect automatically"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("pt", "Portuguese"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("vi", "Vietnamese"),
    ("id", "Indonesian"),
    ("th", "Thai"),
    ("sv", "Swedish"),
    ("el", "Greek"),
    ("he", "Hebrew"),
    ("cs", "Czech"),
    ("ro", "Romanian"),
    ("hu", "Hungarian"),
];
const VOICES: [Color32; 6] = [
    Color32::from_rgb(0xf2, 0xc7, 0x44),
    Color32::from_rgb(0x6f, 0xc3, 0xdf),
    Color32::from_rgb(0xe5, 0x8a, 0x7b),
    Color32::from_rgb(0x8f, 0xc9, 0x7f),
    Color32::from_rgb(0xb5, 0x9b, 0xe0),
    Color32::from_rgb(0xe0, 0xa9, 0x4f),
];
/// What stands in the transcript.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Word(usize),
    /// A pause before this word, in seconds.
    Pause(usize, f64),
    /// Somebody else begins to speak with this word.
    Voice(usize, usize),
}
/// Everything that was said, and where it stands in the panel.
struct Flow {
    project: Arc<Project>,
    width: f32,
    words: Arc<Vec<Spoken>>,
    voices: Vec<Option<usize>>,
    parts: Vec<(Part, Rect)>,
    height: f32,
    fillers: Vec<usize>,
    repeats: Vec<usize>,
}
pub struct State {
    list: bool,
    spoken: String,
    /// How many people speak. 0 means that nobody knows.
    count: usize,
    find: String,
    chosen: Option<(usize, usize)>,
    /// The transcript gets the keys.
    active: bool,
    letters: Option<f64>,
    words: Option<f64>,
    names: bool,
    flow: Option<Arc<Flow>>,
    seen: Option<usize>,
}
impl Default for State {
    fn default() -> Self {
        State {
            list: false,
            spoken: String::new(),
            count: 0,
            find: String::new(),
            chosen: None,
            active: false,
            letters: None,
            words: None,
            names: false,
            flow: None,
            seen: None,
        }
    }
}
fn letters_only(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}
const LINE_H: f32 = 23.0;
impl Flow {
    fn new(ui: &Ui, p: &Arc<Project>, width: f32) -> Self {
        let s = p.seq();
        let words = spoken(p, s, None);
        let fps = s.fps.val();
        let voices: Vec<Option<usize>> = words.iter().map(|w| speaker_at(p.media.get(&w.media)?, w.t0, w.t1)).collect();
        let font = FontId::proportional(13.5);
        fonts_for(ui.ctx(), &words.iter().map(|w| w.w.as_str()).collect::<String>());
        let size = |t: &str, f: &FontId| ui.painter().layout_no_wrap(t.into(), f.clone(), INK).size().x;
        let (mut x, mut y) = (0.0, 0.0);
        let mut parts = vec![];
        let mut put = |part, w: f32, x: &mut f32, y: &mut f32| {
            if *x > 0.0 && *x + w > width {
                (*x, *y) = (0.0, *y + LINE_H);
            }
            parts.push((part, Rect::from_min_size(pos2(*x, *y), vec2(w, LINE_H))));
            *x += w;
        };
        for (i, w) in words.iter().enumerate() {
            let before = i.checked_sub(1).map(|b| &words[b]);
            if let Some(v) = voices[i].filter(|_| i == 0 || voices[i - 1] != voices[i]) {
                if i > 0 {
                    (x, y) = (0.0, y + LINE_H + 5.0);
                }
                put(Part::Voice(i, v), width, &mut x, &mut y);
                (x, y) = (0.0, y + LINE_H);
            }
            let gap = before.map_or(0.0, |b| (w.f0 - b.f1) / fps);
            if gap > 1.2 {
                put(Part::Pause(i, gap), size(&format!("{gap:.1} s"), &FontId::proportional(11.0)) + 12.0, &mut x, &mut y);
            }
            put(Part::Word(i), size(&w.w, &font) + 5.0, &mut x, &mut y);
        }
        let same = |i: &usize| {
            let (a, b) = (&words[*i], &words[*i + 1]);
            b.w.chars().count() > 1 && letters_only(&a.w) == letters_only(&b.w) && b.f0 - a.f1 < fps
        };
        Flow {
            project: p.clone(),
            width,
            fillers: (0..words.len()).filter(|i| is_filler(&words[*i].w)).collect(),
            repeats: (0..words.len().saturating_sub(1)).filter(same).collect(),
            words: Arc::new(words),
            voices,
            parts,
            height: y + LINE_H,
        }
    }
    fn at(&self, p: Pos2) -> Option<Part> {
        let i = self.parts.partition_point(|(_, r)| r.bottom() <= p.y || r.top() <= p.y && r.right() <= p.x);
        self.parts.get(i).filter(|(_, r)| r.contains(p)).map(|x| x.0)
    }
}

/// Delete cuts the chosen words. Call before the shortcuts of the app.
pub fn keys(a: &mut App, ctx: &Context) {
    if a.ui.workspace != Workspace::Captions || !a.ui.cap.active || a.ui.cap.chosen.is_none() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let m = egui::Modifiers::NONE;
    if ctx.input_mut(|i| i.consume_key(m, Press::Delete) || i.consume_key(m, Press::Backspace)) {
        cut_chosen(a);
    }
}
fn cut_chosen(a: &mut App) {
    let (Some((x, y)), Some(f)) = (a.ui.cap.chosen.take(), a.ui.cap.flow.clone()) else { return };
    cut(a, &f, (x.min(y)..=x.max(y)).collect());
}
fn cut(a: &mut App, f: &Flow, l: BTreeSet<usize>) {
    a.ui.cap.chosen = None;
    a.edit_seq("Cut words", |s| s.cut_words(&f.words, &l));
}
pub fn panel(a: &mut App, ui: &mut Ui) {
    tab_bar(ui, &mut a.ui.cap.list, &[(false, "Transcript"), (true, "Captions")]);
    let pad = Margin { left: 9, right: 8, top: 4, bottom: 0 };
    Frame::new().inner_margin(pad).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        source(a, ui);
        hr(ui);
        if a.ui.cap.list { list(a, ui) } else { transcript(a, ui) }
    });
}
fn source(a: &mut App, ui: &mut Ui) {
    let now = a.prefs.models.get("speech").cloned().unwrap_or_default();
    let m = MODELS.iter().find(|m| m.id == now).unwrap_or(&MODELS[0]);
    let ready = |id: &str| crate::ai::model(id).is_some();
    let l: Vec<(&str, String)> = MODELS
        .iter()
        .map(|m| {
            (m.id, if m.size == 0.0 || ready(m.id) { m.name.to_string() } else { format!("{} ({:.0} MB download)", m.name, m.size / 1e6) })
        })
        .collect();
    let w = (ui.available_width() - LABEL - 8.0).max(80.0);
    if let Some(v) = row(ui, "Language", |ui| choose(ui, "speech model", &m.id, &l, w)) {
        a.prefs.models.insert("speech".into(), v.into());
        a.prefs.save();
    }
    if m.id == "whisper-small" {
        let l: Vec<(String, String)> = LANGS.iter().map(|l| (l.0.into(), l.1.into())).collect();
        let v = a.ui.cap.spoken.clone();
        if let Some(v) = row(ui, "Spoken", |ui| choose(ui, "spoken", &v, &l, w)) {
            a.ui.cap.spoken = v;
        }
    }
    let s = a.seq().clone();
    let mut ids: Vec<Id> = vec![];
    for c in s.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        if let Some(m) = a.doc.p.media_of(c).filter(|m| !m.path.is_empty() && !ids.contains(&m.id)) {
            ids.push(m.id.clone());
        }
    }
    let new: Vec<Id> = ids.iter().filter(|i| a.doc.p.media[*i].transcript.is_none()).cloned().collect();
    if let Some(t) = a.work.list.iter().find(|t| matches!(t.kind, "asr" | "model")) {
        progress(ui, t);
    } else if m.size > 0.0 && !ready(m.id) {
        if primary(ui, true, "Download speech model").clicked() {
            a.get_model(m);
        }
    } else {
        let again = new.is_empty() && !ids.is_empty();
        if primary(ui, !ids.is_empty(), if again { "Transcribe again" } else { "Transcribe timeline" }).clicked() {
            let lang = if m.id == "whisper-small" { a.ui.cap.spoken.clone() } else { String::new() };
            a.transcribe(if again { ids } else { new }, m.id, &lang);
        }
    }
    note(ui, format!("{} Your audio never leaves this computer.", m.note));
}
fn transcript(a: &mut App, ui: &mut Ui) {
    let width = (ui.available_width() - 12.0).max(60.0);
    let p = a.doc.p.clone();
    let flow = match a.ui.cap.flow.clone().filter(|f| Arc::ptr_eq(&f.project, &p) && f.width == width) {
        Some(f) => f,
        None => {
            let f = Arc::new(Flow::new(ui, &p, width));
            if a.ui.cap.flow.as_ref().is_some_and(|o| o.words.len() != f.words.len()) {
                a.ui.cap.chosen = None;
            }
            a.ui.cap.flow = Some(f.clone());
            f
        }
    };
    let ws = &flow.words;
    if ws.is_empty() {
        let busy = a.work.list.iter().any(|t| t.kind == "asr");
        let t = "Transcribe the timeline to edit it like a document.\nDeleting words cuts the footage behind them.";
        return empty(ui, if busy { "Listening…" } else { t });
    }
    let f = a.playhead() as f64;
    let act = ws.partition_point(|w| w.f0 <= f + 1.0).checked_sub(1);
    let find = a.ui.cap.find.to_lowercase();
    let hit = |w: &Spoken| !find.is_empty() && w.w.to_lowercase().contains(&find);
    let mut go = None;
    let w = ui.available_width();
    let r = ui.add(TextEdit::singleline(&mut a.ui.cap.find).hint_text("Find a word").desired_width(w).margin(Margin::symmetric(8, 4)));
    if r.lost_focus() && ui.input(|i| i.key_pressed(Press::Enter)) {
        let from = act.map_or(0, |i| i + 1);
        go = (from..ws.len()).chain(0..from).find(|i| hit(&ws[*i]));
        r.request_focus();
    }
    let count = |t: &str, n: usize| if n > 0 { format!("{t} ({n})") } else { t.to_string() };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if little_if(ui, a.ui.cap.chosen.is_some(), "Cut selected words") {
            cut_chosen(a);
        }
        for (t, l, what) in [("Remove fillers", &flow.fillers, "filler word"), ("Remove repeats", &flow.repeats, "repeat")] {
            if little_if(ui, !l.is_empty(), &count(t, l.len())) {
                cut(a, &flow, l.iter().copied().collect());
                a.done(format!("Removed {}", plural(l.len(), what)));
            }
        }
    });
    let mut heard: Vec<Id> = vec![];
    ws.iter().for_each(|w| {
        if !heard.contains(&w.media) {
            heard.push(w.media.clone())
        }
    });
    let any = heard.iter().any(|i| p.media.get(i).is_some_and(|m| m.speakers.is_some()));
    ui.horizontal(|ui| {
        if little(ui, if any { "Find speakers again" } else { "Find speakers" }) {
            let n = a.ui.cap.count;
            heard.iter().for_each(|i| a.find_speakers(i, n));
        }
        let l: Vec<(usize, String)> = (0..=6).map(|n| (n, if n == 0 { "Any number".into() } else { plural(n, "speaker") })).collect();
        if let Some(v) = choose(ui, "how many", &a.ui.cap.count, &l, 110.0) {
            a.ui.cap.count = v;
        }
    });
    let below = if a.prefs.closed.iter().any(|c| c == "Create captions") { 34.0 } else { 150.0 };
    let h = (ui.available_height() - below).max(80.0);
    let follow = a.playing() && a.ui.cap.seen != act;
    a.ui.cap.seen = act;
    ScrollArea::vertical().id_salt("words").max_height(h).min_scrolled_height(h).auto_shrink(false).show_viewport(ui, |ui, view| {
        let (r, resp) = ui.allocate_exact_size(vec2(width, flow.height + 6.0), Sense::click_and_drag());
        let o = r.min.to_vec2();
        resp.widget_info(|| {
            let t: Vec<&str> = ws.iter().map(|w| w.w.as_str()).collect();
            WidgetInfo::labeled(Role::Label, true, format!("Transcript: {}", t.join(" ")))
        });
        let under = resp.hover_pos().and_then(|p| flow.at(p - o));
        // Dragging marks a range, also when the mouse is between two words.
        let near = resp.interact_pointer_pos().map(|p| p - o).and_then(|p| {
            let i = flow.parts.partition_point(|(_, r)| r.bottom() <= p.y || r.top() <= p.y && r.right() <= p.x);
            flow.parts[i.min(flow.parts.len() - 1)..]
                .iter()
                .chain(flow.parts.last())
                .find_map(|x| if let Part::Word(i) = x.0 { Some(i) } else { None })
        });
        if ui.input(|i| i.pointer.any_pressed()) {
            a.ui.cap.active = resp.contains_pointer();
        }
        if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(Part::Word(i)) = under {
                let more = ui.input(|i| i.modifiers.shift);
                a.ui.cap.chosen = Some((a.ui.cap.chosen.filter(|_| more).map_or(i, |c| c.0), i));
                if !more {
                    go = Some(i);
                }
            }
        } else if resp.dragged()
            && let (Some(c), Some(i)) = (&mut a.ui.cap.chosen, near)
        {
            c.1 = i;
        }
        if resp.clicked() {
            match under {
                Some(Part::Pause(i, _)) => {
                    let n = (0.15 * a.fps()).round() as i64;
                    let (x, y) = (ws[i - 1].f1.round() as i64 + n, ws[i].f0.round() as i64 - n);
                    a.edit_seq("Cut pause", |s| s.extract(x, y));
                }
                Some(Part::Voice(i, v)) => {
                    let id = ws[i].media.clone();
                    let old = p.media[&id].speakers.as_ref().and_then(|s| s.names.get(v).cloned()).unwrap_or_default();
                    a.rename("Rename speaker", &old, move |a, n| {
                        a.doc.edit("Rename speaker", false, |p| {
                            let s = p.media.get_mut(&id).and_then(|m| Arc::make_mut(m).speakers.as_mut());
                            if let Some(x) = s.and_then(|s| Arc::make_mut(s).names.get_mut(v)) {
                                *x = n;
                            }
                        })
                    });
                }
                _ => {}
            }
        }
        if let Some(Part::Pause(..) | Part::Voice(..)) = under {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let chosen = a.ui.cap.chosen.map(|(x, y)| x.min(y)..=x.max(y));
        let from = flow.parts.partition_point(|x| x.1.bottom() < view.top());
        for (part, q) in flow.parts[from..].iter().take_while(|x| x.1.top() < view.bottom()) {
            let q = q.translate(o);
            let paint = ui.painter();
            match *part {
                Part::Voice(i, v) => {
                    let n = p.media.get(&ws[i].media).and_then(|m| m.speakers.as_ref()?.names.get(v).cloned()).unwrap_or_default();
                    paint.text(q.left_center(), Align2::LEFT_CENTER, n, FontId::proportional(12.0), VOICES[v % 6]);
                }
                Part::Pause(_, sec) => {
                    let hot = under == Some(*part);
                    paint.rect_filled(q.shrink2(vec2(2.0, 3.0)), 3.0, if hot { RAISE2 } else { RAISE });
                    paint.text(q.center(), Align2::CENTER_CENTER, format!("{sec:.1} s"), FontId::proportional(11.0), DIM);
                }
                Part::Word(i) => {
                    let box_ = q.shrink2(vec2(0.0, 2.0));
                    let on = chosen.as_ref().is_some_and(|c| c.contains(&i));
                    if on {
                        paint.rect_filled(box_, 0.0, Color32::from_rgb(0x5d, 0x4c, 0x1c));
                    } else if hit(&ws[i]) {
                        paint.rect_filled(box_, 2.0, Color32::from_rgb(0x2f, 0x52, 0x5e));
                    } else if under == Some(*part) {
                        paint.rect_filled(box_, 2.0, RAISE);
                    }
                    let c = if act == Some(i) {
                        MARK
                    } else if flow.fillers.contains(&i) {
                        DIM
                    } else {
                        INK
                    };
                    paint.text(q.left_center() + vec2(2.5, 0.0), Align2::LEFT_CENTER, &ws[i].w, FontId::proportional(13.5), c);
                }
            }
        }
        let show = go.or(act.filter(|_| follow));
        if let Some((_, q)) = show.and_then(|i| flow.parts.iter().find(|x| x.0 == Part::Word(i))) {
            let out = q.top() < view.top() + 20.0 || q.bottom() > view.bottom() - 20.0;
            if out {
                ui.scroll_to_rect(q.translate(o), Some(Align::Center));
            }
        }
    });
    if let Some(i) = go {
        a.seek(ws[i].f0.round() as i64);
    }
    hr(ui);
    section(a, ui, "Create captions", |_, _| (), |a, ui| make(a, ui, &flow));
}
fn make(a: &mut App, ui: &mut Ui, flow: &Flow) {
    let s = a.seq().clone();
    let tall = s.height > s.width;
    let c = &mut a.ui.cap;
    let mut letters = c.letters.unwrap_or(if tall { 22.0 } else { 42.0 });
    let mut words = c.words.unwrap_or(if tall { 4.0 } else { 12.0 });
    if let Some(v) = sld(ui, "Letters per caption", letters, span(8.0, 90.0).def(42.0)) {
        (letters, c.letters) = (v, Some(v));
    }
    if let Some(v) = sld(ui, "Words per caption", words, span(1.0, 20.0).def(12.0)) {
        (words, c.words) = (v, Some(v));
    }
    let many = flow.voices.iter().flatten().any(|v| *v > 0);
    if many && let Some(v) = row(ui, "Speakers", |ui| toggle(ui, c.names, "Show names when the voice changes")) {
        c.names = v;
    }
    let names = many && c.names;
    if primary(ui, true, "Create captions").clicked() {
        let p = a.doc.p.clone();
        let who = |w: &Spoken| p.media.get(&w.media).and_then(|m| speaker_at(m, w.t0, w.t1)).map_or(-1, |v| v as i64);
        let name =
            |w: &Spoken| p.media[&w.media].speakers.as_ref().and_then(|s| s.names.get(who(w).max(0) as usize).cloned()).unwrap_or_default();
        let o = Rules { chars: letters as usize, words: words as usize, gap: 0.7 };
        let mut g = group(&flow.words, s.fps.val(), o, if many { Some(&who) } else { None });
        if names {
            name_speakers(&mut g, &who, &name);
        }
        let go = move |a: &mut App| {
            a.edit_seq("Create captions", |s| s.write_captions(&g));
            a.done(format!("Created {}", plural(g.len(), "caption")));
            a.ui.cap.list = true;
        };
        match s.captions().map_or(0, |t| t.clips.len()) {
            0 => go(a),
            n => {
                let t = format!(
                    "The {} on the timeline will be replaced, including edits you made to them. You can undo this.",
                    plural(n, "caption")
                );
                a.confirm("Replace existing captions?", &t, "Replace", go)
            }
        }
    }
}
fn list(a: &mut App, ui: &mut Ui) {
    let s = a.seq().clone();
    let clips = s.captions().map_or(vec![], |t| t.clips.clone());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if little(ui, "Add caption") {
            let f = a.playhead();
            match a.edit_seq("Add caption", |s| s.add_caption(f)) {
                Some(id) => a.pick([id]),
                None => a.say("There is already a caption here"),
            }
        }
        if little(ui, "Import SRT") {
            a.import_captions();
        }
        if little_if(ui, !clips.is_empty(), "Export") {
            a.export_captions();
        }
    });
    if clips.is_empty() {
        return empty(ui, "No captions yet");
    }
    let f = a.playhead();
    let now = clips.iter().position(|c| f >= c.start && f < c.end());
    let follow = a.playing() && a.ui.cap.seen != now;
    a.ui.cap.seen = now;
    let width = ui.available_width() - 12.0;
    let field = (width - 84.0 - 42.0).max(60.0);
    let per = (field / 6.6).max(8.0) as usize;
    let text = |c: &Clip| c.text.as_ref().map_or(String::new(), |t| t.text.clone());
    let high = |c: &Clip| text(c).lines().map(|l| l.chars().count().div_ceil(per).max(1)).sum::<usize>().max(1) as f32 * 17.0 + 14.0;
    let mut tops = vec![0.0];
    clips.iter().for_each(|c| tops.push(tops.last().unwrap() + high(c)));
    ScrollArea::vertical().id_salt("captions").auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(*tops.last().unwrap());
        let o = ui.min_rect().min;
        if let Some(i) = now.filter(|_| follow) {
            ui.scroll_to_rect(Rect::from_min_size(o + vec2(0.0, tops[i]), vec2(width, high(&clips[i]))), None);
        }
        let from = tops.partition_point(|t| *t < view.top()).saturating_sub(1);
        for (i, c) in clips.iter().enumerate().skip(from).take_while(|(i, _)| tops[*i] < view.bottom()) {
            let r = Rect::from_min_size(o + vec2(0.0, tops[i]), vec2(width, high(c)));
            let on = a.ui.sel.contains(&c.id);
            let e = ui.interact(r, ui.scope_id().with(&c.id), Sense::click());
            if on || now == Some(i) || e.hovered() {
                ui.painter().rect_filled(r, 3.0, if on { Color32::from_rgb(0x3d, 0x36, 0x20) } else { RAISE });
            }
            if now == Some(i) {
                ui.painter().rect_filled(r.with_max_x(r.left() + 2.0), 0.0, MARK);
            }
            ui.painter().text(r.min + vec2(6.0, 7.0), Align2::LEFT_TOP, timecode(c.start, s.fps), FontId::proportional(11.0), DIM);
            let mut t = text(c);
            let at = Rect::from_min_size(r.min + vec2(80.0, 3.0), vec2(field, r.height() - 6.0));
            let id = egui::Id::unique(("caption", &c.id));
            // Enter cuts the caption in two at the cursor. Shift+Enter makes a new line.
            if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Press::Enter)) {
                let cursor = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map_or(0, |r| r.primary.index.0);
                let k = t.chars().take(cursor).collect::<String>().split_whitespace().count();
                if let Some(w) = c.words.as_ref().and_then(|w| w.get(k)).filter(|_| k > 0) {
                    let f = c.start + ((w.t0 * s.fps.val()).round() as i64).max(1);
                    a.edit_seq("Split caption", |s| s.split(f, Some(&[c.id.clone()].into())));
                }
            }
            let mut q = ui.new_child(UiBuilder::new().max_rect(at).id_salt(&c.id));
            fonts_for(ui.ctx(), &t);
            let b = TextEdit::multiline(&mut t)
                .id(id)
                .desired_rows(1)
                .desired_width(field)
                .margin(Margin::symmetric(6, 3))
                .font(FontId::proportional(12.5));
            let b = q.add(b);
            if b.gained_focus() || e.clicked() {
                a.pick([c.id.clone()]);
                a.seek(c.start);
            }
            if b.changed() {
                a.tune_seq("Edit caption", |s| s.set_caption_text(&c.id, &t));
            }
            let mut side = ui.new_child(
                UiBuilder::new().max_rect(r.with_min_x(r.right() - 42.0)).layout(Layout::right_to_left(Align::Min)).id_salt((&c.id, 1)),
            );
            side.spacing_mut().item_spacing.x = 0.0;
            if ib(&mut side, "trash", "Delete caption", false) {
                a.edit_seq("Delete caption", |s| s.remove(&[c.id.clone()].into(), false));
            }
            if i + 1 < clips.len() && ib(&mut side, "link", "Join with the next caption", false) {
                a.edit_seq("Join captions", |s| s.join_captions(&c.id));
            }
        }
    });
}
/// The styles that come with the app.
pub static STYLES: LazyLock<Vec<(String, CaptionStyle)>> = LazyLock::new(|| {
    let one = |v: &serde_json::Value| Some((v["name"].as_str()?.to_string(), serde_json::from_value(v["style"].clone()).ok()?));
    LOOKS.looks.captions.iter().filter_map(one).collect()
});
/// A picture of a caption style. It moves while the mouse is on it.
fn style_card(ui: &Ui, r: Rect, name: &str, s: &CaptionStyle, moving: bool) {
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = ((r.width() * ppp).round().max(8.0) as u32, (r.height() * ppp).round().max(8.0) as u32);
    let id = egui::Id::unique(("caption card", name, w, h));
    let draw = |s: &CaptionStyle, sec: f64, dur: f64| {
        let words = [("Say", 0.25), ("it", 0.7), ("loud", 1.05)].map(|(w, t0)| Word { w: w.into(), t0, t1: t0 + 0.35 });
        let k = (h as f64 * 0.42 / s.text.size).min(w as f64 * 0.3 / s.text.size);
        let mut p = tiny_skia::Pixmap::new(w, h).unwrap();
        crate::paint::caption(&mut p.as_mut(), s, "Say it loud", Some(&words), w as f64 / k, h as f64 / k, k, sec, dur);
        egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], p.data())
    };
    let wide = |s: &CaptionStyle| {
        let mut s = CaptionStyle { pos_y: 50.0, ..s.clone() };
        s.text.max_width = 96.0;
        s
    };
    let show = |t: &egui::TextureHandle| {
        ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    };
    let since = id.with("since");
    if moving {
        const ROUND: f64 = 2.0;
        let now = ui.input(|i| i.time);
        let from = ui.data_mut(|d| *d.get_temp_mut_or(since, now));
        let i = draw(&wide(s), (now - from) % (ROUND + 0.25), ROUND);
        let own = egui::Id::unique("caption card that moves");
        let t = ui.data(|d| d.get_temp::<egui::TextureHandle>(own));
        let t = match t {
            Some(mut t) => {
                t.set(i, egui::TextureOptions::LINEAR);
                t
            }
            None => ui.ctx().load_texture("caption card", i, egui::TextureOptions::LINEAR),
        };
        show(&t);
        ui.data_mut(|d| d.insert_temp(own, t));
        ui.ctx().request_repaint_after_secs(1.0 / 40.0);
        return;
    }
    ui.data_mut(|d| d.remove::<f64>(since));
    let tex = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let i = draw(&CaptionStyle { anim: CaptionAnim::None, ..wide(s) }, if s.word_by_word { 1.8 } else { 0.95 }, 9.0);
        let t = ui.ctx().load_texture(name, i, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    show(&tex);
}
pub fn style(a: &mut App, ui: &mut Ui) {
    let s = a.seq().clone();
    let k = s.width.min(s.height) as f64 / 1080.0;
    let mut none = false;
    tab_bar(ui, &mut none, &[(false, "Caption style")]);
    let Some(c) = s.captions().and_then(|t| t.caption.clone()) else {
        empty(ui, "Caption styles appear here once the sequence has captions");
        ui.vertical_centered(|ui| {
            if ui.button("Add a caption track").clicked() {
                a.edit_seq("Add caption track", |s| s.add_track(TrackKind::Caption));
            }
        });
        return;
    };
    let set = |a: &mut App, n: &str, f: &dyn Fn(&mut CaptionStyle)| {
        a.tune_seq(n, |s| {
            let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption);
            if let Some(c) = t.and_then(|t| Arc::make_mut(t).caption.as_mut()) {
                f(c)
            }
        });
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(9, 6)).show(ui, |ui| {
            let w = ((ui.available_width() - 6.0) / 2.0).floor();
            for l in STYLES.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (n, q) in l {
                        let (r, e) = ui.allocate_exact_size(vec2(w, 70.0), Sense::click());
                        ui.painter().rect_filled(r, 3.0, if e.hovered() || e.has_focus() { RAISE2 } else { RAISE });
                        let pic = r.with_max_y(r.bottom() - 19.0).shrink(3.0);
                        ui.painter().rect_filled(pic, 2.0, Color32::from_gray(0x44));
                        style_card(ui, pic, n, q, e.hovered());
                        ui.painter().text(pos2(r.center().x, r.bottom() - 9.5), Align2::CENTER_CENTER, n, FontId::proportional(11.5), INK);
                        e.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Caption style: {n}")));
                        if e.clicked() {
                            a.edit_seq("Caption style", |s| {
                                let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption);
                                if let Some(t) = t {
                                    let mut c = q.clone();
                                    c.text.size = (c.text.size * k).round();
                                    Arc::make_mut(t).caption = Some(c);
                                }
                            });
                        }
                    }
                });
            }
            ui.add_space(4.0);
            section(
                a,
                ui,
                "Placement",
                |_, _| (),
                |a, ui| {
                    if let Some(v) = sld(ui, "Height in frame", c.pos_y, span(3.0, 97.0).def(84.0).unit("%")) {
                        set(a, "Caption position", &|x| x.pos_y = v);
                    }
                },
            );
            section(
                a,
                ui,
                "Spoken word",
                |_, _| (),
                |a, ui| {
                    let l = [
                        (Highlight::None, "None"),
                        (Highlight::Color, "Change color"),
                        (Highlight::Box, "Box behind"),
                        (Highlight::Scale, "Color and grow"),
                    ];
                    if let Some(v) = row(ui, "Highlight", |ui| choose(ui, "highlight", &c.highlight, &options(&l), 150.0)) {
                        set(a, "Highlight", &|x| x.highlight = v);
                    }
                    if c.highlight != Highlight::None
                        && let Some(v) = row(ui, "Highlight color", |ui| color(ui, &c.highlight_color))
                    {
                        set(a, "Highlight color", &|x| x.highlight_color = v.clone());
                    }
                    if let Some(v) = row(ui, "Reveal", |ui| toggle(ui, c.word_by_word, "Show words as they are spoken")) {
                        set(a, "Reveal", &|x| x.word_by_word = v);
                    }
                    let l = [
                        (CaptionAnim::None, "None"),
                        (CaptionAnim::Pop, "Pop"),
                        (CaptionAnim::Fade, "Fade"),
                        (CaptionAnim::Slide, "Slide up"),
                        (CaptionAnim::Bounce, "Bounce"),
                    ];
                    if let Some(v) = row(ui, "Entrance", |ui| choose(ui, "entrance", &c.anim, &options(&l), 150.0)) {
                        set(a, "Entrance", &|x| x.anim = v);
                    }
                    if let Some(v) = row(ui, "Movement", |ui| toggle(ui, c.smooth, "Smooth")) {
                        set(a, "Movement", &|x| x.smooth = v);
                    }
                },
            );
            style_rows(a, ui, &c.text, true, &|a, n, f| set(a, n, &|x| f(&mut x.text)));
        });
    });
}
impl App {
    pub fn transcribe(&mut self, ids: Vec<Id>, model: &'static str, language: &str) {
        let dirs = crate::ai::need(model).and_then(|m| Ok((m, crate::ai::need("vad")?)));
        let (dir, vad) = match dirs {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let vad = std::path::Path::new(&vad).join("silero_vad.onnx").to_string_lossy().into_owned();
        for id in ids {
            let Some(m) = self.doc.p.media.get(&id).cloned() else { continue };
            let j = json!({
                "file": m.path, "stream": m.audio_stream.max(0.0) as u64, "from": 0, "to": m.duration,
                "dir": dir, "model": model, "language": language, "vad": vad,
            });
            let t = Task::new("asr", &format!("Transcribing {}", m.name), Some(id.clone()));
            let ai = self.ai.clone();
            self.work.task(
                t,
                Lane::Heavy,
                move |t| ai.call::<Vec<Word>>(Helper::Speech, "asr", j, t, |_| ()),
                move |a, words| {
                    if words.is_empty() {
                        a.say(format!("No speech was found in {}", m.name));
                    }
                    a.doc.fact(&id, |m| m.transcript = Some(Arc::new(Transcript { model: model.into(), words })));
                    a.doc.dirty = true;
                },
            );
        }
    }
    pub fn import_captions(&mut self) {
        let pick = || rfd::FileDialog::new().set_title("Import captions").add_filter("Captions", &["srt", "vtt"]).ask_file();
        self.work.aside(
            move || pick().map(|f| std::fs::read(f).map_err(|e| e.to_string())),
            |a, r| match r {
                None => {}
                Some(Err(e)) => a.error(format!("The captions could not be read: {e}")),
                Some(Ok(b)) => a.take_captions(&String::from_utf8_lossy(&b)),
            },
        );
    }
    pub fn take_captions(&mut self, t: &str) {
        let l = parse_srt(t);
        if l.is_empty() {
            return self.error("No captions were found in this file");
        }
        self.edit_seq("Import captions", |s| s.import_captions(&l));
        self.done(format!("Imported {}", plural(l.len(), "caption")));
    }
    pub fn export_captions(&mut self) {
        let s = self.seq().clone();
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new().set_title("Export captions").set_file_name(format!("{}.srt", s.name));
                let f = d.add_filter("SubRip", &["srt"]).add_filter("WebVTT", &["vtt"]).ask_save()?;
                let vtt = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("vtt"));
                Some(std::fs::write(f, to_srt(&s, vtt, 0)).map_err(|e| e.to_string()))
            },
            |a, r| match r {
                None => {}
                Some(Ok(())) => a.done("Captions exported"),
                Some(Err(e)) => a.error(format!("The captions could not be saved: {e}")),
            },
        );
    }
}
use egui::text_edit::TextEditState;
