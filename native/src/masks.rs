//! What can be done with masks: making them, using them for something, and following a surface.
use crate::app::{App, Mood, Overlay, Workspace};
use crate::compose::content_size;
use crate::looks;
use crate::media::{Frame, Layout, Res, VideoReader};
use crate::model::*;
use crate::paint::outline_at;
use crate::work::{Lane, Task};
use std::sync::Arc;

/// What a click into the picture does while the Masks tab is open.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MaskTool {
    Edit,
    Magic,
    Box,
    Brush,
    Erase,
    Drop,
    Pen,
    Lasso,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MaskView {
    Off,
    Tint,
    Bw,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Use {
    Cut,
    Hide,
    Blur,
    Mosaic,
    Color,
    BlurOut,
    ColorOut,
    Erase,
}
pub fn kind_name(k: MaskKind) -> &'static str {
    match k {
        MaskKind::Rect => "Rectangle",
        MaskKind::Ellipse => "Ellipse",
        MaskKind::Path => "Free shape",
        MaskKind::Linear => "Gradient",
        MaskKind::Brush => "Brush",
        MaskKind::Magic => "Magic select",
        MaskKind::Color => "Color range",
        MaskKind::Luma => "Brightness range",
    }
}
pub fn mask_name(c: &Clip, m: &Mask) -> String {
    m.name.clone().unwrap_or_else(|| {
        let n = c.masks.iter().filter(|x| x.kind == m.kind).position(|x| x.id == m.id).unwrap_or(0);
        format!("{} {}", kind_name(m.kind), n + 1)
    })
}
impl Mask {
    pub fn cuts(&self) -> bool {
        self.usage.as_deref().unwrap_or("cut") == "cut"
    }
    pub fn new(kind: MaskKind) -> Mask {
        use MaskKind::*;
        let (w, h) = match kind {
            Brush => (100.0, 100.0),
            Path => (60.0, 60.0),
            Linear => (40.0, 40.0),
            _ => (40.0, 50.0),
        };
        const S: f64 = 0.27614;
        let p = |x: f64, y: f64, ox: f64, oy: f64| MaskPoint { x, y, ox, oy, ix: -ox, iy: -oy };
        let all = Range { hue: 210.0, hue_w: 30.0, sat_lo: 15.0, sat_hi: 100.0, lum_lo: 0.0, lum_hi: 100.0, soft: 12.0 };
        Mask {
            id: uid(),
            kind,
            // It marks an area and changes nothing, until somebody says what it is for.
            usage: Some("limit".into()),
            w: w.into(),
            h: h.into(),
            feather: if matches!(kind, Rect | Ellipse | Path) { 20.0 } else { 0.0 }.into(),
            points: if kind == Path {
                vec![p(-0.5, 0.0, 0.0, -S), p(0.0, -0.5, S, 0.0), p(0.5, 0.0, 0.0, S), p(0.0, 0.5, -S, 0.0)]
            } else {
                vec![]
            },
            strokes: (kind == Brush).then(Vec::new),
            range: match kind {
                Color => Some(all),
                Luma => Some(Range { hue: 0.0, hue_w: 180.0, sat_lo: 0.0, lum_lo: 60.0, ..all }),
                _ => None,
            },
            sel: (kind == Magic).then(|| Selection { quality: "fast".into(), snap: Some(50.0), ..Default::default() }),
            ..Default::default()
        }
    }
    /// A free shape from points in percent of the picture.
    pub fn from_points(p: &[MaskPoint]) -> Mask {
        let lim = |f: fn(&MaskPoint) -> f64| p.iter().map(f).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let ((x0, x1), (y0, y1)) = (lim(|p| p.x), lim(|p| p.y));
        let (w, h) = ((x1 - x0).max(0.5), (y1 - y0).max(0.5));
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        Mask {
            x: cx.into(),
            y: cy.into(),
            w: w.into(),
            h: h.into(),
            feather: 6.0.into(),
            points: p
                .iter()
                .map(|p| MaskPoint { x: (p.x - cx) / w, y: (p.y - cy) / h, ox: p.ox / w, oy: p.oy / h, ix: p.ix / w, iy: p.iy / h })
                .collect(),
            ..Mask::new(MaskKind::Path)
        }
    }
}
/// Drops points that add nothing to the outline.
pub fn simplify(p: &[[f64; 2]], e: f64) -> Vec<[f64; 2]> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let (a, b) = (p[0], p[p.len() - 1]);
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    let far = |q: &[f64; 2]| {
        if l < 1e-6 { (q[0] - a[0]).hypot(q[1] - a[1]) } else { ((b[0] - a[0]) * (a[1] - q[1]) - (a[0] - q[0]) * (b[1] - a[1])).abs() / l }
    };
    let (k, d) = p[1..p.len() - 1].iter().map(far).enumerate().fold((0, 0.0), |m, (i, d)| if d > m.1 { (i + 1, d) } else { m });
    if d <= e {
        return vec![a, b];
    }
    let mut o = simplify(&p[..=k], e);
    o.pop();
    o.extend(simplify(&p[k..], e));
    o
}
/// A freehand outline as a smooth shape with few points.
pub fn from_lasso(l: &[[f64; 2]]) -> Mask {
    let mid = l.len() / 2;
    let mut s = simplify(&l[..=mid], 0.45);
    s.pop();
    s.extend(simplify(&[&l[mid..], &l[..1]].concat(), 0.45));
    s.pop();
    let n = s.len();
    let one = |i: usize| {
        let (a, q, b) = (s[(i + n - 1) % n], s[i], s[(i + 1) % n]);
        let (la, lb) = ((q[0] - a[0]).hypot(q[1] - a[1]), (b[0] - q[0]).hypot(b[1] - q[1]));
        let d = if la + lb > 0.0 { la + lb } else { 1.0 };
        let t = [(b[0] - a[0]) / d * 0.33, (b[1] - a[1]) / d * 0.33];
        MaskPoint { x: q[0], y: q[1], ox: t[0] * lb, oy: t[1] * lb, ix: -t[0] * la, iy: -t[1] * la }
    };
    Mask::from_points(&(0..n).map(one).collect::<Vec<_>>())
}
/// A range around a picked color. With `old`, the range grows until it includes the color.
pub fn range_from(rgb: [f64; 3], old: Option<&Range>, luma: bool) -> Range {
    let (h, s, l) = crate::ui::color::hsl(rgb);
    if luma {
        let (lo, hi) = ((l - 12.0).max(0.0), (l + 12.0).min(100.0));
        return Range {
            hue: 0.0,
            hue_w: 180.0,
            sat_lo: 0.0,
            sat_hi: 100.0,
            soft: old.map_or(12.0, |o| o.soft),
            lum_lo: old.map_or(lo, |o| o.lum_lo.min(lo)).round(),
            lum_hi: old.map_or(hi, |o| o.lum_hi.max(hi)).round(),
        };
    }
    let Some(o) = old else {
        return Range {
            hue: h.round(),
            hue_w: if s < 12.0 { 180.0 } else { 22.0 },
            sat_lo: (s - 35.0).max(0.0).round(),
            sat_hi: (s + 35.0).min(100.0).round(),
            lum_lo: (l - 30.0).max(0.0).round(),
            lum_hi: (l + 30.0).min(100.0).round(),
            soft: 12.0,
        };
    };
    let e = (h - o.hue + 540.0) % 360.0 - 180.0;
    let (mut hue, mut w) = (o.hue, o.hue_w);
    if e.abs() + 8.0 > w {
        let (lo, hi) = ((-w).min(e - 8.0), w.max(e + 8.0));
        hue = (o.hue + (lo + hi) / 2.0 + 360.0) % 360.0;
        w = ((hi - lo) / 2.0).min(180.0);
    }
    Range {
        hue: hue.round(),
        hue_w: w.round(),
        sat_lo: o.sat_lo.min((s - 12.0).max(0.0)).round(),
        sat_hi: o.sat_hi.max((s + 12.0).min(100.0)).round(),
        lum_lo: o.lum_lo.min((l - 10.0).max(0.0)).round(),
        lum_hi: o.lum_hi.max((l + 10.0).min(100.0)).round(),
        soft: o.soft,
    }
}

