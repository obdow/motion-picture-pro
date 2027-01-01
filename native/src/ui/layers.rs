//! The list of layers beside the timeline of a graphic: names, switches, what follows what, and every setting with its keyframes.
use super::inspector::BLENDS;
use super::pre::*;
use super::shell::{cmd, item, plain};
use crate::anim::{self, same};
use crate::ops::Ids;
use std::collections::{HashMap, HashSet};

pub const ROW: f32 = 22.0;
/// Which settings of a layer are listed below it.
#[derive(Clone, PartialEq, Debug)]
pub enum Reveal {
    All,
    Moving,
    /// Settings of the layer by their number in `TF`.
    Only(Vec<u8>),
    Effects,
    Masks,
}
#[derive(Clone, PartialEq, Debug)]
enum Drag {
    /// Layers on their way to another place in the stack.
    Stack(Vec<Id>),
    /// Looking for a layer to follow.
    Follow(Vec<Id>),
}
#[derive(Default)]
pub struct State {
    pub open: HashMap<Id, Reveal>,
    /// Groups of settings that are open or closed against their habit.
    turned: HashSet<String>,
    drag: Option<(Drag, Pos2)>,
}
/// One line below a layer: a group, or a setting with one or more values.
pub struct Line {
    key: String,
    name: String,
    deep: bool,
    /// For a group: whether it is open.
    group: Option<bool>,
    pub spots: Vec<Spot>,
}
const PLACE: [(&str, &[u8]); 7] = [
    ("Position", &[0, 1]),
    ("Scale", &[2]),
    ("Width and height", &[3, 4]),
    ("Rotation", &[5]),
    ("Tilt", &[6, 7]),
    ("Pivot", &[8, 9]),
    ("Opacity", &[10]),
];
fn sounds(c: &Clip, t: TrackKind) -> bool {
    c.kind == ClipKind::Media && t == TrackKind::Audio
}
/// All settings of a layer in groups: name, settings, and whether the group is usually open.
fn groups(a: &App, c: &Clip) -> Vec<(String, String, Vec<(String, Vec<Spot>)>, bool)> {
    let kind = a.seq().track_of(&c.id).map_or(TrackKind::Video, |t| t.kind);
    let short = |s: &Spot| {
        let n = s.name(c);
        n.split_once(": ").map_or(n.clone(), |x| x.1.to_string())
    };
    let mut out = vec![];
    if sounds(c, kind) {
        out.push(("sound".into(), "Sound".into(), vec![("Volume".into(), vec![Spot::Gain]), ("Pan".into(), vec![Spot::Pan])], true));
        for f in &c.audio.fx {
            let l: Vec<_> = f.params.keys().map(|k| Spot::Sound(f.id.clone(), k.clone())).map(|s| (short(&s), vec![s])).collect();
            let name = l.first().and_then(|l| l.1[0].name(c).split_once(": ").map(|x| x.0.to_string())).unwrap_or(f.kind.clone());
            out.push((f.id.to_string(), name, l, false));
        }
        return out;
    }
    for p in c.vector.iter().flat_map(|v| v.parts.iter().rev()) {
        let l = crate::vector::LINES.iter().filter(|l| p.uses(l.1[0]));
        let l = l.map(|(n, k)| (n.to_string(), k.iter().map(|k| Spot::Part(p.id.clone(), k.to_string())).collect())).collect();
        out.push((p.id.clone(), p.name.clone(), l, false));
    }
    for m in &c.masks {
        let l = [("Center", &[0u8, 1][..]), ("Size", &[2, 3]), ("Rotation", &[4]), ("Feather", &[5]), ("Opacity", &[6]), ("Expand", &[7])];
        let l = l.iter().map(|(n, k)| (n.to_string(), k.iter().map(|i| Spot::Mask(m.id.clone(), *i)).collect::<Vec<_>>()));
        out.push((
            m.id.to_string(),
            format!("Mask: {}", m.name.as_deref().unwrap_or("Mask")),
            l.filter(|l| l.1[0].get(c).is_some()).collect(),
            false,
        ));
    }
    for e in &c.effects {
        let Some(d) = crate::looks::effect(&e.kind) else { continue };
        let mut l: Vec<(String, Vec<Spot>)> = vec![];
        for p in &d.params {
            let s = Spot::Effect(e.id.clone(), p.k.clone());
            if s.get(c).is_some() {
                l.push((p.label.clone(), vec![s]));
            }
        }
        let mix = Spot::Effect(e.id.clone(), "_mix".into());
        if mix.get(c).is_some() {
            l.push(("Mix".into(), vec![mix]));
        }
        out.push((e.id.to_string(), d.name.clone(), l, false));
    }
    let l = PLACE.iter().filter(|p| c.kind != ClipKind::Adjustment || p.1[0] == anim::OPACITY);
    out.push((
        "place".into(),
        "Transform".into(),
        l.map(|(n, k)| (n.to_string(), k.iter().map(|i| Spot::Tf(*i)).collect())).collect(),
        true,
    ));
    out
}
/// The lines below a layer right now.
pub fn lines(a: &App, c: &Clip) -> Vec<Line> {
    let Some(r) = a.ui.layers.open.get(&c.id) else { return vec![] };
    let all = groups(a, c);
    let mut out = vec![];
    let put = |out: &mut Vec<Line>, g: &str, n: String, s: Vec<Spot>, deep: bool| {
        out.push(Line { key: format!("{}/{g}/{n}", c.id), name: n, deep, group: None, spots: s })
    };
    match r {
        Reveal::Only(l) => {
            for (n, k) in PLACE.iter().filter(|p| l.contains(&p.1[0])) {
                put(&mut out, "place", n.to_string(), k.iter().map(|i| Spot::Tf(*i)).collect(), false);
            }
        }
        Reveal::Moving => {
            let moving = anim::moving(c);
            let mut seen: HashSet<Spot> = HashSet::new();
            for (g, name, l, _) in all {
                for (n, s) in l.into_iter().filter(|l| l.1.iter().any(|s| moving.contains(s))) {
                    seen.extend(s.iter().cloned());
                    let n = if g == "place" || g == "sound" { n } else { format!("{name}: {n}") };
                    put(&mut out, &g, n, s, false);
                }
            }
            for s in moving.into_iter().filter(|s| !seen.contains(s)) {
                put(&mut out, "other", s.name(c), vec![s], false);
            }
            if out.is_empty() {
                put(&mut out, "none", "No keyframes".into(), vec![], false);
            }
        }
        r => {
            let own = |g: &str| match r {
                Reveal::Effects => c.effects.iter().any(|e| *e.id == *g),
                Reveal::Masks => c.masks.iter().any(|m| *m.id == *g),
                _ => true,
            };
            for (g, name, l, usual) in all.into_iter().filter(|g| own(&g.0)) {
                let key = format!("{}/{g}", c.id);
                let open = (usual || *r != Reveal::All) != a.ui.layers.turned.contains(&key);
                out.push(Line { key, name, deep: false, group: Some(open), spots: vec![] });
                if open {
                    l.into_iter().for_each(|(n, s)| put(&mut out, &g, n, s, true));
                }
            }
            if out.is_empty() {
                let n = if *r == Reveal::Masks { "No masks" } else { "No effects" };
                put(&mut out, "none", n.into(), vec![], false);
            }
        }
    }
    out
}
impl App {
    /// Shows some settings below the selected layers, or below all of them. Once more hides them.
    pub fn reveal_lines(&mut self, r: Reveal) {
        let sel = self.sel();
        let l: Vec<Arc<Clip>> = self.seq().clips().filter(|c| sel.is_empty() || sel.contains(&c.id)).cloned().collect();
        let l: Vec<Id> = l.iter().filter(|c| r != Reveal::Moving || !anim::moving(c).is_empty()).map(|c| c.id.clone()).collect();
        if l.is_empty() {
            return self.say("Nothing here has keyframes yet. Click the clock beside a setting to start");
        }
        let all = l.iter().all(|i| self.ui.layers.open.get(i) == Some(&r));
        for i in l {
            if all { _ = self.ui.layers.open.remove(&i) } else { _ = self.ui.layers.open.insert(i, r.clone()) }
        }
    }
    pub fn follow_layer(&mut self, ids: &[Id], to: Option<&Id>) {
        let (at, l) = (self.playhead(), ids.iter().cloned().collect::<Ids>());
        if to.is_some_and(|t| l.iter().all(|i| !self.seq().may_follow(i, t))) {
            return self.say("A layer cannot follow itself, or a layer that follows it");
        }
        self.edit_seq(if to.is_some() { "Follow layer" } else { "Stop following" }, |s| s.follow(&l, to, at));
    }
    /// Moves the selected layers up or down in the stack.
    pub fn restack(&mut self, up: bool, far: bool) {
        let ids = self.sel();
        let s = self.seq().clone();
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let l: Vec<&Arc<Clip>> = s.tracks.iter().filter(|t| t.kind == kind).flat_map(|t| &t.clips).collect();
            let own = |c: &Arc<Clip>| ids.contains(&c.id);
            let (Some(a), Some(b)) = (l.iter().position(|c| own(c)), l.iter().rposition(|c| own(c))) else { continue };
            // Sound tracks are listed from the top, pictures from the bottom.
            let up = up == (kind == TrackKind::Video);
            let over = match (up, far) {
                (true, true) => l.iter().rev().find(|c| !own(c)),
                (false, true) => None,
                (true, false) => l[b..].iter().find(|c| !own(c)),
                (false, false) => match l[..a].len() {
                    0 => continue,
                    n => l[..n - 1].last(),
                },
            };
            if up && over.is_none() {
                continue;
            }
            let (ids, over) = (ids.clone(), over.map(|c| c.id.clone()));
            self.edit_seq("Change order", |s| s.restack(&ids, over.as_ref()));
        }
    }
    /// An invisible layer that others can follow.
    pub fn add_null(&mut self) {
        let l = self.sel_of(TrackKind::Video);
        let n = Clip { name: "Null".into(), ..Clip::new(ClipKind::Null, 0, self.seq().duration()) };
        if let Some(id) = self.add_made(ClipKind::Null, Some(n), 0, None).filter(|_| !l.is_empty()) {
            self.follow_layer(&l, Some(&id));
        }
    }
    /// Puts the selected layers into the middle of the picture.
    pub fn center(&mut self) {
        let (ids, f) = (self.ui.sel.clone(), self.playhead());
        let (w, h) = (self.seq().width as f64, self.seq().height as f64);
        let by: std::collections::HashMap<Id, [f64; 2]> = ids
            .iter()
            .filter_map(|i| self.seq().clip(i))
            .map(|c| (c.id.clone(), super::viewer::Place2::of(self, c).way_to([w / 2.0, h / 2.0])))
            .collect();
        self.patch("Center in frame", &ids, false, |c| {
            let (t, Some(d)) = ((f - c.start) as f64, by.get(&c.id)) else { return };
            let (x, y) = (c.tf.x.at(t) + d[0], c.tf.y.at(t) + d[1]);
            c.tf.x.put(t, x);
            c.tf.y.put(t, y);
        });
    }
    /// Moves layers in time, so that they begin or end at the playhead. Trimming cuts them there instead.
    pub fn to_playhead(&mut self, e: Edge, trim: bool) {
        let (f, ids, lim) = (self.playhead(), self.sel(), crate::ops::Limits::of(&self.doc.p));
        if ids.is_empty() {
            return self.say("Select a layer first");
        }
        self.edit_seq(if trim { "Trim" } else { "Move" }, |s| {
            let l: Vec<(Id, i64)> =
                s.clips().filter(|c| ids.contains(&c.id)).map(|c| (c.id.clone(), if e == Edge::In { c.start } else { c.end() })).collect();
            let f = if e == Edge::Out { f + 1 } else { f };
            for (id, at) in l {
                if trim {
                    s.trim(&lim, &id, e, f - at, crate::ops::Trim::Normal);
                } else {
                    s.move_clips(&[id].into(), f - at, 0, 0, false);
                }
            }
        });
    }
    /// Lets a layer show only where another one is, and hides that one.
    fn set_window(&mut self, ids: &[Id], w: Option<Window>) {
        let (ids, n) = (ids.to_vec(), w.is_some());
        self.edit_seq(if n { "Show through layer" } else { "Show without another layer" }, |s| {
            for id in &ids {
                let w = w.clone().filter(|w| w.layer != *id);
                let new = w.as_ref().filter(|w| s.clip(id).is_some_and(|c| c.window.as_ref().is_none_or(|o| o.layer != w.layer)));
                let hide = new.and_then(|w| s.track_of(&w.layer).map(|t| t.id.clone()));
                if let Some(t) = hide.and_then(|t| s.track_mut(&t)) {
                    t.muted = true;
                }
                if let Some(c) = s.clip_mut(id) {
                    c.window = w;
                }
            }
        });
    }
}
pub fn icon(c: &Clip) -> &'static str {
    match c.kind {
        ClipKind::Text => "text",
        ClipKind::Vector | ClipKind::Shape => "star",
        ClipKind::Solid => "drop",
        ClipKind::Adjustment => "compare",
        ClipKind::Null => "target",
        _ => "film",
    }
}
/// A width for the list that leaves room for the layers in time.
pub fn width(a: &App, all: f32) -> f32 {
    a.prefs.layers.clamp(210.0, (all * 0.7).max(210.0))
}
/// What a click with the right button offers for a layer.
pub fn menu(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let many = a.ui.sel.len() > 1;
    let m = a.doc.p.media_of(c).cloned();
    let linked = m.as_ref().filter(|m| m.comp.is_some()).map(|m| m.path.clone());
    if let Some(f) = linked {
        if f.to_lowercase().ends_with(".svg") {
            if plain(ui, "Turn into shapes", true) {
                a.into_shapes(&c.id);
            }
        } else if plain(ui, "Open its file", true) {
            a.edit_graphic(&f);
        }
    } else if let Some(q) = m.and_then(|m| m.sequence_id.clone())
        && plain(ui, "Open composition", true)
    {
        a.open_seq(&q);
    }
    if c.vector.as_ref().is_some_and(|v| v.parts.len() > 1) && plain(ui, "Split shapes into layers", true) {
        a.split_shapes(&c.id);
    }
    if plain(ui, "Rename…", true) {
        rename(a, c);
    }
    cmd(a, ui, "dup", "", true, false);
    cmd(a, ui, "splitLayer", "", true, false);
    cmd(a, ui, "delete", "", true, false);
    ui.separator();
    cmd(a, ui, "nest", if many { "Group into a composition" } else { "Turn into a composition" }, true, false);
    cmd(a, ui, "center", "", true, false);
    if c.parent.is_some() && plain(ui, "Stop following", true) {
        let l = a.ui.sel.clone();
        a.follow_layer(&l, None);
    }
    ui.menu_button("     Order", |ui| {
        for id in ["layerTop", "layerUp", "layerDown", "layerBottom"] {
            cmd(a, ui, id, "", true, false);
        }
    });
    ui.menu_button("     Show settings", |ui| {
        for id in ["showPlace", "showScale", "showTurn", "showSeen", "showPivot", "showMoving", "showFx", "showMasks"] {
            cmd(a, ui, id, "", true, false);
        }
    });
    if c.kind == ClipKind::Media {
        ui.separator();
        cmd(a, ui, "speed", "Speed…", true, false);
    }
    ui.separator();
    cmd(a, ui, "copy", "", true, false);
    cmd(a, ui, "paste", "", a.can_paste(), false);
    cmd(a, ui, "pasteAttr", "Paste attributes…", a.has_attrs(), false);
}
pub fn rename(a: &mut App, c: &Clip) {
    let id = c.id.clone();
    a.rename("Rename layer", &c.name, move |a, v| a.patch("Rename", &[id], false, |c| c.name = v.clone()));
}
/// A small field that opens a list.
fn pick(ui: &mut Ui, r: Rect, id: egui::Id, t: &str, on: bool, hint: &str, list: impl FnOnce(&mut Ui)) {
    let b = ui.interact(r, id, Sense::click());
    ui.painter().rect_filled(r.shrink2(vec2(1.0, 2.0)), 3.0, if b.hovered() { RAISE2 } else { BG });
    let g = WidgetText::from(RichText::new(t).size(11.0).color(if on { INK } else { DIM }));
    let g = g.into_galley(ui, Some(egui::TextWrapMode::Truncate), r.width() - 10.0, Font::Body);
    ui.painter().galley(pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, INK);
    b.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{hint}: {t}")));
    egui::Popup::menu(&b).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
        ScrollArea::vertical().max_height(420.0).show(ui, list);
    });
    b.on_hover_text(hint);
}
struct Columns {
    name: f32,
    mode: Option<Rect>,
    through: Option<Rect>,
    follow: Option<Rect>,
}
/// The places of the columns in a row. Narrow lists leave some out.
fn columns(b: Rect) -> Columns {
    let mut right = b.right() - 6.0;
    let mut take = |w: f32, on: bool| {
        on.then(|| {
            right -= w + 3.0;
            Rect::from_min_max(pos2(right, b.top()), pos2(right + w, b.bottom()))
        })
    };
    let w = b.width();
    let follow = take(104.0, w > 320.0);
    let through = take(92.0, w > 520.0);
    let mode = take(74.0, w > 430.0);
    Columns { name: right, mode, through, follow }
}
/// The names of the columns, beside the clock.
pub fn titles(ui: &mut Ui, r: Rect) {
    let c = columns(r);
    let l = [(c.mode, "Blend"), (c.through, "Shows through"), (c.follow, "Follows")];
    for (b, t) in l {
        if let Some(b) = b {
            ui.painter().with_clip_rect(b).text(
                pos2(b.left() + 4.0, b.center().y),
                Align2::LEFT_CENTER,
                t,
                FontId::proportional(11.0),
                DIM,
            );
        }
    }
}
fn flag(ui: &mut Ui, at: Pos2, id: egui::Id, on: bool, icon: &'static str, hint: &str, name: &str) -> bool {
    let r = Rect::from_center_size(at, vec2(17.0, 18.0));
    let b = ui.interact(r, id, Sense::click());
    let c = if on { MARK } else { Color32::from_gray(if b.hovered() { 0xe0 } else { 0x96 }) };
    if icon == "solo" {
        ui.painter().circle(at, 4.0, if on { MARK } else { Color32::TRANSPARENT }, Stroke::new(1.0, c));
    } else {
        paint_icon(ui, icon, at, 11.0, c);
    }
    b.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{hint}: {name}")));
    b.on_hover_text(hint).clicked()
}
/// The list. `rows` holds the tracks with their height, from the top.
pub fn heads(a: &mut App, ui: &mut Ui, r: Rect, rows: &[(Arc<Track>, f32, f32)], sy: f32) {
    let s = a.seq().clone();
    let base = ui.scope_id().with("layers");
    let sel = a.sel();
    let mouse = ui.input(|i| i.pointer.latest_pos());
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        let mut under = None;
        for (n, (t, y, _)) in rows.iter().enumerate() {
            let Some(c) = t.clips.first().cloned() else { continue };
            let b = Rect::from_min_size(pos2(r.left(), r.top() - sy + y), vec2(r.width() - 1.0, ROW));
            let list = lines(a, &c);
            let whole = b.with_max_y(b.bottom() + list.len() as f32 * super::timeline::LANE);
            if mouse.is_some_and(|p| r.contains(p) && whole.contains(p)) {
                under = Some((n, c.id.clone()));
            }
            if !whole.intersects(r) {
                continue;
            }
            row(a, ui, base.with(&c.id), &s, t, &c, b, n + 1, sel.contains(&c.id));
            for (i, l) in list.iter().enumerate() {
                let q = Rect::from_min_size(
                    pos2(b.left(), b.bottom() + i as f32 * super::timeline::LANE),
                    vec2(b.width(), super::timeline::LANE),
                );
                if q.intersects(r) {
                    line(a, ui, base.with(&l.key), &c, l, q);
                }
            }
        }
        dragging(a, ui, r, rows, sy, under, mouse);
    });
    if rows.is_empty() {
        let t = "No layers yet. Draw a shape or write text in the picture, or drag something here.";
        let g = ui.painter().layout(t.into(), FontId::proportional(12.5), DIM, r.width() - 30.0);
        ui.painter().galley(r.min + vec2(15.0, 14.0), g, DIM);
    }
}
/// Layers on their way in the list, and the line to the one that will be followed.
fn dragging(a: &mut App, ui: &mut Ui, r: Rect, rows: &[(Arc<Track>, f32, f32)], sy: f32, under: Option<(usize, Id)>, mouse: Option<Pos2>) {
    let (Some((d, from)), Some(p)) = (a.ui.layers.drag.clone(), mouse) else { return };
    let (down, escape) = ui.input(|i| (i.pointer.primary_down(), i.key_pressed(Press::Escape)));
    if escape {
        a.ui.layers.drag = None;
        return;
    }
    let top = r.top() - sy;
    match &d {
        Drag::Stack(ids) => {
            if (p - from).length() < 4.0 {
                if !down {
                    a.ui.layers.drag = None;
                }
                return;
            }
            let Some(kind) = ids.first().and_then(|i| a.seq().track_of(i)).map(|t| t.kind) else { return };
            let l: Vec<&(Arc<Track>, f32, f32)> = rows.iter().filter(|q| q.0.kind == kind).collect();
            // Between which two rows it would go, counted from the top.
            let i = l.iter().position(|q| p.y < top + q.1 + q.2 / 2.0).unwrap_or(l.len());
            let y = l.get(i).map_or_else(|| l.last().map_or(0.0, |q| q.1 + q.2), |q| q.1);
            ui.painter().hline(r.x_range(), top + y - 1.0, Stroke::new(2.0, MARK));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if !down {
                let ids: Ids = ids.iter().cloned().collect();
                let id = |i: usize| l.get(i).and_then(|q| q.0.clips.first()).map(|c| c.id.clone());
                // Pictures count from the bottom, sound from the top.
                let l2 = if kind == TrackKind::Video {
                    (i..l.len()).filter_map(id).find(|c| !ids.contains(c))
                } else {
                    (0..i).rev().filter_map(id).find(|c| !ids.contains(c))
                };
                a.edit_seq("Change order", |s| s.restack(&ids, l2.as_ref()));
                a.ui.layers.drag = None;
            }
        }
        Drag::Follow(ids) => {
            let to = under.filter(|u| !ids.contains(&u.1));
            let l = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, base_id()));
            l.line_segment([from, p], Stroke::new(1.5, MARK));
            l.circle_filled(p, 3.0, MARK);
            if let Some((n, _)) = &to {
                let b = Rect::from_min_size(pos2(r.left(), top + rows[*n].1), vec2(r.width() - 1.0, ROW));
                ui.painter().rect_stroke(b, 2.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
            }
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if !down {
                if let Some((_, id)) = to {
                    a.follow_layer(ids, Some(&id));
                }
                a.ui.layers.drag = None;
            }
        }
    }
}
fn base_id() -> egui::Id {
    egui::Id::unique("follow line")
}
#[allow(clippy::too_many_arguments)]
fn row(a: &mut App, ui: &mut Ui, id: egui::Id, s: &Arc<Sequence>, t: &Arc<Track>, c: &Arc<Clip>, b: Rect, n: usize, on: bool) {
    let bg = ui.interact(b, id, Sense::click_and_drag());
    bg.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Layer {}", c.name)));
    let fill = if on { Color32::from_rgb(0x42, 0x3b, 0x24) } else { RAISE };
    ui.painter().rect_filled(b.with_max_y(b.bottom() - 1.0), 0.0, fill);
    if on {
        ui.painter().rect_filled(b.with_max_x(b.left() + 2.0), 0.0, MARK);
    }
    let m = ui.input(|i| i.modifiers);
    if (bg.clicked() || bg.drag_started()) && !t.locked {
        a.ui.focus = Focus::Timeline;
        let all: Vec<Id> = s.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
        let mut l = a.ui.sel.clone();
        if bg.drag_started() {
            if !on {
                l = vec![c.id.clone()];
            }
        } else if m.command {
            if on { l.retain(|i| *i != c.id) } else { l.push(c.id.clone()) }
        } else if let Some(first) = l.first().filter(|_| m.shift) {
            let at = |i: &Id| all.iter().position(|x| x == i).unwrap_or(0);
            let (x, y) = (at(first), at(&c.id));
            let first = first.clone();
            l = all[x.min(y)..=x.max(y)].iter().filter(|i| **i != first).cloned().collect();
            l.insert(0, first);
        } else {
            l = vec![c.id.clone()];
        }
        if bg.drag_started() {
            let at = ui.input(|i| i.pointer.press_origin()).unwrap_or(b.center());
            a.ui.layers.drag = Some((Drag::Stack(l.clone()), at));
        }
        a.set_sel(l);
    }
    if bg.double_clicked() {
        match a.doc.p.media_of(c).and_then(|m| m.sequence_id.clone()) {
            Some(q) => a.open_seq(&q),
            None => rename(a, c),
        }
    }
    if bg.secondary_clicked() && !on {
        a.set_sel([c.id.clone()]);
    }
    bg.context_menu(|ui| menu(a, ui, c));
    let y = b.center().y;
    let toggle = |a: &mut App, name: &str, f: fn(&mut Track)| a.edit_seq(name, |s| _ = s.track_mut(&t.id).map(f));
    let sound = t.kind == TrackKind::Audio;
    let eye = match (sound, t.muted) {
        (false, false) => "eye",
        (false, true) => "eyeoff",
        _ => "audio",
    };
    let shown = !t.muted;
    let x = |i: usize| pos2(b.left() + 13.0 + 17.0 * i as f32, y);
    if flag(ui, x(0), id.with("eye"), sound && shown, eye, if shown { "Hide" } else { "Show" }, &c.name) {
        toggle(a, "Show or hide layer", |t| t.muted ^= true);
    }
    if flag(ui, x(1), id.with("solo"), t.solo, "solo", "Show only this", &c.name) {
        toggle(a, "Show only this layer", |t| t.solo ^= true);
    }
    if flag(
        ui,
        x(2),
        id.with("lock"),
        t.locked,
        if t.locked { "lock" } else { "unlock" },
        if t.locked { "Unlock" } else { "Lock" },
        &c.name,
    ) {
        toggle(a, "Lock layer", |t| t.locked ^= true);
    }
    let open = a.ui.layers.open.contains_key(&c.id);
    let tw = Rect::from_center_size(x(3), vec2(16.0, 18.0));
    let e = ui.interact(tw, id.with("open"), Sense::click());
    paint_icon(ui, if open { "down" } else { "right" }, x(3), 8.0, if e.hovered() { INK } else { DIM });
    e.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, format!("Settings of {}", c.name)));
    if e.on_hover_text(if open { "Hide settings" } else { "Show all settings" }).clicked() {
        if open { _ = a.ui.layers.open.remove(&c.id) } else { _ = a.ui.layers.open.insert(c.id.clone(), Reveal::All) }
    }
    let p = ui.painter().clone();
    p.text(pos2(b.left() + 84.0, y), Align2::RIGHT_CENTER, n.to_string(), FontId::proportional(11.0), DIM);
    let col = super::timeline::color_of(&a.doc.p, c, t);
    p.rect_filled(Rect::from_center_size(pos2(b.left() + 97.0, y), Vec2::splat(15.0)), 3.0, col);
    let kind = if sound {
        "audio"
    } else if a.doc.p.media_of(c).is_some_and(|m| m.sequence_id.is_some()) {
        "seq"
    } else {
        icon(c)
    };
    paint_icon(ui, kind, pos2(b.left() + 97.0, y), 9.5, Color32::WHITE);
    let cols = columns(b);
    fonts_for(ui.ctx(), &c.name);
    let left = b.left() + 110.0;
    let g = WidgetText::from(RichText::new(super::timeline::title_of(c)).size(12.5).color(if shown { INK } else { DIM }));
    let g = g.into_galley(ui, Some(egui::TextWrapMode::Truncate), (cols.name - left - 4.0).max(10.0), Font::Body);
    p.galley(pos2(left, y - g.size().y / 2.0), g, INK);
    let ids: Vec<Id> = if on { a.ui.sel.clone() } else { vec![c.id.clone()] };
    if sound {
        return;
    }
    if let Some(r) = cols.mode.filter(|_| !matches!(c.kind, ClipKind::Adjustment | ClipKind::Null)) {
        let name = Blend::ALL.iter().zip(BLENDS).find(|b| *b.0 == c.blend).map_or("Normal", |b| b.1);
        pick(ui, r, id.with("mode"), name, c.blend != Blend::Normal, "Blend mode", |ui| {
            for (b, n) in Blend::ALL.iter().zip(BLENDS) {
                if item(ui, n, "", true, *b == c.blend) {
                    a.patch("Blend mode", &ids, false, |c| c.blend = *b);
                }
            }
        });
    }
    let others = |skip: &dyn Fn(&Clip) -> bool| -> Vec<(Id, String)> {
        let l = s.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips);
        l.filter(|o| o.id != c.id && !skip(o)).map(|o| (o.id.clone(), super::timeline::title_of(o))).collect()
    };
    if let Some(r) = cols.through.filter(|_| !matches!(c.kind, ClipKind::Adjustment | ClipKind::Null)) {
        let now = c.window.as_ref().and_then(|w| Some(super::timeline::title_of(s.clip(&w.layer)?)));
        pick(
            ui,
            r,
            id.with("through"),
            now.as_deref().unwrap_or("None"),
            now.is_some(),
            "Show this layer only where another one is",
            |ui| {
                if item(ui, "None", "", true, c.window.is_none()) {
                    a.set_window(&ids, None);
                }
                for (o, n) in others(&|o| matches!(o.kind, ClipKind::Adjustment | ClipKind::Null)) {
                    let how = c.window.as_ref().map_or(Through::Alpha, |w| w.how);
                    if item(ui, &n, "", true, c.window.as_ref().is_some_and(|w| w.layer == o)) {
                        a.set_window(&ids, Some(Window { layer: o, how }));
                    }
                }
                if let Some(w) = &c.window {
                    ui.separator();
                    for (h, n) in [
                        (Through::Alpha, "Where it is visible"),
                        (Through::NotAlpha, "Where it is not visible"),
                        (Through::Luma, "Where it is bright"),
                        (Through::NotLuma, "Where it is dark"),
                    ] {
                        if item(ui, n, "", true, w.how == h) {
                            a.set_window(&ids, Some(Window { how: h, ..w.clone() }));
                        }
                    }
                }
            },
        );
    }
    if let Some(r) = cols.follow {
        let [whip, r] = [r.with_max_x(r.left() + 18.0), r.with_min_x(r.left() + 18.0)];
        let e = ui.interact(whip, id.with("whip"), Sense::drag());
        paint_icon(ui, "link", whip.center(), 10.5, if e.hovered() { MARK } else { DIM });
        e.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Drag to the layer that {} should follow", c.name)));
        if e.drag_started() {
            a.ui.layers.drag = Some((Drag::Follow(ids.clone()), whip.center()));
        }
        e.on_hover_text("Drag to the layer that this one should follow").on_hover_cursor(CursorIcon::Crosshair);
        let now = c.parent.as_ref().and_then(|p| Some(super::timeline::title_of(s.clip(p)?)));
        pick(ui, r, id.with("follow"), now.as_deref().unwrap_or("None"), now.is_some(), "Follows another layer", |ui| {
            if item(ui, "None", "", true, now.is_none()) {
                a.follow_layer(&ids, None);
            }
            for (o, n) in others(&|o| !s.may_follow(&c.id, &o.id)) {
                if item(ui, &n, "", true, c.parent.as_ref() == Some(&o)) {
                    a.follow_layer(&ids, Some(&o));
                }
            }
        });
    }
}
/// How finely a value can be dragged, and its limits.
pub fn span_of(c: &Clip, s: &Spot) -> (Span<'static>, String) {
    let (lo, hi) = s.limits(c);
    let unit = s.unit(c);
    let step = match unit.as_str() {
        "px" => 1.0,
        _ if hi - lo <= 20.0 => 0.01,
        _ => 0.1,
    };
    (span(lo, hi).step(step), unit)
}
/// Writes values of a layer, and to the same settings of everything else that is selected with it.
pub fn write(a: &mut App, c: &Clip, l: &[(Spot, f64)], label: &str) {
    let (f, on) = (a.playhead(), a.ui.sel.contains(&c.id));
    let ids = if on { a.ui.sel.clone() } else { vec![c.id.clone()] };
    a.patch(label, &ids, true, |c| {
        let t = (f - c.start) as f64;
        for (s, v) in l {
            if let Some(p) = s.get_mut(c) {
                p.put(t, *v);
            }
        }
    });
}
pub fn is_color(l: &[Spot]) -> bool {
    use crate::vector::{FILL, LINE, SECOND};
    matches!(l, [Spot::Part(_, a), _, _] if [FILL, SECOND, LINE].iter().any(|c| c[0] == a))
}
/// Starts or ends the movement of a setting. It keeps the value that it has now.
pub fn animate(a: &mut App, c: &Clip, l: &[Spot], name: &str) {
    let t = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    let on = l.iter().any(|s| s.get(c).is_some_and(|p| p.animated()));
    let v: Vec<f64> = l.iter().map(|s| s.value(c, t)).collect();
    a.patch(&format!("{}: {name}", if on { "Remove keyframes" } else { "Animate" }), &[c.id.clone()], false, |c| {
        for (s, v) in l.iter().zip(&v) {
            let Some(p) = s.get_mut(c) else { continue };
            *p = Param::Num(*v);
            if !on {
                p.toggle_key(t);
            }
        }
    });
}
/// Adds keyframes at the playhead, or takes them away.
fn key_here(a: &mut App, c: &Clip, l: &[Spot], on: bool) {
    let t = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    a.patch(if on { "Delete keyframe" } else { "Add keyframe" }, &[c.id.clone()], false, |c| {
        let v: Vec<f64> = l.iter().map(|s| s.value(c, t)).collect();
        for (s, v) in l.iter().zip(v) {
            let Some(p) = s.get_mut(c) else { continue };
            match (on, p.keys().iter().any(|k| same(k.t, t))) {
                (true, true) => p.toggle_key(t),
                (false, false) if p.animated() => p.split_key(t),
                (false, false) => {
                    *p = Param::Num(v);
                    p.toggle_key(t);
                }
                _ => {}
            }
        }
    });
}
fn line(a: &mut App, ui: &mut Ui, id: egui::Id, c: &Arc<Clip>, l: &Line, b: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(b.with_max_y(b.bottom() - 1.0), 0.0, Color32::from_gray(0x26));
    let (y, x) = (b.center().y, b.left() + 64.0 + if l.deep { 16.0 } else { 0.0 });
    if let Some(open) = l.group {
        let e = ui.interact(b, id, Sense::click());
        paint_icon(ui, if open { "down" } else { "right" }, pos2(x + 6.0, y), 8.0, DIM);
        p.text(pos2(x + 16.0, y), Align2::LEFT_CENTER, &l.name, FontId::proportional(12.0), if e.hovered() { Color32::WHITE } else { INK });
        e.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, &l.name));
        if e.clicked() && !a.ui.layers.turned.remove(&l.key) {
            a.ui.layers.turned.insert(l.key.clone());
        }
        return;
    }
    if l.spots.is_empty() {
        p.text(pos2(x + 16.0, y), Align2::LEFT_CENTER, &l.name, FontId::proportional(12.0), DIM);
        return;
    }
    let t = (a.playhead() - c.start) as f64;
    let times = times(c, &l.spots);
    let moves = !times.is_empty();
    // The clock starts the movement of a setting.
    let e = ui.interact(Rect::from_center_size(pos2(x + 6.0, y), vec2(15.0, 16.0)), id.with("clock"), Sense::click());
    paint_icon(ui, "clock", pos2(x + 6.0, y), 11.0, if moves { MARK } else { Color32::from_gray(if e.hovered() { 0xd0 } else { 0x78 }) });
    e.widget_info(|| WidgetInfo::selected(Role::Button, true, moves, format!("Animate {}", l.name)));
    if e.on_hover_text(if moves { "Remove all keyframes of this setting" } else { "Animate this setting" }).clicked() {
        animate(a, c, &l.spots, &l.name);
    }
    if moves {
        let on = times.iter().any(|k| same(*k, t));
        let [u, v, w] = [13.0, 27.0, 41.0].map(|d| pos2(b.left() + d, y));
        let small = |at: Pos2, n: &str, icon: &'static str, size: f32, col: Color32, hint: &str| {
            let e = ui.interact(Rect::from_center_size(at, vec2(14.0, 16.0)), id.with(n), Sense::click());
            paint_icon(ui, icon, at, size, if e.hovered() { Color32::WHITE } else { col });
            e.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hint}: {}", l.name)));
            e.on_hover_text(hint).clicked()
        };
        let go = |k: Option<&f64>| k.map(|k| c.start + k.round() as i64);
        let (mut to, gray) = (None, Color32::from_gray(0x80));
        if small(u, "back", "back", 8.0, gray, "Previous keyframe") {
            to = go(times.iter().rev().find(|k| **k < t - 0.5));
        }
        let hint = if on { "Remove keyframe here" } else { "Add keyframe here" };
        let here = small(v, "here", "diamond", 9.0, if on { MARK } else { gray }, hint);
        if small(w, "next", "fwd", 8.0, gray, "Next keyframe") {
            to = go(times.iter().find(|k| **k > t + 0.5));
        }
        if here {
            key_here(a, c, &l.spots, on);
        }
        if let Some(f) = to {
            a.seek(f);
        }
    }
    let wide = (b.width() * 0.3).clamp(84.0, 170.0);
    let g = WidgetText::from(RichText::new(&l.name).size(12.0).color(Color32::from_gray(0xc8)));
    let g = g.into_galley(ui, Some(egui::TextWrapMode::Truncate), wide, Font::Body);
    p.galley(pos2(x + 17.0, y - g.size().y / 2.0), g, INK);
    let r = Rect::from_min_max(pos2(b.left() + 64.0 + 16.0 + 17.0 + wide + 4.0, b.top()), b.max - vec2(4.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(id).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        values(a, ui, c, &l.spots, &l.name);
    });
}
/// The fields with the values of a setting.
pub fn values(a: &mut App, ui: &mut Ui, c: &Clip, l: &[Spot], name: &str) {
    let t = (a.playhead() - c.start) as f64;
    let now: Vec<f64> = l.iter().map(|s| s.value(c, t)).collect();
    if is_color(l) {
        let h = now.iter().map(|v| format!("{:02x}", v.round().clamp(0.0, 255.0) as u8)).collect::<String>();
        if let Some(v) = color(ui, &format!("#{h}")) {
            let n = crate::paint::rgb(&v).map(|v| v as f64);
            write(a, c, &l.iter().cloned().zip(n).collect::<Vec<_>>(), name);
        }
        return;
    }
    let w = if l.len() > 1 { 62.0 } else { 70.0 };
    let space = ui.spacing().item_spacing.x;
    let (all, _) = ui.allocate_exact_size(vec2((w + space) * l.len() as f32 - space, 18.0), Sense::hover());
    for (i, s) in l.iter().enumerate() {
        let (sp, unit) = span_of(c, s);
        let r = Rect::from_min_size(all.min + vec2((w + space) * i as f32, 0.0), vec2(w, 18.0));
        let b = UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min));
        let v = number(&mut ui.new_child(b.id_salt(i)), now[i], Span { unit: &unit, ..sp }, w, &s.name(c));
        if let Some(v) = v {
            // Both values get a keyframe, so that they stay together.
            let all = l.iter().enumerate().map(|(j, s)| (s.clone(), if i == j { v } else { now[j] }));
            write(a, c, &all.filter(|x| l.len() == 1 || x.0 == *s || x.0.get(c).is_some_and(|p| p.animated())).collect::<Vec<_>>(), name);
        }
    }
}
/// The moments at which any of these settings has a keyframe.
pub fn times(c: &Clip, l: &[Spot]) -> Vec<f64> {
    let mut t: Vec<f64> = l.iter().filter_map(|s| s.get(c)).flat_map(|p| p.keys()).map(|k| k.t).collect();
    t.sort_by(|a, b| a.total_cmp(b));
    t.dedup_by(|a, b| same(*a, *b));
    t
}
