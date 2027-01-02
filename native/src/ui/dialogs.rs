//! Every window that opens on top of the app.
use super::library::facts;
use super::pre::*;
use crate::cmd::COMMANDS;
use crate::library::short;
use crate::masks::mask_name;
use crate::ops::Limits;
use crate::prefs;
use crate::smart::{Follow, Pace, plural, shot_cuts};
use crate::work::Ask as _;
use crate::work::Res;
use std::path::{Path as File, PathBuf};

/// What the buttons at the bottom say. Without `ok` there is only the one that closes.
#[derive(Default)]
pub struct Foot<'a> {
    pub ok: Option<&'a str>,
    pub off: bool,
    pub cancel: Option<&'a str>,
    pub extra: Option<&'a str>,
    /// The extra button throws something away.
    pub danger: bool,
}
#[derive(Default)]
pub struct Out {
    pub ok: bool,
    pub close: bool,
    pub extra: bool,
}
pub fn foot<'a>(ok: &'a str) -> Foot<'a> {
    Foot { ok: Some(ok), cancel: Some("Cancel"), ..Default::default() }
}
pub fn shut<'a>() -> Foot<'a> {
    Foot { cancel: Some("Close"), ..Default::default() }
}
fn fresh_id() -> egui::Id {
    egui::Id::unique("dialog opened")
}
/// Puts the cursor into the first field when a dialog opens, with everything marked.
pub fn first(r: Response) -> Response {
    if r.ctx.data(|d| d.get_temp::<bool>(fresh_id())).unwrap_or(false) {
        r.request_focus();
        if let Some(mut s) = egui::text_edit::TextEditState::load(&r.ctx, r.id) {
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(100_000))));
            s.store(&r.ctx, r.id);
        }
        r.ctx.data_mut(|d| d.insert_temp(fresh_id(), false));
    }
    r
}
/// `quiet` leaves the app behind it usable and visible.
pub fn boxed(ctx: &Context, title: &str, w: f32, quiet: bool, f: Foot, body: impl FnOnce(&mut Ui)) -> Out {
    let id = egui::Id::unique("dialog");
    let now = ctx.cumulative_frame_nr();
    let last = ctx.data(|d| d.get_temp::<(String, u64)>(id));
    if last.is_none_or(|l| l.0 != title || l.1 + 1 < now) {
        ctx.data_mut(|d| d.insert_temp(fresh_id(), true));
        ctx.memory_mut(|m| m.focused().map(|f| m.surrender_focus(f)));
    }
    ctx.data_mut(|d| d.insert_temp(id, (title.to_string(), now)));
    // Enter confirms, unless a button is chosen that it belongs to.
    let typing = ctx.egui_wants_keyboard_input();
    let enter = ctx.input(|i| i.key_pressed(Press::Enter)) && (typing || ctx.memory(|m| m.focused()).is_none());
    let mut out = Out::default();
    let inside = |ui: &mut Ui| {
        ui.set_width(w);
        fonts_for(ui.ctx(), title);
        ui.add(Label::new(bold(title).size(16.0)).wrap());
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        body(ui);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = vec2(12.0, 5.0);
            if let Some(t) = f.extra {
                let t = if f.danger { RichText::new(t).color(BAD) } else { RichText::new(t) };
                out.extra = ui.button(t).clicked();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(t) = f.ok {
                    out.ok = primary(ui, !f.off, t).clicked() || enter && !f.off;
                }
                if let Some(t) = f.cancel {
                    out.close = ui.button(t).clicked();
                }
            });
        });
    };
    let frame = Frame::new().fill(PANEL).stroke(Stroke::new(1.0, Color32::from_gray(0x4a))).corner_radius(6).inner_margin(18);
    if quiet {
        egui::Area::new(id.with("float"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_TOP, vec2(-24.0, 60.0))
            .show(ctx, |ui| frame.show(ui, |ui| inside(ui)));
        out.close |= ctx.input(|i| i.key_pressed(Press::Escape));
    } else {
        let m = egui::Modal::new(id.with("modal")).frame(frame).backdrop_color(Color32::from_black_alpha(130)).show(ctx, |ui| inside(ui));
        out.close |= f.cancel.is_some() && m.should_close();
    }
    out
}
pub fn show(a: &mut App, ctx: &Context) {
    let Some(d) = a.ui.dialog.take() else {
        a.ui.red.clear();
        // What is behind a dialog reacts to clicks only after it was drawn twice without it.
        if a.ui.behind > 0 {
            a.ui.behind -= 1;
            ctx.request_repaint();
        }
        return;
    };
    if !matches!(d, Dialog::Silence { .. } | Dialog::Shots { .. }) {
        a.ui.red.clear();
    }
    a.ui.behind = 2;
    let back = draw(a, ctx, d);
    // The dialog may have opened another one.
    if a.ui.dialog.is_none() {
        a.ui.dialog = back;
    }
    if a.ui.dialog.is_none() {
        ctx.request_repaint();
    }
}
fn para(ui: &mut Ui, t: impl Into<RichText>) {
    ui.add(Label::new(t.into()).wrap());
}
fn field(ui: &mut Ui, v: &mut String, hint: &str) -> Response {
    let w = ui.available_width();
    ui.add(TextEdit::singleline(v).hint_text(hint).desired_width(w).margin(Margin::symmetric(8, 5)))
}
pub fn bytes(n: f64) -> String {
    match n {
        n if n < 1e6 => format!("{:.0} KB", n / 1e3),
        n if n < 1e9 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.2} GB", n / 1e9),
    }
}
fn short_num(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').into()
}
const RATES: [(u32, u32, &str); 10] = [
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
];
const SIZES: [(&str, f64, f64); 10] = [
    ("1080p landscape", 1920.0, 1080.0),
    ("4K landscape", 3840.0, 2160.0),
    ("1440p landscape", 2560.0, 1440.0),
    ("720p landscape", 1280.0, 720.0),
    ("Vertical 9:16", 1080.0, 1920.0),
    ("Vertical 4K", 2160.0, 3840.0),
    ("Square", 1080.0, 1080.0),
    ("Portrait 4:5", 1080.0, 1350.0),
    ("Cinema 2.39:1", 1920.0, 804.0),
    ("Cinema 4K DCI", 4096.0, 2160.0),
];
const CAMERAS: [(InputTransform, &str); 11] = [
    (InputTransform::Auto, "Automatic"),
    (InputTransform::None, "None"),
    (InputTransform::Hlg, "HLG (HDR)"),
    (InputTransform::Pq, "PQ / HDR10"),
    (InputTransform::Slog3, "Sony S-Log3, S-Gamut3.Cine"),
    (InputTransform::Vlog, "Panasonic V-Log"),
    (InputTransform::Clog3, "Canon Log 3"),
    (InputTransform::Logc3, "ARRI LogC3"),
    (InputTransform::AppleLog, "Apple Log"),
    (InputTransform::Dlog, "DJI D-Log"),
    (InputTransform::Flog, "Fujifilm F-Log"),
];
/// Shown once after an update. Written for people who edit videos.
const NEWS: &[(&str, &str)] = &[
    ("Arrange the window your way", "Drag a panel by its title to move or stack it. The Window menu has six layouts, and saves your own."),
    ("Hear about new versions", "The app looks for them once a day, and tells you at the top of the window. Preferences turn it off."),
    ("Rebuilt from the ground up", "Version 2 is a new program, written from scratch. Your projects and settings are as you left them."),
    ("Smoother playback", "The sound sets the pace, so picture and sound stay together even when a section is heavy."),
];

