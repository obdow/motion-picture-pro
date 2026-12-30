//! The panel on the right: every setting of the selected clip or transition, and the keyframe graph.
use super::masks::limit_row;
use super::pre::*;
use crate::anim::{self, Part};
use crate::looks::{self, LOOKS, PDef, PKind};
use crate::ops::{Limits, RAMPS, linked};

/// The setting `$k` in the part `$of` of a clip, with keyframes.
macro_rules! anim {
    ($a:expr, $ui:expr, $c:expr, $l:expr, $of:ident . $k:ident, $s:expr) => {
        prow($a, $ui, $c, $l, &$c.$of.$k, $s, path(|c| Some(&mut c.$of.$k)))
    };
}
/// Changes a plain setting of the selected clips.
macro_rules! put {
    ($a:expr, $n:expr, $e:expr, |$c:ident, $v:ident| $set:expr) => {
        if let Some($v) = $e {
            $a.tune($n, |$c| $set);
        }
    };
}
pub fn buttons(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        f(ui)
    });
    ui.add_space(3.0);
}
pub fn little(ui: &mut Ui, t: &str) -> bool {
    little_if(ui, true, t)
}
pub fn little_if(ui: &mut Ui, on: bool, t: &str) -> bool {
    ui.add_enabled(on, Button::new(RichText::new(t).size(12.0)).min_size(vec2(0.0, 19.0)).wrap_mode(egui::TextWrapMode::Extend)).clicked()
}
pub fn show(a: &mut App, ui: &mut Ui) {
    let s = a.seq().clone();
    if let Some(id) = a.ui.sel_trans.clone()
        && let Some((t, x)) = s.tracks.iter().find_map(|t| Some((t.clone(), t.transitions.iter().find(|x| x.id == id)?.clone())))
    {
        return trans(a, ui, &t, &x);
    }
    let (v, snd) = (a.first(Some(TrackKind::Video)), a.first(Some(TrackKind::Audio)));
    let cap = a.first(Some(TrackKind::Caption));
    let Some(c) = v.clone().or(snd.clone()).or(cap.clone()) else {
        return empty(ui, "Select a clip to see its settings");
    };
    Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let n = a.ui.sel.len();
            let w = ui.available_width() - if n > 1 { 78.0 } else { 0.0 };
            if let Some(t) = text(ui, "clip name", &c.name, w - 8.0) {
                a.patch("Rename", &[c.id.clone()], true, |q| q.name = t.clone());
            }
            if n > 1 {
                ui.label(dim(format!("{n} selected")));
            }
        });
    });
    if v.is_none() && snd.is_none() {
        empty(ui, "Edit captions in the Captions workspace");
        ui.vertical_centered(|ui| {
            if ui.button("Open captions").clicked() {
                a.ui.workspace = Workspace::Captions;
            }
        });
        return;
    }
    let mut tabs = vec![];
    if let Some(v) = &v {
        tabs.push((Tab::Video, "Video"));
        match v.kind {
            ClipKind::Text => tabs.push((Tab::Text, "Text")),
            ClipKind::Shape => tabs.push((Tab::Text, "Shape")),
            _ => {}
        }
        tabs.extend([(Tab::Effects, "Effects"), (Tab::Masks, "Masks")]);
    }
    if snd.is_some() {
        tabs.push((Tab::Audio, "Audio"));
    }
    if c.kind == ClipKind::Media {
        tabs.push((Tab::Speed, "Speed"));
    }
    if !tabs.iter().any(|t| t.0 == a.ui.tab) {
        a.ui.tab = tabs[0].0;
    }
    tab_bar(ui, &mut a.ui.tab, &tabs);
    let tab = a.ui.tab;
    if tab != Tab::Masks {
        a.leave_masks();
    }
    let room = ui.available_height();
    ScrollArea::vertical().id_salt(("inspector", tab as u8)).max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(
        ui,
        |ui| {
            Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| match (tab, &v, &snd) {
                (Tab::Video, Some(v), _) => video(a, ui, v),
                (Tab::Text, Some(v), _) if v.kind == ClipKind::Text => title(a, ui, v),
                (Tab::Text, Some(v), _) => shape(a, ui, v),
                (Tab::Effects, Some(v), _) => effects(a, ui, v),
                (Tab::Masks, Some(v), _) => super::masks::panel(a, ui, v),
                (Tab::Audio, _, Some(s)) => super::sound::clip(a, ui, s),
                _ => speed(a, ui, &c),
            });
        },
    );
}
pub fn tab_bar<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, l: &[(T, &str)]) {
    let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 29.0));
    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(0x21, 0x21, 0x21));
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    ui.scope_builder(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (k, t) in l {
            let on = k == now;
            let g = ui.painter().layout_no_wrap((*t).into(), FontId::proportional(13.0), Color32::PLACEHOLDER);
            let (b, resp) = ui.allocate_exact_size(vec2(g.size().x + 15.0, 29.0), Sense::click());
            let col = if on {
                Color32::WHITE
            } else if resp.hovered() {
                INK
            } else {
                DIM
            };
            ui.painter().galley(b.center() - g.size() / 2.0, g, col);
            if on {
                ui.painter().rect_filled(b.with_min_y(b.bottom() - 2.0), 0.0, MARK);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(b.shrink(1.0), 2.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
            }
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *t));
            if resp.clicked() {
                *now = *k;
            }
        }
    });
}