// ---- what a mask is used for -------------------------------------------------------------
/// Everything on a clip that one mask does by itself.
pub fn uses(c: &Clip, m: &Mask) -> Vec<Use> {
    let is = |x: &Option<Id>| x.as_ref() == Some(&m.id);
    let mut l = vec![];
    if m.cuts() {
        l.push(if m.invert { Use::Hide } else { Use::Cut });
    }
    for e in c.effects.iter().filter(|e| is(&e.mask)) {
        l.extend(match (e.kind.as_str(), e.mask_invert) {
            ("blur", false) => Some(Use::Blur),
            ("blur", true) => Some(Use::BlurOut),
            ("pixel", false) => Some(Use::Mosaic),
            _ => None,
        });
    }
    for n in c.grade.iter().flat_map(|g| &g.nodes).filter(|n| is(&n.mask)) {
        l.push(if n.mask_invert { Use::ColorOut } else { Use::Color });
    }
    if c.erase.as_ref().and_then(|e| e.from.as_ref()).is_some_and(|f| f.contains(&m.id)) {
        l.push(Use::Erase);
    }
    l
}
/// The mask only marks an area from now on.
pub fn only_mark(m: &mut Mask) {
    // What was hidden is what was inside, so "inside" means the same as before.
    if m.cuts() {
        (m.usage, m.invert) = (Some("limit".into()), false);
    }
}
fn put_to_use(c: &mut Clip, mask: &Id, what: Use) {
    let Some(m) = c.masks.iter_mut().find(|m| m.id == *mask) else { return };
    if matches!(what, Use::Cut | Use::Hide) {
        (m.usage, m.invert) = (Some("cut".into()), what == Use::Hide);
        return;
    }
    only_mark(m);
    m.mode = MaskMode::Add;
    if matches!(what, Use::Color | Use::ColorOut) {
        let g = Arc::make_mut(c.grade.get_or_insert_default());
        g.enabled = true;
        // A grade that is there already stays, and the mask gets a node of its own.
        let id = g.near(None).id.clone();
        let id = if g.node(&id).is_some_and(|n| n.idle()) { id } else { g.add_after(&g.out.clone()) };
        let n = g.node_mut(&id).unwrap();
        (n.mask, n.mask_invert, n.enabled) = (Some(mask.clone()), what == Use::ColorOut, true);
        return;
    }
    let (kind, k, v) = match what {
        Use::Mosaic => ("pixel", "s", 40.0),
        Use::BlurOut => ("blur", "r", 24.0),
        _ => ("blur", "r", 60.0),
    };
    let mut e = looks::new_effect(kind);
    e.params.insert(k.into(), Value::P(v.into()));
    (e.mask, e.mask_invert) = (Some(mask.clone()), what == Use::BlurOut);
    c.effects.push(e);
}
fn unuse(c: &mut Clip, mask: &Id, what: Use) {
    let (kind, outside) = match what {
        Use::Cut | Use::Hide => return c.masks.iter_mut().filter(|m| m.id == *mask).for_each(only_mark),
        Use::Mosaic => ("pixel", false),
        Use::Blur | Use::BlurOut => ("blur", what == Use::BlurOut),
        _ => return,
    };
    c.effects.retain(|e| !(e.kind == kind && e.mask_invert == outside && e.mask.as_ref() == Some(mask)));
}

