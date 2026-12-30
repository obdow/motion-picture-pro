//! The nodes of a color grade, drawn as boxes with lines between them.
use super::inspector::{ib_small, little_if};
use super::pre::*;
use super::shell::{cmd, item, plain};
use super::windows::{Part, is_out, set_out};
use crate::nodes::Places;
use std::collections::HashMap;
use std::time::Instant;

/// How a new node is joined with the chosen one.
#[derive(Clone, Copy, PartialEq)]
pub enum Join {
    Before,
    After,
    Beside(NodeKind),
}
/// A point where a line can end.
#[derive(Clone, PartialEq, Debug)]
enum End {
    /// An input of a node, by number. The number after the last one makes a new input.
    In(Id, usize),
    Result,
}
#[derive(Clone)]
struct Pulled {
    from: Option<Id>,
    /// The input that the line was taken from.
    was: Option<(Id, usize)>,
}
/// What the pressed mouse moves.
#[derive(Clone)]
enum Hold {
    Space(Vec2),
    Node(Id),
    Line(Pulled),
}
#[derive(Clone, PartialEq)]
enum Menu {
    Space,
    Node(Id),
    Line(Id, usize),
}
#[derive(Default)]
pub struct State {
    pub sel: Option<Id>,
    copied: Option<Node>,
    /// Where the picture of the nodes was moved to, and its size. Nothing means that all of them fit.
    view: Option<(Vec2, f32)>,
    hold: Option<Hold>,
    menu: Option<Menu>,
    small: Small,
}
/// Small pictures of what every node gives away.
#[derive(Default)]
struct Small {
    tex: HashMap<Id, egui::TextureHandle>,
    of: Option<(Arc<Clip>, i64)>,
    /// What has to be drawn next, and since when it is so.
    next: Option<(Arc<Clip>, i64, Instant)>,
    busy: bool,
}

impl App {
    /// What the color controls and the keys work on.
    fn chosen_node(&self) -> Option<(Arc<Clip>, Arc<Grade>, Id)> {
        let c = self.first(Some(TrackKind::Video))?;
        let g = c.grade.clone().unwrap_or_default();
        let id = g.near(self.ui.nodes.sel.as_ref()).id.clone();
        Some((c, g, id))
    }
    pub fn add_node(&mut self, how: Join) {
        if self.ui.workspace != Workspace::Color {
            return;
        }
        if self.first(Some(TrackKind::Video)).is_none() {
            return self.say("Select a clip first");
        }
        let at = self.ui.nodes.sel.clone();
        let mut new = None;
        self.grade("Add node", false, |g| {
            let id = g.near(at.as_ref()).id.clone();
            let n = match how {
                Join::Before => g.add_before(&id),
                Join::After => g.add_after(&id),
                Join::Beside(k) => g.add_beside(&id, k),
            };
            new.get_or_insert(n);
        });
        self.ui.nodes.sel = new;
        if self.chosen_node().is_some_and(|c| !c.1.placed) {
            self.ui.nodes.view = None;
        }
    }
    pub fn delete_node(&mut self, id: &Id) {
        let mut next = None;
        self.grade("Delete node", false, |g| {
            let before = g.node(id).and_then(|n| n.from.first()?.node.clone());
            g.remove(id);
            next.get_or_insert(g.near(before.as_ref()).id.clone());
        });
        self.ui.nodes.sel = next;
    }
    /// Turns the chosen node off, or on again.
    pub fn toggle_node(&mut self) {
        if self.ui.workspace == Workspace::Color
            && let Some((_, g, id)) = self.chosen_node()
        {
            let on = !g.node(&id).unwrap().enabled;
            self.node("Toggle node", false, |n| n.enabled = on);
        }
    }
    pub fn show_nodes(&mut self) {
        if self.ui.workspace == Workspace::Color {
            self.prefs.nodes = !seen(self);
            if !self.prefs.nodes {
                set_out(self, Part::Nodes, false);
            }
        } else {
            self.workspace(Workspace::Color);
            self.prefs.nodes = true;
        }
        self.prefs.save();
    }
    fn rename_node(&mut self, g: &Grade, id: &Id) {
        let (Some(n), id) = (g.node(id), id.clone()) else { return };
        self.rename("Rename node", &g.title(n), move |a, name| {
            a.grade("Rename node", false, |g| g.node_mut(&id).into_iter().for_each(|n| n.name = name.trim().into()));
        });
    }
}
/// Whether the nodes are drawn, beside the picture or in their own window.
fn seen(a: &App) -> bool {
    a.prefs.nodes || is_out(a, Part::Nodes)
}
/// Delete removes the node, not the clip, while the nodes are in use.
pub fn keys(a: &mut App, ctx: &Context) {
    if a.ui.focus != Focus::Nodes || a.ui.workspace != Workspace::Color || !seen(a) || ctx.egui_wants_keyboard_input() {
        return;
    }
    let none = egui::Modifiers::NONE;
    if ctx.input_mut(|i| i.consume_key(none, Press::Delete) || i.consume_key(none, Press::Backspace))
        && let Some((_, _, id)) = a.chosen_node()
    {
        a.delete_node(&id);
    }
}

