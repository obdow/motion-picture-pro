//! The panel on the left: media, effects, transitions, titles and templates.
use super::pre::*;
use super::shell::{item, plain};
use crate::looks::{self, LOOKS};
use crate::plugs;
use crate::work::Ask as _;
use crate::work::Task;

pub fn show(a: &mut App, ui: &mut Ui) {
    let l = [
        (Shelf::Media, "Media"),
        (Shelf::Effects, "Effects"),
        (Shelf::Transitions, "Transitions"),
        (Shelf::Titles, "Titles"),
        (Shelf::Templates, "Templates"),
    ];
    if let Some(t) = tabs(ui, a.ui.shelf, &l) {
        a.ui.shelf = t;
    }
    Frame::new().inner_margin(Margin { left: 8, right: 6, top: 0, bottom: 0 }).show(ui, |ui| match a.ui.shelf {
        Shelf::Media => bin(a, ui),
        Shelf::Effects => effects(a, ui),
        Shelf::Transitions => transitions(a, ui),
        Shelf::Titles => titles(a, ui),
        Shelf::Templates => templates(a, ui),
    });
}
/// Names in a row, with a line under the chosen one.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, v: T, l: &[(T, &str)]) -> Option<T> {
    let mut out = None;
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let p = ui.painter().clone();
        let size = |t: &str| p.layout_no_wrap(t.into(), FontId::proportional(12.5), INK).size().x;
        let need: f32 = l.iter().map(|x| size(x.1)).sum();
        let pad = ((w - need) / l.len() as f32).clamp(4.0, 18.0);
        for (k, t) in l {
            let (r, resp) = ui.allocate_exact_size(vec2(size(t) + pad, 27.0), Sense::click());
            let on = *k == v;
            let c = if on || resp.hovered() { Color32::WHITE } else { DIM };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(12.5), c);
            if on {
                ui.painter().rect_filled(r.with_min_y(r.bottom() - 2.0).shrink2(vec2(pad / 2.0 - 1.0, 0.0)), 0.0, MARK);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 2.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
            }
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *t));
            if resp.clicked() && !on {
                out = Some(*k);
            }
        }
    });
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range().expand(10.0), y, Stroke::new(1.0, LINE));
    ui.add_space(6.0);
    out
}
fn search(ui: &mut Ui, t: &mut String, hint: &str, width: f32) {
    ui.add(TextEdit::singleline(t).hint_text(hint).desired_width(width));
}
/// A search field that keeps its text while the panel is open.
fn search_in(ui: &mut Ui, id: &'static str, hint: &str) -> String {
    let id = egui::Id::unique(id);
    let mut t: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let w = ui.available_width() - 10.0;
    search(ui, &mut t, hint, w);
    ui.add_space(4.0);
    ui.data_mut(|d| d.insert_temp(id, t.clone()));
    t.to_lowercase()
}
/// One line of a list: sign, name, and something small on the right.
fn entry(ui: &mut Ui, on: bool, icon: &'static str, name: &str, more: &str, drag: bool) -> Response {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 23.0), if drag { Sense::click_and_drag() } else { Sense::click() });
    if on || resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 3.0, if on { RAISE2 } else { RAISE });
    }
    let mut x = r.left() + 7.0;
    if !icon.is_empty() {
        paint_icon(ui, icon, pos2(x + 6.0, r.center().y), 12.0, DIM);
        x += 19.0;
    }
    let small = FontId::proportional(11.0);
    let m = ui.painter().layout_no_wrap(more.into(), small, DIM);
    let end = r.right() - 7.0 - m.size().x;
    ui.painter().galley(pos2(end, r.center().y - m.size().y / 2.0), m, DIM);
    fonts_for(ui.ctx(), name);
    let g = WidgetText::from(RichText::new(name).size(12.5).color(INK)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (end - x - 6.0).max(10.0),
        Font::Body,
    );
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, INK);
    resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, name));
    resp
}
/// Names with numbers in them in the order that people expect: clip 2 before clip 10.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let cut = |s: &str| {
        let mut l: Vec<(String, u128)> = vec![(String::new(), 0)];
        let mut digits = String::new();
        for c in s.to_lowercase().chars().chain(['\0']) {
            if c.is_ascii_digit() && digits.len() < 30 {
                digits.push(c);
                continue;
            }
            if !digits.is_empty() {
                l.last_mut().unwrap().1 = digits.parse().unwrap_or(0);
                digits.clear();
                l.push((String::new(), 0));
            }
            if c != '\0' {
                l.last_mut().unwrap().0.push(c);
            }
        }
        l
    };
    cut(a).cmp(&cut(b))
}
pub fn icon_of(m: &Media) -> &'static str {
    match m.kind {
        MediaKind::Audio => "audio",
        MediaKind::Image => "image",
        MediaKind::Multicam => "cams",
        _ if m.sequence_id.is_some() => "seq",
        _ => "film",
    }
}
fn bin(a: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if primary(ui, true, "Import").clicked() {
            a.import_dialog(false);
        }
        if ib(ui, "folder", "New folder", false) {
            a.rename("New folder", "Folder", |a, v| {
                a.doc.edit("New folder", false, |p| {
                    if !v.is_empty() && !p.bins.contains(&v) {
                        p.bins.push(v);
                    }
                })
            });
        }
        if ib(ui, "rec", "Record screen, webcam or game", false) {
            a.open_recorder();
        }
        let list = a.ui.list;
        let w = ui.available_width() - 34.0;
        search(ui, &mut a.ui.find, "Search", w);
        if ib(ui, if list { "film" } else { "dots" }, if list { "Show thumbnails" } else { "Show as list" }, false) {
            a.ui.list ^= true;
        }
    });
    ui.add_space(4.0);
    let p = a.doc.p.clone();
    let find = a.ui.find.to_lowercase();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for id in &p.seq_order {
            let Some(s) = p.sequences.get(id) else { continue };
            let fps = format!("{:.2}", s.fps.val());
            let more = format!("{}×{}, {} fps", s.width, s.height, fps.trim_end_matches('0').trim_end_matches('.'));
            let r = entry(ui, *id == p.active, "seq", &s.name, &more, true);
            if r.double_clicked() {
                a.open_seq(id);
            }
            if r.drag_started() && !p.contains(id, &p.active) {
                a.ui.dnd = Some(Dnd::Media(vec![a.seq_as_media(id)]));
            }
            r.context_menu(|ui| {
                if plain(ui, "Open", true) {
                    a.open_seq(id);
                }
                if plain(ui, "Sequence settings…", true) {
                    a.open_seq(id);
                    a.open_sequence(Some(id.clone()));
                }
                for (n, shape) in [
                    ("Duplicate", None),
                    ("Make vertical copy (9:16)", Some((1080, 1920, "9x16"))),
                    ("Make square copy (1:1)", Some((1080, 1080, "1x1"))),
                ] {
                    if plain(ui, n, true) {
                        a.open_seq(id);
                        a.duplicate_seq(shape);
                    }
                }
                ui.separator();
                if plain(ui, "Delete", true) {
                    a.delete_seq(id);
                }
            });
        }
        if entry(ui, false, "plus", "New sequence", "", false).clicked() {
            a.open_sequence(None);
        }
        if find.is_empty() {
            folders(a, ui, &p);
        }
        ui.add_space(6.0);
        let here = |m: &&Arc<Media>| if find.is_empty() { m.bin == a.ui.bin } else { m.name.to_lowercase().contains(&find) };
        let mut l: Vec<Arc<Media>> = p.media.values().filter(here).cloned().collect();
        l.sort_by(|a, b| natural(&a.name, &b.name));
        if l.is_empty() {
            empty(ui, if find.is_empty() { "Drag video, audio or images here,\nor press Import" } else { "No clips match that search" });
        }
        let tasks: Vec<Arc<Task>> = a.work.list.clone();
        let task = |m: &Media| tasks.iter().find(|t| t.media.as_ref() == Some(&m.id)).map(|t| t.progress());
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        if a.ui.list {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, m) in l.iter().enumerate() {
                let off = a.offline(&m.id);
                let more = if off {
                    "File missing".into()
                } else if m.kind == MediaKind::Image {
                    String::new()
                } else {
                    length(p.length(m))
                };
                let r = entry(ui, a.ui.sel_media.contains(&m.id), icon_of(m), &m.name, &more, true);
                handle(a, &r, &l, i);
            }
        } else {
            let w = ui.available_width();
            let n = ((w + 6.0) / 128.0).floor().max(1.0);
            let cw = (w - 6.0 * (n - 1.0)) / n;
            for (y, line) in l.chunks(n as usize).enumerate() {
                ui.horizontal(|ui| {
                    for (x, m) in line.iter().enumerate() {
                        let r = tile(a, ui, m, cw, task(m));
                        handle(a, &r, &l, y * n as usize + x);
                    }
                });
            }
        }
        let rest = ui.available_size();
        if rest.y > 4.0 && ui.allocate_response(rest, Sense::click()).clicked() {
            a.ui.sel_media.clear();
        }
    });
}
fn folders(a: &mut App, ui: &mut Ui, p: &Arc<Project>) {
    if !a.ui.bin.is_empty() {
        ui.add_space(4.0);
        if entry(ui, false, "back", "All media", &a.ui.bin.clone(), false).clicked() {
            a.ui.bin.clear();
        }
        return;
    }
    for b in &p.bins {
        let n = p.media.values().filter(|m| m.bin == *b).count();
        let r = entry(ui, false, "folder", b, &n.to_string(), false);
        if r.double_clicked() {
            a.ui.bin = b.clone();
        }
        // The mouse button belongs to the clip that is being dragged, so only the place counts.
        if matches!(a.ui.dnd, Some(Dnd::Media(_)))
            && let Some(at) = super::windows::carried_to(a, ui)
            && r.rect.contains(at)
        {
            ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
            if super::windows::let_go(a, ui)
                && let Some(Dnd::Media(l)) = a.ui.dnd.take()
            {
                to_folder(a, &l, b);
            }
        }
        r.context_menu(|ui| {
            if plain(ui, "Open", true) {
                a.ui.bin = b.clone();
            }
            if plain(ui, "Delete folder, keep clips", true) {
                a.doc.edit("Delete folder", false, |p| {
                    p.bins.retain(|x| x != b);
                    for m in p.media.values_mut().filter(|m| m.bin == *b) {
                        Arc::make_mut(m).bin.clear();
                    }
                });
            }
        });
    }
}
fn to_folder(a: &mut App, l: &[Id], b: &str) {
    a.doc.edit("Move to folder", false, |p| {
        for i in l {
            if let Some(m) = p.media.get_mut(i) {
                Arc::make_mut(m).bin = b.into();
            }
        }
    });
}
fn tile(a: &mut App, ui: &mut Ui, m: &Arc<Media>, w: f32, task: Option<f32>) -> Response {
    let ph = (w * 9.0 / 16.0).round();
    let (r, resp) = ui.allocate_exact_size(vec2(w, ph + 19.0), Sense::click_and_drag());
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let pic = r.with_max_y(r.top() + ph);
    let on = a.ui.sel_media.contains(&m.id);
    ui.painter().rect_filled(pic, 3.0, Color32::from_gray(0x14));
    let length = a.doc.p.length(m);
    let proxy = a.proxies.get(&m.id).cloned();
    if m.kind == MediaKind::Audio || m.sequence_id.is_some() {
        paint_icon(ui, icon_of(m), pic.center(), 26.0, Color32::from_gray(0x80));
    } else if let Some((t, size)) = a.thumbs.get(m, proxy.as_ref(), length, (length / 3.0).min(1.0), 1e6) {
        let k = (pic.width() / size.x).min(pic.height() / size.y);
        ui.painter().image(
            t,
            Rect::from_center_size(pic.center(), size * k),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    let tag = |right: bool, t: &str, c: Color32| {
        let g = ui.painter().layout_no_wrap(t.into(), FontId::proportional(10.5), c);
        let s = g.size() + vec2(8.0, 2.0);
        let x = if right { pic.right() - s.x - 3.0 } else { pic.left() + 3.0 };
        let b = Rect::from_min_size(pos2(x, pic.bottom() - s.y - 3.0), s);
        ui.painter().rect_filled(b, 2.0, Color32::from_black_alpha(170));
        ui.painter().galley(b.min + vec2(4.0, 1.0), g, c);
    };
    tag(true, &if m.kind == MediaKind::Image { "Image".into() } else { crate::time::length(length) }, Color32::WHITE);
    if a.offline(&m.id) {
        tag(false, "File missing", BAD);
    } else if proxy.is_some() {
        tag(false, "Proxy", MARK);
    }
    if let Some(p) = task {
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(pic.left(), pic.bottom() - 3.0), vec2(pic.width() * p.max(0.03), 3.0)),
            0.0,
            MARK,
        );
    }
    if on || resp.hovered() || resp.has_focus() {
        ui.painter().rect_stroke(pic, 3.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { MARK } else { DIM }), StrokeKind::Inside);
    }
    fonts_for(ui.ctx(), &m.name);
    let c = if on { Color32::WHITE } else { INK };
    let g = WidgetText::from(RichText::new(&m.name).size(11.5).color(c)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        w - 4.0,
        Font::Body,
    );
    ui.painter().galley(pos2(r.left() + 2.0, pic.bottom() + 3.0), g, c);
    resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, &m.name));
    let tip = if proxy.is_some() { format!("{}\nPlaying from a fast proxy; export uses the original", m.name) } else { m.name.clone() };
    resp.on_hover_text(tip)
}
fn handle(a: &mut App, r: &Response, l: &[Arc<Media>], i: usize) {
    let m = &l[i];
    let mods = r.ctx.input(|i| i.modifiers);
    if r.clicked() {
        a.ui.focus = Focus::Bin;
        let last = a.ui.last_media.as_ref().and_then(|x| l.iter().position(|m| m.id == *x));
        if let Some(j) = last.filter(|_| mods.shift) {
            a.ui.sel_media = l[i.min(j)..=i.max(j)].iter().map(|m| m.id.clone()).collect();
        } else {
            if !mods.command {
                a.ui.sel_media = [m.id.clone()].into();
            } else if !a.ui.sel_media.remove(&m.id) {
                a.ui.sel_media.insert(m.id.clone());
            }
            a.ui.last_media = Some(m.id.clone());
        }
    }
    if r.double_clicked() {
        a.open_source(&m.id);
    }
    if (r.drag_started() || r.secondary_clicked()) && !a.ui.sel_media.contains(&m.id) {
        a.ui.sel_media = [m.id.clone()].into();
    }
    // In the order on screen, because that is how they arrive on the timeline.
    let ids = |a: &App| l.iter().filter(|m| a.ui.sel_media.contains(&m.id)).map(|m| m.id.clone()).collect::<Vec<_>>();
    if r.drag_started() {
        a.ui.dnd = Some(Dnd::Media(ids(a)));
    }
    r.context_menu(|ui| menu(a, ui, m, ids(a)));
}
fn menu(a: &mut App, ui: &mut Ui, m: &Arc<Media>, ids: Vec<Id>) {
    let p = a.doc.p.clone();
    let many = ids.len() > 1;
    let file = !m.path.is_empty();
    if plain(ui, "Open in source monitor", true) {
        a.open_source(&m.id);
    }
    if plain(ui, "Add to timeline", true) {
        let f = a.playhead();
        a.add_clips(ids.clone(), f, None, None, Place::Top);
    }
    if plain(ui, "New sequence from clip", m.width > 0.0 && m.sequence_id.is_none()) {
        let name = m.name.rsplit_once('.').map_or(m.name.as_str(), |x| x.0);
        let fps = if m.kind == MediaKind::Video { m.fps.snap() } else { Fps::default() };
        a.new_seq(Sequence::new(name, m.width as u32, m.height as u32, fps, 2, 2));
        a.add_clips(vec![m.id.clone()], 0, None, None, Place::Top);
    }
    let l: Vec<Id> =
        ids.iter().filter(|i| p.media.get(*i).is_some_and(|m| !m.path.is_empty() && m.kind != MediaKind::Image)).cloned().collect();
    let films = l.iter().filter(|i| p.media[*i].kind == MediaKind::Video).count();
    if plain(ui, &format!("Create multicam clip from {} angles", ids.len()), films > 1) {
        a.make_multicam(&l, "Multicam");
    }
    if m.has_audio && file {
        if plain(ui, "Find the beat", true) {
            a.find_beats(&m.id);
        }
        if plain(ui, "Find speakers", true) {
            l.iter().for_each(|i| a.find_speakers(i, 0));
        }
    }
    ui.separator();
    if plain(ui, "Rename…", !many) {
        let id = m.id.clone();
        a.rename("Rename clip", &m.name, move |a, v| {
            a.doc.edit("Rename clip", false, |p| {
                if let Some(m) = p.media.get_mut(&id) {
                    Arc::make_mut(m).name = v;
                }
            })
        });
    }
    if !p.bins.is_empty() {
        if plain(ui, "Move out of folder", !m.bin.is_empty()) {
            to_folder(a, &ids, "");
        }
        for b in &p.bins {
            if plain(ui, &format!("Move to {b}"), true) {
                to_folder(a, &ids, b);
            }
        }
    }
    ui.separator();
    let ready = a.status.get(&m.id).is_some_and(|s| s.proxy.is_some());
    if item(ui, if ready { "Proxy ready" } else { "Make proxy" }, "", m.kind == MediaKind::Video && file && !ready, false) {
        for m in ids.iter().filter_map(|i| p.media.get(i)).filter(|m| m.kind == MediaKind::Video) {
            a.make_proxy(m, false);
        }
    }
    if plain(ui, "Interpret footage…", m.kind != MediaKind::Audio && m.sequence_id.is_none()) {
        a.ui.dialog = Some(Dialog::Interpret { ids: ids.clone(), transform: m.input_transform, lut: m.input_lut.clone(), fps: None });
    }
    if plain(ui, "Replace file…", file && !many) {
        let id = m.id.clone();
        a.work.aside(
            || rfd::FileDialog::new().set_title("Replace file").ask_file(),
            move |a, f| {
                if let Some(f) = f {
                    a.relink(id, f.to_string_lossy().into_owned());
                }
            },
        );
    }
    if plain(ui, "Show in folder", file) {
        show_in_folder(&m.path);
    }
    if plain(ui, "Details…", true) {
        a.ui.dialog = Some(Dialog::Details(m.id.clone()));
    }
    ui.separator();
    if plain(ui, "Remove from project", true) {
        a.ui.focus = Focus::Bin;
        a.delete_media();
    }
}
pub fn facts(p: &Project, m: &Media) -> Vec<(&'static str, String)> {
    let num = |v: f64| format!("{v:.3}").trim_end_matches('0').trim_end_matches('.').to_string();
    let mut l = vec![
        ("File", if m.path.is_empty() { "Made in this project".into() } else { m.path.clone() }),
        ("Length", if m.kind == MediaKind::Image { "Still image".into() } else { length(p.length(m)) }),
    ];
    if m.width > 0.0 {
        let fps = format!(", {} fps{}", num(m.fps.val()), if m.vfr { " (variable)" } else { "" });
        l.push(("Picture", format!("{} × {}{}", m.width, m.height, if m.kind == MediaKind::Video { &fps } else { "" })));
        l.push(("Video codec", format!("{}, {}-bit {}", m.codec, m.bit_depth, m.pix_fmt)));
        let hdr = matches!(m.color.trc.as_str(), "arib-std-b67" | "smpte2084");
        l.push(("Color", if hdr { "HDR" } else { "Standard range" }.into()));
    }
    if m.has_audio && !m.path.is_empty() {
        let tracks = if m.audio_streams > 1.0 { format!(", {} tracks", m.audio_streams) } else { String::new() };
        l.push(("Sound", format!("{}, {} channel{}{tracks}", m.audio_codec, m.channels, if m.channels == 1.0 { "" } else { "s" })));
    }
    l
}