// ---- video ---------------------------------------------------------------------------
pub const BLENDS: [&str; 18] = [
    "Normal",
    "Multiply",
    "Screen",
    "Overlay",
    "Darken",
    "Lighten",
    "Color dodge",
    "Color burn",
    "Hard light",
    "Soft light",
    "Difference",
    "Exclusion",
    "Add",
    "Subtract",
    "Hue",
    "Saturation",
    "Color",
    "Luminosity",
];
fn video(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let (w, h) = (a.seq().width as f64, a.seq().height as f64);
    let layer = c.kind == ClipKind::Adjustment;
    if !layer {
        let reset = |a: &mut App, ui: &mut Ui| {
            if ib_small(ui, "reset", "Reset transform") {
                let ids = a.ui.sel.clone();
                a.patch("Reset transform", &ids, false, |c| c.tf = Transform { opacity: c.tf.opacity.clone(), ..Default::default() });
            }
        };
        section(a, ui, "Transform", reset, |a, ui| {
            let pct = |lo, hi| span(lo, hi).step(0.1).unit("%");
            let deg = |v: f64| span(-v, v).step(0.1).def(0.0).unit("°");
            anim!(a, ui, c, "Position X", tf.x, span(-w, w).def(0.0).unit("px"));
            anim!(a, ui, c, "Position Y", tf.y, span(-h, h).def(0.0).unit("px"));
            anim!(a, ui, c, "Scale", tf.scale, pct(1.0, 400.0).def(100.0));
            anim!(a, ui, c, "Width", tf.scale_x, pct(1.0, 400.0).def(100.0));
            anim!(a, ui, c, "Height", tf.scale_y, pct(1.0, 400.0).def(100.0));
            anim!(a, ui, c, "Rotation", tf.rotation, deg(180.0));
            anim!(a, ui, c, "Tilt X", tf.tilt_x, deg(80.0));
            anim!(a, ui, c, "Tilt Y", tf.tilt_y, deg(80.0));
            anim!(a, ui, c, "Pivot X", tf.anchor_x, span(-w, w).def(0.0).unit("px"));
            anim!(a, ui, c, "Pivot Y", tf.anchor_y, span(-h, h).def(0.0).unit("px"));
            if c.kind == ClipKind::Media {
                let l = [(Fit::Fit, "Fit"), (Fit::Fill, "Fill"), (Fit::Stretch, "Stretch"), (Fit::Native, "1:1")];
                put!(a, "Fit", row(ui, "Fit", |ui| seg(ui, c.fit, &l)), |c, v| c.fit = v);
            }
            let (x, y) = row(ui, "Flip", |ui| (toggle(ui, c.tf.flip_h, "Horizontal"), toggle(ui, c.tf.flip_v, "Vertical")));
            put!(a, "Flip", x, |c, v| c.tf.flip_h = v);
            put!(a, "Flip", y, |c, v| c.tf.flip_v = v);
            put!(a, "Motion blur", sld(ui, "Motion blur", c.tf.motion_blur, span(0.0, 200.0).def(0.0).unit("%")), |c, v| c
                .tf
                .motion_blur =
                v);
        });
        section(a, ui, "Movements", |_, _| (), |a, ui| movements(a, ui, c));
    }
    section(
        a,
        ui,
        "Blending",
        |_, _| (),
        |a, ui| {
            anim!(a, ui, c, "Opacity", tf.opacity, span(0.0, 100.0).def(100.0).unit("%"));
            if !layer {
                let l: Vec<_> = Blend::ALL.iter().zip(BLENDS).map(|(b, n)| (*b, n.to_string())).collect();
                put!(a, "Blend mode", row(ui, "Blend mode", |ui| choose(ui, "blend", &c.blend, &l, 0.0)), |c, v| c.blend = v);
            }
        },
    );
    if !layer && c.kind != ClipKind::Text {
        let drag = |a: &mut App, ui: &mut Ui| {
            if link(ui, "Drag in viewer").clicked() {
                a.ui.overlay = if a.ui.overlay == Overlay::Crop { Overlay::Transform } else { Overlay::Crop };
            }
        };
        section(a, ui, "Crop", drag, |a, ui| {
            let s = span(0.0, 100.0).step(0.1).def(0.0).unit("%");
            anim!(a, ui, c, "Left", tf.crop_l, s);
            anim!(a, ui, c, "Top", tf.crop_t, s);
            anim!(a, ui, c, "Right", tf.crop_r, s);
            anim!(a, ui, c, "Bottom", tf.crop_b, s);
            anim!(a, ui, c, "Round corners", tf.radius, span(0.0, 540.0).def(0.0));
        });
    }
    if c.kind == ClipKind::Solid {
        section(
            a,
            ui,
            "Color",
            |_, _| (),
            |a, ui| {
                let v = row(ui, "Fill", |ui| color(ui, c.color.as_deref().unwrap_or("#000000")));
                put!(a, "Color", v, |c, v| c.color = Some(v.clone()));
            },
        );
    }
    if c.kind == ClipKind::Media {
        cutout(a, ui, c);
    }
    section(
        a,
        ui,
        "Color grade",
        |_, _| (),
        |a, ui| {
            buttons(ui, |ui| {
                if ui.button(if c.grade.is_some() { "Open color controls" } else { "Grade this clip" }).clicked() {
                    a.ensure_grade();
                    a.workspace(Workspace::Color);
                }
                if let Some(g) = &c.grade {
                    put!(a, "Toggle grade", toggle(ui, g.enabled, "On"), |c, v| if let Some(g) = &mut c.grade {
                        Arc::make_mut(g).enabled = v
                    });
                }
            });
        },
    );
}
pub fn ib_small(ui: &mut Ui, icon: &'static str, hint: &str) -> bool {
    icon_button(ui, Ib { icon, hint: hint.into(), on: false, enabled: true, size: 11.0 }).clicked()
}
/// Finished movements for a clip: for its start, its end, and the time between.
fn movements(a: &mut App, ui: &mut Ui, c: &Clip) {
    let id = ui.scope_id().with("movements");
    let (mut part, mut long): (Part, f64) = ui.data(|d| d.get_temp(id)).unwrap_or((Part::In, 0.5));
    if let Some(v) = seg(ui, part, &[(Part::In, "At the start"), (Part::While, "All the time"), (Part::Out, "At the end")]) {
        part = v;
    }
    ui.add_space(5.0);
    if part != Part::While
        && let Some(v) = sld(ui, "Length", long, span(0.1, 3.0).step(0.05).def(0.5).unit("s"))
    {
        long = v;
    }
    ui.data_mut(|d| d.insert_temp(id, (part, long)));
    let l: Vec<(&str, &str)> = match part {
        Part::In => anim::ENTER.to_vec(),
        Part::Out => anim::ENTER.iter().zip(anim::LEAVE).map(|(e, n)| (e.0, n)).collect(),
        Part::While => anim::DURING.to_vec(),
    };
    let (w, h, fps) = (a.seq().width as f64, a.seq().height as f64, a.fps());
    let ids = a.ui.sel.clone();
    let room = ui.available_width();
    let n = ((room + 6.0) / 92.0).floor().max(2.0);
    let size = vec2(((room - 6.0 * (n - 1.0)) / n).floor(), 66.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for row in l.chunks(n as usize) {
            ui.horizontal(|ui| {
                for (k, name) in row {
                    if card(ui, part, k, name, size) {
                        a.patch(name, &ids, false, |c| c.add_move(part, k, long * fps, fps, w, h));
                    }
                }
            });
        }
    });
    ui.add_space(6.0);
    let on = [&c.tf.x, &c.tf.y, &c.tf.scale, &c.tf.rotation, &c.tf.tilt_y, &c.tf.opacity].iter().any(|p| p.animated());
    buttons(ui, |ui| {
        if ui.button("Draw path…").on_hover_text("Draw the way of the clip in the picture").clicked() {
            a.ui.overlay = Overlay::Path;
        }
        let t = match part {
            Part::In => "Remove at the start",
            Part::Out => "Remove at the end",
            Part::While => "Remove all",
        };
        if ui.add_enabled(on, Button::new(t)).clicked() {
            a.patch("Remove movement", &ids, false, |c| c.clear_moves(part, long * fps));
        }
    });
}
/// A movement that shows itself while the mouse is on it.
fn card(ui: &mut Ui, part: Part, k: &str, name: &str, size: Vec2) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let on = resp.hovered();
    ui.painter().rect_filled(r, 4.0, if on { RAISE2 } else { RAISE });
    let stage = Rect::from_min_max(r.min + vec2(4.0, 4.0), pos2(r.right() - 4.0, r.bottom() - 19.0));
    let p = ui.painter().with_clip_rect(stage.intersect(ui.clip_rect()));
    p.rect_filled(stage, 2.0, Color32::from_gray(0x1a));
    // A small clip gets the real movement.
    let (w, h) = (160.0, 90.0);
    let mut c = Clip::new(ClipKind::Text, 0, 60);
    c.add_move(part, k, 26.0, 30.0, w, h);
    let start: Option<f64> = ui.data(|d| d.get_temp(resp.id));
    let now = ui.input(|i| i.time);
    let f = if on {
        let t0 = start.unwrap_or(now);
        ui.data_mut(|d| d.insert_temp(resp.id, t0));
        ui.ctx().request_repaint();
        let t = (now - t0) * 30.0;
        match part {
            Part::In => (t % 45.0).min(30.0),
            Part::Out => 30.0 + (t % 45.0).min(30.0),
            Part::While => t % 60.0,
        }
    } else {
        ui.data_mut(|d| d.remove::<f64>(resp.id));
        match part {
            Part::In => 8.0,
            Part::Out => 45.0,
            Part::While => 50.0,
        }
    };
    let draw = |f: f64, alpha: f32| {
        let t = &c.tf;
        let q = t.pos(f);
        let s = t.scale.at(f) / 100.0;
        let (sn, cs) = t.rotation.at(f).to_radians().sin_cos();
        let (bw, bh) = (34.0 * s * t.tilt_y.at(f).to_radians().cos(), 22.0 * s);
        let u = (stage.width() as f64 / w).min(stage.height() as f64 / h);
        let l = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let (x, y) = (x * bw, y * bh);
            stage.center() + vec2(((x * cs - y * sn + q[0]) * u) as f32, ((x * sn + y * cs + q[1]) * u) as f32)
        });
        let a = (t.opacity.at(f) as f32 / 100.0).clamp(0.0, 1.0) * alpha;
        p.add(Shape::convex_polygon(l.to_vec(), MARK.gamma_multiply(a), Stroke::NONE));
    };
    if !on {
        // Where it comes from or goes to.
        [0.25, 0.5].iter().zip([0.18, 0.3]).for_each(|(s, a)| {
            draw(if part == Part::Out { 60.0 - 15.0 * s } else { f * s * 2.0 }, a);
        });
    }
    draw(f, 1.0);
    let ink = if on { Color32::WHITE } else { INK };
    let mut font = FontId::proportional(11.0);
    let mut g = ui.painter().layout_no_wrap(name.into(), font.clone(), ink);
    if g.size().x > r.width() - 4.0 {
        font.size = 9.5;
        g = ui.painter().layout_no_wrap(name.into(), font, ink);
    }
    ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 10.0 - g.size().y / 2.0), g, ink);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
    }
    resp.clicked()
}
/// Progress of a background task, with a way to stop it.
pub fn progress(ui: &mut Ui, t: &crate::work::Task) {
    let p = t.progress();
    ui.horizontal(|ui| {
        super::shell::bar(
            ui,
            &format!("{}, {:.0}%", t.label.split(" in ").next().unwrap_or(""), p * 100.0),
            p,
            ui.available_width() - 60.0,
        );
        if link(ui, "Cancel").clicked() {
            t.stop();
        }
    });
}
fn cutout(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(m) = a.doc.p.media_of(c).filter(|m| m.kind == MediaKind::Video && !m.path.is_empty()).cloned() else { return };
    let mut probe = (**c).clone();
    probe.matte = Some(Matte::default());
    let ok = a.doc.p.matte_at(&probe, &m, c.src_in + 0.05).is_some();
    let on = c.matte.as_ref().filter(|_| ok).map(|q| q.on);
    let right = move |a: &mut App, ui: &mut Ui| {
        if let Some(on) = on {
            put!(a, "Background", toggle(ui, on, ""), |c, v| if let Some(q) = &mut c.matte {
                q.on = v
            });
        }
    };
    section(a, ui, "Background", right, |a, ui| {
        let job = a.work.list.iter().find(|t| t.kind == "matte" && t.media.as_ref() == Some(&m.id)).cloned();
        if let Some(t) = job {
            return progress(ui, &t);
        }
        let Some(q) = c.matte.as_ref().filter(|_| ok) else {
            if ui.button("Remove background…").clicked() {
                a.ui.dialog = Some(Dialog::Matte { id: c.id.clone(), best: false });
            }
            if c.matte.is_some() {
                note(ui, "This part of the clip has not been processed yet.");
            }
            return;
        };
        let l =
            options(&[(MatteMode::Remove, "Person only"), (MatteMode::Blur, "Blurred background"), (MatteMode::Person, "Background only")]);
        let m = |c: &mut Clip, f: &dyn Fn(&mut Matte)| c.matte.as_mut().into_iter().for_each(f);
        put!(a, "Background mode", row(ui, "Show", |ui| choose(ui, "matte", &q.mode, &l, 0.0)), |c, v| m(c, &|q| q.mode = v));
        if q.mode == MatteMode::Blur {
            put!(a, "Background blur", sld(ui, "Blur", q.blur, span(2.0, 150.0).def(40.0)), |c, v| m(c, &|q| q.blur = v));
        }
        put!(a, "Trim edge", sld(ui, "Trim edge", q.edge, span(-10.0, 10.0).step(0.1).def(0.0)), |c, v| m(c, &|q| q.edge = v));
        put!(a, "Edge softness", sld(ui, "Edge softness", q.feather, span(0.0, 100.0).def(60.0)), |c, v| m(c, &|q| q.feather = v));
    });
}

