//! The effects of a clip: their settings, presets and menu in the panel, and what can be dragged in the picture.
use super::inspector::{BLENDS, buttons, ib_small, little};
use super::masks::limit_row;
use super::pre::*;
use super::shell::{item, plain};
use super::viewer::{Place2, ap};
use crate::compose::{content_size, inv3, strength};
use crate::films::{self, Site};
use crate::looks::{self, BLEND, EffectDef, GripDef, MIX_DEF, PDef, PKind};
use crate::prefs::OwnPreset;
use crate::work::Ask as _;

type Params = indexmap::IndexMap<String, Value>;

// ---- the panel -----------------------------------------------------------------------
pub fn panel(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    if c.effects.is_empty() {
        empty(ui, "No effects yet.\nAdd one from the Effects tab on the left.");
        if !a.ui.copied_fx.is_empty() {
            ui.vertical_centered(|ui| {
                if little(ui, "Paste effect") {
                    paste(a, None);
                }
            });
        }
        return;
    }
    let mut tops = vec![];
    let mut dropped: Option<(usize, f32)> = None;
    let one = [c.id.clone()];
    for (i, e) in c.effects.iter().enumerate() {
        tops.push(ui.cursor().top());
        let Some(d) = looks::effect(&e.kind) else {
            if films::is(e) {
                missing(a, ui, c, e);
            }
            continue;
        };
        let right = |a: &mut App, ui: &mut Ui| {
            if ib_small(ui, "trash", "Remove effect") {
                a.patch("Remove effect", &one, false, |c| c.effects.retain(|x| x.id != e.id));
            }
            let b = icon_button(ui, Ib { icon: "lines", hint: format!("More for {}", d.name), on: false, enabled: true, size: 11.0 });
            egui::Popup::menu(&b).show(|ui| menu(a, ui, c, e, d));
            if let Some(v) = toggle(ui, e.enabled, "") {
                change(a, "Toggle effect", c, e, false, &|x| x.enabled = v);
            }
            if !d.grips.is_empty() {
                let on = a.ui.sel_fx.as_ref() == Some(&e.id);
                let hint = if on { "Hide its handles in the picture" } else { "Show its handles in the picture" };
                if icon_button(ui, Ib { icon: "target", hint: hint.into(), on, enabled: true, size: 11.0 }).clicked() {
                    a.ui.sel_fx = (!on).then(|| e.id.clone());
                }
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
        let r = ui.push_id(&e.id, |ui| section(a, ui, &d.name, right, |a, ui| settings(a, ui, c, e, d))).response.rect;
        if a.ui.new_fx.as_ref() == Some(&e.id) {
            a.ui.new_fx = None;
            ui.scroll_to_rect(r, Some(Align::Min));
        }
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
fn change(a: &mut App, name: &str, c: &Clip, e: &Effect, merge: bool, f: &dyn Fn(&mut Effect)) {
    a.patch(name, &[c.id.clone()], merge, |c| c.effects.iter_mut().filter(|x| x.id == e.id).for_each(f))
}
fn settings(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect, d: &EffectDef) {
    if d.heavy {
        ui.label(dim("Heavy: takes a lot of the graphics chip.").size(11.5));
    }
    if d.plug.is_some() {
        if !foreign(a, ui, c, e, d) {
            return;
        }
        return common(a, ui, c, e);
    }
    presets(a, ui, c, e, d);
    for p in d.params.iter().filter(|p| !p.more) {
        param(a, ui, c, e, p);
    }
    if d.params.iter().any(|p| p.more) {
        // Settings with keyframes are never hidden.
        let id = ui.scope_id().with("more");
        let open = ui.data(|t| t.get_temp::<bool>(id)).unwrap_or(false);
        let moving = |p: &&PDef| p.more && matches!(e.params.get(&p.k), Some(Value::P(v)) if v.animated());
        for p in d.params.iter().filter(|p| if open { p.more } else { moving(p) }) {
            param(a, ui, c, e, p);
        }
        ui.add_space(2.0);
        if little(ui, if open { "Fewer settings" } else { "More settings" }) {
            ui.data_mut(|t| t.insert_temp(id, !open));
        }
        ui.add_space(2.0);
    }
    common(a, ui, c, e);
}
/// What every effect has.
fn common(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect) {
    param(a, ui, c, e, &MIX_DEF);
    let l: Vec<_> = Blend::ALL.iter().zip(BLENDS).map(|(b, n)| (*b, n.to_string())).collect();
    if let Some(v) = row(ui, "Blend mode", |ui| choose(ui, (&e.id, BLEND), &strength(e, 0.0).1, &l, 0.0)) {
        change(a, "Blend effect", c, e, false, &|x| looks::set_blend(x, v));
    }
    if let Some((v, inv)) = limit_row(a, ui, c, e.mask.as_ref(), e.mask_invert, false) {
        change(a, "Limit effect", c, e, true, &|x| (x.mask, x.mask_invert) = (v.clone(), inv));
    }
}
// ---- plug-ins --------------------------------------------------------------------------
/// An effect whose plug-in is not on this PC.
fn missing(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect) {
    let name = films::name(e);
    let right = |a: &mut App, ui: &mut Ui| {
        if ib_small(ui, "trash", "Remove effect") {
            a.patch("Remove effect", &[c.id.clone()], false, |c| c.effects.retain(|x| x.id != e.id));
        }
        if let Some(v) = toggle(ui, e.enabled, "") {
            change(a, "Toggle effect", c, e, false, &|x| x.enabled = v);
        }
    };
    ui.push_id(&e.id, |ui| {
        section(a, ui, &name, right, |a, ui| {
            note(
                ui,
                format!("The plug-in {name} is not installed on this PC. The picture is shown without it, and its settings are kept."),
            );
            buttons(ui, |ui| {
                if little(ui, "Look for plug-ins") {
                    a.open_plugins(None);
                }
            });
        })
    });
}
fn site(a: &App, c: &Clip) -> Site {
    let s = a.seq();
    let (cw, ch) = content_size(c, a.doc.p.media_of(c).map(|m| &**m), &a.doc.p, s.width as f64, s.height as f64);
    Site { t: (a.playhead() - c.start).clamp(0, c.dur) as f64, dur: c.dur as f64, fps: s.fps.val(), size: [cw, ch] }
}
/// The settings of a plug-in. It can hide some, or change what others offer. Says whether the plug-in works.
fn foreign(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect, d: &EffectDef) -> bool {
    if let Some(t) = films::failed(e) {
        note(ui, format!("{t}, so it is off. Its settings are kept."));
        buttons(ui, |ui| {
            if little(ui, "Start it again") {
                films::again(e);
            }
        });
        return false;
    }
    let s = site(a, c);
    let face = films::face(e, s, a.doc.dragging(), a.doc.step()).unwrap_or_default();
    if let Some(t) = films::trouble(e) {
        note(ui, format!("It can't draw this picture: {t}"));
    }
    if let Some(t) = &face.note {
        note(ui, t);
    }
    presets(a, ui, c, e, d);
    let (mut group, mut open) = ("", true);
    for p in d.params.iter().filter(|p| p.kind != PKind::None && !face.hide.contains(&p.k)) {
        if p.group != group {
            group = &p.group;
            open = group.is_empty() || {
                let id = ui.scope_id().with(("group", group));
                let was = ui.data(|t| t.get_temp::<bool>(id)).unwrap_or(!p.more);
                let r = ui.horizontal(|ui| {
                    ui.set_min_height(23.0);
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    paint_icon(ui, if was { "down" } else { "right" }, r.center(), 8.0, DIM);
                    ui.add(Label::new(RichText::new(group).color(INK)).selectable(false).sense(Sense::click()))
                });
                r.inner.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, was, group));
                let now = was ^ r.inner.clicked();
                ui.data_mut(|t| t.insert_temp(id, now));
                now
            };
        }
        let moving = matches!(e.params.get(&p.k), Some(Value::P(v)) if v.animated());
        if !open && !moving {
            continue;
        }
        let other = face.opts.iter().find(|o| o.0 == p.k).map(|o| PDef { opts: o.1.clone(), ..p.clone() });
        let p = other.as_ref().unwrap_or(p);
        let r = ui.add_enabled_ui(!face.off.contains(&p.k), |ui| match p.kind {
            PKind::Button => buttons(ui, |ui| {
                if little(ui, &p.label) {
                    films::press(e, &p.k, s);
                }
            }),
            PKind::Curves => {
                _ = note(ui, format!("{}: the app can't show the curves of a plug-in yet, so they stay as they are.", p.label))
            }
            PKind::Note => {
                let t = words(e, p);
                note(ui, if t.is_empty() { p.label.clone() } else { t });
            }
            _ => param(a, ui, c, e, p),
        });
        if !p.hint.is_empty() {
            r.response.on_hover_text(&p.hint);
        }
    }
    true
}
fn words(e: &Effect, p: &PDef) -> String {
    if let Value::Text(t) = e.params.get(&p.k).cloned().unwrap_or_else(|| p.usual()) { t } else { String::new() }
}
/// Text that is only taken over when it is finished. Every letter could start a long piece of work in the plug-in.
fn typed(ui: &mut Ui, e: &Effect, p: &PDef, w: f32) -> Option<String> {
    let id = ui.scope_id().with((&e.id, &p.k, "typed"));
    let now = words(e, p);
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.clone());
    let lines = p.kind == PKind::Lines;
    let field = if lines { TextEdit::multiline(&mut t).desired_rows(3) } else { TextEdit::singleline(&mut t) };
    let r = ui.add(field.desired_width(w).font(FontId::proportional(12.5)));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, t));
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<String>(id));
    (r.lost_focus() && t != now).then_some(t)
}
impl App {
    /// Takes over what the plug-ins did since the last time.
    pub fn watch_films(&mut self) {
        if self.doc.dragging() {
            // What a drag changes is only final at its end.
            return;
        }
        for x in films::events() {
            match x {
                films::Event::Edits { id, label, edits } => {
                    let of = |c: &Clip| c.effects.iter().any(|e| e.id == id);
                    // The clip may be in another sequence, when that one was opened in the meantime.
                    let f = |p: &mut Project| {
                        for s in p.sequences.values_mut().filter(|s| s.clips().any(|c| of(c))) {
                            for t in Arc::make_mut(s).tracks.iter_mut().filter(|t| t.clips.iter().any(|c| of(c))) {
                                for c in Arc::make_mut(t).clips.iter_mut().filter(|c| of(c)) {
                                    for e in Arc::make_mut(c).effects.iter_mut().filter(|e| e.id == id) {
                                        let was = e.params.clone();
                                        for (k, v) in &edits {
                                            e.params.insert(k.clone(), v.clone());
                                        }
                                        films::applied(&id, &was, &e.params);
                                    }
                                }
                            }
                        }
                    };
                    // It belongs to the change that made the plug-in do this.
                    if !label.is_some_and(|l| self.doc.amend(&l, &l, f)) {
                        self.doc.edit("Change plug-in", false, f);
                    }
                }
                films::Event::Says(name, t, true) => self.error(format!("{name}: {t}")),
                films::Event::Says(name, t, false) => self.say(format!("{name}: {t}")),
                films::Event::Stopped(name) => {
                    self.error(format!("The plug-in {name} stopped working, so its effect is off. Your project is not affected."));
                }
            }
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
            // A setting that is newer than the project has its usual value.
            let now = if let Value::P(n) = &v { n.clone() } else { Param::default() };
            let s = Span { min: p.min, max: p.max, step: p.step, def: usual_num(p), unit: &p.unit, log: p.log };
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
            if p.pick && little(ui, "Pick") {
                pick(a, c, e, &p.k);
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
        PKind::Text => {
            if let Some(t) = row(ui, &p.label, |ui| typed(ui, e, p, ui.available_width() - 4.0)) {
                set(a, Value::Text(t));
            }
        }
        PKind::Lines => {
            ui.label(RichText::new(&p.label).color(DIM));
            if let Some(t) = typed(ui, e, p, ui.available_width() - 4.0) {
                set(a, Value::Text(t));
            }
        }
        PKind::File | PKind::Folder => row(ui, &p.label, |ui| {
            if little(ui, "Choose…") {
                let (clip, id, k, label, folder) = (c.id.clone(), e.id.clone(), p.k.clone(), p.label.clone(), p.kind == PKind::Folder);
                a.work.aside(
                    move || {
                        let d = rfd::FileDialog::new();
                        if folder { d.ask_folder() } else { d.ask_file() }
                    },
                    move |a, f| {
                        let Some(f) = f else { return };
                        let v = Value::Text(f.to_string_lossy().into_owned());
                        a.patch(&label, &[clip], false, |c| {
                            c.effects.iter_mut().filter(|x| x.id == id).for_each(|x| _ = x.params.insert(k.clone(), v.clone()))
                        });
                    },
                );
            }
            if let Some(t) = typed(ui, e, p, ui.available_width() - 4.0) {
                set(a, Value::Text(t));
            }
        }),
        PKind::Button | PKind::Note | PKind::Curves | PKind::None => {}
    }
}
pub fn usual_num(p: &PDef) -> Option<f64> {
    if let looks::Def::Num(n) = p.def { Some(n) } else { None }
}
pub fn value_num(v: &Value) -> f64 {
    match v {
        Value::P(p) => p.at(0.0),
        Value::Bool(b) => *b as u8 as f64,
        Value::Text(t) => t.parse().unwrap_or(0.0),
    }
}
/// The color comes from the picture without the effect, so it is off while waiting for the click.
fn pick(a: &mut App, c: &Arc<Clip>, e: &Effect, k: &str) {
    let (clip, id, k, was) = (c.id.clone(), e.id.clone(), k.to_string(), e.enabled);
    let turn = move |a: &mut App, on: bool, color: Option<String>| {
        a.patch("Pick color", &[clip.clone()], true, |c| {
            for x in c.effects.iter_mut().filter(|x| x.id == id) {
                x.enabled = on;
                if let Some(v) = &color {
                    x.params.insert(k.clone(), Value::Text(v.clone()));
                }
            }
        })
    };
    turn(a, false, None);
    a.ui.picking = Some(Arc::new(move |a, _, [r, g, b]| turn(a, was, Some(format!("#{r:02x}{g:02x}{b:02x}")))));
    a.say("Click the color in the picture");
}

// ---- presets -------------------------------------------------------------------------
/// What a finished preset sets: what it names, and the usual value for the rest. Places in the picture stay where they are.
pub fn filled(d: &EffectDef, set: &indexmap::IndexMap<String, looks::Def>) -> Params {
    let place = |k: &String| d.grips.iter().any(|g| matches!(g, GripDef::Point { x, y, .. } if x == k || y == k));
    d.params
        .iter()
        .filter(|p| set.contains_key(&p.k) || !place(&p.k))
        .map(|p| (p.k.clone(), set.get(&p.k).map_or_else(|| p.usual(), |v| v.value())))
        .collect()
}
/// Puts a preset into an effect. The common settings only change when the preset has them.
fn apply(e: &mut Effect, set: &Params) {
    for (k, v) in set {
        e.params.insert(k.clone(), v.clone());
    }
}
fn same(e: &Effect, d: &EffectDef, set: &Params) -> bool {
    let now = |k: &str| e.params.get(k).cloned().or_else(|| d.param(k).map(|p| p.usual()));
    set.iter().all(|(k, v)| match (now(k), v) {
        (Some(Value::P(a)), Value::P(b)) => a == *b,
        (Some(a @ (Value::P(_) | Value::Bool(_))), b @ (Value::P(_) | Value::Bool(_))) => value_num(&a) == value_num(b),
        (Some(a), b) => a == *b,
        (None, _) => false,
    })
}
fn presets(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect, d: &EffectDef) {
    let own: Vec<OwnPreset> = a.prefs.effect_presets.iter().filter(|p| p.kind == e.kind).cloned().collect();
    if d.presets.is_empty() && own.is_empty() {
        return;
    }
    let mut made: Vec<(&str, Params)> = d.presets.iter().map(|p| (p.name.as_str(), filled(d, &p.set))).collect();
    // Some effects have a name for their usual settings.
    let usual = filled(d, &Default::default());
    if !made.iter().any(|p| p.1 == usual) {
        made.insert(0, ("Standard", usual));
    }
    let hit = own.iter().find(|p| same(e, d, &p.params)).map(|p| p.name.as_str());
    let hit = hit.or_else(|| made.iter().find(|p| same(e, d, &p.1)).map(|p| p.0));
    let mut take: Option<Params> = None;
    row(ui, "Preset", |ui| {
        ComboBox::from_id_salt((&e.id, "preset")).selected_text(hit.unwrap_or("Your settings")).height(420.0).show_ui(ui, |ui| {
            for (n, set) in &made {
                if ui.selectable_label(hit == Some(n), *n).clicked() {
                    take = Some(set.clone());
                }
            }
            if !own.is_empty() {
                ui.label(dim("Saved by you").size(11.5));
            }
            for p in &own {
                if ui.selectable_label(hit == Some(&p.name), &p.name).clicked() {
                    take = Some(p.params.clone());
                }
            }
        })
    });
    if let Some(set) = take {
        change(a, "Effect preset", c, e, false, &|x| apply(x, &set));
    }
}

// ---- the menu of an effect -------------------------------------------------------------
fn menu(a: &mut App, ui: &mut Ui, c: &Arc<Clip>, e: &Effect, d: &EffectDef) {
    if plain(ui, "Reset", true) {
        change(a, "Reset effect", c, e, false, &|x| x.params = looks::new_effect(&x.kind).params);
    }
    if plain(ui, "Duplicate", true) {
        duplicate(a, c, e);
    }
    if plain(ui, "Copy", true) {
        a.ui.copied_fx = vec![e.clone()];
        a.say(format!("{} copied", d.name));
    }
    if c.effects.len() > 1 && plain(ui, "Copy all effects", true) {
        a.ui.copied_fx = c.effects.clone();
        a.say(format!("{} effects copied", c.effects.len()));
    }
    if plain(ui, if a.ui.copied_fx.len() > 1 { "Paste effects" } else { "Paste effect" }, !a.ui.copied_fx.is_empty()) {
        paste(a, Some(&e.id));
    }
    ui.separator();
    if plain(ui, "Save as preset…", true) {
        let (kind, params) = (e.kind.clone(), e.params.clone());
        a.rename("Save as preset", "", move |a, name| {
            let l = &mut a.prefs.effect_presets;
            l.retain(|p| p.kind != kind || p.name != name);
            l.push(OwnPreset { kind, name, params });
            a.prefs.save();
        });
    }
    let own: Vec<String> = a.prefs.effect_presets.iter().filter(|p| p.kind == e.kind).map(|p| p.name.clone()).collect();
    for n in own {
        if item(ui, &format!("Delete preset “{n}”"), "", true, false) {
            a.prefs.effect_presets.retain(|p| p.kind != e.kind || p.name != n);
            a.prefs.save();
        }
    }
}
/// A copy right behind the effect.
pub fn duplicate(a: &mut App, c: &Clip, e: &Effect) {
    a.patch("Duplicate effect", &[c.id.clone()], false, |c| {
        if let Some(i) = c.effects.iter().position(|x| x.id == e.id) {
            c.effects.insert(i + 1, Effect { id: uid(), ..e.clone() });
        }
    });
}
/// Puts the copied effects behind another one, or at the end, in all selected clips.
pub fn paste(a: &mut App, after: Option<&Id>) {
    let l = a.ui.copied_fx.clone();
    let ids = a.sel_of(TrackKind::Video);
    a.patch("Paste effect", &ids, false, |c| {
        let at = after.and_then(|e| c.effects.iter().position(|x| x.id == *e)).map_or(c.effects.len(), |i| i + 1);
        for (n, e) in l.iter().enumerate() {
            // Masks belong to one clip, so the limit only stays when that mask is there.
            let mask = e.mask.clone().filter(|m| c.masks.iter().any(|x| x.id == *m));
            c.effects.insert(at + n, Effect { id: uid(), mask, ..e.clone() });
        }
    });
}

// ---- handles in the picture --------------------------------------------------------------
/// The effect whose handles are shown, and what it is.
pub fn shown<'a>(a: &App, c: &'a Clip) -> Option<(&'a Effect, &'static EffectDef)> {
    if a.ui.tab != Tab::Effects || a.ui.overlay != Overlay::Transform {
        return None;
    }
    let e = c.effects.iter().find(|e| Some(&e.id) == a.ui.sel_fx.as_ref())?;
    looks::effect(&e.kind).filter(|d| !d.grips.is_empty()).map(|d| (e, d))
}
pub struct Handle {
    pub n: usize,
    pub at: [f64; 2],
    /// Where its line starts, and the ring around it.
    pub from: Option<[f64; 2]>,
    pub ring: Vec<[f64; 2]>,
}
/// How long one point is in the clip, across and down. A sequence is 1080 points high.
fn unit(a: &App, l: &Place2) -> (f64, f64) {
    let (w, h) = (a.seq().width as f64, a.seq().height as f64);
    let (cw, ch) = content_size(&l.c, a.doc.p.media_of(&l.c).map(|m| &**m), &a.doc.p, w, h);
    (h / 1080.0 / cw, h / 1080.0 / ch)
}
/// A length without a value still needs a place to take hold of.
const SHORT: f64 = 60.0;
/// The length of an arm that only turns.
const TURN: f64 = 160.0;
fn middle(e: &Effect, d: &EffectDef, from: &Option<[String; 2]>, f: f64) -> [f64; 2] {
    from.as_ref().map_or([0.5, 0.5], |[x, y]| [d.num(e, x, f) / 100.0, d.num(e, y, f) / 100.0])
}
/// All handles of an effect, in the picture.
pub fn handles(a: &App, l: &Place2, e: &Effect, d: &EffectDef) -> Vec<Handle> {
    let (ux, uy) = unit(a, l);
    let on = |x: f64, y: f64| ap(&l.m, x, y);
    let one = |(n, g): (usize, &GripDef)| match g {
        GripDef::Point { x, y, base } => {
            let at = on((base[0] + d.num(e, x, l.f)) / 100.0, (base[1] + d.num(e, y, l.f)) / 100.0);
            Handle { n, at, from: None, ring: vec![] }
        }
        GripDef::Arm { from, angle, len, k, ring } => {
            let o = middle(e, d, from, l.f);
            let t = angle.as_ref().map_or(0.0, |a| d.num(e, a, l.f)).to_radians();
            let v = len.as_ref().map_or(TURN, |v| d.num(e, v, l.f) * k);
            let far = if len.is_some() { v + SHORT.copysign(v) } else { v };
            let round = |i: usize| {
                let t = i as f64 / 64.0 * std::f64::consts::TAU;
                on(o[0] + t.cos() * v * ux, o[1] + t.sin() * v * uy)
            };
            Handle {
                n,
                at: on(o[0] + t.cos() * far * ux, o[1] + t.sin() * far * uy),
                from: Some(on(o[0], o[1])),
                ring: if *ring && v > 1.0 { (0..64).map(round).collect() } else { vec![] },
            }
        }
    };
    d.grips.iter().enumerate().map(one).collect()
}
/// What the settings become when a handle is dragged from its place by a way in the picture.
pub fn dragged(a: &App, l: &Place2, n: usize, by: [f64; 2], step: bool) -> Vec<(String, f64)> {
    let Some((e, d)) =
        a.ui.sel_fx.as_ref().and_then(|id| l.c.effects.iter().find(|e| e.id == *id)).and_then(|e| Some((e, looks::effect(&e.kind)?)))
    else {
        return vec![];
    };
    let Some(g) = d.grips.get(n) else { return vec![] };
    let tidy = |k: &str, v: f64| {
        let q = d.param(k);
        let (lo, hi) = q.map_or((f64::MIN, f64::MAX), |q| (q.min, q.max));
        (k.to_string(), ((v * 10.0).round() / 10.0).clamp(lo, hi))
    };
    let (dx, dy) = l.inner(by[0], by[1]);
    match g {
        GripDef::Point { x, y, .. } => {
            // Lights and centers may leave the picture.
            let far = |k: &str, v: f64| (k.to_string(), ((v * 10.0).round() / 10.0).clamp(-500.0, 500.0));
            vec![far(x, d.num(e, x, l.f) + dx), far(y, d.num(e, y, l.f) + dy)]
        }
        GripDef::Arm { from, angle, len, k, .. } => {
            let (ux, uy) = unit(a, l);
            let o = middle(e, d, from, l.f);
            let h = &handles(a, l, e, d)[n];
            let i = inv3(l.m);
            let q = ap(&i, h.at[0] + by[0], h.at[1] + by[1]);
            let (vx, vy) = ((q[0] - o[0]) / ux, (q[1] - o[1]) / uy);
            let old = angle.as_ref().map_or(0.0, |a| d.num(e, a, l.f));
            let mut turn = vy.atan2(vx).to_degrees();
            let mut out = vec![];
            let mut long = vx.hypot(vy) - SHORT;
            // A length below zero points the other way.
            if let Some(v) = len.as_ref().map(|v| d.num(e, v, l.f)).filter(|v| *v < 0.0) {
                (turn, long) = (turn + 180.0, -long);
                _ = v;
            }
            if let Some(a) = angle {
                // The turn goes on past half a circle instead of jumping.
                turn += ((old - turn) / 360.0).round() * 360.0;
                if step {
                    turn = (turn / 15.0).round() * 15.0;
                }
                let (lo, hi) = d.param(a).map_or((-180.0, 180.0), |p| (p.min, p.max));
                if hi - lo >= 360.0 {
                    turn = if turn > hi {
                        turn - 360.0
                    } else if turn < lo {
                        turn + 360.0
                    } else {
                        turn
                    };
                }
                out.push(tidy(a, turn));
            }
            if let Some(v) = len {
                out.push(tidy(v, long / k));
            }
            out
        }
    }
}
pub fn paint(p: &Painter, l: &[Handle], on: &dyn Fn([f64; 2]) -> Pos2) {
    let dark = Color32::from_black_alpha(150);
    for h in l {
        if h.ring.len() > 2 {
            let r: Vec<Pos2> = h.ring.iter().map(|q| on(*q)).collect();
            p.add(Shape::closed_line(r.clone(), Stroke::new(3.0, dark)));
            p.add(Shape::closed_line(r, Stroke::new(1.3, MARK)));
        }
        if let Some(o) = h.from {
            let l = [on(o), on(h.at)];
            p.line_segment(l, Stroke::new(3.5, dark));
            p.line_segment(l, Stroke::new(1.5, MARK));
            p.circle(l[0], 2.5, MARK, Stroke::new(1.0, dark));
        }
    }
    for h in l {
        let c = on(h.at);
        if h.from.is_none() {
            for v in [vec2(9.0, 0.0), vec2(0.0, 9.0)] {
                p.line_segment([c - v, c + v], Stroke::new(3.0, dark));
                p.line_segment([c - v, c + v], Stroke::new(1.3, MARK));
            }
        }
        p.circle(c, 5.5, Color32::WHITE, Stroke::new(1.5, DARK));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::LOOKS;

    #[test]
    fn effects_are_complete() {
        for d in LOOKS.effects.iter() {
            let has = |k: &str| assert!(d.params.iter().any(|p| p.k == k), "{} has no setting {k}", d.kind);
            assert!(!d.about.is_empty(), "{} is not explained", d.kind);
            for p in &d.params {
                if let Some(v) = usual_num(p).filter(|_| p.kind == PKind::Num) {
                    assert!(p.min <= v && v <= p.max, "{} {}: {v}", d.kind, p.k);
                }
                assert!(p.kind != PKind::Select || value_num(&p.usual()) < p.opts.len() as f64, "{} {}", d.kind, p.k);
            }
            for g in &d.grips {
                match g {
                    GripDef::Point { x, y, .. } => [x, y].map(|k| has(k)).into_iter().for_each(drop),
                    GripDef::Arm { from, angle, len, .. } => {
                        from.iter().flatten().chain(angle).chain(len).for_each(|k| has(k));
                        assert!(angle.is_some() || len.is_some(), "{} has a handle that does nothing", d.kind);
                    }
                }
            }
            let mut usual = 0;
            for q in &d.presets {
                for (k, v) in &q.set {
                    has(k);
                    let p = d.param(k).unwrap();
                    let n = value_num(&v.value());
                    match p.kind {
                        PKind::Num => assert!(p.min <= n && n <= p.max, "{} {}: {k} {n}", d.kind, q.name),
                        PKind::Select => assert!(n < p.opts.len() as f64, "{} {}: {k} {n}", d.kind, q.name),
                        PKind::Color => assert!(matches!(v.value(), Value::Text(_)), "{} {}: {k}", d.kind, q.name),
                        PKind::Bool => {}
                        // Only plug-ins have the other kinds.
                        _ => panic!("{} {}: {k}", d.kind, q.name),
                    }
                }
                let mut e = looks::new_effect(&d.kind);
                let set = filled(d, &q.set);
                usual += same(&e, d, &set) as usize;
                apply(&mut e, &set);
                assert!(same(&e, d, &set), "{} {} is not recognized", d.kind, q.name);
            }
            assert!(usual < 2, "{} has two presets for its usual settings", d.kind);
        }
    }
    #[test]
    fn numbers_keep_their_keyframes() {
        let mut e = looks::new_effect("flare");
        looks::put_all(&mut e, 5.0, &[("x".into(), 40.0)]);
        assert!(matches!(&e.params["x"], Value::P(p) if !p.animated() && p.at(0.0) == 40.0));
        let Some(Value::P(p)) = e.params.get_mut("x") else { panic!() };
        let key = |t, v| Key { t, v, e: Ease::Linear, s: None };
        *p = Param::Keys(Arc::new(vec![key(0.0, 10.0), key(10.0, 20.0)]));
        looks::put_all(&mut e, 10.0, &[("x".into(), 60.0)]);
        assert!(matches!(&e.params["x"], Value::P(p) if p.at(0.0) == 10.0 && p.at(10.0) == 60.0));
    }
    #[test]
    fn blend_mode_is_kept() {
        let mut e = looks::new_effect("blur");
        looks::set_blend(&mut e, Blend::Screen);
        let e: Effect = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert!(strength(&e, 0.0) == (1.0, Blend::Screen));
    }
}
