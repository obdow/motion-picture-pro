//! Writing titles directly on the picture.
use super::pre::*;
use super::viewer::{Place2, ap};
use crate::compose::inv3;
use crate::paint::{carets, still_frame, title_box};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;

/// The title that is being written.
#[derive(Clone)]
pub struct Typing {
    pub clip: crate::model::Id,
    /// Which letters are chosen when the cursor appears. Empty once it is there.
    place: Option<(usize, usize)>,
    drag: bool,
    /// Writing began with a double click here. It chooses the word.
    pub at: Option<Pos2>,
}
fn field() -> egui::Id {
    egui::Id::unique("title on the picture")
}
impl App {
    /// Starts writing in a title. `all` chooses the whole text.
    pub fn start_typing(&mut self, id: &crate::model::Id, all: bool) {
        let Some(c) = self.seq().clip(id).cloned() else { return };
        let Some(t) = c.text.as_ref().filter(|_| c.kind == ClipKind::Text) else { return };
        self.pause();
        let n = t.text.chars().count();
        // Letters on their way in or out are hard to hit.
        let f = self.playhead() - c.start;
        if let Some(to) = still_frame(t, f, c.dur) {
            self.seek(c.start + to);
        }
        (self.ui.overlay, self.ui.tab) = (Overlay::Transform, Tab::Text);
        self.ui.typing = Some(Typing { clip: c.id.clone(), place: Some((if all { 0 } else { n }, n)), drag: false, at: None });
    }
    /// The letters that a change of the style is for. Nothing means the whole title.
    pub fn letters_of(&self, c: &Clip) -> Option<std::ops::Range<usize>> {
        let (id, a, b) = self.ui.letters.as_ref()?;
        let n = c.text.as_ref()?.text.chars().count();
        let r = *a.min(b)..(*a.max(b)).min(n);
        (*id == c.id && r.start < r.end).then_some(r)
    }
}
/// Escape ends the writing, and the title stays selected. Call before the shortcuts of the app.
pub fn keys(a: &mut App, ctx: &Context) {
    if a.ui.typing.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Press::Escape)) {
        (a.ui.typing, a.ui.letters) = (None, None);
        ctx.memory_mut(|m| m.surrender_focus(field()));
    }
}
/// The word around a letter.
fn word(t: &[char], i: usize) -> (usize, usize) {
    let kind = |c: char| {
        if c.is_whitespace() {
            0
        } else if c.is_alphanumeric() || c == '\'' || c == '’' {
            1
        } else {
            2
        }
    };
    let i = i.min(t.len().saturating_sub(1));
    let Some(k) = t.get(i).map(|c| kind(*c)) else { return (0, 0) };
    let a = (0..i).rev().find(|j| kind(t[*j]) != k).map_or(0, |j| j + 1);
    (a, (i..t.len()).find(|j| kind(t[*j]) != k).unwrap_or(t.len()))
}
/// Takes care of the mouse and the keys while a title is written. Says whether the click belonged to the text.
pub fn show(a: &mut App, ui: &mut Ui, r: Rect, k: f64, resp: &Response, l: &Place2) -> bool {
    let (Some(mut y), Some(t)) = (a.ui.typing.clone(), l.c.text.clone()) else { return false };
    let (sw, sh) = (a.seq().width as f64, a.seq().height as f64);
    let marks = carets(&t, sw, sh);
    let letters: Vec<char> = t.text.chars().collect();
    let n = letters.len();
    let on = |x: f64, y: f64| {
        let q = ap(&l.m, x / sw, y / sh);
        r.min + vec2((q[0] * k) as f32, (q[1] * k) as f32)
    };
    let inv = inv3(l.m);
    let inner = |q: Pos2| {
        let p = ap(&inv, (q.x - r.left()) as f64 / k, (q.y - r.top()) as f64 / k);
        [p[0] * sw, p[1] * sh]
    };
    // The letter whose left side is closest to a point.
    let nearest = |p: [f64; 2]| {
        let row = |c: &[f64; 3]| (c[1] - p[1]).max(p[1] - c[1] - c[2]).max(0.0);
        let best = marks.iter().map(row).fold(f64::MAX, f64::min);
        let on_row = marks.iter().enumerate().filter(|(_, c)| row(c) <= best + 0.01);
        on_row.min_by(|a, b| (a.1[0] - p[0]).abs().total_cmp(&(b.1[0] - p[0]).abs())).map_or(0, |x| x.0)
    };
    let id = field();
    let set = |ui: &Ui, from: usize, to: usize| {
        let mut s = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        s.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(to), secondary: CCursor::new(from), h_pos: None }));
        s.store(ui.ctx(), id);
    };
    let (mut from, mut to) = a.ui.letters.as_ref().filter(|x| x.0 == l.c.id).map_or((n, n), |x| (x.1.min(n), x.2.min(n)));
    if let Some((f, t)) = y.place.take() {
        (from, to) = (f, t);
        if let Some(p) = y.at.take().map(inner) {
            let i = nearest(p);
            (from, to) = word(&letters, if i > 0 && marks[i][0] > p[0] { i - 1 } else { i });
        }
        set(ui, from, to);
        ui.memory_mut(|m| m.request_focus(id));
    }

    // ---- the mouse
    let b = title_box(&t, sw, sh);
    let mouse = mouse_at(ui);
    let (pressed, down, m) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers));
    let over = mouse.filter(|_| resp.contains_pointer() || y.drag).map(inner);
    let room = 14.0 / k;
    let hit = over.filter(|p| p[0] > b[0] - room && p[0] < b[0] + b[2] + room && p[1] > b[1] - room && p[1] < b[1] + b[3] + room);
    if hit.is_some() || y.drag {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if pressed && resp.contains_pointer() {
        let Some(p) = hit else {
            (a.ui.typing, a.ui.letters) = (None, None);
            return false;
        };
        let i = nearest(p);
        if !m.shift {
            from = i;
        }
        (to, y.drag) = (i, true);
        set(ui, from, to);
        ui.memory_mut(|m| m.request_focus(id));
    } else if y.drag && down {
        if let Some(p) = mouse.map(inner) {
            let i = nearest(p);
            if i != to {
                to = i;
                set(ui, from, to);
            }
        }
    } else {
        y.drag = false;
    }
    if resp.triple_clicked() {
        (from, to) = (0, n);
        set(ui, from, to);
    } else if resp.double_clicked()
        && let Some(p) = hit
    {
        // The click can be on the right half of a letter.
        let i = nearest(p);
        (from, to) = word(&letters, if i > 0 && marks[i][0] > p[0] { i - 1 } else { i });
        set(ui, from, to);
    }

    // ---- the keys
    let focus = ui.memory(|m| m.has_focus(id));
    if focus {
        // Up and down follow the lines as they are broken here.
        for (key, by) in [(Press::ArrowUp, -1.0), (Press::ArrowDown, 1.0)] {
            let mut go = |shift: bool| {
                let mods = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
                if m.shift == shift && ui.input_mut(|i| i.consume_key(mods, key)) {
                    let c = marks[to];
                    let i = nearest([c[0], c[1] + c[2] / 2.0 + by * c[2]]);
                    from = if shift { from } else { i };
                    to = i;
                    set(ui, from, to);
                }
            };
            go(false);
            go(true);
        }
    }
    let c = marks[to.min(n)];
    let at = on(c[0], c[1]);
    let mut text = t.text.clone();
    // An invisible field does what fields do: keys, clipboard, and writing systems with their own windows.
    let spot = Rect::from_min_size(at, vec2(2.0, ((c[2] * k) as f32).clamp(8.0, 200.0)));
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(spot), |ui| {
            ui.set_clip_rect(Rect::from_min_size(at, Vec2::splat(1.0)));
            ui.set_opacity(0.0);
            TextEdit::multiline(&mut text).id(id).frame(Frame::NONE).desired_rows(1).desired_width(f32::INFINITY).show(ui)
        })
        .inner;
    let e = &out.response.response;
    e.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Text of the title"));
    if e.changed() {
        a.patch("Edit text", std::slice::from_ref(&l.c.id), true, |c| c.text.as_mut().into_iter().for_each(|t| t.set_text(&text)));
    }
    if let Some(q) = out.cursor_range.filter(|_| e.has_focus()) {
        (from, to) = (q.secondary.index.0, q.primary.index.0);
    }
    a.ui.letters = Some((l.c.id.clone(), from, to));

    // ---- what can be seen
    let p = ui.painter().with_clip_rect(ui.clip_rect());
    // After a change, the new text is drawn in the next frame.
    if !e.changed() {
        let frame = [(b[0], b[1]), (b[0] + b[2], b[1]), (b[0] + b[2], b[1] + b[3]), (b[0], b[1] + b[3])].map(|(x, y)| {
            let (dx, dy) = (if x > b[0] { 8.0 } else { -8.0 } / k, if y > b[1] { 8.0 } else { -8.0 } / k);
            on(x + dx, y + dy)
        });
        p.add(Shape::closed_line(frame.to_vec(), Stroke::new(1.0, MARK)));
        for i in from.min(to)..from.max(to).min(n) {
            let (q, z) = (marks[i], marks[i + 1]);
            // The last letter of a line, or a letter without width.
            if (q[1] - z[1]).abs() > 0.5 || q[0] == z[0] {
                continue;
            }
            let c = [(q[0], q[1]), (z[0], q[1]), (z[0], q[1] + q[2]), (q[0], q[1] + q[2])].map(|(x, y)| on(x, y));
            p.add(Shape::convex_polygon(
                c.to_vec(),
                Color32::from_rgba_unmultiplied(0x5a, 0x9a, 0xf0, if e.has_focus() { 85 } else { 30 }),
                Stroke::NONE,
            ));
        }
        let blink = ui.input(|i| i.time) % 1.06 < 0.56 || y.drag;
        if e.has_focus() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(265));
            if blink {
                let (o, u) = (on(c[0], c[1] + c[2] * 0.06), on(c[0], c[1] + c[2] * 0.94));
                p.line_segment([o, u], Stroke::new(3.5, Color32::from_black_alpha(140)));
                p.line_segment([o, u], Stroke::new(1.8, Color32::WHITE));
            }
        }
    } else {
        ui.ctx().request_repaint();
    }
    a.ui.typing = Some(y);
    true
}