// ---- effects -------------------------------------------------------------------------
fn effects(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    if c.effects.is_empty() {
        return empty(ui, "No effects yet.\nAdd one from the Effects tab on the left.");
    }
    let mut tops = vec![];
    let mut dropped: Option<(usize, f32)> = None;
    let one = [c.id.clone()];
    for (i, e) in c.effects.iter().enumerate() {
        tops.push(ui.cursor().top());
        let Some(d) = looks::effect(&e.kind) else { continue };
        let change = |a: &mut App, n: &str, merge: bool, f: &dyn Fn(&mut Effect)| {
            a.patch(n, &one, merge, |c| c.effects.iter_mut().filter(|x| x.id == e.id).for_each(f))
        };
        let right = |a: &mut App, ui: &mut Ui| {
            if ib_small(ui, "trash", "Remove effect") {
                a.patch("Remove effect", &one, false, |c| c.effects.retain(|x| x.id != e.id));
            }
            if ib_small(ui, "reset", "Reset") {
                change(a, "Reset effect", false, &|x| x.params = looks::new_effect(&x.kind).params);
            }
            if let Some(v) = toggle(ui, e.enabled, "") {
                change(a, "Toggle effect", false, &|x| x.enabled = v);
            }
            if c.effects.len() > 1 {
                let (r, resp) = ui.allocate_exact_size(vec2(18.0, 19.0), Sense::drag());
                paint_icon(ui, "dots", r.center(), 11.0, if resp.hovered() || resp.dragged() { Color32::WHITE } else { DIM });
                if resp.drag_stopped() {
                    dropped = ui.input(|k| k.pointer.latest_pos()).map(|p| (i, p.y));
                }
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Drag to reorder"));
                resp.on_hover_cursor(CursorIcon::Grab).on_hover_text("Drag to reorder");
            }
        };
        ui.push_id(&e.id, |ui| {
            section(a, ui, &d.name, right, |a, ui| {
                for p in &d.params {
                    param(a, ui, c, e, p);
                }
                if let Some((v, inv)) = limit_row(a, ui, c, e.mask.as_ref(), e.mask_invert, false) {
                    change(a, "Limit effect", true, &|x| (x.mask, x.mask_invert) = (v.clone(), inv));
                }
            })
        });
    }
    if let Some((from, y)) = dropped {
        let to = tops.iter().filter(|t| **t <= y).count().max(1) - 1;
        if to != from {
            a.patch("Reorder effects", &one, false, |c| {
                let e = c.effects.remove(from);
                c.effects.insert(to, e);
            });
        }
    }
}
fn param(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect, p: &PDef) {
    let v = e.params.get(&p.k).cloned().unwrap_or_else(|| p.usual());
    let (id, k) = (e.id.clone(), p.k.clone());
    let one = [c.id.clone()];
    let set = |a: &mut App, v: Value| {
        a.patch(&p.label, &one, true, |c| {
            c.effects.iter_mut().filter(|x| x.id == id).for_each(|x| _ = x.params.insert(k.clone(), v.clone()))
        })
    };
    match p.kind {
        PKind::Num => {
            let usual = p.usual();
            let now = if let Value::P(n) = &v { n.clone() } else { Param::default() };
            let s = Span { min: p.min, max: p.max, step: p.step, def: usual_num(p), unit: &p.unit, log: false };
            let at = path(move |c| {
                let e = c.effects.iter_mut().find(|x| x.id == id)?;
                match e.params.entry(k.clone()).or_insert_with(|| usual.clone()) {
                    Value::P(p) => Some(p),
                    _ => None,
                }
            });
            prow(a, ui, c, &p.label, &now, s, at);
        }
        PKind::Color => row(ui, &p.label, |ui| {
            let now = if let Value::Text(t) = &v { t.as_str() } else { "#000000" };
            if let Some(v) = color(ui, now) {
                set(a, Value::Text(v));
            }
            if e.kind == "chroma" && little(ui, "Pick") {
                pick_key(a, c, e);
            }
        }),
        PKind::Bool => {
            let on = value_num(&v) > 0.5;
            if let Some(v) = row(ui, &p.label, |ui| toggle(ui, on, "")) {
                set(a, Value::Bool(v));
            }
        }
        PKind::Select => {
            let l: Vec<_> = p.opts.iter().enumerate().map(|(i, o)| (i, o.clone())).collect();
            if let Some(v) = row(ui, &p.label, |ui| choose(ui, (&e.id, &p.k), &(value_num(&v) as usize), &l, 0.0)) {
                set(a, Value::P((v as f64).into()));
            }
        }
    }
}
fn usual_num(p: &PDef) -> Option<f64> {
    if let looks::Def::Num(n) = p.def { Some(n) } else { None }
}
fn value_num(v: &Value) -> f64 {
    match v {
        Value::P(p) => p.at(0.0),
        Value::Bool(b) => *b as u8 as f64,
        Value::Text(t) => t.parse().unwrap_or(0.0),
    }
}
/// The key color comes from the picture without the key, so the effect is off while waiting for the click.
fn pick_key(a: &mut App, c: &Arc<Clip>, e: &Effect) {
    let (clip, id) = (c.id.clone(), e.id.clone());
    let turn = move |a: &mut App, on: bool, color: Option<String>| {
        a.patch("Pick color", &[clip.clone()], true, |c| {
            for x in c.effects.iter_mut().filter(|x| x.id == id) {
                x.enabled = on;
                if let Some(v) = &color {
                    x.params.insert("key".into(), Value::Text(v.clone()));
                }
            }
        })
    };
    turn(a, false, None);
    a.ui.picking = Some(Arc::new(move |a, _, [r, g, b]| turn(a, true, Some(format!("#{r:02x}{g:02x}{b:02x}")))));
    a.say("Click the screen color in the picture");
}