// ---- in the color controls -------------------------------------------------------------
/// Chooses a node without its drawing.
pub fn row_of(a: &mut App, ui: &mut Ui, g: &Grade, n: &Node) {
    ui.horizontal(|ui| {
        ui.set_min_height(23.0);
        ui.spacing_mut().item_spacing.x = 5.0;
        let many = g.nodes.len() > 1;
        if many {
            let l: Vec<(Id, String)> = g.nodes.iter().map(|n| (n.id.clone(), g.title(n))).collect();
            if let Some(v) = choose(ui, "node", &n.id, &l, (ui.available_width() - 138.0).max(50.0)) {
                a.ui.nodes.sel = Some(v);
            }
            let (icon, hint) = if n.enabled { ("eye", "Turn node off") } else { ("eyeoff", "Turn node on") };
            if ib(ui, icon, a.hint(hint, "nodeOn"), !n.enabled) {
                a.node("Toggle node", false, |n| n.enabled = !n.enabled);
            }
        }
        ui.menu_button(RichText::new(if many { "Add" } else { "Add node" }).size(12.0), |ui| adding(a, ui));
        let b = Button::new(RichText::new("Nodes").size(12.0)).min_size(vec2(0.0, 19.0)).fill(if seen(a) { RAISE2 } else { DEEP });
        if ui.add(b).on_hover_text(a.hint("Show nodes", "nodes")).clicked() {
            a.show_nodes();
        }
    });
}
fn adding(a: &mut App, ui: &mut Ui) {
    for id in ["nodeAfter", "nodeBefore", "nodeBeside", "nodeLayer"] {
        cmd(a, ui, id, "", true, false);
    }
}
/// What a node that joins others has to set: how strong each one is, and in layers also their order and blend mode.
pub fn inputs(a: &mut App, ui: &mut Ui, g: &Grade, n: &Node) {
    let layers = n.kind == NodeKind::Layers;
    note(
        ui,
        if layers { "The first one lies on top. A layer covers only what its nodes change." } else { "Adds up what each node changes." },
    );
    let mut l: Vec<(usize, &crate::nodes::Input)> = n.from.iter().enumerate().collect();
    if layers {
        l.reverse();
    }
    let last = l.len() - 1;
    for (k, (i, f)) in l.into_iter().enumerate() {
        ui.push_id(i, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let name = f.node.as_ref().and_then(|i| g.node(i)).map_or("Picture of the clip".into(), |n| g.title(n));
                ui.label(bold(name));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if last > 1 && ib_small(ui, "x", "Take out") {
                        a.node("Remove line", false, |n| _ = (n.from.len() > 2).then(|| n.from.remove(i)));
                    }
                    if layers && k < last && ib_small(ui, "down", "Move down") {
                        a.node("Order layers", false, |n| n.from.swap(i, i - 1));
                    }
                    if layers && k > 0 && ib_small(ui, "up", "Move up") {
                        a.node("Order layers", false, |n| n.from.swap(i, i + 1));
                    }
                });
            });
            if layers && i == 0 {
                return;
            }
            let set = |a: &mut App, l: &str, f: &dyn Fn(&mut crate::nodes::Input)| {
                a.node(l, true, |n| n.from.get_mut(i).into_iter().for_each(f));
            };
            if layers {
                let l: Vec<_> = Blend::ALL.iter().zip(crate::ui::inspector::BLENDS).map(|(b, n)| (*b, n.to_string())).collect();
                if let Some(v) = row(ui, "Blend mode", |ui| choose(ui, "blend", &f.blend, &l, 0.0)) {
                    set(a, "Blend node", &|i| i.blend = v);
                }
            }
            if let Some(v) = sld(ui, "Strength", f.mix, span(0.0, 100.0).def(100.0).unit("%")) {
                set(a, "Node strength", &|i| i.mix = v);
            }
        });
    }
}

