//! The performance window, the small numbers at the top, and the note under the picture.
use super::pre::*;
use crate::perf::{Fix, Page, Rules, Sample};
use std::collections::VecDeque;

const BLUE: Color32 = Color32::from_rgb(0x6a, 0x9b, 0xe0);
fn gb(b: f64) -> String {
    format!("{:.1} GB", b / 1073741824.0)
}
fn pc(v: impl Into<Option<f64>>) -> String {
    v.into().map_or("–".into(), |v| format!("{v:.0}%"))
}
/// Processor, graphics and memory at the top of the window. Returns the width it took.
pub fn readout(a: &mut App, ui: &mut Ui) {
    let Some(s) = a.perf.history.back().filter(|_| a.prefs.perf.readout) else { return };
    let m = s.mem / s.mem_total.max(1.0) * 100.0;
    let mut l = vec![(format!("CPU {}", pc(s.cpu)), s.cpu > 92.0)];
    if s.gpu.is_some() {
        l.push((format!("GPU {}", pc(s.gpu)), s.gpu > Some(95.0)));
    }
    l.push((format!("RAM {}", pc(m)), m > 92.0));
    let mut good = false;
    if let Some(e) = s.export {
        l.push((format!("{e:.0} fps export"), false));
    } else if let Some(f) = s.fps {
        good = f >= s.want * 0.87;
        l.push((format!("{f:.0} fps"), !good));
    }
    let mut j = egui::text::LayoutJob::default();
    let n = l.len();
    for (i, (t, hot)) in l.iter().enumerate() {
        let c = if *hot {
            BAD
        } else if good && i == n - 1 {
            GREEN
        } else {
            DIM
        };
        j.append(t, if i > 0 { 8.0 } else { 0.0 }, egui::TextFormat::simple(FontId::proportional(11.5), c));
    }
    let b = ui.add(Button::new(j).fill(Color32::TRANSPARENT).stroke(Stroke::NONE));
    if b.on_hover_text("Processor, graphics and memory use of the whole computer. Click for details.").clicked() {
        a.perf.open ^= true;
    }
}
/// Says when quality was lowered while playing, or offers to find the cause.
pub fn note_under(a: &mut App, ui: &mut Ui) {
    let q = a.live_quality();
    if a.program.playing && q < a.prefs.preview as f64 - 1e-3 {
        let t = if q <= 0.13 {
            "low"
        } else if q <= 0.26 {
            "quarter"
        } else {
            "half"
        };
        ui.label(RichText::new(format!("Playing at {t} quality")).size(11.5).color(MARK))
            .on_hover_text("Playback could not keep up, so the preview is smaller while playing. Exports are never affected.");
    } else if a.perf.slow && a.prefs.perf.hints && link(ui, "Playback is struggling. Find out why").clicked() {
        (a.perf.slow, a.perf.open, a.perf.page) = (false, true, Page::Live);
        a.analyze();
    }
}
pub fn window(a: &mut App, ctx: &Context) {
    if !a.perf.open {
        return;
    }
    let mut open = true;
    let r = ctx.content_rect();
    let frame = Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, Color32::from_gray(0x4a)))
        .corner_radius(5)
        .inner_margin(12)
        .shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) });
    egui::Window::new("Performance")
        .title_bar(false)
        .frame(frame)
        .default_pos(pos2(r.right() - 510.0, 40.0))
        .default_height((r.height() - 90.0).min(620.0))
        .resizable([false, true])
        .collapsible(false)
        .show(ctx, |ui| {
            ui.set_width(464.0);
            ui.horizontal(|ui| {
                ui.label(bold("Performance"));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| open = !ib(ui, "x", "Close", false));
            });
            if let Some(p) = seg(ui, a.perf.page, &[(Page::Live, "Live"), (Page::Computer, "This computer"), (Page::Rules, "Settings")]) {
                a.perf.page = p;
            }
            ui.add_space(6.0);
            ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| match a.perf.page {
                Page::Live => live(a, ui),
                Page::Computer => computer(a, ui),
                Page::Rules => rules(a, ui),
            });
        });
    let esc = ctx.input(|i| i.key_pressed(Press::Escape)) && a.ui.dialog.is_none();
    a.perf.open &= open && !esc;
}
type Pick = fn(&Sample) -> Option<f64>;
fn graph(ui: &mut Ui, h: &VecDeque<Sample>, title: &str, now: &str, max: f64, lines: &[(Pick, Color32)]) {
    ui.vertical(|ui| {
        ui.set_width(226.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        let (r, resp) = ui.allocate_exact_size(vec2(226.0, 66.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 3.0, BG);
        p.text(r.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, title, FontId::proportional(12.0), INK);
        let g = p.layout_no_wrap(now.into(), FontId::proportional(11.0), DIM);
        p.galley(pos2((r.right() - 6.0 - g.size().x).max(r.left() + 62.0), r.top() + 5.0), g, DIM);
        let b = Rect::from_min_max(r.min + vec2(4.0, 22.0), r.max - vec2(4.0, 3.0));
        p.hline(b.x_range(), b.center().y, Stroke::new(1.0, LINE));
        for (get, color) in lines {
            let mut run: Vec<Pos2> = vec![];
            for (i, s) in h.iter().enumerate() {
                match get(s) {
                    Some(v) => {
                        let x = b.right() - (h.len() - 1 - i) as f32 * b.width() / 119.0;
                        run.push(pos2(x, b.bottom() - (v / max.max(1e-6)).min(1.0) as f32 * b.height()));
                    }
                    None => _ = p.line(std::mem::take(&mut run), Stroke::new(1.5, *color)),
                }
            }
            p.line(run, Stroke::new(1.5, *color));
        }
        resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{title}: {now}")));
    });
}
fn live(a: &mut App, ui: &mut Ui) {
    let h = std::mem::take(&mut a.perf.history);
    match h.back() {
        None => _ = note(ui, "Collecting numbers…"),
        Some(s) => {
            egui::Grid::new("graphs").spacing([10.0, 8.0]).show(ui, |ui| {
                graph(
                    ui,
                    &h,
                    "Processor",
                    &format!("{}, this app {}", pc(s.cpu), pc(s.app)),
                    100.0,
                    &[(|s| Some(s.cpu), BLUE), (|s| Some(s.app), MARK)],
                );
                let t = if s.gpu.is_some() {
                    format!("{}, this app {}", pc(s.gpu), pc(s.gpu_app))
                } else {
                    "Not reported by your system".into()
                };
                graph(ui, &h, "Graphics", &t, 100.0, &[(|s| s.gpu, BLUE), (|s| s.gpu_app, MARK)]);
                ui.end_row();
                let t = format!("{} of {}, app {}", gb(s.mem), gb(s.mem_total), gb(s.mem_app));
                graph(ui, &h, "Memory", &t, s.mem_total, &[(|s| Some(s.mem), BLUE), (|s| Some(s.mem_app), MARK)]);
                let (t, max) = match (s.export, s.fps) {
                    (Some(e), _) => (format!("{e:.0} fps"), h.iter().filter_map(|x| x.export).fold(30.0, f64::max)),
                    (_, Some(f)) => (format!("{f:.0} of {:.0} fps", s.want), h.iter().map(|x| x.want).fold(30.0, f64::max)),
                    _ => ("Not playing".into(), 30.0),
                };
                graph(ui, &h, if s.export.is_some() { "Export speed" } else { "Playback" }, &t, max, &[(|s| s.export.or(s.fps), MARK)]);
                ui.end_row();
                if s.disk.is_some() {
                    graph(ui, &h, "Disk", &format!("{}, {:.0} MB/s", pc(s.disk), s.disk_rate / 1e6), 100.0, &[(|s| s.disk, BLUE)]);
                }
                if s.gpu.is_some() {
                    graph(
                        ui,
                        &h,
                        "Video engine",
                        &format!("Decoding {}, encoding {}", pc(s.dec), pc(s.enc)),
                        100.0,
                        &[(|s| s.dec, BLUE), (|s| s.enc, MARK)],
                    );
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                for (c, t) in [(BLUE, "Whole computer"), (MARK, "This app")] {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, c);
                    ui.label(dim(t));
                    ui.add_space(8.0);
                }
            });
        }
    }
    a.perf.history = h;
    ui.add_space(4.0);
    ui.label(bold("What's slowing playback down?"));
    if a.perf.findings.is_none() {
        note(ui, "Tests the frame under the playhead, one clip and effect at a time. Move the playhead to where it stutters first.");
    }
    let t = if a.perf.busy {
        "Testing…"
    } else if a.perf.findings.is_some() {
        "Test again"
    } else {
        "Test this frame"
    };
    if primary(ui, !a.perf.busy, t).clicked() {
        a.analyze();
    }
    let Some((at, l)) = a.perf.findings.take() else { return };
    note(ui, format!("Tested at {}", timecode(at, a.seq().fps)));
    let mut go: Option<&Fix> = None;
    for x in &l {
        let edge = if x.bad { RED } else { LINE };
        Frame::new().fill(RAISE).stroke(Stroke::new(1.0, edge)).corner_radius(3).inner_margin(8).show(ui, |ui| {
            ui.set_width(440.0);
            ui.horizontal(|ui| {
                ui.label(bold(&x.title));
                if let Some(ms) = x.ms {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(dim(format!("{ms:.*} ms", if ms < 10.0 { 1 } else { 0 })))
                    });
                }
            });
            note(ui, &x.detail);
            if let Some((t, f)) = &x.fix
                && super::inspector::little(ui, t)
            {
                go = Some(f);
            }
        });
    }
    if let Some(f) = go {
        a.fix(f);
    }
    a.perf.findings.get_or_insert((at, l));
}
fn computer(a: &mut App, ui: &mut Ui) {
    super::deliver::ask_encoders(a);
    let line = |ui: &mut Ui, l: &str, t: &str| {
        ui.horizontal(|ui| {
            ui.add_sized([LABEL, 20.0], Label::new(dim(l)).halign(Align::LEFT));
            ui.add(Label::new(t).wrap());
        });
    };
    if let Some(c) = &a.perf.computer {
        line(ui, "Processor", &format!("{}, {} threads", c.cpu, c.threads));
        line(ui, "Graphics", &format!("{}{}", c.gpu, if c.software { " (drawn by the processor)" } else { "" }));
        if !c.driver.is_empty() {
            line(ui, "Driver", &c.driver);
        }
        if let Some(s) = a.perf.history.back() {
            line(ui, "Memory", &gb(s.mem_total));
        }
        line(ui, "System", &c.os);
        if let Some(f) = a.perf.history.back().and_then(|s| s.free) {
            line(ui, "Cache drive", &format!("{} free", gb(f)));
        }
    }
    ui.add_space(6.0);
    ui.label(bold("Fast export with the graphics chip"));
    let Some(l) = a.exports.encoders.get() else {
        note(ui, "Trying the encoders…");
        return;
    };
    for (name, k) in [("H.264", "h264"), ("H.265", "hevc"), ("AV1", "av1")] {
        let works: Vec<&str> = [("nvenc", "NVIDIA"), ("amf", "AMD"), ("qsv", "Intel")]
            .iter()
            .filter(|x| l.contains(&format!("{k}_{}", x.0)))
            .map(|x| x.1)
            .collect();
        line(ui, name, &if works.is_empty() { "No, uses the processor".into() } else { works.join(", ") });
    }
}
pub fn rules(a: &mut App, ui: &mut Ui) {
    let old = a.prefs.perf.clone();
    let r = &mut a.prefs.perf;
    let on = |ui: &mut Ui, v: &mut bool, l: &str, t: &str| {
        if let Some(n) = toggle(ui, *v, l) {
            *v = n;
        }
        note(ui, t);
        ui.add_space(3.0);
    };
    let Rules { readout, auto, min, hold, hints, proxies, memory } = r;
    on(
        ui,
        auto,
        "Lower preview quality when playback falls behind",
        "Returns to your chosen quality when you pause. Exports are never affected.",
    );
    if *auto {
        row(ui, "Lowest quality", |ui| {
            if let Some(v) = choose(ui, "lowest", min, &options(&[(0.5, "Half"), (0.25, "Quarter"), (0.125, "Low")]), 120.0) {
                *min = v;
            }
        });
    }
    on(ui, hold, "Pause AI work while playing", "Following, erasing and background removal wait, then carry on when you stop.");
    on(ui, proxies, "Make proxies when footage is too heavy to play", "Prepares a smaller stand-in on its own. Uses some disk space.");
    let idle = &mut a.prefs.auto_previews;
    let was = *idle;
    on(ui, idle, "Render heavy sections when idle", "Prepares demanding parts of the timeline after a few quiet seconds.");
    let changed = was != *idle;
    on(ui, memory, "Clear saved pictures when memory runs low", "Keeps the app stable when other programs need the memory.");
    on(ui, hints, "Tell me when playback struggles", "Shows a link under the picture that finds the cause.");
    on(ui, readout, "Show the live readout", "Processor, graphics and memory at the top of the window.");
    if a.prefs.perf != old || changed {
        if !a.prefs.perf.auto {
            a.perf.mul = 1.0;
        }
        a.prefs.save();
    }
}
