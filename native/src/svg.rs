//! Logos and drawings from SVG files. They become shapes that can be changed and moved one by one.
use crate::model::{Clip, ClipKind, Project};
use crate::model::{Fps, MaskPoint, Sequence, Track, TrackKind};
use crate::vector::{Cap, Form, Ink, Join, Outline, Part, Vector};
use kurbo::{Affine, BezPath, PathSeg, Point, Rect, Shape as _, Vec2};
use std::sync::Arc;
use usvg::tiny_skia_path::{PathSegment, Transform};

/// A drawing: its size, its shapes, and whether something in it could not be taken over.
pub struct Drawing {
    pub w: f64,
    pub h: f64,
    pub shapes: Vector,
    pub less: bool,
}
pub fn read(data: &[u8], folder: Option<&std::path::Path>) -> Result<Drawing, String> {
    let o = usvg::Options { resources_dir: folder.map(|f| f.into()), ..Default::default() };
    // Only looked for when there is text in it.
    let fonts = usvg::FontdbResolver::new(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    });
    // Other files and addresses that a drawing names are left alone.
    let image_href = usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
    let t = usvg::Tree::from_data(data, &o, &usvg::Resolvers { image_href, font: &fonts })
        .map_err(|e| format!("It is not a drawing that can be read ({e})"))?;
    let (w, h) = (t.size().width() as f64, t.size().height() as f64);
    let mut d = Drawing { w, h, shapes: Vector::default(), less: false };
    group(t.root(), 1.0, &mut d);
    if d.shapes.parts.is_empty() {
        return Err("There are no shapes in it".into());
    }
    Ok(d)
}
fn group(g: &usvg::Group, seen: f64, d: &mut Drawing) {
    let seen = seen * g.opacity().get() as f64;
    d.less |= g.clip_path().is_some() || g.mask().is_some() || !g.filters().is_empty();
    for n in g.children() {
        match n {
            usvg::Node::Group(g) => group(g, seen, d),
            usvg::Node::Path(p) if p.is_visible() => path(p, seen, d),
            usvg::Node::Path(_) => {}
            usvg::Node::Text(t) => group(t.flattened(), seen, d),
            usvg::Node::Image(_) => d.less = true,
        }
    }
}
fn affine(t: Transform) -> Affine {
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(|v| v as f64))
}
fn path(p: &usvg::Path, seen: f64, d: &mut Drawing) {
    let m = affine(p.abs_transform());
    let mut b = BezPath::new();
    let pt = |p: usvg::tiny_skia_path::Point| Point::new(p.x as f64, p.y as f64);
    for s in p.data().segments() {
        match s {
            PathSegment::MoveTo(a) => b.move_to(pt(a)),
            PathSegment::LineTo(a) => b.line_to(pt(a)),
            PathSegment::QuadTo(a, z) => b.quad_to(pt(a), pt(z)),
            PathSegment::CubicTo(a, c, z) => b.curve_to(pt(a), pt(c), pt(z)),
            PathSegment::Close => b.close_path(),
        }
    }
    let b = m * b;
    let r = b.bounding_box();
    let o = r.center();
    let mut l = outlines(&b, o);
    if l.is_empty() {
        return;
    }
    let first = l.remove(0);
    let name = if p.id().is_empty() { format!("Shape {}", d.shapes.parts.len() + 1) } else { p.id().into() };
    let mut n = Part { points: first.p, open: first.open, more: l, fill: Ink::None, ..Part::new(Form::Path, &name) };
    let mut set = vec![("x", o.x - d.w / 2.0), ("y", o.y - d.h / 2.0)];
    if let Some(f) = p.fill() {
        let (ink, c, c2, a) = ink(f.paint(), m, r, d);
        n.fill = ink;
        n.holes = f.rule() == usvg::FillRule::EvenOdd;
        set.extend(["r", "g", "b"].into_iter().zip(c.0));
        set.extend(["r2", "g2", "b2"].into_iter().zip(c2));
        set.extend([("seen", seen * f.opacity().get() as f64 * c.1 * 100.0), ("angle", a)]);
    }
    if let Some(s) = p.stroke() {
        let (_, c, _, _) = ink(s.paint(), m, r, d);
        let k = m.determinant().abs().sqrt();
        n.line = Ink::Solid;
        n.cap = match s.linecap() {
            usvg::LineCap::Butt => Cap::Butt,
            usvg::LineCap::Round => Cap::Round,
            usvg::LineCap::Square => Cap::Square,
        };
        n.join = match s.linejoin() {
            usvg::LineJoin::Round => Join::Round,
            usvg::LineJoin::Bevel => Join::Bevel,
            _ => Join::Miter,
        };
        set.extend(["lr", "lg", "lb"].into_iter().zip(c.0));
        set.extend([("line", s.width().get() as f64 * k), ("lineSeen", seen * s.opacity().get() as f64 * c.1 * 100.0)]);
        if let Some([a, b, rest @ ..]) = s.dasharray() {
            set.extend([("dash", *a as f64 * k), ("gap", *b as f64 * k), ("shift", s.dashoffset() as f64 * k)]);
            d.less |= rest.chunks(2).any(|c| c != [*a, *b]);
        }
    }
    let set: Vec<_> = set.into_iter().map(|(k, v)| (k, (v * 1000.0).round() / 1000.0)).collect();
    d.shapes.parts.push(n.with(&set));
}
type Color = ([f64; 3], f64);
/// How something is painted: the kind, the first and the second color, and the direction of a gradient.
fn ink(p: &usvg::Paint, m: Affine, r: Rect, d: &mut Drawing) -> (Ink, Color, [f64; 3], f64) {
    let rgb = |c: usvg::Color| [c.red, c.green, c.blue].map(|v| v as f64);
    let ends = |g: &usvg::BaseGradient, d: &mut Drawing| {
        let l = g.stops();
        d.less |= l.len() > 2;
        let (a, z) = (l.first(), l.last());
        let of = |s: Option<&usvg::Stop>| s.map_or([0.0; 3], |s| rgb(s.color()));
        ((of(a), a.map_or(1.0, |s| s.opacity().get() as f64)), of(z))
    };
    match p {
        usvg::Paint::Color(c) => (Ink::Solid, (rgb(*c), 1.0), rgb(*c), 90.0),
        usvg::Paint::LinearGradient(g) => {
            let (a, z) = ends(g, d);
            let t = m * affine(g.transform());
            let v: Vec2 = t * Point::new(g.x2() as f64, g.y2() as f64) - t * Point::new(g.x1() as f64, g.y1() as f64);
            (Ink::Linear, a, z, v.atan2().to_degrees())
        }
        usvg::Paint::RadialGradient(g) => {
            let (a, z) = ends(g, d);
            let _ = r;
            (Ink::Radial, a, z, 90.0)
        }
        usvg::Paint::Pattern(_) => {
            d.less = true;
            (Ink::Solid, ([128.0; 3], 1.0), [128.0; 3], 90.0)
        }
    }
}
/// Every closed or open line of a path as points with handles, counted from `o`.
pub fn outlines(b: &BezPath, o: Point) -> Vec<Outline> {
    let mut out = vec![];
    for piece in split(b) {
        let closed = piece.elements().last() == Some(&kurbo::PathEl::ClosePath);
        let mut l: Vec<MaskPoint> = vec![];
        for s in piece.segments() {
            let line = matches!(s, PathSeg::Line(_));
            let c = s.to_cubic();
            if l.is_empty() {
                l.push(MaskPoint { x: c.p0.x - o.x, y: c.p0.y - o.y, ..Default::default() });
            }
            let mut n = MaskPoint { x: c.p3.x - o.x, y: c.p3.y - o.y, ..Default::default() };
            if !line {
                let z = l.last_mut().unwrap();
                (z.ox, z.oy) = (c.p1.x - c.p0.x, c.p1.y - c.p0.y);
                (n.ix, n.iy) = (c.p2.x - c.p3.x, c.p2.y - c.p3.y);
            }
            l.push(n);
        }
        // A closed line ends where it began.
        if closed && l.len() > 2 {
            let (a, z) = (l[0], l[l.len() - 1]);
            if (a.x - z.x).hypot(a.y - z.y) < 1e-3 {
                (l[0].ix, l[0].iy) = (z.ix, z.iy);
                l.pop();
            }
        }
        if l.len() > 1 {
            out.push(Outline { p: l, open: !closed });
        }
    }
    out
}
fn split(b: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = vec![];
    for e in b.elements() {
        if matches!(e, kurbo::PathEl::MoveTo(_)) || out.is_empty() {
            out.push(BezPath::new());
        }
        out.last_mut().unwrap().push(*e);
    }
    out
}
/// A drawing file as a project with one still composition. Small drawings get larger, so that they stay sharp in a film.
pub fn project(file: &str, name: &str) -> Result<(Project, bool), String> {
    let d = std::fs::read(file).map_err(|e| e.to_string())?;
    let mut d = read(&d, None)?;
    let k = (1920.0 / d.w.max(d.h)).max(1.0);
    let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).clamp(2, 8192);
    let mut s = Sequence::composition(name, even(d.w), even(d.h), Fps::default(), 10.0);
    // The same name every time, so that a changed file is recognized.
    s.id = "drawing".into();
    let n = s.duration();
    let c =
        Clip { name: name.into(), vector: Some(Arc::new(std::mem::take(&mut d.shapes).resized(k))), ..Clip::new(ClipKind::Vector, 0, n) };
    s.tracks.push(Arc::new(Track { clips: vec![Arc::new(c)], ..Track::new(TrackKind::Video, "1") }));
    Ok((Project::with(name, s), d.less))
}
#[cfg(test)]
mod tests {
    use super::*;
    const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">
        <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient></defs>
        <g transform="translate(20 10)" opacity="0.5"><rect id="Box" width="40" height="20" fill="url(#g)"/></g>
        <path id="Ring" fill-rule="evenodd" fill="#00ff00" d="M100 20h40v40h-40zM110 30h20v20h-20z"/>
        <circle cx="170" cy="50" r="10" fill="none" stroke="#123456" stroke-width="3" stroke-linecap="round" stroke-dasharray="4 2"/></svg>"##;
    #[test]
    fn a_logo_becomes_shapes() {
        let d = read(LOGO.as_bytes(), None).unwrap();
        let [a, b, c] = &d.shapes.parts[..] else { panic!("{}", d.shapes.parts.len()) };
        assert_eq!((d.w, d.h, d.less), (200.0, 100.0, false));
        assert_eq!((a.name.as_str(), a.fill, a.at("x", 0.0), a.at("y", 0.0)), ("Box", Ink::Linear, -60.0, -30.0));
        assert_eq!((a.at("seen", 0.0), a.at("angle", 0.0), a.at("r", 0.0), a.at("b2", 0.0)), (50.0, 0.0, 255.0, 255.0));
        assert_eq!((b.more.len(), b.holes, b.points.len(), b.open), (1, true, 4, false));
        assert_eq!(
            (c.fill, c.line, c.cap, c.at("line", 0.0), c.at("dash", 0.0), c.at("gap", 0.0)),
            (Ink::None, Ink::Solid, Cap::Round, 3.0, 4.0, 2.0)
        );
        // Twice as large, everything is twice as far from the middle.
        let (small, large) = (d.shapes.bounds(0.0).unwrap(), d.shapes.clone().resized(2.0).bounds(0.0).unwrap());
        assert!((large.x0 - small.x0 * 2.0).abs() < 0.1 && (large.y1 - small.y1 * 2.0).abs() < 0.1, "{small:?} {large:?}");
    }
}
