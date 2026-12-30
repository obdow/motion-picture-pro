//! More than one window: panels that stand on their own, and the picture alone on a screen.
//!
//! All windows are drawn together with the main one, so they always show the same moment.
use super::pre::*;
use super::{shell, viewer};
use eframe::egui::{Modifiers, ViewportBuilder, ViewportCommand, ViewportId};
use eframe::egui_wgpu::RenderState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

/// A place in the main window that can become a window of its own. What it shows depends on the workspace.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Left,
    Right,
    Viewer,
    Timeline,
    Color,
    Mixer,
    Nodes,
}
impl Part {
    pub const ALL: [Part; 7] = [Part::Left, Part::Right, Part::Viewer, Part::Timeline, Part::Color, Part::Mixer, Part::Nodes];
    pub fn name(self) -> &'static str {
        match self {
            Part::Left => "Left panel",
            Part::Right => "Right panel",
            Part::Viewer => "Program monitor",
            Part::Timeline => "Timeline",
            Part::Color => "Color controls",
            Part::Mixer => "Mixer",
            Part::Nodes => "Nodes",
        }
    }
    /// What it shows right now.
    fn title(self, w: Workspace) -> &'static str {
        match (self, w) {
            (Part::Left, Workspace::Edit | Workspace::Audio) => "Media and effects",
            (Part::Left, Workspace::Color) => "Looks",
            (Part::Left, Workspace::Captions) => "Captions",
            (Part::Left, Workspace::Deliver) => "Export settings",
            (Part::Right, Workspace::Edit) => "Inspector",
            (Part::Right, Workspace::Color) => "Scopes",
            (Part::Right, Workspace::Audio) => "Sound of the clip",
            (Part::Right, Workspace::Captions) => "Caption style",
            (Part::Right, Workspace::Deliver) => "Export queue",
            _ => self.name(),
        }
    }
    fn least(self) -> Vec2 {
        match self {
            Part::Left | Part::Right => vec2(260.0, 320.0),
            Part::Viewer => vec2(440.0, 320.0),
            Part::Timeline => vec2(680.0, 220.0),
            Part::Color => vec2(860.0, 300.0),
            Part::Mixer => vec2(420.0, 230.0),
            Part::Nodes => vec2(360.0, 240.0),
        }
    }
    fn id(self) -> ViewportId {
        ViewportId(egui::Id::unique(("window", self)))
    }
}
/// Where a panel's window is or was, in pixels of the whole desktop: its corner, and its size without the frame.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Place {
    pub part: Part,
    pub out: bool,
    pub at: Option<[i32; 4]>,
    #[serde(default)]
    pub max: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    /// Windows' own name for it.
    pub name: String,
    pub at: [i32; 4],
}
impl Screen {
    fn read(l: &str) -> Option<Screen> {
        let mut w = l.split_whitespace();
        let name = w.next()?.to_string();
        let n: Vec<i32> = w.filter_map(|v| v.parse().ok()).collect();
        Some(Screen { name, at: n.try_into().ok()? })
    }
}
/// The screen that holds the middle of a window.
fn screen_of(l: &[Screen], at: [i32; 4]) -> Option<usize> {
    let (x, y) = (at[0] + at[2] / 2, at[1] + at[3] / 2);
    l.iter().position(|s| x >= s.at[0] && x < s.at[0] + s.at[2] && y >= s.at[1] && y < s.at[1] + s.at[3])
}
/// Whether enough of the title bar is on a screen to take hold of it.
fn reachable(l: &[Screen], at: [i32; 4]) -> bool {
    let over = |a: i32, n: i32, b: i32, m: i32| (a + n).min(b + m) - a.max(b);
    l.is_empty() || l.iter().any(|s| over(at[0], at[2], s.at[0], s.at[2]) >= 100 && over(at[1], 30, s.at[1], s.at[3]) >= 20)
}
/// The middle of a screen, and no larger than it.
fn centered(s: &Screen, w: i32, h: i32) -> [i32; 4] {
    let (w, h) = (w.min(s.at[2] * 9 / 10), h.min(s.at[3] * 8 / 10));
    [s.at[0] + (s.at[2] - w) / 2, s.at[1] + (s.at[3] - h) / 2, w, h]
}
/// Moves a window so far that all of it is on the screen, with room for its frame.
fn inside(s: &Screen, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
    let (w, h) = (w.min(s.at[2] - 40), h.min(s.at[3] - 120));
    [x.min(s.at[0] + s.at[2] - w - 20).max(s.at[0]), y.min(s.at[1] + s.at[3] - h - 90).max(s.at[1]), w, h]
}
/// Keeps the size of a window from before it filled the screen, but follows it to another one.
fn keep(l: &[Screen], old: Option<[i32; 4]>, now: [i32; 4], max: bool) -> Option<[i32; 4]> {
    if !max {
        return Some(now);
    }
    let (here, before) = (screen_of(l, now), old.and_then(|o| screen_of(l, o)));
    match (here, old) {
        (Some(i), Some(o)) if before != here => Some(centered(&l[i], o[2], o[3])),
        (Some(i), None) => Some(centered(&l[i], now[2] * 3 / 4, now[3] * 3 / 4)),
        _ => old,
    }
}
/// What the mouse carries while it is over some window. Windows tells only the one where it began.
#[derive(Default)]
struct Hand {
    from: Option<ViewportId>,
    /// In pixels of the desktop.
    at: Pos2,
    keys: Modifiers,
    up: bool,
    /// It was let go of over another window, which finds it now.
    drop: bool,
}
struct Open {
    b: ViewportBuilder,
    want: Option<[i32; 4]>,
    age: u8,
}
pub struct Windows {
    list: Box<dyn Fn() -> Vec<Screen>>,
    pub screens: Vec<Screen>,
    looked: Option<Instant>,
    #[cfg_attr(not(windows), allow(dead_code))]
    main: isize,
    /// The inside of every window, in pixels of the desktop.
    inside: HashMap<ViewportId, Rect>,
    /// Where the panels were in the main window.
    pub slots: HashMap<Part, Rect>,
    open: HashMap<Part, Open>,
    hand: Hand,
    down: bool,
    /// How often a pressed button was not pressed any more.
    lost: u8,
    focus: ViewportId,
    /// Since when the picture fills a screen.
    video: Option<Instant>,
    checked: bool,
    /// The main window was there first.
    begun: bool,
    /// Counts what was drawn in other windows, for the check that runs by itself.
    pub drawn: u64,
}
impl Windows {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let w = cc.winit_window().cloned();
        // For tests: a file with a line for every screen, its name, place and size.
        let told = std::env::var("MPP_SCREENS").ok();
        let list = move || {
            if let Some(t) = told.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
                return t.lines().filter_map(Screen::read).collect();
            }
            let Some(w) = &w else { return vec![] };
            let mut l = vec![];
            for m in w.available_monitors() {
                let (p, s) = (m.position(), m.size());
                l.push(Screen { name: m.name().unwrap_or_else(|| l.len().to_string()), at: [p.x, p.y, s.width as i32, s.height as i32] });
            }
            l
        };
        Windows {
            list: Box::new(list),
            screens: vec![],
            looked: None,
            main: own_window(cc),
            inside: HashMap::new(),
            slots: HashMap::new(),
            open: HashMap::new(),
            hand: Hand::default(),
            down: false,
            lost: 0,
            focus: ViewportId::ROOT,
            video: None,
            checked: false,
            begun: false,
            drawn: 0,
        }
    }
    fn look(&mut self) {
        if self.looked.is_none_or(|t| t.elapsed().as_millis() > 1000) {
            self.screens = (self.list)();
            self.looked = Some(Instant::now());
        }
    }
    /// For the check that runs by itself: opens some windows, or closes them. Nothing of it is saved.
    pub fn try_out(&mut self, p: &mut crate::prefs::Prefs, on: bool) {
        p.windows = [Part::Timeline, Part::Left].map(|part| Place { part, out: on, at: None, max: false }).into();
        p.video = self.screens.last().map(|s| s.name.clone());
        p.video_on = on;
    }
    pub fn count(&self) -> usize {
        self.open.len() + self.video.is_some() as usize
    }
    /// How many windows Windows minimizes together with the main one.
    pub fn owned(&self) -> Option<usize> {
        owned(self.main)
    }
    /// The window under the mouse. Those of the panels lie above the main one.
    fn over(&self) -> Option<ViewportId> {
        let there = |i: &ViewportId| self.inside.get(i).is_some_and(|r| r.contains(self.hand.at));
        let from = self.hand.from.filter(|i| *i != ViewportId::ROOT && there(i));
        from.or_else(|| self.inside.keys().find(|i| **i != ViewportId::ROOT && there(i)).copied())
            .or_else(|| Some(ViewportId::ROOT).filter(there))
    }
}
/// Position and size of the window that is being drawn, in pixels, when Windows says it.
fn place_of(ctx: &Context) -> Option<([i32; 4], bool)> {
    let k = ctx.pixels_per_point();
    ctx.input(|i| {
        let v = i.viewport();
        let (o, n) = (v.outer_rect?, v.inner_rect?);
        // A minimized window is far away from every screen.
        if v.minimized == Some(true) || n.width() < 2.0 {
            return None;
        }
        let all = v.maximized == Some(true) || v.fullscreen == Some(true);
        Some(([o.min.x * k, o.min.y * k, n.width() * k, n.height() * k].map(|v| v.round() as i32), all))
    })
}
/// Every window begins with this.
pub fn note(a: &mut App, ctx: &Context) {
    let (id, k) = (ctx.viewport_id(), ctx.pixels_per_point());
    let (inner, down, up, keys, focus) = ctx.input(|i| {
        let v = i.viewport();
        (v.inner_rect, i.pointer.any_down(), i.pointer.primary_released(), i.modifiers, v.focused == Some(true))
    });
    let w = &mut a.win;
    w.down |= down;
    if focus {
        w.focus = id;
    }
    let Some(n) = inner else { return };
    let r = Rect::from_min_size(n.min * k, n.size() * k);
    w.inside.insert(id, r);
    // egui does not hear about a button that is let go of outside of the window where it was pressed.
    let mut up = up;
    if cfg!(windows) && down && mouse(ctx).is_some_and(|p| !Rect::from_min_size(Pos2::ZERO, n.size()).contains(p)) {
        ctx.request_repaint_after_secs(0.04);
        if any_button() {
            w.lost = 0;
        } else {
            w.lost += 1;
            up = true;
            if w.lost > 2 {
                w.lost = 0;
                ctx.input_mut(|i| i.pointer = Default::default());
                ctx.stop_dragging();
            }
        }
    }
    if a.ui.dnd.is_some() && (down || up) {
        // Letting go outside of the window can come together with the news that the mouse left it.
        if let Some(p) = mouse(ctx) {
            (w.hand.from, w.hand.at) = (Some(id), r.min + p.to_vec2() * k);
        }
        w.hand.keys = keys;
        w.hand.up |= up;
    }
}
/// Where the mouse is with what it carries, also when it began in another window.
pub fn carried_to(a: &App, ui: &Ui) -> Option<Pos2> {
    let (id, w) = (ui.ctx().viewport_id(), &a.win);
    if a.ui.dnd.is_none() || w.hand.from.is_none() {
        return ui.input(|i| i.pointer.latest_pos());
    }
    if w.over() != Some(id) {
        return None;
    }
    if w.hand.from == Some(id) {
        return ui.input(|i| i.pointer.latest_pos());
    }
    let r = w.inside.get(&id)?;
    Some(((w.hand.at - r.min) / ui.ctx().pixels_per_point()).to_pos2())
}
/// Whether it was let go of just now.
pub fn let_go(a: &App, ui: &Ui) -> bool {
    let id = ui.ctx().viewport_id();
    if a.ui.dnd.is_some() && a.win.hand.from.is_some_and(|f| f != id) {
        return a.win.hand.drop && a.win.over() == Some(id);
    }
    ui.input(|i| i.pointer.primary_released())
}
/// The keys that are held while something is carried.
pub fn held(a: &App, ui: &Ui) -> Modifiers {
    if a.ui.dnd.is_some() && a.win.hand.from.is_some() { a.win.hand.keys } else { ui.input(|i| i.modifiers) }
}
/// Whether messages belong into this window.
pub fn has_focus(a: &App, ctx: &Context) -> bool {
    a.win.focus == ctx.viewport_id()
}
pub fn is_out(a: &App, p: Part) -> bool {
    a.prefs.windows.iter().any(|w| w.part == p && w.out)
}
/// Takes a panel out of the main window, or puts it back.
pub fn set_out(a: &mut App, p: Part, out: bool) {
    match a.prefs.windows.iter_mut().find(|w| w.part == p) {
        Some(w) => w.out = out,
        None => a.prefs.windows.push(Place { part: p, out, at: None, max: false }),
    }
    a.prefs.save();
    a.ctx.request_repaint_of(ViewportId::ROOT);
}
/// The screen for the picture: the last one that was chosen, or another one than the main window's.
fn best_screen(a: &App) -> Option<String> {
    let l = &a.win.screens;
    let own = main_screen(a);
    let last = a.prefs.video.as_ref().filter(|n| l.iter().any(|s| s.name == **n)).cloned();
    last.or_else(|| l.iter().enumerate().find(|(i, _)| Some(*i) != own).map(|(_, s)| s.name.clone()))
        .or_else(|| Some(l.first()?.name.clone()))
}
fn main_screen(a: &App) -> Option<usize> {
    let r = a.win.inside.get(&ViewportId::ROOT)?;
    screen_of(&a.win.screens, [r.min.x, r.min.y, r.width(), r.height()].map(|v| v as i32))
}
pub fn toggle_video(a: &mut App) {
    let to = if a.prefs.video_on { None } else { best_screen(a) };
    show_video(a, to);
}
fn show_video(a: &mut App, on: Option<String>) {
    a.prefs.video_on = on.is_some();
    a.prefs.video = on.or(a.prefs.video.take());
    a.win.video = None;
    a.prefs.save();
    a.ctx.request_repaint_of(ViewportId::ROOT);
}
pub fn menu(a: &mut App, ui: &mut Ui) {
    let on = a.prefs.video_on;
    shell::cmd(a, ui, "video", "Full-screen video", true, on);
    let own = main_screen(a);
    ui.menu_button("     Screen for the video", |ui| {
        for (i, s) in a.win.screens.clone().into_iter().enumerate() {
            let here = if own == Some(i) { " (this one)" } else { "" };
            let t = format!("Screen {}, {} × {}{here}", i + 1, s.at[2], s.at[3]);
            if shell::item(ui, &t, "", true, on && a.prefs.video.as_ref() == Some(&s.name)) {
                show_video(a, Some(s.name));
            }
        }
    });
    ui.separator();
    ui.add_enabled(false, Label::new(RichText::new("     In a window of its own").size(12.0)));
    for p in Part::ALL {
        let out = is_out(a, p);
        if shell::item(ui, p.name(), "", true, out) {
            set_out(a, p, !out);
        }
    }
    ui.separator();
    if shell::plain(ui, "Put all panels back", Part::ALL.iter().any(|p| is_out(a, *p))) {
        Part::ALL.iter().for_each(|p| set_out(a, *p, false));
    }
}
/// Brings the main window back when its screen is gone.
pub fn check_main(a: &mut App, ctx: &Context) {
    a.win.look();
    let Some((at, max)) = place_of(ctx) else { return };
    if a.win.checked && a.win.looked.is_none_or(|t| t.elapsed().as_millis() > 50) {
        return;
    }
    a.win.checked = true;
    if !max
        && !reachable(&a.win.screens, at)
        && let Some(s) = a.win.screens.first()
    {
        let ([x, y, w, h], k) = (centered(s, at[2], at[3]).map(|v| v as f32), ctx.pixels_per_point());
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::OuterPosition(pos2(x, y) / k));
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::InnerSize(vec2(w, h) / k));
    }
}
/// For the settings: where the main window is.
pub fn main_place(a: &App, ctx: &Context) -> Option<([f32; 4], bool)> {
    let k = ctx.pixels_per_point();
    let (at, max) = place_of(ctx)?;
    let old = a.prefs.window.map(|w| w.map(|v| (v * k).round() as i32));
    keep(&a.win.screens, old, at, max).map(|w| (w.map(|v| v as f32 / k), max))
}
/// Draws all other windows.
pub fn show(a: &mut App, ctx: &Context, r: &RenderState) {
    if !a.win.begun {
        a.win.begun = true;
        // At the start the picture must not cover the main window.
        let there = a.prefs.video.as_ref().and_then(|n| a.win.screens.iter().position(|s| s.name == *n));
        a.prefs.video_on &= there.is_some() && there != main_screen(a);
        ctx.request_repaint();
        return;
    }
    for i in 0..a.prefs.windows.len() {
        let w = a.prefs.windows[i];
        if w.out {
            panel(a, ctx, r, i, w);
        } else if a.win.open.remove(&w.part).is_some() {
            a.win.inside.remove(&w.part.id());
            a.win.focus = ViewportId::ROOT;
        }
    }
    video(a, ctx, r);
    // What was carried is gone when no window knows about it any more.
    let (down, over) = (std::mem::take(&mut a.win.down), a.win.over());
    let h = &mut a.win.hand;
    if a.ui.dnd.is_some() && h.up && !h.drop && over.is_some() && over != h.from {
        (h.up, h.drop) = (false, true);
        ctx.request_repaint();
    } else if a.ui.dnd.is_none() || h.up || h.drop || !down {
        a.ui.dnd = None;
        *h = Hand::default();
    }
}
fn panel(a: &mut App, ctx: &Context, r: &RenderState, i: usize, w: Place) {
    let (p, k) = (w.part, ctx.pixels_per_point());
    if !a.win.open.contains_key(&p) {
        let l = &a.win.screens;
        let main = a.win.inside.get(&ViewportId::ROOT).copied().unwrap_or(Rect::from_min_size(pos2(60.0, 60.0), vec2(1200.0, 800.0) * k));
        let slot = a.win.slots.get(&p).copied().unwrap_or(Rect::from_min_size(pos2(80.0, 80.0), vec2(900.0, 420.0)));
        // The first time it opens a little beside the place that it had.
        let size = slot.size().max(p.least()) * k;
        let q = main.min + (slot.min.to_vec2() + vec2(30.0, 30.0)) * k;
        let new = [q.x, q.y, size.x, size.y].map(|v| v.round() as i32);
        let mut at = w.at.unwrap_or_else(|| screen_of(l, new).map_or(new, |s| inside(&l[s], new)));
        if !reachable(l, at) {
            let s = main_screen(a).unwrap_or(0);
            at = l.get(s).map_or(new, |s| centered(s, at[2], at[3]));
        }
        let [x, y, sx, sy] = at.map(|v| v as f32 / k);
        let b = ViewportBuilder::default()
            .with_icon(logo())
            .with_min_inner_size(p.least())
            .with_inner_size([sx, sy])
            .with_position([x, y])
            .with_drag_and_drop(true);
        a.win.open.insert(p, Open { b, want: Some(at), age: 0 });
    }
    let b = a.win.open[&p].b.clone().with_title(format!("{} - Motion Picture Pro", p.title(a.ui.workspace)));
    let blocked = a.ui.dialog.is_some();
    let close = ctx.show_viewport_immediate(p.id(), b, |ui, _| {
        let c = ui.ctx().clone();
        settle(a, &c, i, w);
        note(a, &c);
        a.win.drawn += 1;
        if blocked {
            ui.disable();
        }
        shell::keys(a, &c);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, LINE);
        shell::part(a, ui, r, p, all);
        shell::finish(a, ui);
        c.input(|i| i.viewport().close_requested())
    });
    if !blocked && a.ui.dialog.is_some() {
        // Dialogs open in the main window.
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        ctx.request_repaint();
    }
    if close {
        set_out(a, p, false);
    }
}
/// A new window goes exactly where it was, also when screens have different scales. Later its place is remembered.
fn settle(a: &mut App, c: &Context, i: usize, w: Place) {
    let k = c.pixels_per_point();
    let Some((at, max)) = place_of(c) else { return };
    let Some(o) = a.win.open.get_mut(&w.part) else { return };
    if o.age < 8 {
        o.age += 1;
        c.request_repaint();
        if o.age == 1 {
            belongs_to(a.win.main);
        }
        let Some(want) = o.want else { return };
        let off = |i: usize| (want[i] - at[i]).abs() > 1;
        // First to its screen, because the scale depends on it.
        match o.age {
            2 | 4 if off(0) || off(1) => {
                c.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(want[0] as f32, want[1] as f32) / k));
            }
            3 | 5 if off(2) || off(3) => c.send_viewport_cmd(ViewportCommand::InnerSize(vec2(want[2] as f32, want[3] as f32) / k)),
            7 if w.max => c.send_viewport_cmd(ViewportCommand::Maximized(true)),
            _ => {}
        }
        return;
    }
    let l = &a.win.screens;
    if !max && !reachable(l, at) {
        // Its screen is gone.
        if let Some(s) = main_screen(a).or(Some(0)).and_then(|s| a.win.screens.get(s)) {
            let want = Some(centered(s, at[2], at[3]));
            let o = a.win.open.get_mut(&w.part).unwrap();
            (o.want, o.age) = (want, 1);
            c.request_repaint();
        }
        return;
    }
    let p = &mut a.prefs.windows[i];
    (p.at, p.max) = (keep(l, p.at, at, max), max);
}
/// The picture alone, on a whole screen.
fn video(a: &mut App, ctx: &Context, r: &RenderState) {
    let id = ViewportId(egui::Id::unique("video"));
    let was = a.win.video.is_some();
    let own = main_screen(a);
    let i = a.prefs.video.as_ref().filter(|_| a.prefs.video_on).and_then(|n| a.win.screens.iter().position(|s| s.name == *n));
    let gone = |a: &mut App| {
        a.win.video = None;
        if a.win.inside.remove(&id).is_some() {
            a.win.focus = ViewportId::ROOT;
        }
    };
    let Some(i) = i else {
        if was && a.prefs.video_on {
            a.error("The screen with the full-screen video was disconnected. The video comes back when you connect it again.");
        }
        return gone(a);
    };
    let since = *a.win.video.get_or_insert_with(Instant::now);
    // On another screen the keys stay with the main window.
    let b = ViewportBuilder::default()
        .with_title("Video - Motion Picture Pro")
        .with_icon(logo())
        .with_decorations(false)
        .with_active(own == Some(i))
        .with_monitor(i);
    let close = ctx.show_viewport_immediate(id, b, |ui, _| {
        let c = ui.ctx().clone();
        if !was {
            c.request_repaint();
            belongs_to(a.win.main);
        }
        note(a, &c);
        a.win.drawn += 1;
        viewer::full(a, ui, r, since.elapsed().as_secs_f32());
        // When a screen is disconnected, Windows moves this window over the others.
        if since.elapsed().as_secs() > 2 && place_of(&c).is_some_and(|(at, _)| screen_of(&a.win.screens, at) != Some(i)) {
            c.request_repaint_after_secs(0.3);
            if a.win.looked.is_some_and(|t| t.elapsed().as_millis() > 250) {
                a.win.looked = None;
            }
        }
        let end = c.input(|i| i.key_pressed(Press::Escape) || i.key_pressed(Press::F11) || i.viewport().close_requested());
        if !end {
            a.shortcuts();
        }
        end
    });
    if close {
        show_video(a, None);
    }
}
#[cfg(windows)]
fn own_window(cc: &eframe::CreationContext) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}
/// The other windows stay above the main one, and are minimized together with it.
#[cfg(windows)]
fn belongs_to(main: isize) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> i32 {
        // SAFETY: these only ask about a window that Windows just named, and `l` is the main window.
        unsafe {
            let main = l as HWND;
            let class = |w: HWND| {
                let mut b = [0u16; 64];
                let n = GetClassNameW(w, b.as_mut_ptr(), 64);
                b[..n.max(0) as usize].to_vec()
            };
            if w != main && GetWindow(w, GW_OWNER).is_null() && class(w) == class(main) {
                SetWindowLongPtrW(w, GWLP_HWNDPARENT, l);
            }
        }
        1
    }
    if main != 0 {
        // SAFETY: the function is called for each window of this thread before this one returns.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), main) };
    }
}
/// Whether a mouse button is down right now, in whatever window.
#[cfg(windows)]
fn any_button() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    // SAFETY: these only ask for the state of a key.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(*k as i32) } as u16 & 0x8000 != 0)
}
#[cfg(not(windows))]
fn any_button() -> bool {
    true
}
#[cfg(windows)]
fn owned(main: isize) -> Option<usize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> i32 {
        // SAFETY: `l` is the pair below, which waits for this.
        unsafe {
            let q = &mut *(l as *mut (isize, usize));
            q.1 += (IsWindowVisible(w) != 0 && GetWindow(w, GW_OWNER) as isize == q.0) as usize;
        }
        1
    }
    let mut q = (main, 0usize);
    // SAFETY: the function is called for each window of this thread before this one returns.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), (&raw mut q) as LPARAM) };
    Some(q.1)
}
#[cfg(not(windows))]
fn owned(_: isize) -> Option<usize> {
    None
}
#[cfg(not(windows))]
fn own_window(_: &eframe::CreationContext) -> isize {
    0
}
#[cfg(not(windows))]
fn belongs_to(_: isize) {}