// ---- speed ---------------------------------------------------------------------------
fn speed(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let kind = a.doc.p.media_of(c).map(|m| m.kind);
    if kind == Some(MediaKind::Image) {
        return empty(ui, "Still images do not have a speed");
    }
    let both: Vec<Id> = linked(a.seq(), &crate::app::ids(&[c.id.clone()])).into_iter().collect();
    let ripple_id = egui::Id::unique("speed ripple");
    let ripple = ui.data(|d| d.get_temp::<bool>(ripple_id)).unwrap_or(true);
    let ramp = c.speed.animated();
    let now = c.speed.num().unwrap_or(1.0) * 100.0;
    let set = |a: &mut App, v: f64| {
        let lim = Limits::of(&a.doc.p);
        a.tune_seq("Change speed", |s| {
            for id in &both {
                if let Some(q) = s.clip_mut(id).filter(|q| q.speed.animated()) {
                    q.speed = 1.0.into();
                }
                s.set_speed(&lim, id, v / 100.0, ripple);
            }
        });
    };
    let show_graph = |a: &mut App| {
        a.show_graph(Some(Spot::Speed));
    };
    section(
        a,
        ui,
        "Constant speed",
        |_, _| (),
        |a, ui| {
            if ramp {
                note(ui, "This clip uses a speed ramp. Remove it to set one speed.");
            } else if let Some(v) = sld(ui, "Speed", now, span(10.0, 800.0).def(100.0).unit("%").log()) {
                set(a, v);
            }
            buttons(ui, |ui| {
                for v in [25, 50, 100, 150, 200, 400] {
                    if little(ui, &format!("{v}%")) {
                        set(a, v as f64);
                    }
                }
            });
            row(ui, "Length", |ui| ui.label(timecode(c.dur, a.seq().fps)));
            if let Some(v) = row(ui, "Later clips", |ui| toggle(ui, ripple, "Move to make room")) {
                ui.data_mut(|d| d.insert_temp(ripple_id, v));
            }
            if let Some(v) = row(ui, "Direction", |ui| toggle(ui, c.reverse, "Play backwards")) {
                a.patch("Reverse", &both, false, |c| c.reverse = v);
            }
            if let Some(v) = row(ui, "Pitch", |ui| toggle(ui, c.audio.preserve_pitch, "Keep voices natural")) {
                a.patch("Keep pitch", &both, false, |c| c.audio.preserve_pitch = v);
            }
        },
    );
    section(
        a,
        ui,
        "Speed ramp",
        |_, _| (),
        |a, ui| {
            buttons(ui, |ui| {
                for (k, l, _) in RAMPS {
                    if little(ui, l) {
                        let (lim, fps) = (Limits::of(&a.doc.p), a.fps());
                        a.patch("Speed ramp", &both, false, |q| {
                            q.ramp(k);
                            q.dur = q.dur.min(lim.max_dur(q, fps));
                        });
                        show_graph(a);
                    }
                }
            });
            buttons(ui, |ui| {
                if ramp {
                    if ui.button("Edit speed graph").clicked() {
                        show_graph(a);
                    }
                    if ui.button("Remove ramp").clicked() {
                        a.patch("Remove ramp", &both, false, |c| c.speed = 1.0.into());
                    }
                } else if ui.button("Draw your own").clicked() {
                    a.patch("Speed ramp", &both, false, |c| {
                        let v = c.speed.at(0.0);
                        let k = |t: i64| Key { t: t as f64, v, e: Ease::Ease, s: None };
                        c.speed = Param::Keys(Arc::new(vec![k(0), k(c.dur / 2), k(c.dur)]));
                    });
                    show_graph(a);
                }
            });
        },
    );
    if kind == Some(MediaKind::Video) {
        section(
            a,
            ui,
            "Slow motion quality",
            |_, _| (),
            |a, ui| {
                if let Some(v) = row(ui, "In-between", |ui| toggle(ui, c.frame_blend, "Blend neighboring frames")) {
                    a.patch("Frame blending", &both, false, |c| c.frame_blend = v);
                }
                note(
                    ui,
                    "Smooth motion draws new frames between the real ones. It runs in the background and can take several minutes for each clip.",
                );
                if ui.add_enabled(!ramp && now < 100.0, Button::new("Create smooth motion")).clicked() {
                    a.smooth_slow(c.id.clone());
                }
            },
        );
    }
}