impl App {
    pub fn add_mask(&mut self, clip: &Id, m: Mask) -> Id {
        use MaskKind::*;
        let (id, kind) = (m.id.clone(), m.kind);
        // A layer has no picture of its own, so a mask can only mean where it works.
        let layer = self.seq().clip(clip).is_some_and(|c| c.kind == ClipKind::Adjustment);
        let m = Mask { usage: Some(if layer { "cut" } else { "limit" }.into()), ..m };
        self.patch("Add mask", std::slice::from_ref(clip), false, |c| c.masks.push(m.clone()));
        self.ui.overlay = Overlay::Mask;
        self.ui.sel_mask = Some(id.clone());
        self.ui.mask_tool = Self::tool_for(kind);
        if !layer || matches!(kind, Magic | Color | Luma | Brush) {
            self.ui.mask_view = MaskView::Tint;
        }
        id
    }
    pub fn tool_for(k: MaskKind) -> MaskTool {
        match k {
            MaskKind::Brush => MaskTool::Brush,
            MaskKind::Magic => MaskTool::Magic,
            MaskKind::Color | MaskKind::Luma => MaskTool::Drop,
            _ => MaskTool::Edit,
        }
    }
    /// Deletes a mask, and everything that was limited to it goes back to the whole picture.
    pub fn remove_mask(&mut self, clip: &Id, mask: &Id) {
        let is = |m: &Option<Id>| m.as_ref() == Some(mask);
        self.patch("Delete mask", std::slice::from_ref(clip), false, |c| {
            c.masks.retain(|m| m.id != *mask);
            c.effects.iter_mut().filter(|e| is(&e.mask)).for_each(|e| e.mask = None);
            if let Some(g) = &mut c.grade {
                let g = Arc::make_mut(g);
                for n in &mut g.nodes {
                    if is(&n.mask) {
                        n.mask = None;
                    }
                    n.secondaries.iter_mut().filter(|s| is(&s.mask)).for_each(|s| (s.mask, s.use_mask) = (None, false));
                }
            }
            if let Some(f) = c.erase.as_mut().and_then(|e| e.from.as_mut()) {
                f.retain(|x| x != mask);
            }
        });
        self.ui.sel_mask = None;
        self.ui.mask_tool = MaskTool::Edit;
    }
    pub fn patch_mask(&mut self, label: &str, clip: &Id, mask: &Id, merge: bool, f: impl Fn(&mut Mask)) {
        self.patch(label, std::slice::from_ref(clip), merge, |c| c.masks.iter_mut().filter(|m| m.id == *mask).for_each(&f));
    }
    pub fn animate_shape(&mut self, clip: &Id, mask: &Id, on: bool) {
        let f = self.playhead();
        self.patch(if on { "Animate shape" } else { "Stop animating shape" }, std::slice::from_ref(clip), false, |c| {
            let at = (f - c.start) as f64;
            for m in c.masks.iter_mut().filter(|m| m.id == *mask) {
                if on {
                    m.shapes = Some(vec![ShapeKey { t: at.max(0.0), p: m.points.clone() }]);
                } else {
                    m.points = outline_at(m, at);
                    m.shapes = None;
                }
            }
        });
    }
    /// One step from a mask to a result, or back when the mask is used like that already.
    pub fn use_mask(&mut self, clip: &Id, mask: &Id, what: Use) {
        let color = matches!(what, Use::Color | Use::ColorOut);
        let c = self.seq().clip(clip).cloned();
        let on = c.as_ref().is_some_and(|c| c.masks.iter().any(|m| m.id == *mask && uses(c, m).contains(&what)));
        // Color that was changed already only opens again.
        if !(on && color) {
            let one = std::slice::from_ref(clip);
            self.patch(if on { "Stop using mask" } else { "Use mask" }, one, false, |c| {
                if on { unuse(c, mask, what) } else { put_to_use(c, mask, what) }
            });
        }
        if color {
            self.workspace(Workspace::Color);
        } else {
            self.ui.mask_view = if on { MaskView::Tint } else { MaskView::Off };
        }
    }
    /// The Masks tab was left, so clicks in the picture mean what they always mean.
    pub fn leave_masks(&mut self) {
        if self.ui.overlay == Overlay::Mask {
            self.ui.overlay = Overlay::Transform;
        }
        self.ui.mask_tool = MaskTool::Edit;
        self.ui.mask_view = MaskView::Off;
    }
    /// Reads the color under a click, without the effects and masks of the clip, and makes a range from it.
    pub fn pick_range(&mut self, clip: Id, mask: Id, u: f64, v: f64, add: bool) {
        let (progs, p, f) = (self.progs.clone(), self.doc.p.clone(), self.playhead());
        let id = clip.clone();
        self.work.aside(
            move || -> Res<[f64; 3]> {
                let mut s = (**p.seq()).clone();
                for t in &mut s.tracks {
                    let t = Arc::make_mut(t);
                    t.transitions.clear();
                    t.clips.retain(|c| c.id == id);
                    for c in &mut t.clips {
                        let c = Arc::make_mut(c);
                        (c.masks, c.effects) = (vec![], vec![]);
                        (c.grade, c.matte, c.blend) = (None, None, Blend::Normal);
                    }
                }
                let (w, h) = (640u32, (640 * s.height / s.width.max(1)).max(8));
                let px = crate::frames::pixels(progs, &p, &s, f, w, h)?;
                let at = |v: f64, n: u32| ((v * n as f64).round() as i64).clamp(2, n as i64 - 3);
                let (x, y) = (at(u, w), at(v, h));
                let mut sum = [0.0; 3];
                for i in 0..25 {
                    let o = (((y + i / 5 - 2) * w as i64 + x + i % 5 - 2) * 4) as usize;
                    (0..3).for_each(|c| sum[c] += px[o + c] as f64);
                }
                Ok(sum.map(|v| v / 25.0 / 255.0))
            },
            move |a, r| match r {
                Ok(rgb) => a.patch_mask("Pick range", &clip, &mask, false, |m| {
                    m.range = Some(range_from(rgb, m.range.as_ref().filter(|_| add), m.kind == MaskKind::Luma));
                }),
                Err(e) => a.error(format!("The color could not be read: {e}")),
            },
        );
    }