// ---- lists --------------------------------------------------------------------------------
fn heading(ui: &mut Ui, t: &str) {
    ui.add_space(7.0);
    ui.label(RichText::new(t).size(11.5).color(DIM));
    ui.add_space(2.0);
}
/// The names of the groups, each once, in their order.
fn groups<'a>(l: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = vec![];
    l.for_each(|c| {
        if !out.contains(&c) {
            out.push(c)
        }
    });
    out
}
/// A line that can be dragged, with a button on the right. Says whether it should be added.
fn effect_line(a: &mut App, ui: &mut Ui, name: &str, d: Dnd, hint: &str, plus: &str) -> bool {
    let r = entry(ui, false, "", name, "", true);
    if let Dnd::Effect(k) = &d
        && crate::looks::effect(k).is_some_and(|e| e.heavy)
    {
        let x = r.rect.right() - if r.hovered() { 28.0 } else { 7.0 };
        ui.painter().text(pos2(x, r.rect.center().y), Align2::RIGHT_CENTER, "Heavy", FontId::proportional(11.0), DIM);
    }
    if r.drag_started() {
        a.ui.dnd = Some(d);
    }
    let mut add = r.double_clicked();
    if !plus.is_empty() {
        let b = Rect::from_center_size(pos2(r.rect.right() - 14.0, r.rect.center().y), Vec2::splat(20.0));
        let e = ui.interact(b, r.id.with("add"), Sense::click());
        if r.hovered() || e.hovered() || e.has_focus() {
            paint_icon(ui, "plus", b.center(), 10.0, if e.hovered() || e.has_focus() { MARK } else { INK });
        }
        e.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{plus}: {name}")));
        add |= e.on_hover_text(plus).clicked();
    }
    r.on_hover_text(hint);
    add
}
fn effects(a: &mut App, ui: &mut Ui) {
    let q = search_in(ui, "find effect", "Search effects");
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for g in groups(LOOKS.effects.iter().map(|e| e.cat.as_str())) {
            let l: Vec<_> = LOOKS
                .effects
                .iter()
                .filter(|e| e.cat == g && (e.name.to_lowercase().contains(&q) || q.len() > 2 && e.about.to_lowercase().contains(&q)))
                .collect();
            if l.is_empty() {
                continue;
            }
            heading(ui, g);
            for e in l {
                let heavy = if e.heavy { "\nHeavy: takes a lot of the graphics chip." } else { "" };
                let hint = format!("{}{heavy}\n\nDrag onto a clip, or double-click to add to the selected clip", e.about);
                if effect_line(a, ui, &e.name, Dnd::Effect(e.kind.clone()), &hint, "Add to selected clip") {
                    a.add_effect(&e.kind, None);
                }
            }
        }
        // Those of other makers come after ours, under the headings that they chose.
        let films = plugs::films();
        let fits = |e: &&&'static looks::EffectDef| [&e.name, &e.cat, &e.about].iter().any(|t| t.to_lowercase().contains(&q));
        let films: Vec<_> = films.iter().filter(fits).collect();
        for g in groups(films.iter().map(|e| e.cat.as_str())) {
            let own = LOOKS.effects.iter().any(|e| e.cat == g);
            heading(
                ui,
                &if g.is_empty() {
                    "Plug-ins".into()
                } else if own {
                    format!("{g} (plug-ins)")
                } else {
                    g.to_string()
                },
            );
            for e in films.iter().filter(|e| e.cat == g) {
                let about = if e.about.is_empty() { "A plug-in from another maker" } else { &e.about };
                let own = if e.plug.as_ref().is_some_and(|p| p.makes) {
                    "\nMakes a picture of its own, so use it on a color or limit it with a mask."
                } else {
                    ""
                };
                let hint = format!("{about}{own}\n\nDrag onto a clip, or double-click to add to the selected clip");
                if effect_line(a, ui, &e.name, Dnd::Effect(e.kind.clone()), &hint, "Add to selected clip") {
                    a.add_effect(&e.kind, None);
                }
            }
        }
        heading(ui, "Layers");
        if effect_line(
            a,
            ui,
            "Adjustment layer",
            Dnd::Made(ClipKind::Adjustment, None),
            "Its effects change everything below it",
            "Add at playhead",
        ) {
            let f = a.playhead();
            a.add_made(ClipKind::Adjustment, None, f, None);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(7.0);
            if ui.button("Find plug-ins…").on_hover_text("Use effects from other makers").clicked() {
                a.open_plugins(None);
            }
        });
        ui.add_space(8.0);
    });
}
fn transitions(a: &mut App, ui: &mut Ui) {
    let q = search_in(ui, "find transition", "Search transitions");
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for g in groups(LOOKS.transitions.iter().map(|e| e.cat.as_str())) {
            let l: Vec<_> = LOOKS.transitions.iter().filter(|e| e.cat == g && e.name.to_lowercase().contains(&q)).collect();
            if l.is_empty() {
                continue;
            }
            heading(ui, g);
            for e in l {
                let hint = "Drag onto a cut, or double-click to add at the selected cut";
                if effect_line(a, ui, &e.name, Dnd::Trans(e.kind.clone(), false), hint, "Add at the nearest cut") {
                    a.default_transition(Some(&e.kind));
                }
            }
        }
        heading(ui, "Audio");
        for e in &LOOKS.audio_transitions {
            effect_line(
                a,
                ui,
                &format!("{} crossfade", e.name),
                Dnd::Trans(e.kind.clone(), true),
                "Drag onto a cut between two sound clips",
                "",
            );
        }
    });
}
/// A card with a small picture and a name. The picture is drawn by `f`.
fn card(a: &mut App, ui: &mut Ui, w: f32, name: &str, d: Dnd, f: impl FnOnce(&mut Ui, Rect)) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 74.0), Sense::click_and_drag());
    if ui.is_rect_visible(r) {
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().rect_filled(r, 3.0, if hot { RAISE2 } else { RAISE });
        let pic = r.with_max_y(r.bottom() - 19.0).shrink(3.0);
        ui.painter().rect_filled(pic, 2.0, Color32::from_gray(0x14));
        f(ui, pic);
        ui.painter().text(pos2(r.center().x, r.bottom() - 9.5), Align2::CENTER_CENTER, name, FontId::proportional(11.5), INK);
    }
    if resp.drag_started() {
        a.ui.dnd = Some(d);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    resp.on_hover_text("Click to add at the playhead, or drag to the timeline").clicked()
}
/// Draws a title look with the same code as the video, so that it looks the same.
fn title_card(ui: &Ui, r: Rect, name: &str, t: &TextProps) {
    let ppp = ui.ctx().pixels_per_point();
    let (w, h) = ((r.width() * ppp).round().max(8.0) as u32, (r.height() * ppp).round().max(8.0) as u32);
    let id = egui::Id::unique(("title card", name, w, h));
    let tex = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let mut t = t.clone();
        (t.pos_x, t.pos_y) = (0.0, 0.0);
        (t.style.valign, t.style.align, t.style.max_width) = (VAlign::Middle, crate::model::Align::Center, 200.0);
        let [_, _, bw, bh] = crate::paint::title_box(&t, 1920.0, 1080.0);
        let k = (w as f64 * 0.86 / bw.max(1.0)).min(h as f64 * 0.7 / bh.max(1.0)).min(0.36);
        let mut p = tiny_skia::Pixmap::new(w, h).unwrap();
        crate::paint::title(&mut p.as_mut(), &t, w as f64 / k, h as f64 / k, k, 1e6, 1_000_000_000);
        let i = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], p.data());
        let t = ui.ctx().load_texture(name, i, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    ui.painter().image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
}
fn titles(a: &mut App, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        let w = ui.available_width();
        let n = ((w + 6.0) / 122.0).floor().max(1.0) as usize;
        let cw = (w - 6.0 * (n as f32 - 1.0)) / n as f32;
        for g in groups(LOOKS.looks.titles.iter().map(|t| t.cat.as_str())) {
            heading(ui, g);
            let l: Vec<_> = LOOKS.looks.titles.iter().filter(|t| t.cat == g).collect();
            for line in l.chunks(n) {
                ui.horizontal(|ui| {
                    for t in line {
                        let c = Clip { name: t.name.clone(), text: Some(t.text.clone()), ..Clip::new(ClipKind::Text, 0, 1) };
                        if card(a, ui, cw, &t.name, Dnd::Made(ClipKind::Text, Some(Box::new(c.clone()))), |ui, r| {
                            title_card(ui, r, &t.name, &t.text)
                        }) {
                            let f = a.playhead();
                            a.add_made(ClipKind::Text, Some(c), f, None);
                        }
                    }
                });
            }
        }
        heading(ui, "Shapes and backgrounds");
        use ShapeKind::*;
        let mut l: Vec<(&str, Option<ShapeKind>)> = vec![
            ("Rectangle", Some(Rect)),
            ("Ellipse", Some(Ellipse)),
            ("Arrow", Some(Arrow)),
            ("Line", Some(Line)),
            ("Star", Some(Star)),
            ("Triangle", Some(Triangle)),
        ];
        l.push(("Solid color", None));
        for line in l.chunks(n) {
            ui.horizontal(|ui| {
                for (name, k) in line {
                    let c = k.map(|k| Clip { name: (*name).into(), shape: Some(shape(k)), ..Clip::new(ClipKind::Shape, 0, 1) });
                    let kind = if k.is_some() { ClipKind::Shape } else { ClipKind::Solid };
                    if card(a, ui, cw, name, Dnd::Made(kind, c.clone().map(Box::new)), |ui, r| shape_card(ui, r.center(), *k)) {
                        let f = a.playhead();
                        a.add_made(kind, c, f, None);
                    }
                }
            });
        }
    });
}
fn templates(a: &mut App, ui: &mut Ui) {
    use crate::share::Part;
    ui.add_space(2.0);
    if primary(ui, !a.ui.sel.is_empty(), "Save selection…").clicked() {
        a.ui.dialog = Some(Dialog::Template { name: "My template".into(), kind: Part::Clips });
    }
    if a.templates.list.is_empty() {
        return empty(
            ui,
            "Save intros, titles, caption styles or effects here and use them in any project.\n\nSelect clips on the timeline to start.",
        );
    }
    let l = a.templates.list.clone();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        let w = ui.available_width();
        let n = ((w + 6.0) / 122.0).floor().max(1.0) as usize;
        let cw = (w - 6.0 * (n as f32 - 1.0)) / n as f32;
        for (k, name) in [(Part::Clips, "Clips"), (Part::Effects, "Effects and color"), (Part::Captions, "Caption styles")] {
            let l: Vec<_> = l.iter().filter(|t| t.0.kind == k).collect();
            if l.is_empty() {
                continue;
            }
            heading(ui, name);
            for line in l.chunks(n) {
                ui.horizontal(|ui| line.iter().for_each(|(t, m)| template(a, ui, cw, t, m.as_ref())));
            }
        }
    });
}
fn template(a: &mut App, ui: &mut Ui, w: f32, t: &crate::share::Template, m: Option<&Arc<Media>>) {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 86.0), Sense::click());
    if ui.is_rect_visible(r) {
        ui.painter().rect_filled(r, 3.0, if resp.hovered() || resp.has_focus() { RAISE2 } else { RAISE });
        let pic = r.with_max_y(r.bottom() - 19.0).shrink(3.0);
        ui.painter().rect_filled(pic, 2.0, Color32::from_gray(0x14));
        if let Some((id, size)) = m.and_then(|m| a.thumbs.get(m, None, 1.0, 0.0, 1e6)) {
            let k = (pic.width() / size.x).min(pic.height() / size.y);
            ui.painter().image(
                id,
                Rect::from_center_size(pic.center(), size * k),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let g =
            WidgetText::from(RichText::new(&t.name).size(11.5)).into_galley(ui, Some(egui::TextWrapMode::Truncate), w - 8.0, Font::Body);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 9.5 - g.size().y / 2.0), g, INK);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &t.name));
    let clips = t.kind == crate::share::Part::Clips;
    let resp = resp.on_hover_text(if clips { "Click to add at the playhead" } else { "Click to apply to the selected clips" });
    let mut go = resp.clicked();
    resp.context_menu(|ui| {
        go |= plain(ui, "Use", true);
        let id = t.id.clone();
        if plain(ui, "Rename…", true) {
            a.rename("Rename template", &t.name, move |a, n| a.rename_template(&id, n));
        }
        if plain(ui, "Delete", true) {
            a.remove_template(&t.id);
        }
    });
    if go {
        a.use_template(&t.id);
    }
}
fn shape(k: ShapeKind) -> ShapeProps {
    let line = matches!(k, ShapeKind::Arrow | ShapeKind::Line);
    let rect = k == ShapeKind::Rect;
    ShapeProps {
        shape: k,
        fill: "#f2c744".into(),
        stroke: "#f2c744".into(),
        stroke_w: if line { 14.0 } else { 0.0 },
        w: if rect || line { 600.0 } else { 360.0 },
        h: if line {
            80.0
        } else if rect {
            300.0
        } else {
            360.0
        },
        radius: if rect { 24.0 } else { 0.0 },
        fill_on: true,
        ..Default::default()
    }
}
fn shape_card(ui: &Ui, c: Pos2, k: Option<ShapeKind>) {
    let p = ui.painter();
    let at = |l: &[(f32, f32)]| l.iter().map(|(x, y)| c + vec2(x - 20.0, y - 14.0)).collect::<Vec<_>>();
    let line = Stroke::new(3.0, MARK);
    match k {
        None => _ = p.rect_filled(egui::Rect::from_center_size(c, vec2(48.0, 27.0)), 0.0, Color32::from_rgb(0x2f, 0x6f, 0x8f)),
        Some(ShapeKind::Rect) => _ = p.rect_filled(egui::Rect::from_center_size(c, vec2(32.0, 18.0)), 3.0, MARK),
        Some(ShapeKind::Ellipse) => _ = p.add(egui::epaint::EllipseShape::filled(c, vec2(13.0, 11.0), MARK)),
        Some(ShapeKind::Triangle) => _ = p.add(Shape::convex_polygon(at(&[(20.0, 3.0), (33.0, 25.0), (7.0, 25.0)]), MARK, Stroke::NONE)),
        Some(ShapeKind::Star) => {
            let q = |i: i32| {
                let (r, a) = (if i % 2 == 0 { 13.0 } else { 5.6 }, i as f32 * std::f32::consts::PI / 5.0);
                c + vec2(a.sin() * r, 1.0 - a.cos() * r)
            };
            // Only shapes without dents can be filled, so it is made of its five points and the middle.
            for i in 0..5 {
                p.add(Shape::convex_polygon(vec![q(i * 2 - 1), q(i * 2), q(i * 2 + 1)], MARK, Stroke::NONE));
            }
            p.add(Shape::convex_polygon((0..5).map(|i| q(i * 2 + 1)).collect(), MARK, Stroke::NONE));
        }
        Some(ShapeKind::Line) => _ = p.add(Shape::line(at(&[(4.0, 14.0), (36.0, 14.0)]), line)),
        Some(ShapeKind::Arrow) => {
            p.add(Shape::line(at(&[(4.0, 14.0), (30.0, 14.0)]), line));
            p.add(Shape::line(at(&[(23.0, 7.0), (31.0, 14.0), (23.0, 21.0)]), line));
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn numbers_in_names() {
        let mut l = ["clip 10", "Clip 2", "clip 2b", "a", "clip 1"];
        l.sort_by(|a, b| super::natural(a, b));
        assert_eq!(l, ["a", "clip 1", "Clip 2", "clip 2b", "clip 10"]);
    }
}
