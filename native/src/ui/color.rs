//! The Color workspace: corrections, wheels, curves, color selections, looks and scopes.
use super::inspector::{buttons, ib_small, little};
use super::masks::limit_row;
use super::pre::*;
use super::shell::{item, plain};
use crate::compose::sdr_to_hlg;
use crate::looks::LOOKS;
use crate::lut::Curve;
use crate::player::Sample;
use std::sync::LazyLock;

impl App {
    pub fn ensure_grade(&mut self) {
        let ids: Vec<Id> = self.sel_of(TrackKind::Video);
        let s = self.seq();
        let l: Vec<Id> = ids.into_iter().filter(|i| s.clip(i).is_some_and(|c| c.grade.is_none())).collect();
        if !l.is_empty() {
            self.patch("Add grade", &l, false, |c| c.grade = Some(Default::default()));
        }
    }
    /// Changes the grade of every selected clip.
    pub fn grade(&mut self, label: &str, merge: bool, mut f: impl FnMut(&mut Grade)) {
        let ids = self.sel_of(TrackKind::Video);
        self.patch(label, &ids, merge, |c| f(Arc::make_mut(c.grade.get_or_insert_default())));
    }
    /// Changes the chosen node of every selected clip.
    pub fn node(&mut self, label: &str, merge: bool, f: impl Fn(&mut Node)) {
        let at = self.ui.nodes.sel.clone();
        self.grade(label, merge, |g| {
            let id = g.near(at.as_ref()).id.clone();
            f(g.node_mut(&id).unwrap());
        });
    }
}

