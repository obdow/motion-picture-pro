//! Shape layers: drawn forms with a fill, a line, parts that draw themselves, and copies. Everything about them can have keyframes.
use crate::model::{MaskPoint, Param, ShapeKey, names, uid};
use crate::paint::outline;
use indexmap::IndexMap;
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use tiny_skia::{FillRule, LineCap, LineJoin, PixmapMut, Shader, SpreadMode, Transform};

names!(Form { Rect = "rect", Ellipse = "ellipse", Polygon = "polygon", Star = "star", Path = "path" });
names!(Ink { Solid = "solid", None = "none", Linear = "linear", Radial = "radial" });
names!(Cap { Butt = "butt", Round = "round", Square = "square" });
names!(Join { Miter = "miter", Round = "round", Bevel = "bevel" });

/// The shapes of a layer, from the lowest to the highest.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Vector {
    pub parts: Vec<Part>,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub form: Form,
    pub fill: Ink,
    pub line: Ink,
    pub cap: Cap,
    pub join: Join,
    /// Overlapping areas become holes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub holes: bool,
    /// The outline of a free form, in pixels from its own center.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<MaskPoint>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// The outline at several moments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shapes: Option<Vec<ShapeKey>>,
    /// More outlines that belong to it, such as the hole in an O.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Outline>,
    /// Settings that differ from the usual ones in `SETTINGS`.
    pub set: IndexMap<String, Param>,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outline {
    pub p: Vec<MaskPoint>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}