// ---- the drawing -----------------------------------------------------------------------
const BOX: Vec2 = vec2(112.0, 82.0);
const HEAD: f32 = 19.0;
const STEP: Vec2 = vec2(142.0, 100.0);
const WIRE: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);

const ENDS: Color32 = Color32::from_rgb(0x6c, 0xbf, 0x74);

pub fn show(a: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    let Some((c, g, sel)) = a.chosen_node() else { return empty(ui, "Select a clip on the timeline to see its nodes") };
    a.ui.nodes.sel = Some(sel.clone());
    let top = all.with_max_y(all.top() + 27.0);
    ui.painter().rect_filled(top, 0.0, PANEL);
    ui.scope_builder(UiBuilder::new().max_rect(top.shrink2(vec2(8.0, 3.0))).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if !is_out(a, Part::Nodes) && ib(ui, "x", "Close nodes", false) {
            a.show_nodes();
        }
        if little_if(ui, a.ui.nodes.view.is_some(), "Fit") {
            a.ui.nodes.view = None;
        }
        if little_if(ui, g.placed, "Arrange") {
            a.grade("Arrange nodes", false, |g| g.placed = false);
            a.ui.nodes.view = None;
        }
        ui.menu_button(RichText::new("Add node").size(12.0), |ui| adding(a, ui));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| line(ui, bold("Nodes")));
    });
    let r = all.with_min_y(top.bottom());
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("nodes"), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        canvas(a, ui, r, &c, &g, &sel);
    });
    pictures(a, ui, &c, &g);
}
/// From steps to points of the window.
#[derive(Clone, Copy)]
struct Look {
    o: Pos2,
    k: f32,
}
impl Look {
    fn at(&self, p: [f64; 2]) -> Pos2 {
        self.o + vec2(p[0] as f32 * STEP.x, p[1] as f32 * STEP.y) * self.k
    }
    fn body(&self, p: [f64; 2]) -> Rect {
        Rect::from_center_size(self.at(p), BOX * self.k)
    }
    fn input(&self, p: [f64; 2], i: usize, of: usize) -> Pos2 {
        let r = self.body(p);
        pos2(r.left(), r.top() + r.height() * (i as f32 + 1.0) / (of as f32 + 1.0))
    }
    fn output(&self, p: [f64; 2]) -> Pos2 {
        self.body(p).right_center()
    }
}
fn ports(n: &Node) -> usize {
    // One more for the next node that joins.
    n.from.len() + n.kind.joins() as usize
}
fn wire(a: Pos2, b: Pos2) -> egui::epaint::CubicBezierShape {
    let d = vec2(((b.x - a.x).abs() * 0.5).clamp(16.0, 90.0), 0.0);
    egui::epaint::CubicBezierShape::from_points_stroke([a, a + d, b - d, b], false, Color32::TRANSPARENT, Stroke::new(1.5, WIRE))
}
fn away(q: Pos2, l: &egui::epaint::CubicBezierShape) -> f32 {
    let p: Vec<Pos2> = (0..=24).map(|i| l.sample(i as f32 / 24.0)).collect();
    let to = |a: Pos2, b: Pos2| {
        let d = b - a;
        q.distance(a + d * ((q - a).dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0))
    };
    p.windows(2).map(|w| to(w[0], w[1])).fold(f32::MAX, f32::min)
}
fn canvas(a: &mut App, ui: &mut Ui, r: Rect, c: &Arc<Clip>, g: &Arc<Grade>, sel: &Id) {
    let bg = ui.interact(r, ui.scope_id().with("space"), Sense::click_and_drag());
    let l: Places = g.places();
    // Room for the picture of the clip on the left and the result on the right.
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in l.values() {
        for i in 0..2 {
            (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
        }
    }
    let (begin, end) = ([lo[0] - 0.68, l[&g.out][1]], [hi[0] + 0.68, l[&g.out][1]]);
    let size = vec2((end[0] - begin[0]) as f32 * STEP.x + 56.0, (hi[1] - lo[1] + 1.0) as f32 * STEP.y + 16.0);
    let fit = (r.width() / size.x).min(r.height() / size.y).clamp(0.3, 1.25);
    let mid = vec2((begin[0] + end[0]) as f32 / 2.0 * STEP.x, (lo[1] + hi[1]) as f32 / 2.0 * STEP.y);
    let (mut shift, mut k) = a.ui.nodes.view.unwrap_or((-mid * fit, fit));
    // The wheel makes it larger or smaller at the mouse, and a drag on free space moves it.
    if let Some(q) = ui.input(|i| i.pointer.hover_pos()).filter(|q| r.contains(*q) && ui.ui_contains_pointer()) {
        let (y, z) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
        let to = (k * z * (y / 300.0).exp()).clamp(0.3, 2.5);
        if (to - k).abs() > 1e-4 {
            let p = q - r.center();
            shift = p - (p - shift) * (to / k);
            k = to;
            a.ui.nodes.view = Some((shift, k));
        }
    }
    let (origin, latest) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
    let moved = origin.zip(latest).map_or(Vec2::ZERO, |(o, n)| n - o);
    if let Some(Hold::Space(old)) = a.ui.nodes.hold {
        shift = old + moved;
        a.ui.nodes.view = Some((shift, k));
    }
    let v = Look { o: r.center() + shift, k };
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, Color32::from_rgb(0x19, 0x19, 0x19));
    let gap = STEP * k / 2.0;
    if gap.x > 14.0 {
        let first = ((r.left() - v.o.x) / gap.x).ceil() as i32;
        let down = ((r.top() - v.o.y) / gap.y).ceil() as i32;
        for i in first..first + (r.width() / gap.x) as i32 + 1 {
            for j in down..down + (r.height() / gap.y) as i32 + 1 {
                p.circle_filled(v.o + gap * vec2(i as f32, j as f32), 1.0, Color32::from_gray(0x2c));
            }
        }
    }
    let mouse = mouse_at(ui);
    let pull = if let Some(Hold::Line(p)) = &a.ui.nodes.hold { Some(p.clone()) } else { None };
    let (mut begun, mut done) = (bg.drag_started(), bg.drag_stopped());

    // Lines.
    let from = |i: &Option<Id>| i.as_ref().and_then(|i| l.get(i)).map_or(v.at(begin), |p| v.output(*p));
    let used: Vec<Id> = g.order().iter().map(|n| n.id.clone()).collect();
    let mut near: Option<(Id, usize)> = None;
    let on_box = mouse.is_some_and(|q| l.values().any(|p| v.body(*p).expand(6.0).contains(q)));
    for n in &g.nodes {
        for (i, f) in n.from.iter().enumerate() {
            if pull.as_ref().is_some_and(|p| p.was.as_ref() == Some(&(n.id.clone(), i))) {
                continue;
            }
            let mut w = wire(from(&f.node), v.input(l[&n.id], i, ports(n)));
            if pull.is_none() && !on_box && near.is_none() && mouse.is_some_and(|q| bg.hovered() && away(q, &w) < 6.0) {
                near = Some((n.id.clone(), i));
                w.stroke = Stroke::new(2.5, MARK).into();
            } else if !used.contains(&n.id) || !n.enabled {
                w.stroke = Stroke::new(1.2, Color32::from_gray(0x4c)).into();
            }
            p.add(w);
        }
    }
    p.add(wire(v.output(l[&g.out]), v.at(end)));
    let words = FontId::proportional((11.0 * k).clamp(8.0, 14.0));
    for (at, t) in [(begin, "Clip"), (end, "Result")] {
        p.text(v.at(at) + vec2(0.0, 10.0 * k), Align2::CENTER_TOP, t, words.clone(), DIM);
    }

    // Boxes.
    for n in &g.nodes {
        let b = v.body(l[&n.id]);
        let resp = ui.interact(b, ui.scope_id().with(("node", &n.id)), Sense::click_and_drag());
        let on = n.id == *sel;
        let title = g.title(n);
        let head = b.with_max_y(b.top() + HEAD * k);
        p.rect_filled(b, 3.0, RAISE);
        let inner = b.with_min_y(head.bottom()).shrink(1.0);
        if let Some(t) = a.ui.nodes.small.tex.get(&n.id) {
            let full = t.resolution_vec2();
            let s = full * (inner.width() / full.x).min(inner.height() / full.y);
            p.rect_filled(inner, 0.0, Color32::BLACK);
            let tint = Color32::from_gray(if n.enabled { 255 } else { 90 });
            p.image(t.id(), Rect::from_center_size(inner.center(), s), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
        }
        let ink = if n.enabled { INK } else { DIM };
        let clip = p.with_clip_rect(head.with_max_x(head.right() - 16.0 * k).intersect(r));
        clip.text(head.left_center() + vec2(7.0 * k, 0.0), Align2::LEFT_CENTER, &title, words.clone(), ink);
        // What it has, at a glance.
        let mut x = b.right() - 9.0 * k;
        let marks = [(!n.enabled, "eyeoff"), (n.mask.is_some(), "m-ellipse"), (n.only_selected(), "drop")];
        for (_, i) in marks.iter().filter(|m| m.0) {
            paint_icon(ui, i, pos2(x, head.center().y), 10.0 * k, DIM);
            x -= 13.0 * k;
        }
        let hot = resp.hovered() && pull.is_none();
        let edge = if on {
            Stroke::new(2.0, MARK)
        } else if hot {
            Stroke::new(1.0, INK)
        } else {
            Stroke::new(1.0, Color32::from_gray(0x4a))
        };
        p.rect_stroke(b, 3.0, edge, StrokeKind::Outside);
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, title.clone()));
        if resp.clicked() || resp.secondary_clicked() {
            a.ui.nodes.sel = Some(n.id.clone());
            a.ui.focus = Focus::Nodes;
        }
        if resp.double_clicked() {
            a.rename_node(g, &n.id);
        }
        begun |= resp.drag_started();
        done |= resp.drag_stopped();
        menu(a, &resp, Menu::Node(n.id.clone()), c, g);
    }

    // The points where lines begin and end lie above everything.
    let port = |ui: &mut Ui, q: Pos2, id: egui::Id, hint: &str, lit: bool, color: Color32| {
        let z = (9.0 * k).max(7.0);
        let resp = ui.interact(Rect::from_center_size(q, Vec2::splat(z * 2.0)), id, Sense::drag());
        let hot = lit || resp.hovered() || resp.dragged();
        ui.painter().circle(
            q,
            (if hot { 5.5 } else { 4.0 }) * k.max(0.7),
            if hot { MARK } else { color },
            Stroke::new(1.0, Color32::BLACK),
        );
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
        resp.on_hover_cursor(CursorIcon::Crosshair)
    };
    let mut target: Option<End> = None;
    let mut spots: Vec<(End, Pos2)> = vec![(End::Result, v.at(end))];
    for n in &g.nodes {
        spots.extend((0..ports(n)).map(|i| (End::In(n.id.clone(), i), v.input(l[&n.id], i, ports(n)))));
    }
    if let (Some(w), Some(q)) = (&pull, mouse) {
        let fits = |e: &End| match e {
            End::In(n, _) => w.from.as_ref().is_none_or(|f| !g.follows(f, n)),
            End::Result => w.from.is_some(),
        };
        let best = spots.iter().filter(|s| fits(&s.0)).min_by(|a, b| a.1.distance(q).total_cmp(&b.1.distance(q)));
        target = best.filter(|s| s.1.distance(q) < 22.0 * k.max(0.7)).map(|s| s.0.clone());
        // The whole box takes a line, too.
        if target.is_none()
            && let Some(n) = g.nodes.iter().find(|n| v.body(l[&n.id]).contains(q))
        {
            target = Some(End::In(n.id.clone(), ports(n) - 1)).filter(fits);
        }
        let to = spots.iter().find(|s| Some(&s.0) == target.as_ref()).map_or(q, |s| s.1);
        let mut line = wire(from(&w.from), to);
        line.stroke = Stroke::new(2.0, MARK).into();
        ui.painter().add(line);
    }
    for (e, q) in &spots {
        let id = ui.scope_id().with(("in", format!("{e:?}")));
        let (hint, color) = if *e == End::Result { ("Result", ENDS) } else { ("Input", WIRE) };
        let resp = port(ui, *q, id, hint, target.as_ref() == Some(e), color);
        begun |= resp.drag_started();
        done |= resp.drag_stopped();
    }
    let mut outs = vec![(None, v.at(begin))];
    outs.extend(g.nodes.iter().map(|n| (Some(n.id.clone()), v.output(l[&n.id]))));
    for (n, q) in &outs {
        let color = if n.is_none() { ENDS } else { WIRE };
        let resp = port(ui, *q, ui.scope_id().with(("out", n)), "Output", false, color);
        begun |= resp.drag_started();
        done |= resp.drag_stopped();
    }
    // With a slow screen the mouse is already elsewhere, so the place where it was pressed decides.
    if begun && let Some(o) = origin {
        let close = |q: Pos2| q.distance(o) < (11.0 * k).max(9.0);
        let line = spots.iter().filter(|s| close(s.1)).find_map(|(e, _)| {
            let End::In(n, i) = e else { return None };
            Some(Pulled { from: g.node(n)?.from.get(*i)?.node.clone(), was: Some((n.clone(), *i)) })
        });
        let line = line.or_else(|| outs.iter().find(|s| close(s.1)).map(|s| Pulled { from: s.0.clone(), was: None }));
        let node = g.nodes.iter().rev().find(|n| v.body(l[&n.id]).contains(o)).map(|n| n.id.clone());
        a.ui.nodes.hold = Some(match (line, node) {
            (Some(w), _) => Hold::Line(w),
            (_, Some(n)) => {
                a.ui.nodes.sel = Some(n.clone());
                // The others stay where they are, also when the app arranged them until now.
                a.ui.nodes.view = Some((shift, k));
                a.doc.begin("Move node");
                Hold::Node(n)
            }
            _ => Hold::Space(shift),
        });
        a.ui.focus = Focus::Nodes;
        ui.ctx().request_repaint();
    } else if let Some(Hold::Node(id)) = a.ui.nodes.hold.clone() {
        let d = [(moved.x / (STEP.x * k)) as f64, (moved.y / (STEP.y * k)) as f64];
        let clip = c.id.clone();
        if moved != Vec2::ZERO && a.doc.dragging() {
            a.doc.live(|p| {
                p.seq_mut().each_mut(&[clip].into(), &mut |c: &mut Clip| {
                    let g = Arc::make_mut(c.grade.get_or_insert_default());
                    g.hold();
                    if let Some(n) = g.node_mut(&id) {
                        // Quarter steps make it easy to line them up.
                        n.at = [0, 1].map(|i| ((n.at[i] + d[i]) * 4.0).round() / 4.0);
                    }
                })
            });
        }
    }
    if done || !ui.input(|i| i.pointer.any_down()) {
        match a.ui.nodes.hold.take() {
            Some(Hold::Line(w)) if done && pull.is_some() => join(a, w, target),
            Some(Hold::Node(_)) => a.doc.commit(),
            _ => {}
        }
    }
    if bg.clicked() {
        a.ui.focus = Focus::Nodes;
    }
    menu(a, &bg, near.map_or(Menu::Space, |n| Menu::Line(n.0, n.1)), c, g);
}
/// A line was let go of. Over free space, a line that was taken from an input is gone.
fn join(a: &mut App, w: Pulled, to: Option<End>) {
    if let (Some(End::In(n, i)), Some(old)) = (&to, &w.was)
        && (n, i) == (&old.0, &old.1)
    {
        return;
    }
    let label = if to.is_some() { "Join nodes" } else { "Remove line" };
    a.grade(label, false, |g| {
        let ok = match &to {
            Some(End::In(n, i)) => g.connect(w.from.as_ref(), n, *i),
            Some(End::Result) => {
                if let Some(f) = w.from.as_ref().filter(|f| g.node(f).is_some()) {
                    g.out = f.clone();
                }
                false
            }
            None => true,
        };
        if ok && let Some((n, i)) = &w.was {
            g.cut(n, *i);
        }
    });
}
fn menu(a: &mut App, resp: &Response, here: Menu, c: &Arc<Clip>, g: &Arc<Grade>) {
    if resp.secondary_clicked() {
        a.ui.nodes.menu = Some(here.clone());
    }
    resp.context_menu(|ui| match a.ui.nodes.menu.clone().unwrap_or(here) {
        Menu::Space => {
            adding(a, ui);
            ui.separator();
            if plain(ui, "Arrange nodes", g.placed) {
                a.grade("Arrange nodes", false, |g| g.placed = false);
                a.ui.nodes.view = None;
            }
        }
        Menu::Line(to, slot) => {
            if plain(ui, "Add a node here", true) {
                let mut new = None;
                a.grade("Add node", false, |g| new = new.take().or(g.add_on(&to, slot)));
                a.ui.nodes.sel = new;
            }
            if plain(ui, "Remove line", true) {
                a.grade("Remove line", false, |g| g.cut(&to, slot));
            }
        }
        Menu::Node(id) => {
            let Some(n) = g.node(&id) else { return ui.close() };
            let color = !n.kind.joins();
            adding(a, ui);
            ui.separator();
            if item(ui, "On", &a.keys_of("nodeOn").first().cloned().unwrap_or_default(), true, n.enabled) {
                a.toggle_node();
            }
            if plain(ui, "Rename…", true) {
                a.rename_node(g, &id);
            }
            if plain(ui, "Copy node", color) {
                a.ui.nodes.copied = Some(n.clone());
            }
            if plain(ui, "Paste into node", color && a.ui.nodes.copied.is_some()) {
                let o = a.ui.nodes.copied.clone().unwrap();
                // Masks belong to a clip, so a mask comes along only within it.
                let there = o.mask.as_ref().is_none_or(|m| **m == *"all" || c.masks.iter().any(|x| x.id == *m));
                a.node("Paste node", false, |n| {
                    n.take(&o);
                    n.secondaries.iter_mut().for_each(|s| s.id = uid());
                    if !there {
                        n.mask = None;
                    }
                });
            }
            if plain(ui, "Reset this node", color) {
                a.node("Reset node", false, |n| *n = n.fresh());
            }
            if item(ui, "Use as the result", "", true, g.out == id) {
                a.grade("Choose result", false, |g| {
                    if g.node(&id).is_some() {
                        g.out = id.clone();
                    }
                });
            }
            ui.separator();
            if plain(ui, "Delete node", true) {
                a.delete_node(&id);
            }
        }
    });
}