pub fn hue_color(h: f64, sat: f32, light: f32) -> Color32 {
    let a = sat * light.min(1.0 - light);
    let f = |n: f64| {
        let k = ((n + h.rem_euclid(360.0) / 30.0) % 12.0) as f32;
        ((light - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgb(f(0.0), f(8.0), f(4.0))
}
/// A strip that runs through several colors.
pub fn strip(p: &Painter, r: Rect, l: &[Color32]) {
    let mut m = Mesh::default();
    for (i, c) in l.iter().enumerate() {
        let x = r.left() + r.width() * i as f32 / (l.len() - 1) as f32;
        m.colored_vertex(pos2(x, r.top()), *c);
        m.colored_vertex(pos2(x, r.bottom()), *c);
        if i > 0 {
            let n = i as u32 * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n + 1, n);
        }
    }
    p.add(Shape::mesh(m));
}
pub fn rainbow() -> Vec<Color32> {
    (0..=24).map(|i| hue_color(i as f64 * 15.0, 0.6, 0.45)).collect()
}
pub fn hue_bar(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    strip(ui.painter(), r.with_min_x(r.left() + LABEL + 6.0).with_max_x(r.right() - 70.0), &rainbow());
}

// ---- the color controls -------------------------------------------------------
pub fn panel(a: &mut App, ui: &mut Ui) {
    let Some(c) = a.first(Some(TrackKind::Video)) else { return empty(ui, "Select a clip on the timeline to grade it") };
    let g: Arc<Grade> = c.grade.clone().unwrap_or_default();
    let n = g.near(a.ui.nodes.sel.as_ref()).clone();
    let all = ui.max_rect();
    let w = all.width();
    if w < 860.0 {
        return stacked(a, ui, &c, &g, &n);
    }
    let first = if w < 1500.0 { 290.0 } else { 330.0 };
    let wheel = if w < 1500.0 { 108.0 } else { 118.0 };
    let cols = if w < 1300.0 { 2 } else { 4 };
    let wheels = wheel * cols as f32 + 12.0;
    let rest = (w - first - wheels).max(300.0);
    let mut x = all.left();
    let mut part = |n: f32| {
        let r = Rect::from_min_size(pos2(x, all.top()), vec2(n, all.height()));
        x += n;
        r
    };
    let rects = [part(first), part(wheels), part(rest * 0.48), part(rest * 0.52)];
    for r in &rects[..3] {
        ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, LINE));
    }
    parts(a, ui, (&c, &g, &n), rects, wheel, cols);
}
/// In a narrow place, the parts lie below each other.
fn stacked(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, g: &Arc<Grade>, n: &Node) {
    ScrollArea::vertical().id_salt("stacked").auto_shrink([false, false]).show(ui, |ui| {
        let w = ui.available_width();
        let two = w >= 540.0;
        let col = if two { w / 2.0 } else { w };
        let cols = if col >= 4.0 * 108.0 + 20.0 { 4 } else { 2 };
        let wheels = if cols == 4 { 210.0 } else { 385.0 };
        let (adjust, curve, chosen) = (400.0f32, 290.0, 260.0);
        let at = |x: f32, y: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(col, h));
        let high = if two { (adjust + chosen).max(wheels + curve) } else { adjust + wheels + curve + chosen };
        let (r, _) = ui.allocate_exact_size(vec2(w, high), Sense::hover());
        let (x, y) = (r.left(), r.top());
        let rects = if two {
            [at(x, y, adjust), at(x + col, y, wheels), at(x + col, y + wheels, curve), at(x, y + adjust, chosen)]
        } else {
            [at(x, y, adjust), at(x, y + adjust, wheels), at(x, y + adjust + wheels, curve), at(x, y + adjust + wheels + curve, chosen)]
        };
        for r in &rects[1..] {
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE));
        }
        parts(a, ui, (c, g, n), rects, ((col - 20.0) / cols as f32).min(150.0), cols);
    });
}
fn parts(a: &mut App, ui: &mut Ui, (c, g, n): (&Arc<Clip>, &Arc<Grade>, &Node), rects: [Rect; 4], wheel: f32, cols: usize) {
    let area = |ui: &mut Ui, i: usize, f: &mut dyn FnMut(&mut Ui)| {
        ui.scope_builder(UiBuilder::new().max_rect(rects[i].shrink2(vec2(10.0, 7.0))).id_salt(("color", i)), |ui| f(ui));
    };
    area(ui, 0, &mut |ui| {
        ScrollArea::vertical().id_salt("adjust").auto_shrink([false, false]).show(ui, |ui| adjust(a, ui, c, g, n));
    });
    if n.kind.joins() {
        // Beside the settings, or below them.
        let r = if rects[3].top() == rects[0].top() { rects[1].union(rects[3]) } else { rects[1] };
        ui.painter().rect_filled(r.with_min_x(r.left() + 1.0), 0.0, PANEL);
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("joins"), |ui| {
            empty(ui, "This node joins the results of others. Choose one of those to change colors.")
        });
        return;
    }
    area(ui, 1, &mut |ui| {
        ScrollArea::vertical().id_salt("wheels").auto_shrink([false, false]).show(ui, |ui| {
            let l: [(&str, fn(&mut Primary) -> &mut Wheel, &Wheel); 4] = [
                ("Shadows", |p| &mut p.lift, &n.primary.lift),
                ("Midtones", |p| &mut p.gamma, &n.primary.gamma),
                ("Highlights", |p| &mut p.gain, &n.primary.gain),
                ("Offset", |p| &mut p.offset, &n.primary.offset),
            ];
            if cols == 4 {
                ui.add_space(((rects[1].height() - 14.0 - 190.0) / 2.0).max(0.0));
            }
            for l in l.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (n, of, v) in l {
                        ui.allocate_ui_with_layout(vec2(wheel, 180.0), Layout::top_down(Align::Center), |ui| {
                            ui.set_min_width(wheel);
                            wheel_ui(a, ui, n, *of, v)
                        });
                    }
                });
            }
        });
    });
    area(ui, 2, &mut |ui| curves(a, ui, n));
    area(ui, 3, &mut |ui| selections(a, ui, c, g, n));
}
fn adjust(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, g: &Arc<Grade>, n: &Node) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui.available_width() > 290.0 {
            ui.label(bold("Adjust"));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let all = |a: &mut App| {
                let ids = a.sel_of(TrackKind::Video);
                a.patch("Reset grade", &ids, false, |c| c.grade = Some(Default::default()));
            };
            if g.nodes.len() == 1 {
                if little(ui, "Reset") {
                    all(a);
                }
            } else {
                ui.menu_button(RichText::new("Reset").size(12.0), |ui| {
                    if plain(ui, "Reset this node", !n.kind.joins()) {
                        a.node("Reset node", false, |n| *n = n.fresh());
                    }
                    if plain(ui, "Remove all nodes", true) {
                        all(a);
                    }
                });
            }
            ui.menu_button(RichText::new("Match").size(12.0), |ui| {
                let on = a.ui.match_ref.as_ref() == Some(&c.id);
                if item(ui, "Use this shot as the reference", "", true, on) {
                    a.ui.match_ref = Some(c.id.clone());
                    a.done("Reference set. Select other shots, then choose Match again.");
                }
                let ok = a.ui.match_ref.is_some() && (!on || a.ui.sel.len() > 1);
                if plain(ui, "Match selected shots to the reference", ok) {
                    a.match_shots(1.0);
                }
                if plain(ui, "Match gently (half strength)", ok) {
                    a.match_shots(0.5);
                }
            })
            .response
            .on_hover_text("Copy the look of one shot to others");
            if ui.add_enabled(a.ui.grade.is_some(), Button::new(RichText::new("Paste").size(12.0)).min_size(vec2(0.0, 19.0))).clicked() {
                let (ids, g) = (a.sel_of(TrackKind::Video), a.ui.grade.clone());
                a.patch("Paste grade", &ids, false, |c| c.grade = g.clone());
            }
            if little(ui, "Copy") {
                a.ui.grade = Some(g.clone());
                a.done("Grade copied");
            }
            if let Some(v) = toggle(ui, g.enabled, "On") {
                a.grade("Toggle grade", false, |g| g.enabled = v);
            }
        });
    });
    super::nodes::row_of(a, ui, g, n);
    if n.kind.joins() {
        return super::nodes::inputs(a, ui, g, n);
    }
    if let Some((m, inv)) = limit_row(a, ui, c, n.mask.as_ref(), n.mask_invert, false) {
        a.node("Limit grade", false, |n| (n.mask, n.mask_invert) = (m.clone(), inv));
    }
    let id = n.id.clone();
    macro_rules! p {
        ($l:expr, $k:ident, $s:expr) => {{
            let id = id.clone();
            let of = path(move |c| Some(&mut chosen(Arc::make_mut(c.grade.get_or_insert_default()), &id).primary.$k));
            prow(a, ui, c, $l, &n.primary.$k, $s, of)
        }};
    }
    let even = span(-100.0, 100.0).def(0.0);
    p!("Exposure", exposure, span(-4.0, 4.0).step(0.01).def(0.0));
    p!("Contrast", contrast, even);
    p!("Highlights", highlights, even);
    p!("Shadows", shadows, even);
    p!("Whites", whites, even);
    p!("Blacks", blacks, even);
    p!("Temperature", temp, even);
    p!("Tint", tint, even);
    p!("Saturation", saturation, span(0.0, 200.0).def(100.0));
    p!("Vibrance", vibrance, even);
    p!("Hue", hue, span(-180.0, 180.0).def(0.0).unit("°"));
    let of = path(move |c| Some(&mut chosen(Arc::make_mut(c.grade.get_or_insert_default()), &id).strength));
    prow(a, ui, c, "Strength", &n.strength, span(0.0, 100.0).def(100.0).unit("%"), of);
    let mut l: Vec<(Option<Id>, String)> = vec![(None, "None".into())];
    l.extend(a.doc.p.luts.values().map(|l| (Some(l.id.clone()), l.name.clone())));
    let load: Id = "+".into();
    l.push((Some(load.clone()), "Load .cube file…".into()));
    if let Some(v) = row(ui, "LUT", |ui| choose(ui, "lut", &n.lut, &l, 0.0)) {
        if v == Some(load) {
            a.load_lut(|a, id| a.node("LUT", false, |n| n.lut = Some(id.clone())));
        } else {
            a.node("LUT", false, |n| n.lut = v.clone());
        }
    }
    if n.lut.is_some()
        && let Some(v) = sld(ui, "LUT strength", n.lut_mix, span(0.0, 100.0).def(100.0).unit("%"))
    {
        a.node("LUT strength", true, |n| n.lut_mix = v);
    }
}
fn chosen<'a>(g: &'a mut Grade, id: &Id) -> &'a mut Node {
    let id = g.near(Some(id)).id.clone();
    g.node_mut(&id).unwrap()
}
fn wheel_ui(a: &mut App, ui: &mut Ui, name: &str, of: fn(&mut Primary) -> &mut Wheel, w: &Wheel) {
    const R: f32 = 48.0;
    ui.horizontal(|ui| {
        ui.set_min_height(20.0);
        ui.add_space(14.0);
        ui.label(bold(name));
        if *w != Wheel::default() && ib_small(ui, "reset", &format!("Reset {}", name.to_lowercase())) {
            a.node(&format!("Reset {name}"), false, |n| *of(&mut n.primary) = Wheel::default());
        }
    });
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(R * 2.0), Sense::click_and_drag());
    let (c, p) = (r.center(), ui.painter());
    // A ring of colors that fades into gray towards the middle.
    let mut m = Mesh::default();
    let gray = Color32::from_rgb(0x2c, 0x2c, 0x2c);
    m.colored_vertex(c, gray);
    for i in 0..=48u32 {
        let t = i as f64 * 7.5;
        let d = Vec2::angled(t.to_radians() as f32);
        let col = hue_color(t, 0.62, 0.46);
        for (q, k) in [(R - 13.0, gray), (R - 6.0, col), (R, col)] {
            m.colored_vertex(c + d * q, k);
        }
        if i > 0 {
            let (n, o) = (i * 3 + 1, i * 3 - 2);
            m.add_triangle(0, o, n);
            for j in 0..2 {
                m.add_triangle(o + j, o + j + 1, n + j);
                m.add_triangle(o + j + 1, n + j + 1, n + j);
            }
        }
    }
    p.add(Shape::mesh(m));
    let thin = Stroke::new(0.7, Color32::from_gray(0x4a));
    p.vline(c.x, c.y - R + 13.0..=c.y + R - 13.0, thin);
    p.hline(c.x - R + 13.0..=c.x + R - 13.0, c.y, thin);
    let dot = c + vec2(w.x as f32, w.y as f32) * (R - 10.0);
    p.circle(dot, 5.0, Color32::from_black_alpha(100), Stroke::new(2.0, Color32::WHITE));
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, format!("Color wheel, {name}")));
    // Moves relative to where it was, slowly, because small changes matter most.
    let id = resp.id.with("from");
    if resp.double_clicked() {
        a.node(name, true, |n| (of(&mut n.primary).x, of(&mut n.primary).y) = (0.0, 0.0));
    } else if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, (w.x, w.y)));
    } else if resp.dragged()
        && let Some((x0, y0)) = ui.data(|d| d.get_temp::<(f64, f64)>(id))
        && let Some(t) = resp.total_drag_delta()
    {
        let k = if ui.input(|i| i.modifiers.shift) { 260.0 } else { 90.0 };
        let (x, y) = (x0 + t.x as f64 / k, y0 + t.y as f64 / k);
        let n = x.hypot(y).max(1.0);
        a.node(name, true, |m| (of(&mut m.primary).x, of(&mut m.primary).y) = (x / n, y / n));
    }
    resp.on_hover_cursor(CursorIcon::Crosshair);
    let s = span(-1.0, 1.0).def(0.0);
    let l = format!("Brightness of {}", name.to_lowercase());
    let v = slider(ui, w.l, s.step(0.005), 90.0, &l);
    if let Some(v) = number(ui, w.l, s.step(0.01), 58.0, &l).or(v) {
        a.node(name, true, |n| of(&mut n.primary).l = v);
    }
}

