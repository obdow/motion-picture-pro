//! The keyframe graph: settings of a clip over time, as curves that can be bent with handles.
use super::pre::*;
use super::shell::plain;
use super::timeline::{WAYS, key_menu, sign};
use crate::anim::{self, same};
use std::collections::{HashMap, HashSet};

const COLORS: [Color32; 8] = [
    Color32::from_rgb(0xf2, 0xc7, 0x44),
    Color32::from_rgb(0x6f, 0xc3, 0xdf),
    Color32::from_rgb(0xe8, 0x7d, 0x6a),
    Color32::from_rgb(0x8f, 0xd1, 0x7c),
    Color32::from_rgb(0xc7, 0x97, 0xe8),
    Color32::from_rgb(0xf0, 0xa0, 0x4b),
    Color32::from_rgb(0x7d, 0x9b, 0xf2),
    Color32::from_rgb(0xe8, 0x8f, 0xc0),
];
type Range = (f64, f64);
#[derive(Clone)]
enum What {
    /// The first one was grabbed. Whether it was chosen before, and whether more are added.
    Keys(Vec<Dot>, bool, bool),
    /// Keyframe by time, and whether it is the handle after it.
    Handle(Spot, f64, bool),
    Band(Vec<Dot>),
    Seek,
}
struct Pull {
    what: What,
    from: Pos2,
    moved: bool,
    /// The scales stay as they were at the beginning.
    scales: HashMap<Spot, Range>,
}
#[derive(Default)]
pub struct Curves {
    /// Nothing means all of them.
    shown: HashSet<Spot>,
    /// The one with numbers on the left side.
    active: Option<Spot>,
    /// Shows how fast the values change.
    speed: bool,
    /// The visible part, in frames of the clip.
    view: Option<Range>,
    clip: Option<Id>,
    pull: Option<Pull>,
    /// Where the menu was opened: the setting, the frame, and the value there.
    menu: Option<(Spot, i64, Option<f64>)>,
}
impl Curves {
    pub fn only(&mut self, s: Spot) {
        self.shown = HashSet::from([s.clone()]);
        self.active = Some(s);
    }
}
fn short(v: f64) -> String {
    let t = if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
    if t == "-0" { "0".into() } else { t }
}
/// Round numbers for the scale.
fn step(size: f64) -> f64 {
    let p = 10f64.powf(size.max(1e-9).log10().floor());
    [1.0, 2.0, 5.0, 10.0].map(|k| k * p).into_iter().find(|s| *s >= size).unwrap_or(p * 10.0)
}
pub fn show(a: &mut App, ui: &mut Ui) {
    let Some(mut g) = a.ui.curves.take() else { return };
    if draw(a, ui, &mut g) {
        a.ui.curves = Some(g);
    } else {
        a.doc.commit();
    }
}
/// Says whether the graph stays open.
fn draw(a: &mut App, ui: &mut Ui, g: &mut Curves) -> bool {
    let mut open = true;
    // The clip of the chosen keyframes, or the first selected one that has any.
    let of = |a: &App| {
        let by_key = a.ui.keys.first().and_then(|d| a.seq().clip(&d.clip)).cloned();
        let l = [a.first(Some(TrackKind::Video)), a.first(Some(TrackKind::Audio))];
        let moves = |c: &Arc<Clip>| !anim::moving(c).is_empty();
        by_key.or_else(|| l.iter().flatten().find(|c| moves(c)).cloned()).or_else(|| l.into_iter().flatten().next())
    };
    let c = of(a);
    if c.as_ref().map(|c| &c.id) != g.clip.as_ref() && g.pull.is_none() {
        g.clip = c.as_ref().map(|c| c.id.clone());
        g.view = None;
        g.shown.retain(|s| c.as_ref().is_some_and(|c| s.get(c).is_some_and(|p| p.animated())));
    }
    let all = ui.max_rect();
    let list: Vec<Spot> = c.as_ref().map_or(vec![], |c| anim::moving(c));
    // A setting that is not animated any more must not hide the others.
    if !g.shown.is_empty() && !list.iter().any(|s| g.shown.contains(s)) {
        g.shown.clear();
    }
    let bar = Rect::from_min_size(all.min, vec2(all.width(), 28.0));
    ui.painter().rect_filled(bar, 0.0, PANEL);
    ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 3.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        header(a, ui, g, c.as_deref());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ib(ui, "x", "Close graph", false) {
                open = false;
            }
            // Once for the keyframes, and once more for the whole clip.
            let fit = c.as_ref().and_then(|c| {
                let all = || list.iter().filter_map(|s| s.get(c)).flat_map(|p| p.keys()).map(|k| k.t);
                let (a, b) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
                let n = c.dur as f64;
                let more = ((b - a) * 0.08).max(3.0);
                let v = ((a - more).max(0.0), (b + more).min(n));
                (b > a && v.1 - v.0 < n * 0.98).then_some(v)
            });
            let on = g.view.is_some() || fit.is_some();
            if super::shell::small(ui, on, "Fit", "Show all keyframes, or the whole clip".into()) {
                g.view = if g.view == fit { None } else { fit };
            }
        });
    });
    let rest = all.with_min_y(bar.bottom());
    let Some(c) = c.filter(|_| !list.is_empty()) else {
        ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| {
            let Some(c) = of(a) else { return empty(ui, "Select a clip to animate its settings") };
            empty(
                ui,
                "This clip has no keyframes yet.\n\nChoose a setting here, or click the diamond next to one in the panel on the right.",
            );
            ui.add_space(8.0);
            ui.vertical_centered(|ui| add_setting(a, ui, g, &c, &list));
        });
        return open;
    };
    let side = rest.with_max_x(rest.left() + (rest.width() * 0.3).clamp(110.0, 190.0));
    names(a, ui, g, &c, &list, side);
    graph(a, ui, g, &c, &list, rest.with_min_x(side.right() + 1.0));
    open
}
/// Adds a keyframe to a setting that has none yet, and shows it.
fn add_setting(a: &mut App, ui: &mut Ui, g: &mut Curves, c: &Arc<Clip>, list: &[Spot]) {
    let sound = a.seq().find(&c.id).is_some_and(|x| a.seq().tracks[x.0].kind == TrackKind::Audio);
    let groups: &[(&str, fn(&Spot) -> bool)] = if sound {
        &[
            ("Sound", |s| matches!(s, Spot::Gain | Spot::Pan)),
            ("Sound effects", |s| matches!(s, Spot::Sound(..))),
            ("", |s| *s == Spot::Speed),
        ]
    } else {
        &[
            ("Picture", |s| matches!(s, Spot::Tf(_))),
            ("Effects", |s| matches!(s, Spot::Effect(..))),
            ("Color", |s| matches!(s, Spot::Grade(..))),
            ("Masks", |s| matches!(s, Spot::Mask(..))),
            ("", |s| *s == Spot::Speed),
        ]
    };
    let r = ui.menu_button(RichText::new("Animate a setting").size(12.0), |ui| {
        let free: Vec<Spot> = anim::all(c).into_iter().filter(|s| !list.contains(s)).collect();
        for (title, own) in groups {
            let l: Vec<&Spot> = free.iter().filter(|s| own(s)).collect();
            let mut one = |ui: &mut Ui| {
                for s in &l {
                    if plain(ui, &s.name(c), true) {
                        a.add_key(c, s, a.playhead() - c.start, None);
                        if !g.shown.is_empty() {
                            g.shown.insert((*s).clone());
                        }
                        g.active = Some((*s).clone());
                    }
                }
            };
            if l.is_empty() {
            } else if title.is_empty() {
                one(ui);
            } else {
                ui.menu_button(format!("     {title}"), |ui| ScrollArea::vertical().max_height(420.0).show(ui, one));
            }
        }
    });
    r.response.on_hover_text("Adds the first keyframe at the playhead");
}
/// Whether the playhead is on the clip, and the frame counted from its start.
fn here(a: &App, c: &Clip) -> Option<i64> {
    Some(a.playhead() - c.start).filter(|t| (0..=c.dur).contains(t))
}
fn has(c: &Clip, s: &Spot, t: i64) -> bool {
    s.get(c).is_some_and(|p| p.keys().iter().any(|k| same(k.t, t as f64)))
}
fn header(a: &mut App, ui: &mut Ui, g: &mut Curves, c: Option<&Clip>) {
    if let Some(v) = seg(ui, g.speed, &[(false, "Value"), (true, "Rate")]) {
        g.speed = v;
    }
    ui.add_space(4.0);
    if let Some((c, s)) = c.zip(g.active.clone()).filter(|(c, s)| s.get(c).is_some_and(|p| p.animated())) {
        let locked = a.seq().find(&c.id).is_none_or(|x| a.seq().tracks[x.0].locked);
        let t = here(a, c);
        let (on, hint) = match t {
            _ if locked => (false, "The track is locked".to_string()),
            None => (false, "Move the playhead onto the clip first".to_string()),
            Some(t) if has(c, &s, t) => (false, "There is a keyframe at the playhead already".to_string()),
            Some(_) => (true, format!("Adds one for {} at the playhead. Double-clicking in the graph adds one there.", s.name(c))),
        };
        let b = ui.add_enabled(on, Button::new(RichText::new("Add keyframe").size(12.0)).min_size(vec2(0.0, 20.0)));
        if b.on_hover_text(&hint).on_disabled_hover_text(&hint).clicked()
            && let Some(t) = t
        {
            a.add_key(c, &s, t, None);
        }
    }
    ui.add_space(4.0);
    let first = a.ui.keys.first().cloned().and_then(|d| {
        let k = d.spot.get(c?)?.keys().to_vec();
        let i = k.iter().position(|q| same(q.t, d.t))?;
        Some((d, k, i))
    });
    let now = first.as_ref().and_then(|(_, k, i)| anim::way(k, *i));
    let wide = ui.available_width() > 420.0;
    for (w, n) in WAYS {
        let on = first.is_some();
        let hint = match w {
            Way::Linear => "Linear: the same speed all the way",
            Way::Ease => "Ease: slows down into the keyframe and starts slowly from it",
            Way::In => "Ease in: slows down into the keyframe",
            Way::Out => "Ease out: starts slowly from the keyframe",
            Way::Hold => "Hold: stays, then jumps to the next keyframe",
        };
        let t = ui.painter().layout_no_wrap(n.into(), FontId::proportional(12.0), if on { INK } else { DIM });
        let (r, resp) = ui
            .allocate_exact_size(vec2(if wide { t.size().x + 23.0 } else { 20.0 }, 20.0), if on { Sense::click() } else { Sense::hover() });
        let fill = if now == Some(w) {
            Color32::from_rgb(0x6d, 0x5d, 0x25)
        } else if resp.hovered() && on {
            RAISE2
        } else {
            RAISE
        };
        ui.painter().rect_filled(r, 3.0, fill);
        sign(ui.painter(), pos2(r.left() + 10.0, r.center().y), 4.5, Some(w), if on { INK } else { Color32::from_gray(0x66) }, false);
        if wide {
            ui.painter().galley(pos2(r.left() + 18.0, r.center().y - t.size().y / 2.0), t, INK);
        }
        resp.widget_info(|| WidgetInfo::selected(Role::Button, on, now == Some(w), format!("Keyframe: {n}")));
        if resp.on_hover_text(hint).clicked() {
            a.ease_keys(w);
        }
    }
    ui.add_space(4.0);
    let (Some((d, k, i)), Some(c)) = (first, c) else { return };
    if ib(ui, "trash", a.hint("Delete the chosen keyframes", "delete"), false) {
        return a.delete_keys();
    }
    let room = ui.available_width() - 60.0;
    if room > 66.0 {
        let unit: String = d.spot.unit(c);
        let (lo, hi) = d.spot.limits(c);
        let s = span(lo, hi).step(0.01);
        if let Some(v) = number(ui, k[i].v, s, 62.0, "Value of the chosen keyframes") {
            let l: Vec<Dot> = a.ui.keys.iter().filter(|x| x.spot == d.spot).cloned().collect();
            a.tune_seq("Edit keyframe", |s| {
                anim::each_spot(s, &l, |c, s, t| s.get_mut(c).into_iter().for_each(|p| p.move_keys(t, 0.0, |_| v.clamp(lo, hi), false)))
            });
        }
        if room > 90.0 && !unit.is_empty() {
            ui.label(dim(unit));
        }
    }
    if room > 190.0 {
        ui.label(dim("at frame"));
        if let Some(v) = number(ui, k[i].t, span(0.0, c.dur as f64), 50.0, "Frame of the chosen keyframes") {
            let l = a.ui.keys.clone();
            a.move_dots("Move keyframes", &l, (v - k[i].t).round() as i64);
        }
    }
}
fn color_of(list: &[Spot], s: &Spot) -> Color32 {
    COLORS[list.iter().position(|x| x == s).unwrap_or(0) % COLORS.len()]
}
/// The animated settings on the left side.
fn names(a: &mut App, ui: &mut Ui, g: &mut Curves, c: &Arc<Clip>, list: &[Spot], r: Rect) {
    ui.painter().rect_filled(r, 0.0, PANEL);
    let f = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ScrollArea::vertical().id_salt("curve names").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let many = g.shown.len();
            if many > 0 && list.len() > 1 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    if link(ui, "Show all").clicked() {
                        g.shown.clear();
                    }
                });
            }
            for s in list {
                let on = g.shown.is_empty() || g.shown.contains(s);
                let (b, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let p = ui.painter().with_clip_rect(b.intersect(ui.clip_rect()));
                if resp.hovered() {
                    p.rect_filled(b, 0.0, RAISE);
                }
                let eye = Rect::from_min_size(b.min, vec2(22.0, 22.0));
                let q = ui.interact(eye, resp.id.with("shown"), Sense::click());
                let col = color_of(list, s);
                if on {
                    p.circle_filled(eye.center(), 4.5, col);
                } else {
                    p.circle_stroke(eye.center(), 4.0, Stroke::new(1.5, col.gamma_multiply(0.6)));
                }
                // The same diamond as beside the settings: it adds a keyframe at the playhead, or removes it.
                let gem = Rect::from_min_max(pos2(b.right() - 21.0, b.top()), b.max);
                let k = ui.interact(gem, resp.id.with("key"), Sense::click());
                let t = here(a, c);
                let there = t.is_some_and(|t| has(c, s, t));
                let tint = if t.is_none() {
                    Color32::from_gray(0x55)
                } else if there || k.hovered() {
                    MARK
                } else {
                    DIM
                };
                let m = gem.center();
                let shape = [vec2(0.0, -4.5), vec2(4.5, 0.0), vec2(0.0, 4.5), vec2(-4.5, 0.0)].map(|d| m + d).to_vec();
                p.add(Shape::convex_polygon(shape, if there { tint } else { Color32::TRANSPARENT }, Stroke::new(1.3, tint)));
                let v = p.layout_no_wrap(short(s.value(c, f)), FontId::proportional(11.5), DIM);
                let x1 = gem.left() - v.size().x - 3.0;
                p.galley(pos2(x1, b.center().y - v.size().y / 2.0), v, DIM);
                let ink = if g.active.as_ref() == Some(s) {
                    Color32::WHITE
                } else if on {
                    INK
                } else {
                    DIM
                };
                let name = s.name(c);
                let p = p.with_clip_rect(b.with_max_x(x1 - 4.0).intersect(p.clip_rect()));
                p.text(pos2(eye.right(), b.center().y), Align2::LEFT_CENTER, &name, FontId::proportional(12.0), ink);
                q.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("Show {name} in the graph")));
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Show only {name}")));
                let hint = if there { "Remove the keyframe at the playhead" } else { "Add a keyframe at the playhead" };
                k.widget_info(|| WidgetInfo::selected(Role::Button, t.is_some(), there, format!("{hint}: {name}")));
                if k.on_hover_text(if t.is_some() { hint } else { "Move the playhead onto the clip first" }).clicked() {
                    if let Some(t) = t {
                        g.active = Some(s.clone());
                        if there {
                            a.ui.keys = vec![Dot { clip: c.id.clone(), spot: s.clone(), t: t as f64 }];
                            a.delete_keys();
                        } else {
                            a.add_key(c, s, t, None);
                        }
                    }
                } else if q.on_hover_text("Show or hide this setting").clicked() {
                    if g.shown.is_empty() {
                        g.shown = list.iter().cloned().collect();
                    }
                    if !g.shown.remove(s) {
                        g.shown.insert(s.clone());
                    }
                } else if resp.on_hover_text(format!("{name}\nClick to show only this one")).clicked() {
                    g.only(s.clone());
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                add_setting(a, ui, g, c, list);
            });
            ui.add_space(6.0);
        });
    });
}
/// Where frames and values are on screen.
#[derive(Clone)]
struct Map {
    r: Rect,
    t: Range,
}
impl Map {
    fn x(&self, t: f64) -> f32 {
        self.r.left() + ((t - self.t.0) / (self.t.1 - self.t.0) * self.r.width() as f64) as f32
    }
    fn t(&self, x: f32) -> f64 {
        self.t.0 + (x - self.r.left()) as f64 / self.r.width() as f64 * (self.t.1 - self.t.0)
    }
    fn y(&self, v: f64, s: Range) -> f32 {
        self.r.bottom() - ((v - s.0) / (s.1 - s.0) * self.r.height() as f64) as f32
    }
    fn v(&self, y: f32, s: Range) -> f64 {
        s.0 + (self.r.bottom() - y) as f64 / self.r.height() as f64 * (s.1 - s.0)
    }
}
struct Knob {
    spot: Spot,
    t: f64,
    after: bool,
    at: Pos2,
    /// The keyframe it belongs to.
    from: Pos2,
}
fn graph(a: &mut App, ui: &mut Ui, g: &mut Curves, c: &Arc<Clip>, list: &[Spot], area: Rect) {
    const RULER: f32 = 18.0;
    let resp = ui.interact(area, ui.scope_id().with("graph"), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Keyframe graph"));
    let (fps, n) = (a.fps(), c.dur.max(1) as f64);
    let whole = (0.0, n);
    // The wheel zooms with Ctrl or Alt, and otherwise scrolls, like in the timeline.
    let view = g.view.unwrap_or(whole);
    let body = Rect::from_min_max(pos2(area.left() + 46.0, area.top() + RULER + 12.0), pos2(area.right() - 14.0, area.bottom() - 12.0));
    let m = Map { r: body, t: view };
    let (at, keys) = (mouse_at(ui), ui.input(|i| i.modifiers));
    if resp.hovered() && g.pull.is_none() {
        let (d, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta() as f64));
        let zoom = if keys.alt && d.y != 0.0 { (d.y as f64 * 0.005).exp() } else { zoom };
        let size = view.1 - view.0;
        let mut new = view;
        if zoom != 1.0 {
            let t = at.map_or(view.0, |p| m.t(p.x)).clamp(view.0, view.1);
            let s = (size / zoom).clamp(4.0f64.min(n), n);
            let u = (t - view.0) / size;
            new = (t - u * s, t - u * s + s);
        } else if d != Vec2::ZERO {
            let by = -(if d.x.abs() > d.y.abs() { d.x } else { d.y }) as f64 / body.width() as f64 * size;
            new = (view.0 + by, view.1 + by);
        }
        let s = new.1 - new.0;
        let from = new.0.clamp(0.0, (n - s).max(0.0));
        g.view = (s < n - 0.01).then_some((from, from + s));
    }
    let m = Map { r: body, t: g.view.unwrap_or(whole) };
    let shown: Vec<&Spot> = list.iter().filter(|s| g.shown.is_empty() || g.shown.contains(*s)).collect();
    if g.active.as_ref().is_none_or(|s| !shown.contains(&s)) {
        g.active = shown.first().map(|s| (*s).clone());
    }
    let speed = g.speed;
    let value = |k: &[Key], p: &Param, t: f64| if speed { anim::rate(k, t, true) * fps } else { p.at(t) };
    let samples = (body.width() / 2.0).max(8.0) as usize;
    let mut lines: Vec<(&Spot, Vec<(f64, f64)>, Range)> = vec![];
    for s in &shown {
        let Some(p) = s.get(c) else { continue };
        let k = p.keys();
        let mut ts: Vec<f64> = (0..=samples).map(|i| m.t.0 + (m.t.1 - m.t.0) * i as f64 / samples as f64).collect();
        // Jumps are drawn upright.
        ts.extend(k.iter().flat_map(|k| [k.t - 0.001, k.t]).filter(|t| (m.t.0..=m.t.1).contains(t)));
        ts.sort_by(f64::total_cmp);
        let l: Vec<(f64, f64)> = ts.into_iter().map(|t| (t, value(k, p, t))).collect();
        let mut r = l.iter().fold((f64::MAX, f64::MIN), |r, x| (r.0.min(x.1), r.1.max(x.1)));
        if speed {
            r = (r.0.min(0.0), r.1.max(0.0));
        }
        let size = if r.1 - r.0 > 1e-6 { (r.1 - r.0) * 0.12 } else { (r.1.abs() * 0.2).max(1.0) };
        let r = (r.0 - size, r.1 + size);
        lines.push((s, l, g.pull.as_ref().and_then(|p| p.scales.get(*s)).copied().unwrap_or(r)));
    }
    let scale = |s: &Spot| lines.iter().find(|l| l.0 == s).map_or((0.0, 1.0), |l| l.2);

    // ---- drawing
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    p.rect_filled(area, 0.0, Color32::from_rgb(0x1c, 0x1c, 0x1c));
    let ruler = area.with_max_y(area.top() + RULER);
    p.rect_filled(ruler, 0.0, Color32::from_gray(0x23));
    let per = body.width() as f64 / (m.t.1 - m.t.0);
    let one = fps.round().max(1.0);
    let steps = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .filter(|s| *s < one)
        .chain([0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 1800.0].map(|s| (s * one).round()));
    let gap = steps.into_iter().find(|s| s * per >= 74.0).unwrap_or(one * 3600.0);
    let mut t = (m.t.0 / gap).ceil() * gap;
    while t <= m.t.1 {
        let x = m.x(t).round() + 0.5;
        p.vline(x, ruler.bottom()..=area.bottom(), Stroke::new(1.0, Color32::from_gray(0x28)));
        let s = crate::time::timecode(c.start + t as i64, a.seq().fps);
        p.text(pos2(x, ruler.center().y), Align2::CENTER_CENTER, s, FontId::proportional(10.5), DIM);
        t += gap;
    }
    if let Some(s) = &g.active {
        let (r, col) = (scale(s), color_of(list, s));
        let gap = step((r.1 - r.0) / (body.height() as f64 / 34.0).max(1.0));
        let mut v = (r.0 / gap).ceil() * gap;
        while v <= r.1 {
            let y = m.y(v, r).round() + 0.5;
            p.hline(body.left()..=area.right(), y, Stroke::new(1.0, Color32::from_gray(if v.abs() < gap * 0.01 { 0x44 } else { 0x2c })));
            let digits = (-gap.log10()).ceil().clamp(0.0, 3.0) as usize;
            let v2 = format!("{:.digits$}", if v.abs() < gap * 0.01 { 0.0 } else { v });
            p.text(pos2(body.left() - 6.0, y), Align2::RIGHT_CENTER, v2, FontId::proportional(10.5), col.gamma_multiply(0.8));
            v += gap;
        }
        let unit = s.unit(c);
        let unit = if speed { format!("{unit} per second") } else { unit };
        p.text(area.left_top() + vec2(6.0, RULER + 8.0), Align2::LEFT_CENTER, unit.trim(), FontId::proportional(10.0), DIM);
    }
    let inner = p.with_clip_rect(area.with_min_y(ruler.bottom()).with_min_x(body.left() - 8.0).intersect(p.clip_rect()));
    for (s, l, r) in &lines {
        let active = g.active.as_ref() == Some(*s);
        let col = color_of(list, s).gamma_multiply(if active || lines.len() == 1 { 1.0 } else { 0.7 });
        let pts: Vec<Pos2> = l.iter().map(|(t, v)| pos2(m.x(*t), m.y(*v, *r))).collect();
        inner.add(Shape::line(pts, Stroke::new(if active { 2.0 } else { 1.3 }, col)));
    }
    let chosen = |a: &App, s: &Spot, t: f64| a.ui.keys.iter().any(|d| d.clip == c.id && d.spot == *s && same(d.t, t));
    let mut dots: Vec<(Dot, Pos2, usize)> = vec![];
    let mut knobs: Vec<Knob> = vec![];
    for (s, _, r) in &lines {
        let k = s.get(c).map_or(&[][..], |p| p.keys());
        for (i, q) in k.iter().enumerate() {
            let rate = |after| anim::rate(k, q.t, after) * fps;
            let here = |after: bool| pos2(m.x(q.t), m.y(if speed { rate(after) } else { q.v }, *r));
            let last = i + 1 == k.len();
            dots.push((Dot { clip: c.id.clone(), spot: (*s).clone(), t: q.t }, here(!last), i));
            if !chosen(a, s, q.t) || a.ui.keys.len() > 12 {
                continue;
            }
            for after in [false, true] {
                let Some(j) = (if after { Some(i) } else { i.checked_sub(1) }).filter(|j| j + 1 < k.len() && k[*j].e != Ease::Hold) else {
                    continue;
                };
                let (o, e) = (&k[j], &k[j + 1]);
                let mut b = anim::bezier(o.e);
                // A handle that hides in its keyframe is shown on the straight line, so that it can be grabbed.
                let (x, y) = if after { (b[0], b[1]) } else { (1.0 - b[2], 1.0 - b[3]) };
                if x.abs() < 0.01 && y.abs() < 0.01 {
                    let l = anim::bezier(Ease::Linear);
                    if after { (b[0], b[1]) = (l[0], l[1]) } else { (b[2], b[3]) = (l[2], l[3]) }
                }
                let (u, w) = if after { (b[0], b[1]) } else { (b[2], b[3]) };
                let x = m.x(o.t + (e.t - o.t) * u);
                let y = if speed { here(after).y } else { m.y(o.v + (e.v - o.v) * w, *r) };
                knobs.push(Knob { spot: (*s).clone(), t: q.t, after, at: pos2(x, y), from: here(after) });
            }
        }
    }
    for q in &knobs {
        inner.line_segment([q.from, q.at], Stroke::new(1.0, Color32::from_gray(0x9a)));
        inner.circle_filled(q.at, 4.0, color_of(list, &q.spot));
        inner.circle_stroke(q.at, 4.0, Stroke::new(1.0, Color32::from_gray(0x1c)));
    }
    for (d, at, i) in &dots {
        let on = chosen(a, &d.spot, d.t);
        let k = d.spot.get(c).map_or(&[][..], |p| p.keys());
        sign(&inner, *at, 5.5, anim::way(k, *i), if on { Color32::WHITE } else { color_of(list, &d.spot) }, on);
    }
    let x = m.x((a.playhead() - c.start) as f64);
    if x >= body.left() - 1.0 {
        p.vline(x, ruler.top() + 6.0..=area.bottom(), Stroke::new(1.5, MARK));
    }

    // ---- the mouse
    let Some(q) = at else { return };
    let grab = |d: &Vec<(Dot, Pos2, usize)>| {
        let near = d.iter().filter(|x| (x.1 - q).length() < 9.0);
        near.min_by(|a, b| (a.1 - q).length().total_cmp(&(b.1 - q).length())).map(|x| x.0.clone())
    };
    let on_line = || {
        let t = m.t(q.x).round().clamp(0.0, n);
        let l = lines.iter().filter_map(|(s, _, r)| {
            let p = s.get(c)?;
            let d = (m.y(value(p.keys(), p, m.t(q.x)), *r) - q.y).abs();
            (d < 9.0).then_some(((*s).clone(), t, d))
        });
        l.min_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.0, x.1))
    };
    let locked = a.seq().find(&c.id).is_none_or(|x| a.seq().tracks[x.0].locked);
    // On a line, a new keyframe changes nothing. Beside one, it takes the value that was clicked.
    let spot = |g: &Curves| {
        on_line().map(|(s, t)| (s, t as i64, None)).or_else(|| {
            let s = g.active.clone()?;
            let v = (!speed).then(|| m.v(q.y, scale(&s)));
            Some((s, m.t(q.x).round().clamp(0.0, n) as i64, v))
        })
    };
    let below = q.y > ruler.bottom() && q.x > body.left() - 8.0;
    if a.ui.keys.is_empty() && !locked && g.pull.is_none() {
        let at = pos2(body.right(), area.bottom() - 9.0);
        inner.text(at, Align2::RIGHT_CENTER, "Double-click to add a keyframe", FontId::proportional(11.0), Color32::from_gray(0x80));
    }
    if resp.secondary_clicked() {
        g.menu = spot(g).filter(|_| below && !locked && grab(&dots).is_none());
        match grab(&dots) {
            Some(d) if a.ui.keys.contains(&d) => {}
            Some(d) => a.ui.keys = vec![d],
            None => {}
        }
    }
    resp.context_menu(|ui| {
        if let Some((s, t, v)) = g.menu.clone() {
            if plain(ui, "Add keyframe here", true) {
                a.add_key(c, &s, t, v);
            }
            ui.separator();
        }
        key_menu(a, ui)
    });
    if g.pull.is_none() && resp.contains_pointer() {
        let knob = knobs.iter().find(|k| (k.at - q).length() < 8.0);
        let icon = if knob.is_some() {
            CursorIcon::Grab
        } else if grab(&dots).is_some() {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Default
        };
        ui.ctx().set_cursor_icon(icon);
        if ui.input(|i| i.pointer.primary_pressed()) {
            a.ui.focus = Focus::Timeline;
            let scales = lines.iter().map(|l| (l.0.clone(), l.2)).collect();
            let what = if q.y < ruler.bottom() {
                a.pause();
                Some(What::Seek)
            } else if locked {
                None
            } else if let Some(k) = knob {
                a.doc.begin("Bend keyframe curve");
                Some(What::Handle(k.spot.clone(), k.t, k.after))
            } else if let Some(d) = grab(&dots) {
                g.active = Some(d.spot.clone());
                let (was, more) = (a.ui.keys.contains(&d), keys.shift || keys.command);
                match (was, more) {
                    (true, true) => {
                        a.ui.keys.retain(|x| *x != d);
                        None
                    }
                    _ => {
                        if !was {
                            if !more {
                                a.ui.keys.clear();
                            }
                            a.ui.keys.push(d.clone());
                        }
                        let mut l = a.ui.keys.clone();
                        l.sort_by_key(|x| *x != d);
                        a.doc.begin(if keys.alt { "Copy keyframes" } else { "Move keyframes" });
                        Some(What::Keys(l, was, more))
                    }
                }
            } else if let Some((s, t)) = on_line().filter(|_| keys.command) {
                a.add_key(c, &s, t as i64, None);
                None
            } else {
                if !keys.shift {
                    a.ui.keys.clear();
                }
                Some(What::Band(a.ui.keys.clone()))
            };
            g.pull = what.map(|what| Pull { what, from: q, moved: false, scales });
        }
    }
    let Some(d) = &mut g.pull else { return };
    if ui.input(|i| i.key_pressed(Press::Escape)) {
        a.doc.cancel();
        a.check_keys();
        g.pull = None;
        return;
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        a.doc.commit();
        if let (What::Keys(l, true, false), false) = (&d.what, d.moved) {
            a.ui.keys = vec![l[0].clone()];
        }
        // The second press of a double-click began like a selection.
        let add = matches!(d.what, What::Band(_)) && !d.moved && resp.double_clicked() && below && !locked;
        g.pull = None;
        if let Some((s, t, v)) = spot(g).filter(|_| add && grab(&dots).is_none()) {
            a.add_key(c, &s, t, v);
        }
        return;
    }
    d.moved |= (q - d.from).length() >= 3.0;
    match &d.what {
        What::Seek => {
            let f = c.start + m.t(q.x).round().clamp(0.0, n - 1.0) as i64;
            if f != a.playhead() {
                a.seek(f);
                a.program.scrub();
            }
        }
        What::Band(add) if d.moved => {
            let b = Rect::from_two_pos(d.from, q);
            inner.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(242, 199, 68, 26));
            inner.rect_stroke(b, 0.0, Stroke::new(1.0, MARK), StrokeKind::Inside);
            let mut l = add.clone();
            l.extend(dots.iter().filter(|x| b.contains(x.1) && !add.contains(&x.0)).map(|x| x.0.clone()));
            a.ui.keys = l;
        }
        What::Handle(s, t, after) if d.moved => {
            let r = d.scales.get(s).copied().unwrap_or((0.0, 1.0));
            let v = m.v(q.y, r);
            let at = m.t(q.x);
            let dot = Dot { clip: c.id.clone(), spot: s.clone(), t: *t };
            a.doc.live(|p| {
                anim::each_spot(p.seq_mut(), std::slice::from_ref(&dot), |c, s, _| {
                    let Some(p) = s.get_mut(c) else { return };
                    let mut k = p.keys().to_vec();
                    let Some(i) = k.iter().position(|x| same(x.t, *t)) else { return };
                    let Some(j) = (if *after { Some(i) } else { i.checked_sub(1) }).filter(|j| j + 1 < k.len()) else { return };
                    let (n, dv) = (k[j + 1].t - k[j].t, k[j + 1].v - k[j].v);
                    let x = ((at - k[j].t) / n).clamp(0.0, 1.0);
                    if speed {
                        anim::set_rate(&mut k, i, *after, Some(x), v / fps);
                    } else {
                        let mut b = anim::bezier(k[j].e);
                        let y = if dv == 0.0 { if *after { 0.0 } else { 1.0 } } else { ((v - k[j].v) / dv).clamp(-3.0, 4.0) };
                        if *after {
                            (b[0], b[1]) = (x, y)
                        } else {
                            (b[2], b[3]) = (x, y)
                        }
                        k[j].e = anim::ease_of(b);
                    }
                    p.set_keys(k, 0.0);
                    anim::share_ease(c, s);
                })
            });
            ui.ctx().request_repaint();
        }
        What::Keys(l, ..) if d.moved => {
            let (mut dx, mut dy) = (q.x - d.from.x, q.y - d.from.y);
            if keys.shift {
                if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
            }
            let mut dt = (dx as f64 / per).round();
            // The playhead attracts.
            let to = (a.playhead() - c.start) as f64 - l[0].t;
            if dx != 0.0 && ((to - dx as f64 / per) * per).abs() < 6.0 {
                dt = to;
            }
            let dt = dt.clamp(-l[0].t, (n - l[0].t).max(0.0));
            let (h, scales) = (body.height() as f64, &d.scales);
            a.doc.live(|p| {
                anim::each_spot(p.seq_mut(), l, |c, s, times| {
                    let r = scales.get(s).copied().unwrap_or((0.0, 1.0));
                    let dv = -dy as f64 / h * (r.1 - r.0);
                    let (lo, hi) = s.limits(c);
                    let Some(p) = s.get_mut(c) else { return };
                    if speed {
                        let mut k = p.keys().to_vec();
                        for i in 0..k.len() {
                            if dv != 0.0 && times.iter().any(|t| same(*t, k[i].t)) {
                                for after in [false, true] {
                                    let v = anim::rate(&k, k[i].t, after) + dv / fps;
                                    anim::set_rate(&mut k, i, after, None, v);
                                }
                            }
                        }
                        p.set_keys(k, 0.0);
                        p.move_keys(times, dt, |v| v, keys.alt);
                    } else {
                        // Numbers that nobody can see are cut off.
                        let fine = 10f64.powf((2.0 - (r.1 - r.0).max(1e-6).log10()).ceil().clamp(0.0, 4.0));
                        p.move_keys(times, dt, |v| if dv == 0.0 { v } else { (((v + dv) * fine).round() / fine).clamp(lo, hi) }, keys.alt);
                    }
                })
            });
            a.ui.keys = l.iter().map(|d| Dot { t: d.t + dt, ..d.clone() }).collect();
            ui.ctx().request_repaint();
        }
        _ => {}
    }
}
