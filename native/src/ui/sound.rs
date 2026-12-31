//! Sound: settings of a clip, effect chains, the mixer and the meters.
use super::desk::Panel;
use super::inspector::{buttons, ib_small, little};
use super::plugins::{Owner, panel};
use super::pre::*;
use super::shell::plain;
use crate::dsp::Eq;
use crate::looks::{self, LOOKS};

pub fn clip(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let fps = a.fps();
    section(
        a,
        ui,
        "Level",
        |_, _| (),
        |a, ui| {
            prow(a, ui, c, "Volume", &c.audio.gain, span(-60.0, 12.0).step(0.1).def(0.0).unit("dB"), path(|c| Some(&mut c.audio.gain)));
            prow(a, ui, c, "Pan", &c.audio.pan, span(-100.0, 100.0).def(0.0), path(|c| Some(&mut c.audio.pan)));
            let s = span(0.0, (c.dur as f64 / fps).min(10.0)).step(0.05).def(0.0).unit("s");
            if let Some(v) = sld(ui, "Fade in", c.audio.fade_in / fps, s) {
                a.tune_kind("Fade in", TrackKind::Audio, |q| q.audio.fade_in = (v * fps).round().clamp(0.0, q.dur as f64));
            }
            if let Some(v) = sld(ui, "Fade out", c.audio.fade_out / fps, s) {
                a.tune_kind("Fade out", TrackKind::Audio, |q| q.audio.fade_out = (v * fps).round().clamp(0.0, q.dur as f64));
            }
            let l = options(&[
                (Channel::Stereo, "Stereo"),
                (Channel::Mono, "Mix to mono"),
                (Channel::Left, "Left only"),
                (Channel::Right, "Right only"),
            ]);
            if let Some(v) = row(ui, "Channels", |ui| choose(ui, "channels", &c.audio.channel, &l, 0.0)) {
                a.tune_kind("Channels", TrackKind::Audio, |q| q.audio.channel = v);
            }
        },
    );
    voice(a, ui, c);
    let t = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    chain(a, ui, &c.audio.fx, &c.id, t, Some(c.start));
}
fn voice(a: &mut App, ui: &mut Ui, c: &Arc<Clip>) {
    let Some(m) = c.media_id.clone() else { return };
    section(
        a,
        ui,
        "Voice",
        |_, _| (),
        |a, ui| {
            buttons(ui, |ui| {
                for v in &LOOKS.voices {
                    if little(ui, &v.name) {
                        let ids = a.sel_of(TrackKind::Audio);
                        a.patch(&v.name, &ids, false, |q| q.audio.fx = v.chain());
                    }
                }
            });
            let job = a.work.list.iter().find(|t| t.kind == "clean" && t.media.as_ref() == Some(&m)).map(|t| t.progress());
            let there = a.status.get(&m).is_some_and(|s| s.clean.is_some());
            let label = match job {
                Some(p) => format!("Working, {:.0}%", p * 100.0),
                None if c.audio.use_clean && there => "On".into(),
                None => "Keep speech only".into(),
            };
            if let Some(v) = row(ui, "Voice isolation", |ui| toggle(ui, c.audio.use_clean, &label)) {
                let ids = a.sel_of(TrackKind::Audio);
                a.patch("Voice isolation", &ids, false, |q| q.audio.use_clean = v);
                if v {
                    a.isolate_voice(m.clone());
                }
            }
            if ui.button("Remove silence…").clicked() {
                a.open_silence(c.id.clone());
            }
        },
    );
}
fn eq_graph(ui: &mut Ui, f: &AudioFx, t: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 2.0, Color32::from_rgb(0x1a, 0x1a, 0x1a));
    let l = Stroke::new(1.0, Color32::from_gray(0x33));
    for hz in [100.0f32, 1000.0, 10000.0] {
        p.vline(r.left() + (hz / 20.0).ln() / 1000f32.ln() * r.width(), r.y_range(), l);
    }
    p.hline(r.x_range(), r.center().y, l);
    let n = (r.width() / 2.0) as usize;
    let v = Eq::response(f, t, (0..=n).map(|i| 20.0 * 1000f64.powf(i as f64 / n as f64)));
    let line = v.iter().enumerate().map(|(i, v)| {
        let db = 20.0 * (v + 1e-6).log10() as f32;
        pos2(r.left() + i as f32 * 2.0, r.center().y - db / 24.0 * r.height() / 2.0)
    });
    p.line(line.collect(), Stroke::new(1.5, Color32::from_rgb(0x8f, 0xc7, 0x9a)));
    ui.add_space(5.0);
}
/// A list of effects. `t` is the frame to show, counted like the keyframes, and `start` the first frame when it is a clip.
fn chain(a: &mut App, ui: &mut Ui, fx: &[AudioFx], owner: &Owner, t: f64, start: Option<i64>) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(bold("Audio effects"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button(RichText::new("Add effect").size(12.0), |ui| {
                for d in &LOOKS.audio_fx {
                    let r = ui.scope(|ui| plain(ui, &d.name, true));
                    r.response.on_hover_text(&d.hint);
                    if r.inner {
                        a.edit_sound(owner, &format!("Add {}", d.name), false, |l, _| l.push(looks::new_audio_fx(&d.kind)));
                    }
                }
                ui.separator();
                if plain(ui, "Plug-in…", true) {
                    a.open_plugins(Some(owner.clone()));
                }
            });
        });
    });
    for (i, f) in fx.iter().enumerate() {
        let d = looks::audio_fx(&f.kind);
        let name = match (&f.plug, d) {
            (Some(p), _) => p.name.clone(),
            (_, Some(d)) => d.name.clone(),
            _ => continue,
        };
        let up = |a: &mut App, n: &str, g: &dyn Fn(&mut AudioFx)| {
            a.edit_sound(owner, n, false, |l, _| l.iter_mut().filter(|x| x.id == f.id).for_each(g))
        };
        let right = |a: &mut App, ui: &mut Ui| {
            if ib_small(ui, "trash", "Remove") {
                crate::plugs::close(&crate::plugs::key(owner, &f.id));
                a.edit_sound(owner, &format!("Remove {name}"), false, |l, _| l.retain(|x| x.id != f.id));
            }
            if let Some(v) = toggle(ui, f.enabled, "") {
                up(a, "Toggle effect", &|x| x.enabled = v);
            }
            if i > 0 && ib_small(ui, "up", "Move earlier") {
                a.edit_sound(owner, "Reorder effects", false, |l, _| l.swap(i - 1, i));
            }
        };
        ui.push_id(&f.id, |ui| {
            section(a, ui, &name, right, |a, ui| {
                let Some(d) = d else { return panel(a, ui, owner, f, t, start) };
                if f.kind == "eq" {
                    eq_graph(ui, f, t);
                }
                for p in &d.params {
                    let usual = if let looks::Def::Num(n) = p.def { n } else { 0.0 };
                    let now = f.params.get(&p.k).cloned().unwrap_or(Param::Num(usual));
                    let s = Span { min: p.min, max: p.max, step: p.step, def: Some(usual), unit: &p.unit, log: p.log };
                    let act = keyed(ui, &p.label, &now, t, s, None, start.is_some());
                    a.do_sound(owner, f, &p.label, act, &p.k, usual, start, |f, g| {
                        g(f.params.entry(p.k.clone()).or_insert(Param::Num(usual)))
                    });
                }
            })
        });
    }
}
/// The whole mix, among the tracks.
fn master() -> Id {
    "master".into()
}
/// The track that the sound settings are about: the chosen one, or the one of the selected clip.
pub fn chosen(a: &mut App) -> Option<Id> {
    let c = a.first(Some(TrackKind::Audio));
    let now = c.map(|c| c.id.clone());
    if now != a.ui.heard {
        // Selecting another clip shows that clip.
        if now.is_some() {
            a.ui.strip = None;
        }
        a.ui.heard = now.clone();
    }
    let s = a.seq().clone();
    if a.ui.strip.as_ref().is_some_and(|o| *o != master() && s.track(o).is_none()) {
        a.ui.strip = None;
    }
    let of = |id: &Id| s.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == *id)).map(|t| t.id.clone());
    a.ui.strip.clone().or_else(|| of(&now?))
}
/// Effects of the selected clip, of a track or of the whole mix.
pub fn side(a: &mut App, ui: &mut Ui) {
    let now = chosen(a);
    let s = a.seq().clone();
    let tracks: Vec<Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).cloned().collect();
    Frame::new().inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            let on = a.ui.strip.is_some();
            if let Some(v) = seg(ui, on, &[(false, "Clip"), (true, "Track")])
                && v != on
            {
                a.ui.strip = v.then(|| now.clone().or_else(|| tracks.first().map(|t| t.id.clone())).unwrap_or_else(master));
            }
            if let Some(o) = a.ui.strip.clone() {
                let mut l: Vec<(Id, String)> = tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
                l.push((master(), "Master".into()));
                if let Some(v) = choose(ui, "track", &o, &l, 0.0) {
                    a.ui.strip = Some(v);
                }
            }
        });
    });
    hr(ui);
    let c = a.first(Some(TrackKind::Audio));
    let open = a.ui.strip.clone();
    if open.is_none() && c.is_none() {
        return empty(ui, "Select an audio clip to clean it up, or choose Track to change everything on a track");
    }
    let which = open.clone().or_else(|| c.as_ref().map(|c| c.id.clone()));
    ScrollArea::vertical().id_salt(which).auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| match (open, c) {
            (Some(o), _) => track(a, ui, &s, &tracks, &o),
            (_, Some(c)) => {
                let on = tracks.iter().find(|t| Some(&t.id) == now.as_ref()).map(|t| t.name.clone()).unwrap_or_default();
                fonts_for(ui.ctx(), &c.name);
                line(ui, bold(&c.name));
                line(ui, dim(format!("On the track {on}")).size(12.0));
                ui.add_space(4.0);
                clip(a, ui, &c);
            }
            _ => {}
        })
    });
}
/// Effects of a whole track or of everything, and ducking.
fn track(a: &mut App, ui: &mut Ui, s: &Arc<Sequence>, tracks: &[Arc<Track>], o: &Id) {
    let f = a.playhead() as f64;
    let title = |ui: &mut Ui, name: &str, about: &str| {
        fonts_for(ui.ctx(), name);
        line(ui, bold(name).size(15.0));
        note(ui, about);
        ui.add_space(4.0);
    };
    if *o == master() {
        title(ui, "Master", "Changes everything you hear, after the tracks are mixed.");
        return chain(a, ui, &s.master_fx, &s.id, f, None);
    }
    let Some(t) = tracks.iter().find(|t| t.id == *o) else { return };
    title(ui, &t.name, "Changes every clip on this track.");
    let up = |a: &mut App, n: &str, g: &dyn Fn(&mut Track)| {
        a.tune_seq(n, |s| s.tracks.iter_mut().filter(|x| x.id == t.id).for_each(|x| g(Arc::make_mut(x))))
    };
    section(
        a,
        ui,
        "Ducking",
        |_, _| (),
        |a, ui| {
            if let Some(v) = row(ui, "Lower this track", |ui| toggle(ui, t.duck.on, "When others speak")) {
                let other = tracks.iter().find(|y| y.id != t.id).map(|y| y.id.clone());
                up(a, "Ducking", &|t| {
                    t.duck.on = v;
                    if v && t.duck.source.is_empty() {
                        t.duck.source = other.clone().unwrap_or_else(|| "".into());
                    }
                });
            }
            if !t.duck.on {
                return;
            }
            let l: Vec<(Id, String)> = tracks.iter().filter(|x| x.id != t.id).map(|x| (x.id.clone(), x.name.clone())).collect();
            if let Some(v) = row(ui, "Listen to", |ui| choose(ui, "duck", &t.duck.source, &l, 0.0)) {
                up(a, "Ducking source", &|t| t.duck.source = v.clone());
            }
            if let Some(v) = sld(ui, "Lower by", t.duck.amount, span(0.0, 40.0).def(12.0).unit("dB")) {
                up(a, "Lower by", &|t| t.duck.amount = v);
            }
            if let Some(v) = sld(ui, "Trigger level", t.duck.threshold, span(-60.0, 0.0).def(-36.0).unit("dB")) {
                up(a, "Trigger level", &|t| t.duck.threshold = v);
            }
            if let Some(v) = sld(ui, "Fade down", t.duck.attack, span(5.0, 1000.0).def(80.0).unit("ms")) {
                up(a, "Fade down", &|t| t.duck.attack = v);
            }
            if let Some(v) = sld(ui, "Fade up", t.duck.release, span(50.0, 4000.0).def(500.0).unit("ms")) {
                up(a, "Fade up", &|t| t.duck.release = v);
            }
        },
    );
    chain(a, ui, &t.fx, &t.id, f, None);
}