impl Default for Part {
    fn default() -> Self {
        Part {
            id: String::new(),
            name: String::new(),
            on: true,
            form: Form::Rect,
            fill: Ink::Solid,
            line: Ink::None,
            cap: Cap::Butt,
            join: Join::Miter,
            holes: false,
            points: vec![],
            open: false,
            shapes: None,
            more: vec![],
            set: IndexMap::new(),
        }
    }
}
impl Vector {
    /// The same shapes in another size.
    pub fn resized(mut self, by: f64) -> Self {
        let pts = |l: &mut Vec<MaskPoint>| {
            for q in l {
                for n in [&mut q.x, &mut q.y, &mut q.ix, &mut q.iy, &mut q.ox, &mut q.oy] {
                    *n *= by;
                }
            }
        };
        for p in &mut self.parts {
            pts(&mut p.points);
            p.more.iter_mut().for_each(|o| pts(&mut o.p));
            p.shapes.iter_mut().flatten().for_each(|s| pts(&mut s.p));
            for s in SETTINGS.iter().filter(|s| s.unit == "px") {
                if !p.uses(s.k) || s.def == 0.0 && !p.set.contains_key(s.k) {
                    continue;
                }
                match p.get_mut(s.k) {
                    Some(Param::Num(n)) => *n *= by,
                    Some(k) => k.map_keys(|k| {
                        k.v *= by;
                        k.s = k.s.map(|s| s.map(|x| x * by));
                    }),
                    None => {}
                }
            }
        }
        self
    }
}
/// A setting: its name in files, its name for people, unit, smallest, largest and usual value.
pub struct Setting {
    pub k: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub def: f64,
}
const FAR: f64 = 1e6;
const fn s(k: &'static str, label: &'static str, unit: &'static str, min: f64, max: f64, def: f64) -> Setting {
    Setting { k, label, unit, min, max, def }
}
pub const SETTINGS: [Setting; 35] = [
    s("x", "Position X", "px", -FAR, FAR, 0.0),
    s("y", "Position Y", "px", -FAR, FAR, 0.0),
    s("w", "Width", "px", 0.0, FAR, 400.0),
    s("h", "Height", "px", 0.0, FAR, 400.0),
    s("size", "Size", "%", 0.0, FAR, 100.0),
    s("turn", "Rotation", "°", -FAR, FAR, 0.0),
    s("round", "Round corners", "px", 0.0, FAR, 0.0),
    s("corners", "Corners", "", 3.0, 200.0, 5.0),
    s("inner", "Inner size", "%", 0.0, 400.0, 45.0),
    s("r", "Fill red", "", 0.0, 255.0, 242.0),
    s("g", "Fill green", "", 0.0, 255.0, 199.0),
    s("b", "Fill blue", "", 0.0, 255.0, 68.0),
    s("r2", "Second red", "", 0.0, 255.0, 214.0),
    s("g2", "Second green", "", 0.0, 255.0, 72.0),
    s("b2", "Second blue", "", 0.0, 255.0, 60.0),
    s("angle", "Gradient angle", "°", -FAR, FAR, 90.0),
    s("seen", "Fill opacity", "%", 0.0, 100.0, 100.0),
    s("lr", "Line red", "", 0.0, 255.0, 255.0),
    s("lg", "Line green", "", 0.0, 255.0, 255.0),
    s("lb", "Line blue", "", 0.0, 255.0, 255.0),
    s("line", "Line width", "px", 0.0, FAR, 12.0),
    s("lineSeen", "Line opacity", "%", 0.0, 100.0, 100.0),
    s("dash", "Dash", "px", 0.0, FAR, 0.0),
    s("gap", "Gap", "px", 0.0, FAR, 0.0),
    s("shift", "Dash offset", "px", -FAR, FAR, 0.0),
    s("from", "Draw from", "%", 0.0, 100.0, 0.0),
    s("to", "Draw to", "%", 0.0, 100.0, 100.0),
    s("along", "Draw offset", "°", -FAR, FAR, 0.0),
    s("copies", "Copies", "", 1.0, 500.0, 1.0),
    s("copyX", "Copy X", "px", -FAR, FAR, 0.0),
    s("copyY", "Copy Y", "px", -FAR, FAR, 0.0),
    s("copyTurn", "Copy rotation", "°", -FAR, FAR, 0.0),
    s("copySize", "Copy size", "%", 1.0, 1000.0, 100.0),
    s("copySeen", "Last copy opacity", "%", 0.0, 100.0, 100.0),
    s("copyFrom", "Copy offset", "", -FAR, FAR, 0.0),
];
/// How they are listed: a name, and the settings that belong together.
pub const LINES: [(&str, &[&str]); 25] = [
    ("Position", &["x", "y"]),
    ("Size", &["w", "h"]),
    ("Scale", &["size"]),
    ("Rotation", &["turn"]),
    ("Round corners", &["round"]),
    ("Corners", &["corners"]),
    ("Inner size", &["inner"]),
    ("Fill color", &["r", "g", "b"]),
    ("Second color", &["r2", "g2", "b2"]),
    ("Gradient angle", &["angle"]),
    ("Fill opacity", &["seen"]),
    ("Line color", &["lr", "lg", "lb"]),
    ("Line width", &["line"]),
    ("Line opacity", &["lineSeen"]),
    ("Dashes", &["dash", "gap"]),
    ("Dash offset", &["shift"]),
    ("Draw from", &["from"]),
    ("Draw to", &["to"]),
    ("Draw offset", &["along"]),
    ("Copies", &["copies"]),
    ("Copy position", &["copyX", "copyY"]),
    ("Copy rotation", &["copyTurn"]),
    ("Copy size", &["copySize"]),
    ("Last copy opacity", &["copySeen"]),
    ("Copy offset", &["copyFrom"]),
];
pub const FILL: [&str; 3] = ["r", "g", "b"];
pub const SECOND: [&str; 3] = ["r2", "g2", "b2"];
pub const LINE: [&str; 3] = ["lr", "lg", "lb"];
pub fn setting(k: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.k == k)
}
static USUAL: LazyLock<IndexMap<&'static str, Param>> = LazyLock::new(|| SETTINGS.iter().map(|s| (s.k, Param::Num(s.def))).collect());

