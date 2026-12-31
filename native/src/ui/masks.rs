//! The Masks tab, and drawing masks right in the picture.
use super::inspector::{buttons, ib_small, little, progress};
use super::pre::*;
use super::viewer::{Place2, ap};
use crate::compose::inv3;
use crate::masks::*;

const TOOLS: [(&str, &str, MaskTool, Option<MaskKind>, &str); 8] = [
    ("Rectangle", "m-rect", MaskTool::Edit, Some(MaskKind::Rect), "A box, with round corners if you like"),
    ("Ellipse", "m-ellipse", MaskTool::Edit, Some(MaskKind::Ellipse), "A circle or oval"),
    ("Pen", "m-pen", MaskTool::Pen, None, "Click points around something. Drag to make curves"),
    ("Lasso", "m-lasso", MaskTool::Lasso, None, "Draw around something freehand"),
    ("Brush", "m-brush", MaskTool::Brush, Some(MaskKind::Brush), "Paint an area. Hold Alt to erase"),
    ("Gradient", "m-linear", MaskTool::Edit, Some(MaskKind::Linear), "Fades from one side to the other. Good for skies"),
    ("Color range", "m-color", MaskTool::Drop, Some(MaskKind::Color), "Everything with a similar color"),
    ("Brightness", "m-luma", MaskTool::Drop, Some(MaskKind::Luma), "Only the bright parts, or only the dark ones"),
];
const USES: [(Use, &str); 8] = [
    (Use::Cut, "Cut it out"),
    (Use::Hide, "Hide it"),
    (Use::Blur, "Blur it"),
    (Use::Mosaic, "Pixelate it"),
    (Use::Color, "Change its color"),
    (Use::BlurOut, "Blur the rest"),
    (Use::ColorOut, "Change the rest"),
    (Use::Erase, "Erase it…"),
];
/// Which part of the picture an effect or a grade changes. Gives back the mask, and whether it means the outside.
pub fn limit_row(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, v: Option<&Id>, inv: bool, plain: bool) -> Option<(Option<Id>, bool)> {
    if c.masks.is_empty() {
        return None;
    }
    let mut l: Vec<(Option<Id>, String)> = vec![(None, "The whole picture".into())];
    l.extend(c.masks.iter().map(|m| (Some(m.id.clone()), mask_name(c, m))));
    if c.masks.len() > 1 {
        l.push((Some("all".into()), "All masks together".into()));
    }
    let now = v.cloned();
    row(ui, "Only change", |ui| {
        let mut out = None;
        if let Some(x) = choose(ui, "limit", &now, &l, if v.is_some() && !plain { 120.0 } else { 0.0 }) {
            // A mask that limits something no longer cuts the clip out.
            if let Some(id) = x.as_ref().filter(|x| ***x != *"all") {
                a.patch_mask("Limit to mask", &c.id, id, false, only_mark);
            }
            out = Some((x, inv));
        }
        if v.is_some()
            && !plain
            && let Some(x) = toggle(ui, inv, "Outside")
        {
            out = Some((now.clone(), x));
        }
        out
    })
}
const UNUSED: &str = "not used";
fn used_by(c: &Clip, m: &Mask) -> String {
    let mut l = vec![];
    let is = |x: &Option<Id>| x.as_ref() == Some(&m.id);
    let all = |x: &Option<Id>| x.as_ref().is_some_and(|x| **x == *"all");
    if m.cuts() {
        l.push(match (c.kind == ClipKind::Adjustment, m.invert) {
            (true, _) => "limits the layer",
            (_, true) => "hides",
            _ => "cuts out",
        });
    }
    if c.effects.iter().any(|e| is(&e.mask) || all(&e.mask) && !m.cuts()) {
        l.push("effect");
    }
    if c.grade.as_ref().is_some_and(|g| {
        g.nodes.iter().any(|n| {
            is(&n.mask)
                || all(&n.mask) && !m.cuts()
                || n.secondaries.iter().any(|s| s.use_mask && (s.mask.is_none() || all(&s.mask) || is(&s.mask)))
        })
    }) {
        l.push("color");
    }
    if c.erase.as_ref().and_then(|e| e.from.as_ref()).is_some_and(|f| f.contains(&m.id)) {
        l.push("erase");
    }
    if l.is_empty() { UNUSED.into() } else { l.join(", ") }
}
pub fn panel(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let came = std::mem::replace(&mut a.ui.overlay, Overlay::Mask) != Overlay::Mask;
    let m = c.masks.iter().find(|m| Some(&m.id) == a.ui.sel_mask.as_ref()).or(c.masks.first());
    a.ui.sel_mask = m.map(|m| m.id.clone());
    // One that changes nothing yet would be hard to see.
    if came && m.is_some_and(|m| used_by(c, m) == UNUSED) {
        a.ui.mask_view = MaskView::Tint;
    }
    let md = a.doc.p.media_of(c).cloned();
    let real =
        md.as_ref().is_some_and(|m| !m.path.is_empty() && m.sequence_id.is_none() && matches!(m.kind, MediaKind::Video | MediaKind::Image));
    let film = real && md.as_ref().unwrap().kind == MediaKind::Video;
    if real {
        let on = a.ui.mask_tool == MaskTool::Magic && m.is_some_and(|m| m.kind == MaskKind::Magic);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        let hot = on || resp.hovered() || resp.has_focus();
        ui.painter().rect(
            r,
            4.0,
            if on { Color32::from_rgb(0x4a, 0x41, 0x1f) } else { RAISE },
            Stroke::new(1.0, if hot { MARK } else { Color32::TRANSPARENT }),
            StrokeKind::Inside,
        );
        paint_icon(ui, "m-magic", pos2(r.left() + 20.0, r.center().y), 18.0, MARK);
        ui.painter().text(r.min + vec2(38.0, 5.0), Align2::LEFT_TOP, "Magic select", FontId::proportional(13.5), Color32::WHITE);
        ui.painter().text(r.min + vec2(38.0, 21.0), Align2::LEFT_TOP, "Click anything in the picture", FontId::proportional(11.5), DIM);
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, "Magic select"));
        if resp.clicked() {
            match c.masks.iter().find(|m| m.sel.as_ref().is_some_and(|s| s.prompts.is_empty())) {
                Some(m) => (a.ui.sel_mask, a.ui.mask_tool, a.ui.mask_view) = (Some(m.id.clone()), MaskTool::Magic, MaskView::Tint),
                None => _ = a.add_mask(&c.id, Mask::new(MaskKind::Magic)),
            }
        }
    }
    let w = ((ui.available_width() - 18.0) / 4.0).floor();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (name, icon, tool, kind, hint) in TOOLS {
            if matches!(kind, Some(MaskKind::Color | MaskKind::Luma)) && !real && c.kind != ClipKind::Adjustment {
                continue;
            }
            let on = kind.is_none() && a.ui.mask_tool == tool;
            let (r, resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
            let edge = if on || resp.hovered() || resp.has_focus() { MARK } else { Color32::TRANSPARENT };
            ui.painter().rect(
                r,
                3.0,
                if on { Color32::from_rgb(0x4a, 0x41, 0x1f) } else { RAISE },
                Stroke::new(1.0, edge),
                StrokeKind::Inside,
            );
            paint_icon(ui, icon, r.center() - vec2(0.0, 7.0), 15.0, INK);
            ui.painter().with_clip_rect(r).text(r.center() + vec2(0.0, 11.0), Align2::CENTER_CENTER, name, FontId::proportional(11.0), INK);
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
            if resp.on_hover_text(hint).clicked() {
                match kind {
                    Some(k) => _ = a.add_mask(&c.id, Mask::new(k)),
                    None => a.ui.mask_tool = if on { MaskTool::Edit } else { tool },
                }
            }
        }
    });
    ui.add_space(3.0);
    if film {
        buttons(ui, |ui| {
            if ui.button("Find faces…").on_hover_text("Finds every face and follows it").clicked() {
                a.ui.dialog = Some(Dialog::Faces { id: c.id.clone(), how: Some("blur") });
            }
            if ui.button("Remove background…").clicked() {
                a.ui.dialog = Some(Dialog::Matte { id: c.id.clone(), best: false });
            }
        });
    }
    let jobs: Vec<_> = a
        .work
        .list
        .iter()
        .filter(|t| matches!(t.kind, "matte" | "follow" | "faces" | "erase" | "track") && t.media.is_some() && t.media == c.media_id)
        .cloned()
        .collect();
    for t in &jobs {
        progress(ui, t);
    }
    if let Some(e) = &c.erase {
        let one = [c.id.clone()];
        let right = |a: &mut App, ui: &mut Ui| {
            if ib_small(ui, "trash", "Bring the object back") {
                a.patch("Bring object back", &one, false, |c| c.erase = None);
            }
            if let Some(v) = toggle(ui, e.on, "") {
                a.patch("Erased object", &one, false, |c| c.erase.as_mut().into_iter().for_each(|e| e.on = v));
            }
        };
        section(a, ui, "Erased object", right, |_, ui| {
            let t = if e.on { "The object is filled in." } else { "The original picture is showing." };
            note(ui, format!("{t} The original file is never changed."));
        });
    }
    let Some(m) = m else {
        return empty(ui, "A mask picks out part of the picture, so you can cut it out, hide it, or change only that part");
    };
    list(a, ui, c, m);
    one(a, ui, c, m, md.as_ref(), film);
}
fn list(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, now: &Mask) {
    let mut tops = vec![];
    let mut dropped = None;
    let one = [c.id.clone()];
    for (i, m) in c.masks.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click_and_drag());
        tops.push(r.top());
        let on = m.id == now.id;
        if on || resp.hovered() {
            ui.painter().rect_filled(r, 2.0, if on { Color32::from_rgb(0x3a, 0x35, 0x24) } else { RAISE });
        }
        let name = mask_name(c, m);
        let b = UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 0.0))).id_salt(&m.id).layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(b, |ui| {
            if ib_small(ui, if m.enabled { "eye" } else { "eyeoff" }, if m.enabled { "Turn off" } else { "Turn on" }) {
                a.patch_mask("Toggle mask", &c.id, &m.id, false, |m| m.enabled = !m.enabled);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ib_small(ui, "trash", "Delete mask") {
                    a.remove_mask(&c.id, &m.id);
                }
                ui.add(Label::new(dim(used_by(c, m)).size(11.5)).selectable(false));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(&name).selectable(false).truncate()));
            });
        });
        resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, &name));
        if resp.drag_stopped() {
            dropped = ui.input(|k| k.pointer.latest_pos()).map(|p| (i, p.y));
        } else if resp.double_clicked() {
            let (clip, id) = (c.id.clone(), m.id.clone());
            a.rename("Rename mask", &name, move |a, v| a.patch_mask("Rename mask", &clip, &id, false, |m| m.name = Some(v.clone())));
        } else if resp.clicked() {
            a.ui.sel_mask = Some(m.id.clone());
            if used_by(c, m) == UNUSED {
                a.ui.mask_view = MaskView::Tint;
            }
            a.ui.mask_tool = match m.kind {
                MaskKind::Magic => MaskTool::Magic,
                MaskKind::Brush => MaskTool::Brush,
                _ => MaskTool::Edit,
            };
        }
        resp.on_hover_text("Double-click to rename, drag to reorder");
    }
    if let Some((from, y)) = dropped {
        let to = tops.iter().filter(|t| **t <= y).count().max(1) - 1;
        if to != from {
            a.patch("Reorder masks", &one, false, |c| {
                let m = c.masks.remove(from);
                c.masks.insert(to, m);
            });
        }
    }
    let l = [(MaskView::Off, "Off"), (MaskView::Tint, "Tint"), (MaskView::Bw, "Black and white")];
    if let Some(v) = row(ui, "Show mask", |ui| seg(ui, a.ui.mask_view, &l)) {
        a.ui.mask_view = v;
    }
    ui.add_space(4.0);
    hr(ui);
}
/// A small button that stays lit while it is in use.
fn used(ui: &mut Ui, on: bool, t: &str, hint: &str) -> bool {
    let mut b = Button::new(RichText::new(t).size(12.0)).min_size(vec2(0.0, 19.0)).wrap_mode(egui::TextWrapMode::Extend);
    if on {
        b = b.fill(Color32::from_rgb(0x6d, 0x5d, 0x25));
    }
    let r = ui.add(b);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, t));
    let hit = r.clicked();
    if !hint.is_empty() {
        r.on_hover_text(hint);
    }
    hit
}
fn one(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, m: &Mask, md: Option<&Arc<Media>>, film: bool) {
    use MaskKind::*;
    let layer = c.kind == ClipKind::Adjustment;
    let by_color = matches!(m.kind, Color | Luma);
    let shape = matches!(m.kind, Rect | Ellipse | Path);
    let geo = shape || matches!(m.kind, Linear | Brush);
    section(
        a,
        ui,
        "Use it to",
        |_, _| (),
        |a, ui| {
            if used_by(c, m) == UNUSED {
                note(ui, "Nothing changes yet. Choose what this area is for.");
            }
            let now = uses(c, m);
            buttons(ui, |ui| {
                for (u, l) in USES {
                    if u == Use::Erase && (!film || by_color) || layer && u != Use::Cut {
                        continue;
                    }
                    let on = now.contains(&u) || layer && m.cuts();
                    let hint = match (on, u) {
                        (false, _) => "",
                        (_, Use::Color | Use::ColorOut) => "In use. Click to open the color controls",
                        (_, Use::Erase) => "In use. Click to erase again",
                        _ => "In use. Click to stop",
                    };
                    if used(ui, on, if layer { "Limit the whole layer" } else { l }, hint) {
                        if u == Use::Erase {
                            a.ui.dialog = Some(Dialog::Erase { id: c.id.clone(), masks: vec![m.id.clone()], best: false, grow: 14.0 });
                        } else {
                            a.use_mask(&c.id, &m.id, if on && layer && m.invert { Use::Hide } else { u });
                        }
                    }
                }
            });
        },
    );
    if let (Magic, Some(md)) = (m.kind, md) {
        magic(a, ui, c, m, md);
    }
    section(
        a,
        ui,
        "Mask",
        |_, _| (),
        |a, ui| {
            if m.kind == Brush {
                let t = if matches!(a.ui.mask_tool, MaskTool::Brush | MaskTool::Erase) { a.ui.mask_tool } else { MaskTool::Edit };
                if let Some(v) =
                    row(ui, "Tool", |ui| seg(ui, t, &[(MaskTool::Brush, "Paint"), (MaskTool::Erase, "Erase"), (MaskTool::Edit, "Off")]))
                {
                    a.ui.mask_tool = v;
                }
                if let Some(v) = sld(ui, "Brush size", a.ui.brush.0, span(0.3, 60.0).step(0.1).def(6.0).unit("%").log()) {
                    a.ui.brush.0 = v;
                }
                if let Some(v) = sld(ui, "Hardness", a.ui.brush.1 * 100.0, span(0.0, 100.0).def(70.0).unit("%")) {
                    a.ui.brush.1 = v / 100.0;
                }
                note(ui, "Hold Alt to erase. Press [ and ] to change the size.");
            }
            if let Some(r) = &m.range {
                buttons(ui, |ui| {
                    let on = a.ui.mask_tool == MaskTool::Drop;
                    if ui
                        .add(Button::new("Pick from picture").fill(if on { Color32::from_rgb(0x6d, 0x5d, 0x25) } else { RAISE2 }))
                        .clicked()
                    {
                        a.ui.mask_tool = if on { MaskTool::Edit } else { MaskTool::Drop };
                    }
                });
                note(ui, "Click a color in the picture. Shift+click adds more of it.");
                macro_rules! rg {
                    ($l:expr, $k:ident, $s:expr) => {
                        if let Some(v) = sld(ui, $l, r.$k, $s) {
                            a.patch_mask($l, &c.id, &m.id, true, |m| m.range.as_mut().into_iter().for_each(|r| r.$k = v));
                        }
                    };
                }
                let pct = span(0.0, 100.0).unit("%");
                if m.kind == Color {
                    super::color::hue_bar(ui);
                    rg!("Hue", hue, span(0.0, 360.0).def(210.0).unit("°"));
                    rg!("Hue width", hue_w, span(2.0, 180.0).def(30.0).unit("°"));
                    rg!("Least color", sat_lo, pct.def(15.0));
                    rg!("Most color", sat_hi, pct.def(100.0));
                }
                rg!("Darkest", lum_lo, pct.def(0.0));
                rg!("Brightest", lum_hi, pct.def(100.0));
                rg!("Softness", soft, span(0.0, 60.0).def(12.0).unit("%"));
            }
            row(ui, "Combine", |ui| {
                let l = options(&[(MaskMode::Add, "Add"), (MaskMode::Subtract, "Subtract"), (MaskMode::Intersect, "Intersect")]);
                if let Some(v) = choose(ui, "mode", &m.mode, &l, 90.0) {
                    a.patch_mask("Mask mode", &c.id, &m.id, false, |m| m.mode = v);
                }
                if let Some(v) = toggle(ui, m.invert, "Invert") {
                    a.patch_mask("Invert mask", &c.id, &m.id, false, |m| m.invert = v);
                }
            });
            let id = m.id.clone();
            // Finds a setting of this mask again. Some are missing until they are first used.
            let at = |f: fn(&mut Mask) -> &mut Param| {
                let id = id.clone();
                path(move |c| c.masks.iter_mut().find(|m| m.id == id).map(f))
            };
            let zero = Param::default();
            let s = |lo, hi, d| span(lo, hi).step(0.1).def(d);
            prow(a, ui, c, "Feather", &m.feather, s(0.0, 400.0, if shape { 20.0 } else { 0.0 }), at(|m| &mut m.feather));
            if m.kind != Linear {
                let w = if m.kind == Magic || by_color { 48.0 } else { 200.0 };
                prow(a, ui, c, "Expand", m.expand.as_ref().unwrap_or(&zero), s(-w, w, 0.0), at(|m| m.expand.get_or_insert_default()));
            }
            prow(a, ui, c, "Opacity", &m.opacity, s(0.0, 100.0, 100.0).unit("%"), at(|m| &mut m.opacity));
            if m.kind == Rect {
                prow(
                    a,
                    ui,
                    c,
                    "Round corners",
                    m.radius.as_ref().unwrap_or(&zero),
                    s(0.0, 100.0, 0.0).unit("%"),
                    at(|m| m.radius.get_or_insert_default()),
                );
            }
            if geo {
                let (w, h) = if m.kind == Brush { (100.0, 100.0) } else { (40.0, 50.0) };
                prow(a, ui, c, "Center X", &m.x, s(-50.0, 150.0, 50.0).unit("%"), at(|m| &mut m.x));
                prow(a, ui, c, "Center Y", &m.y, s(-50.0, 150.0, 50.0).unit("%"), at(|m| &mut m.y));
                if m.kind != Linear {
                    prow(a, ui, c, "Width", &m.w, s(1.0, 200.0, w).unit("%"), at(|m| &mut m.w));
                }
                prow(a, ui, c, if m.kind == Linear { "Fade length" } else { "Height" }, &m.h, s(1.0, 200.0, h).unit("%"), at(|m| &mut m.h));
                prow(a, ui, c, "Rotation", &m.rotation, s(-180.0, 180.0, 0.0).unit("°"), at(|m| &mut m.rotation));
            }
            if m.kind == Path {
                if let Some(v) = row(ui, "Animate", |ui| toggle(ui, m.shapes.is_some(), "Change the shape over time")) {
                    a.animate_shape(&c.id, &m.id, v);
                }
                match &m.shapes {
                    Some(l) => {
                        let n = l.len();
                        note(
                            ui,
                            format!(
                                "{n} shape{} saved. Move the playhead, then drag the points. The shape changes smoothly in between.",
                                if n > 1 { "s" } else { "" }
                            ),
                        );
                        let f = (a.playhead() - c.start) as f64;
                        if n > 1 && l.iter().any(|k| k.t == f) && link(ui, "Remove this one").clicked() {
                            a.patch_mask("Remove shape", &c.id, &m.id, false, |m| {
                                m.shapes.as_mut().into_iter().for_each(|l| l.retain(|k| k.t != f))
                            });
                        }
                    }
                    None => _ = note(ui, "Double-click an edge to add a point. Alt-click a point to remove it."),
                }
            }
        },
    );
    if geo && film && c.kind == ClipKind::Media && m.kind != Linear {
        section(
            a,
            ui,
            "Motion tracking",
            |_, _| (),
            |a, ui| {
                note(
                    ui,
                    "Follows a flat, detailed surface such as a sign or a screen. For people and objects that change shape, use Magic select.",
                );
                let id = egui::Id::unique("track size");
                let size = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                buttons(ui, |ui| {
                    if ui.button("Track backward").clicked() {
                        a.track_mask(&c.id, &m.id, -1, size);
                    }
                    if primary(ui, true, "Track forward").clicked() {
                        a.track_mask(&c.id, &m.id, 1, size);
                    }
                });
                if let Some(v) = row(ui, "Follow size", |ui| toggle(ui, size, "Also track size changes")) {
                    ui.data_mut(|d| d.insert_temp(id, v));
                }
                let s = a.seq().clone();
                let mut l: Vec<(Option<Id>, String)> = vec![(None, "Choose a clip".into())];
                for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.locked) {
                    for x in t.clips.iter().filter(|x| x.id != c.id && x.start < c.end() && x.end() > c.start) {
                        let n = x.text.as_ref().and_then(|t| t.text.lines().next()).unwrap_or(&x.name);
                        l.push((Some(x.id.clone()), n.to_string()));
                    }
                }
                if m.x.animated()
                    && l.len() > 1
                    && let Some(Some(t)) = row(ui, "Make follow", |ui| choose(ui, "follow", &None, &l, 0.0))
                {
                    a.attach_to(&c.id, &m.id, &t);
                }
            },
        );
    }
}
fn magic(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, m: &Mask, md: &Arc<Media>) {
    let Some(s) = &m.sel else { return };
    let here = a.prompt_here(c, md, m).cloned();
    let full = a.covers(m, c, md);
    let done = full && !s.stale;
    section(
        a,
        ui,
        "Magic select",
        |_, _| (),
        |a, ui| {
            let t = if matches!(a.ui.mask_tool, MaskTool::Magic | MaskTool::Box) { a.ui.mask_tool } else { MaskTool::Edit };
            if let Some(v) = row(ui, "Select by", |ui| {
                seg(ui, t, &[(MaskTool::Magic, "Clicking"), (MaskTool::Box, "Drawing a box"), (MaskTool::Edit, "Off")])
            }) {
                a.ui.mask_tool = v;
            }
            if s.prompts.is_empty() {
                note(
                    ui,
                    "Click the thing you want in the picture. If it takes too much, Alt+click the part to leave out. If it takes too little, click the missing part.",
                );
            }
            if let Some(h) = &here {
                if h.pts.len() == 1 && h.pts[0].l == 1 {
                    let l = [(0, "Part"), (1, "Object"), (2, "Whole")];
                    if let Some(v) = row(ui, "Selected", |ui| seg(ui, h.level.unwrap_or(1.0) as i32, &l)) {
                        a.magic_level(&c.id, &m.id, v as f64);
                    }
                }
                buttons(ui, |ui| {
                    if little(ui, "Clear clicks on this frame") {
                        a.magic_clear(&c.id, &m.id);
                    }
                });
            }
            if let Some(v) = sld(ui, "Snap to edges", s.snap.unwrap_or(0.0), span(0.0, 100.0).def(50.0).unit("%")) {
                a.patch_mask("Snap to edges", &c.id, &m.id, true, |m| m.sel.as_mut().into_iter().for_each(|s| s.snap = Some(v)));
            }
            if md.kind != MediaKind::Video || s.prompts.is_empty() {
                return;
            }
            let id = egui::Id::unique(("follow best", &m.id));
            let best = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(s.quality == "best");
            if let Some(v) = row(ui, "Follow", |ui| seg(ui, best, &[(false, "Fast"), (true, "Best")])) {
                ui.data_mut(|d| d.insert_temp(id, v));
            }
            let t = if done {
                "Done. If it goes wrong somewhere, stop on that frame, click to correct it, and follow again."
            } else if s.stale {
                "You changed the clicks. Follow again to update the rest of the clip."
            } else {
                "Only this frame is selected so far. Follow it to cover the whole clip."
            };
            note(ui, format!("{t}{}", if best { " Best takes about three times longer and gives finer edges." } else { "" }));
            let busy = a.work.list.iter().any(|t| matches!(t.kind, "matte" | "follow" | "faces" | "erase") && t.media == c.media_id);
            buttons(ui, |ui| {
                let b = if done { ui.add_enabled(!busy, Button::new("Follow again")) } else { primary(ui, !busy, "Follow through clip") };
                if b.clicked() {
                    a.follow_mask(&c.id, &m.id, best);
                }
            });
        },
    );
}