// ---- meters --------------------------------------------------------------------------
fn level(v: f32) -> f32 {
    ((20.0 * v.max(1e-6).log10() + 60.0) / 66.0).clamp(0.0, 1.0)
}
fn decibels(v: f32) -> String {
    if v < 0.001 { "–∞".into() } else { format!("{:.1}", 20.0 * v.log10()).replace('-', "−") }
}
#[derive(Clone, Copy, Default)]
struct Needle {
    v: [f32; 2],
    peak: [f32; 2],
    at: [f64; 2],
    /// The loudest since playback began, or since it was clicked.
    top: f32,
    turn: u64,
}
fn needle(track: Option<&Id>) -> egui::Id {
    egui::Id::unique(("meter", track))
}
fn forget(ui: &Ui, track: Option<&Id>) {
    ui.data_mut(|d| {
        if let Some(mut n) = d.get_temp::<Needle>(needle(track)) {
            n.top = 0.0;
            d.insert_temp(needle(track), n);
        }
    });
}
/// Two bars that fall slowly, with a mark at the loudest moment, a scale, and the highest peak above them.
pub fn meter(a: &mut App, ui: &mut Ui, track: Option<&Id>, h: f32) {
    const HEAD: f32 = 15.0;
    let (all, resp) = ui.allocate_exact_size(vec2(34.0, h), Sense::click());
    let r = Rect::from_min_max(pos2(all.left() + 2.0, all.top() + HEAD), pos2(all.left() + 15.0, all.bottom()));
    let top = bars(a, ui, track, r);
    let p = ui.painter();
    let small = |s: f32| FontId::proportional(s);
    for db in [0i32, -6, -12, -24, -36, -48] {
        let y = r.bottom() - level(10f32.powf(db as f32 / 20.0)) * r.height();
        // On a low panel, the numbers would run into each other.
        if db == 0 || db == -12 || db == -36 || r.height() > 120.0 {
            p.hline(r.right() + 1.0..=r.right() + 3.0, y, Stroke::new(1.0, Color32::from_gray(0x66)));
            p.text(pos2(r.right() + 5.0, y), Align2::LEFT_CENTER, (-db).to_string(), small(8.5), Color32::from_gray(0x8c));
        }
    }
    let over = top > 1.0;
    let head = all.with_max_y(all.top() + HEAD - 2.0);
    if over {
        p.rect_filled(head, 2.0, RED);
    }
    p.text(head.center(), Align2::CENTER_CENTER, decibels(top), small(10.0), if over { Color32::WHITE } else { DIM });
    let name = format!("Highest peak {} dB", decibels(top));
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    if resp.on_hover_text(format!("{name} since playback began.\nClick to reset it.")).clicked() {
        forget(ui, track);
    }
}
/// The bars in a given place. They share its width. Returns the highest peak.
pub fn bars(a: &mut App, ui: &Ui, track: Option<&Id>, r: Rect) -> f32 {
    let starts = a.program.starts;
    let m = a.program.meter();
    let v = match track {
        Some(t) => m.tracks.get(t).copied().unwrap_or_default(),
        None => m.out,
    };
    let id = needle(track);
    let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
    let mut s: Needle = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if s.turn != starts {
        (s.turn, s.top) = (starts, 0.0);
    }
    s.top = s.top.max(v[0]).max(v[1]);
    let p = ui.painter();
    p.rect_filled(r, 0.0, Color32::from_rgb(0x14, 0x14, 0x14));
    let y = |v: f32| r.bottom() - v * r.height();
    let wide = (r.width() - 1.0) / 2.0;
    for i in 0..2 {
        s.v[i] = level(v[i]).max(s.v[i] - 1.1 * dt);
        if s.v[i] >= s.peak[i] {
            (s.peak[i], s.at[i]) = (s.v[i], now);
        } else if now - s.at[i] > 1.2 {
            s.peak[i] = (s.peak[i] - 0.6 * dt).max(0.0);
        }
        let x = r.left() + i as f32 * (wide + 1.0);
        for (lo, hi, c) in
            [(0.0, level(0.25), GREEN), (level(0.25), level(1.0), Color32::from_rgb(0xd9, 0xb4, 0x3a)), (level(1.0), 1.0, RED)]
        {
            if s.v[i] > lo {
                p.rect_filled(Rect::from_min_max(pos2(x, y(s.v[i].min(hi))), pos2(x + wide, y(lo))), 0.0, c);
            }
        }
        if s.peak[i] > 0.01 {
            let c = if s.peak[i] > level(1.0) { Color32::from_rgb(0xff, 0x6a, 0x5c) } else { Color32::from_gray(0xdd) };
            p.rect_filled(Rect::from_min_size(pos2(x, y(s.peak[i])), vec2(wide, 1.5)), 0.0, c);
        }
    }
    if s.peak != [0.0; 2] && !a.program.playing {
        ui.ctx().request_repaint_after_secs(0.03);
    }
    ui.data_mut(|d| d.insert_temp(id, s));
    s.top
}
/// The level of everything that is heard, with a scale when there is room for one.
pub fn output(a: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    if all.width() < 46.0 {
        return narrow(a, ui, all);
    }
    let r = Rect::from_center_size(all.center(), vec2(34.0, (all.height() - 12.0).max(30.0)));
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| meter(a, ui, None, r.height()));
}
/// The narrow meter beside the timeline. Its lamp stays red after something was too loud.
pub fn narrow(a: &mut App, ui: &mut Ui, m: Rect) {
    let r = m.shrink(8.0);
    let lamp = r.with_max_y(r.top() + 5.0);
    let top = bars(a, ui, None, r.with_min_y(lamp.bottom() + 2.0));
    ui.painter().rect_filled(lamp, 1.0, if top > 1.0 { RED } else { Color32::from_rgb(0x14, 0x14, 0x14) });
    let resp = ui.interact(m, ui.scope_id().with("level"), Sense::click());
    let too = if top > 1.0 { "\nIt was too loud. Click to reset the red light." } else { "" };
    if resp.on_hover_text(format!("Output level. Highest peak {} dB.{too}", decibels(top))).clicked() {
        forget(ui, None);
    }
}