// ---- titles and shapes ---------------------------------------------------------------
pub fn font_pick(ui: &mut Ui, now: &str) -> Option<String> {
    let id = egui::Id::unique("families");
    let mut out = None;
    ComboBox::from_id_salt("font").selected_text(now).width(ui.available_width() - 8.0).height(440.0).show_ui(ui, |ui| {
        // The list is long, so it is only made when it is needed.
        let l: Arc<Vec<String>> = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| {
            let own = &LOOKS.looks.fonts;
            let l = Arc::new(crate::fonts::FONTS.families().into_iter().filter(|f| !own.contains(f)).collect::<Vec<_>>());
            ui.data_mut(|d| d.insert_temp(id, l.clone()));
            l
        });
        let mut group = |ui: &mut Ui, t: &str, l: &[String]| {
            ui.label(dim(t).size(11.5));
            for f in l {
                if ui.selectable_label(f == now, f).clicked() {
                    out = Some(f.clone());
                }
            }
        };
        group(ui, "Included", &LOOKS.looks.fonts);
        if !l.is_empty() {
            group(ui, "Installed on this PC", &l);
        }
    });
    out
}
/// Everything about how text looks. Titles and captions share it. `set` stores a change under its name.
pub fn style_rows(a: &mut App, ui: &mut Ui, s: &TextStyle, cap: bool, set: &dyn Fn(&mut App, &str, &dyn Fn(&mut TextStyle))) {
    macro_rules! num {
        ($a:expr, $ui:expr, $l:expr, $k:ident, $s:expr) => {
            if let Some(v) = sld($ui, $l, s.$k, $s) {
                set($a, $l, &|q| q.$k = v);
            }
        };
    }
    macro_rules! tint {
        ($a:expr, $ui:expr, $l:expr, $k:ident) => {
            if let Some(v) = row($ui, $l, |ui| color(ui, &s.$k)) {
                set($a, $l, &|q| q.$k = v.clone());
            }
        };
    }
    section(
        a,
        ui,
        "Type",
        |_, _| (),
        |a, ui| {
            if let Some(v) = row(ui, "Font", |ui| font_pick(ui, &s.font)) {
                set(a, "Font", &|q| q.font = v.clone());
            }
            let w =
                [(300, "Light"), (400, "Regular"), (500, "Medium"), (600, "Semibold"), (700, "Bold"), (800, "Extra bold"), (900, "Black")];
            row(ui, "Weight", |ui| {
                if let Some(v) = choose(ui, "weight", &(s.weight as i32), &options(&w), 100.0) {
                    set(a, "Weight", &|q| q.weight = v as f64);
                }
                if let Some(v) = toggle(ui, s.italic, "Italic") {
                    set(a, "Italic", &|q| q.italic = v);
                }
            });
            if let Some(v) = row(ui, "Underline", |ui| toggle(ui, s.underline, "")) {
                set(a, "Underline", &|q| q.underline = v);
            }
            num!(a, ui, "Size", size, span(8.0, 500.0).def(96.0));
            num!(a, ui, "Letter spacing", tracking, span(-100.0, 500.0).def(0.0));
            num!(a, ui, "Line spacing", leading, span(0.6, 2.5).step(0.01).def(1.15));
            num!(a, ui, "Wrap width", max_width, span(10.0, 100.0).def(85.0).unit("%"));
            let l = [(crate::model::Align::Left, "Left"), (crate::model::Align::Center, "Center"), (crate::model::Align::Right, "Right")];
            if let Some(v) = row(ui, "Align", |ui| seg(ui, s.align, &l)) {
                set(a, "Align", &|q| q.align = v);
            }
            if !cap
                && let Some(v) = row(ui, "Anchor", |ui| {
                    seg(ui, s.valign, &[(VAlign::Top, "Top"), (VAlign::Middle, "Middle"), (VAlign::Bottom, "Bottom")])
                })
            {
                set(a, "Anchor", &|q| q.valign = v);
            }
            if let Some(v) = row(ui, "Capitals", |ui| toggle(ui, s.upper, "All capitals")) {
                set(a, "Capitals", &|q| q.upper = v);
            }
        },
    );
    section(
        a,
        ui,
        "Fill and outline",
        |_, _| (),
        |a, ui| {
            tint!(a, ui, "Color", color);
            if !cap {
                row(ui, "Gradient", |ui| {
                    if let Some(v) = toggle(ui, s.gradient, "") {
                        set(a, "Gradient", &|q| q.gradient = v);
                    }
                    if s.gradient
                        && let Some(v) = color(ui, &s.color2)
                    {
                        set(a, "Gradient", &|q| q.color2 = v.clone());
                    }
                });
            }
            num!(a, ui, "Outline", stroke, span(0.0, 40.0).step(0.5).def(0.0));
            if s.stroke > 0.0 {
                tint!(a, ui, "Outline color", stroke_color);
            }
        },
    );
    section(
        a,
        ui,
        "Shadow",
        |_, _| (),
        |a, ui| {
            num!(a, ui, "Softness", shadow, span(0.0, 100.0).def(0.0));
            if s.shadow > 0.0 {
                tint!(a, ui, "Shadow color", shadow_color);
                num!(a, ui, "Offset X", shadow_x, span(-100.0, 100.0).def(0.0));
                num!(a, ui, "Offset Y", shadow_y, span(-100.0, 100.0).def(4.0));
            }
        },
    );
    section(
        a,
        ui,
        "Background",
        |_, _| (),
        |a, ui| {
            row(ui, "Show", |ui| {
                if let Some(v) = toggle(ui, s.boxed, "") {
                    set(a, "Background", &|q| q.boxed = v);
                }
                if s.boxed
                    && !cap
                    && let Some(v) = toggle(ui, s.box_full, "Full width")
                {
                    set(a, "Background", &|q| q.box_full = v);
                }
            });
            if s.boxed && !cap && !s.box_full {
                if let Some(v) = row(ui, "Shape", |ui| seg(ui, s.box_lines, &[(false, "One box"), (true, "Every line")])) {
                    set(a, "Background", &|q| q.box_lines = v);
                }
            }
            if s.boxed {
                tint!(a, ui, "Box color", box_color);
                num!(a, ui, "Box opacity", box_opacity, span(0.0, 100.0).def(80.0).unit("%"));
                num!(a, ui, "Padding", box_pad, span(0.0, 200.0).def(24.0));
                num!(a, ui, "Corners", box_radius, span(0.0, 100.0).def(8.0));
            }
        },
    );
    if cap {
        return;
    }
    section(
        a,
        ui,
        "Accent line",
        |_, _| (),
        |a, ui| {
            let l =
                options(&[(Bar::None, "None"), (Bar::Left, "Left"), (Bar::Right, "Right"), (Bar::Under, "Below"), (Bar::Over, "Above")]);
            if let Some(v) = row(ui, "Place", |ui| choose(ui, "bar", &s.bar, &l, 0.0)) {
                set(a, "Accent line", &|q| q.bar = v);
            }
            if s.bar != Bar::None {
                tint!(a, ui, "Line color", bar_color);
                num!(a, ui, "Thickness", bar_size, span(1.0, 60.0).def(10.0));
                num!(a, ui, "Distance", bar_gap, span(0.0, 150.0).def(24.0));
            }
        },
    );
}
fn title(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(t) = c.text.as_ref() else { return };
    let mut s = t.text.clone();
    fonts_for(ui.ctx(), &s);
    ui.add_space(2.0);
    let id = std::slice::from_ref(&c.id);
    let e = TextEdit::multiline(&mut s).id_salt("title text").desired_rows(3).desired_width(f32::INFINITY).show(ui);
    if e.response.response.changed() {
        a.patch("Edit text", id, true, |c| c.text.as_mut().into_iter().for_each(|t| t.set_text(&s)));
    }
    if let Some(q) = e.cursor_range.filter(|_| e.response.response.has_focus()) {
        a.ui.typing = None;
        a.ui.letters = Some((c.id.clone(), q.secondary.index.0, q.primary.index.0));
    }
    let letters = a.letters_of(c);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        match &letters {
            Some(r) => {
                let n = r.len();
                ui.label(
                    RichText::new(if n == 1 { "1 letter chosen".into() } else { format!("{n} letters chosen") }).size(12.0).color(MARK),
                );
                if link(ui, "Change whole title").clicked() {
                    a.ui.letters = None;
                }
                let own = t.parts.iter().any(|p| p.from < r.end && p.to > r.start);
                if own && link(ui, "Same as the rest").clicked() {
                    let r = r.clone();
                    a.patch("Plain letters", id, false, |c| c.text.as_mut().into_iter().for_each(|t| t.plain(r.clone())));
                }
            }
            None => _ = ui.label(dim("Select letters to change only them").size(12.0)),
        }
    });
    ui.add_space(4.0);
    let up = |a: &mut App, n: &str, f: &dyn Fn(&mut TextProps)| a.tune(n, |c| c.text.as_mut().into_iter().for_each(f));
    let look = letters.as_ref().map_or_else(|| t.style.clone(), |r| t.style_at(r.start));
    let me = c.id.clone();
    style_rows(a, ui, &look, false, &|a, n, f| {
        a.tune(n, |c| {
            let r = letters.clone().filter(|_| c.id == me);
            c.text.as_mut().into_iter().for_each(|t| t.restyle(r.clone(), f))
        })
    });
    section(
        a,
        ui,
        "Animation",
        |_, _| (),
        |a, ui| {
            use TextAnim::*;
            let l = options(&[
                (None, "None"),
                (Fade, "Fade"),
                (SlideUp, "Slide up"),
                (SlideDown, "Slide down"),
                (SlideLeft, "Slide from right"),
                (Pop, "Pop"),
                (Rise, "Rise from line"),
                (Blur, "Blur"),
                (Spin, "Spin"),
                (Typewriter, "Typewriter"),
                (SlideRight, "Slide from left"),
                (Bounce, "Bounce"),
                (Drop, "Drop"),
                (Grow, "Grow"),
                (Shrink, "Shrink"),
                (Flip, "Flip open"),
                (Wipe, "Wipe"),
                (Spread, "Letters move together"),
            ]);
            if let Some(v) = row(ui, "In", |ui| choose(ui, "anim in", &t.anim_in, &l, 0.0)) {
                up(a, "Animate in", &|t| t.anim_in = v);
            }
            if let Some(v) = row(ui, "Out", |ui| choose(ui, "anim out", &t.anim_out, &l, 0.0)) {
                up(a, "Animate out", &|t| t.anim_out = v);
            }
            if let Some(v) = row(ui, "Move by", |ui| {
                seg(ui, t.anim_unit, &[(Unit::All, "All"), (Unit::Line, "Line"), (Unit::Word, "Word"), (Unit::Char, "Letter")])
            }) {
                up(a, "Animate by", &|t| t.anim_unit = v);
            }
            if let Some(v) = sld(ui, "Length", t.anim_dur, span(1.0, 90.0).def(12.0).unit("fr")) {
                up(a, "Animation length", &|t| t.anim_dur = v);
            }
            if let Some(v) = sld(ui, "Stagger", t.stagger, span(0.0, 30.0).def(2.0).unit("fr")) {
                up(a, "Animation stagger", &|t| t.stagger = v);
            }
            let l = options(&[
                (TextLoop::None, "None"),
                (TextLoop::Wave, "Wave"),
                (TextLoop::Pulse, "Pulse"),
                (TextLoop::Float, "Float"),
                (TextLoop::Swing, "Swing"),
                (TextLoop::Shake, "Shake"),
                (TextLoop::Blink, "Blink"),
            ]);
            if let Some(v) = row(ui, "All the time", |ui| choose(ui, "anim loop", &t.anim_loop, &l, 0.0)) {
                up(a, "Animate all the time", &|t| t.anim_loop = v);
            }
            if t.anim_loop != TextLoop::None
                && let Some(v) = sld(ui, "One round", t.loop_dur, span(4.0, 240.0).def(45.0).unit("fr"))
            {
                up(a, "Animation speed", &|t| t.loop_dur = v);
            }
        },
    );
}
fn shape(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(s) = c.shape.as_ref() else { return };
    let up = |a: &mut App, n: &str, f: &dyn Fn(&mut ShapeProps)| a.tune(n, |c| c.shape.as_mut().into_iter().for_each(f));
    let line = matches!(s.shape, ShapeKind::Line | ShapeKind::Arrow);
    section(
        a,
        ui,
        "Shape",
        |_, _| (),
        |a, ui| {
            use ShapeKind::*;
            let l = options(&[
                (Rect, "Rectangle"),
                (Ellipse, "Ellipse"),
                (Triangle, "Triangle"),
                (Star, "Star"),
                (Line, "Line"),
                (Arrow, "Arrow"),
            ]);
            if let Some(v) = row(ui, "Kind", |ui| choose(ui, "shape", &s.shape, &l, 0.0)) {
                up(a, "Shape", &|s| s.shape = v);
            }
            if let Some(v) = sld(ui, "Width", s.w, span(2.0, 3840.0)) {
                up(a, "Width", &|s| s.w = v);
            }
            if let Some(v) = sld(ui, "Height", s.h, span(2.0, 2160.0)) {
                up(a, "Height", &|s| s.h = v);
            }
            if s.shape == Rect
                && let Some(v) = sld(ui, "Corners", s.radius, span(0.0, 500.0).def(0.0))
            {
                up(a, "Corners", &|s| s.radius = v);
            }
            if !line {
                row(ui, "Fill", |ui| {
                    if let Some(v) = toggle(ui, s.fill_on, "") {
                        up(a, "Fill", &|s| s.fill_on = v);
                    }
                    if let Some(v) = color(ui, &s.fill) {
                        up(a, "Fill", &|s| s.fill = v.clone());
                    }
                });
            }
            if let Some(v) = sld(ui, if line { "Thickness" } else { "Outline" }, s.stroke_w, span(0.0, 100.0).def(0.0)) {
                up(a, "Outline", &|s| s.stroke_w = v);
            }
            if let Some(v) = row(ui, if line { "Color" } else { "Outline color" }, |ui| color(ui, &s.stroke)) {
                up(a, "Outline color", &|s| s.stroke = v.clone());
            }
        },
    );
}