#[cfg(test)]
mod tests {
    use super::*;
    fn two() -> Vec<Screen> {
        // The second one is on the left, so its positions are negative.
        vec![Screen { name: "A".into(), at: [0, 0, 1920, 1080] }, Screen { name: "B".into(), at: [-2560, -200, 2560, 1440] }]
    }
    #[test]
    fn windows_stay_reachable() {
        let l = two();
        assert!(reachable(&l, [100, 100, 800, 600]) && reachable(&l, [-2000, -100, 800, 600]));
        // Below the edge, too far to the side, and with the title bar above the screen.
        assert!(!reachable(&l, [100, 1075, 800, 600]) && !reachable(&l, [1900, 100, 800, 600]) && !reachable(&l, [500, -300, 400, 900]));
        // The left screen is unplugged.
        assert!(!reachable(&l[..1], [-2000, -100, 800, 600]));
        assert!(reachable(&[], [9000, 9000, 10, 10]), "without a list nothing is moved");
        for s in &l {
            for (w, h) in [(300, 300), (9000, 9000)] {
                let c = centered(s, w, h);
                let q = inside(s, [s.at[0] + 700, s.at[1] + 1000, w, h]);
                assert!(q[0] >= s.at[0] && q[1] >= s.at[1] && q[0] + q[2] <= s.at[0] + s.at[2] && q[1] + q[3] < s.at[1] + s.at[3], "{q:?}");
                assert!(reachable(&l, c) && screen_of(&l, c).is_some_and(|i| l[i] == *s), "{c:?}");
            }
        }
    }
    #[test]
    fn a_maximized_window_keeps_its_size() {
        let (l, small) = (two(), [100, 100, 800, 600]);
        assert_eq!(keep(&l, Some(small), [50, 50, 700, 500], false), Some([50, 50, 700, 500]));
        assert_eq!(keep(&l, Some(small), [0, 0, 1920, 1080], true), Some(small));
        let other = keep(&l, Some(small), [-2560, -200, 2560, 1440], true).unwrap();
        assert_eq!((screen_of(&l, other), other[2], other[3]), (Some(1), 800, 600));
    }
    #[test]
    fn places_survive_the_settings_file() {
        let p = crate::prefs::Prefs {
            windows: vec![Place { part: Part::Timeline, out: true, at: Some([-1500, 40, 1200, 500]), max: false }],
            video: Some("B".into()),
            video_on: true,
            ..Default::default()
        };
        let q: crate::prefs::Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert!(p == q);
        let old: crate::prefs::Prefs = serde_json::from_str("{}").unwrap();
        assert!(old.windows.is_empty() && !old.video_on);
    }
}