// ---- large meters --------------------------------------------------------------------
const TARGETS: [(f64, &str); 5] = [
    (-14.0, "−14, YouTube and Spotify"),
    (-16.0, "−16, podcasts"),
    (-18.0, "−18, quiet podcasts"),
    (-23.0, "−23, television in Europe"),
    (-24.0, "−24, television in the USA"),
];
fn lufs(v: f64) -> String {
    if v <= -69.0 || v == 0.0 { "--".into() } else { format!("{v:.1}").replace('-', "−") }
}
/// A number with its name above it.
fn figure(ui: &mut Ui, name: &str, v: String, color: Color32, size: f32, hint: &str) {
    let r = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(66.0);
        ui.label(RichText::new(name).size(10.5).color(DIM));
        ui.label(RichText::new(v).size(size).color(color));
    });
    r.response.on_hover_text(hint);
}
fn frame(ui: &mut Ui, size: Vec2) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(r, 2.0, Color32::from_rgb(0x1a, 0x1a, 0x1a));
    (r, resp)
}
/// Loudness, spectrum and stereo width, as far as there is room.
pub fn levels(a: &mut App, ui: &mut Ui) {
    let m = a.program.detail().clone();
    let d = m.detail.clone().unwrap_or_default();
    let all = ui.max_rect().shrink2(vec2(10.0, 5.0));
    let n = if all.width() > 760.0 {
        3
    } else if all.width() > 500.0 {
        2
    } else {
        1
    };
    // What does not fit beside each other goes below, when the panel is high enough.
    let lines = [3usize, 2, 1].into_iter().find(|l| (l - 1) * n < 3 && (all.height() + 12.0) / *l as f32 >= 170.0).unwrap_or(1);
    let (w, h) = ((all.width() - 14.0 * (n - 1) as f32) / n as f32, (all.height() + 12.0) / lines as f32 - 12.0);
    for i in 0..(n * lines).min(3) {
        let at = all.min + vec2((i % n) as f32 * (w + 14.0), (i / n) as f32 * (h + 12.0));
        let r = Rect::from_min_size(at, vec2(w, h));
        let b = UiBuilder::new().max_rect(r).id_salt(("levels", i)).layout(Layout::top_down(Align::Min));
        ui.scope_builder(b, |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 4.0;
            match i {
                0 => loudness(a, ui, &m, &d),
                1 => spectrum(ui, &d),
                _ => stereo(a, ui, &d),
            }
        });
    }
}
fn loudness(a: &mut App, ui: &mut Ui, m: &crate::player::Meter, d: &crate::levels::Detail) {
    let want = a.prefs.target;
    ui.horizontal(|ui| {
        ui.label(bold("Loudness"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(v) = choose(ui, "target", &(want as i64), &TARGETS.map(|t| (t.0 as i64, t.1.to_string())), 150.0) {
                a.prefs.target = v as f64;
                a.prefs.save();
            }
        });
    });
    let [now, short, whole] = m.lufs;
    let near = |v: f64| {
        if v <= -69.0 || v == 0.0 {
            DIM
        } else if v > want + 1.0 {
            BAD
        } else if v >= want - 1.0 {
            GREEN
        } else {
            INK
        }
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        figure(ui, "Average", lufs(whole), near(whole), 21.0, "Loudness in LUFS since playback began. Platforms go by this number.");
        figure(ui, "3 seconds", lufs(short), INK, 21.0, "Loudness of the last three seconds, in LUFS");
        figure(ui, "Now", lufs(now), INK, 21.0, "Loudness of this moment, in LUFS");
    });
    let top = d.peak[0].max(d.peak[1]);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let c = if top > 0.891 { BAD } else { INK };
        let hint =
            "The highest point of the finished wave, also between two samples. Stay below −1 dB, or files such as MP3 and AAC can crackle.";
        figure(ui, "True peak", format!("{} dB", decibels(top)), c, 14.0, hint);
        figure(
            ui,
            "Range",
            format!("{:.1} LU", d.range),
            INK,
            14.0,
            "How far quiet and loud parts lie apart. Films have more, social media less.",
        );
        let off = if whole <= -69.0 || whole == 0.0 {
            "--".into()
        } else if (whole - want).abs() < 0.5 {
            "On target".into()
        } else {
            format!("{:.1} {}", (whole - want).abs(), if whole > want { "too loud" } else { "quieter" })
        };
        figure(ui, "Target", off, near(whole), 14.0, "The distance of the average from the target you chose");
    });
    let h = (ui.available_height() - 28.0).clamp(24.0, 90.0);
    let (r, resp) = frame(ui, vec2(ui.available_width(), h));
    resp.on_hover_text("Loudness of the last minute. The yellow line is your target.");
    let p = ui.painter().with_clip_rect(r);
    let y = |v: f64| r.bottom() - ((v + 40.0) / 36.0).clamp(0.0, 1.0) as f32 * r.height();
    let line: Vec<Pos2> =
        d.past.iter().rev().enumerate().map(|(i, v)| pos2(r.right() - i as f32 / 600.0 * r.width(), y(*v as f64))).collect();
    p.line(line, Stroke::new(1.5, Color32::from_rgb(0x8f, 0xc7, 0x9a)));
    p.hline(r.x_range(), y(want), Stroke::new(1.0, MARK.gamma_multiply(0.7)));
    whole_timeline(a, ui);
}
/// Measures everything without playing it.
fn whole_timeline(a: &mut App, ui: &mut Ui) {
    let job = a.work.list.iter().find(|t| t.kind == "loudness").cloned();
    ui.horizontal(|ui| {
        if let Some(t) = job {
            ui.label(dim(format!("Checking, {:.0}%", t.progress() * 100.0)));
            if link(ui, "Cancel").clicked() {
                t.stop();
            }
            return;
        }
        let hint = "Measures the whole timeline without playing it, and finds places that are too loud";
        if ui.button(RichText::new("Check whole timeline").size(12.0)).on_hover_text(hint).clicked() {
            a.measure_sound();
        }
        let Some((s, m)) = a.ui.measured.clone() else { return };
        if !Arc::ptr_eq(&s, a.seq()) {
            ui.label(dim("Changed since the last check"));
            return;
        }
        let t = format!("{} LUFS, peak {} dB", lufs(m.lufs), decibels(m.peak));
        ui.label(RichText::new(t).size(12.0)).on_hover_text(format!("Range {:.1} LU", m.range));
        if link(ui, "Loudest").on_hover_text(format!("Go to the loudest part, {} LUFS", lufs(m.loudest.0))).clicked() {
            a.seek(m.loudest.1);
        }
        if !m.over.is_empty() {
            let n = m.over.len();
            let t = RichText::new(format!("{n} too loud")).size(12.0).color(BAD);
            let r = ui.add(Label::new(t).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand);
            if r.on_hover_text("Go to the next place above 0 dB. A limiter on the master prevents that.").clicked() {
                let now = a.playhead();
                a.seek(m.over.iter().copied().find(|f| *f > now).unwrap_or(m.over[0]));
            }
        }
    });
}
fn spectrum(ui: &mut Ui, d: &crate::levels::Detail) {
    ui.horizontal(|ui| {
        ui.set_min_height(22.0);
        ui.label(bold("Spectrum"));
    });
    let (all, resp) = frame(ui, vec2(ui.available_width(), (ui.available_height() - 2.0).max(40.0)));
    resp.on_hover_text(
        "How much there is of low and high tones. Hum lies near 50 or 60 Hz, voices between 100 and 8000 Hz, hiss above that.",
    );
    let p = ui.painter().with_clip_rect(all);
    let r = all.with_max_y(all.bottom() - 13.0);
    for (hz, t) in [(50.0, "50"), (100.0, "100"), (500.0, "500"), (1000.0, "1k"), (5000.0, "5k"), (10000.0, "10k")] {
        let x = r.left() + crate::levels::place(hz) * r.width();
        p.vline(x, r.y_range(), Stroke::new(1.0, Color32::from_gray(0x2c)));
        p.text(pos2(x, all.bottom() - 6.5), Align2::CENTER_CENTER, t, FontId::proportional(9.0), DIM);
    }
    let y = |db: f32| r.bottom() - ((db + 84.0) / 84.0).clamp(0.0, 1.0) * r.height();
    for db in [-12.0, -36.0, -60.0] {
        p.hline(r.x_range(), y(db), Stroke::new(1.0, Color32::from_gray(0x2c)));
        p.text(
            pos2(r.left() + 3.0, y(db) - 5.0),
            Align2::LEFT_CENTER,
            format!("{db:.0}").replace('-', "−"),
            FontId::proportional(9.0),
            DIM,
        );
    }
    let w = r.width() / crate::levels::BANDS as f32;
    for (i, v) in d.bands.iter().enumerate() {
        let x = r.left() + i as f32 * w;
        let b = Rect::from_min_max(pos2(x, y(*v)), pos2(x + (w - 1.0).max(1.0), r.bottom()));
        if b.height() > 0.5 {
            p.rect_filled(b, 0.0, Color32::from_rgb(0x6f, 0xc3, 0xdf).gamma_multiply(0.75));
        }
    }
}
fn stereo(a: &mut App, ui: &mut Ui, d: &crate::levels::Detail) {
    use crate::player::Solo;
    ui.horizontal(|ui| {
        ui.set_min_height(22.0);
        ui.label(bold("Stereo"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let l = options(&[
                (Solo::Stereo, "Hear stereo"),
                (Solo::Mono, "Hear mono"),
                (Solo::Left, "Hear left only"),
                (Solo::Right, "Hear right only"),
                (Solo::Sides, "Hear the difference"),
            ]);
            if let Some(v) = choose(ui, "listen", &a.ui.solo, &l, 130.0) {
                a.ui.solo = v;
                a.program.listen(v);
            }
        })
        .response
        .on_hover_text("Only for listening. Exports stay as they are.");
    });
    let (r, resp) = frame(ui, vec2(ui.available_width(), (ui.available_height() - 24.0).max(40.0)));
    resp.on_hover_text("Left and right as a cloud. A thin upright line is mono, a round cloud is wide.");
    let p = ui.painter().with_clip_rect(r);
    let k = r.height().min(r.width()) * 0.48;
    let grid = Stroke::new(1.0, Color32::from_gray(0x2c));
    p.line_segment([r.center() - vec2(k, k) * 0.7, r.center() + vec2(k, k) * 0.7], grid);
    p.line_segment([r.center() - vec2(-k, k) * 0.7, r.center() + vec2(-k, k) * 0.7], grid);
    // Quiet sound is drawn larger, or nobody would see its shape.
    let most = d.dots.iter().fold(0.05f32, |m, x| m.max(x[0].abs()).max(x[1].abs()));
    for [l, x] in &d.dots {
        let at = r.center() + vec2(x - l, -(l + x)) * 0.5 / most * k;
        p.rect_filled(Rect::from_center_size(at, Vec2::splat(1.5)), 0.0, Color32::from_rgb(0x8f, 0xc7, 0x9a).gamma_multiply(0.7));
    }
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        let bar = Rect::from_center_size(r.center(), vec2(w - 56.0, 5.0));
        let p = ui.painter();
        p.rect_filled(bar, 2.0, Color32::from_rgb(0x1a, 0x1a, 0x1a));
        p.vline(bar.center().x, bar.y_range(), Stroke::new(1.0, Color32::from_gray(0x55)));
        let c = if d.alike < -0.1 { RED } else { GREEN };
        p.circle_filled(pos2(bar.center().x + d.alike * bar.width() / 2.0, bar.center().y), 4.0, c);
        p.text(r.left_center(), Align2::LEFT_CENTER, "−1", FontId::proportional(10.0), DIM);
        p.text(r.right_center(), Align2::RIGHT_CENTER, "+1", FontId::proportional(10.0), DIM);
        resp.on_hover_text("Correlation. Below 0, left and right cancel each other out on a phone or any other single speaker.");
    });
}
fn fader(ui: &mut Ui, v: f64, h: f32, label: &str) -> Option<f64> {
    let to = |d: f64| {
        if d <= -60.0 {
            0.0
        } else if d < 0.0 {
            0.75 * (1.0 + d / 60.0).powf(1.6)
        } else {
            0.75 + d / 12.0 * 0.25
        }
    };
    let from = |u: f64| match u {
        u if u <= 0.002 => -96.0,
        u if u < 0.75 => 60.0 * ((u / 0.75).powf(1.0 / 1.6) - 1.0),
        _ => (u - 0.75) / 0.25 * 12.0,
    };
    let (r, resp) = ui.allocate_exact_size(vec2(24.0, h), Sense::click_and_drag());
    let way = h - 18.0;
    let y = |u: f64| r.top() + 9.0 + (1.0 - u as f32) * way;
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(r.min + vec2(11.0, 9.0), vec2(2.0, way)), 0.0, Color32::from_rgb(0x14, 0x14, 0x14));
    p.rect_filled(Rect::from_min_size(pos2(r.left() + 4.0, y(0.75)), vec2(16.0, 1.0)), 0.0, Color32::from_gray(0x77));
    let k = Rect::from_center_size(pos2(r.left() + 12.0, y(to(v))), vec2(20.0, 18.0));
    p.rect_filled(k, 2.0, Color32::from_gray(if resp.hovered() || resp.dragged() { 0x80 } else { 0x6a }));
    p.rect_filled(Rect::from_center_size(k.center(), vec2(20.0, 2.0)), 0.0, Color32::WHITE);
    if resp.has_focus() {
        p.rect_stroke(k, 2.0, Stroke::new(1.5, MARK), StrokeKind::Outside);
    }
    resp.widget_info(|| WidgetInfo::slider(true, v, label));
    let mut out = None;
    if resp.double_clicked() {
        out = Some(0.0);
    } else if (resp.dragged() || resp.is_pointer_button_down_on())
        && let Some(q) = resp.interact_pointer_pos()
    {
        let d = from((1.0 - ((q.y - r.top() - 9.0) / way).clamp(0.0, 1.0)) as f64);
        out = Some(if d.abs() < 0.4 { 0.0 } else { (d * 10.0).round() / 10.0 });
    } else if resp.has_focus() {
        let k = ui.input_mut(|i| {
            let m = i.modifiers;
            i.consume_key(m, Press::ArrowUp) as i32 as f64 * 0.5 - i.consume_key(m, Press::ArrowDown) as i32 as f64 * 0.5
        });
        if k != 0.0 {
            out = Some((v + k).clamp(-96.0, 12.0));
        }
    }
    out.filter(|x| *x != v)
}