/// Draws a dialog. Gives it back while it stays open.
fn draw(a: &mut App, ctx: &Context, d: Dialog) -> Option<Dialog> {
    match d {
        Dialog::Welcome => return welcome(a, ctx),
        Dialog::News { seen } => {
            let f = Foot { ok: Some("Start editing"), extra: Some("Everything that changed"), ..Default::default() };
            let o = boxed(
                ctx,
                &format!("What's new in version {}", VERSION.rsplit_once('.').map_or(VERSION, |v| v.0)),
                440.0,
                false,
                f,
                |ui| {
                    for (t, d) in NEWS {
                        ui.label(bold(*t));
                        note(ui, *d);
                        ui.add_space(4.0);
                    }
                },
            );
            if o.extra {
                a.open_guide("whats-new");
            }
            if o.ok || ctx.input(|i| i.key_pressed(Press::Escape)) {
                a.prefs.seen = VERSION.into();
                a.prefs.save();
                return (!seen).then_some(Dialog::Welcome);
            }
            return Some(Dialog::News { seen });
        }
        Dialog::Update(o) => {
            let ready = a.update_ready(&o);
            let here = cfg!(windows);
            let f = Foot {
                ok: Some(match (here, ready) {
                    (false, _) => "Open the download page",
                    (_, false) => "Download",
                    _ => "Close and install",
                }),
                cancel: Some("Later"),
                extra: Some("Skip this version"),
                ..Default::default()
            };
            let title = format!("Version {} is {}", o.version, if ready { "ready to install" } else { "available" });
            let r = boxed(ctx, &title, 460.0, false, f, |ui| {
                let size = bytes(o.size as f64);
                para(
                    ui,
                    match (here, ready) {
                        (false, _) => format!("You have version {VERSION}."),
                        (_, false) => format!("You have version {VERSION}. The download is {size}, and you can keep editing meanwhile."),
                        _ => "The app asks about unsaved changes, closes, and starts the installer.".into(),
                    },
                );
                ui.add_space(4.0);
                let tall = (ctx.content_rect().height() - 260.0).clamp(80.0, 320.0);
                ScrollArea::vertical().max_height(tall).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (head, t) in crate::update::plain(&o.notes) {
                        if head { para(ui, bold(t)) } else { _ = note(ui, t) }
                    }
                });
            });
            if r.ok {
                match (here, ready) {
                    (false, _) => crate::app::open_web(crate::update::PAGE),
                    (_, false) => a.get_update(o),
                    _ => a.install_update(),
                }
                return None;
            }
            if r.extra {
                a.skip_update(&o);
                a.say("You won't be told about this version again. Help > Check for updates still finds it.");
                return None;
            }
            return (!r.close).then_some(Dialog::Update(o));
        }
        Dialog::Recover(s) => {
            let f = Foot { ok: Some("Recover"), extra: Some("Start fresh"), ..Default::default() };
            let o = boxed(ctx, "Recover your last session?", 420.0, false, f, |ui| {
                para(
                    ui,
                    format!("{} closed unexpectedly. An autosave of {} from {} is available.", suite::name(), s.name, prefs::date(s.at)),
                )
            });
            if o.ok {
                a.open_file(s.file.clone(), Some(s));
                return None;
            }
            if o.extra {
                prefs::autosave_done();
                return Some(Dialog::Welcome);
            }
            return Some(Dialog::Recover(s));
        }
        Dialog::Autosaves(l) => {
            let mut open = None;
            let o = boxed(ctx, "Open an autosave", 420.0, false, shut(), |ui| {
                note(
                    ui,
                    format!("{} keeps the last 20 versions of every project. Opening one does not change your saved file.", suite::name()),
                );
                if l.is_empty() {
                    empty(ui, "There are no autosaves yet");
                }
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for s in &l {
                        let name = if s.name.is_empty() { prefs::date(s.at) } else { format!("{}, {}", s.name, prefs::date(s.at)) };
                        if ui.add(Button::new(name).min_size(vec2(400.0, 24.0))).clicked() {
                            open = Some(s.clone());
                        }
                    }
                });
            });
            if let Some(s) = open {
                a.guard(move |a| a.open_file(s.file.clone(), Some(s)));
                return None;
            }
            return (!o.close).then_some(Dialog::Autosaves(l));
        }
        Dialog::Confirm { title, body, ok, then } => {
            let o = boxed(ctx, &title, 420.0, false, foot(&ok), |ui| para(ui, &body));
            if o.ok {
                then(a, ());
            } else if !o.close {
                return Some(Dialog::Confirm { title, body, ok, then });
            }
        }
        Dialog::Unsaved(then) => {
            let f = Foot { extra: Some("Discard changes"), danger: true, ..foot("Save") };
            let o = boxed(ctx, &format!("Save changes to {}?", a.doc.p.name), 440.0, false, f, |ui| {
                para(ui, "Your edits since the last save will be lost if you discard them.")
            });
            if o.ok {
                a.save(false, then);
            } else if o.extra {
                a.doc.dirty = false;
                prefs::autosave_done();
                then(a);
            } else if !o.close {
                return Some(Dialog::Unsaved(then));
            }
        }
        Dialog::Match { media, then } => {
            let s = a.seq().clone();
            let f = Foot { ok: Some("Match clip"), extra: Some("Keep sequence settings"), ..Default::default() };
            let o = boxed(ctx, "Match the sequence to this clip?", 460.0, false, f, |ui| {
                let (m, fps) = (&media, short_num(media.fps.snap().val()));
                para(
                    ui,
                    format!(
                        "{} is {} × {} at {fps} fps. The sequence is {} × {} at {} fps.",
                        m.name,
                        m.width,
                        m.height,
                        s.width,
                        s.height,
                        short_num(s.fps.val())
                    ),
                )
            });
            if !o.ok && !o.extra {
                return Some(Dialog::Match { media, then });
            }
            then(a, o.ok);
        }
        Dialog::Rename { title, mut value, then } => {
            let f = Foot { off: value.trim().is_empty(), ..foot("Save") };
            let o = boxed(ctx, &title, 420.0, false, f, |ui| _ = first(field(ui, &mut value, "")));
            if o.ok {
                then(a, value.trim().into());
            } else if !o.close {
                return Some(Dialog::Rename { title, value, then });
            }
        }
        Dialog::Sequence(f) => return sequence(a, ctx, f),
        Dialog::Speed { mut v, mut ripple } => {
            let c = a.first(None);
            let o = boxed(ctx, "Clip speed", 420.0, false, foot("Change speed"), |ui| {
                if let Some(n) = sld(ui, "Speed", v, span(10.0, 800.0).def(100.0).unit("%").log()) {
                    v = n;
                }
                if let Some(c) = &c {
                    let n = c.dur as f64 * c.speed.num().unwrap_or(1.0) * 100.0 / v;
                    note(ui, format!("New length: {}", timecode(n.round() as i64, a.seq().fps)));
                }
                ripple = row(ui, "Later clips", |ui| toggle(ui, ripple, "Move to make room")).unwrap_or(ripple);
            });
            if o.ok {
                let (lim, ids) = (Limits::of(&a.doc.p), a.ui.sel.clone());
                a.edit_seq("Change speed", |s| {
                    for id in &ids {
                        if let Some(c) = s.clip_mut(id).filter(|c| c.speed.animated()) {
                            c.speed = Param::Num(1.0);
                        }
                        s.set_speed(&lim, id, v / 100.0, ripple);
                    }
                });
            } else if !o.close {
                return Some(Dialog::Speed { v, ripple });
            }
        }
        Dialog::Silence { id, mut limit, mut min, mut pad, mut auto, mut found, mut stale } => {
            if stale || found.is_err() {
                let r = a.find_silence(&id, (!auto).then_some(limit), min, pad);
                found = r.map(|(l, used)| {
                    limit = used;
                    l
                });
                stale = false;
                if found.is_err() {
                    ctx.request_repaint_after_secs(0.5);
                }
            }
            let l = found.clone().unwrap_or_default();
            a.ui.red = l.clone();
            let total = l.iter().map(|(a, b)| b - a).sum::<i64>() as f64 / a.fps();
            let ok = format!("Cut {} pauses", l.len());
            let f = Foot { ok: (!l.is_empty()).then_some(&ok), cancel: Some("Cancel"), ..Default::default() };
            let o = boxed(ctx, "Remove silence", 380.0, true, f, |ui| {
                if let Some(v) = row(ui, "Level", |ui| toggle(ui, auto, "Find it automatically")) {
                    (auto, stale) = (v, true);
                }
                if let Some(v) = sld(ui, "Quieter than", limit, span(-70.0, -10.0).unit(" dB")) {
                    (limit, auto, stale) = (v, false, true);
                }
                if let Some(v) = sld(ui, "Longer than", min, span(0.1, 3.0).step(0.05).def(0.5).unit(" s")) {
                    (min, stale) = (v, true);
                }
                if let Some(v) = sld(ui, "Keep around", pad, span(0.0, 0.6).step(0.01).def(0.12).unit(" s")) {
                    (pad, stale) = (v, true);
                }
                match &found {
                    Err(e) => para(ui, RichText::new(e).color(BAD)),
                    Ok(l) if l.is_empty() => para(ui, "No pauses match these settings"),
                    Ok(l) => para(
                        ui,
                        format!(
                            "{} pauses shown in red on the timeline, {total:.1} seconds in all. All unlocked tracks are cut together.",
                            l.len()
                        ),
                    ),
                }
            });
            if o.ok {
                a.remove_ranges("Remove silence", &l);
                a.done(format!("Removed {} pauses, {total:.1} seconds", l.len()));
            }
            if o.ok || o.close {
                a.ui.red.clear();
                return None;
            }
            return Some(Dialog::Silence { id, limit, min, pad, auto, found, stale });
        }
        Dialog::Stabilize { id, mut smooth, mut zoom } => {
            let o = boxed(ctx, "Stabilize clip", 420.0, false, foot("Stabilize"), |ui| {
                smooth = sld(ui, "Smoothness", smooth, span(3.0, 60.0).def(18.0)).unwrap_or(smooth);
                zoom = row(ui, "Edges", |ui| toggle(ui, zoom, "Zoom in slightly to hide black edges")).unwrap_or(zoom);
                note(ui, "Runs in the background and replaces this clip when it finishes. Your original file is not changed.");
            });
            if o.ok {
                a.stabilize(id, smooth as i64, zoom);
            } else if !o.close {
                return Some(Dialog::Stabilize { id, smooth, zoom });
            }
        }
        Dialog::Shots { id, mut sens, mut min } => {
            let Some(c) = a.seq().clip(&id).cloned() else { return None };
            let Some(m) = a.doc.p.media_of(&c).cloned() else { return None };
            a.watch(&m);
            let found = a.scenes.get(&m.id).cloned();
            let l = found.iter().flatten().next().map_or(vec![], |l| shot_cuts(&c, l, 34.0 * 0.12f64.powf(sens / 100.0), min, a.fps()));
            let w = ((2.0 / a.ui.zoom) as i64).max(1);
            a.ui.red = l.iter().map(|f| (*f, f + w)).collect();
            let ok = format!("Split into {} shots", l.len() + 1);
            let f = Foot {
                ok: (!l.is_empty()).then_some(&ok),
                cancel: Some("Cancel"),
                extra: (!l.is_empty()).then_some("Add markers instead"),
                ..Default::default()
            };
            let o = boxed(ctx, "Find shots", 380.0, true, f, |ui| {
                sens = sld(ui, "Sensitivity", sens, span(0.0, 100.0).def(60.0)).unwrap_or(sens);
                min = sld(ui, "Shortest shot", min, span(0.1, 5.0).step(0.1).def(0.4).unit(" s")).unwrap_or(min);
                match &found {
                    None => para(ui, "Watching the clip for cuts…"),
                    Some(Err(e)) => para(ui, RichText::new(e).color(BAD)),
                    Some(Ok(_)) if l.is_empty() => para(ui, "No cuts found. Raise the sensitivity to look for softer changes."),
                    Some(Ok(_)) => para(ui, format!("{}, shown in red on the timeline", plural(l.len(), "cut"))),
                }
            });
            if o.ok || o.extra {
                a.apply_shots(&id, &l, o.ok);
            } else if !o.close {
                return Some(Dialog::Shots { id, sens, min });
            }
            a.ui.red.clear();
        }
        Dialog::Reframe { id, mut shape, mut follow, mut pace } => {
            const L: [(&str, &str, u32, u32); 4] = [
                ("9x16", "Vertical 9:16", 1080, 1920),
                ("1x1", "Square 1:1", 1080, 1080),
                ("4x5", "Portrait 4:5", 1080, 1350),
                ("16x9", "Landscape 16:9", 1920, 1080),
            ];
            let one = id.is_some();
            let o = boxed(
                ctx,
                if one { "Follow the subject" } else { "Auto reframe" },
                430.0,
                false,
                foot(if one { "Follow" } else { "Create reframed copy" }),
                |ui| {
                    if !one {
                        let l: Vec<(usize, String)> = L.iter().enumerate().map(|(i, l)| (i, l.1.to_string())).collect();
                        shape = row(ui, "Shape", |ui| choose(ui, "shape", &shape, &l, 220.0)).unwrap_or(shape);
                    }
                    let l = [
                        (Follow::Auto, "Faces, or movement if there are none"),
                        (Follow::Faces, "Faces only"),
                        (Follow::Action, "Movement only"),
                    ];
                    follow = row(ui, "Follow", |ui| choose(ui, "follow", &follow, &options(&l), 270.0)).unwrap_or(follow);
                    let l = [(Pace::Calm, "Calm"), (Pace::Normal, "Normal"), (Pace::Quick, "Quick")];
                    pace = row(ui, "Camera", |ui| seg(ui, pace, &l)).unwrap_or(pace);
                    note(
                        ui,
                        format!(
                            "{} The result is ordinary keyframes, so you can adjust any of it afterwards.",
                            if one {
                                "This clip is scaled to fill the frame and its position is animated."
                            } else {
                                "Your original sequence is not changed."
                            }
                        ),
                    );
                },
            );
            if o.ok {
                a.auto_reframe((L[shape].2, L[shape].3, L[shape].0), follow, pace, id);
            } else if !o.close {
                return Some(Dialog::Reframe { id, shape, follow, pace });
            }
        }
        Dialog::Faces { id, mut how } => {
            let o = boxed(ctx, "Find faces", 430.0, false, foot("Find faces"), |ui| {
                let l = [(Some("blur"), "Blur them"), (Some("pixel"), "Pixelate them"), (None, "Only make masks")];
                how = row(ui, "Then", |ui| seg(ui, how, &l)).unwrap_or(how);
                note(
                    ui,
                    "Finds each face, follows it, and makes a mask you can adjust. Faces that are turned away, very small or covered can be missed. If someone must not be recognized, check every moment yourself before you share the video.",
                );
            });
            if o.ok {
                a.hide_faces(id, how);
            } else if !o.close {
                return Some(Dialog::Faces { id, how });
            }
        }
        Dialog::Matte { id, mut best } => {
            let Some(c) = a.seq().clip(&id).cloned() else { return None };
            let sec = c.source_span(a.fps());
            let o = boxed(ctx, "Remove background", 430.0, false, foot("Remove background"), |ui| {
                best = row(ui, "Quality", |ui| seg(ui, best, &[(false, "Faster"), (true, "Finer edges")])).unwrap_or(best);
                note(
                    ui,
                    format!(
                        "Finds the person in {sec:.1} seconds of video and cuts them out, without a green screen. It works best on people from the waist up. This runs in the background and can take several times longer than the clip.{}",
                        if sec > 60.0 { " Trimming the clip first saves a lot of time." } else { "" }
                    ),
                );
            });
            if o.ok {
                a.make_matte(id, best);
            } else if !o.close {
                return Some(Dialog::Matte { id, best });
            }
        }
        Dialog::Erase { id, mut masks, mut best, mut grow } => {
            let Some(c) = a.seq().clip(&id).cloned() else { return None };
            let sec = c.source_span(a.fps());
            let l: Vec<&Mask> = c.masks.iter().filter(|m| !matches!(m.kind, MaskKind::Color | MaskKind::Luma)).collect();
            let f = Foot { off: masks.is_empty(), ..foot("Erase") };
            let o = boxed(ctx, "Erase object", 430.0, false, f, |ui| {
                if l.len() > 1 {
                    for (i, m) in l.iter().enumerate() {
                        let on = masks.contains(&m.id);
                        if let Some(v) = row(ui, if i == 0 { "Erase" } else { "" }, |ui| toggle(ui, on, &mask_name(&c, m))) {
                            if v { masks.push(m.id.clone()) } else { masks.retain(|x| *x != m.id) }
                        }
                    }
                }
                best = row(ui, "Quality", |ui| seg(ui, best, &[(false, "Fast"), (true, "Best")])).unwrap_or(best);
                grow = sld(ui, "Extra edge", grow, span(2.0, 60.0).def(14.0)).unwrap_or(grow);
                note(
                    ui,
                    format!(
                        "Fills {sec:.1} seconds with the real background from other moments in the clip. What the camera never saw is painted in."
                    ),
                );
                note(
                    ui,
                    "Works best when the camera is steady and the object moves. Select its shadow and anything it carries too, each with its own mask, or they stay behind. Your original file is never changed.",
                );
            });
            if o.ok {
                a.erase_object(id, masks, best, grow);
            } else if !o.close {
                return Some(Dialog::Erase { id, masks, best, grow });
            }
        }
        Dialog::Switch { mut listen, mut min, mut map } => {
            let Some(x) = a.multicam() else {
                let o = boxed(ctx, "Switch angles by speaker", 400.0, false, shut(), |ui| {
                    para(ui, "Move the playhead over a multicam clip first.")
                });
                return (!o.close).then_some(Dialog::Switch { listen, min, map });
            };
            let m = x.sound(listen).and_then(|c| a.doc.p.media_of(c)).cloned();
            let sp = m.as_ref().and_then(|m| m.speakers.clone()).filter(|s| !s.names.is_empty());
            let busy = a.work.list.iter().any(|t| t.kind == "asr");
            let mut find = false;
            let f = Foot { ok: sp.as_ref().map(|_| "Cut the angles"), cancel: Some("Cancel"), ..Default::default() };
            let o = boxed(ctx, "Switch angles by speaker", 420.0, false, f, |ui| {
                let l: Vec<(usize, String)> = x.names.iter().cloned().enumerate().collect();
                listen = row(ui, "Listen to", |ui| choose(ui, "listen", &listen, &l, 240.0)).unwrap_or(listen);
                let Some(sp) = &sp else {
                    find = primary(ui, !busy && m.is_some(), if busy { "Listening…" } else { "Find speakers" }).clicked();
                    return;
                };
                for i in map.len()..sp.names.len() {
                    map.push(if i < x.names.len() { i } else { 0 });
                }
                let l: Vec<(usize, String)> = x.names.iter().enumerate().map(|(i, n)| (i, format!("Show {n}"))).collect();
                for (i, n) in sp.names.iter().enumerate() {
                    map[i] = row(ui, n, |ui| choose(ui, ("speaker", i), &map[i], &l, 240.0)).unwrap_or(map[i]);
                }
                min = sld(ui, "Shortest shot", min, span(0.5, 8.0).step(0.1).def(1.5).unit(" s")).unwrap_or(min);
                note(ui, "Replaces the angle choices in this clip. You can still change any cut by hand.");
            });
            if find {
                a.find_speakers(&m.unwrap().id, 0);
            }
            if o.ok {
                a.switch_by_speaker(&map, listen, min);
            } else if !o.close {
                return Some(Dialog::Switch { listen, min, map });
            }
        }
        Dialog::Beat { mut every } => {
            let there = !super::timeline::beats(&a.doc.p, a.seq()).is_empty();
            let n = a.sel_of(TrackKind::Video).len();
            let ok = format!("Arrange {n} clips");
            let f = Foot { ok: there.then_some(&ok), cancel: Some("Cancel"), ..Default::default() };
            let o = boxed(ctx, "Cut to the beat", 420.0, false, f, |ui| {
                if !there {
                    return para(ui, "Find the beat first: right-click the music clip on the timeline and choose Find the beat.");
                }
                every = row(ui, "Cut every", |ui| seg(ui, every, &[(1, "Beat"), (2, "2 beats"), (4, "4 beats"), (8, "8 beats")]))
                    .unwrap_or(every);
                note(ui, "Trims the selected clips and places them end to end so each cut lands on the music.");
            });
            if o.ok {
                a.cut_to_beat(every);
            } else if !o.close {
                return Some(Dialog::Beat { every });
            }
        }
        Dialog::Attrs(mut w) => {
            let o = boxed(ctx, "Paste attributes", 360.0, false, foot("Paste"), |ui| {
                for (v, l) in [
                    (&mut w.motion, "Position, scale and rotation"),
                    (&mut w.opacity, "Opacity and blend mode"),
                    (&mut w.effects, "Effects"),
                    (&mut w.grade, "Color grade"),
                    (&mut w.masks, "Masks"),
                    (&mut w.audio, "Volume and audio effects"),
                ] {
                    *v = toggle(ui, *v, l).unwrap_or(*v);
                }
            });
            if o.ok {
                a.paste_attrs(w);
            } else if !o.close {
                return Some(Dialog::Attrs(w));
            }
        }
        Dialog::Marker(mut m) => {
            let f = Foot { extra: Some("Delete marker"), danger: true, ..foot("Save") };
            let o = boxed(ctx, "Marker", 420.0, false, f, |ui| {
                row(ui, "Name", |ui| first(field(ui, &mut m.name, "Chapter or note")));
                let l = [("#f2c744", "Yellow"), ("#d6483c", "Red"), ("#57a567", "Green"), ("#5a8fd6", "Blue"), ("#a06cc0", "Purple")];
                let now = m.color.clone();
                if let Some(c) = row(ui, "Color", |ui| seg(ui, now.as_str(), &l).map(String::from)) {
                    m.color = c;
                }
            });
            if o.ok || o.extra {
                a.edit_seq(if o.ok { "Edit marker" } else { "Delete marker" }, |s| match s.markers.iter().position(|x| x.id == m.id) {
                    Some(i) if o.ok => (s.markers[i].name, s.markers[i].color) = (m.name, m.color),
                    Some(i) => _ = s.markers.remove(i),
                    None => {}
                });
            } else if !o.close {
                return Some(Dialog::Marker(m));
            }
        }
        Dialog::GoTo(mut t) => {
            let (fps, now) = (a.seq().fps, a.playhead());
            if t.is_empty() {
                t = timecode(now, fps);
            }
            let o = boxed(ctx, "Go to timecode", 360.0, false, foot("Go"), |ui| {
                first(field(ui, &mut t, ""));
                note(ui, "Type 1:10:00, or +24 to move ahead 24 frames.");
            });
            if o.ok {
                if let Some(f) = crate::time::parse_timecode(&t, fps, now) {
                    a.seek(f);
                }
            } else if !o.close {
                return Some(Dialog::GoTo(t));
            }
        }
        Dialog::Relink { busy } => return relink(a, ctx, busy),
        Dialog::Interpret { ids, transform, lut, fps } => return interpret(a, ctx, ids, transform, lut, fps),
        Dialog::Details(id) => {
            let m = a.doc.p.media.get(&id)?.clone();
            let o = boxed(ctx, &m.name, 520.0, false, shut(), |ui| {
                let mut l = facts(&a.doc.p, &m);
                if m.size > 0.0 {
                    l.push(("Size", bytes(m.size)));
                }
                for (k, v) in l {
                    ui.horizontal_top(|ui| {
                        label(ui, k, 90.0);
                        ui.add(Label::new(v).wrap().selectable(true));
                    });
                }
            });
            return (!o.close).then_some(Dialog::Details(id));
        }
        Dialog::Template { mut name, mut kind } => {
            use crate::share::Part;
            let f = Foot { off: name.trim().is_empty(), ..foot("Save template") };
            let has = a.seq().captions().is_some();
            let o = boxed(ctx, "Save as template", 460.0, false, f, |ui| {
                row(ui, "Name", |ui| first(field(ui, &mut name, "")));
                let mut l = vec![
                    (Part::Clips, "The selected clips, with their timing"),
                    (Part::Effects, "Only the effects, color and audio settings"),
                ];
                if has {
                    l.push((Part::Captions, "The caption style"));
                }
                row(ui, "Save", |ui| {
                    if let Some(k) = choose(ui, "template kind", &kind, &options(&l), 300.0) {
                        kind = k;
                    }
                });
                note(
                    ui,
                    "Templates are available in every project on this computer. Clips made from footage still need the original files.",
                );
            });
            if o.ok {
                a.save_template(name.trim(), kind);
                return None;
            }
            return (!o.close).then_some(Dialog::Template { name, kind });
        }
        Dialog::Collect { mut used } => {
            let o = boxed(ctx, "Collect project files", 460.0, false, foot("Choose folder…"), |ui| {
                row(ui, "Include", |ui| {
                    if let Some(v) =
                        choose(ui, "collect", &used, &options(&[(true, "Media used in sequences"), (false, "Everything imported")]), 240.0)
                    {
                        used = v;
                    }
                });
                note(
                    ui,
                    "Copies this project and its footage into one folder, for backup or to move to another computer. Your originals stay where they are.",
                );
            });
            if o.ok {
                a.collect(used);
                return None;
            }
            return (!o.close).then_some(Dialog::Collect { used });
        }
        Dialog::Report { title, lines, skip_title, skip, show } => {
            let f = Foot { extra: show.is_some().then_some("Show in folder"), ..shut() };
            let o = boxed(ctx, &title, 480.0, false, f, |ui| {
                lines.iter().for_each(|l| para(ui, l));
                if !skip.is_empty() {
                    note(ui, format!("{skip_title}:"));
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| skip.iter().for_each(|l| _ = note(ui, format!("•  {l}"))));
                }
            });
            if let Some(f) = show.as_ref().filter(|_| o.extra) {
                show_in_folder(f);
            }
            return (!o.close).then_some(Dialog::Report { title, lines, skip_title, skip, show });
        }
        Dialog::Shortcuts { find, wait } => return keys(a, ctx, find, wait),
        Dialog::Plugins(s) => return super::plugins::shop(a, ctx, s).map(Dialog::Plugins),
        Dialog::Prefs { cache } => return settings(a, ctx, cache),
        Dialog::History => {
            let mut go: Option<i64> = None;
            let o = boxed(ctx, "History", 360.0, false, shut(), |ui| {
                ScrollArea::vertical().max_height(420.0).stick_to_bottom(true).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let n = a.doc.past.len();
                    let mut line = |ui: &mut Ui, t: &str, steps: i64| {
                        let c = if steps > 0 { DIM } else { INK };
                        let b = Button::selectable(steps == 0, RichText::new(t).color(c)).min_size(vec2(340.0, 22.0));
                        if ui.add(b).clicked() {
                            go = Some(steps);
                        }
                    };
                    line(ui, "Opened", -(n as i64));
                    a.doc.past.iter().enumerate().for_each(|(i, s)| line(ui, &s.label, i as i64 + 1 - n as i64));
                    a.doc.future.iter().rev().enumerate().for_each(|(i, s)| line(ui, &s.label, i as i64 + 1));
                });
            });
            if let Some(n) = go {
                (0..n.abs()).for_each(|_| if n < 0 { a.undo() } else { a.redo() });
            }
            return (!o.close).then_some(Dialog::History);
        }
        Dialog::Record => return super::record::draw(a, ctx),
        Dialog::VoiceOver => return super::record::voice(a, ctx),
        Dialog::About => {
            let o = boxed(ctx, suite::name(), 420.0, false, shut(), |ui| {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
                    egui::Image::new(&logo_texture(ui.ctx())).paint_at(ui, r);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        para(ui, format!("Version {VERSION}. A free, open source video editor, licensed under GPL 3.0."));
                        note(ui, "Built with Rust, egui, wgpu and FFmpeg. See THIRD-PARTY.md for licenses.");
                    });
                });
            });
            return (!o.close).then_some(Dialog::About);
        }
    }
    None
}
fn logo_texture(ctx: &Context) -> egui::TextureHandle {
    let id = egui::Id::unique("logo");
    ctx.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let i = logo();
        let i = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        let t = ctx.load_texture("logo", i, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    })
}
fn welcome(a: &mut App, ctx: &Context) -> Option<Dialog> {
    let id = egui::Id::unique("recent projects");
    // Looked up once, because a network drive that is gone can take seconds to answer.
    let recent = ctx.data(|d| d.get_temp::<Arc<Vec<String>>>(id)).unwrap_or_else(|| {
        let l = a.prefs.recent.clone();
        a.work.aside(
            move || l.into_iter().filter(|f| File::new(f).exists()).take(7).collect::<Vec<_>>(),
            move |a, l| a.ctx.data_mut(|d| _ = d.insert_temp(id, Arc::new(l))),
        );
        let l = Arc::new(vec![]);
        ctx.data_mut(|d| d.insert_temp(id, l.clone()));
        l
    });
    let mut out = Some(Dialog::Welcome);
    let frame = Frame::new().fill(PANEL).stroke(Stroke::new(1.0, Color32::from_gray(0x4a))).corner_radius(6).inner_margin(22);
    let m = egui::Modal::new(egui::Id::unique("welcome")).frame(frame).backdrop_color(Color32::from_black_alpha(130)).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(380.0);
                ui.label(bold(if suite::graphics() { "Start a graphic" } else { "Start a project" }).size(17.0));
                ui.add_space(8.0);
                let film = Fps { num: 24000, den: 1001 };
                let l = if suite::graphics() {
                    [
                        ("Full HD", "1920 × 1080, 30 fps", 1920, 1080, Fps { num: 30, den: 1 }),
                        ("Vertical", "1080 × 1920, 30 fps", 1080, 1920, Fps { num: 30, den: 1 }),
                        ("Square", "1080 × 1080, 30 fps", 1080, 1080, Fps { num: 30, den: 1 }),
                        ("4K", "3840 × 2160, 60 fps", 3840, 2160, Fps { num: 60, den: 1 }),
                    ]
                } else {
                    [
                        ("YouTube", "1920 × 1080, 30 fps", 1920, 1080, Fps { num: 30, den: 1 }),
                        ("Shorts and Reels", "1080 × 1920, 30 fps", 1080, 1920, Fps { num: 30, den: 1 }),
                        ("Gameplay", "1920 × 1080, 60 fps", 1920, 1080, Fps { num: 60, den: 1 }),
                        ("Film", "3840 × 2160, 23.976 fps", 3840, 2160, film),
                    ]
                };
                for two in l.chunks(2) {
                    ui.horizontal(|ui| {
                        for (n, t, w, h, fps) in two {
                            let (r, resp) = ui.allocate_exact_size(vec2(184.0, 104.0), Sense::click());
                            let hot = resp.hovered() || resp.has_focus();
                            ui.painter().rect(
                                r,
                                5.0,
                                if hot { RAISE2 } else { RAISE },
                                Stroke::new(1.0, if hot { MARK } else { LINE }),
                                StrokeKind::Inside,
                            );
                            let k = (52.0 / *w as f32).min(40.0 / *h as f32);
                            let c = pos2(r.center().x, r.top() + 34.0);
                            ui.painter().rect_stroke(
                                Rect::from_center_size(c, vec2(*w as f32 * k, *h as f32 * k)),
                                2.0,
                                Stroke::new(1.5, MARK),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                pos2(r.center().x, r.top() + 69.0),
                                Align2::CENTER_CENTER,
                                n,
                                FontId::proportional(13.5),
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                pos2(r.center().x, r.top() + 87.0),
                                Align2::CENTER_CENTER,
                                t,
                                FontId::proportional(11.5),
                                DIM,
                            );
                            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{n}, {t}")));
                            if resp.clicked() {
                                let p = Arc::make_mut(&mut a.doc.p);
                                let s = p.seq_mut();
                                (s.width, s.height, s.fps) = (*w, *h, *fps);
                                s.length = s.length.map(|_| (10.0 * fps.val()).round() as i64);
                                a.doc.dirty = false;
                                out = None;
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                note(
                    ui,
                    if suite::graphics() {
                        "It starts with a length of 10 seconds. Size and length can change at any time."
                    } else {
                        "Sizes can change at any time. The first clip you add can also set them for you."
                    },
                );
            });
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.set_width(240.0);
                ui.label(bold("Recent projects").size(17.0));
                ui.add_space(8.0);
                if recent.is_empty() {
                    note(ui, "Projects you save appear here");
                }
                for f in recent.iter() {
                    let n = short(f);
                    let n = suite::bare(n);
                    fonts_for(ui.ctx(), n);
                    let b = Button::new(n).fill(Color32::TRANSPARENT).truncate().min_size(vec2(236.0, 24.0));
                    if ui.add(b).on_hover_text(f).clicked() {
                        a.open_file(f.clone(), None);
                        out = None;
                    }
                }
                ui.add_space(10.0);
                if ui.add(Button::new("Open project…").min_size(vec2(236.0, 28.0))).clicked() {
                    a.open_project();
                    out = None;
                }
            });
        });
    });
    if m.should_close() {
        out = None;
    }
    if out.is_none() {
        ctx.data_mut(|d| d.remove::<Arc<Vec<String>>>(id));
    }
    out
}
fn sequence(a: &mut App, ctx: &Context, mut f: SeqForm) -> Option<Dialog> {
    let old = f.id.is_some();
    let o = boxed(
        ctx,
        match (f.secs.is_some(), old) {
            (false, true) => "Sequence settings",
            (false, false) => "New sequence",
            (true, true) => "Composition settings",
            _ => "New composition",
        },
        440.0,
        false,
        foot(match (f.secs.is_some(), old) {
            (_, true) => "Save",
            (false, _) => "Create sequence",
            _ => "Create composition",
        }),
        |ui| {
            row(ui, "Name", |ui| first(field(ui, &mut f.name, "")));
            let now = SIZES.iter().position(|s| (s.1, s.2) == (f.w, f.h)).unwrap_or(99);
            let l: Vec<(usize, String)> =
                [(99, "Custom".to_string())].into_iter().chain(SIZES.iter().enumerate().map(|(i, s)| (i, s.0.to_string()))).collect();
            if let Some(i) = row(ui, "Preset", |ui| choose(ui, "size", &now, &l, 180.0))
                && let Some(s) = SIZES.get(i)
            {
                (f.w, f.h) = (s.1, s.2);
            }
            row(ui, "Size", |ui| {
                f.w = number(ui, f.w, span(16.0, 8192.0), 70.0, "Width").unwrap_or(f.w);
                ui.label("×");
                f.h = number(ui, f.h, span(16.0, 8192.0), 70.0, "Height").unwrap_or(f.h);
            });
            let mut l: Vec<(Fps, String)> = RATES.iter().map(|r| (Fps { num: r.0, den: r.1 }, format!("{} fps", r.2))).collect();
            if !l.iter().any(|x| x.0 == f.fps) {
                l.push((f.fps, format!("{} fps", short_num(f.fps.val()))));
            }
            f.fps = row(ui, "Frame rate", |ui| choose(ui, "rate", &f.fps, &l, 180.0)).unwrap_or(f.fps);
            if let Some(s) = f.secs {
                f.secs = row(ui, "Length", |ui| number(ui, s, span(0.04, 36000.0).step(0.01).unit("s"), 90.0, "Length")).or(f.secs);
            }
            if old {
                if let Some(c) = row(ui, "Background", |ui| color(ui, &f.bg)) {
                    f.bg = c;
                }
                f.hdr = row(ui, "Color", |ui| seg(ui, f.hdr, &[(false, "Standard"), (true, "HDR")])).unwrap_or(f.hdr);
                if f.hdr {
                    note(
                        ui,
                        "Keeps bright highlights from HDR and log footage for HDR export. The preview shows a standard-range version. Grades and LUTs made for standard color will look different.",
                    );
                }
            }
        },
    );
    if !o.ok {
        return (!o.close).then_some(Dialog::Sequence(f));
    }
    let even = |v: f64| ((v / 2.0).round() * 2.0).max(16.0) as u32;
    let (w, h) = (even(f.w), even(f.h));
    let name = if f.name.trim().is_empty() {
        if f.secs.is_some() { "Composition" } else { "Sequence" }.to_string()
    } else {
        f.name.trim().to_string()
    };
    let Some(id) = f.id else {
        a.new_seq(match f.secs {
            Some(n) => Sequence::composition(&name, w, h, f.fps, n),
            None => Sequence::new(&name, w, h, f.fps, 3, 3),
        });
        return None;
    };
    let at = a.playhead();
    let k = a.doc.edit(if f.secs.is_some() { "Composition settings" } else { "Sequence settings" }, false, |p| {
        let Some(s) = p.sequences.get_mut(&id).map(Arc::make_mut) else { return 1.0 };
        let k = f.fps.val() / s.fps.val();
        (s.name, s.width, s.height, s.fps, s.bg, s.hdr) = (name.clone(), w, h, f.fps, f.bg.clone(), f.hdr);
        if (k - 1.0).abs() > 1e-6 {
            s.stretch(k);
        }
        if let Some(n) = f.secs {
            // Layers that reached to the end still do.
            let (old, new) = (s.duration(), ((n * f.fps.val()).round() as i64).max(1));
            s.length = Some(new);
            let l: crate::ops::Ids =
                s.clips().filter(|c| c.end() == old && c.start < new && c.kind != ClipKind::Media).map(|c| c.id.clone()).collect();
            s.each_mut(&l, &mut |c: &mut Clip| c.dur = new - c.start);
        }
        for m in p.media.values_mut().filter(|m| m.sequence_id.as_ref() == Some(&id)) {
            let m = Arc::make_mut(m);
            (m.name, m.width, m.height, m.fps) = (name.clone(), w as f64, h as f64, f.fps);
        }
        k
    });
    if a.doc.p.active == id && k != 1.0 {
        a.seek((at as f64 * k).round() as i64);
    }
    None
}
fn relink(a: &mut App, ctx: &Context, busy: bool) -> Option<Dialog> {
    let miss: Vec<Arc<Media>> = a.doc.p.media.values().filter(|m| m.owner.is_none() && a.offline(&m.id)).cloned().collect();
    if miss.is_empty() {
        return None;
    }
    let mut one = None;
    let title = format!("{} file{} missing", miss.len(), if miss.len() == 1 { " is" } else { "s are" });
    let f = Foot {
        ok: Some(if busy { "Searching…" } else { "Search a folder…" }),
        off: busy,
        cancel: Some("Continue without them"),
        ..Default::default()
    };
    let o = boxed(ctx, &title, 560.0, false, f, |ui| {
        para(ui, "They may have been moved or renamed. Choose a folder and every match in it is relinked.");
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for m in &miss {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Locate…").clicked() {
                            one = Some(m.clone());
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            fonts_for(ui.ctx(), &m.name);
                            line(ui, &m.name);
                            line(ui, dim(&m.path).size(11.5));
                        });
                    });
                });
            }
        });
    });
    if let Some(m) = one {
        let t = format!("Find {}", m.name);
        a.work.aside(
            move || rfd::FileDialog::new().set_title(t).ask_file(),
            move |a, f| {
                if let Some(f) = f {
                    a.relink(m.id.clone(), f.to_string_lossy().into_owned());
                }
            },
        );
    }
    if o.ok {
        a.work.aside(
            move || {
                let dir = rfd::FileDialog::new().set_title("Choose a folder to search").ask_folder()?;
                Some((search(&dir, &miss), miss.len()))
            },
            |a, r| {
                if let Some(Dialog::Relink { busy }) = &mut a.ui.dialog {
                    *busy = false;
                }
                let Some((l, all)) = r else { return };
                if l.is_empty() {
                    return a.error("None of the missing files are in that folder");
                }
                a.done(format!("Found {} of {all} files", l.len()));
                l.into_iter().for_each(|(id, f)| a.relink(id, f));
            },
        );
        return Some(Dialog::Relink { busy: true });
    }
    (!o.close).then_some(Dialog::Relink { busy })
}
/// Looks for files by name, also in folders inside the folder.
fn search(dir: &File, l: &[Arc<Media>]) -> Vec<(Id, String)> {
    let mut want: Vec<(String, &Arc<Media>)> = l.iter().map(|m| (short(&m.path).to_lowercase(), m)).collect();
    let (mut out, mut todo) = (vec![], vec![(dir.to_path_buf(), 0)]);
    while let Some((d, deep)) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            // Links could lead in circles.
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && deep < 8 {
                todo.push((e.path(), deep + 1));
            } else if t.is_file() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                want.retain(|(w, m)| {
                    let hit = *w == n;
                    if hit {
                        out.push((m.id.clone(), e.path().to_string_lossy().into_owned()));
                    }
                    !hit
                });
            }
        }
        if want.is_empty() {
            break;
        }
    }
    out
}
fn interpret(
    a: &mut App,
    ctx: &Context,
    ids: Vec<Id>,
    mut transform: InputTransform,
    mut lut: Option<Id>,
    mut fps: Option<Fps>,
) -> Option<Dialog> {
    let m = a.doc.p.media.get(ids.first()?)?.clone();
    let mut load = false;
    let o = boxed(ctx, "Interpret footage", 460.0, false, foot("Apply"), |ui| {
        transform = row(ui, "Camera color", |ui| choose(ui, "camera", &transform, &options(&CAMERAS), 220.0)).unwrap_or(transform);
        let plus: Id = "+".into();
        let mut l: Vec<(Option<Id>, String)> = vec![(None, "None".into())];
        l.extend(a.doc.p.luts.values().map(|q| (Some(q.id.clone()), q.name.clone())));
        l.push((Some(plus.clone()), "Load .cube file…".into()));
        if let Some(v) = row(ui, "Input LUT", |ui| choose(ui, "lut", &lut, &l, 220.0)) {
            if v == Some(plus) { load = true } else { lut = v }
        }
        if m.kind == MediaKind::Video {
            let own = m.fps.val();
            let mut l = vec![(None, format!("Recorded rate ({})", short_num((own * 100.0).round() / 100.0)))];
            let slower = RATES.iter().filter(|r| (r.0 as f64 / r.1 as f64) < own - 1.0);
            l.extend(slower.map(|r| (Some(Fps { num: r.0, den: r.1 }), format!("{} fps (slow motion)", r.2))));
            fps = row(ui, "Play back at", |ui| choose(ui, "conform", &fps, &l, 220.0)).unwrap_or(fps);
        }
        note(
            ui,
            "Camera color converts log or HDR footage to a normal picture before your grade. Automatic handles iPhone and other tagged HDR clips.",
        );
    });
    if load {
        a.load_lut(|a, id| {
            if let Some(Dialog::Interpret { lut, .. }) = &mut a.ui.dialog {
                *lut = Some(id);
            }
        });
    }
    if o.ok {
        a.doc.edit("Interpret footage", false, |p| {
            for i in &ids {
                if let Some(q) = p.media.get_mut(i).map(Arc::make_mut) {
                    (q.input_transform, q.input_lut) = (transform, lut.clone());
                }
            }
        });
        if let Some(f) = fps {
            let lim = Limits::of(&a.doc.p);
            let rate = |i: &Id| a.doc.p.media.get(i).map_or(1.0, |m| f.val() / m.fps.val());
            let l: Vec<(Id, f64)> = ids.iter().map(|i| (i.clone(), rate(i))).collect();
            a.edit_seq("Change clip speed to match frame rate", |s| {
                for (i, r) in l {
                    let of = |c: &&Arc<Clip>| c.media_id.as_ref() == Some(&i);
                    let all: Vec<(Id, f64)> = s.clips().filter(of).filter_map(|c| Some((c.id.clone(), c.speed.num()?))).collect();
                    all.into_iter().for_each(|(id, v)| s.set_speed(&lim, &id, v * r, true));
                }
            });
        }
        return None;
    }
    (!o.close).then_some(Dialog::Interpret { ids, transform, lut, fps })
}
fn keys(a: &mut App, ctx: &Context, mut find: String, mut wait: Option<&'static str>) -> Option<Dialog> {
    if let Some(id) = wait {
        // Escape is not a key that can be chosen here: it stops waiting.
        let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Press::Escape));
        let k = crate::cmd::pressed(ctx).into_iter().next();
        if let Some((k, _)) = k.filter(|_| !esc) {
            for c in COMMANDS.iter().filter(|c| c.fits(suite::me())) {
                let old = a.keys_of(c.id);
                let mut new = old.clone();
                if c.id == id {
                    new = vec![k.clone()]
                } else {
                    new.retain(|x| *x != k)
                }
                if new == c.usual() {
                    a.prefs.keys.remove(c.id);
                } else if new != old {
                    a.prefs.keys.insert(c.id.into(), new);
                }
            }
            a.prefs.save();
            wait = None;
        } else if esc {
            wait = None;
        }
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))));
    }
    let o = boxed(ctx, "Keyboard shortcuts", 600.0, false, Foot { extra: Some("Restore defaults"), ..shut() }, |ui| {
        first(field(ui, &mut find, "Search commands"));
        let q = find.to_lowercase();
        ScrollArea::vertical().max_height(420.0).auto_shrink(false).show(ui, |ui| {
            let mut group = "";
            for c in COMMANDS.iter().filter(|c| c.fits(suite::me()) && c.label.to_lowercase().contains(&q)) {
                if c.group != group {
                    group = c.group;
                    ui.add_space(6.0);
                    ui.label(dim(group));
                }
                ui.horizontal(|ui| {
                    ui.label(c.label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.0);
                        let on = wait == Some(c.id);
                        let l = a.keys_of(c.id);
                        let t = if on {
                            "Press keys…".into()
                        } else if l.is_empty() {
                            "None".into()
                        } else {
                            l.join("  or  ")
                        };
                        let b = Button::new(RichText::new(t).color(if on { DARK } else { INK })).fill(if on { MARK } else { RAISE });
                        let r = ui.add(b.min_size(vec2(150.0, 20.0)));
                        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}: {}", c.label, l.join(" or "))));
                        if r.on_hover_text("Click, then press the new keys").clicked() {
                            wait = Some(c.id);
                        }
                    });
                });
            }
        });
    });
    if wait.is_some() {
        // Otherwise Space or Enter would press the button again instead of being the new key.
        ctx.memory_mut(|m| m.focused().map(|f| m.surrender_focus(f)));
    }
    if o.extra {
        a.prefs.keys.clear();
        a.prefs.save();
    }
    (!o.close).then_some(Dialog::Shortcuts { find, wait })
}
/// Files that the app made itself: their names begin with a long number.
fn cached(dir: &File) -> Vec<(PathBuf, u64)> {
    let own = |n: &str| {
        let n = n.strip_prefix("pv2_").unwrap_or(n);
        n.len() > 32 && n.as_bytes()[..32].iter().all(|b| b.is_ascii_hexdigit()) || n.starts_with("thumb_")
    };
    let l = std::fs::read_dir(dir).into_iter().flatten().flatten();
    l.filter(|e| own(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.path(), e.metadata().ok().filter(|m| m.is_file())?.len())))
        .collect()
}
fn settings(a: &mut App, ctx: &Context, mut cache: Option<u64>) -> Option<Dialog> {
    let count = |a: &App| {
        let d = a.prefs.cache();
        a.work.aside(
            move || cached(&d).iter().map(|f| f.1).sum::<u64>(),
            |a, n| {
                if let Some(Dialog::Prefs { cache }) = &mut a.ui.dialog {
                    *cache = Some(n);
                }
            },
        );
    };
    if cache.is_none() {
        cache = Some(u64::MAX);
        count(a);
    }
    let o = boxed(ctx, "Preferences", 520.0, false, shut(), |ui| {
        let tall = (ctx.content_rect().height() - 170.0).max(200.0);
        ScrollArea::vertical().max_height(tall).show(ui, |ui| {
            let set = |a: &mut App, ui: &mut Ui, l: &str, t: &str, f: fn(&mut crate::prefs::Prefs) -> &mut bool| {
                let v = *f(&mut a.prefs);
                if let Some(v) = toggle(ui, v, l) {
                    *f(&mut a.prefs) = v;
                    a.prefs.save();
                    a.update_proxies();
                }
                note(ui, t);
            };
            ui.label(bold("Playback"));
            set(
                a,
                ui,
                "Play smooth stand-ins for heavy clips",
                "Makes a smaller copy of clips that are hard to play. Exports always use the original.",
                |p| &mut p.use_proxies,
            );
            set(a, ui, "Decode with the processor only", "Try this if the picture flickers or stays black.", |p| &mut p.no_hw);
            ui.add_space(6.0);
            ui.label(bold("Updates"));
            set(
                a,
                ui,
                "Look for new versions once a day",
                "The app asks GitHub and tells you at the top of the window. Nothing about you or your projects is sent.",
                |p| &mut p.updates,
            );
            ui.add_space(6.0);
            ui.label(bold("Media cache"));
            let dir = a.prefs.cache();
            let n = cache.filter(|n| *n != u64::MAX).map_or(String::new(), |n| format!("{} in ", bytes(n as f64)));
            note(ui, format!("{n}{}", dir.display()));
            ui.horizontal(|ui| {
                if ui.button("Move cache…").clicked() {
                    a.work.aside(
                        || rfd::FileDialog::new().set_title("Choose where to keep cached media").ask_folder(),
                        move |a, d| {
                            let Some(d) = d else { return };
                            a.prefs.cache_dir = Some(d.join("Motion Picture Pro Cache").to_string_lossy().into_owned());
                            a.prefs.save();
                            a.load_previews();
                            if let Some(Dialog::Prefs { cache }) = &mut a.ui.dialog {
                                *cache = None;
                            }
                            a.done("Cache folder changed. Clips are prepared again the next time a project opens.");
                        },
                    );
                }
                if ui.button("Clear cache").clicked() {
                    a.pause();
                    a.work.aside(
                        move || cached(&dir).iter().for_each(|f| _ = std::fs::remove_file(&f.0)),
                        move |a, ()| {
                            a.load_previews();
                            if let Some(Dialog::Prefs { cache }) = &mut a.ui.dialog {
                                *cache = None;
                            }
                            a.done("Cache cleared. Reopen the project to rebuild sound and proxies.");
                        },
                    );
                }
            });
            ui.add_space(6.0);
            ui.label(bold("Fast export"));
            let id = egui::Id::unique("working encoders");
            let l = ctx.data(|d| d.get_temp::<Option<Vec<String>>>(id)).unwrap_or_else(|| {
                ctx.data_mut(|d| d.insert_temp(id, None::<Vec<String>>));
                let find = || crate::export::working_encoders().iter().map(|e| e.replace('_', " ").to_uppercase()).collect::<Vec<_>>();
                a.work.aside(find, move |a, l| a.ctx.data_mut(|d| _ = d.insert_temp(id, Some(l))));
                None
            });
            note(
                ui,
                match l {
                    None => "Checking the graphics chip…".into(),
                    Some(l) if l.is_empty() => "No hardware encoder found; exports use the processor".into(),
                    Some(l) => l.join(", "),
                },
            );
            ui.add_space(6.0);
            ui.label(bold("Performance"));
            super::perf::rules(a, ui);
        });
    });
    (!o.close).then_some(Dialog::Prefs { cache })
}
impl App {
    /// Adds a color table from a .cube file to the project.
    pub fn load_lut(&mut self, then: impl FnOnce(&mut App, Id) + Send + 'static) {
        self.work.aside(
            || -> Res<Option<Lut>> {
                let Some(f) = rfd::FileDialog::new().set_title("Load LUT").add_filter("Color lookup table", &["cube"]).ask_file() else {
                    return Ok(None);
                };
                let t = std::fs::read(&f).map_err(|e| e.to_string())?;
                let n = f.file_stem().map_or("LUT".into(), |n| n.to_string_lossy().into_owned());
                Lut::parse(&String::from_utf8_lossy(&t), &n).map(Some)
            },
            |a, r| match r {
                Ok(Some(l)) => {
                    let id = l.id.clone();
                    a.doc.edit("Load LUT", false, |p| _ = p.luts.insert(l.id.clone(), Arc::new(l)));
                    then(a, id);
                }
                Ok(None) => {}
                Err(e) => a.error(format!("That LUT could not be used: {e}")),
            },
        );
    }
}
