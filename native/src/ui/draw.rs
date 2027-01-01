//! Drawing in the picture: shapes, the pen, and changing one shape of a layer.
use super::inspector::{buttons, ib_small, little};
use super::pre::*;
use super::viewer::{Place2, ap};
use crate::compose::inv3;
use crate::ops::Ids;
use crate::vector::{Cap, FILL, Form, Ink, Join, LINE, Part, SECOND, Vector};
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, PathEl, Point, Shape as _};

/// What the mouse draws in the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Draw {
    Rect,
    Ellipse,
    Polygon,
    Star,
    Pen,
    Text,
}
impl Draw {
    pub const ALL: [(Draw, &'static str, &'static str, &'static str); 6] = [
        (Draw::Rect, "m-rect", "Rectangle", "drawRect"),
        (Draw::Ellipse, "m-ellipse", "Ellipse", "drawEllipse"),
        (Draw::Polygon, "polygon", "Polygon", "drawPolygon"),
        (Draw::Star, "star", "Star", "drawStar"),
        (Draw::Pen, "m-pen", "Pen", "drawPen"),
        (Draw::Text, "text", "Text", "drawText"),
    ];
    fn form(self) -> Option<Form> {
        Some(match self {
            Draw::Rect => Form::Rect,
            Draw::Ellipse => Form::Ellipse,
            Draw::Polygon => Form::Polygon,
            Draw::Star => Form::Star,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Move,
    /// A corner or a side, in halves of the size.
    Size(f64, f64),
    Turn,
    Point(usize),
    Bend(usize, bool),
}
#[derive(Default)]
pub struct State {
    pub tool: Option<Draw>,
    /// The shape of the selected layer that is chosen.
    pub part: Option<String>,
    /// The layer and the shape whose look new shapes get.
    like: Option<(Id, String)>,
    /// Where a shape began, in pixels of the picture.
    from: Option<[f64; 2]>,
    /// The points of the pen so far.
    pen: Vec<MaskPoint>,
    bending: bool,
    hold: Option<(Hold, Pos2, Arc<Place2>, Part)>,
}
impl App {
    pub fn draw(&mut self, d: Draw) {
        if d == Draw::Text || self.ui.draw.tool != Some(d) {
            self.ui.draw.pen.clear();
            self.ui.draw.tool = Some(d);
        } else {
            self.ui.draw.tool = None;
        }
        (self.ui.tool, self.ui.overlay, self.ui.typing) = (Tool::Select, Overlay::Transform, None);
    }
    /// The chosen shape with its layer.
    pub fn part(&self) -> Option<(Arc<Clip>, Part)> {
        let c = self.first(Some(TrackKind::Video))?;
        let p = c.vector.as_ref()?.part(self.ui.draw.part.as_ref()?)?.clone();
        Some((c, p))
    }
    pub fn choose_part(&mut self, c: &Clip, id: Option<String>) {
        if let Some(p) = &id {
            self.ui.draw.like = Some((c.id.clone(), p.clone()));
            self.ui.overlay = Overlay::Transform;
        }
        self.ui.draw.part = id;
    }
    /// Adds a shape to the selected shape layer, or makes a layer for it. The outline is in pixels of the picture.
    fn add_part(&mut self, mut p: Part, middle: Point) {
        let s = self.seq().clone();
        let (w, h) = (s.width as f64, s.height as f64);
        let old = self.ui.draw.like.as_ref().and_then(|(c, p)| s.clip(c)?.vector.as_ref()?.part(p));
        if let Some(o) = old {
            let look = |k: &str| {
                FILL.contains(&k) || LINE.contains(&k) || matches!(k, "r2" | "g2" | "b2" | "angle" | "seen" | "line" | "lineSeen")
            };
            (p.fill, p.line, p.cap, p.join) = (o.fill, o.line, o.cap, o.join);
            let f = self.playhead() as f64;
            p.set.extend(o.set.iter().filter(|x| look(x.0)).map(|(k, v)| (k.clone(), Param::Num(v.at(f)))));
        }
        if p.open {
            p.fill = Ink::None;
        }
        if p.fill == Ink::None && p.line == Ink::None {
            p.line = Ink::Solid;
        }
        let f = self.playhead();
        let one = (self.ui.sel.len() == 1).then(|| self.first(Some(TrackKind::Video))).flatten();
        let on =
            one.filter(|c| c.kind == ClipKind::Vector && (c.start..c.end()).contains(&f) && s.track_of(&c.id).is_some_and(|t| !t.locked));
        if let Some(c) = on {
            // From the picture into the layer, which may be moved, turned and scaled.
            let m = Place2::of(self, &c).m;
            let inv = inv3(m);
            let at = |x: f64, y: f64| {
                let q = ap(&inv, x, y);
                Point::new(q[0] * w - w / 2.0, q[1] * h - h / 2.0)
            };
            let (o, e) = (at(middle.x, middle.y), at(middle.x + 1.0, middle.y));
            let (k, turn) = ((e - o).hypot(), (e - o).angle().to_degrees());
            let tidy = |v: f64| (v * 100.0).round() / 100.0;
            p = p.with(&[("x", tidy(o.x)), ("y", tidy(o.y)), ("turn", tidy(turn)), ("size", tidy(k * 100.0))]);
            if k == 1.0 && turn == 0.0 {
                p.set.retain(|k, _| k != "turn" && k != "size");
            }
            let id = p.id.clone();
            let name = format!("Add {}", p.name.to_lowercase());
            self.patch(&name, &[c.id.clone()], false, |c| {
                if let Some(v) = &mut c.vector {
                    Arc::make_mut(v).parts.push(p.clone());
                }
            });
            self.choose_part(&c, Some(id));
            return;
        }
        let (name, id) = (p.name.clone(), p.id.clone());
        let mut c = Clip { name, vector: Some(Arc::new(Vector { parts: vec![p] })), ..Clip::new(ClipKind::Vector, 0, 1) };
        (c.tf.x, c.tf.y) = ((middle.x - w / 2.0).round().into(), (middle.y - h / 2.0).round().into());
        if let Some(new) = self.add_made(ClipKind::Vector, Some(c), f, None) {
            // The layer is selected as a whole. Its look is remembered.
            self.ui.draw.like = Some((new, id));
            self.ui.draw.part = None;
            self.ui.tab = Tab::Text;
        }
    }
    fn finish_pen(&mut self, open: bool) {
        let l = std::mem::take(&mut self.ui.draw.pen);
        if l.len() < 2 {
            return;
        }
        let mut p = Part { points: l, open, ..Part::new(Form::Path, "Path") };
        let o = p.bare(0.0).bounding_box().center();
        // A new layer stands on whole pixels.
        let o = Point::new(o.x.round(), o.y.round());
        p.points.iter_mut().for_each(|q| (q.x, q.y) = (q.x - o.x, q.y - o.y));
        self.add_part(p, o);
    }
    /// Changes the chosen shape.
    pub fn patch_part(&mut self, label: &str, merge: bool, f: impl Fn(&mut Part)) {
        let Some((c, p)) = self.part() else { return };
        self.patch(label, &[c.id.clone()], merge, |c| {
            if let Some(q) = c.vector.as_mut().and_then(|v| Arc::make_mut(v).part_mut(&p.id)) {
                f(q);
            }
        });
    }
}
/// Keys of the pen and of chosen shapes. Call before the shortcuts of the app.
pub fn keys(a: &mut App, ctx: &Context) {
    if ctx.egui_wants_keyboard_input() || !a.seq().graphic {
        return;
    }
    let hit = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let drawing = a.ui.draw.tool == Some(Draw::Pen) && !a.ui.draw.pen.is_empty();
    if drawing {
        if hit(Press::Enter) {
            a.finish_pen(true);
        } else if hit(Press::Escape) {
            a.ui.draw.pen.clear();
        } else if hit(Press::Backspace) || hit(Press::Delete) {
            a.ui.draw.pen.pop();
        }
        return;
    }
    if a.ui.draw.tool.is_some() && hit(Press::Escape) {
        (a.ui.draw.tool, a.ui.draw.from) = (None, None);
        return;
    }
    if let Some((c, p)) = a.part().filter(|_| a.ui.keys.is_empty() && a.ui.focus == Focus::Timeline) {
        if hit(Press::Escape) {
            a.ui.draw.part = None;
        } else if hit(Press::Delete) || hit(Press::Backspace) {
            delete_part(a, &c, &p.id);
        }
    }
}
pub fn delete_part(a: &mut App, c: &Clip, id: &str) {
    if c.vector.as_ref().is_some_and(|v| v.parts.len() < 2) {
        // A layer without shapes would be invisible.
        let l: Ids = [c.id.clone()].into();
        let f = a.playhead();
        a.edit_seq("Delete layer", |s| {
            s.release(&l, f);
            s.remove(&l, false);
        });
        a.set_sel([]);
    } else {
        a.patch("Delete shape", &[c.id.clone()], false, |c| {
            c.vector.iter_mut().for_each(|v| Arc::make_mut(v).parts.retain(|p| p.id != id));
        });
    }
    a.ui.draw.part = None;
}
/// From pixels of a shape to pixels of the picture.
struct Way2 {
    m: crate::compose::M3,
    w: f64,
    h: f64,
    p: Affine,
}
impl Way2 {
    fn of(a: &App, l: &Place2, p: &Part) -> Self {
        let s = a.seq();
        Way2 { m: l.m, w: s.width as f64, h: s.height as f64, p: p.place(l.f) }
    }
    fn out(&self, q: Point) -> [f64; 2] {
        let q = self.p * q;
        ap(&self.m, q.x / self.w + 0.5, q.y / self.h + 0.5)
    }
    /// Into the layer, before the place of the shape itself counts.
    fn layer(&self, q: [f64; 2]) -> Point {
        let q = ap(&inv3(self.m), q[0], q[1]);
        Point::new((q[0] - 0.5) * self.w, (q[1] - 0.5) * self.h)
    }
    fn back(&self, q: [f64; 2]) -> Point {
        self.p.inverse() * self.layer(q)
    }
}
fn lines(b: &BezPath, on: &dyn Fn(Point) -> Pos2) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = vec![];
    let mut first = Point::ZERO;
    let mut last = Point::ZERO;
    for e in b.elements() {
        match *e {
            PathEl::MoveTo(p) => {
                (first, last) = (p, p);
                out.push(vec![on(p)]);
                continue;
            }
            PathEl::LineTo(p) => out.last_mut().into_iter().for_each(|l| l.push(on(p))),
            PathEl::QuadTo(c, p) => {
                let q = kurbo::QuadBez::new(last, c, p);
                out.last_mut().into_iter().for_each(|l| l.extend((1..=10).map(|i| on(q.eval(i as f64 / 10.0)))));
            }
            PathEl::CurveTo(c, d, p) => {
                let q = kurbo::CubicBez::new(last, c, d, p);
                out.last_mut().into_iter().for_each(|l| l.extend((1..=18).map(|i| on(q.eval(i as f64 / 18.0)))));
            }
            PathEl::ClosePath => {
                out.last_mut().into_iter().for_each(|l| l.push(on(first)));
                last = first;
                continue;
            }
        }
        last = e.end_point().unwrap_or(last);
    }
    out
}
/// The outline of a free form at this moment, ready to be changed.
pub fn edit_outline(p: &mut Part, f: f64) -> &mut Vec<MaskPoint> {
    let at = f.round();
    let now = crate::paint::outline(&p.points, p.shapes.as_ref(), at);
    match &mut p.shapes {
        Some(l) if !l.is_empty() => {
            let i = l.iter().position(|k| k.t == at).unwrap_or_else(|| {
                let i = l.partition_point(|k| k.t < at);
                l.insert(i, ShapeKey { t: at, p: now });
                i
            });
            &mut l[i].p
        }
        _ => &mut p.points,
    }
}
/// Every version of the outline keeps the same number of points.
fn outlines(p: &mut Part) -> Vec<&mut Vec<MaskPoint>> {
    let Part { points, shapes, .. } = p;
    match shapes {
        Some(l) if !l.is_empty() => l.iter_mut().map(|k| &mut k.p).collect(),
        _ => vec![points],
    }
}
/// The tools. Returns false when none is in use, so that the handles work.
pub fn tools(a: &mut App, ui: &mut Ui, r: Rect, k: f64, resp: &Response) -> bool {
    let Some(tool) = a.ui.draw.tool else { return false };
    let on = |x: f64, y: f64| r.min + vec2((x * k) as f32, (y * k) as f32);
    let (mouse, m) = (mouse_at(ui), ui.input(|i| i.modifiers));
    let q = mouse.map(|q| [((q.x - r.left()) as f64 / k).round(), ((q.y - r.top()) as f64 / k).round()]);
    let (pressed, down) = ui.input(|i| (i.pointer.primary_pressed() && resp.contains_pointer(), i.pointer.primary_down()));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if tool == Draw::Text { CursorIcon::Text } else { CursorIcon::Crosshair });
    }
    if pressed {
        a.pause();
        a.ui.focus = Focus::Timeline;
    }
    let p = ui.painter().clone();
    let gold = Stroke::new(1.5, MARK);
    let Some(q) = q else { return true };
    if tool == Draw::Text {
        if pressed {
            a.ui.draw.tool = None;
            // On text that is there already, the cursor goes into it.
            let f = a.playhead();
            let s = a.seq().clone();
            let own = s.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.muted && !t.locked).filter_map(|t| t.clip_at(f));
            let hit = own.filter(|c| c.kind == ClipKind::Text).find(|c| Place2::of(a, c).has(q[0], q[1])).map(|c| c.id.clone());
            if let Some(id) = hit {
                a.set_sel([id.clone()]);
                a.start_typing(&id, false);
                a.ui.typing.iter_mut().for_each(|t| t.at = mouse);
            } else {
                let mut c = Clip {
                    name: "Text".into(),
                    text: Some(TextProps {
                        text: "Text".into(),
                        point: true,
                        style: TextStyle { align: crate::model::Align::Left, ..Default::default() },
                        ..Default::default()
                    }),
                    ..Clip::new(ClipKind::Text, 0, 1)
                };
                (c.tf.x, c.tf.y) = ((q[0] - s.width as f64 / 2.0).into(), (q[1] - s.height as f64 / 2.0).into());
                if let Some(id) = a.add_made(ClipKind::Text, Some(c), f, None) {
                    a.start_typing(&id, true);
                }
            }
            ui.ctx().request_repaint();
        }
        return true;
    }
    if let Some(form) = tool.form() {
        if pressed {
            a.ui.draw.from = Some(q);
        }
        let Some(o) = a.ui.draw.from else { return true };
        let (mut w, mut h) = (q[0] - o[0], q[1] - o[1]);
        // Polygons and stars are usually even.
        if m.shift != matches!(form, Form::Polygon | Form::Star) {
            let n = w.abs().max(h.abs());
            (w, h) = (n.copysign(w), n.copysign(h));
        }
        let c = if m.alt { Point::new(o[0], o[1]) } else { Point::new(o[0] + w / 2.0, o[1] + h / 2.0) };
        let (w, h) = if m.alt { (w.abs() * 2.0, h.abs() * 2.0) } else { (w.abs(), h.abs()) };
        let name = Draw::ALL.iter().find(|d| d.0 == tool).map_or("Shape", |d| d.2);
        let part = Part::new(form, name).with(&[("w", w), ("h", h)]);
        let far = w.hypot(h) * k > 5.0;
        if far {
            for l in lines(&part.bare(0.0), &|q| on(q.x + c.x, q.y + c.y)) {
                p.add(Shape::line(l, gold));
            }
            super::shell::tag(&p, on(q[0], q[1]) + vec2(14.0, 10.0), &format!("{w:.0} × {h:.0}"));
        }
        if !down {
            a.ui.draw.from = None;
            if far {
                a.add_part(part, c);
            } else {
                // A click without drawing chooses what is there.
                click(a, q, k);
            }
        }
        return true;
    }
    pen(a, &p, &on, q, k, pressed, down, resp.double_clicked(), m);
    true
}
#[allow(clippy::too_many_arguments)]
fn pen(
    a: &mut App,
    p: &Painter,
    on: &dyn Fn(f64, f64) -> Pos2,
    q: [f64; 2],
    k: f64,
    pressed: bool,
    down: bool,
    twice: bool,
    m: egui::Modifiers,
) {
    let gold = Stroke::new(1.5, MARK);
    let mut l = std::mem::take(&mut a.ui.draw.pen);
    let near = |x: &MaskPoint| (x.x - q[0]).hypot(x.y - q[1]) * k < 8.0;
    if twice && l.len() > 1 {
        // The second click of the pair has set a point of its own.
        if l.len() > 2 && near(&l[l.len() - 2]) {
            l.pop();
        }
        a.ui.draw.pen = l;
        return a.finish_pen(true);
    }
    let mut q = q;
    if m.shift
        && let Some(z) = l.last().filter(|_| pressed || !down)
    {
        // Straight, or at 45 degrees.
        let (dx, dy) = (q[0] - z.x, q[1] - z.y);
        let a = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
        let n = dx * a.cos() + dy * a.sin();
        q = [(z.x + n * a.cos()).round(), (z.y + n * a.sin()).round()];
    }
    if pressed {
        if l.len() > 2 && near(&l[0]) {
            a.ui.draw.pen = l;
            return a.finish_pen(false);
        }
        l.push(MaskPoint { x: q[0], y: q[1], ..Default::default() });
        a.ui.draw.bending = true;
    } else if down && a.ui.draw.bending {
        if let Some(z) = l.last_mut() {
            let d = [q[0] - z.x, q[1] - z.y];
            if d[0].hypot(d[1]) * k > 3.0 {
                (z.ox, z.oy, z.ix, z.iy) = (d[0], d[1], -d[0], -d[1]);
            }
        }
    } else {
        a.ui.draw.bending = false;
    }
    let mut shown = l.clone();
    if !l.is_empty() && !a.ui.draw.bending {
        shown.push(MaskPoint { x: q[0], y: q[1], ..Default::default() });
    }
    let line = Part { points: shown, open: true, ..Part::new(Form::Path, "") };
    for l in lines(&line.bare(0.0), &|q| on(q.x, q.y)) {
        p.add(Shape::line(l, gold));
    }
    for (i, z) in l.iter().enumerate() {
        let c = on(z.x, z.y);
        if i + 1 == l.len() && (z.ox, z.oy) != (0.0, 0.0) {
            let (u, v) = (on(z.x + z.ix, z.y + z.iy), on(z.x + z.ox, z.y + z.oy));
            p.line_segment([u, v], Stroke::new(1.0, MARK));
            [u, v].iter().for_each(|c| _ = p.circle_filled(*c, 3.0, MARK));
        }
        let first = i == 0 && l.len() > 2 && near(z);
        p.rect(
            Rect::from_center_size(c, Vec2::splat(if first { 11.0 } else { 7.0 })),
            0.0,
            if first { MARK } else { Color32::WHITE },
            Stroke::new(1.0, DARK),
            StrokeKind::Middle,
        );
    }
    a.ui.draw.pen = l;
}
/// Chooses the layer under the mouse. In a layer that is selected already, it chooses the shape.
pub fn click(a: &mut App, q: [f64; 2], k: f64) {
    let (s, f) = (a.seq().clone(), a.playhead());
    let hit = |t: &&Arc<Track>| t.kind == TrackKind::Video && !t.muted && !t.locked;
    let l = s.tracks.iter().rev().filter(hit).filter_map(|t| t.clip_at(f));
    let l = l.filter(|c| c.enabled && !matches!(c.kind, ClipKind::Adjustment | ClipKind::Solid));
    match l.cloned().find(|c| Place2::of(a, c).touch(a, q, 5.0 / k)) {
        Some(c) => a.set_sel([c.id.clone()]),
        None => a.set_sel([]),
    }
}
/// The shape of a layer at a place in the picture.
pub fn part_at(a: &App, l: &Place2, q: [f64; 2], near: f64) -> Option<String> {
    let w = Way2 { m: l.m, w: a.seq().width as f64, h: a.seq().height as f64, p: Affine::IDENTITY };
    let p = w.layer(q);
    // How far a pixel of the picture is in the layer.
    let k = (w.layer([q[0] + 1.0, q[1]]) - p).hypot();
    Some(l.c.vector.as_ref()?.hit(l.f, p.x, p.y, near * k)?.id.clone())
}
/// The handles of the chosen shape. Returns false when there is none.
pub fn part(a: &mut App, ui: &mut Ui, r: Rect, k: f64, resp: &Response) -> bool {
    let (mouse, m) = (mouse_at(ui), ui.input(|i| i.modifiers));
    let on = |q: [f64; 2]| r.min + vec2((q[0] * k) as f32, (q[1] * k) as f32);
    let back = |q: Pos2| [(q.x - r.left()) as f64 / k, (q.y - r.top()) as f64 / k];
    if let Some((h, from, l, p0)) = a.ui.draw.hold.take() {
        if ui.input(|i| i.key_pressed(Press::Escape)) {
            a.doc.cancel();
        } else if !ui.input(|i| i.pointer.primary_down()) {
            a.doc.commit();
        } else {
            if let Some(q) = mouse {
                pull(a, h, back(from), back(q), &l, &p0, m, k);
            }
            a.ui.draw.hold = Some((h, from, l, p0));
        }
    }
    let Some((c, p)) = a.part() else { return false };
    let f = a.playhead();
    let locked = a.seq().track_of(&c.id).is_none_or(|t| t.locked);
    if locked || f < c.start || f >= c.end() || a.program.playing || a.ui.overlay != Overlay::Transform {
        return false;
    }
    let l = Place2::of(a, &c);
    let w = Way2::of(a, &l, &p);
    let pt = ui.painter().clone();
    let gold = Stroke::new(1.5, MARK);
    for l in lines(&p.bare(l.f), &|q| on(w.out(q))) {
        pt.add(Shape::line(l, gold));
    }
    let mut grips: Vec<(Hold, Pos2, f32, bool)> = vec![];
    let (pw, ph) = (p.at("w", l.f) / 2.0, p.at("h", l.f) / 2.0);
    let boxed = p.form != Form::Path;
    let b = if boxed { kurbo::Rect::new(-pw, -ph, pw, ph) } else { p.bare(l.f).bounding_box() };
    let (top, mid) = (on(w.out(Point::new(b.center().x, b.y0))), on(w.out(b.center())));
    let up = (top - mid).normalized();
    let turn = top + if up == Vec2::ZERO { vec2(0.0, -24.0) } else { up * 24.0 };
    pt.line_segment([top, turn], gold);
    grips.push((Hold::Turn, turn, 5.5, true));
    if boxed {
        for (x, y) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            grips.push((Hold::Size(x, y), on(w.out(Point::new(x * pw, y * ph))), if x * y == 0.0 { 3.5 } else { 5.0 }, false));
        }
    } else {
        for (i, q) in crate::paint::outline(&p.points, p.shapes.as_ref(), l.f).iter().enumerate() {
            let c = on(w.out(Point::new(q.x, q.y)));
            for (x, y, after) in [(q.ix, q.iy, false), (q.ox, q.oy, true)] {
                if x != 0.0 || y != 0.0 {
                    let h = on(w.out(Point::new(q.x + x, q.y + y)));
                    pt.line_segment([c, h], Stroke::new(1.0, MARK));
                    grips.push((Hold::Bend(i, after), h, 4.0, true));
                }
            }
            grips.push((Hold::Point(i), c, 4.5, false));
        }
    }
    for (_, c, n, round) in &grips {
        if *round {
            pt.circle(*c, *n, Color32::WHITE, Stroke::new(1.0, DARK));
        } else {
            pt.rect(Rect::from_center_size(*c, Vec2::splat(n * 2.0)), 0.0, Color32::WHITE, Stroke::new(1.0, DARK), StrokeKind::Middle);
        }
    }
    let under = mouse.filter(|_| resp.hovered() || resp.is_pointer_button_down_on()).and_then(|q| {
        let hit = grips.iter().rev().find(|g| (g.1 - q).length() < g.2.max(5.0) + 4.0).map(|g| g.0);
        hit.or_else(|| (part_at(a, &l, back(q), 5.0 / k).as_ref() == Some(&p.id)).then_some(Hold::Move))
    });
    if a.ui.draw.hold.is_none() && resp.hovered() {
        ui.ctx().set_cursor_icon(match under {
            Some(Hold::Move) => CursorIcon::Move,
            Some(Hold::Turn) => CursorIcon::Alias,
            Some(_) => CursorIcon::PointingHand,
            None => CursorIcon::Default,
        });
    }
    let pressed = resp.contains_pointer() && ui.input(|i| i.pointer.primary_pressed());
    if let Some(q) = mouse.filter(|_| pressed && a.ui.draw.hold.is_none()) {
        a.ui.focus = Focus::Timeline;
        match under {
            Some(Hold::Point(i)) if m.alt => remove_point(a, i),
            Some(h) => {
                a.doc.begin(match h {
                    Hold::Move => "Move shape",
                    Hold::Size(..) => "Resize shape",
                    Hold::Turn => "Rotate shape",
                    _ => "Edit path",
                });
                a.ui.draw.hold = Some((h, q, Arc::new(Place2::of(a, &c)), p.clone()));
            }
            None => match part_at(a, &l, back(q), 5.0 / k) {
                Some(id) => a.choose_part(&c, Some(id)),
                None => {
                    a.ui.draw.part = None;
                    if !l.has(back(q)[0], back(q)[1]) {
                        click(a, back(q), k);
                    }
                }
            },
        }
    } else if resp.double_clicked()
        && !boxed
        && let Some(q) = mouse
    {
        if a.ui.draw.hold.take().is_some() {
            a.doc.cancel();
        }
        match under {
            Some(Hold::Point(i)) => a.patch_part("Edit path", false, |p| round_off(p, l.f, i)),
            _ => add_point(a, &p, l.f, w.back(back(q)), 9.0 / k),
        }
    }
    resp.context_menu(|ui| {
        use super::shell::plain;
        if plain(ui, "Duplicate shape", true) {
            duplicate(a, &c, &p.id);
        }
        if plain(ui, "Delete shape", true) {
            delete_part(a, &c, &p.id);
        }
        if p.form == Form::Path && plain(ui, if p.open { "Close path" } else { "Open path" }, true) {
            a.patch_part("Edit path", false, |p| p.open ^= true);
        }
        if p.form != Form::Path && plain(ui, "Turn into a free path", true) {
            a.patch_part("Turn into a free path", false, |p| free(p, l.f));
        }
    });
    true
}
fn pull(a: &mut App, h: Hold, from: [f64; 2], q: [f64; 2], l: &Place2, p0: &Part, m: egui::Modifiers, k: f64) {
    let (w, f) = (Way2::of(a, l, p0), l.f);
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let (u, v) = (w.layer(from), w.layer(q));
    let d = v - u;
    let (x0, y0) = (p0.at("x", f), p0.at("y", f));
    let id = l.c.id.clone();
    let mut set = |g: &dyn Fn(&mut Part)| {
        a.doc.live(|p| {
            let c = p.seq_mut().clip_mut(&id);
            if let Some(p) = c.and_then(|c| Arc::make_mut(c.vector.as_mut()?).part_mut(&p0.id)) {
                g(p);
            }
        })
    };
    let put = |p: &mut Part, l: &[(&str, f64)]| {
        for (k, v) in l {
            if let Some(q) = p.get_mut(k) {
                q.put(f, tenth(*v));
            }
        }
    };
    match h {
        Hold::Move => {
            let (mut x, mut y) = (x0 + d.x, y0 + d.y);
            if m.shift {
                if d.x.abs() > d.y.abs() { y = y0 } else { x = x0 }
            }
            if !m.command {
                [&mut x, &mut y].into_iter().filter(|v| v.abs() * k < 6.0).for_each(|v| *v = 0.0);
            }
            set(&|p| put(p, &[("x", x), ("y", y)]));
        }
        Hold::Turn => {
            let o = Point::new(x0, y0);
            let by = ((v - o).angle() - (u - o).angle()).to_degrees();
            let by = (by + 540.0).rem_euclid(360.0) - 180.0;
            let mut t = p0.at("turn", f) + by;
            let near = (t / 45.0).round() * 45.0;
            if m.shift {
                t = (t / 15.0).round() * 15.0;
            } else if (t - near).abs() < 2.0 {
                t = near;
            }
            set(&|p| put(p, &[("turn", t)]));
        }
        Hold::Size(sx, sy) => {
            let (w0, h0) = (p0.at("w", f), p0.at("h", f));
            let (a0, b0) = (w.back(from), w.back(q));
            let (dx, dy) = (b0.x - a0.x, b0.y - a0.y);
            // From the middle with Alt, otherwise the other side stays where it is.
            let twice = if m.alt { 2.0 } else { 1.0 };
            let (mut nw, mut nh) = ((w0 + dx * sx * twice).max(1.0), (h0 + dy * sy * twice).max(1.0));
            if m.shift && sx * sy != 0.0 && w0 > 0.0 && h0 > 0.0 {
                let n = (nw / w0).max(nh / h0);
                (nw, nh) = (w0 * n, h0 * n);
            }
            let (nw, nh) = (nw.round(), nh.round());
            let c = if m.alt { Point::ZERO } else { Point::new((nw - w0) * sx / 2.0, (nh - h0) * sy / 2.0) };
            let c = w.p * c;
            set(&|p| {
                if sx != 0.0 {
                    put(p, &[("w", nw)]);
                }
                if sy != 0.0 {
                    put(p, &[("h", nh)]);
                }
                if !m.alt {
                    put(p, &[("x", c.x), ("y", c.y)]);
                }
            });
        }
        Hold::Point(i) | Hold::Bend(i, _) => {
            let (a0, b0) = (w.back(from), w.back(q));
            let (dx, dy) = (b0.x - a0.x, b0.y - a0.y);
            let Some(o) = crate::paint::outline(&p0.points, p0.shapes.as_ref(), f).get(i).copied() else { return };
            set(&|p| {
                let Some(n) = edit_outline(p, f).get_mut(i) else { return };
                *n = o;
                match h {
                    Hold::Bend(_, after) => {
                        let (x, y) = if after { (o.ox + dx, o.oy + dy) } else { (o.ix + dx, o.iy + dy) };
                        // Both handles stay in line, unless Alt is held.
                        let other = if after { o.ix.hypot(o.iy) } else { o.ox.hypot(o.oy) } / x.hypot(y).max(1e-6);
                        let far = if m.alt { None } else { Some((-x * other, -y * other)) };
                        if after {
                            (n.ox, n.oy) = (x, y);
                            (n.ix, n.iy) = far.unwrap_or((o.ix, o.iy));
                        } else {
                            (n.ix, n.iy) = (x, y);
                            (n.ox, n.oy) = far.unwrap_or((o.ox, o.oy));
                        }
                    }
                    _ => (n.x, n.y) = (tenth(o.x + dx), tenth(o.y + dy)),
                }
            });
        }
    }
}
/// Makes a corner round, or a round point a corner.
fn round_off(p: &mut Part, f: f64, i: usize) {
    let open = p.open;
    let l = edit_outline(p, f);
    let n = l.len();
    let Some(q) = l.get(i).copied() else { return };
    let new = if (q.ix, q.iy, q.ox, q.oy) == (0.0, 0.0, 0.0, 0.0) {
        let a = if i > 0 || !open { l[(i + n - 1) % n] } else { q };
        let z = if i + 1 < n || !open { l[(i + 1) % n] } else { q };
        let (dx, dy) = ((z.x - a.x) / 6.0, (z.y - a.y) / 6.0);
        MaskPoint { ix: -dx, iy: -dy, ox: dx, oy: dy, ..q }
    } else {
        MaskPoint { x: q.x, y: q.y, ..Default::default() }
    };
    l[i] = new;
}
fn remove_point(a: &mut App, i: usize) {
    a.patch_part("Remove point", false, |p| {
        for o in outlines(p).into_iter().filter(|o| o.len() > 2 && i < o.len()) {
            o.remove(i);
        }
    });
}
fn add_point(a: &mut App, p: &Part, f: f64, q: Point, near: f64) {
    let now = crate::paint::outline(&p.points, p.shapes.as_ref(), f);
    let n = if p.open { now.len().saturating_sub(1) } else { now.len() };
    let side = |l: &[MaskPoint], i: usize| {
        let (a, z) = (l[i], l[(i + 1) % l.len()]);
        kurbo::CubicBez::new((a.x, a.y), (a.x + a.ox, a.y + a.oy), (z.x + z.ix, z.y + z.iy), (z.x, z.y))
    };
    let best = (0..n).map(|i| (i, side(&now, i).nearest(q, 0.1))).min_by(|a, b| a.1.distance_sq.total_cmp(&b.1.distance_sq));
    let Some((i, b)) = best.filter(|b| b.1.distance_sq < near * near) else { return };
    let t = b.t.clamp(0.02, 0.98);
    // The curve keeps its form.
    a.patch_part("Add point", false, |p| {
        for l in outlines(p) {
            let c = side(l, i);
            let (u, v) = (c.subsegment(0.0..t), c.subsegment(t..1.0));
            let j = (i + 1) % l.len();
            let straight = (l[i].ox, l[i].oy, l[j].ix, l[j].iy) == (0.0, 0.0, 0.0, 0.0);
            let mut new = MaskPoint { x: u.p3.x, y: u.p3.y, ..Default::default() };
            if !straight {
                (l[i].ox, l[i].oy) = (u.p1.x - u.p0.x, u.p1.y - u.p0.y);
                (l[j].ix, l[j].iy) = (v.p2.x - v.p3.x, v.p2.y - v.p3.y);
                (new.ix, new.iy) = (u.p2.x - u.p3.x, u.p2.y - u.p3.y);
                (new.ox, new.oy) = (v.p1.x - v.p0.x, v.p1.y - v.p0.y);
            }
            l.insert(i + 1, new);
        }
    });
}
/// Turns a rectangle, star and so on into points that can be moved one by one.
pub fn free(p: &mut Part, f: f64) {
    let mut l: Vec<MaskPoint> = vec![];
    for s in p.bare(f).segments() {
        let c = s.to_cubic();
        let line = matches!(s, kurbo::PathSeg::Line(_));
        if l.is_empty() {
            l.push(MaskPoint { x: c.p0.x, y: c.p0.y, ..Default::default() });
        }
        if !line && let Some(z) = l.last_mut() {
            (z.ox, z.oy) = (c.p1.x - c.p0.x, c.p1.y - c.p0.y);
        }
        let mut n = MaskPoint { x: c.p3.x, y: c.p3.y, ..Default::default() };
        if !line {
            (n.ix, n.iy) = (c.p2.x - c.p3.x, c.p2.y - c.p3.y);
        }
        l.push(n);
    }
    // The last point is the first one again.
    if l.len() > 2 {
        let z = l.pop().unwrap();
        (l[0].ix, l[0].iy) = (z.ix, z.iy);
    }
    (p.form, p.points, p.open, p.shapes) = (Form::Path, l, false, None);
    for k in ["w", "h", "round", "corners", "inner"] {
        p.set.shift_remove(k);
    }
}
pub fn duplicate(a: &mut App, c: &Clip, id: &str) {
    let new = uid().to_string();
    a.patch("Duplicate shape", &[c.id.clone()], false, |c| {
        let Some(v) = c.vector.as_mut().map(Arc::make_mut) else { return };
        if let Some(i) = v.parts.iter().position(|p| p.id == id) {
            let p = Part { id: new.clone(), ..v.parts[i].clone() };
            v.parts.insert(i + 1, p);
        }
    });
    a.choose_part(c, Some(new));
}
// ---- the panel -------------------------------------------------------------------------
/// The settings of a shape layer: its shapes, and everything about the chosen one.
pub fn panel(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(v) = c.vector.clone() else { return };
    list(a, ui, c, &v);
    // With only one shape, nobody has to choose it first.
    let chosen = a.ui.draw.part.as_ref().and_then(|p| v.part(p)).or(v.parts.first().filter(|_| v.parts.len() == 1));
    let Some(p) = chosen else {
        _ = note(ui, "Choose a shape here, or double-click it in the picture, to change it.");
        return;
    };
    section(
        a,
        ui,
        "Form",
        |_, _| (),
        |a, ui| {
            if p.form == Form::Path {
                path_row(a, ui, c, p);
            } else {
                let l: Vec<_> = Draw::ALL.iter().filter_map(|d| Some((d.0.form()?, d.2.to_string()))).collect();
                if let Some(v) = row(ui, "Form", |ui| choose(ui, "form", &p.form, &l, 0.0)) {
                    change(a, c, p, "Form", |p| p.form = v);
                }
            }
            settings(a, ui, c, p, &["x", "y", "w", "h", "size", "turn", "round", "corners", "inner"]);
            if p.form != Form::Path {
                buttons(ui, |ui| {
                    if ui.button("Turn into a free path").on_hover_text("Then every point can be moved").clicked() {
                        let f = (a.playhead() - c.start) as f64;
                        change(a, c, p, "Turn into a free path", |p| free(p, f));
                    }
                });
            }
        },
    );
    section(
        a,
        ui,
        "Fill",
        |_, _| (),
        |a, ui| {
            let l = [(Ink::Solid, "Color"), (Ink::Linear, "Linear"), (Ink::Radial, "Radial"), (Ink::None, "None")];
            if let Some(v) = row(ui, "Fill", |ui| seg(ui, p.fill, &l)) {
                change(a, c, p, "Fill", |p| p.fill = v);
            }
            if p.fill == Ink::None {
                return;
            }
            colors(a, ui, c, p, if p.fill == Ink::Solid { "Color" } else { "From" }, FILL);
            if p.fill != Ink::Solid {
                colors(a, ui, c, p, "To", SECOND);
            }
            settings(a, ui, c, p, &["angle", "seen"]);
            if p.form == Form::Path
                && let Some(v) = row(ui, "", |ui| toggle(ui, p.holes, "Overlapping areas become holes"))
            {
                change(a, c, p, "Holes", |p| p.holes = v);
            }
        },
    );
    section(
        a,
        ui,
        "Line",
        |_, _| (),
        |a, ui| {
            if let Some(v) = row(ui, "Line", |ui| toggle(ui, p.line != Ink::None, "On")) {
                change(a, c, p, "Line", |p| p.line = if v { Ink::Solid } else { Ink::None });
            }
            if p.line == Ink::None {
                return;
            }
            colors(a, ui, c, p, "Color", LINE);
            settings(a, ui, c, p, &["line", "lineSeen"]);
            let l = [(Cap::Butt, "Flat"), (Cap::Round, "Round"), (Cap::Square, "Square")];
            if let Some(v) = row(ui, "Ends", |ui| seg(ui, p.cap, &l)) {
                change(a, c, p, "Line ends", |p| p.cap = v);
            }
            let l = [(Join::Miter, "Sharp"), (Join::Round, "Round"), (Join::Bevel, "Cut")];
            if let Some(v) = row(ui, "Corners", |ui| seg(ui, p.join, &l)) {
                change(a, c, p, "Line corners", |p| p.join = v);
            }
            settings(a, ui, c, p, &["dash", "gap", "shift"]);
        },
    );
    section(
        a,
        ui,
        "Draw itself",
        |_, _| (),
        |a, ui| {
            settings(a, ui, c, p, &["from", "to", "along"]);
            buttons(ui, |ui| {
                if ui.button("Draw over one second").on_hover_text("Adds keyframes from the playhead on").clicked() {
                    let (t, n) = ((a.playhead() - c.start).clamp(0, c.dur - 1) as f64, a.fps().round());
                    let end = (t + n).min((c.dur - 1) as f64).max(t + 1.0);
                    change(a, c, p, "Draw over one second", |p| {
                        let soft = |t: f64, v: f64| Key { t, v, e: Ease::Ease, s: None };
                        p.set.insert("to".into(), Param::Keys(Arc::new(vec![soft(t, 0.0), soft(end, 100.0)])));
                        if p.fill == Ink::None && p.line == Ink::None {
                            p.line = Ink::Solid;
                        }
                    });
                }
            });
            note(ui, "Shows only a part of the outline. Keyframes on \"Draw to\" let it draw itself.");
        },
    );
    section(
        a,
        ui,
        "Copies",
        |_, _| (),
        |a, ui| {
            settings(a, ui, c, p, &["copies"]);
            if p.get("copies").is_some_and(|p| p.animated()) || p.at("copies", 0.0) > 1.0 {
                settings(a, ui, c, p, &["copyX", "copyY", "copyTurn", "copySize", "copySeen", "copyFrom"]);
            }
        },
    );
}
fn change(a: &mut App, c: &Clip, p: &Part, label: &str, f: impl Fn(&mut Part)) {
    a.patch(label, &[c.id.clone()], true, |c| {
        if let Some(p) = c.vector.as_mut().and_then(|v| Arc::make_mut(v).part_mut(&p.id)) {
            f(p);
        }
    });
}
fn settings(a: &mut App, ui: &mut Ui, c: &Clip, p: &Part, l: &[&'static str]) {
    for k in l.iter().filter(|k| p.uses(k)) {
        let Some(s) = crate::vector::setting(k) else { continue };
        let w = a.seq().width.max(a.seq().height) as f64;
        // The slider has a useful range, and more can be typed.
        let (lo, hi) = match *k {
            "x" | "y" => (-w / 2.0, w / 2.0),
            "w" | "h" => (0.0, w),
            "size" => (0.0, 300.0),
            "round" => (0.0, 200.0),
            "corners" => (3.0, 24.0),
            "inner" => (0.0, 100.0),
            "line" | "dash" | "gap" | "shift" => (if *k == "shift" { -100.0 } else { 0.0 }, 100.0),
            "copies" => (1.0, 30.0),
            "copyX" | "copyY" => (-400.0, 400.0),
            "copyFrom" => (-20.0, 20.0),
            _ if s.unit == "°" => (-360.0, 360.0),
            _ => (s.min, s.max),
        };
        let span = span(lo, hi).step(if s.unit == "px" || matches!(*k, "corners" | "copies") { 1.0 } else { 0.1 }).def(s.def).unit(s.unit);
        let Some(now) = p.get(k) else { continue };
        let (id, k) = (p.id.clone(), *k);
        prow(a, ui, c, s.label, now, span, super::kit::path(move |c| Arc::make_mut(c.vector.as_mut()?).part_mut(&id)?.get_mut(k)));
    }
}
/// A color that can have keyframes.
fn colors(a: &mut App, ui: &mut Ui, c: &Clip, p: &Part, name: &str, k: [&str; 3]) {
    use crate::anim::Spot;
    let l: Vec<Spot> = k.iter().map(|k| Spot::Part(p.id.clone(), k.to_string())).collect();
    row(ui, name, |ui| {
        super::layers::values(a, ui, c, &l, name);
        let moves = k.iter().any(|k| p.get(k).is_some_and(|p| p.animated()));
        if ib(ui, "clock", if moves { "Remove all keyframes of this setting" } else { "Animate this setting" }, moves) {
            super::layers::animate(a, c, &l, name);
        }
    });
}
fn path_row(a: &mut App, ui: &mut Ui, c: &Clip, p: &Part) {
    let t = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    if let Some(v) = row(ui, "Path", |ui| toggle(ui, !p.open, "Closed")) {
        change(a, c, p, "Close path", |p| p.open = !v);
    }
    let n = p.shapes.as_ref().map_or(0, |l| l.len());
    buttons(ui, |ui| {
        if n == 0 {
            if ui.button("Animate the form").on_hover_text("From now on, changes to its points become keyframes").clicked() {
                change(a, c, p, "Animate the form", |p| p.shapes = Some(vec![ShapeKey { t, p: p.points.clone() }]));
            }
            return;
        }
        let l = p.shapes.as_ref().unwrap();
        ui.label(dim(if n == 1 { "1 keyframe".to_string() } else { format!("{n} keyframes") }));
        let (before, after) = (l.iter().rev().find(|k| k.t < t - 0.5).map(|k| k.t), l.iter().find(|k| k.t > t + 0.5).map(|k| k.t));
        for (icon, hint, to) in [("back", "Previous keyframe", before), ("fwd", "Next keyframe", after)] {
            if ib(ui, icon, hint, false)
                && let Some(t) = to
            {
                a.seek(c.start + t.round() as i64);
            }
        }
        if n > 1
            && let Some(i) = l.iter().position(|k| (k.t - t).abs() < 0.5)
            && little(ui, "Remove this one")
        {
            change(a, c, p, "Delete keyframe", |p| _ = p.shapes.as_mut().map(|l| l.remove(i)));
        }
        if little(ui, "Remove all") {
            change(a, c, p, "Remove keyframes", |p| {
                p.points = crate::paint::outline(&p.points, p.shapes.as_ref(), t);
                p.shapes = None;
            });
        }
    });
}
/// The shapes, with the highest at the top.
fn list(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, v: &Vector) {
    ui.add_space(4.0);
    let mut dropped = None;
    let top = ui.cursor().top();
    let n = v.parts.len();
    for p in v.parts.iter().rev() {
        let on = a.ui.draw.part.as_ref() == Some(&p.id);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
        let fill = if on {
            Color32::from_rgb(0x4a, 0x40, 0x20)
        } else if resp.hovered() {
            RAISE2
        } else {
            RAISE
        };
        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 2.0, fill);
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 0.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
            if ib_small(ui, if p.on { "eye" } else { "eyeoff" }, if p.on { "Hide shape" } else { "Show shape" }) {
                change(a, c, p, "Show shape", |p| p.on ^= true);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ib_small(ui, "trash", "Delete shape") {
                    delete_part(a, c, &p.id);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(&p.name).selectable(false).truncate()));
            });
        });
        resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, &p.name));
        let ask = |a: &mut App| {
            let (clip, id) = (c.id.clone(), p.id.clone());
            a.rename("Rename shape", &p.name, move |a, v| {
                a.patch("Rename shape", &[clip.clone()], false, |c| {
                    if let Some(p) = c.vector.as_mut().and_then(|x| Arc::make_mut(x).part_mut(&id)) {
                        p.name = v.clone();
                    }
                })
            });
        };
        if resp.drag_stopped() {
            dropped = mouse_at(ui).map(|q| (p.id.clone(), q.y));
        } else if resp.double_clicked() {
            ask(a);
        } else if resp.clicked() {
            a.choose_part(c, Some(p.id.clone()));
        }
        resp.context_menu(|ui| {
            use super::shell::plain;
            if plain(ui, "Rename…", true) {
                ask(a);
            }
            if plain(ui, "Duplicate shape", true) {
                duplicate(a, c, &p.id);
            }
            if plain(ui, "Delete shape", true) {
                delete_part(a, c, &p.id);
            }
        });
    }
    if let Some((id, y)) = dropped {
        let to = (((y - top) / (24.0 + ui.spacing().item_spacing.y)).floor().max(0.0) as usize).min(n - 1);
        a.patch("Move shape", &[c.id.clone()], false, |c| {
            let Some(v) = c.vector.as_mut().map(Arc::make_mut) else { return };
            if let Some(i) = v.parts.iter().position(|p| p.id == id) {
                let p = v.parts.remove(i);
                v.parts.insert(n - 1 - to, p);
            }
        });
    }
    ui.add_space(4.0);
    buttons(ui, |ui| {
        ui.label(dim("Add"));
        for (d, icon, name, _) in Draw::ALL.iter().filter(|d| d.0 != Draw::Text) {
            if ib(ui, icon, *name, a.ui.draw.tool == Some(*d)) {
                a.draw(*d);
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A shape that becomes a free path keeps its form.
    #[test]
    fn free_paths_keep_their_form() {
        for form in [Form::Rect, Form::Ellipse, Form::Polygon, Form::Star] {
            for round in [0.0, 30.0] {
                let p = Part::new(form, "").with(&[("w", 300.0), ("h", 200.0), ("round", round)]);
                let mut q = p.clone();
                free(&mut q, 0.0);
                let (a, b) = (p.bare(0.0), q.bare(0.0));
                assert!((a.area().abs() - b.area().abs()).abs() < 1.0, "{form:?} {round}: {} {}", a.area(), b.area());
                assert!((a.bounding_box().width() - b.bounding_box().width()).abs() < 0.01);
            }
        }
    }
}