// ---- curves --------------------------------------------------------------------------
type CurveOf = fn(&mut Curves) -> &mut CurvePts;
const CURVES: [(&str, CurveOf, Color32); 7] = [
    ("All", |c| &mut c.m, Color32::from_rgb(0xdd, 0xdd, 0xdd)),
    ("Red", |c| &mut c.r, Color32::from_rgb(0xe0, 0x66, 0x5c)),
    ("Green", |c| &mut c.g, Color32::from_rgb(0x6c, 0xbf, 0x74)),
    ("Blue", |c| &mut c.b, Color32::from_rgb(0x6a, 0x9b, 0xe0)),
    ("Hue / saturation", |c| &mut c.hue_sat, Color32::from_rgb(0xdd, 0xdd, 0xdd)),
    ("Hue / hue", |c| &mut c.hue_hue, Color32::from_rgb(0xdd, 0xdd, 0xdd)),
    ("Brightness / saturation", |c| &mut c.lum_sat, Color32::from_rgb(0xdd, 0xdd, 0xdd)),
];
fn curves(a: &mut App, ui: &mut Ui, n: &Node) {
    let id = egui::Id::unique("curve");
    let mut k = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    let flat = k >= 4;
    let start = move || if flat { vec![] } else { vec![(0.0, 0.0), (1.0, 1.0)] };
    ui.horizontal(|ui| {
        let l: Vec<_> = CURVES.iter().enumerate().map(|(i, c)| (i, c.0.to_string())).collect();
        if let Some(v) = choose(ui, "curves", &k, &l, (ui.available_width() - 70.0).max(80.0)) {
            ui.data_mut(|d| d.insert_temp(id, v));
        }
        if little(ui, "Reset") {
            a.node("Reset curve", false, |n| *CURVES[k].1(&mut n.curves) = start());
        }
    });
    k = k.min(6);
    let mut all = n.curves.clone();
    let pts = CURVES[k].1(&mut all).clone();
    let (r, resp) = ui.allocate_exact_size(ui.available_size().max(vec2(60.0, 60.0)), Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(r);
    let wrap = k == 4 || k == 5;
    p.rect_filled(r, 0.0, Color32::from_rgb(0x1a, 0x1a, 0x1a));
    if wrap {
        strip(&p, r.with_min_y(r.bottom() - 8.0), &rainbow());
    } else {
        strip(&p, r.with_min_y(r.bottom() - 5.0), &[Color32::BLACK, Color32::WHITE]);
    }
    let grid = Stroke::new(1.0, Color32::from_gray(0x33));
    for i in 1..4 {
        let q = i as f32 / 4.0;
        p.vline(r.left() + r.width() * q, r.y_range(), grid);
        p.hline(r.x_range(), r.top() + r.height() * q, grid);
    }
    let at = |x: f64, y: f64| pos2(r.left() + r.width() * x as f32, r.bottom() - r.height() * y as f32);
    let draw = |l: &CurvePts, c: Color32| {
        let f = Curve::new(l, 0.5, wrap);
        let n = (r.width() / 2.0).max(2.0) as usize;
        p.line((0..=n).map(|i| i as f64 / n as f64).map(|x| at(x, f.at(x).clamp(0.0, 1.0))).collect(), Stroke::new(1.6, c));
    };
    if !flat {
        p.line_segment([r.left_bottom(), r.right_top()], grid);
        for (i, c) in CURVES[..4].iter().enumerate().filter(|c| c.0 != k) {
            let _ = i;
            draw(c.1(&mut all), c.2.gamma_multiply(0.28));
        }
    }
    draw(&pts, CURVES[k].2);
    for q in &pts {
        p.circle_filled(at(q.0, q.1), 4.5, MARK);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, format!("Curve: {}", CURVES[k].0)));
    let hold = id.with("hold");
    let held: Option<(usize, CurvePts)> = ui.data(|d| d.get_temp(hold));
    let Some(q) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let (x, y) = (((q.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64, ((r.bottom() - q.y) / r.height()).clamp(0.0, 1.0) as f64);
    let near = pts.iter().position(|p| (at(p.0, p.1) - q).length() < 10.0);
    let set = |a: &mut App, l: CurvePts| a.node("Curve", true, |n| *CURVES[k].1(&mut n.curves) = l.clone());
    let (down, pressed, right, alt) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.secondary_pressed(), i.modifiers.alt));
    if let Some((i, base)) = held {
        if !down {
            ui.data_mut(|d| d.remove::<(usize, CurvePts)>(hold));
            return;
        }
        let mut l = base.clone();
        let lo = if i > 0 { base[i - 1].0 + 0.01 } else { 0.0 };
        let hi = base.get(i + 1).map_or(1.0, |p| p.0 - 0.01);
        l[i] = (x.min(hi).max(lo), y);
        if l != pts {
            set(a, l);
        }
    } else if resp.contains_pointer() && (right || pressed && alt) {
        if let Some(i) = near.filter(|i| flat || *i > 0 && *i < pts.len() - 1) {
            let mut l = pts;
            l.remove(i);
            set(a, l);
        }
    } else if resp.contains_pointer() && pressed {
        let mut l = pts;
        let i = near.unwrap_or_else(|| {
            let i = l.partition_point(|p| p.0 < x);
            l.insert(i, (x, y));
            i
        });
        if near.is_none() {
            set(a, l.clone());
        }
        ui.data_mut(|d| d.insert_temp(hold, (i, l)));
    }
    if !down {
        resp.on_hover_text("Click to add a point. Right-click a point to remove it.");
    }
}

