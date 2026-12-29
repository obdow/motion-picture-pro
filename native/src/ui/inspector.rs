//! The panel on the right: every setting of the selected clip or transition, and the keyframe graph.
use super::masks::limit_row;
use super::pre::*;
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
        a.ui.graph = None;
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
    let graph = a.ui.graph.clone().filter(|g| {
        let mut q = (*c).clone();
        (g.path.0)(&mut q).is_some_and(|p| p.animated())
    });
    let room = ui.available_height() - if graph.is_some() { 226.0 } else { 0.0 };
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
    if let Some(g) = graph {
        curve(a, ui, &c, &g);
    }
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
            buttons(ui, |ui| {
                if ui.button("Slow zoom").clicked() {
                    a.ken_burns();
                }
                if ui.button("Zoom in on start").clicked() {
                    ready(a, false);
                }
                if ui.button("Fade in and out").clicked() {
                    ready(a, true);
                }
            });
        });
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
/// Finished movements for a clip.
fn ready(a: &mut App, fade: bool) {
    let d = (a.fps() * 0.5).round();
    let ids = a.ui.sel.clone();
    a.patch(if fade { "Fade in and out" } else { "Zoom in" }, &ids, false, |c| {
        let k = |t: f64, v: f64, e| Key { t, v, e };
        let n = c.dur as f64;
        if fade {
            let b = c.tf.opacity.at(0.0);
            c.tf.opacity = Param::Keys(Arc::new(vec![
                k(0.0, 0.0, Ease::Ease),
                k(d, b, Ease::Linear),
                k((d + 1.0).max(n - d), b, Ease::Ease),
                k(n.max(d + 2.0), 0.0, Ease::Linear),
            ]));
        } else {
            let b = c.tf.scale.at(0.0);
            c.tf.scale = Param::Keys(Arc::new(vec![k(0.0, b * 0.8, Ease::Out), k(d, b, Ease::Linear)]));
        }
    });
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
        a.ui.graph = Some(Graph { label: "Speed".into(), path: path(|c| Some(&mut c.speed)) });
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
                        let k = |t: i64| Key { t: t as f64, v, e: Ease::Ease };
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
            if s.boxed {
                tint!(a, ui, "Box color", box_color);
                num!(a, ui, "Box opacity", box_opacity, span(0.0, 100.0).def(80.0).unit("%"));
                num!(a, ui, "Padding", box_pad, span(0.0, 200.0).def(24.0));
                num!(a, ui, "Corners", box_radius, span(0.0, 100.0).def(8.0));
            }
        },
    );
}
fn title(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(t) = c.text.as_ref() else { return };
    let mut s = t.text.clone();
    fonts_for(ui.ctx(), &s);
    ui.add_space(2.0);
    let e = ui.add(TextEdit::multiline(&mut s).id_salt("title text").desired_rows(3).desired_width(f32::INFINITY));
    if e.changed() {
        a.patch("Edit text", &[c.id.clone()], true, |c| c.text.as_mut().into_iter().for_each(|t| t.text = s.clone()));
    }
    ui.add_space(4.0);
    let up = |a: &mut App, n: &str, f: &dyn Fn(&mut TextProps)| a.tune(n, |c| c.text.as_mut().into_iter().for_each(f));
    style_rows(a, ui, &t.style, false, &|a, n, f| up(a, n, &|t| f(&mut t.style)));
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
                (SlideLeft, "Slide sideways"),
                (Pop, "Pop"),
                (Rise, "Rise from line"),
                (Blur, "Blur"),
                (Spin, "Spin"),
                (Typewriter, "Typewriter"),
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

// ---- the graph -----------------------------------------------------------------------
fn bezier(e: Ease) -> Option<[f64; 4]> {
    match e {
        Ease::Hold => None,
        Ease::Linear => Some([0.0, 0.0, 1.0, 1.0]),
        Ease::Ease => Some([0.42, 0.0, 0.58, 1.0]),
        Ease::In => Some([0.42, 0.0, 1.0, 1.0]),
        Ease::Out => Some([0.0, 0.0, 0.58, 1.0]),
        Ease::Curve(b) => Some(b),
    }
}
#[derive(Clone)]
struct Pull {
    /// Which keyframe, and which of its handles.
    key: usize,
    handle: Option<usize>,
    keys: Arc<Vec<Key>>,
    range: (f64, f64),
}
/// Keyframes over the length of a clip, with handles for the curves between them.
fn curve(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, g: &Graph) {
    let mut probe = (**c).clone();
    let Some(Param::Keys(keys)) = (g.path.0)(&mut probe).cloned() else { return };
    let speed = g.label == "Speed";
    let ids: Vec<Id> = if speed { linked(a.seq(), &crate::app::ids(&[c.id.clone()])).into_iter().collect() } else { vec![c.id.clone()] };
    hr(ui);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(bold(&g.label));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ib_small(ui, "x", "Close graph") {
                a.ui.graph = None;
            }
        });
    });
    let id = ui.scope_id().with("graph");
    let sel_id = id.with(&g.label);
    let sel = ui.data(|d| d.get_temp::<usize>(sel_id)).unwrap_or(0).min(keys.len() - 1);
    let mut pull: Option<Pull> = ui.data(|d| d.get_temp(id));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::click_and_drag());
    const PAD: f32 = 14.0;
    let (lo, hi) = pull.as_ref().map_or_else(
        || {
            let (lo, hi) = keys.iter().fold((f64::MAX, f64::MIN), |r, k| (r.0.min(k.v), r.1.max(k.v)));
            let sp = if hi - lo > 1e-9 { hi - lo } else { (hi.abs() * 0.2).max(1.0) };
            (lo - sp * 0.25, hi + sp * 0.25)
        },
        |p| p.range,
    );
    let n = c.dur.max(1) as f64;
    let w = (r.width() - 2.0 * PAD) as f64;
    let h = (r.height() - 2.0 * PAD) as f64;
    let x = |t: f64| r.left() + PAD + (t / n * w) as f32;
    let y = |v: f64| r.bottom() - PAD - ((v - lo) / (hi - lo) * h) as f32;
    let at = |q: Pos2| (((q.x - r.left() - PAD) as f64 / w).clamp(0.0, 1.0) * n, lo + (r.bottom() - PAD - q.y) as f64 / h * (hi - lo));
    let param = Param::Keys(keys.clone());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 0.0, Color32::from_rgb(0x1c, 0x1c, 0x1c));
    for i in 0..5 {
        let y = r.top() + PAD + i as f32 * (h as f32) / 4.0;
        p.hline(r.left() + PAD..=r.right() - PAD, y, Stroke::new(1.0, Color32::from_gray(0x33)));
    }
    p.vline(x((a.playhead() - c.start) as f64), r.y_range(), Stroke::new(1.0, Color32::from_gray(0x77)));
    let line: Vec<Pos2> = (0..=(w as usize)).step_by(2).map(|i| i as f64 / w * n).map(|t| pos2(x(t), y(param.at(t)))).collect();
    p.line(line, Stroke::new(1.5, Color32::from_gray(0xd8)));
    let now = keys[sel];
    let next = keys.get(sel + 1).copied();
    let bz = next.and_then(|_| bezier(now.e));
    let handles: Vec<Pos2> = match (next, bz) {
        (Some(m), Some(b)) => {
            [(0, 1), (2, 3)].map(|(i, j)| pos2(x(now.t + (m.t - now.t) * b[i]), y(now.v + (m.v - now.v) * b[j]))).to_vec()
        }
        _ => vec![],
    };
    if let (Some(m), [h0, h1]) = (next, &handles[..]) {
        let l = Stroke::new(1.0, Color32::from_rgb(0x8f, 0x7a, 0x35));
        p.line_segment([pos2(x(now.t), y(now.v)), *h0], l);
        p.line_segment([pos2(x(m.t), y(m.v)), *h1], l);
        for q in &handles {
            p.circle_filled(*q, 4.0, Color32::from_rgb(0xc9, 0xa9, 0x3b));
        }
    }
    for (i, k) in keys.iter().enumerate() {
        let q = pos2(x(k.t), y(k.v));
        let d = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|v| q + v);
        p.add(Shape::convex_polygon(d.to_vec(), if i == sel { MARK } else { Color32::from_gray(0xe8) }, Stroke::NONE));
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, format!("Graph of {}", g.label)));
    let put = |a: &mut App, label: &str, l: Vec<Key>| {
        a.patch(label, &ids, true, |c| {
            if let Some(p) = (g.path.0)(c).filter(|p| p.animated()) {
                *p = Param::Keys(Arc::new(l.clone()));
            }
        })
    };
    let choose_key = |ui: &Ui, i: usize| ui.data_mut(|d| d.insert_temp(sel_id, i));
    if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some(h) = &pull {
            if ui.input(|i| i.pointer.primary_down()) {
                let (t, v) = at(q);
                let mut l = (*h.keys).clone();
                let k0 = l[h.key];
                if let (Some(j), Some(m), Some(mut b)) = (h.handle, h.keys.get(h.key + 1), bezier(k0.e)) {
                    b[j * 2] = ((t - k0.t) / (m.t - k0.t)).clamp(0.0, 1.0);
                    b[j * 2 + 1] = if m.v == k0.v { 0.0 } else { ((v - k0.v) / (m.v - k0.v)).clamp(-2.0, 3.0) };
                    l[h.key].e = Ease::Curve(b);
                } else {
                    let a0 = if h.key > 0 { l[h.key - 1].t + 1.0 } else { f64::MIN };
                    let b0 = l.get(h.key + 1).map_or(f64::MAX, |k| k.t - 1.0);
                    l[h.key].t = t.round().max(a0).min(b0);
                    if !shift {
                        l[h.key].v = if speed { v.clamp(0.05, 20.0) } else { v };
                    }
                }
                a.doc.live(|p| {
                    for id in &ids {
                        if let Some(p) = p.seq_mut().clip_mut(id).and_then(|c| (g.path.0)(c)).filter(|p| p.animated()) {
                            *p = Param::Keys(Arc::new(l.clone()));
                        }
                    }
                });
            } else {
                a.doc.commit();
                pull = None;
            }
        } else if resp.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
            let handle = handles.iter().position(|h| (*h - q).length() < 8.0);
            let key = keys.iter().position(|k| (pos2(x(k.t), y(k.v)) - q).length() < 10.0);
            if handle.is_some() || key.is_some() {
                let key = if handle.is_some() { sel } else { key.unwrap() };
                choose_key(ui, key);
                a.doc.begin("Edit keyframe");
                pull = Some(Pull { key, handle, keys: keys.clone(), range: (lo, hi) });
            } else {
                let t = at(q).0.round();
                let v = param.at(t);
                if (y(v) - q.y).abs() < 10.0 && !keys.iter().any(|k| k.t == t) {
                    let mut l = (*keys).clone();
                    let i = l.partition_point(|k| k.t < t);
                    l.insert(i, Key { t, v, e: Ease::Ease });
                    put(a, "Add keyframe", l);
                    choose_key(ui, i);
                }
            }
        }
    }
    ui.data_mut(|d| match pull {
        Some(h) => _ = d.insert_temp(id, h),
        None => d.remove::<Pull>(id),
    });
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (e, l) in [(Ease::Linear, "Linear"), (Ease::Ease, "Ease"), (Ease::In, "Ease in"), (Ease::Out, "Ease out"), (Ease::Hold, "Hold")]
        {
            let on = now.e == e;
            let b = Button::new(RichText::new(l).size(12.0)).fill(if on { Color32::from_rgb(0x6d, 0x5d, 0x25) } else { RAISE2 });
            if ui.add(b).clicked() {
                let mut l = (*keys).clone();
                l[sel].e = e;
                put(a, "Keyframe easing", l);
            }
        }
        if ib_small(ui, "trash", "Delete this keyframe") && keys.len() > 1 {
            let mut l = (*keys).clone();
            l.remove(sel);
            put(a, "Delete keyframe", l);
        }
        if let Some(v) = number(ui, now.v, span(-1e6, 1e6).step(0.01), 62.0, "Value of this keyframe") {
            let mut l = (*keys).clone();
            l[sel].v = if speed { v.clamp(0.05, 20.0) } else { v };
            put(a, "Edit keyframe", l);
        }
    });
}