// ---- small pictures --------------------------------------------------------------------
/// Draws what every node gives away, in the background and only when nothing has changed for a moment.
fn pictures(a: &mut App, ui: &Ui, c: &Arc<Clip>, g: &Arc<Grade>) {
    let f = a.playhead().clamp(c.start, c.start + c.dur - 1);
    let playing = a.playing();
    let s = &mut a.ui.nodes.small;
    if s.of.as_ref().is_some_and(|o| o.0.id != c.id) {
        s.tex.clear();
    }
    let same = |k: &Arc<Clip>, at: i64| Arc::ptr_eq(k, c) && at == f;
    if playing || s.busy || s.of.as_ref().is_some_and(|o| same(&o.0, o.1)) {
        return;
    }
    if !s.next.as_ref().is_some_and(|n| same(&n.0, n.1)) {
        s.next = Some((c.clone(), f, Instant::now()));
    }
    let left = 0.3 - s.next.as_ref().unwrap().2.elapsed().as_secs_f64();
    if left > 0.0 {
        return ui.ctx().request_repaint_after_secs(left as f32 + 0.01);
    }
    (s.busy, s.next, s.of) = (true, None, Some((c.clone(), f)));
    let (progs, p, id) = (a.progs.clone(), a.doc.p.clone(), c.id.clone());
    let all: Vec<Id> = g.nodes.iter().map(|n| n.id.clone()).collect();
    let q = p.seq();
    let (w, h) = (144u32, (144 * q.height / q.width.max(1)).clamp(16, 200));
    let g = g.clone();
    a.work.aside(
        move || {
            let one = |n: &Id| {
                let mut s = (**p.seq()).clone();
                for t in &mut s.tracks {
                    let t = Arc::make_mut(t);
                    let here = t.clips.iter().any(|c| c.id == id && c.kind == ClipKind::Adjustment);
                    if !here {
                        t.transitions.clear();
                    }
                    for c in t.clips.iter_mut().filter(|c| c.id == id).map(Arc::make_mut) {
                        c.grade = Some(Arc::new(Grade { enabled: true, out: n.clone(), show: None, ..(*g).clone() }));
                        c.effects.clear();
                        if c.kind != ClipKind::Adjustment {
                            (c.tf, c.blend) = (Transform::default(), Blend::Normal);
                        }
                    }
                }
                // An adjustment layer changes what lies below it. Everything else is shown alone.
                if s.clip(&id).is_some_and(|c| c.kind != ClipKind::Adjustment) {
                    s.tracks.iter_mut().for_each(|t| Arc::make_mut(t).clips.retain(|c| c.id == id));
                }
                s
            };
            let l: Vec<Sequence> = all.iter().map(one).collect();
            crate::frames::versions(progs, &p, &l, f, w, h).map(|l| all.into_iter().zip(l).collect::<Vec<_>>())
        },
        move |a, l| {
            let s = &mut a.ui.nodes.small;
            s.busy = false;
            let Ok(l) = l else { return };
            s.tex.retain(|k, _| l.iter().any(|x| x.0 == *k));
            for (id, px) in l {
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
                let o = egui::TextureOptions::LINEAR;
                match s.tex.get_mut(&id) {
                    Some(t) => t.set(img, o),
                    None => _ = s.tex.insert(id.clone(), a.ctx.load_texture(format!("node {id}"), img, o)),
                }
            }
        },
    );
}
