//! Sound plug-ins in the interface: their settings, their windows, and the list to choose from.
use super::inspector::{buttons, ib_small, little};
use super::pre::*;
use crate::plugs::{self, Event, Known, Stage};
use crate::work::Ask as _;
use std::collections::HashMap;
use std::time::Instant;

/// Which sound effects are meant: those of a clip, a track or a whole sequence. All have names of their own.
pub type Owner = Id;
/// What the window with the list shows.
#[derive(Default)]
pub struct Shop {
    pub find: String,
    /// The effects that get the chosen one. Without it, the list is only for looking.
    pub to: Option<Owner>,
}
/// The knob in a plug-in's window that was turned last, and the undo step it made.
pub struct Turned {
    key: String,
    id: u32,
    label: String,
    when: Instant,
}
impl App {
    /// Changes the sound effects of a clip, track or sequence. The number is the frame at the playhead, counted like its keyframes.
    pub fn edit_sound(&mut self, owner: &Owner, label: &str, merge: bool, f: impl Fn(&mut Vec<AudioFx>, f64)) {
        let at = self.playhead();
        self.doc.edit(label, merge, |p| change(p, owner, at, &f));
    }
    /// What the plug-ins and their windows did since the last time.
    pub fn watch_plugins(&mut self) {
        for e in plugs::events() {
            match e {
                Event::Edit { key, id, v, name } => {
                    let Some((o, fx)) = key.split_once('/') else { continue };
                    let (o, at) = (Id::from(o), self.playhead());
                    let set = |p: &mut Project| {
                        change(p, &o, at, &|l, t| {
                            l.iter_mut().filter(|f| *f.id == *fx).for_each(|f| put(f, id, &name, |p| p.put(t, v)));
                        })
                    };
                    let mut label = format!("Change {name}");
                    // A preset changes many settings in one go. That is one step.
                    let whole = format!("Change {}", self.plug_name(&key));
                    let near = self.ui.turned.take().filter(|t| t.key == key && t.id != id && t.when.elapsed().as_millis() < 300);
                    if near.is_some_and(|t| self.doc.amend(&t.label, &whole, set)) {
                        label = whole;
                    } else {
                        self.doc.edit(&label, true, set);
                    }
                    self.ui.turned = Some(Turned { key, id, label, when: Instant::now() });
                }
                Event::State { key, state, values } => {
                    let Some((o, fx)) = key.split_once('/') else { continue };
                    let (o, at) = (Id::from(o), self.playhead());
                    let new = |p: &mut Project| {
                        change(p, &o, at, &|l, _| {
                            for f in l.iter_mut().filter(|f| *f.id == *fx) {
                                if let Some(p) = &mut f.plug {
                                    Arc::make_mut(p).state = state.clone();
                                }
                                // A preset in the plug-in's window changes many settings at once. Keyframes stay.
                                for (k, p) in &mut f.params {
                                    if let (Param::Num(p), Some(v)) = (p, k.parse().ok().and_then(|k: u32| values.get(&k))) {
                                        *p = *v;
                                    }
                                }
                            }
                        })
                    };
                    // It belongs to the knob that was just turned.
                    let last = self.ui.turned.as_ref().filter(|t| t.key == key).map(|t| t.label.clone());
                    if !last.is_some_and(|t| self.doc.amend(&t, &t, new)) {
                        let label = format!("Change {}", self.plug_name(&key));
                        self.doc.edit(&label, false, new);
                    }
                }
                Event::Stopped { name } => {
                    self.error(format!("The plug-in {name} stopped working, so its effect is off. Your project is not affected."));
                }
                Event::Error(e) => self.error(e),
            }
        }
        // A project from another PC, or one that was opened before anyone looked for plug-ins: look once by itself.
        let looking = plugs::looking().is_some();
        if self.ui.looked == Some(true) && !looking {
            self.ui.looked = Some(false);
            self.ui.plugs_of = None;
        }
        // Plug-ins of the open sequence stay ready, so that playing starts with their sound.
        if self.ui.plugs_of.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &self.doc.p)) {
            self.ui.plugs_of = Some(self.doc.p.clone());
            let l = plugs_in(self.seq());
            let films = self.doc.p.sequences.values().flat_map(|s| s.clips()).flat_map(|c| &c.effects);
            let lost = films.filter(|e| crate::films::is(e)).any(|e| crate::looks::effect(&e.kind).is_none());
            if self.ui.looked.is_none() && (lost || l.iter().any(|p| plugs::trouble(&p.1).is_some())) {
                self.ui.looked = Some(true);
                plugs::look(false);
            }
            if !l.is_empty() || !self.ui.plugs.is_empty() {
                self.ui.plugs = with_settings(self.seq());
                plugs::want(&l);
            }
        }
        if !self.ui.plugs.is_empty() && !self.playing() {
            let at = self.playhead();
            plugs::show(self.ui.plugs.iter().map(|(k, f, s)| (k.as_str(), f, (at - s) as f64)));
        }
        if self.ui.plugs_at.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            self.ui.plugs_at = Some(Instant::now());
            plugs::tidy();
        }
    }
    fn plug_name(&self, key: &str) -> String {
        let fx = key.split_once('/').map_or("", |k| k.1);
        let all = self.doc.p.sequences.values().flat_map(|s| sounds(s));
        all.flat_map(|x| x.1).find(|f| *f.id == *fx).and_then(|f| f.plug.as_ref()).map_or("Plug-in".into(), |p| p.name.clone())
    }
    pub fn open_plugins(&mut self, to: Option<Owner>) {
        plugs::look(false);
        self.ui.dialog = Some(Dialog::Plugins(Shop { find: String::new(), to }));
    }
}
/// All lists of sound effects of a sequence, with their owners.
fn sounds(s: &Sequence) -> impl Iterator<Item = (&Id, &Vec<AudioFx>)> {
    let clips = s.tracks.iter().flat_map(|t| &t.clips).map(|c| (&c.id, &c.audio.fx));
    s.tracks.iter().map(|t| (&t.id, &t.fx)).chain([(&s.id, &s.master_fx)]).chain(clips)
}
/// The plug-ins of a sequence that are on. Those of tracks come first, because they are always needed.
/// The same with all settings, and the first frame when they belong to a clip.
fn with_settings(s: &Sequence) -> Vec<(String, AudioFx, i64)> {
    let start: HashMap<&Id, i64> = s.tracks.iter().flat_map(|t| &t.clips).map(|c| (&c.id, c.start)).collect();
    let all = sounds(s).flat_map(|(o, l)| l.iter().filter(|f| f.enabled && f.plug.is_some()).map(move |f| (o, f)));
    all.map(|(o, f)| (plugs::key(o, &f.id), f.clone(), start.get(o).copied().unwrap_or(0))).collect()
}
pub fn plugs_in(s: &Sequence) -> Vec<(String, Arc<Plug>)> {
    let all = sounds(s).flat_map(|(o, l)| l.iter().filter(|f| f.enabled).map(move |f| (o, f)));
    all.filter_map(|(o, f)| Some((plugs::key(o, &f.id), f.plug.clone()?))).collect()
}
fn change(p: &mut Project, owner: &Owner, at: i64, f: &dyn Fn(&mut Vec<AudioFx>, f64)) {
    // Most changes are in the open sequence, but a plug-in's window may be left open while another one is shown.
    let active = p.active.clone();
    let has = |s: &Sequence| sounds(s).any(|x| x.0 == owner);
    let id = if p.sequences.get(&active).is_some_and(|s| has(s)) {
        Some(active)
    } else {
        p.sequences.iter().find(|s| has(s.1)).map(|s| s.0.clone())
    };
    let Some(s) = id.and_then(|i| p.sequences.get_mut(&i)) else { return };
    let s = Arc::make_mut(s);
    if s.id == *owner {
        return f(&mut s.master_fx, at as f64);
    }
    for t in &mut s.tracks {
        if t.id == *owner {
            return f(&mut Arc::make_mut(t).fx, at as f64);
        }
        if let Some(i) = t.clips.iter().position(|c| c.id == *owner) {
            let c = Arc::make_mut(&mut Arc::make_mut(t).clips[i]);
            let local = (at - c.start).clamp(0, c.dur) as f64;
            return f(&mut c.audio.fx, local);
        }
    }
}
/// Changes one setting. It gets its place in the list, and its name for the case that the plug-in is missing one day.
fn put(f: &mut AudioFx, id: u32, name: &str, g: impl Fn(&mut Param)) {
    let k = id.to_string();
    g(f.params.entry(k.clone()).or_default());
    if let Some(p) = &mut f.plug
        && p.names.get(&k).is_none_or(|n| n != name)
    {
        Arc::make_mut(p).names.insert(k, name.into());
    }
}