// ---- color selections ------------------------------------------------------------------
fn selections(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, g: &Arc<Grade>, node: &Node) {
    ui.horizontal(|ui| {
        ui.label(bold("Color selections"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(node.secondaries.len() < 4, Button::new(RichText::new("Add").size(12.0)).min_size(vec2(0.0, 19.0))).clicked()
            {
                let n = Secondary { id: uid(), name: format!("Selection {}", node.secondaries.len() + 1), ..Default::default() };
                a.ui.sel_color = Some(n.id.clone());
                a.node("Add color selection", false, |x| x.secondaries.push(n.clone()));
            }
        });
    });
    let Some(s) = node.secondaries.iter().find(|s| Some(&s.id) == a.ui.sel_color.as_ref()).or(node.secondaries.first()) else {
        return empty(ui, "Change one color, such as a sky or skin tone, without touching the rest");
    };
    ui.horizontal(|ui| {
        let l: Vec<(Id, &str)> = node.secondaries.iter().map(|x| (x.id.clone(), x.name.as_str())).collect();
        for (id, n) in l {
            let on = id == s.id;
            if ui.add(Button::new(RichText::new(n).size(12.0)).fill(if on { RAISE2 } else { DEEP })).clicked() {
                a.ui.sel_color = Some(id);
            }
        }
    });
    let up = |a: &mut App, n: &str, f: &dyn Fn(&mut Secondary)| {
        a.node(n, true, |n| n.secondaries.iter_mut().filter(|x| x.id == s.id).for_each(f))
    };
    ScrollArea::vertical().id_salt("selection").auto_shrink([false, false]).show(ui, |ui| {
        buttons(ui, |ui| {
            if little(ui, "Pick from picture") {
                let id = s.id.clone();
                a.grade("Show selection", true, |g| g.show = None);
                a.ui.picking = Some(Arc::new(move |a, _, rgb| {
                    let w = rgb.map(|v| v as f64 / 255.0);
                    let (h, st, l) = hsl(if a.seq().hdr { sdr_to_hlg(w) } else { w });
                    a.node("Pick color range", true, |n| {
                        for x in n.secondaries.iter_mut().filter(|x| x.id == id) {
                            (x.hue, x.hue_w) = (h, 24.0);
                            (x.sat_lo, x.sat_hi) = ((st - 28.0).max(0.0), (st + 40.0).min(100.0));
                            (x.lum_lo, x.lum_hi) = ((l - 32.0).max(0.0), (l + 32.0).min(100.0));
                        }
                    });
                }));
                a.say("Click a color in the picture");
            }
            let on = g.show.as_ref() == Some(&s.id);
            let b =
                Button::new(RichText::new("Show selection").size(12.0)).fill(if on { Color32::from_rgb(0x6d, 0x5d, 0x25) } else { RAISE2 });
            if ui.add(b).clicked() {
                a.grade("Show selection", true, |g| g.show = if on { None } else { Some(s.id.clone()) });
            }
            if let Some(v) = toggle(ui, s.enabled, "") {
                up(a, "Toggle selection", &|x| x.enabled = v);
            }
            if ib_small(ui, "trash", "Delete selection") {
                a.grade("Delete selection", false, |g| {
                    g.nodes.iter_mut().for_each(|n| n.secondaries.retain(|x| x.id != s.id));
                    g.show = None;
                });
            }
        });
        hue_bar(ui);
        macro_rules! v {
            ($l:expr, $k:ident, $s:expr) => {
                if let Some(v) = sld(ui, $l, s.$k, $s) {
                    up(a, $l, &|x| x.$k = v);
                }
            };
        }
        let pct = span(0.0, 100.0);
        v!("Hue", hue, span(0.0, 360.0).def(20.0).unit("°"));
        v!("Hue width", hue_w, span(1.0, 180.0).def(30.0).unit("°"));
        v!("Saturation from", sat_lo, pct.def(15.0));
        v!("Saturation to", sat_hi, pct.def(100.0));
        v!("Brightness from", lum_lo, pct.def(10.0));
        v!("Brightness to", lum_hi, pct.def(95.0));
        v!("Softness", soft, span(0.0, 60.0).def(12.0));
        if let Some(v) = row(ui, "Area", |ui| toggle(ui, s.invert, "Everything else")) {
            up(a, "Invert", &|x| x.invert = v);
        }
        if c.masks.is_empty() {
            note(ui, "To affect only one area, add a mask in the Edit workspace, Masks tab.");
        } else {
            let all: Id = "all".into();
            let now = s.use_mask.then(|| s.mask.clone().unwrap_or(all));
            if let Some((m, _)) = limit_row(a, ui, c, now.as_ref(), false, true) {
                up(a, "Limit to mask", &|x| (x.use_mask, x.mask) = (m.is_some(), m.clone()));
            }
        }
        ui.label(dim("Change it"));
        v!("Hue shift", hue_shift, span(-180.0, 180.0).def(0.0).unit("°"));
        v!("Saturation", saturation, span(0.0, 300.0).def(100.0));
        v!("Exposure", exposure, span(-3.0, 3.0).step(0.01).def(0.0));
        v!("Warmth", temp, span(-100.0, 100.0).def(0.0));
        v!("Contrast", contrast, span(-90.0, 100.0).def(0.0));
    });
}
/// Hue in degrees, then saturation and brightness in percent, measured the way the color tools do.
pub fn hsl([r, g, b]: [f64; 3]) -> (f64, f64, f64) {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d < 1e-5 {
        0.0
    } else if hi == r {
        ((g - b) / d + 6.0) % 6.0
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, d / hi.max(1e-4) * 100.0, (0.2126 * r + 0.7152 * g + 0.0722 * b) * 100.0)
}

