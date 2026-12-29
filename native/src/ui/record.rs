//! The windows for recording.
use super::dialogs::*;
use super::pre::*;
use crate::record::{Preview, SMALL, Stage};

pub fn draw(a: &mut App, ctx: &Context) -> Option<Dialog> {
    match &a.recorder.stage {
        Stage::Set => {}
        Stage::Running(r) => {
            let t = r.began.elapsed().as_secs_f64();
            let f = Foot { ok: Some("Stop recording"), ..Default::default() };
            let o = boxed(ctx, "Recording", 340.0, false, f, |ui| {
                ui.vertical_centered(|ui| {
                    let r = ui.label(RichText::new(length(t)).size(34.0).color(INK)).rect;
                    ui.painter().circle_filled(pos2(r.left() - 18.0, r.center().y), 6.0, RED);
                });
                note(ui, "Press Ctrl+Shift+F9 anywhere to stop.");
            });
            if o.ok {
                a.stop_recording();
            }
            return Some(Dialog::Record);
        }
        s => {
            let (title, text) = match s {
                Stage::Count(t) => {
                    ("Starting in", format!("{:.0}", (a.prefs.record.count as f32 - t.elapsed().as_secs_f32()).ceil().max(1.0)))
                }
                Stage::Starting => ("Starting", "One moment…".into()),
                _ => ("Finishing up", "Saving files…".into()),
            };
            let off = matches!(s, Stage::Count(_) | Stage::Starting);
            let big = matches!(s, Stage::Count(_));
            let o = boxed(ctx, title, 340.0, false, Foot { cancel: off.then_some("Cancel"), ..Default::default() }, |ui| {
                ui.vertical_centered(|ui| ui.label(RichText::new(text).size(if big { 40.0 } else { 18.0 }).color(INK)));
            });
            if o.close {
                a.cancel_recording();
            }
            return Some(Dialog::Record);
        }
    }
    let mut c = a.prefs.record.clone();
    if a.recorder.preview.as_ref().map_or("", |p| &p.cam) != c.cam {
        // The old one has to let go of the camera first.
        a.recorder.preview = None;
        a.recorder.preview = Some(&c.cam).filter(|c| !c.is_empty()).and_then(|c| Preview::new(c, ctx));
    }
    let nothing = !c.screen && c.cam.is_empty() && c.mic.is_empty();
    let o = boxed(ctx, "Record", 640.0, false, Foot { off: nothing, ..foot("Start recording") }, |ui| {
        ScrollArea::vertical().max_height((ctx.content_rect().height() - 190.0).max(160.0)).show(ui, |ui| {
            row(ui, "Screen", |ui| toggle(ui, c.screen, "Record a screen, window or game").inspect(|v| c.screen = *v));
            if c.screen {
                sources(a, ui);
                row(ui, "PC sound", |ui| toggle(ui, c.sound, "Record what you hear").inspect(|v| c.sound = *v));
                row(ui, "Frame rate", |ui| seg(ui, c.fps, &[(30, "30"), (60, "60")]).inspect(|v| c.fps = *v));
            }
            let mut l = vec![(String::new(), "None".to_string())];
            l.extend(a.recorder.cams.iter().cloned());
            row(ui, "Webcam", |ui| choose(ui, "webcam", &c.cam, &l, 320.0).inspect(|v| c.cam.clone_from(v)));
            if let Some(p) = &mut a.recorder.preview {
                p.update(ctx);
                ui.horizontal(|ui| {
                    ui.add_space(LABEL + 8.0);
                    let (r, _) = ui.allocate_exact_size(vec2(SMALL[0] as f32, SMALL[1] as f32) * 0.75, Sense::hover());
                    ui.painter().rect_filled(r, 3.0, Color32::BLACK);
                    match &p.texture {
                        Some(t) => _ = ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE),
                        None => _ = ui.painter().text(r.center(), Align2::CENTER_CENTER, "Starting the camera…", FontId::proportional(12.0), DIM),
                    }
                });
            }
            let mut l = vec![(String::new(), "None".to_string())];
            if !a.recorder.mics.is_empty() {
                l.push(("-".into(), "The one Windows uses".into()));
            }
            l.extend(a.recorder.mics.iter().map(|m| (m.clone(), m.clone())));
            row(ui, "Microphone", |ui| choose(ui, "microphone", &c.mic, &l, 320.0).inspect(|v| c.mic.clone_from(v)));
            row(ui, "This window", |ui| toggle(ui, c.hide, "Hide Motion Picture Pro while recording").inspect(|v| c.hide = *v));
            row(ui, "Countdown", |ui| {
                choose(ui, "countdown", &c.count, &options(&[(0, "None"), (3, "3 seconds"), (5, "5 seconds"), (10, "10 seconds")]), 140.0).inspect(|v| c.count = *v)
            });
            note(ui, "Each source is saved as its own file and placed on its own track. If a game records as black, set it to borderless window mode.");
            let dir = a.record_folder();
            ui.horizontal(|ui| {
                note(ui, format!("Files go to {}", dir.display()));
                if link(ui, "Change…").clicked() {
                    use crate::work::Ask as _;
                    a.work.aside(
                        || rfd::FileDialog::new().set_title("Choose where to keep recordings").ask_folder(),
                        |a, d| {
                            if let Some(d) = d {
                                a.prefs.record_dir = Some(d.to_string_lossy().into_owned());
                                a.prefs.save();
                            }
                        },
                    );
                }
            });
            if !a.recorder.error.is_empty() {
                ui.add(Label::new(RichText::new(&a.recorder.error).color(BAD)).wrap());
            }
        });
    });
    a.prefs.record = c;
    if o.ok {
        a.count_down();
    } else if o.close {
        a.recorder.preview = None;
        a.prefs.save();
        return None;
    }
    Some(Dialog::Record)
}
fn sources(a: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let w = a.recorder.windows;
        if let Some(v) = seg(ui, w, &[(false, "Screens"), (true, "Windows")]) {
            a.recorder.windows = v;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if super::inspector::little_if(ui, !a.recorder.looking, "Refresh") {
                a.find_sources();
            }
        });
    });
    let l: Vec<usize> = (0..a.recorder.sources.len()).filter(|i| a.recorder.sources[*i].window == a.recorder.windows).collect();
    let w = (ui.available_width() - 28.0) / 3.0;
    ScrollArea::vertical().id_salt("sources").max_height(168.0).show(ui, |ui| {
        if l.is_empty() {
            note(ui, if a.recorder.looking { "Looking…" } else { "Nothing was found" });
        }
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        for line in l.chunks(3) {
            ui.horizontal(|ui| {
                for i in line {
                    let s = &a.recorder.sources[*i];
                    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.5 + 22.0), Sense::click());
                    let on = a.recorder.picked == Some(s.handle);
                    ui.painter().rect_filled(r, 4.0, if on || resp.hovered() { RAISE2 } else { RAISE });
                    let pic = r.with_max_y(r.bottom() - 20.0).shrink(4.0);
                    ui.painter().rect_filled(pic, 2.0, Color32::BLACK);
                    if let Some(Some(t)) = a.recorder.textures.get(*i) {
                        let size = t.resolution_vec2();
                        let k = (pic.width() / size.x).min(pic.height() / size.y);
                        ui.painter().image(
                            t.id(),
                            Rect::from_center_size(pic.center(), size * k),
                            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    let g = WidgetText::from(RichText::new(&s.name).size(11.5)).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        w - 10.0,
                        Font::Body,
                    );
                    ui.painter().galley(pos2(r.left() + 5.0, r.bottom() - 11.0 - g.size().y / 2.0), g, INK);
                    if on || resp.has_focus() {
                        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
                    }
                    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &s.name));
                    if resp.clicked() {
                        a.recorder.picked = Some(s.handle);
                    }
                }
            });
        }
    });
}
/// Speaking while the timeline plays.
pub fn voice(a: &mut App, ctx: &Context) -> Option<Dialog> {
    let (t, level) = match &a.recorder.stage {
        Stage::Running(r) => (r.began.elapsed().as_secs_f64(), r.level()),
        Stage::Set => return None,
        _ => (0.0, 0.0),
    };
    let running = matches!(a.recorder.stage, Stage::Running(_));
    let f = Foot { ok: Some("Stop and add"), off: !running, ..Default::default() };
    let o = boxed(ctx, "Recording voice-over", 300.0, true, f, |ui| {
        ui.vertical_centered(|ui| {
            let r = ui.label(RichText::new(length(t)).size(28.0).color(INK)).rect;
            ui.painter().circle_filled(pos2(r.left() - 16.0, r.center().y), 5.0, RED);
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(r, 2.0, BG);
        let k = (1.0 + 20.0 * level.max(1e-4).log10() / 60.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * k), 2.0, if k > 0.97 { RED } else { GREEN });
        note(ui, "The timeline plays quietly while you speak.");
    });
    if o.ok || o.close {
        a.stop_recording();
    }
    Some(Dialog::VoiceOver)
}