/// The settings of one plug-in in the list of effects. `t` is the frame to show.
pub fn panel(a: &mut App, ui: &mut Ui, owner: &Owner, f: &AudioFx, t: f64, start: Option<i64>) {
    let Some(p) = &f.plug else { return };
    let key = plugs::key(owner, &f.id);
    if let Some(e) = plugs::trouble(p) {
        let missing = e == "It is not installed";
        note(
            ui,
            &if missing {
                format!("{} by {} is not installed on this PC. The sound plays without it, and its settings are kept.", p.name, p.vendor)
            } else {
                format!("{e}. The sound plays without it, and its settings are kept.")
            },
        );
        buttons(ui, |ui| {
            if missing && little(ui, "Look for plug-ins") {
                a.open_plugins(None);
            }
            if !missing && little(ui, "Start it again") {
                plugs::again(&p.uid);
            }
        });
        return;
    }
    if !f.enabled {
        note(ui, "Turn it on to see its settings.");
        return;
    }
    let face = plugs::face(&key, p);
    match &face.stage {
        Stage::Starting => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Starting…").color(DIM));
            });
            return;
        }
        Stage::Failed(e) => {
            note(ui, format!("{e}."));
            return;
        }
        Stage::Ready => {}
    }
    let id = egui::Id::unique(("knobs", &f.id));
    let (all, mut find): (Option<bool>, String) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // Without a window, this is the only place for them.
    let few = face.knobs.len() <= 12;
    let mut all = all.unwrap_or(!face.window);
    if face.window || !few {
        buttons(ui, |ui| {
            if face.window && little(ui, if face.open { "Close its window" } else { "Open its window" }) {
                if face.open {
                    plugs::close(&key);
                } else {
                    plugs::open(&key, p, format!("{}: {}", p.name, a.owner_name(owner)));
                }
            }
            if !few && little(ui, &if all { "Show fewer settings".into() } else { format!("Show all {} settings", face.knobs.len()) }) {
                all = !all;
            }
        });
    }
    if all && !few {
        let w = ui.available_width();
        ui.add(TextEdit::singleline(&mut find).hint_text("Search settings").desired_width(w));
    }
    ui.data_mut(|d| d.insert_temp(id, (Some(all), find.clone())));
    let find = find.to_lowercase();
    let used = |k: &crate::vst::Knob| f.params.contains_key(&k.id.to_string());
    let l: Vec<_> =
        face.knobs.iter().filter(|k| few || if all { find.is_empty() || k.name.to_lowercase().contains(&find) } else { used(k) }).collect();
    if l.is_empty() {
        let t =
            if all { "No setting has this name" } else { "Settings that you change in its window appear here, so you can animate them" };
        note(ui, t);
        return;
    }
    // Hundreds of rows would slow down every picture of the window.
    for k in l.iter().take(80) {
        let name = k.id.to_string();
        let now = f.params.get(&name).cloned().unwrap_or(Param::Num(face.values.get(&k.id).copied().unwrap_or(k.def)));
        let step = if k.steps > 0 { 1.0 / k.steps as f64 } else { 0.001 };
        let s = Span { min: 0.0, max: 1.0, step, def: Some(k.def), unit: "", log: false };
        let v = now.at(t);
        let words = short(&plugs::words(&key, p, k.id, v).unwrap_or_default());
        let words = if k.unit.is_empty() || words.ends_with(&k.unit) { words } else { format!("{words} {}", k.unit) };
        let act = ui.push_id(k.id, |ui| keyed(ui, &k.name, &now, t, s, Some(&words), start.is_some())).inner;
        let act = match act {
            Some(Act::Say(t)) => plugs::number(&key, p, k.id, &t).map(Act::Set),
            x => x,
        };
        // The setting starts from what the plug-in has now, not from nothing.
        let base = now.clone();
        a.do_sound(owner, f, &format!("Change {}", k.name), act, &name, k.def, start, move |f, g| {
            put(f, k.id, &k.name, |p| {
                *p = base.clone();
                g(p)
            })
        });
    }
    if l.len() > 80 {
        note(ui, &format!("{} more. Search to find them.", l.len() - 80));
    }
}
impl App {
    fn owner_name(&self, o: &Owner) -> String {
        let s = self.seq();
        let clip = s.clip(o).map(|c| c.name.clone());
        clip.or_else(|| s.track(o).map(|t| t.name.clone())).unwrap_or_else(|| "Master".into())
    }
    /// Does what was chosen in the row of a sound effect's setting. `start` is the first frame of the clip, if it is one.
    #[allow(clippy::too_many_arguments)]
    pub fn do_sound(
        &mut self,
        owner: &Owner,
        fx: &AudioFx,
        label: &str,
        act: Option<Act>,
        k: &str,
        def: f64,
        start: Option<i64>,
        with: impl Fn(&mut AudioFx, &dyn Fn(&mut Param)),
    ) {
        let Some(act) = act else { return };
        let was = fx.params.get(k).is_some_and(|p| p.animated());
        let id = fx.id.clone();
        let on = |a: &mut App, merge: bool, g: &dyn Fn(&mut Param, f64)| {
            a.edit_sound(owner, label, merge, |l, t| l.iter_mut().filter(|f| f.id == id).for_each(|f| with(f, &|p| g(p, t))));
        };
        match act {
            Act::Set(v) => on(self, true, &|p, t| p.put(t, v)),
            Act::Toggle => {
                on(self, false, &|p, t| p.toggle_key(t));
                if !was && start.is_some() {
                    self.open_lanes(owner);
                }
            }
            Act::Clear => on(self, false, &|p, t| *p = Param::Num(p.at(t))),
            Act::Reset => on(self, false, &|p, _| *p = Param::Num(def)),
            Act::Graph => self.show_graph(Some(Spot::Sound(id, k.into()))),
            Act::Go(t) => self.seek(start.unwrap_or(0) + t.round() as i64),
            Act::Say(_) => {}
        }
    }
}

