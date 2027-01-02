//! The jobs that run beside the editing: a small button at the top of the window, and the list that it opens.
use super::pre::*;
use crate::work::Task;
use std::sync::atomic::Ordering::Relaxed;

/// One job, whether it is an export or a task.
#[derive(Default)]
pub struct Row {
    pub id: Id,
    pub export: bool,
    pub title: String,
    /// What it is good for.
    pub about: String,
    pub running: bool,
    /// It rests while something plays.
    pub held: bool,
    /// From 0 to 1. 0 when it can't be told.
    pub part: f32,
    pub since: Option<f64>,
    pub left: Option<f64>,
    pub extra: String,
}
/// What a kind of task does, in a sentence.
fn about(kind: &str) -> &'static str {
    match kind {
        "audio" => "Prepares the sound for playing, and draws its waveform.",
        "proxy" => "Makes a smaller copy that plays smoothly. Exports use the original.",
        "preview" => "Renders heavy parts of the timeline, so that they play smoothly.",
        "select" => "Finds the outline of what you clicked.",
        "follow" => "Follows the selection through the clip.",
        "track" => "Finds how the marked part moves.",
        "faces" => "Finds every face, and follows it through the clip.",
        "erase" => "Fills the selection with what is behind it, picture by picture.",
        "matte" => "Separates people from the background, picture by picture.",
        "scenes" => "Looks for the places where the picture changes.",
        "beats" => "Listens for the beat of the music.",
        "asr" => "Listens to the sound and writes down what is said.",
        "sync" => "Compares the sound of the cameras to line them up.",
        "match" => "Compares the colors of both shots.",
        "clean" => "Takes noise and echo out of the voice.",
        "reframe" => "Finds what matters in the picture and keeps it in view.",
        "stabilize" => "Measures the shake, and makes a steady copy of the clip.",
        "smooth" => "Draws new pictures between the real ones for smooth slow motion.",
        "loudness" => "Measures the sound of the whole timeline.",
        "collect" => "Copies the project and all its files into one folder.",
        "model" | "update" => "Downloads from GitHub.",
        _ => "",
    }
}
fn row(t: &Arc<Task>) -> Row {
    let running = t.running.load(Relaxed);
    Row {
        id: t.id.clone(),
        export: false,
        title: t.label.clone(),
        about: crate::suite::words(about(t.kind)),
        running,
        held: t.held.load(Relaxed),
        part: t.progress(),
        since: t.since(),
        left: t.left(),
        extra: String::new(),
    }
}
/// Everything that runs or waits, the running ones first.
fn rows(a: &App) -> Vec<Row> {
    let mut l = a.exports.jobs();
    // A canceled one may need a moment to end.
    l.extend(a.work.list.iter().filter(|t| !t.stopped()).map(row));
    l.sort_by_key(|r| !r.running);
    l
}
fn cancel(a: &mut App, r: &Row) {
    if r.export {
        a.exports.cancel(&r.id);
    } else if let Some(t) = a.work.list.iter().find(|t| t.id == r.id) {
        t.stop();
    }
}
/// "42%, 1:20 left"
fn state(r: &Row) -> String {
    let mut l = vec![];
    if r.part > 0.0 {
        l.push(format!("{:.0}%", r.part * 100.0));
    }
    if r.held {
        l.push("paused while the video plays".into());
    } else {
        l.extend(r.left.map(|s| format!("{} left", length(s))));
        l.extend(Some(r.extra.clone()).filter(|e| !e.is_empty()));
    }
    l.extend(r.since.map(|s| format!("running for {}", length(s))));
    let mut s = l.join(", ");
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    s
}
/// A circle that fills up. Without a number, a part of it goes round.
fn ring(ui: &Ui, c: Pos2, r: f32, part: f32, color: Color32) {
    let p = ui.painter();
    p.circle_stroke(c, r, Stroke::new(2.0, Color32::from_gray(0x5a)));
    let (from, len) = if part > 0.0 { (0.0, part.min(1.0)) } else { ((ui.input(|i| i.time) * 0.8).fract() as f32, 0.25) };
    let n = (len * 40.0).ceil().max(2.0) as usize;
    let at = |i: usize| {
        let a = (from + len * i as f32 / n as f32 - 0.25) * std::f32::consts::TAU;
        c + r * vec2(a.cos(), a.sin())
    };
    p.add(Shape::line((0..=n).map(at).collect(), Stroke::new(2.0, color)));
}
fn id() -> egui::Id {
    egui::Id::unique("jobs")
}
/// The button. It is only there when there is something to tell, or while the list is open.
pub fn show(a: &mut App, ui: &mut Ui) {
    let l = rows(a);
    let open = egui::Popup::is_id_open(ui.ctx(), id());
    let bad = a.work.failed.len();
    if l.is_empty() && bad == 0 && !open {
        if a.busy > 0 || a.saving {
            ui.add(egui::Spinner::new().size(16.0));
        }
        return;
    }
    if !l.is_empty() {
        // Often enough for a clock. More would keep weak PCs busy.
        ui.ctx().request_repaint_after_secs(0.25);
    }
    let b = button(ui, &l, bad, open);
    // The button moves when the readout beside it changes. The open list stays, so that nobody clicks beside a cross.
    let at = ui.data_mut(|d| {
        if !open {
            d.insert_temp(id(), b.rect);
        }
        d.get_temp(id()).unwrap_or(b.rect)
    });
    egui::Popup::from_toggle_button_response(&b)
        .id(id())
        .anchor(egui::PopupAnchor::ParentRect(at))
        .align(egui::RectAlign::BOTTOM_END)
        .gap(6.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(Frame::new().fill(PANEL).stroke(Stroke::new(1.0, Color32::from_gray(0x4a))).corner_radius(6).inner_margin(12))
        .show(|ui| {
            ui.set_width(350.0);
            let tall = (ui.ctx().content_rect().height() - 120.0).clamp(120.0, 520.0);
            ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| list(a, ui, &l));
        });
}
fn button(ui: &mut Ui, l: &[Row], bad: usize, open: bool) -> Response {
    let first = l.first();
    let plural = if bad == 1 { "" } else { "s" };
    let title = match first {
        Some(r) => r.title.clone(),
        None if bad > 0 => format!("{bad} job{plural} failed"),
        None => "All jobs are done".into(),
    };
    let end = match first {
        Some(r) if r.held => "Paused".into(),
        Some(r) if r.part > 0.0 => format!("{:.0}%", r.part * 100.0),
        _ => String::new(),
    };
    let more = if l.len() > 1 { format!("+{}", l.len() - 1) } else { String::new() };
    let red = bad > 0 && first.is_none();
    let font = FontId::proportional(12.0);
    fonts_for(ui.ctx(), &title);
    let text = |s: &str, c: Color32| ui.painter().layout_no_wrap(s.into(), font.clone(), c);
    let (end, more) = (text(&end, DIM), text(&more, INK));
    // The number keeps its place, so that the button doesn't jitter.
    let mut end_w = if end.size().x > 0.0 { end.size().x.max(26.0) + 8.0 } else { 0.0 };
    let mut more_w = if more.size().x > 0.0 { more.size().x + 16.0 } else { 0.0 };
    let sign = if first.is_some() || red { 24.0 } else { 8.0 };
    // In a narrow window the name goes first, then the count, then the number.
    let room = ui.available_width().min(270.0) - sign - 4.0;
    let mut name_w = room - end_w - more_w - 6.0;
    if name_w < 50.0 {
        name_w = 0.0;
        if end_w + more_w > room {
            more_w = 0.0;
        }
        if end_w > room {
            end_w = 0.0;
        }
    }
    let t = WidgetText::from(RichText::new(&title).font(font.clone()).color(if red { BAD } else { INK })).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        name_w,
        Font::Body,
    );
    let t_w = if name_w > 0.0 { t.size().x + 8.0 } else { 0.0 };
    let w = sign + t_w + end_w + more_w + 2.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    let p = ui.painter().with_clip_rect(r.expand(2.0).intersect(ui.clip_rect()));
    p.rect_filled(r, 5.0, if resp.hovered() || open { RAISE2 } else { RAISE });
    if resp.has_focus() {
        p.rect_stroke(r, 5.0, Stroke::new(1.5, MARK), StrokeKind::Outside);
    }
    let y = r.center().y;
    match first {
        Some(j) => ring(ui, pos2(r.left() + 13.0, y), 5.0, j.part, if j.held { DIM } else { MARK }),
        None if red => _ = p.circle_filled(pos2(r.left() + 13.0, y), 4.0, BAD),
        None => {}
    }
    let mut x = r.left() + sign;
    for (g, step) in [(t, t_w), (end, end_w)] {
        if step > 0.0 {
            p.galley(pos2(x, y - g.size().y / 2.0), g, INK);
        }
        x += step;
    }
    if more_w > 0.0 {
        let c = Rect::from_min_max(pos2(r.right() - more_w - 1.0, r.top() + 4.0), pos2(r.right() - 5.0, r.bottom() - 4.0));
        p.rect_filled(c, 8.0, Color32::from_gray(0x55));
        p.galley(c.center() - more.size() / 2.0, more, INK);
    }
    // One that failed stays visible beside those that run.
    if bad > 0 && !red {
        p.circle_filled(pos2(r.left() + 19.0, r.top() + 6.0), 3.0, BAD);
    }
    let said = if l.len() > 1 { format!("{title}, and {} more", l.len() - 1) } else { title };
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Jobs: {said}")));
    if open { resp } else { resp.on_hover_text(format!("{said}\nClick for details")) }
}
/// A title with something to click at its end.
fn head(ui: &mut Ui, t: String, action: Option<&str>) -> bool {
    let mut hit = false;
    ui.horizontal(|ui| {
        ui.label(bold(t));
        if let Some(t) = action {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| hit = link(ui, t).clicked());
        }
    });
    hit
}
/// A name, with a button at the right to cancel it.
fn name(ui: &mut Ui, t: RichText, title: &str, wraps: bool) -> bool {
    let mut hit = false;
    fonts_for(ui.ctx(), title);
    ui.horizontal_top(|ui| {
        let w = ui.available_width() - 30.0;
        ui.allocate_ui_with_layout(vec2(w, 22.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(w);
            let l = Label::new(t);
            ui.add(if wraps { l.wrap() } else { l.truncate() });
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| hit = ib(ui, "x", format!("Cancel: {title}"), false));
    });
    hit
}
fn list(a: &mut App, ui: &mut Ui, l: &[Row]) {
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing.y = 4.0;
    let (now, next): (Vec<&Row>, Vec<&Row>) = l.iter().partition(|r| r.running);
    if l.is_empty() && a.work.failed.is_empty() {
        ui.label(bold("All jobs are done"));
        note(ui, "Long jobs such as exports, transcribing and proxies appear here. You can keep editing meanwhile.");
        return;
    }
    if !now.is_empty() {
        head(ui, "Running now".into(), None);
    }
    for r in now {
        ui.push_id(&r.id, |ui| {
            Frame::new().fill(RAISE).corner_radius(4).inner_margin(Margin { left: 10, right: 6, top: 6, bottom: 8 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if name(ui, RichText::new(&r.title).color(INK), &r.title, true) {
                    cancel(a, r);
                }
                if r.part > 0.0 {
                    let (b, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 5.0), Sense::hover());
                    ui.painter().rect_filled(b, 2.5, BG);
                    let done = b.with_max_x(b.left() + b.width() * r.part.clamp(0.02, 1.0));
                    ui.painter().rect_filled(done, 2.5, if r.held { DIM } else { MARK });
                }
                ui.add(Label::new(RichText::new(state(r)).size(12.0).color(INK)).wrap());
                if !r.about.is_empty() {
                    note(ui, &r.about);
                }
            });
        });
    }
    if !next.is_empty() {
        ui.add_space(6.0);
        let all = (next.len() > 1).then_some("Cancel waiting jobs");
        if head(ui, format!("Waiting ({})", next.len()), all) {
            next.iter().for_each(|r| cancel(a, r));
        }
        let one = next.len() == 1;
        note(ui, if one { "It starts by itself." } else { "They start by themselves when it is their turn." });
        for r in next {
            ui.push_id(&r.id, |ui| {
                let hit = ui.scope(|ui| name(ui, RichText::new(&r.title).color(INK).size(12.5), &r.title, false));
                hit.response.on_hover_text(&r.about);
                if hit.inner {
                    cancel(a, r);
                }
            });
        }
    }
    if !a.work.failed.is_empty() {
        ui.add_space(if l.is_empty() { 0.0 } else { 6.0 });
        let clear = head(ui, format!("Failed ({})", a.work.failed.len()), Some("Clear"));
        for (t, e) in &a.work.failed {
            fonts_for(ui.ctx(), t);
            ui.add(Label::new(RichText::new(t).color(INK).size(12.5)).wrap());
            ui.add(Label::new(RichText::new(e).color(BAD).size(12.0)).wrap());
            ui.add_space(2.0);
        }
        if clear {
            a.work.failed.clear();
        }
    }
}