    // ---- following a surface ---------------------------------------------------------
    pub fn track_mask(&mut self, clip: &Id, mask: &Id, dir: i64, size: bool) {
        let Some(c) = self.seq().clip(clip).cloned() else { return };
        let Some(k) = c.masks.iter().find(|m| m.id == *mask).cloned() else { return };
        let Some(m) = self.doc.p.media_of(&c).filter(|m| m.kind == MediaKind::Video && !m.path.is_empty()).cloned() else {
            return self.error("Tracking needs a video clip");
        };
        let from = (self.playhead() - c.start).clamp(0, c.dur - 1);
        let (fps, hw) = (self.fps(), !self.prefs.no_hw);
        let path = self.proxies.get(&m.id).cloned().unwrap_or_else(|| m.path.clone());
        let len = self.doc.p.length(&m);
        let (clip, mask) = (clip.clone(), mask.clone());
        let t = Task::new("track", "Tracking motion", Some(m.id.clone()));
        self.work.task(
            t,
            Lane::Fast,
            move |t| {
                let mut r = VideoReader::open(&path, hw)?;
                follow(&c, &k, m.width / m.height.max(1.0), from, dir, size, t, &mut |f| {
                    let at = c.source_time(f as f64, fps).clamp(0.0, (len - 0.01).max(0.0));
                    let g = r.got(at, false)?;
                    Ok((g.a, g.rotation))
                })
            },
            move |a, (keys, lost)| {
                if keys.len() < 2 {
                    return a.error("The area could not be followed. Try a spot with more contrast.");
                }
                let n = keys.len();
                a.patch_mask("Track motion", &clip, &mask, false, |m| {
                    let (lo, hi) = (keys[0].t, keys[n - 1].t);
                    let put = |p: &mut Param, f: &dyn Fn(&Step) -> f64| {
                        let mut l: Vec<Key> = p.keys().iter().filter(|k| k.t < lo || k.t > hi).copied().collect();
                        l.extend(keys.iter().map(|k| Key { t: k.t, v: f(k), e: Ease::Linear, s: None }));
                        l.sort_by(|a, b| a.t.total_cmp(&b.t));
                        *p = Param::Keys(Arc::new(l));
                    };
                    put(&mut m.x, &|k| k.x);
                    put(&mut m.y, &|k| k.y);
                    if size {
                        put(&mut m.w, &|k| k.w);
                        put(&mut m.h, &|k| k.h);
                    }
                });
                if lost {
                    a.say(format!("Followed for {n} frames, then lost it. Reposition the mask and track again from there."));
                } else {
                    a.toast = Some((format!("Tracked {n} frames"), Mood::Good, std::time::Instant::now()));
                }
            },
        );
    }
    /// Makes another clip, such as a title, move with a tracked mask.
    pub fn attach_to(&mut self, clip: &Id, mask: &Id, target: &Id) {
        let s = self.seq().clone();
        let (Some(a), Some(b)) = (s.clip(clip), s.clip(target)) else { return };
        let Some(m) = a.masks.iter().find(|m| m.id == *mask && m.x.animated()) else { return };
        let (cw, ch) = content_size(a, self.doc.p.media_of(a).map(|m| &**m), &self.doc.p, s.width as f64, s.height as f64);
        let at = |f: i64| {
            let l = (f - a.start) as f64;
            let z = a.tf.scale.at(l) / 100.0;
            let (sn, cs) = a.tf.rotation.at(l).to_radians().sin_cos();
            let (x, y) = ((m.x.at(l) / 100.0 - 0.5) * cw * z, (m.y.at(l) / 100.0 - 0.5) * ch * z);
            let [px, py] = a.tf.pos(l);
            [x * cs - y * sn + px, x * sn + y * cs + py]
        };
        let f0 = a.start.max(b.start);
        let o = at(f0);
        let l0 = (f0 - b.start) as f64;
        let from = b.tf.pos(l0);
        let keys = |i: usize| -> Vec<Key> {
            (f0..a.end().min(b.end()))
                .map(|f| Key { t: (f - b.start) as f64, v: from[i] + at(f)[i] - o[i], e: Ease::Linear, s: None })
                .collect()
        };
        let (kx, ky) = (Arc::new(keys(0)), Arc::new(keys(1)));
        if kx.is_empty() {
            return self.say("The two clips are never visible at the same time");
        }
        self.patch("Follow tracked motion", std::slice::from_ref(target), false, |c| {
            (c.tf.x, c.tf.y) = (Param::Keys(kx.clone()), Param::Keys(ky.clone()));
        });
        self.done("That clip now follows the tracked motion");
    }
}
/// Where the area was at one frame, in percent of the picture.
struct Step {
    t: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
/// Brightness of a picture in a smaller size, turned the right way up.
pub fn gray(f: &Frame, rotation: u32, w: usize, h: usize) -> Res<Vec<f32>> {
    let l = Layout::of(f.get().format as _).ok_or("This kind of picture is not supported")?;
    let (fw, fh) = (f.width() as usize, f.height() as usize);
    let (d, stride) = f.plane(0, fh as u32).ok_or("The picture is empty")?;
    let (step, size) = (stride as usize, if l.rgba { 4 } else { 1 });
    let one = |i: usize| if l.wide { d[i * 2 + 1] as f32 + d[i * 2] as f32 / 256.0 } else { d[i] as f32 };
    let k = if l.wide && !l.rgba { l.scale as f32 } else { 1.0 };
    let get = |x: usize, y: usize| {
        let i = y * step / (1 + l.wide as usize) + x * size;
        if l.rgba { 0.299 * one(i) + 0.587 * one(i + 1) + 0.114 * one(i + 2) } else { one(i) * k }
    };
    let mut o = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let (u, v) = match rotation {
                90 => (v, 1.0 - u),
                180 => (1.0 - u, 1.0 - v),
                270 => (1.0 - v, u),
                _ => (u, v),
            };
            o.push(get(((u * fw as f32) as usize).min(fw - 1), ((v * fh as f32) as usize).min(fh - 1)));
        }
    }
    Ok(o)
}
const N: usize = 23;
/// A small copy of an area, without its brightness and contrast.
fn cut(p: &[f32], w: usize, h: usize, x: f32, y: f32, rx: f32, ry: f32) -> Vec<f32> {
    let at = |x: f32, y: f32| {
        let (x, y) = (x.clamp(0.0, w as f32 - 1.001), y.clamp(0.0, h as f32 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (a, b, k) = (x - i as f32, y - j as f32, j * w + i);
        (p[k] * (1.0 - a) + p[k + 1] * a) * (1.0 - b) + (p[k + w] * (1.0 - a) + p[k + w + 1] * a) * b
    };
    let q = |i: usize| i as f32 / (N - 1) as f32 * 2.0 - 1.0;
    let mut v: Vec<f32> = (0..N * N).map(|i| at(x + q(i % N) * rx, y + q(i / N) * ry)).collect();
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    v.iter_mut().for_each(|x| *x -= mean);
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}
/// Follows the area under a mask. Gives back the places, and whether it was lost before the end.
#[allow(clippy::too_many_arguments)]
fn follow(
    c: &Clip,
    k: &Mask,
    shape: f64,
    from: i64,
    dir: i64,
    size: bool,
    task: &Task,
    read: &mut dyn FnMut(i64) -> Res<(Arc<Frame>, u32)>,
) -> Res<(Vec<Step>, bool)> {
    let w = 480usize;
    let h = ((w as f64 / shape / 2.0).round() as usize * 2).max(16);
    let f0 = from as f64;
    let (w0, h0) = (k.w.at(f0), k.h.at(f0));
    let (mut x, mut y) = ((k.x.at(f0) / 100.0) as f32 * w as f32, (k.y.at(f0) / 100.0) as f32 * h as f32);
    let (rx, ry) = (((w0 / 200.0) as f32 * w as f32).max(8.0), ((h0 / 200.0) as f32 * h as f32).max(8.0));
    let (mut z, mut vx, mut vy) = (1f32, 0f32, 0f32);
    let mut first: Option<(Vec<f32>, Vec<f32>)> = None;
    let mut keys = vec![];
    let total = (if dir > 0 { c.dur - from } else { from + 1 }).max(1);
    let mut lost = false;
    for n in 0..total {
        // What was followed so far is kept when it is stopped.
        if task.stopped() {
            break;
        }
        let f = from + n * dir;
        let (pic, rot) = match read(f) {
            Ok(p) => p,
            Err(e) if keys.is_empty() => return Err(e),
            Err(_) => break,
        };
        let p = gray(&pic, rot, w, h)?;
        let Some((t0, t1)) = &mut first else {
            let t = cut(&p, w, h, x, y, rx, ry);
            first = Some((t.clone(), t));
            keys.push(Step { t: f as f64, x: k.x.at(f0), y: k.y.at(f0), w: w0, h: h0 });
            continue;
        };
        let like = |x: f32, y: f32, z: f32| {
            let c = cut(&p, w, h, x, y, rx * z, ry * z);
            c.iter().zip(t1.iter().zip(t0.iter())).map(|(c, (a, b))| c * (a * 0.6 + b * 0.4)).sum::<f32>()
        };
        let mut best = (-2f32, x, y, z);
        let mut look = |x: f32, y: f32, z: f32| {
            let v = like(x, y, z);
            if v > best.0 {
                best = (v, x, y, z);
            }
            best
        };
        let (px, py) = (x + vx, y + vy);
        let r = (vx.hypot(vy) * 2.0 + 14.0).clamp(18.0, 60.0) as i32;
        let mut b = (0.0, x, y, z);
        for j in (-r..=r).step_by(4) {
            for i in (-r..=r).step_by(4) {
                b = look(px + i as f32, py + j as f32, z);
            }
        }
        for s in [2.0, 1.0, 0.5, 0.25] {
            let (x, y) = (b.1, b.2);
            for i in 0..9 {
                b = look(x + (i % 3 - 1) as f32 * s, y + (i / 3 - 1) as f32 * s, b.3);
            }
        }
        if size {
            for d in [0.97, 0.985, 1.015, 1.03] {
                b = look(b.1, b.2, z * d);
            }
        }
        if b.0 < 0.55 {
            lost = true;
            break;
        }
        (vx, vy) = ((b.1 - x) * 0.7 + vx * 0.3, (b.2 - y) * 0.7 + vy * 0.3);
        (x, y, z) = (b.1, b.2, b.3);
        // The surface may turn or change its light slowly, so the copy to look for is renewed.
        if b.0 > 0.7 && b.0 < 0.93 {
            *t1 = cut(&p, w, h, x, y, rx * z, ry * z);
        }
        let pc = |v: f32, n: usize| v as f64 / n as f64 * 100.0;
        keys.push(Step { t: f as f64, x: pc(x, w), y: pc(y, h), w: w0 * z as f64, h: h0 * z as f64 });
        task.set(n as f64 / total as f64);
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok((keys, lost))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_lasso_becomes_a_shape_with_few_points() {
        let l: Vec<[f64; 2]> =
            (0..200).map(|i| (i as f64 / 200.0 * 6.283).sin_cos()).map(|(s, c)| [50.0 + 20.0 * c, 50.0 + 30.0 * s]).collect();
        let m = from_lasso(&l);
        assert!(m.points.len() > 5 && m.points.len() < 40, "{}", m.points.len());
        assert!((m.w.at(0.0) - 40.0).abs() < 1.0 && (m.h.at(0.0) - 60.0).abs() < 1.0);
    }
    #[test]
    fn a_range_grows_with_more_colors() {
        let a = range_from([0.2, 0.4, 0.9], None, false);
        let b = range_from([0.2, 0.9, 0.4], Some(&a), false);
        assert!(b.hue_w > a.hue_w && (a.hue - 223.0).abs() < 2.0, "{a:?} {b:?}");
    }
    #[test]
    fn a_mask_does_nothing_until_it_is_put_to_use() {
        let mut c = Clip { masks: vec![Mask::new(MaskKind::Ellipse), Mask::new(MaskKind::Rect)], ..Default::default() };
        let (id, other) = (c.masks[0].id.clone(), c.masks[1].clone());
        let clean = c.clone();
        assert!(uses(&c, &c.masks[0]).is_empty());
        for what in [Use::Cut, Use::Hide, Use::Blur, Use::Mosaic, Use::BlurOut] {
            put_to_use(&mut c, &id, what);
            assert_eq!(uses(&c, &c.masks[0]), [what]);
            assert!(c.masks[1] == other && uses(&c, &other).is_empty());
            unuse(&mut c, &id, what);
            assert!(c == clean, "{what:?} leaves something behind");
        }
        // After hiding, "blur it" still means what is inside the shape.
        put_to_use(&mut c, &id, Use::Hide);
        put_to_use(&mut c, &id, Use::Blur);
        assert!(!c.masks[0].invert && uses(&c, &c.masks[0]) == [Use::Blur]);
        put_to_use(&mut c, &id, Use::ColorOut);
        assert_eq!(uses(&c, &c.masks[0]), [Use::Blur, Use::ColorOut]);
    }
}