impl App {
    fn pick_plugin_folder(&mut self) {
        self.work.aside(
            || rfd::FileDialog::new().set_title("Choose a folder with plug-ins").ask_folder(),
            |_, d| {
                let Some(d) = d.map(|d| d.to_string_lossy().into_owned()) else { return };
                let mut l = plugs::folders();
                if !l.contains(&d) {
                    l.push(d);
                    plugs::set_folders(l);
                }
                plugs::look(false);
            },
        );
    }
}
struct Line {
    name: String,
    by: String,
    sort: String,
    path: String,
    sound: Option<Known>,
}
/// The window with all plug-ins. Says whether it stays open.
pub fn shop(a: &mut App, ctx: &Context, mut s: Shop) -> Option<Shop> {
    use super::dialogs::{boxed, first, shut};
    // Without a place for the chosen one, the list is for looking and also shows effects for the picture.
    let mut l: Vec<Line> = plugs::list()
        .into_iter()
        .map(|k| Line {
            name: k.about.name.clone(),
            by: k.about.vendor.clone(),
            sort: kind(&k.about.sort),
            path: k.path.clone(),
            sound: Some(k),
        })
        .collect();
    if s.to.is_none() {
        l.iter_mut().for_each(|x| x.sort = if x.sort.is_empty() { "Sound".into() } else { format!("Sound: {}", x.sort) });
        let film = |d: &'static crate::looks::EffectDef| Line {
            name: d.name.clone(),
            by: d.cat.clone(),
            sort: "Video".into(),
            path: plugs::film_path(&d.kind).unwrap_or_default(),
            sound: None,
        };
        l.extend(plugs::films().into_iter().map(film));
    }
    let words: Vec<String> = s.find.to_lowercase().split_whitespace().map(String::from).collect();
    let fits = |k: &&Line| {
        let t = format!("{} {} {}", k.name, k.by, k.sort).to_lowercase();
        words.iter().all(|w| t.contains(w))
    };
    let enter = ctx.input(|i| i.key_pressed(Press::Enter));
    let mut chosen = None;
    let title = if s.to.is_some() { "Add a plug-in" } else { "Plug-ins" };
    let o = boxed(ctx, title, 560.0, false, shut(), |ui| {
        let w = ui.available_width();
        first(ui.add(
            TextEdit::singleline(&mut s.find).hint_text("Search by name, maker or kind").desired_width(w).margin(Margin::symmetric(8, 5)),
        ));
        let shown: Vec<&Line> = l.iter().filter(fits).collect();
        ScrollArea::vertical().max_height(300.0).min_scrolled_height(300.0).auto_shrink([false, false]).show_rows(
            ui,
            24.0,
            shown.len(),
            |ui, rows| {
                for k in &shown[rows] {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                    if resp.hovered() && s.to.is_some() {
                        ui.painter().rect_filled(r, 3.0, RAISE2);
                    }
                    let part = |x: f32, w: f32, t: &str, c: Color32| {
                        let g = WidgetText::from(RichText::new(t).size(12.5).color(c));
                        let g = g.into_galley(ui, Some(egui::TextWrapMode::Truncate), w, Font::Body);
                        ui.painter().galley(pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
                    };
                    part(8.0, 230.0, &k.name, INK);
                    part(248.0, 150.0, &k.by, DIM);
                    part(408.0, 130.0, &k.sort, DIM);
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, s.to.is_some(), format!("{} by {}", k.name, k.by)));
                    if resp.on_hover_text(&k.path).clicked() && s.to.is_some() {
                        chosen = k.sound.clone();
                    }
                }
            },
        );
        // Enter takes the first one that was found.
        if enter && !words.is_empty() && s.to.is_some() && chosen.is_none() {
            chosen = shown.first().and_then(|k| k.sound.clone());
        }
        if shown.is_empty() {
            let t = if l.is_empty() {
                "No plug-ins found yet. Install some, or add the folder they are in. The app can use VST3 effects for sound and OpenFX effects for the picture."
            } else {
                "No plug-in fits this search."
            };
            note(ui, t);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| match plugs::looking() {
            Some((i, n)) => {
                ui.spinner();
                ui.label(RichText::new(format!("Looking at new files, {} of {n}", (i + 1).min(n))).color(DIM));
            }
            None => {
                if ui.button("Look again").on_hover_text("Also tries plug-ins again that did not work").clicked() {
                    plugs::look(true);
                }
                ui.label(RichText::new(format!("{} effects", l.len())).color(DIM));
            }
        });
        let bad = plugs::troubles();
        if !bad.is_empty() {
            ui.collapsing(format!("Files that can't be used ({})", bad.len()), |ui| {
                ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    for (p, e) in &bad {
                        let n = std::path::Path::new(p).file_stem().map_or(p.clone(), |n| n.to_string_lossy().into_owned());
                        ui.add(Label::new(RichText::new(format!("{n}: {e}")).size(12.0)).wrap()).on_hover_text(p);
                    }
                });
            });
        }
        if s.to.is_none() {
            note(ui, "Add video effects from the Effects tab, and sound effects in the sound settings of a clip or track.");
            ui.add_space(4.0);
        }
        ui.collapsing("Folders", |ui| {
            for d in plugs::places() {
                ui.label(RichText::new(d.to_string_lossy()).size(12.0).color(DIM));
            }
            let mut own = plugs::folders();
            let mut gone = None;
            for (i, d) in own.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(d).size(12.0));
                    if ib_small(ui, "trash", "Remove folder") {
                        gone = Some(i);
                    }
                });
            }
            if let Some(i) = gone {
                own.remove(i);
                plugs::set_folders(own);
                plugs::look(false);
            }
            if ui.button("Add folder…").clicked() {
                a.pick_plugin_folder();
            }
        });
    });
    if let (Some(k), Some(to)) = (chosen, s.to.clone()) {
        let f = plugs::new_fx(&k);
        a.edit_sound(&to, &format!("Add {}", k.about.name), false, |l, _| l.push(f.clone()));
        return None;
    }
    (!o.close).then_some(s)
}
/// "15.000000 %" becomes "15 %": some plug-ins write out every digit.
fn short(s: &str) -> String {
    let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit() && !"+-.".contains(c)).unwrap_or(s.len()));
    match (n.split_once('.'), n.parse::<f64>()) {
        (Some((_, d)), Ok(v)) if d.len() > 3 => {
            let t = format!("{v:.*}", if v.abs() < 1.0 { 3 } else { 2 });
            format!("{}{unit}", t.trim_end_matches('0').trim_end_matches('.'))
        }
        _ => s.into(),
    }
}
/// "Fx|EQ|Mono" becomes "EQ".
fn kind(s: &str) -> String {
    let l: Vec<&str> =
        s.split('|').filter(|w| !["Fx", "Mono", "Stereo", "Instrument", "OnlyRT", "NoOfflineProcess", ""].contains(w)).collect();
    l.join(", ")
}

#[test]
fn numbers_are_short() {
    for (a, b) in [
        ("15.000000 %", "15 %"),
        ("0.500000", "0.5"),
        ("-3.20", "-3.20"),
        ("On", "On"),
        ("440.12345 Hz", "440.12 Hz"),
        ("", ""),
        ("1.5.2222", "1.5.2222"),
    ] {
        assert_eq!(short(a), b);
    }
    assert_eq!(kind("Fx|EQ|Mono"), "EQ");
}
