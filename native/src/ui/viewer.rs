//! The monitors, with the handles in the picture.
use super::pre::*;
use super::shell::{plain, small};
use crate::compose::{M3, content_size, inv3};
use crate::paint::{mask_path, mask_transform, outline_at, title_box};
use crate::work::Ask as _;
use eframe::egui_wgpu::RenderState;

/// Takes a point through a matrix.
pub fn ap(m: &M3, x: f64, y: f64) -> [f64; 2] {
    let z = m[6] * x + m[7] * y + m[8];
    [(m[0] * x + m[1] * y + m[2]) / z, (m[3] * x + m[4] * y + m[5]) / z]
}
/// The part of a clip that shows something, from 0 to 1. For titles and shapes that is less than the whole frame.
fn bounds(c: &Clip, s: &Sequence, f: f64) -> [f64; 4] {
    let (w, h) = (s.width as f64, s.height as f64);
    if c.kind == ClipKind::Vector {
        let b = c.vector.as_ref().and_then(|v| v.bounds(f)).unwrap_or(kurbo::Rect::new(-20.0, -20.0, 20.0, 20.0));
        return [0.5 + b.x0 / w, 0.5 + b.y0 / h, 0.5 + b.x1 / w, 0.5 + b.y1 / h];
    }
    if c.kind == ClipKind::Null {
        let n = w.min(h) * 0.05;
        return [0.5 - n / w, 0.5 - n / h, 0.5 + n / w, 0.5 + n / h];
    }
    if let Some(t) = c.text.as_ref().filter(|_| c.kind == ClipKind::Text) {
        let [x, y, bw, bh] = title_box(t, w, h);
        let p = 10.0;
        return [(x - p) / w, (y - p) / h, (x + bw + p) / w, (y + bh + p) / h];
    }
    if let Some(q) = c.shape.as_ref().filter(|_| c.kind == ClipKind::Shape) {
        let (x, y) = (q.w / w / 2.0, q.h / h / 2.0);
        return [0.5 - x, 0.5 - y, 0.5 + x, 0.5 + y];
    }
    let t = &c.tf;
    [t.crop_l.at(f) / 100.0, t.crop_t.at(f) / 100.0, 1.0 - t.crop_r.at(f) / 100.0, 1.0 - t.crop_b.at(f) / 100.0]
}
/// Where a clip is in the picture right now.
pub struct Place2 {
    pub c: Arc<Clip>,
    pub m: M3,
    pub f: f64,
    pub b: [f64; 4],
    /// What the layers do that this one follows.
    pub g: Option<M3>,
}
impl Place2 {
    pub fn of(a: &App, c: &Arc<Clip>) -> Self {
        let s = a.seq();
        let (w, h) = (s.width as f64, s.height as f64);
        let f = (a.playhead() - c.start) as f64;
        let (cw, ch) = content_size(c, a.doc.p.media_of(c).map(|m| &**m), &a.doc.p, w, h);
        Place2 {
            c: c.clone(),
            m: crate::graphic::stand(s, c, f, cw, ch),
            f,
            b: bounds(c, s, f),
            g: c.parent.as_ref().map(|_| crate::graphic::ground(s, c, f)),
        }
    }
    fn corners(&self) -> [[f64; 2]; 4] {
        let b = self.b;
        [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])].map(|(x, y)| ap(&self.m, x, y))
    }
    /// From the place of its own position to the picture.
    fn lift(&self, q: [f64; 2]) -> [f64; 2] {
        self.g.as_ref().map_or(q, |g| ap(g, q[0], q[1]))
    }
    /// The same backwards.
    fn sink(&self, q: [f64; 2]) -> [f64; 2] {
        self.g.as_ref().map_or(q, |g| ap(&inv3(*g), q[0], q[1]))
    }
    /// How far its position has to move, so that the middle of what it shows comes to this place.
    pub fn way_to(&self, q: [f64; 2]) -> [f64; 2] {
        let p = self.corners();
        let mid = [0, 1].map(|i| p.iter().map(|c| c[i]).sum::<f64>() / 4.0);
        let (a, b) = (self.sink(mid), self.sink(q));
        [b[0] - a[0], b[1] - a[1]]
    }
    /// Would a click here mean this clip? Shape layers are only where they show something.
    pub fn touch(&self, a: &App, q: [f64; 2], near: f64) -> bool {
        match self.c.kind {
            ClipKind::Vector => super::draw::part_at(a, self, q, near).is_some(),
            _ => self.has(q[0], q[1]),
        }
    }
    pub fn has(&self, x: f64, y: f64) -> bool {
        let p = self.corners();
        let mut inside = false;
        for i in 0..4 {
            let (a, b) = (p[i], p[(i + 3) % 4]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    }
    /// A distance in the picture as a distance in the clip, in percent.
    pub fn inner(&self, dx: f64, dy: f64) -> (f64, f64) {
        let i = inv3([self.m[0], self.m[1], 0.0, self.m[3], self.m[4], 0.0, 0.0, 0.0, 1.0]);
        ((i[0] * dx + i[1] * dy) * 100.0, (i[3] * dx + i[4] * dy) * 100.0)
    }
}
/// The outline of a mask at this frame, ready to be changed. An animated one gets a new version here.
pub fn edit_shape(m: &mut Mask, f: f64) -> &mut Vec<MaskPoint> {
    let at = f.round();
    let now = outline_at(m, at);
    match &mut m.shapes {
        Some(l) if !l.is_empty() => {
            let i = l.iter().position(|k| k.t == at).unwrap_or_else(|| {
                let i = l.partition_point(|k| k.t < at);
                l.insert(i, ShapeKey { t: at, p: now });
                i
            });
            &mut l[i].p
        }
        _ => &mut m.points,
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    Move,
    /// A corner or side: its place in the clip, and which size it changes.
    Scale(f64, f64, u8),
    Rotate,
    Crop(usize),
    MaskMove,
    MaskSize(f64, f64),
    Point(usize),
    /// The handle before or after a point.
    Bend(usize, bool),
    /// A point of the path, by its frame.
    Stop(f64),
    /// The handle before or after it.
    Way(f64, bool),
    /// A handle of an effect.
    Fx(usize),
}
#[derive(Clone)]
struct Hold {
    grip: Grip,
    from: Pos2,
    place: Arc<Place2>,
}
fn handles(a: &mut App, ui: &mut Ui, r: Rect, k: f64) {
    let s = a.seq().clone();
    let p = ui.painter().with_clip_rect(r.expand(30.0).intersect(ui.clip_rect()));
    let edge = Stroke::new(1.0, Color32::from_white_alpha(80));
    if a.ui.safe {
        for m in [0.05, 0.1] {
            p.rect_stroke(r.shrink2(r.size() * m), 0.0, edge, StrokeKind::Middle);
        }
        let c = r.center();
        p.line_segment([c - vec2(10.0, 0.0), c + vec2(10.0, 0.0)], edge);
        p.line_segment([c - vec2(0.0, 10.0), c + vec2(0.0, 10.0)], edge);
        if s.height > s.width {
            // Where phone apps put their buttons and text.
            let q = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(r.min + r.size() * vec2(x, y), r.size() * vec2(w, h));
            for b in [q(0.84, 0.42, 0.16, 0.42), q(0.0, 0.82, 1.0, 0.18)] {
                p.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(214, 72, 60, 40));
            }
        }
    }
    let id = ui.scope_id().with("overlay");
    let resp = ui.interact(r.expand(26.0).intersect(ui.clip_rect()), id, Sense::click_and_drag());
    let mouse = mouse_at(ui);
    let on = |q: [f64; 2]| r.min + vec2((q[0] * k) as f32, (q[1] * k) as f32);
    let back = |q: Pos2| [((q.x - r.left()) as f64) / k, ((q.y - r.top()) as f64) / k];
    if let Some(f) = a.ui.picking.clone() {
        ui.ctx().set_cursor_icon(if resp.hovered() { CursorIcon::Crosshair } else { CursorIcon::Default });
        if resp.clicked()
            && let (Some(q), Some(x)) = (mouse.filter(|q| r.contains(*q)), a.program.sample())
        {
            // The mean of nine pixels, because single ones are noisy.
            let (u, v) = ((q.x - r.left()) / r.width(), (q.y - r.top()) / r.height());
            let at = |v: f32, n: u32| ((v * n as f32) as i64 - 1).clamp(0, n as i64 - 3) as u32;
            let (x0, y0) = (at(u, x.w), at(v, x.h));
            let mut sum = [0u32; 3];
            for i in 0..9 {
                let o = (((y0 + i / 3) * x.w + x0 + i % 3) * 4) as usize;
                (0..3).for_each(|c| sum[c] += x.rgba[o + c] as u32);
            }
            a.ui.picking = None;
            f(a, back(q), sum.map(|v| (v / 9) as u8));
        }
        return;
    }
    if super::draw::tools(a, ui, r, k, &resp) || super::draw::part(a, ui, r, k, &resp) {
        ui.data_mut(|d| d.remove::<Hold>(id));
        return;
    }
    let f = a.playhead();
    let layers = a.ui.overlay == Overlay::Mask;
    let (fx_id, in_fx) = (a.ui.sel_fx.clone(), a.ui.tab == Tab::Effects && a.ui.overlay == Overlay::Transform);
    let usable = |c: &Arc<Clip>| {
        let locked = s.find(&c.id).is_none_or(|(t, _)| s.tracks[t].locked);
        f >= c.start
            && f < c.end()
            && !locked
            && (c.kind != ClipKind::Adjustment || layers || in_fx && c.effects.iter().any(|e| Some(&e.id) == fx_id.as_ref()))
    };
    let clip = a.first(Some(TrackKind::Video)).filter(usable);
    let mut hold: Option<Hold> = ui.data(|d| d.get_temp(id));
    let mut guide = [false; 2];
    if let Some(h) = &hold {
        if ui.input(|i| i.key_pressed(Press::Escape)) {
            a.doc.cancel();
            hold = None;
        } else if !ui.input(|i| i.pointer.primary_down()) {
            a.doc.commit();
            hold = None;
        } else if let Some(q) = mouse {
            pull(a, h, q, k, r, ui.input(|i| i.modifiers), &mut guide);
        }
    }
    let path = clip.as_ref().filter(|_| a.ui.overlay == Overlay::Path).cloned();
    if let Some(c) = path {
        ui.data_mut(|d| d.remove::<Hold>(id));
        return draw_path(a, ui, r, k, &resp, &c);
    }
    // Everything below shows the state after the change.
    let place = clip.and_then(|c| a.seq().clip(&c.id).cloned()).map(|c| Place2::of(a, &c));
    if let Some(l) = place.as_ref().filter(|_| a.ui.overlay == Overlay::Mask && hold.is_none())
        && super::masks::tools(a, ui, r, k, &resp, l)
    {
        ui.data_mut(|d| d.remove::<Hold>(id));
        return;
    }
    if let Some(y) = &a.ui.typing {
        let l = place.as_ref().filter(|l| l.c.id == y.clip && a.ui.overlay == Overlay::Transform && !a.program.playing);
        match l {
            Some(l) => {
                if super::typing::show(a, ui, r, k, &resp, l) {
                    return;
                }
            }
            None => a.ui.typing = None,
        }
    }
    let mut grips: Vec<(Grip, Pos2, f32, bool)> = vec![];
    let gold = Stroke::new(1.5, MARK);
    let fx = place
        .as_ref()
        .filter(|_| !a.program.playing)
        .and_then(|l| super::effects::shown(a, &l.c).map(|(e, d)| super::effects::handles(a, l, e, d)));
    if let Some(h) = &fx {
        super::effects::paint(&p, h, &on);
        grips.extend(h.iter().rev().map(|h| (Grip::Fx(h.n), on(h.at), 6.0, true)));
    }
    if let Some(l) = place.as_ref().filter(|_| !a.program.playing && fx.is_none()) {
        let q = l.corners().map(on);
        let track = if a.ui.overlay == Overlay::Transform { trail(a, &p, l, &on) } else { vec![] };
        let mid = |i: usize, j: usize| q[i] + (q[j] - q[i]) / 2.0;
        let outline = |c: Stroke| p.add(Shape::closed_line(q.to_vec(), c));
        match a.ui.overlay {
            Overlay::Transform => {
                outline(gold);
                let (top, c) = (mid(0, 1), on(ap(&l.m, (l.b[0] + l.b[2]) / 2.0, (l.b[1] + l.b[3]) / 2.0)));
                let up = (top - c).normalized();
                let turn = top + if up == Vec2::ZERO { vec2(0.0, -24.0) } else { up * 24.0 };
                p.line_segment([top, turn], gold);
                grips.push((Grip::Rotate, turn, 5.5, true));
                let b = l.b;
                let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
                if l.c.kind == ClipKind::Media || s.graphic {
                    for (i, j, x, y, n) in [(1, 2, b[2], cy, 1), (3, 0, b[0], cy, 1), (0, 1, cx, b[1], 2), (2, 3, cx, b[3], 2)] {
                        grips.push((Grip::Scale(x, y, n), mid(i, j), 3.5, false));
                    }
                }
                for (i, x, y) in [(0, b[0], b[1]), (1, b[2], b[1]), (2, b[2], b[3]), (3, b[0], b[3])] {
                    grips.push((Grip::Scale(x, y, 0), q[i], 5.0, false));
                }
                grips.extend(track);
            }
            Overlay::Crop => {
                outline(Stroke::new(1.0, MARK));
                for (n, (i, j)) in [(3, 0), (0, 1), (1, 2), (2, 3)].into_iter().enumerate() {
                    let (m, d) = (mid(i, j), (q[j] - q[i]).normalized() * 14.0);
                    p.line_segment([m - d, m + d], Stroke::new(5.0, MARK));
                    grips.push((Grip::Crop(n), m, 9.0, true));
                }
            }
            Overlay::Mask => {
                if let Some(m) =
                    l.c.masks
                        .iter()
                        .find(|m| Some(&m.id) == a.ui.sel_mask.as_ref())
                        .filter(|m| matches!(m.kind, MaskKind::Rect | MaskKind::Ellipse | MaskKind::Path))
                {
                    if let Some(o) = mask_path(m, l.f, 1000.0, 1000.0) {
                        let line = flat(&o).into_iter().map(|(x, y)| on(ap(&l.m, x as f64 / 1000.0, y as f64 / 1000.0))).collect();
                        p.add(Shape::closed_line(line, gold));
                    }
                    let t = mask_transform(m, l.f, 1.0, 1.0);
                    let at = |x: f64, y: f64| {
                        let (x, y) = (x as f32, y as f32);
                        on(ap(&l.m, (t.sx * x + t.kx * y + t.tx) as f64, (t.ky * x + t.sy * y + t.ty) as f64))
                    };
                    if m.kind == MaskKind::Path {
                        for (i, q) in outline_at(m, l.f).iter().enumerate() {
                            let c = at(q.x, q.y);
                            if q.ix != 0.0 || q.iy != 0.0 || q.ox != 0.0 || q.oy != 0.0 {
                                for (h, after) in [(at(q.x + q.ix, q.y + q.iy), false), (at(q.x + q.ox, q.y + q.oy), true)] {
                                    p.line_segment([c, h], Stroke::new(1.0, MARK));
                                    grips.push((Grip::Bend(i, after), h, 4.0, true));
                                }
                            }
                            grips.push((Grip::Point(i), c, 4.5, false));
                        }
                    } else {
                        for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                            grips.push((Grip::MaskSize(x, y), at(x, y), 5.0, false));
                        }
                    }
                    let c = at(0.0, 0.0);
                    p.circle_stroke(c, 4.0, gold);
                }
            }
            Overlay::None | Overlay::Path => {}
        }
        let l_id = Some(l.c.id.clone());
        for (g, c, n, round) in &grips {
            if matches!(g, Grip::Crop(_)) {
                continue;
            }
            if let Grip::Stop(t) = g {
                let on = is_chosen(a, l_id.as_ref(), *t);
                super::timeline::sign(&p, *c, 5.5, Some(crate::anim::Way::Linear), if on { Color32::WHITE } else { MARK }, on);
                continue;
            }
            if *round {
                p.circle(*c, *n, Color32::WHITE, Stroke::new(1.0, DARK));
            } else {
                p.rect(Rect::from_center_size(*c, Vec2::splat(n * 2.0)), 0.0, Color32::WHITE, Stroke::new(1.0, DARK), StrokeKind::Middle);
            }
        }
    }
    for (i, g) in guide.into_iter().enumerate().filter(|g| g.1) {
        let _ = g;
        let l = Stroke::new(1.0, Color32::from_rgb(0x5a, 0xd0, 0xe0));
        if i == 0 {
            p.vline(r.center().x, r.y_range(), l)
        } else {
            p.hline(r.x_range(), r.center().y, l)
        };
    }
    // What the mouse would take hold of. Later handles lie on top.
    let under = mouse.filter(|_| resp.hovered() || resp.is_pointer_button_down_on()).and_then(|q| {
        let hit = grips.iter().rev().find(|g| (g.1 - q).length() < g.2.max(5.0) + 4.0).map(|g| g.0);
        let l = place.as_ref()?;
        let b = back(q);
        hit.or_else(|| match a.ui.overlay {
            Overlay::Transform if fx.is_none() && l.has(b[0], b[1]) && !covered(a, l, b, 5.0 / k) => Some(Grip::Move),
            Overlay::Mask if !grips.is_empty() => {
                let m = l.c.masks.iter().find(|m| Some(&m.id) == a.ui.sel_mask.as_ref())?;
                let o = flat(&mask_path(m, l.f, 1000.0, 1000.0)?);
                let i = ap(&inv3(l.m), b[0], b[1]);
                inside(&o, i[0] as f32 * 1000.0, i[1] as f32 * 1000.0).then_some(Grip::MaskMove)
            }
            _ => None,
        })
    });
    if hold.is_none() && resp.hovered() && !a.program.playing {
        ui.ctx().set_cursor_icon(match under {
            Some(Grip::Move | Grip::MaskMove) => CursorIcon::Move,
            Some(Grip::Rotate) => CursorIcon::Alias,
            Some(Grip::Scale(_, _, 1)) => CursorIcon::ResizeHorizontal,
            Some(Grip::Scale(_, _, 2)) => CursorIcon::ResizeVertical,
            Some(Grip::Crop(n)) => {
                if n % 2 == 0 {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                }
            }
            Some(_) => CursorIcon::PointingHand,
            None => CursorIcon::Default,
        });
    }
    let m = ui.input(|i| i.modifiers);
    if resp.contains_pointer()
        && ui.input(|i| i.pointer.primary_pressed())
        && let (Some(q), None) = (mouse, &hold)
    {
        a.ui.focus = Focus::Timeline;
        match (under, place) {
            _ if a.program.playing => a.pause(),
            (Some(Grip::Point(i)), Some(l)) if m.alt => remove_point(a, &l, i),
            (Some(Grip::Stop(t)), Some(l)) if m.alt => _ = choose_stop(a, &l.c, t).then(|| a.delete_keys()),
            (Some(g), Some(l)) => {
                a.doc.begin(match g {
                    Grip::Move => "Move in frame",
                    Grip::Scale(..) => "Scale",
                    Grip::Rotate => "Rotate",
                    Grip::Crop(_) => "Crop",
                    Grip::Stop(_) => "Move point of the path",
                    Grip::Way(..) => "Bend path",
                    Grip::Fx(_) => "Move handle of an effect",
                    _ => "Edit mask",
                });
                if let Grip::Stop(t) = g {
                    choose_stop(a, &l.c, t);
                }
                hold = Some(Hold { grip: g, from: q, place: Arc::new(l) });
            }
            _ if r.contains(q) => {
                let b = back(q);
                let hit = |t: &&Arc<Track>| t.kind == TrackKind::Video && !t.muted && !t.locked;
                let l = s.tracks.iter().rev().filter(hit).filter_map(|t| t.clip_at(f));
                let l = l.filter(|c| c.enabled && !matches!(c.kind, ClipKind::Adjustment | ClipKind::Solid));
                match l.cloned().find(|c| Place2::of(a, c).touch(a, b, 5.0 / k)) {
                    Some(c) => {
                        a.pick([c.id.clone()]);
                        if s.graphic {
                            // It can be moved at once.
                            a.doc.begin("Move in frame");
                            hold = Some(Hold { grip: Grip::Move, from: q, place: Arc::new(Place2::of(a, &c)) });
                        }
                    }
                    None => a.set_sel([]),
                }
            }
            _ => {}
        }
    }
    // On a slow computer, pressing and letting go can arrive together.
    if resp.double_clicked()
        && let Some(l) = a.first(Some(TrackKind::Video)).map(|c| Place2::of(a, &c))
    {
        if hold.take().is_some() {
            a.doc.cancel();
        }
        let line = mouse.filter(|_| a.ui.overlay == Overlay::Transform).and_then(|q| on_trail(a, &l, back(q), 7.0 / k));
        if let Some(t) = line {
            a.patch("Add point to the path", &[l.c.id.clone()], false, |c| c.tf.add_stop(t));
            choose_stop(a, &l.c, t);
        } else if l.c.kind == ClipKind::Text && a.ui.overlay == Overlay::Transform {
            a.start_typing(&l.c.id, false);
            // When the text has to be shown at another moment, nobody knows which word was meant.
            let here = f == a.playhead();
            a.ui.typing.iter_mut().filter(|_| here).for_each(|t| t.at = mouse);
            ui.ctx().request_repaint();
        } else if let (ClipKind::Vector, Overlay::Transform, Some(q)) = (l.c.kind, a.ui.overlay, mouse) {
            let p = super::draw::part_at(a, &l, back(q), 5.0 / k);
            a.choose_part(&l.c, p);
            a.ui.tab = Tab::Text;
        } else if let Some(q) = mouse.filter(|_| a.ui.overlay == Overlay::Mask) {
            add_point(a, &l, back(q));
        }
    }
    let menu = id.with("path menu");
    if resp.secondary_clicked() {
        let t = match under {
            Some(Grip::Stop(t) | Grip::Way(t, _)) => Some(t),
            _ => None,
        };
        ui.data_mut(|d| d.insert_temp(menu, t));
    }
    if let Some(c) = a.first(Some(TrackKind::Video)).filter(|c| usable(c) && a.ui.overlay == Overlay::Transform) {
        resp.context_menu(|ui| {
            let t: Option<f64> = ui.data(|d| d.get_temp(menu)).flatten();
            path_menu(a, ui, &c, t)
        });
    }
    ui.data_mut(|d| match hold {
        Some(h) => _ = d.insert_temp(id, h),
        None => d.remove::<Hold>(id),
    });
}
fn pull(a: &mut App, h: &Hold, q: Pos2, k: f64, r: Rect, m: egui::Modifiers, guide: &mut [bool; 2]) {
    let l = &h.place;
    let (c0, f) = (&l.c, l.f);
    let (dx, dy) = ((q.x - h.from.x) as f64 / k, (q.y - h.from.y) as f64 / k);
    // Positions count inside the layer that this one follows.
    let (mx, my) = if l.g.is_some() {
        let o = [(h.from.x - r.left()) as f64 / k, (h.from.y - r.top()) as f64 / k];
        let (u, v) = (l.sink(o), l.sink([o[0] + dx, o[1] + dy]));
        (v[0] - u[0], v[1] - u[1])
    } else {
        (dx, dy)
    };
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let id = c0.id.clone();
    let mask = a.ui.sel_mask.clone();
    let mut set = |g: &mut dyn FnMut(&mut Clip)| {
        a.doc.live(|p| {
            if let Some(c) = p.seq_mut().clip_mut(&id) {
                g(c);
            }
        })
    };
    // Along and across the mask, in units of its size.
    let around = |m0: &Mask| {
        let (x, y) = l.inner(dx, dy);
        let (s, c) = m0.rotation.at(f).to_radians().sin_cos();
        (x * c + y * s, -x * s + y * c)
    };
    let of = |c: &Clip| c.masks.iter().find(|m| Some(&m.id) == mask.as_ref()).cloned();
    let find = |c: &mut Clip| c.masks.iter().position(|m| Some(&m.id) == mask.as_ref());
    match h.grip {
        Grip::Move => {
            let (x0, y0) = (c0.tf.x.at(f), c0.tf.y.at(f));
            let (mut x, mut y) = (x0 + mx, y0 + my);
            if m.shift {
                if mx.abs() > my.abs() { y = y0 } else { x = x0 }
            }
            if !m.command && l.g.is_none() {
                for (v, g) in [(&mut x, 0), (&mut y, 1)] {
                    if v.abs() * k < 6.0 {
                        (*v, guide[g]) = (0.0, true);
                    }
                }
            }
            set(&mut |c| {
                c.tf.x.put(f, tenth(x));
                c.tf.y.put(f, tenth(y));
            });
        }
        Grip::Stop(t) => {
            let p0 = c0.tf.pos(t);
            let (mut x, mut y) = (p0[0] + mx, p0[1] + my);
            if m.shift {
                if mx.abs() > my.abs() { y = p0[1] } else { x = p0[0] }
            }
            set(&mut |c| c.tf.move_stop(t, [tenth(x), tenth(y)]));
        }
        Grip::Way(t, after) => {
            let mut h = c0.tf.handles(t);
            let i = after as usize;
            let v = [tenth(h[i][0] + mx), tenth(h[i][1] + my)];
            let (old, far) = (h[1 - i][0].hypot(h[1 - i][1]), v[0].hypot(v[1]).max(1e-6));
            h[i] = v;
            // Both handles stay in line, unless Alt is held.
            if !m.alt && old > 0.0 {
                h[1 - i] = [tenth(-v[0] / far * old), tenth(-v[1] / far * old)];
            }
            set(&mut |c| c.tf.set_handles(t, Some(h)));
        }
        Grip::Scale(x, y, which) => {
            let (p0, c) = (ap(&l.m, x, y), ap(&l.m, 0.5, 0.5));
            let v = [p0[0] - c[0], p0[1] - c[1]];
            let d = (v[0] * v[0] + v[1] * v[1]).max(1.0);
            let by = ((v[0] + dx) * v[0] + (v[1] + dy) * v[1]) / d;
            let old = [&c0.tf.scale, &c0.tf.scale_x, &c0.tf.scale_y][which as usize].at(f);
            let mut n = (old * by).max(1.0);
            if which == 0 && !m.command && (n - 100.0).abs() < 1.5 {
                n = 100.0;
            }
            set(&mut |c| [&mut c.tf.scale, &mut c.tf.scale_x, &mut c.tf.scale_y][which as usize].put(f, tenth(n)));
        }
        Grip::Fx(n) => {
            let l = super::effects::dragged(a, l, n, [dx, dy], m.shift);
            let fx = a.ui.sel_fx.clone();
            a.doc.live(|p| {
                let c = p.seq_mut().clip_mut(&id);
                if let Some(e) = c.and_then(|c| c.effects.iter_mut().find(|e| Some(&e.id) == fx.as_ref())) {
                    crate::looks::put_all(e, f, &l);
                }
            });
        }
        Grip::Rotate => {
            let c = ap(&l.m, 0.5, 0.5);
            let c = r.min + vec2((c[0] * k) as f32, (c[1] * k) as f32);
            let by = ((q - c).angle() - (h.from - c).angle()).to_degrees() as f64;
            let mut v = c0.tf.rotation.at(f)
                + if by > 180.0 {
                    by - 360.0
                } else if by < -180.0 {
                    by + 360.0
                } else {
                    by
                };
            let near = (v / 45.0).round() * 45.0;
            if m.shift {
                v = (v / 15.0).round() * 15.0;
            } else if (v - near).abs() < 2.0 {
                v = near;
            }
            set(&mut |c| c.tf.rotation.put(f, tenth(v)));
        }
        Grip::Crop(n) => {
            let (o, e) = (ap(&l.m, 0.0, 0.0), if n % 2 == 0 { ap(&l.m, 1.0, 0.0) } else { ap(&l.m, 0.0, 1.0) });
            let u = [e[0] - o[0], e[1] - o[1]];
            let d = (dx * u[0] + dy * u[1]) / (u[0] * u[0] + u[1] * u[1]).max(1e-6) * 100.0;
            let old = [&c0.tf.crop_l, &c0.tf.crop_t, &c0.tf.crop_r, &c0.tf.crop_b][n].at(f);
            let v = tenth(old + if n < 2 { d } else { -d }).clamp(0.0, 99.0);
            set(&mut |c| [&mut c.tf.crop_l, &mut c.tf.crop_t, &mut c.tf.crop_r, &mut c.tf.crop_b][n].put(f, v));
        }
        Grip::MaskMove => {
            let Some(m0) = of(c0) else { return };
            let (x, y) = l.inner(dx, dy);
            set(&mut |c| {
                if let Some(i) = find(c) {
                    c.masks[i].x.put(f, m0.x.at(f) + x);
                    c.masks[i].y.put(f, m0.y.at(f) + y);
                }
            });
        }
        Grip::MaskSize(sx, sy) => {
            let Some(m0) = of(c0) else { return };
            let (u, v) = around(&m0);
            set(&mut |c| {
                if let Some(i) = find(c) {
                    c.masks[i].w.put(f, (m0.w.at(f) + u * sx.signum() * 2.0).max(1.0));
                    c.masks[i].h.put(f, (m0.h.at(f) + v * sy.signum() * 2.0).max(1.0));
                }
            });
        }
        Grip::Point(n) | Grip::Bend(n, _) => {
            let Some(m0) = of(c0) else { return };
            let (u, v) = around(&m0);
            let (u, v) = (u / m0.w.at(f), v / m0.h.at(f));
            let Some(p0) = outline_at(&m0, f).get(n).copied() else { return };
            set(&mut |c| {
                let Some(i) = find(c) else { return };
                let Some(p) = edit_shape(&mut c.masks[i], f).get_mut(n) else { return };
                match h.grip {
                    Grip::Bend(_, true) => {
                        (p.ox, p.oy) = (p0.ox + u, p0.oy + v);
                        (p.ix, p.iy) = (-p.ox, -p.oy);
                    }
                    Grip::Bend(..) => {
                        (p.ix, p.iy) = (p0.ix + u, p0.iy + v);
                        (p.ox, p.oy) = (-p.ix, -p.iy);
                    }
                    _ => (p.x, p.y) = (p0.x + u, p0.y + v),
                }
            });
        }
    }
}
// ---- the path of a clip ----------------------------------------------------------------
type Grips = Vec<(Grip, Pos2, f32, bool)>;
/// From a position to the place in the picture.
fn middle(a: &App, c: &Clip, t: f64) -> [f64; 2] {
    let s = a.seq();
    [s.width as f64 / 2.0 + c.tf.anchor_x.at(t), s.height as f64 / 2.0 + c.tf.anchor_y.at(t)]
}
fn is_chosen(a: &App, id: Option<&crate::model::Id>, t: f64) -> bool {
    a.ui.keys
        .iter()
        .any(|d| Some(&d.clip) == id && matches!(d.spot, Spot::Tf(crate::anim::X | crate::anim::Y)) && crate::anim::same(d.t, t))
}
/// Chooses the keyframes of a point. Says whether there are any.
fn choose_stop(a: &mut App, c: &Clip, t: f64) -> bool {
    let l = [crate::anim::X, crate::anim::Y].map(|i| Dot { clip: c.id.clone(), spot: Spot::Tf(i), t });
    a.ui.keys = l.to_vec();
    a.check_keys();
    !a.ui.keys.is_empty()
}
/// Draws the path, with a dot for every frame, and gives its points and handles.
fn trail(a: &App, p: &Painter, l: &Place2, on: &dyn Fn([f64; 2]) -> Pos2) -> Grips {
    let c = &l.c;
    let stops = c.tf.stops();
    if stops.len() < 2 {
        return vec![];
    }
    let at = |t: f64| {
        let (o, q) = (middle(a, c, t), c.tf.pos(t));
        on(l.lift([o[0] + q[0], o[1] + q[1]]))
    };
    let (t0, t1) = (stops[0], stops[stops.len() - 1]);
    let n = (t1 - t0).round().clamp(1.0, 3000.0);
    let line: Vec<Pos2> = (0..=n as usize).map(|i| at(t0 + (t1 - t0) * i as f64 / n)).collect();
    if line.iter().all(|q| (*q - line[0]).length() < 1.0) {
        return vec![];
    }
    p.add(Shape::line(line.clone(), Stroke::new(1.0, MARK.gamma_multiply(0.45))));
    // Close dots mean slow, wide ones fast.
    let mut last = line[0];
    for q in &line {
        if (*q - last).length() >= 3.0 {
            p.circle_filled(*q, 1.3, MARK);
            last = *q;
        }
    }
    let mut out = vec![];
    for t in stops {
        let q = at(t);
        let chosen = is_chosen(a, Some(&c.id), t);
        for (h, after) in c.tf.handles(t).into_iter().zip([false, true]) {
            if (h[0] != 0.0 || h[1] != 0.0) && (chosen || a.ui.keys.is_empty()) {
                let (o, v) = (middle(a, c, t), c.tf.pos(t));
                let e = on(l.lift([o[0] + v[0] + h[0], o[1] + v[1] + h[1]]));
                p.line_segment([q, e], Stroke::new(1.0, Color32::from_white_alpha(150)));
                out.push((Grip::Way(t, after), e, 3.5, true));
            }
        }
        out.push((Grip::Stop(t), q, 5.0, false));
    }
    // Points lie above handles.
    out.sort_by_key(|g| matches!(g.0, Grip::Stop(_)));
    out
}
/// The frame of the path that is under a place in the picture.
fn on_trail(a: &App, l: &Place2, q: [f64; 2], near: f64) -> Option<f64> {
    let s = l.c.tf.stops();
    let (t0, t1) = (*s.first()?, *s.last()?);
    let far = |t: f64| {
        let (o, p) = (middle(a, &l.c, t), l.c.tf.pos(t));
        let p = l.lift([o[0] + p[0], o[1] + p[1]]);
        (p[0] - q[0]).hypot(p[1] - q[1])
    };
    // Between two frames the clip can move far.
    let t = (0..=((t1 - t0) * 4.0) as usize).map(|i| t0 + i as f64 / 4.0).min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
    let f = t.round();
    (far(t) < near && !s.iter().any(|x| crate::anim::same(*x, f))).then_some(f)
}
fn path_menu(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, t: Option<f64>) {
    let ids = [c.id.clone()];
    if let Some(t) = t {
        if plain(ui, "Smooth curve", true) {
            a.patch("Bend path", &ids, false, |c| c.tf.smooth(t));
        }
        if plain(ui, "Corner", true) {
            a.patch("Straighten path", &ids, false, |c| c.tf.set_handles(t, None));
        }
        if plain(ui, "Go to this point", true) {
            a.seek(c.start + (t.round() as i64).clamp(0, c.dur - 1));
        }
        if plain(ui, "Delete point", true) && choose_stop(a, c, t) {
            a.delete_keys();
        }
        ui.separator();
    }
    let l = c.tf.stops();
    if plain(ui, "Draw path", true) {
        a.ui.overlay = Overlay::Path;
    }
    if plain(ui, "Smooth whole path", l.len() > 2) {
        a.patch("Bend path", &ids, false, |c| l.iter().for_each(|t| c.tf.smooth(*t)));
    }
    if plain(ui, "Straighten path", l.len() > 1) {
        a.patch("Straighten path", &ids, false, |c| l.iter().for_each(|t| c.tf.set_handles(*t, None)));
    }
    if plain(ui, "Show in graph", l.len() > 1) {
        a.show_graph(None);
    }
}
/// Draws a path by hand. The clip follows it from the playhead to its end.
fn draw_path(a: &mut App, ui: &mut Ui, r: Rect, k: f64, resp: &Response, c: &Arc<Clip>) {
    let id = ui.scope_id().with("drawn path");
    let mut l: Vec<[f64; 2]> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (mouse, pressed, down, escape) =
        ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.key_pressed(Press::Escape)));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let p = ui.painter().with_clip_rect(ui.clip_rect());
    if let Some(q) = mouse {
        let at = [(q.x - r.left()) as f64 / k, (q.y - r.top()) as f64 / k];
        if (pressed && resp.contains_pointer()) || (down && l.last().is_some_and(|b| (b[0] - at[0]).hypot(b[1] - at[1]) * k > 1.5)) {
            l.push(at);
        }
    }
    let on = |q: &[f64; 2]| r.min + vec2((q[0] * k) as f32, (q[1] * k) as f32);
    p.add(Shape::line(l.iter().map(on).collect(), Stroke::new(2.5, MARK)));
    if l.is_empty() {
        let g = p.layout_no_wrap("Draw the way the clip should take. Escape cancels.".into(), FontId::proportional(13.0), Color32::WHITE);
        let b = Align2::CENTER_BOTTOM.anchor_size(r.center_bottom() - vec2(0.0, 12.0), g.size());
        p.rect_filled(b.expand2(vec2(8.0, 5.0)), 4.0, Color32::from_black_alpha(190));
        p.galley(b.min, g, Color32::WHITE);
    }
    if escape {
        l.clear();
        a.ui.overlay = Overlay::Transform;
    } else if !down && !l.is_empty() {
        let (f, n) = ((a.playhead() - c.start) as f64, c.dur as f64);
        let t0 = if n - f < a.fps() * 0.2 { 0.0 } else { f };
        let line: Vec<[f64; 2]> = std::mem::take(&mut l);
        let (t, o, here) = (&line, middle(a, c, t0), Place2::of(a, c));
        let line: Vec<[f64; 2]> = t.iter().map(|q| here.sink(*q)).map(|q| [q[0] - o[0], q[1] - o[1]]).collect();
        let long: f64 = line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        a.ui.overlay = Overlay::Transform;
        if long * k > 12.0 {
            a.patch("Draw path", &[c.id.clone()], false, |c| c.tf.draw_path(&line, t0, n, 4.0 / k));
            a.ui.keys.clear();
        } else {
            a.say("Hold the mouse button while you draw the path");
        }
    }
    ui.data_mut(|d| d.insert_temp(id, l));
}
/// Every version of the outline keeps the same number of points.
fn outlines(m: &mut Mask) -> Vec<&mut Vec<MaskPoint>> {
    match &mut m.shapes {
        Some(l) if !l.is_empty() => l.iter_mut().map(|k| &mut k.p).collect(),
        _ => vec![&mut m.points],
    }
}
fn remove_point(a: &mut App, l: &Place2, i: usize) {
    let mask = a.ui.sel_mask.clone();
    a.patch("Remove mask point", &[l.c.id.clone()], false, |c| {
        if let Some(m) = c.masks.iter_mut().find(|m| Some(&m.id) == mask.as_ref()) {
            for o in outlines(m).into_iter().filter(|o| o.len() > 3 && i < o.len()) {
                o.remove(i);
            }
        }
    });
}
fn add_point(a: &mut App, l: &Place2, at: [f64; 2]) {
    let mask = a.ui.sel_mask.clone();
    let Some(m) = l.c.masks.iter().find(|m| Some(&m.id) == mask.as_ref() && m.kind == MaskKind::Path) else { return };
    let q = ap(&inv3(l.m), at[0], at[1]);
    let Some(t) = mask_transform(m, l.f, 1.0, 1.0).invert() else { return };
    let (x, y) = (q[0] as f32, q[1] as f32);
    let (x, y) = ((t.sx * x + t.kx * y + t.tx) as f64, (t.ky * x + t.sy * y + t.ty) as f64);
    let o = outline_at(m, l.f);
    let far = |i: usize| {
        let (p, n) = (o[i], o[(i + 1) % o.len()]);
        ((p.x + n.x) / 2.0 - x).hypot((p.y + n.y) / 2.0 - y)
    };
    let Some(i) = (0..o.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))) else { return };
    let f = l.f.round();
    a.patch("Add mask point", &[l.c.id.clone()], false, |c| {
        let Some(m) = c.masks.iter_mut().find(|m| Some(&m.id) == mask.as_ref()) else { return };
        let animated = m.shapes.as_ref().is_some_and(|s| s.len() > 1);
        let times: Vec<f64> = m.shapes.iter().flatten().map(|k| k.t).collect();
        for (n, o) in outlines(m).into_iter().enumerate() {
            let (p, q) = (o[i], o[(i + 1) % o.len()]);
            let here = !animated || times.get(n) == Some(&f);
            let new = if here { (x, y) } else { ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0) };
            o.insert(i + 1, MaskPoint { x: new.0, y: new.1, ..Default::default() });
        }
    });
}
/// A path as short straight lines.
pub fn flat(p: &tiny_skia::Path) -> Vec<(f32, f32)> {
    use tiny_skia::PathSegment::*;
    let mut out: Vec<(f32, f32)> = vec![];
    for s in p.segments() {
        let a = out.last().copied().unwrap_or((0.0, 0.0));
        let mix = |t: f32, l: &[(f32, f32)]| {
            let mut l = l.to_vec();
            while l.len() > 1 {
                l = l.windows(2).map(|w| (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)).collect();
            }
            l[0]
        };
        match s {
            MoveTo(p) | LineTo(p) => out.push((p.x, p.y)),
            QuadTo(b, c) => out.extend((1..=12).map(|i| mix(i as f32 / 12.0, &[a, (b.x, b.y), (c.x, c.y)]))),
            CubicTo(b, c, d) => out.extend((1..=16).map(|i| mix(i as f32 / 16.0, &[a, (b.x, b.y), (c.x, c.y), (d.x, d.y)]))),
            Close => {}
        }
    }
    out
}
fn inside(l: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut r = false;
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + l.len() - 1) % l.len()]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            r = !r;
        }
    }
    r
}