// ---- looks ---------------------------------------------------------------------------
static READY: LazyLock<Vec<(String, Arc<Grade>)>> = LazyLock::new(|| {
    let one = |v: &serde_json::Value| Some((v["name"].as_str()?.to_string(), Arc::new(serde_json::from_value(v["grade"].clone()).ok()?)));
    LOOKS.looks.grades.iter().filter_map(one).collect()
});
fn swatch(p: &Painter, r: Rect, g: &Grade) {
    let q = &g.near(None).primary;
    let warm = q.temp.at(0.0) / 100.0;
    let one = |w: &Wheel, l: f32| {
        let m = w.x.hypot(w.y);
        let h = if m > 0.03 {
            w.y.atan2(w.x).to_degrees()
        } else if warm > 0.0 {
            34.0
        } else {
            215.0
        };
        hue_color(h, (((m * 180.0 + warm.abs() * 90.0) * q.saturation.at(0.0) / 100.0).min(70.0) / 100.0) as f32, l)
    };
    strip(p, r, &[one(&q.lift, 0.16), one(&q.gamma, 0.45), one(&q.gain, 0.78)]);
}
pub fn looks(a: &mut App, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(9, 6)).show(ui, |ui| {
            let apply = |a: &mut App, g: &Arc<Grade>| {
                let ids = a.sel_of(TrackKind::Video);
                if ids.is_empty() {
                    return a.say("Select a clip first");
                }
                a.patch("Apply look", &ids, false, |c| c.grade = Some(g.clone()));
            };
            let add = |a: &mut App, ui: &mut Ui, g: &Arc<Grade>| {
                if plain(ui, "Add after the current grade", a.first(Some(TrackKind::Video)).is_some()) {
                    a.grade("Add look", false, |x| x.append(g));
                }
            };
            let card = |ui: &mut Ui, n: &str, g: &Grade| {
                let w = ((ui.available_width().min(ui.max_rect().width()) - 6.0) / 2.0).floor();
                let w = if ui.max_rect().width() > 420.0 {
                    ((ui.max_rect().width() - 12.0) / 3.0).floor()
                } else {
                    w.max(((ui.max_rect().width() - 6.0) / 2.0).floor())
                };
                let (r, resp) = ui.allocate_exact_size(vec2(w, 62.0), Sense::click());
                let hot = resp.hovered() || resp.has_focus();
                ui.painter().rect(r, 3.0, RAISE, Stroke::new(1.0, if hot { MARK } else { Color32::TRANSPARENT }), StrokeKind::Inside);
                swatch(ui.painter(), r.shrink(1.0).with_max_y(r.bottom() - 21.0), g);
                let t = ui.painter().layout_no_wrap(n.into(), FontId::proportional(12.0), INK);
                ui.painter().with_clip_rect(r).galley(pos2(r.left() + 7.0, r.bottom() - 18.0), t, INK);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Look: {n}")));
                resp
            };
            ui.label(dim("Included"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (n, g) in READY.iter() {
                    let r = card(ui, n, g);
                    if r.clicked() {
                        apply(a, g);
                    }
                    r.context_menu(|ui| add(a, ui, g));
                }
            });
            ui.add_space(8.0);
            ui.label(dim("Saved in this project"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for l in a.doc.p.color_presets.clone().iter() {
                    let r = card(ui, &l.name, &l.grade);
                    if r.clicked() {
                        apply(a, &l.grade);
                    }
                    r.context_menu(|ui| {
                        add(a, ui, &l.grade);
                        if plain(ui, "Delete look", true) {
                            a.doc.edit("Delete look", false, |p| p.color_presets.retain(|x| x.id != l.id));
                        }
                    });
                }
            });
            let g = a.first(Some(TrackKind::Video)).and_then(|c| c.grade.clone());
            if ui.add_enabled(g.is_some(), Button::new("Save current grade")).clicked() {
                let g = g.unwrap();
                a.rename("Save look", "My look", move |a, name| {
                    a.doc.edit("Save look", false, |p| p.color_presets.push(ColorPreset { id: uid(), name, grade: g }));
                });
            }
        })
    });
}

