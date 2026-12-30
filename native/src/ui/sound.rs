//! Sound: settings of a clip, effect chains, the mixer and the meters.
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
/// The panel on the right in the Audio workspace.
pub fn side(a: &mut App, ui: &mut Ui) {
    let Some(c) = a.first(Some(TrackKind::Audio)) else {
        return empty(ui, "Select an audio clip to clean it up, or use the mixer below for whole tracks");
    };
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            line(ui, bold(&c.name));
            ui.add_space(4.0);
            clip(a, ui, &c);
        })
    });
}

// ---- meters --------------------------------------------------------------------------
fn level(v: f32) -> f32 {
    ((20.0 * v.max(1e-6).log10() + 60.0) / 66.0).clamp(0.0, 1.0)
}
#[derive(Clone, Copy, Default)]
struct Needle {
    v: [f32; 2],
    peak: [f32; 2],
    at: [f64; 2],
}
/// Two bars that fall slowly, with a mark at the loudest moment.
pub fn meter(a: &mut App, ui: &mut Ui, track: Option<&Id>, h: f32) {
    let (r, resp) = ui.allocate_exact_size(vec2(13.0, h), Sense::hover());
    bars(a, ui, track, r);
    resp.on_hover_text("Output level");
}
/// The same in a given place. The two bars share its width.
pub fn bars(a: &mut App, ui: &Ui, track: Option<&Id>, r: Rect) {
    let m = a.program.meter();
    let v = match track {
        Some(t) => m.tracks.get(t).copied().unwrap_or_default(),
        None => m.out,
    };
    let id = egui::Id::unique(("meter", track));
    let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
    let mut s: Needle = ui.data(|d| d.get_temp(id)).unwrap_or_default();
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
pub fn mixer(a: &mut App, ui: &mut Ui) {
    let s = a.seq().clone();
    let f = a.playhead() as f64;
    let all = ui.max_rect();
    let master: Id = "master".into();
    let open = a.ui.strip.clone().filter(|o| *o == master || s.track(o).is_some());
    let side = if open.is_some() { 360.0f32.min(all.width() * 0.5) } else { 0.0 };
    let h = (all.height() - 128.0).max(60.0);
    let up = |a: &mut App, id: &Id, n: &str, g: &dyn Fn(&mut Track)| {
        a.tune_seq(n, |s| s.tracks.iter_mut().filter(|t| t.id == *id).for_each(|t| g(Arc::make_mut(t))))
    };
    let tracks: Vec<Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).cloned().collect();
    let mw = 112.0;
    let left = all.with_max_x(all.right() - side - mw);
    let gain = |ui: &mut Ui, v: f64, l: &str| number(ui, v, span(-96.0, 12.0).step(0.1).def(0.0).unit("dB"), 66.0, l);
    let small = |ui: &mut Ui, t: &str, on: bool, c: Color32, hint: &str| {
        let ink = if on { DARK } else { INK };
        let b = Button::new(RichText::new(t).size(11.5).color(ink)).fill(if on { c } else { RAISE2 }).min_size(vec2(24.0, 18.0));
        let r = ui.add(b);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, hint));
        r.on_hover_text(hint).clicked()
    };
    let strip = |a: &mut App, ui: &mut Ui, r: Rect, id: &Id, f: &mut dyn FnMut(&mut App, &mut Ui)| {
        let on = open.as_ref() == Some(id);
        let fill = if on {
            Color32::from_rgb(0x2f, 0x2d, 0x25)
        } else if *id == master {
            Color32::from_rgb(0x2b, 0x2b, 0x2b)
        } else {
            PANEL
        };
        ui.painter().rect_filled(r, 0.0, fill);
        ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, LINE));
        let b = UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 5.0))).id_salt(id).layout(Layout::top_down(Align::Center));
        ui.scope_builder(b, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            f(a, ui)
        });
    };
    let turn = |a: &mut App, id: &Id| a.ui.strip = if a.ui.strip.as_ref() == Some(id) { None } else { Some(id.clone()) };
    let name = |ui: &mut Ui, t: &str| {
        let r = ui.add(Label::new(bold(t)).truncate().selectable(false).sense(Sense::click()));
        r.on_hover_text("Show effects and ducking").clicked()
    };
    ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("strips"), |ui| {
        ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            let n = tracks.len() as f32;
            let (r, _) = ui.allocate_exact_size(vec2(94.0 * n, all.height()), Sense::hover());
            for (i, t) in tracks.iter().enumerate() {
                let at = Rect::from_min_size(r.min + vec2(94.0 * i as f32, 0.0), vec2(94.0, all.height()));
                strip(a, ui, at, &t.id, &mut |a, ui| {
                    if name(ui, &t.name) {
                        turn(a, &t.id);
                    }
                    if let Some(v) = slider(ui, t.pan, span(-100.0, 100.0).def(0.0), 70.0, &format!("Pan of {}", t.name)) {
                        up(a, &t.id, "Pan", &|t| t.pan = v);
                    }
                    let g = t.gain.at(f);
                    let l = format!("Volume of {}", t.name);
                    let mut new = None;
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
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
                        if small(ui, "FX", !t.fx.is_empty() || t.duck.on, MARK, "Effects and ducking") {
                            turn(a, &t.id);
                        }
                    });
                });
            }
        })
    });
    strip(a, ui, Rect::from_min_size(pos2(left.right(), all.top()), vec2(mw, all.height())), &master, &mut |a, ui| {
        if name(ui, "Master") {
            turn(a, &master);
        }
        let [_, now, mean] = a.program.meter().lufs;
        let q = |v: f64| if v <= -69.0 || v == 0.0 { "--".into() } else { format!("{v:.1}") };
        let t = RichText::new(format!("Now {}   Average {}", q(now), q(mean))).size(11.0).color(DIM);
        ui.add_sized([mw - 12.0, 18.0], Label::new(t).truncate()).on_hover_text("Loudness in LUFS. Most platforms play back at about -14.");
        let mut new = None;
        ui.horizontal(|ui| {
            ui.add_space(25.0);
            new = fader(ui, s.master_gain, h, "Master volume");
            meter(a, ui, None, h);
        });
        if let Some(v) = gain(ui, s.master_gain, "Master volume").or(new) {
            a.tune_seq("Master volume", |s| s.master_gain = v);
        }
        if small(ui, "FX", !s.master_fx.is_empty(), MARK, "Effects") {
            turn(a, &master);
        }
    });
    let Some(o) = open else { return };
    let r = all.with_min_x(all.right() - side);
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("mixfx"), |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                if o == master {
                    return chain(a, ui, &s.master_fx, &s.id, f, None);
                }
                let Some(t) = tracks.iter().find(|t| t.id == o) else { return };
                section(
                    a,
                    ui,
                    "Ducking",
                    |_, _| (),
                    |a, ui| {
                        if let Some(v) = row(ui, "Lower this track", |ui| toggle(ui, t.duck.on, "When another track is speaking")) {
                            let other = tracks.iter().find(|y| y.id != t.id).map(|y| y.id.clone());
                            up(a, &t.id, "Ducking", &|t| {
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
                            up(a, &t.id, "Ducking source", &|t| t.duck.source = v.clone());
                        }
                        if let Some(v) = sld(ui, "Lower by", t.duck.amount, span(0.0, 40.0).def(12.0).unit("dB")) {
                            up(a, &t.id, "Lower by", &|t| t.duck.amount = v);
                        }
                        if let Some(v) = sld(ui, "Trigger level", t.duck.threshold, span(-60.0, 0.0).def(-36.0).unit("dB")) {
                            up(a, &t.id, "Trigger level", &|t| t.duck.threshold = v);
                        }
                        if let Some(v) = sld(ui, "Fade down", t.duck.attack, span(5.0, 1000.0).def(80.0).unit("ms")) {
                            up(a, &t.id, "Fade down", &|t| t.duck.attack = v);
                        }
                        if let Some(v) = sld(ui, "Fade up", t.duck.release, span(50.0, 4000.0).def(500.0).unit("ms")) {
                            up(a, &t.id, "Fade up", &|t| t.duck.release = v);
                        }
                    },
                );
                chain(a, ui, &t.fx, &t.id, f, None);
            })
        });
    });
}
