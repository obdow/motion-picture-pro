//! The windows for recording.
use super::dialogs::*;
use super::inspector::little;
use super::pre::*;
use crate::record::{Ear, Format, Listen, Preview, Quality, SMALL, Stage};

pub const OBS: &str = "https://obsproject.com";
/// A level as part of a bar from -60 to 0 dB.
fn bar(ui: &mut Ui, level: f32, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
    ui.painter().rect_filled(r, 2.0, BG);
    let k = (1.0 + 20.0 * level.max(1e-4).log10() / 60.0).clamp(0.0, 1.0);
    ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * k), 2.0, if k > 0.98 { RED } else { GREEN });
}
fn size_text(b: u64) -> String {
    if b >= 1_000_000_000 { format!("{:.1} GB", b as f64 / 1e9) } else { format!("{:.0} MB", b as f64 / 1e6) }
}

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
                for (n, v, away) in r.levels() {
                    row(ui, n, |ui| {
                        if away {
                            ui.label(RichText::new("Not connected").color(BAD)).rect
                        } else {
                            ui.scope(|ui| bar(ui, v, 180.0)).response.rect
                        }
                    });
                }
                if r.webcam_lost() {
                    ui.label(RichText::new("The webcam stopped. Everything else goes on.").color(BAD));
                }
                note(ui, format!("{} so far. Press Ctrl+Shift+F9 anywhere to stop.", size_text(r.size())));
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
    // The levels show at once whether the right device is chosen.
    let mut ears = vec![];
    if !c.mic.is_empty() && !a.recorder.mics.is_empty() {
        ears.push(Ear::Mic(c.mic.clone()));
    }
    if c.sound && !a.recorder.speakers.is_empty() {
        ears.push(Ear::Pc(c.speakers.clone()));
    }
    a.recorder.ears.retain(|e| ears.contains(&e.ear));
    for e in ears {
        if !a.recorder.ears.iter().any(|x| x.ear == e) {
            a.recorder.ears.push(Listen::new(e, ctx));
        }
    }
    let heard = |a: &App, mic: bool| a.recorder.ears.iter().find(|e| matches!(e.ear, Ear::Mic(_)) == mic).map(|e| e.level());
    let nothing = !c.screen && !c.sound && c.cam.is_empty() && c.mic.is_empty();
    let o = boxed(ctx, "Record", 640.0, false, Foot { off: nothing, ..foot("Start recording") }, |ui| {
        ScrollArea::vertical().max_height((ctx.content_rect().height() - 190.0).max(160.0)).show(ui, |ui| {
            // At the top, where it is seen without scrolling.
            let shown = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<String>(egui::Id::unique("record error")), a.recorder.error.clone()));
            if !a.recorder.error.is_empty() {
                let r = ui.add(Label::new(RichText::new(&a.recorder.error).color(BAD)).wrap());
                if shown != a.recorder.error {
                    r.scroll_to_me(Some(Align::Center));
                }
            }
            row(ui, "Screen", |ui| toggle(ui, c.screen, "Record a screen, window or game").inspect(|v| c.screen = *v));
            let picked = a.recorder.sources.iter().position(|s| Some(s.handle) == a.recorder.picked);
            let hz = picked.map_or(0, |i| a.recorder.sources[i].hz);
            if c.screen {
                sources(a, ui);
                row(ui, "Frame rate", |ui| {
                    rate(ui, "Frame rate", &mut c.fps, &[24, 30, 60, 120]);
                    if hz > 0 && ![24, 30, 60, 120].contains(&hz) && little(ui, &hz.to_string()) {
                        c.fps = hz;
                    }
                    if hz > 0 {
                        ui.label(dim(format!("This screen shows {hz}")));
                    }
                });
            }
            row(ui, "PC sound", |ui| {
                toggle(ui, c.sound, "Record what you hear").inspect(|v| c.sound = *v);
                if let Some(v) = heard(a, false) {
                    bar(ui, v, 120.0);
                }
            });
            let mut l = vec![(String::new(), "None".to_string())];
            if !a.recorder.mics.is_empty() {
                l.push(("-".into(), "The one Windows uses".into()));
            }
            l.extend(a.recorder.mics.iter().map(|m| (m.clone(), m.clone())));
            row(ui, "Microphone", |ui| {
                choose(ui, "microphone", &c.mic, &l, 320.0).inspect(|v| c.mic.clone_from(v));
                if let Some(v) = heard(a, true) {
                    bar(ui, v, 120.0);
                }
            });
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
            row(ui, "This window", |ui| toggle(ui, c.hide, &format!("Hide {} while recording", suite::name())).inspect(|v| c.hide = *v));
            row(ui, "Countdown", |ui| number(ui, c.count as f64, span(0.0, 600.0).unit(" s"), 62.0, "Countdown").inspect(|v| c.count = *v as u32));
            ui.add_space(4.0);
            if link(ui, if c.more { "Fewer options" } else { "More options" }).clicked() {
                c.more = !c.more;
            }
            if c.more {
                more(a, ui, &mut c, picked);
            }
            ui.add_space(4.0);
            note(ui, "Each source is saved as its own file and placed on its own track. If a game records as black, set it to borderless window mode.");
            note(ui, "For live streaming, scenes or games that stay black here, use OBS Studio. It's free, and you can import its recordings.");
            if link(ui, "Get OBS Studio").on_hover_text(OBS).clicked() {
                crate::app::open_web(OBS);
            }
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
/// Any number of pictures a second, with the usual ones beside it.
fn rate(ui: &mut Ui, label: &str, v: &mut u32, usual: &[u32]) {
    if let Some(n) = number(ui, *v as f64, span(1.0, 1000.0).unit(" fps"), 66.0, label) {
        *v = n as u32;
    }
    for f in usual {
        if ui.add(Button::new(RichText::new(f.to_string()).size(12.0)).min_size(vec2(26.0, 19.0)).selected(v == f)).clicked() {
            *v = *f;
        }
    }
}
fn more(a: &mut App, ui: &mut Ui, c: &mut crate::record::Choice, picked: Option<usize>) {
    if c.screen {
        row(ui, "Mouse pointer", |ui| toggle(ui, c.pointer, "Show it in the recording").inspect(|v| c.pointer = *v));
        if let Some(i) = picked.filter(|i| !a.recorder.sources[*i].window) {
            let [_, _, w, h] = a.recorder.sources[i].at;
            if let Some(v) = row(ui, "Area", |ui| seg(ui, c.part.is_some(), &[(false, "Whole screen"), (true, "Part of it")])) {
                c.part = v.then_some([w / 4, h / 4, w / 2, h / 2]);
            }
            if let Some(p) = &mut c.part {
                part(a, ui, p, i, [w, h]);
            }
        }
        let l = [(0, "As on screen"), (2160, "2160p (4K)"), (1440, "1440p"), (1080, "1080p"), (720, "720p"), (480, "480p")];
        row(ui, "Size", |ui| choose(ui, "record size", &c.height, &options(&l), 160.0).inspect(|v| c.height = *v));
    }
    if c.screen || !c.cam.is_empty() {
        let l = [
            (Quality::Small, "Small files"),
            (Quality::Good, "Good"),
            (Quality::High, "High"),
            (Quality::Best, "Best, very large files"),
            (Quality::Own, "Own bit rate"),
        ];
        row(ui, "Quality", |ui| {
            choose(ui, "record quality", &c.quality, &options(&l), 160.0).inspect(|v| c.quality = *v);
            if c.quality == Quality::Own {
                number(ui, c.mbit, span(0.5, 2000.0).step(0.5).unit(" Mbit/s"), 96.0, "Bit rate").inspect(|v| c.mbit = *v);
            }
        });
        let l = [(Format::H264, "H.264, plays everywhere"), (Format::H265, "H.265, smaller"), (Format::Av1, "AV1, smallest")];
        row(ui, "Format", |ui| choose(ui, "record format", &c.format, &options(&l), 200.0).inspect(|v| c.format = *v));
        row(ui, "Encode with", |ui| {
            seg(ui, c.processor, &[(false, "Graphics chip if possible"), (true, "Processor")]).inspect(|v| c.processor = *v)
        });
    }
    if c.sound {
        let mut l = vec![("-".to_string(), "The ones Windows uses".to_string())];
        l.extend(a.recorder.speakers.iter().map(|m| (m.clone(), m.clone())));
        row(ui, "Listen to", |ui| choose(ui, "speakers", &c.speakers, &l, 320.0).inspect(|v| c.speakers.clone_from(v)));
        if c.screen {
            row(ui, "PC sound track", |ui| toggle(ui, c.apart, "Keep PC sound in its own file").inspect(|v| c.apart = *v));
        }
    }
    if !c.cam.is_empty() {
        let l = [(0, "Up to 1080p"), (2160, "2160p (4K)"), (1440, "1440p"), (1080, "1080p"), (720, "720p"), (480, "480p")];
        row(ui, "Webcam size", |ui| choose(ui, "webcam size", &c.cam_height, &options(&l), 160.0).inspect(|v| c.cam_height = *v));
        row(ui, "Webcam rate", |ui| rate(ui, "Webcam frame rate", &mut c.cam_fps, &[24, 30, 60]));
        note(ui, "A webcam that can't do this records in the closest way it can.");
    }
    row(ui, "Stop after", |ui| {
        number(ui, c.minutes, span(0.0, 10000.0).step(0.5).unit(" min"), 80.0, "Stop after").inspect(|v| c.minutes = *v);
        ui.label(dim(if c.minutes > 0.0 { "Then it stops by itself" } else { "At 0, it records until you stop" }));
    });
}
/// A small picture of the screen where the part to record can be drawn, and its numbers.
fn part(a: &App, ui: &mut Ui, p: &mut [i32; 4], i: usize, [w, h]: [i32; 2]) {
    let k = (320.0 / w.max(1) as f32).min(200.0 / h.max(1) as f32);
    ui.horizontal(|ui| {
        ui.add_space(LABEL + 8.0);
        let (r, resp) = ui.allocate_exact_size(vec2(w as f32, h as f32) * k, Sense::drag());
        let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        pt.rect_filled(r, 0.0, Color32::BLACK);
        if let Some(Some(t)) = a.recorder.textures.get(i) {
            pt.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::from_gray(0x70));
            let q = |x: i32, y: i32| pos2(x as f32 / w as f32, y as f32 / h as f32);
            let at = Rect::from_min_size(r.min + vec2(p[0] as f32, p[1] as f32) * k, vec2(p[2] as f32, p[3] as f32) * k);
            pt.image(t.id(), at, Rect::from_min_max(q(p[0], p[1]), q(p[0] + p[2], p[1] + p[3])), Color32::WHITE);
            pt.rect_stroke(at, 0.0, Stroke::new(1.5, MARK), StrokeKind::Outside);
        }
        if let (true, Some(from), Some(to)) = (resp.dragged(), ui.input(|i| i.pointer.press_origin()), resp.interact_pointer_pos()) {
            let b = Rect::from_two_pos(from, to).intersect(r).translate(-r.min.to_vec2());
            if b.width() > 2.0 && b.height() > 2.0 {
                let n = |v: f32| (v / k).round() as i32 / 2 * 2;
                *p = [n(b.left()), n(b.top()), n(b.width()).max(32), n(b.height()).max(32)];
            }
        }
        resp.on_hover_cursor(CursorIcon::Crosshair).on_hover_text("Drag over the part to record");
    });
    row(ui, "", |ui| {
        for (j, (n, most)) in [("Left", w - 32), ("Top", h - 32), ("Width", w), ("Height", h)].into_iter().enumerate() {
            ui.label(dim(n));
            let low = if j < 2 { 0.0 } else { 32.0 };
            if let Some(v) = number(ui, p[j] as f64, span(low, most.max(32) as f64), 52.0, n) {
                p[j] = v as i32;
            }
        }
    });
    // It stays inside.
    (p[2], p[3]) = (p[2].min(w).max(32), p[3].min(h).max(32));
    (p[0], p[1]) = (p[0].clamp(0, (w - p[2]).max(0)), p[1].clamp(0, (h - p[3]).max(0)));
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
    let (t, level, away) = match &a.recorder.stage {
        Stage::Running(r) => (r.began.elapsed().as_secs_f64(), r.levels().first().map_or(0.0, |l| l.1), r.levels().iter().any(|l| l.2)),
        Stage::Set => return None,
        _ => (0.0, 0.0, false),
    };
    let running = matches!(a.recorder.stage, Stage::Running(_));
    let f = Foot { ok: Some("Stop and add"), off: !running, ..Default::default() };
    let o = boxed(ctx, "Recording voice-over", 300.0, true, f, |ui| {
        ui.vertical_centered(|ui| {
            let r = ui.label(RichText::new(length(t)).size(28.0).color(INK)).rect;
            ui.painter().circle_filled(pos2(r.left() - 16.0, r.center().y), 5.0, RED);
        });
        bar(ui, level, ui.available_width());
        if away {
            ui.label(RichText::new("The microphone is not connected").color(BAD));
        }
        note(ui, "The timeline plays quietly while you speak.");
    });
    if o.ok || o.close {
        a.stop_recording();
    }
    Some(Dialog::VoiceOver)
}