// ---- mixer ---------------------------------------------------------------------------
/// Something is in use. The bright yellow is for the track that is chosen.
const LIT: Color32 = Color32::from_rgb(0x6d, 0x5d, 0x25);
pub fn mixer(a: &mut App, ui: &mut Ui) {
    let s = a.seq().clone();
    let f = a.playhead() as f64;
    let all = ui.max_rect();
    let master = master();
    let now = chosen(a);
    let h = (all.height() - 128.0).max(60.0);
    let up = |a: &mut App, id: &Id, n: &str, g: &dyn Fn(&mut Track)| {
        a.tune_seq(n, |s| s.tracks.iter_mut().filter(|t| t.id == *id).for_each(|t| g(Arc::make_mut(t))))
    };
    let tracks: Vec<Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).cloned().collect();
    let mw = 112.0;
    // The master stays right behind the tracks, and in view when they need more room.
    let room = all.width() - mw;
    let left = all.with_max_x(all.left() + (94.0 * tracks.len() as f32).min(room.max(0.0)));
    let gain = |ui: &mut Ui, v: f64, l: &str| number(ui, v, span(-96.0, 12.0).step(0.1).def(0.0).unit("dB"), 66.0, l);
    let small = |ui: &mut Ui, t: &str, on: bool, c: Color32, hint: &str| {
        let ink = if on && c != LIT { DARK } else { INK };
        let b = Button::new(RichText::new(t).size(11.5).color(ink)).fill(if on { c } else { RAISE2 }).min_size(vec2(24.0, 18.0));
        let r = ui.add(b);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, hint));
        r.on_hover_text(hint).clicked()
    };
    let strip = |a: &mut App, ui: &mut Ui, r: Rect, id: &Id, f: &mut dyn FnMut(&mut App, &mut Ui)| {
        let on = now.as_ref() == Some(id);
        let fill = if on {
            Color32::from_rgb(0x42, 0x3b, 0x24)
        } else if *id == master {
            Color32::from_rgb(0x2b, 0x2b, 0x2b)
        } else {
            PANEL
        };
        ui.painter().rect_filled(r, 0.0, fill);
        ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, LINE));
        if on {
            ui.painter().rect_filled(r.with_max_y(r.top() + 3.0), 0.0, MARK);
        }
        let b = UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 5.0))).id_salt(id).layout(Layout::top_down(Align::Center));
        ui.scope_builder(b, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.spacing_mut().button_padding.x = 3.0;
            f(a, ui)
        });
    };
    // Opens the settings of a strip, or goes back to the clip.
    let turn = |a: &mut App, id: &Id| {
        if a.ui.strip.as_ref() == Some(id) && a.seen(Panel::Sound) {
            a.ui.strip = None;
        } else {
            a.ui.strip = Some(id.clone());
            a.show_panel(Panel::Sound);
        }
    };
    let name = |ui: &mut Ui, t: &str, on: bool| {
        fonts_for(ui.ctx(), t);
        let b = Button::new(RichText::new(t).strong().color(if on { DARK } else { Color32::WHITE })).truncate();
        let r = ui.add(b.fill(if on { MARK } else { Color32::TRANSPARENT }).min_size(vec2(0.0, 18.0)));
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, t));
        r.on_hover_text("Show the effects of this track").clicked()
    };
    let chose = |id: &Id| now.as_ref() == Some(id);
    ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("strips"), |ui| {
        ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            let n = tracks.len() as f32;
            let (r, _) = ui.allocate_exact_size(vec2(94.0 * n, all.height()), Sense::hover());
            for (i, t) in tracks.iter().enumerate() {
                let at = Rect::from_min_size(r.min + vec2(94.0 * i as f32, 0.0), vec2(94.0, all.height()));
                strip(a, ui, at, &t.id, &mut |a, ui| {
                    if name(ui, &t.name, chose(&t.id)) {
                        turn(a, &t.id);
                    }
                    if let Some(v) = slider(ui, t.pan, span(-100.0, 100.0).def(0.0), 70.0, &format!("Pan of {}", t.name)) {
                        up(a, &t.id, "Pan", &|t| t.pan = v);
                    }
                    let g = t.gain.at(f);
                    let l = format!("Volume of {}", t.name);
                    let mut new = None;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(9.0);
                        new = fader(ui, g, h, &l);
                        meter(a, ui, Some(&t.id), h);
                    });
                    if let Some(v) = gain(ui, g, &l).or(new) {
                        up(a, &t.id, "Track volume", &|t| t.gain = v.into());
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if small(ui, "M", t.muted, RED, "Mute") {
                            up(a, &t.id, "Mute", &|t| t.muted = !t.muted);
                        }
                        if small(ui, "S", t.solo, MARK, "Solo") {
                            up(a, &t.id, "Solo", &|t| t.solo = !t.solo);
                        }
                        if small(ui, "FX", !t.fx.is_empty() || t.duck.on, LIT, "Effects and ducking") {
                            turn(a, &t.id);
                        }
                    });
                });
            }
        })
    });
    strip(a, ui, Rect::from_min_size(pos2(left.right(), all.top()), vec2(mw, all.height())), &master, &mut |a, ui| {
        if name(ui, "Master", chose(&master)) {
            turn(a, &master);
        }
        let mean = lufs(a.program.meter().lufs[2]);
        let t = RichText::new(format!("Average {mean}")).size(11.0).color(DIM);
        ui.add_sized([mw - 12.0, 18.0], Label::new(t).truncate()).on_hover_text("Loudness in LUFS. Most platforms play back at about −14.");
        let mut new = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_space(18.0);
            new = fader(ui, s.master_gain, h, "Master volume");
            meter(a, ui, None, h);
        });
        if let Some(v) = gain(ui, s.master_gain, "Master volume").or(new) {
            a.tune_seq("Master volume", |s| s.master_gain = v);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if small(ui, "FX", !s.master_fx.is_empty(), LIT, "Effects") {
                turn(a, &master);
            }
            if small(ui, "Meters", a.seen(Panel::Levels), LIT, "Loudness, spectrum and stereo width") {
                let w = a.ui.workspace;
                a.toggle_panel(Panel::Levels, w);
            }
        });
    });
}