// ---- transitions ---------------------------------------------------------------------
fn trans(a: &mut App, ui: &mut Ui, t: &Arc<Track>, x: &Transition) {
    let fps = a.fps();
    let sound = t.kind == TrackKind::Audio;
    let d = looks::transition(&x.kind);
    let up = |a: &mut App, n: &str, f: &dyn Fn(&mut Transition)| {
        a.tune_seq(n, |s| {
            if let Some(t) = s.tracks.iter_mut().find(|q| q.id == t.id) {
                Arc::make_mut(t).transitions.iter_mut().filter(|q| q.id == x.id).for_each(f);
            }
            s.tidy();
        })
    };
    Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.label(bold(if sound { "Crossfade" } else { &d.name }));
        ui.add_space(4.0);
        section(
            a,
            ui,
            "Transition",
            |_, _| (),
            |a, ui| {
                if let Some(v) = sld(ui, "Length", x.dur as f64 / fps, span(0.05, 5.0).step(0.01).def(0.6).unit("s")) {
                    up(a, "Transition length", &|y| y.dur = ((v * fps).round() as i64).max(2));
                }
                if sound {
                    let l = options(&[("xfade", "Constant power"), ("xgain", "Constant gain")]);
                    if let Some(v) = row(ui, "Curve", |ui| choose(ui, "curve", &x.kind.as_str(), &l, 0.0)) {
                        up(a, "Crossfade curve", &|y| y.kind = v.into());
                    }
                } else {
                    let l: Vec<_> = LOOKS.transitions.iter().map(|t| (t.kind.clone(), t.name.clone())).collect();
                    if let Some(v) = row(ui, "Style", |ui| choose(ui, "style", &d.kind, &l, 0.0)) {
                        up(a, "Transition style", &|y| (y.kind, y.params) = (v.clone(), Default::default()));
                    }
                    for p in &d.params {
                        let v = x.params.get(&p.k).cloned().unwrap_or_else(|| p.usual());
                        let n = value_num(&v);
                        let new = match p.kind {
                            PKind::Num => {
                                let s = Span { min: p.min, max: p.max, step: p.step, def: usual_num(p), unit: &p.unit, log: false };
                                sld(ui, &p.label, n, s).map(|v| Value::P(v.into()))
                            }
                            PKind::Color => {
                                row(ui, &p.label, |ui| color(ui, if let Value::Text(t) = &v { t } else { "#000000" })).map(Value::Text)
                            }
                            PKind::Bool => row(ui, &p.label, |ui| toggle(ui, n > 0.5, "")).map(|v| Value::P((v as u8 as f64).into())),
                            PKind::Select => {
                                let l: Vec<_> = p.opts.iter().enumerate().map(|(i, o)| (i, o.clone())).collect();
                                row(ui, &p.label, |ui| choose(ui, &p.k, &(n as usize), &l, 0.0)).map(|v| Value::P((v as f64).into()))
                            }
                        };
                        if let Some(v) = new {
                            up(a, &p.label, &|y| _ = y.params.insert(p.k.clone(), v.clone()));
                        }
                    }
                }
                buttons(ui, |ui| {
                    if ui.button("Remove").clicked() {
                        a.delete(false);
                    }
                });
            },
        );
    });
}