// ---- monitors --------------------------------------------------------------------------
const LOW: f32 = 50.0;
/// The picture, and the controls below.
fn parts(ui: &Ui) -> [Rect; 2] {
    let r = ui.max_rect();
    [r.with_max_y(r.bottom() - LOW), r.with_min_y(r.bottom() - LOW)]
}
/// The largest rectangle of a shape in the middle of the free space.
fn fit(r: Rect, shape: f32) -> Rect {
    let r = r.shrink(6.0);
    let w = r.width().min(r.height() * shape).max(40.0);
    let q = Rect::from_center_size(r.center(), vec2(w, (w / shape).max(24.0)));
    Rect::from_min_size(q.min.round(), q.size().round())
}
fn hint(ui: &Ui, r: Rect, t: &str) {
    let g = ui.painter().layout(crate::suite::words(t), FontId::proportional(13.0), DIM, r.width() - 24.0);
    ui.painter().galley(r.center() - g.size() / 2.0, g, DIM);
}
/// In the title of the program monitor: its quality, and what the handles do.
pub fn program_choices(a: &mut App, ui: &mut Ui) {
    let q = [(1.0, "Full quality"), (0.5, "Half"), (0.25, "Quarter")];
    if let Some(v) = choose(ui, "quality", &a.prefs.preview, &options(&q), 92.0) {
        a.prefs.preview = v;
        a.prefs.save();
    }
    let o = [
        (Overlay::Transform, "Move and scale"),
        (Overlay::Path, "Draw path"),
        (Overlay::Crop, "Crop"),
        (Overlay::Mask, "Masks"),
        (Overlay::None, "No handles"),
    ];
    if let Some(v) = choose(ui, "handles", &a.ui.overlay, &options(&o), 112.0) {
        a.ui.overlay = v;
    }
}
/// The place of the picture when somebody looks closer. The wheel zooms, the middle button or the hand moves it.
fn closer(a: &mut App, ui: &Ui, mid: Rect, b: Rect) -> Rect {
    let at = |l: (f32, Vec2)| Rect::from_center_size(b.center() + l.1, b.size() * l.0);
    let (p, wheel, drag) = ui.input(|i| {
        let hand = i.pointer.middle_down() || i.pointer.primary_down() && a.ui.tool == Tool::Hand;
        (i.pointer.latest_pos(), i.smooth_scroll_delta().y, if hand { i.pointer.delta() } else { Vec2::ZERO })
    });
    let over = p.filter(|p| mid.contains(*p) && ui.ui_contains_pointer());
    if let Some(p) = over {
        if wheel != 0.0 {
            let (old, k) = (at(a.ui.look), a.ui.look.0);
            let new = (k * (wheel / 240.0).exp()).clamp(0.1, 32.0);
            // What is under the mouse stays there.
            a.ui.look.1 += (p - old.center()) * (1.0 - new / k);
            a.ui.look.0 = new;
        }
        a.ui.look.1 += drag;
        if a.ui.tool == Tool::Hand {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
    // Some of it always stays visible.
    let free = (b.size() * a.ui.look.0 + mid.size()) / 2.0 - Vec2::splat(40.0);
    a.ui.look.1 = a.ui.look.1.clamp(-free, free);
    at(a.ui.look)
}
/// Is there another layer above this one here? Then a click means that one.
fn covered(a: &App, l: &Place2, q: [f64; 2], near: f64) -> bool {
    let s = a.seq();
    if !s.graphic || l.touch(a, q, near) {
        return false;
    }
    let f = a.playhead();
    let v = s.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.muted && !t.locked).filter_map(|t| t.clip_at(f));
    v.filter(|c| c.id != l.c.id && c.enabled && !matches!(c.kind, ClipKind::Adjustment | ClipKind::Solid))
        .any(|c| Place2::of(a, c).touch(a, q, near))
}
pub fn program(a: &mut App, ui: &mut Ui, r: &RenderState) {
    let [mid, low] = parts(ui);
    let s = a.seq().clone();
    let (w, h) = (s.width as f32, s.height as f32);
    let b = if s.graphic { closer(a, ui, mid, fit(mid, w / h)) } else { fit(mid, w / h) };
    let ppp = ui.ctx().pixels_per_point();
    a.ui.monitor = [b.width() * ppp, b.height() * ppp];
    let p = ui.painter().with_clip_rect(mid.intersect(ui.clip_rect()));
    p.rect_filled(b, 0.0, Color32::BLACK);
    if let Some(t) = a.program.picture(r) {
        p.image(t, b, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    if s.graphic {
        if s.clips().next().is_none() && a.ui.draw.tool.is_none() {
            hint(ui, mid, "Pick a tool above the layers and draw here, or drop pictures and videos here");
        }
    } else if s.clips().next().is_none() {
        hint(ui, b, "Drop clips here or on the timeline to start editing");
    }
    pane_clip(ui, mid, |ui| handles(a, ui, b, (b.width() / w) as f64));
    if a.ui.compare {
        super::shell::tag(ui.painter(), b.min + vec2(8.0, 8.0), "Original");
    }
    let dropped = !matches!(a.ui.dnd, Some(Dnd::Panels(..)))
        && super::windows::let_go(a, ui)
        && super::windows::carried_to(a, ui).is_some_and(|p| mid.contains(p));
    if dropped {
        let f = a.playhead();
        match a.ui.dnd.take() {
            Some(Dnd::Media(l)) => a.add_clips(l, f, None, None, Place::Top),
            Some(Dnd::Made(k, c)) => _ = a.add_made(k, c.map(|c| *c), f, None),
            Some(Dnd::Effect(k)) => a.add_effect(&k, None),
            _ => {}
        }
    }
    controls(a, ui, low, false);
}
/// Only the picture, as large as the window. `age` counts the seconds since it opened.
pub fn full(a: &mut App, ui: &mut Ui, r: &RenderState, age: f32) {
    let all = ui.max_rect();
    let s = a.seq();
    let shape = s.width as f32 / s.height as f32;
    let w = all.width().min(all.height() * shape);
    let b = Rect::from_center_size(all.center(), vec2(w, w / shape));
    ui.painter().rect_filled(all, 0.0, Color32::BLACK);
    if let Some(t) = a.program.picture(r) {
        ui.painter().image(t, b, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    // One picture serves both windows, so the larger one decides.
    let ppp = ui.ctx().pixels_per_point();
    a.ui.monitor = [a.ui.monitor[0].max(b.width() * ppp), a.ui.monitor[1].max(b.height() * ppp)];
    let still = ui.input(|i| i.pointer.time_since_last_movement());
    if still > 2.0 {
        ui.ctx().set_cursor_icon(CursorIcon::None);
    } else {
        ui.ctx().request_repaint_after_secs(2.05 - still);
    }
    if age < 4.0 {
        super::shell::tag(ui.painter(), all.left_top() + vec2(16.0, 16.0), "Press Esc here to close");
        ui.ctx().request_repaint_after_secs(4.05 - age);
    }
}
/// All cameras of the multicam clip under the playhead, playing together.
pub fn angles(a: &mut App, ui: &mut Ui, r: &RenderState) {
    let [mid, low] = parts(ui);
    let cam = a.multicam();
    let s = a.seq().clone();
    let n = cam.as_ref().map_or(4, |c| c.names.len().max(1));
    let g = (n as f64).sqrt().ceil() as usize;
    let rows = n.div_ceil(g);
    let b = fit(mid, (s.width as usize * g) as f32 / (s.height as usize * rows) as f32);
    let ppp = ui.ctx().pixels_per_point();
    a.ui.monitor2 = [b.width() * ppp, b.height() * ppp];
    ui.painter().rect_filled(b, 0.0, Color32::BLACK);
    if let Some(x) = &cam {
        if let Some(t) = a.angles.as_mut().and_then(|p| p.picture(r)) {
            ui.painter().image(t, b, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        let size = vec2(b.width() / g as f32, b.height() / rows as f32);
        for (i, name) in x.names.iter().enumerate() {
            let q = Rect::from_min_size(b.min + size * vec2((i % g) as f32, (i / g) as f32), size).shrink(1.0);
            let on = x.clip.angle.unwrap_or(0) == i;
            let e = ui.interact(q, ui.scope_id().with(("angle", i)), Sense::click());
            e.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Angle {}: {name}", i + 1)));
            if on || e.hovered() {
                ui.painter().rect_stroke(q, 0.0, Stroke::new(2.0, if on { RED } else { DIM }), StrokeKind::Inside);
            }
            super::shell::tag(ui.painter(), pos2(q.left() + 6.0, q.bottom() - 26.0), &format!("{}  {name}", i + 1));
            if e.clicked() {
                a.switch_angle(i);
            }
        }
    } else {
        hint(ui, b, "Move the playhead over a multicam clip");
    }
    ui.painter().rect_filled(low, 0.0, PANEL);
    hint(ui, low, &format!("Press 1 to {n} while playing to cut between angles"));
}
fn pane_clip(ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("stage"), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        f(ui)
    });
}
pub fn source(a: &mut App, ui: &mut Ui, r: &RenderState) {
    let [mid, low] = parts(ui);
    let Some(s) = &a.source else { return hint(ui, ui.max_rect(), "Double-click a clip in the media panel to look at it here") };
    let (m, shape) = (s.media.clone(), s.seq.width as f32 / s.seq.height as f32);
    let b = fit(mid, shape);
    let ppp = ui.ctx().pixels_per_point();
    a.ui.monitor2 = [b.width() * ppp, b.height() * ppp];
    let resp = ui.interact(mid, ui.scope_id().with("stage"), Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() {
        a.ui.focus = Focus::Source;
    }
    if resp.drag_started() {
        a.ui.dnd = Some(Dnd::Media(vec![m.id.clone()]));
    }
    ui.painter().rect_filled(b, 0.0, Color32::BLACK);
    if m.kind == MediaKind::Audio {
        paint_icon(ui, "audio", b.center(), 40.0, DIM);
    } else if let Some(t) = a.source.as_mut().and_then(|s| s.player.picture(r)) {
        ui.painter().image(t, b, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    controls(a, ui, low, true);
}
/// The bar with the position, and the buttons below it.
fn controls(a: &mut App, ui: &mut Ui, r: Rect, src: bool) {
    let focus = if src { Focus::Source } else { Focus::Timeline };
    ui.painter().rect_filled(r, 0.0, PANEL);
    let (f, playing, fps, dur, marks) = if src {
        let s = a.source.as_ref().unwrap();
        let k = s.seq.fps.val();
        let of = |t: Option<f64>| t.map(|t| (t * k).round() as i64);
        (s.player.frame(), s.player.playing, s.seq.fps, s.seq.duration(), (of(s.media.mark_in), of(s.media.mark_out)))
    } else {
        let s = a.seq();
        (a.program.frame(), a.program.playing, s.fps, s.duration(), (s.mark_in, s.mark_out))
    };
    let id = ui.scope_id().with(("scrub", src));
    let bar = Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 3.0), pos2(r.right() - 10.0, r.top() + 17.0));
    let e = ui.interact(bar.expand2(vec2(4.0, 0.0)), id, Sense::click_and_drag());
    let x = |f: i64, n: i64| bar.left() + bar.width() * (f as f32 / n.max(1) as f32).clamp(0.0, 1.0);
    let track = Rect::from_min_max(pos2(bar.left(), bar.center().y - 2.0), pos2(bar.right(), bar.center().y + 2.0));
    ui.painter().rect_filled(track, 2.0, LINE);
    if marks.0.is_some() || marks.1.is_some() {
        let q = track.with_min_x(x(marks.0.unwrap_or(0), dur)).with_max_x(x(marks.1.unwrap_or(dur), dur));
        ui.painter().rect_filled(q, 0.0, MARK.gamma_multiply(0.55));
    }
    let c = pos2(x(f, dur - 1), bar.center().y);
    ui.painter().rect_filled(Rect::from_center_size(c, vec2(4.0, 13.0)), 1.0, if e.hovered() || e.dragged() { MARK } else { INK });
    e.widget_info(|| WidgetInfo::slider(true, f as f64, if src { "Position in the source" } else { "Position in the sequence" }));
    if e.is_pointer_button_down_on()
        && let Some(p) = e.interact_pointer_pos()
    {
        a.ui.focus = focus;
        let to = (((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * (dur - 1).max(0) as f32).round() as i64;
        a.pause();
        let p = if src { &mut a.source.as_mut().unwrap().player } else { &mut a.program };
        if p.frame() != to {
            p.seek(to);
            p.scrub();
        }
    }
    let low = r.with_min_y(r.top() + 18.0).shrink2(vec2(10.0, 2.0));
    let digits = |t: String, c: Color32| RichText::new(t).size(13.0).color(c);
    ui.scope_builder(UiBuilder::new().max_rect(low).layout(Layout::left_to_right(Align::Center)).id_salt("l"), |ui| {
        ui.label(digits(timecode(f, fps), MARK));
        if !src {
            ui.add_space(6.0);
            super::perf::note_under(a, ui);
        }
    });
    let run = |a: &mut App, id: &str| {
        a.ui.focus = focus;
        (crate::cmd::command(id).run)(a);
    };
    // Next to another monitor there is little room on a small screen.
    let narrow = low.width() < 460.0;
    let mid = if narrow {
        Rect::from_min_size(pos2(low.left() + 84.0, low.top()), vec2(if src { 84.0 } else { 140.0 }, low.height()))
    } else {
        Rect::from_center_size(low.center(), vec2(150.0, low.height()))
    };
    ui.scope_builder(UiBuilder::new().max_rect(mid).layout(Layout::left_to_right(Align::Center)).id_salt("m"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let l: [(&'static str, &str, &str); 5] = [
            ("prev", if src { "Go to start" } else { "Previous edit" }, if src { "home" } else { "prevEdit" }),
            ("back", "Back one frame", "back1"),
            (if playing { "pause" } else { "play" }, if playing { "Pause" } else { "Play" }, "play"),
            ("fwd", "Forward one frame", "fwd1"),
            ("next", if src { "Go to end" } else { "Next edit" }, if src { "end" } else { "nextEdit" }),
        ];
        for (icon, name, id) in l {
            if narrow && src && matches!(icon, "prev" | "next") {
                continue;
            }
            if ib(ui, icon, a.hint(name, id), false) {
                run(a, id);
            }
        }
    });
    let right = low.with_min_x(mid.right() + 4.0);
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)).id_salt("r"), |ui| {
        ui.set_clip_rect(right.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.x = 2.0;
        if !narrow {
            ui.label(digits(timecode(dur, fps), DIM));
            ui.add_space(4.0);
        }
        if src {
            if small(ui, true, "Overwrite", a.hint("Overwrite at playhead", "overwrite")) {
                run(a, "overwrite");
            }
            if small(ui, true, "Insert", a.hint("Insert at playhead, pushing later clips", "insert")) {
                run(a, "insert");
            }
            return;
        }
        if narrow {
            let b = ui.add(Button::new("").min_size(vec2(24.0, 22.0)).frame_when_inactive(false));
            paint_icon(ui, "dots", b.rect.center(), 14.0, INK);
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, "More"));
            egui::Popup::menu(&b).show(|ui| {
                use super::shell::{item, plain};
                a.ui.looped ^= item(ui, "Loop", a.keys_of("loop").first().map_or("", |k| k), true, a.ui.looped);
                a.ui.compare ^= item(ui, "Before and after", a.keys_of("before").first().map_or("", |k| k), true, a.ui.compare);
                a.ui.safe ^= item(ui, "Safe margins", "", true, a.ui.safe);
                if plain(ui, "Save this frame as an image", true) {
                    a.snapshot();
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label("Volume");
                    volume(a, ui, 90.0);
                });
                note(ui, format!("{} long", timecode(dur, fps)));
            });
            return;
        }
        if ib(ui, "camera", "Save this frame as an image", false) {
            a.snapshot();
        }
        if ib(ui, "safe", "Safe margins", a.ui.safe) {
            a.ui.safe ^= true;
        }
        if ib(ui, "compare", a.hint("Show the selected clip without its effects and grade", "before"), a.ui.compare) {
            a.ui.compare ^= true;
        }
        if ib(ui, "loop", a.hint("Loop", "loop"), a.ui.looped) {
            a.ui.looped ^= true;
        }
        let w = ui.available_width() - 8.0;
        if w > 36.0 {
            volume(a, ui, w.min(64.0));
        }
    });
}
fn volume(a: &mut App, ui: &mut Ui, width: f32) {
    let v = a.prefs.volume as f64;
    let t = format!("Monitor volume {:.0}%", v * 100.0);
    let n = ui.scope(|ui| slider(ui, v, span(0.0, 1.5).step(0.01).def(1.0), width, "Monitor volume"));
    if let Some(v) = n.inner {
        a.prefs.volume = v as f32;
        a.program.set_volume(v as f32);
        if let Some(s) = &a.source {
            s.player.set_volume(v as f32);
        }
    }
    n.response.on_hover_text(t);
}
impl App {
    /// Saves the picture at the playhead in full quality.
    pub fn snapshot(&mut self) {
        let (p, s, f) = (self.doc.p.clone(), self.seq().clone(), self.playhead());
        let (progs, name) = (self.progs.clone(), format!("{} {}.png", s.name, timecode(f, s.fps).replace([':', ';'], "-")));
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new().set_title("Save frame").set_file_name(name).add_filter("PNG image", &["png"]);
                let Some(to) = d.ask_save() else { return Ok(false) };
                crate::frames::still(progs, &p, &s, f, &to.to_string_lossy()).map(|_| true)
            },
            |a, r| match r {
                Ok(true) => a.done("Frame saved"),
                Ok(false) => {}
                Err(e) => a.error(format!("The frame could not be saved: {e}")),
            },
        );
    }
}