// ---- tools in the picture --------------------------------------------------------------
/// What is being drawn right now. Positions are in percent of the clip.
#[derive(Clone, Default)]
struct Draw {
    pen: Vec<MaskPoint>,
    /// The mouse button is still down on the newest point.
    bending: bool,
    lasso: Vec<[f64; 2]>,
    from: Option<[f64; 2]>,
    stroke: Option<(Id, Stroke2)>,
}
type Stroke2 = crate::model::Stroke;
fn draw_id() -> egui::Id {
    egui::Id::unique("mask drawing")
}
/// Keys that belong to the mask tools while one is in use.
pub fn keys(a: &mut App, ctx: &Context) {
    if a.ui.overlay != Overlay::Mask || a.ui.mask_tool == MaskTool::Edit || ctx.egui_wants_keyboard_input() {
        return;
    }
    let m = egui::Modifiers::NONE;
    let hit = |k| ctx.input_mut(|i| i.consume_key(m, k));
    if matches!(a.ui.mask_tool, MaskTool::Brush | MaskTool::Erase) {
        let k = hit(Press::CloseBracket) as i32 - hit(Press::OpenBracket) as i32;
        if k != 0 {
            a.ui.brush.0 = ((a.ui.brush.0 * 1.15f64.powi(k) * 100.0).round() / 100.0).clamp(0.3, 60.0);
        }
    }
    let mut d: Draw = ctx.data(|d| d.get_temp(draw_id())).unwrap_or_default();
    if a.ui.mask_tool == MaskTool::Pen && !d.pen.is_empty() {
        if hit(Press::Enter) {
            finish(a, std::mem::take(&mut d.pen));
        } else if hit(Press::Escape) {
            d.pen.clear();
        } else if hit(Press::Backspace) {
            d.pen.pop();
        }
        ctx.data_mut(|m| m.insert_temp(draw_id(), d));
    } else if d.lasso.is_empty() && d.from.is_none() && d.stroke.is_none() && hit(Press::Escape) {
        a.ui.mask_tool = MaskTool::Edit;
    }
}
fn finish(a: &mut App, p: Vec<MaskPoint>) {
    if let Some(c) = a.first(Some(TrackKind::Video)).filter(|_| p.len() > 2) {
        a.add_mask(&c.id, Mask::from_points(&p));
    }
}
/// How wide the clip is compared to its height, as it is shown.
pub fn shape_of(m: &crate::compose::M3) -> f64 {
    m[0].hypot(m[3]) / m[1].hypot(m[4]).max(1e-9)
}
/// Returns false when no tool is in use, so that the handles work.
pub fn tools(a: &mut App, ui: &mut Ui, r: Rect, k: f64, resp: &Response, l: &Place2) -> bool {
    let tool = a.ui.mask_tool;
    if tool == MaskTool::Edit {
        return false;
    }
    let (c, p) = (&l.c, ui.painter().with_clip_rect(r.expand(30.0).intersect(ui.clip_rect())));
    let mut d: Draw = ui.data(|d| d.get_temp(draw_id())).unwrap_or_default();
    let inv = inv3(l.m);
    let at = |q: Pos2| ap(&inv, (q.x - r.left()) as f64 / k, (q.y - r.top()) as f64 / k);
    let on = |x: f64, y: f64| {
        let q = ap(&l.m, x / 100.0, y / 100.0);
        r.min + vec2((q[0] * k) as f32, (q[1] * k) as f32)
    };
    let mouse = ui.input(|i| i.pointer.latest_pos());
    let (pressed, down, m) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers));
    let escape = ui.input(|i| i.key_pressed(Press::Escape));
    let over = resp.contains_pointer() && mouse.is_some_and(|q| r.expand(1.0).contains(q));
    if resp.hovered() {
        let cursor = if matches!(tool, MaskTool::Brush | MaskTool::Erase) { CursorIcon::None } else { CursorIcon::Crosshair };
        ui.ctx().set_cursor_icon(if over { cursor } else { CursorIcon::Default });
    }
    let now = c.masks.iter().find(|m| Some(&m.id) == a.ui.sel_mask.as_ref());
    let target = |k: MaskKind| now.filter(|m| m.kind == k).map(|m| m.id.clone());
    // Magic select works on the picture before it is flipped.
    let src = |x: f64, y: f64| {
        let f = |v: f64, flip: bool| (if flip { 1.0 - v } else { v }).clamp(0.0, 1.0);
        [f(x, c.tf.flip_h), f(y, c.tf.flip_v)]
    };
    let gold = Stroke::new(1.5, MARK);
    if let Some(q) = mouse {
        let u = at(q);
        let pc = [u[0] * 100.0, u[1] * 100.0];
        let start = pressed && over;
        match tool {
            MaskTool::Magic if start => {
                let id = target(MaskKind::Magic).unwrap_or_else(|| a.add_mask(&c.id, Mask::new(MaskKind::Magic)));
                let s = src(u[0], u[1]);
                ui.data_mut(|d| d.insert_temp(draw_id().with("wait"), pc));
                a.magic_click(&c.id, &id, s[0], s[1], !m.alt);
            }
            MaskTool::Box => {
                if start {
                    d.from = Some(pc);
                } else if let Some(f) = d.from {
                    let l = [on(f[0], f[1]), on(pc[0], f[1]), on(pc[0], pc[1]), on(f[0], pc[1])];
                    p.add(Shape::closed_line(l.to_vec(), gold));
                    if escape {
                        d.from = None;
                    } else if !down {
                        d.from = None;
                        if (pc[0] - f[0]).hypot(pc[1] - f[1]) > 1.0 {
                            let id = target(MaskKind::Magic).unwrap_or_else(|| a.add_mask(&c.id, Mask::new(MaskKind::Magic)));
                            a.ui.mask_tool = MaskTool::Box;
                            let (s, e) = (src(f[0] / 100.0, f[1] / 100.0), src(u[0], u[1]));
                            ui.data_mut(|d| d.insert_temp(draw_id().with("wait"), [(f[0] + pc[0]) / 2.0, (f[1] + pc[1]) / 2.0]));
                            a.magic_box(&c.id, &id, s, e);
                        }
                    }
                }
            }
            MaskTool::Drop if start => {
                if let Some(m2) = now.filter(|m| m.range.is_some()) {
                    let (u, v) = ((q.x - r.left()) / r.width(), (q.y - r.top()) / r.height());
                    a.pick_range(c.id.clone(), m2.id.clone(), u as f64, v as f64, m.shift);
                }
            }
            MaskTool::Brush | MaskTool::Erase => {
                let erase = tool == MaskTool::Erase || m.alt;
                if start {
                    let id = target(MaskKind::Brush).unwrap_or_else(|| a.add_mask(&c.id, Mask::new(MaskKind::Brush)));
                    a.doc.begin(if erase { "Erase mask" } else { "Paint mask" });
                    d.stroke = Some((id, Stroke2 { s: a.ui.brush.0, hard: a.ui.brush.1, erase, p: vec![] }));
                }
                if let Some((id, s)) = &mut d.stroke {
                    if escape {
                        a.doc.cancel();
                        d.stroke = None;
                    } else {
                        let cur = a.seq().clip(&c.id).and_then(|c| c.masks.iter().find(|m| m.id == *id)).cloned();
                        if let Some(m) = cur {
                            // Strokes belong to the mask, which can itself be moved, turned and resized.
                            let ar = shape_of(&l.m);
                            let (sn, cs) = m.rotation.at(l.f).to_radians().sin_cos();
                            let (dx, dy) = ((pc[0] - m.x.at(l.f)) * ar, pc[1] - m.y.at(l.f));
                            let x = (dx * cs + dy * sn) / (m.w.at(l.f) / 100.0) / ar + 50.0;
                            let y = (-dx * sn + dy * cs) / (m.h.at(l.f) / 100.0) + 50.0;
                            let round = |v: f64| (v * 100.0).round() / 100.0;
                            let n = s.p.len();
                            if n < 2 || (x - s.p[n - 2]).hypot(y - s.p[n - 1]) >= (s.s * 0.04).max(0.12) {
                                s.p.extend([round(x), round(y)]);
                                a.doc.live(|p| {
                                    if let Some(m) = p.seq_mut().clip_mut(&c.id).and_then(|c| c.masks.iter_mut().find(|m| m.id == *id)) {
                                        m.strokes.get_or_insert_default().push(s.clone());
                                    }
                                });
                            }
                        }
                        if !down {
                            a.doc.commit();
                            d.stroke = None;
                        }
                    }
                }
                if resp.hovered() {
                    let n = (a.ui.brush.0 / 100.0 * l.m[1].hypot(l.m[4]) * k / 2.0).max(2.0) as f32;
                    p.circle_stroke(q, n + 1.0, Stroke::new(1.0, Color32::from_black_alpha(150)));
                    p.circle_stroke(q, n, Stroke::new(1.0, if erase { BAD } else { Color32::WHITE }));
                }
            }
            MaskTool::Lasso => {
                if start {
                    d.lasso = vec![pc];
                } else if let Some(z) = d.lasso.last().copied() {
                    if escape {
                        d.lasso.clear();
                    } else if down {
                        if (pc[0] - z[0]).hypot(pc[1] - z[1]) >= 0.3 {
                            d.lasso.push(pc);
                        }
                    } else {
                        let l = std::mem::take(&mut d.lasso);
                        if l.len() >= 6 {
                            a.add_mask(&c.id, from_lasso(&l));
                        }
                    }
                }
                p.line(d.lasso.iter().map(|q| on(q[0], q[1])).collect(), gold);
            }
            MaskTool::Pen => {
                if resp.double_clicked() {
                    d.pen.pop();
                    finish(a, std::mem::take(&mut d.pen));
                } else if start {
                    if d.pen.len() > 2 && (on(d.pen[0].x, d.pen[0].y) - q).length() < 10.0 {
                        finish(a, std::mem::take(&mut d.pen));
                    } else {
                        d.pen.push(MaskPoint { x: pc[0], y: pc[1], ..Default::default() });
                        d.bending = true;
                    }
                } else if d.bending
                    && let Some(z) = d.pen.last_mut()
                {
                    let (x, y) = (pc[0] - z.x, pc[1] - z.y);
                    let (x, y) = if x.hypot(y) < 0.8 { (0.0, 0.0) } else { (x, y) };
                    (z.ox, z.oy, z.ix, z.iy) = (x, y, -x, -y);
                    d.bending = down;
                }
                pen_line(&p, &d.pen, on, Some(q).filter(|_| !d.bending));
            }
            _ => {}
        }
    }
    // Clicks that were made on this frame, and a circle where the app is still thinking.
    if let Some((m, md)) = now.filter(|m| m.kind == MaskKind::Magic).zip(a.doc.p.media_of(c)) {
        let un = |x: f64, y: f64| {
            let s = src(x, y);
            on(s[0] * 100.0, s[1] * 100.0)
        };
        for q in a.prompt_here(c, md, m).iter().flat_map(|h| &h.pts).filter(|q| q.l < 2) {
            let (o, w) = (un(q.x, q.y), Stroke::new(2.0, Color32::WHITE));
            p.circle(o, 7.0, if q.l == 1 { GREEN } else { RED }, Stroke::new(1.0, Color32::WHITE));
            p.line_segment([o - vec2(3.5, 0.0), o + vec2(3.5, 0.0)], w);
            if q.l == 1 {
                p.line_segment([o - vec2(0.0, 3.5), o + vec2(0.0, 3.5)], w);
            }
        }
        if a.work.list.iter().any(|t| t.kind == "select")
            && let Some(w) = ui.data(|d| d.get_temp::<[f64; 2]>(draw_id().with("wait")))
        {
            let t = ui.input(|i| i.time) as f32 * 4.0;
            p.circle_stroke(on(w[0], w[1]), 12.0 + t.sin() * 3.0, gold);
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|m| m.insert_temp(draw_id(), d));
    true
}
fn pen_line(p: &Painter, l: &[MaskPoint], on: impl Fn(f64, f64) -> Pos2, mouse: Option<Pos2>) {
    let s = Stroke::new(1.5, MARK);
    for w in l.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let q = [on(a.x, a.y), on(a.x + a.ox, a.y + a.oy), on(b.x + b.ix, b.y + b.iy), on(b.x, b.y)];
        p.add(egui::epaint::CubicBezierShape::from_points_stroke(q, false, Color32::TRANSPARENT, s));
    }
    if let (Some(a), Some(q)) = (l.last(), mouse) {
        p.line_segment([on(a.x, a.y), q], s);
    }
    for (i, a) in l.iter().enumerate() {
        if a.ox != 0.0 || a.oy != 0.0 {
            p.line_segment([on(a.x + a.ix, a.y + a.iy), on(a.x + a.ox, a.y + a.oy)], Stroke::new(1.0, MARK));
        }
        let c = if i == 0 { MARK } else { Color32::WHITE };
        p.rect(Rect::from_center_size(on(a.x, a.y), Vec2::splat(8.0)), 0.0, c, Stroke::new(1.0, DARK), StrokeKind::Middle);
    }
}