// ---- scopes --------------------------------------------------------------------------
#[derive(Clone)]
struct Drawn {
    sig: (u64, u8, usize, usize),
    at: f64,
    tex: egui::TextureHandle,
}
pub fn scopes(a: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    let mid = all.center();
    // One above the other, or side by side when there is more width than height.
    let two = if all.width() > all.height() * 1.4 {
        [all.with_max_x(mid.x - 2.0), all.with_min_x(mid.x + 2.0)]
    } else {
        [all.with_max_y(mid.y - 2.0), all.with_min_y(mid.y + 2.0)]
    };
    ui.painter().rect_filled(all, 0.0, LINE);
    for (i, r) in two.into_iter().enumerate() {
        super::shell::pane(ui, r, PANEL, 0.0, &format!("scope{i}"), |ui| {
            Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
                let l = options(&[(0u8, "Waveform"), (1, "RGB parade"), (2, "Vectorscope"), (3, "Histogram")]);
                if let Some(v) = choose(ui, ("scope", i), &a.prefs.scopes[i], &l, ui.available_width() - 10.0) {
                    a.prefs.scopes[i] = v;
                    a.prefs.save();
                }
            });
            let s = a.program.sample();
            scope(ui, i, a.prefs.scopes[i], s.as_deref());
        });
    }
}
const M: usize = 13;
fn scope(ui: &mut Ui, i: usize, kind: u8, s: Option<&Sample>) {
    let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(0x16, 0x16, 0x16));
    let (w, h) = (r.width() as usize, r.height() as usize);
    let Some(s) = s.filter(|_| w > 40 && h > 40) else { return };
    let id = egui::Id::unique(("scope picture", i));
    let old: Option<Drawn> = ui.data(|d| d.get_temp(id));
    let (sig, now) = ((s.n, kind, w, h), ui.input(|i| i.time));
    let d = match old {
        Some(d) if d.sig == sig => d,
        // Not more often than an eye can follow.
        Some(d) if now - d.at < 0.07 => {
            ui.ctx().request_repaint_after_secs(0.08);
            d
        }
        old => {
            let img = egui::ColorImage::new([w, h], trace(kind, s, w, h));
            let tex = match old {
                Some(mut d) => {
                    d.tex.set(img, egui::TextureOptions::LINEAR);
                    d.tex
                }
                None => ui.ctx().load_texture("scope", img, egui::TextureOptions::LINEAR),
            };
            let d = Drawn { sig, at: now, tex };
            ui.data_mut(|m| m.insert_temp(id, d.clone()));
            d
        }
    };
    let p = ui.painter().with_clip_rect(r);
    p.image(d.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    let (l, ink, font) = (Stroke::new(1.0, Color32::from_white_alpha(33)), Color32::from_gray(0x8a), FontId::proportional(10.0));
    if kind == 2 {
        let q = r.width().min(r.height()) / 2.0 - M as f32;
        let c = r.center();
        p.circle_stroke(c, q, l);
        p.hline(c.x - q..=c.x + q, c.y, l);
        p.vline(c.x, c.y - q..=c.y + q, l);
        // Skin of every color lies near this line.
        p.line_segment([c, c + vec2(-0.55, -0.78) * q], l);
        for (n, rgb) in [
            ("R", [1.0, 0.0, 0.0]),
            ("Y", [1.0, 1.0, 0.0]),
            ("G", [0.0, 1.0, 0.0]),
            ("C", [0.0, 1.0, 1.0]),
            ("B", [0.0, 0.0, 1.0]),
            ("M", [1.0, 0.0, 1.0f32]),
        ] {
            let (u, v) = uv(rgb);
            let at = c + vec2(u, -v) * 0.75 * 2.0 * q;
            p.rect_stroke(Rect::from_center_size(at, Vec2::splat(8.0)), 0.0, l, StrokeKind::Middle);
            p.text(at + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, n, font.clone(), ink);
        }
    } else if kind != 3 {
        for v in [0, 25, 50, 75, 100] {
            let y = r.top() + M as f32 + (1.0 - v as f32 / 100.0) * (r.height() - 2.0 * M as f32);
            p.hline(r.x_range(), y, l);
            p.text(pos2(r.left() + 2.0, y - 1.0), Align2::LEFT_BOTTOM, v.to_string(), font.clone(), ink);
        }
    }
}
fn uv([r, g, b]: [f32; 3]) -> (f32, f32) {
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    ((b - y) / 1.8556, (r - y) / 1.5748)
}
fn trace(kind: u8, s: &Sample, w: usize, h: usize) -> Vec<Color32> {
    let mut px = vec![[22u16; 3]; w * h];
    let hh = (h - 2 * M) as f32;
    let mut add = |x: f32, y: f32, c: [f32; 3]| {
        if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
            let q = &mut px[y as usize * w + x as usize];
            (0..3).for_each(|i| q[i] = q[i].saturating_add(c[i] as u16));
        }
    };
    let (sw, l) = (s.w as usize, s.rgba.as_chunks::<4>().0);
    // The brightness was chosen for a small picture of 256 by 144.
    let k = 256.0 * 144.0 / l.len().max(1) as f32;
    let y = |v: f32| M as f32 + hh - v / 255.0 * hh;
    match kind {
        0 => {
            let sc = w as f32 / sw as f32;
            let n = sc.ceil().max(1.0) as usize;
            let v = (46.0 / n as f32 + 10.0) * k;
            for (i, c) in l.iter().enumerate() {
                let g = 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
                (0..n).for_each(|q| add((i % sw) as f32 * sc + q as f32, y(g), [v * 0.8, v, v * 0.8]));
            }
        }
        1 => {
            let w3 = (w as f32 - 8.0) / 3.0;
            let n = (w3 / sw as f32).ceil().max(1.0) as usize;
            for ch in 0..3 {
                let mut c = [10.0 * k; 3];
                c[ch] = if ch == 2 { 78.0 } else { 60.0 } * k;
                for (i, p) in l.iter().enumerate() {
                    let x = ch as f32 * (w3 + 4.0) + (i % sw) as f32 * w3 / sw as f32;
                    (0..n).for_each(|q| add(x + q as f32, y(p[ch] as f32), c));
                }
            }
        }
        2 => {
            let r = w.min(h) as f32 / 2.0 - M as f32;
            for p in l {
                let c = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
                let (u, v) = uv(c);
                add(w as f32 / 2.0 + u * 2.0 * r, h as f32 / 2.0 - v * 2.0 * r, c.map(|c| (14.0 + c * 50.0) * k));
            }
        }
        _ => {
            let mut n = [[0f32; 256]; 3];
            for p in l {
                (0..3).for_each(|i| n[i][p[i] as usize] += 1.0);
            }
            let top = n.iter().flat_map(|q| &q[2..254]).fold(1f32, |a, b| a.max(*b));
            for x in 0..w {
                let b = (x * 256 / w).min(255);
                for (i, n) in n.iter().enumerate() {
                    let mut c = [8.0; 3];
                    c[i] = [120.0, 110.0, 140.0][i];
                    let t = (n[b] / top).min(1.0).sqrt() * hh;
                    (0..t as usize).for_each(|j| add(x as f32, M as f32 + hh - j as f32, c));
                }
            }
        }
    }
    px.into_iter().map(|c| Color32::from_rgb(c[0].min(255) as u8, c[1].min(255) as u8, c[2].min(255) as u8)).collect()
}