impl Part {
    pub fn new(form: Form, name: &str) -> Self {
        Part { id: uid().to_string(), name: name.into(), form, ..Default::default() }
    }
    pub fn with(mut self, l: &[(&str, f64)]) -> Self {
        for (k, v) in l {
            self.set.insert((*k).into(), Param::Num(*v));
        }
        self
    }
    /// The settings that make a difference for this kind of shape.
    pub fn uses(&self, k: &str) -> bool {
        let f = self.form;
        match k {
            "w" | "h" => f != Form::Path,
            "round" => matches!(f, Form::Rect | Form::Polygon | Form::Star),
            "corners" => matches!(f, Form::Polygon | Form::Star),
            "inner" => f == Form::Star,
            "r" | "g" | "b" | "seen" => self.fill != Ink::None,
            "r2" | "g2" | "b2" => matches!(self.fill, Ink::Linear | Ink::Radial),
            "angle" => self.fill == Ink::Linear,
            "lr" | "lg" | "lb" | "line" | "lineSeen" | "dash" | "gap" | "shift" => self.line != Ink::None,
            _ => true,
        }
    }
    pub fn get(&self, k: &str) -> Option<&Param> {
        self.set.get(k).or_else(|| USUAL.get(k))
    }
    /// The setting, written down even when it has its usual value.
    pub fn get_mut(&mut self, k: &str) -> Option<&mut Param> {
        let d = setting(k)?.def;
        Some(self.set.entry(k.into()).or_insert(Param::Num(d)))
    }
    pub fn at(&self, k: &str, f: f64) -> f64 {
        self.get(k).map_or(0.0, |p| p.at(f))
    }
    pub fn color(&self, k: &[&str; 3], f: f64) -> [u8; 3] {
        k.map(|k| self.at(k, f).round().clamp(0.0, 255.0) as u8)
    }
    pub fn moves(&self) -> bool {
        self.set.values().any(|p| p.animated()) || self.shapes.as_ref().is_some_and(|s| s.len() > 1)
    }
    /// The outline itself, around its own center.
    pub fn bare(&self, f: f64) -> BezPath {
        let at = |k| self.at(k, f);
        let (w, h) = (at("w"), at("h"));
        let mut b = match self.form {
            Form::Rect => {
                let r = at("round").min(w.min(h) / 2.0).max(0.0);
                let q = Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0);
                // Starts at the top in the middle, so that it draws itself from there.
                if r > 0.0 { from_top(q.to_rounded_rect(r).to_path(0.01)) } else { from_top(q.to_path(0.01)) }
            }
            Form::Ellipse => {
                let e = kurbo::Ellipse::new((0.0, 0.0), (w / 2.0, h / 2.0), 0.0);
                Affine::scale_non_uniform(w.max(1e-6) / h.max(1e-6), 1.0)
                    * Affine::rotate(-std::f64::consts::FRAC_PI_2)
                    * Affine::scale_non_uniform(h.max(1e-6) / w.max(1e-6), 1.0)
                    * e.to_path(0.01)
            }
            Form::Polygon | Form::Star => {
                let n = at("corners").round().clamp(3.0, 200.0) as usize;
                let star = self.form == Form::Star;
                let all = if star { n * 2 } else { n };
                let l: Vec<Point> = (0..all)
                    .map(|i| {
                        let a = std::f64::consts::TAU * i as f64 / all as f64 - std::f64::consts::FRAC_PI_2;
                        let k = if star && i % 2 == 1 { at("inner") / 100.0 } else { 1.0 };
                        Point::new(a.cos() * w / 2.0 * k, a.sin() * h / 2.0 * k)
                    })
                    .collect();
                corners(&l, at("round"))
            }
            Form::Path => {
                let mut b = BezPath::new();
                contour(&mut b, &outline(&self.points, self.shapes.as_ref(), f), self.open);
                b
            }
        };
        for o in &self.more {
            contour(&mut b, &o.p, o.open);
        }
        b
    }
    /// From its own outline to pixels from the center of the layer.
    pub fn place(&self, f: f64) -> Affine {
        let at = |k| self.at(k, f);
        Affine::translate((at("x"), at("y"))) * Affine::rotate(at("turn").to_radians()) * Affine::scale(at("size") / 100.0)
    }
    /// Where its copies are, with their opacity, from the lowest to the highest.
    pub fn copies(&self, f: f64) -> Vec<(Affine, f64)> {
        let at = |k| self.at(k, f);
        let n = at("copies").round().clamp(1.0, 500.0) as i64;
        let off = at("copyFrom");
        let one = |i: f64| {
            Affine::translate((at("copyX") * i, at("copyY") * i))
                * Affine::rotate((at("copyTurn") * i).to_radians())
                * Affine::scale((at("copySize") / 100.0).max(0.01).powf(i))
        };
        let last = at("copySeen") / 100.0;
        let seen = |i: i64| if n > 1 { 1.0 + (last - 1.0) * i as f64 / (n - 1) as f64 } else { 1.0 };
        (0..n).rev().map(|i| (if n == 1 && off == 0.0 { Affine::IDENTITY } else { one(i as f64 + off) }, seen(i))).collect()
    }
    /// The outline with what is not drawn yet left out.
    fn shown(&self, f: f64) -> BezPath {
        let b = self.bare(f);
        let (from, to, along) = (self.at("from", f) / 100.0, self.at("to", f) / 100.0, self.at("along", f) / 360.0);
        if from.min(to) <= 0.0 && from.max(to) >= 1.0 { b } else { part_of(&b, from.min(to), from.max(to), along) }
    }
    /// What it covers, in pixels from the center of the layer.
    pub fn bounds(&self, f: f64) -> Option<Rect> {
        if !self.on {
            return None;
        }
        let b = self.shown(f);
        if b.elements().len() < 2 {
            return None;
        }
        let m = self.place(f);
        let wide = if self.line == Ink::None {
            0.0
        } else {
            self.at("line", f) * 0.5 * self.at("size", f) / 100.0 * if self.join == Join::Miter { 4.0 } else { 1.5 }
        };
        let r = (m * b).bounding_box().inflate(wide, wide);
        self.copies(f).iter().map(|(c, _)| c.transform_rect_bbox(r)).reduce(|a, b| a.union(b))
    }
}
/// Turns a closed outline so that it starts at the middle of its top edge.
fn from_top(b: BezPath) -> BezPath {
    let segs: Vec<PathSeg> = b.segments().collect();
    let top = b.bounding_box().y0;
    let flat = |s: &PathSeg| (s.start().y - top).abs() < 1e-6 && (s.end().y - top).abs() < 1e-6 && s.arclen(0.1) > 1e-6;
    let Some(i) = segs.iter().position(flat) else { return b };
    let (a, z) = (segs[i].subsegment(0.5..1.0), segs[i].subsegment(0.0..0.5));
    let l = std::iter::once(a).chain(segs[i + 1..].iter().copied()).chain(segs[..i].iter().copied()).chain([z]);
    let mut o = BezPath::from_path_segments(l);
    o.close_path();
    o
}
/// A closed line through these corners. Rounding never takes more than half of a side.
fn corners(l: &[Point], r: f64) -> BezPath {
    let n = l.len();
    let mut b = BezPath::new();
    for i in 0..n {
        let (p, a, z) = (l[i], l[(i + n - 1) % n], l[(i + 1) % n]);
        if r <= 0.0 {
            if i == 0 {
                b.move_to(p)
            } else {
                b.line_to(p)
            }
            continue;
        }
        let cut = |to: Point| {
            let d: Vec2 = to - p;
            p + d * (r / d.hypot().max(1e-9)).min(0.5)
        };
        if i == 0 {
            b.move_to(cut(a))
        } else {
            b.line_to(cut(a))
        }
        b.quad_to(p, cut(z));
    }
    b.close_path();
    b
}
fn contour(b: &mut BezPath, p: &[MaskPoint], open: bool) {
    let Some(a) = p.first() else { return };
    b.move_to((a.x, a.y));
    let n = p.len();
    for i in 0..if open { n - 1 } else { n } {
        let (a, z) = (&p[i], &p[(i + 1) % n]);
        if (a.ox, a.oy, z.ix, z.iy) == (0.0, 0.0, 0.0, 0.0) {
            b.line_to((z.x, z.y));
        } else {
            b.curve_to((a.x + a.ox, a.y + a.oy), (z.x + z.ix, z.y + z.iy), (z.x, z.y));
        }
    }
    if !open {
        b.close_path();
    }
}
/// Only a part of every outline, by its length. `along` moves the part around.
fn part_of(b: &BezPath, from: f64, to: f64, along: f64) -> BezPath {
    const FINE: f64 = 0.01;
    let mut out = BezPath::new();
    let mut each = |l: &[PathSeg]| {
        let len: Vec<f64> = l.iter().map(|s| s.arclen(FINE)).collect();
        let all: f64 = len.iter().sum();
        if all <= 0.0 || to - from <= 1e-9 {
            return;
        }
        let a = (from + along).rem_euclid(1.0);
        let z = a + (to - from);
        let mut started = false;
        // Past the end it goes on at the start.
        for (x, y) in [(a, z.min(1.0)), (0.0, z - 1.0)] {
            if y <= x {
                continue;
            }
            let (mut at, x, y) = (0.0, x * all, y * all);
            for (s, n) in l.iter().zip(&len) {
                let (p, q) = ((x - at).max(0.0), (y - at).min(*n));
                at += n;
                if q - p <= 1e-9 {
                    continue;
                }
                let t = |v: f64| {
                    if v <= 0.0 {
                        0.0
                    } else if v >= *n {
                        1.0
                    } else {
                        s.inv_arclen(v, FINE)
                    }
                };
                let c = s.subsegment(t(p)..t(q));
                let gap =
                    !started || !matches!(out.elements().last(), Some(e) if e.end_point().is_some_and(|e| (e - c.start()).hypot() < 1e-3));
                if gap {
                    out.move_to(c.start());
                }
                started = true;
                out.push(c.as_path_el());
            }
        }
    };
    let mut run: Vec<PathSeg> = vec![];
    for s in b.segments() {
        if run.last().is_some_and(|l| (l.end() - s.start()).hypot() > 1e-6) {
            each(&run);
            run.clear();
        }
        run.push(s);
    }
    each(&run);
    out
}
impl Vector {
    pub fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
    pub fn part_mut(&mut self, id: &str) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }
    pub fn moves(&self) -> bool {
        self.parts.iter().any(|p| p.moves())
    }
    pub fn bounds(&self, f: f64) -> Option<Rect> {
        self.parts.iter().filter_map(|p| p.bounds(f)).reduce(|a, b| a.union(b))
    }
    /// The highest shape at a place, in pixels from the center of the layer. Thin lines are easier to hit than they look.
    pub fn hit(&self, f: f64, x: f64, y: f64, near: f64) -> Option<&Part> {
        self.parts.iter().rev().filter(|p| p.on).find(|p| {
            p.copies(f).iter().any(|(m, _)| {
                let q = (*m * p.place(f)).inverse() * Point::new(x, y);
                let b = p.bare(f);
                let reach = near.max(if p.line != Ink::None { p.at("line", f) / 2.0 } else { 0.0 });
                p.fill != Ink::None && b.contains(q)
                    || b.segments().any(|s| kurbo::ParamCurveNearest::nearest(&s, q, 0.1).distance_sq < reach * reach)
            })
        })
    }
}
fn skia(b: &BezPath) -> Option<tiny_skia::Path> {
    let mut o = tiny_skia::PathBuilder::new();
    let f = |p: &Point| (p.x as f32, p.y as f32);
    for e in b.elements() {
        match e {
            PathEl::MoveTo(a) => o.move_to(f(a).0, f(a).1),
            PathEl::LineTo(a) => o.line_to(f(a).0, f(a).1),
            PathEl::QuadTo(a, b) => o.quad_to(f(a).0, f(a).1, f(b).0, f(b).1),
            PathEl::CurveTo(a, b, c) => o.cubic_to(f(a).0, f(a).1, f(b).0, f(b).1, f(c).0, f(c).1),
            PathEl::ClosePath => o.close(),
        }
    }
    o.finish()
}
fn matrix(a: Affine) -> Transform {
    let [a, b, c, d, e, f] = a.as_coeffs().map(|v| v as f32);
    Transform::from_row(a, b, c, d, e, f)
}
/// Draws the shapes. `k` pixels of the picture are one of the sequence, and `at` is the center of the layer in the picture.
pub fn draw(px: &mut PixmapMut, v: &Vector, f: f64, k: f64, at: (f64, f64)) {
    let base = Affine::translate(at) * Affine::scale(k);
    for p in v.parts.iter().filter(|p| p.on) {
        let whole = p.bare(f);
        let b = p.shown(f);
        let Some(path) = skia(&b) else { continue };
        let m = p.place(f);
        let ink = |c: [u8; 3], a: f64| {
            let mut c = tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255);
            c.set_alpha(a.clamp(0.0, 1.0) as f32);
            c
        };
        for (copy, seen) in p.copies(f) {
            let t = matrix(base * copy * m);
            let paint = |s: Shader<'static>| tiny_skia::Paint { shader: s, anti_alias: true, ..Default::default() };
            if p.fill != Ink::None {
                let a = p.at("seen", f) / 100.0 * seen;
                let (c, d) = (ink(p.color(&FILL, f), a), ink(p.color(&SECOND, f), a));
                let stops = || vec![tiny_skia::GradientStop::new(0.0, c), tiny_skia::GradientStop::new(1.0, d)];
                let r = whole.bounding_box();
                let (o, pt) = (r.center(), |x: f64, y: f64| tiny_skia::Point::from_xy(x as f32, y as f32));
                let id = Transform::identity();
                let s = match p.fill {
                    Ink::Linear => {
                        let (s, q) = p.at("angle", f).to_radians().sin_cos();
                        // Long enough that the corners have the pure colors.
                        let l = (r.width() * q.abs() + r.height() * s.abs()) / 2.0;
                        tiny_skia::LinearGradient::new(
                            pt(o.x - q * l, o.y - s * l),
                            pt(o.x + q * l, o.y + s * l),
                            stops(),
                            SpreadMode::Pad,
                            id,
                        )
                    }
                    Ink::Radial => {
                        let l = (r.width().max(r.height()) / 2.0) as f32;
                        tiny_skia::RadialGradient::new(pt(o.x, o.y), 0.0, pt(o.x, o.y), l, stops(), SpreadMode::Pad, id)
                    }
                    _ => None,
                };
                let rule = if p.holes { FillRule::EvenOdd } else { FillRule::Winding };
                px.fill_path(&path, &paint(s.unwrap_or(Shader::SolidColor(c))), rule, t, None);
            }
            let w = p.at("line", f);
            if p.line != Ink::None && w > 0.0 {
                let (dash, gap) = (p.at("dash", f), p.at("gap", f));
                let gap = if gap > 0.0 { gap } else { dash };
                let s = tiny_skia::Stroke {
                    width: w as f32,
                    line_cap: [LineCap::Butt, LineCap::Round, LineCap::Square][p.cap as usize],
                    line_join: [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel][p.join as usize],
                    dash: (dash > 0.0)
                        .then(|| tiny_skia::StrokeDash::new(vec![dash.max(0.1) as f32, gap.max(0.1) as f32], p.at("shift", f) as f32))
                        .flatten(),
                    ..Default::default()
                };
                px.stroke_path(&path, &paint(Shader::SolidColor(ink(p.color(&LINE, f), p.at("lineSeen", f) / 100.0 * seen))), &s, t, None);
            }
        }
    }
}
