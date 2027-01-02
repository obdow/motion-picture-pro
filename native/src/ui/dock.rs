//! Shows the panels of a window as `desk.rs` arranges them, and lets them be moved.
use super::desk::{Desk, GAP, Key, Named, Panel, Side, Spot, Target, layouts};
use super::pre::*;
use super::shell::{item, pane, plain};
use super::windows::{carried_to, let_go};
use crate::work::Ask as _;
use eframe::egui::{Popup, ViewportCommand, ViewportId};
use eframe::egui_wgpu::RenderState;

impl App {
    /// Whether somebody can see a panel.
    pub fn seen(&self, p: Panel) -> bool {
        self.prefs.desk.seen(self.ui.workspace, p)
    }
    /// Opens a panel in this workspace, or brings it to the front.
    pub fn show_panel(&mut self, p: Panel) {
        let k = self.prefs.desk.show(self.ui.workspace, p);
        if self.ui.fill.is_some_and(|f| f != (k, p)) {
            self.ui.fill = None;
        }
        if let Some(id) = k {
            self.ctx.send_viewport_cmd_to(super::windows::view_of(id), ViewportCommand::Focus);
        }
        self.arranged();
    }
    /// The same, but goes to the workspace where it belongs when this one never had it.
    pub fn reveal(&mut self, p: Panel, home: Workspace) {
        if !self.prefs.desk.knows(self.ui.workspace, p) {
            self.workspace(home);
        }
        self.show_panel(p);
    }
    pub fn hide_panel(&mut self, p: Panel) {
        self.prefs.desk.hide(self.ui.workspace, p);
        match p {
            Panel::Source => {
                self.pause();
                self.prefs.desk.source = false;
                self.drop_source();
            }
            // Nobody should wonder later why one side is silent.
            Panel::Levels => {
                self.ui.solo = crate::player::Solo::Stereo;
                self.program.listen(self.ui.solo);
            }
            _ => {}
        }
        self.arranged();
    }
    pub fn toggle_panel(&mut self, p: Panel, home: Workspace) {
        if self.seen(p) { self.hide_panel(p) } else { self.reveal(p, home) }
    }
    /// Nothing is open in the source monitor any more.
    pub fn drop_source(&mut self) {
        if self.source.take().is_some() && self.ui.focus == Focus::Source {
            self.ui.focus = Focus::Timeline;
        }
        self.prefs.desk.close_source();
    }
    fn arranged(&mut self) {
        self.prefs.save();
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }
    /// One panel takes the whole window, until the same key is pressed again.
    pub fn fill_window(&mut self) {
        if self.ui.fill.take().is_some() {
            return;
        }
        let id = self.ctx.viewport_id();
        let at = self.ctx.input(|i| i.pointer.latest_pos());
        let l = self.win.slots.iter().filter(|(_, (k, _))| k.map_or(ViewportId::ROOT, super::windows::view_of) == id);
        let under = l.filter(|(_, (_, r))| at.is_some_and(|p| r.contains(p))).map(|(p, (k, _))| (*k, *p)).next();
        match under {
            Some(x) => self.fill(x),
            None => self.say("Point at a panel first"),
        }
    }
    fn fill(&mut self, x: (Key, Panel)) {
        self.ui.fill = Some(x);
        let k = self.keys_of("fill").first().cloned().unwrap_or_default();
        self.say(format!("Press {k} to see the other panels again"));
    }
    // ---- layouts ----------------------------------------------------------------------
    fn layout_named(&self, name: &str) -> Option<Desk> {
        self.prefs.layouts.iter().find(|l| l.name == name).map(|l| l.desk.clone()).or_else(|| Desk::made(name))
    }
    fn remember_layout(&mut self) {
        self.prefs.layout_before = Some(Named { name: self.prefs.layout.clone(), desk: self.prefs.desk.clone() });
    }
    fn set_layout(&mut self, name: &str, mut desk: Desk) {
        desk.check();
        self.remember_layout();
        (self.prefs.layout, self.prefs.desk, self.ui.fill) = (name.into(), desk, None);
        self.after_layout();
    }
    pub fn choose_layout(&mut self, name: &str) {
        if let Some(d) = self.layout_named(name) {
            self.set_layout(name, d);
        }
    }
    /// Panels that should be visible, but were not drawn. Only tests ask for this.
    pub fn missing_panels(&self) -> Vec<Panel> {
        let (d, w) = (&self.prefs.desk, self.ui.workspace);
        let keys = d.windows(w).map(|x| Some(x.id)).chain([None]);
        keys.flat_map(|k| d.fronts(w, k).into_iter().filter(move |p| self.win.slots.get(p).is_none_or(|s| s.0 != k))).collect()
    }
    fn after_layout(&mut self) {
        if self.source.is_none() {
            self.prefs.desk.close_source();
        }
        self.arranged();
    }
    /// Only the workspace that is open now. Windows that all workspaces have stay as they are.
    fn set_layout_here(&mut self, name: &str) {
        let Some(mut d) = self.layout_named(name) else { return };
        self.remember_layout();
        let w = self.ui.workspace as usize;
        let mut s = std::mem::take(&mut d.spaces[w]);
        if self.prefs.desk.shared.is_empty() {
            s.windows.append(&mut d.shared);
        }
        self.prefs.desk.spaces[w] = s;
        self.prefs.desk.check();
        self.ui.fill = None;
        self.after_layout();
    }
    fn save_layout(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if layouts().iter().any(|l| l.0 == name) {
            return self.error(format!("{name} comes with the app. Choose another name for your layout."));
        }
        self.prefs.layouts.retain(|l| l.name != name);
        self.prefs.layouts.push(Named { name: name.into(), desk: self.prefs.desk.clone() });
        self.prefs.layouts.sort_by(|a, b| super::library::natural(&a.name, &b.name));
        self.prefs.layout = name.into();
        self.arranged();
        self.done(format!("Saved the layout {name}"));
    }
    fn share_layout(&mut self) {
        let l = Named { name: self.prefs.layout.clone(), desk: self.prefs.desk.clone() };
        let name: String = l.name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new().set_title("Save the layout as a file").add_filter("Layout", &["mpplayout"]);
                let f = d.set_file_name(format!("{name}.mpplayout")).ask_save()?;
                Some(crate::prefs::write_safely(&f, serde_json::to_string_pretty(&l).unwrap_or_default().as_bytes()))
            },
            |a, r| match r {
                Some(Ok(())) => a.done("Saved the layout as a file"),
                Some(Err(e)) => a.error(format!("The layout could not be saved: {e}")),
                None => {}
            },
        );
    }
    fn open_layout(&mut self) {
        self.work.aside(
            || {
                let f = rfd::FileDialog::new().set_title("Open a layout").add_filter("Layout", &["mpplayout"]).ask_file()?;
                let t = std::fs::metadata(&f).ok().filter(|m| m.len() < 1_000_000).and_then(|_| std::fs::read_to_string(&f).ok());
                Some(t.and_then(|t| serde_json::from_str::<Named>(&t).ok()))
            },
            |a, r| match r {
                Some(Some(l)) => {
                    let made = layouts().iter().any(|x| x.0 == l.name);
                    let mut name: String = l.name.trim().chars().take(60).collect();
                    if made || name.is_empty() {
                        name += " (own)";
                    }
                    a.set_layout(&name, l.desk);
                    a.save_layout(name.trim());
                }
                Some(None) => a.error("This file has no layout that the app can read. Choose a file that ends in .mpplayout."),
                None => {}
            },
        );
    }
}
/// What its title says.
pub fn title(a: &App, p: Panel) -> String {
    match p {
        Panel::Program => a.seq().name.clone(),
        Panel::Source => a.source.as_ref().map_or("Source monitor".into(), |s| s.media.name.clone()),
        Panel::Angles => "Angles".into(),
        _ => p.name().into(),
    }
}
/// All panels of a window.
pub fn show(a: &mut App, ui: &mut Ui, r: &RenderState, key: Key, all: Rect) {
    let w = a.ui.workspace;
    ui.painter().rect_filled(all, 0.0, LINE);
    let mut plan = a.prefs.desk.plan(w, key, all);
    a.win.slots.retain(|_, (k, _)| *k != key);
    if let Some((k, p)) = a.ui.fill.filter(|f| f.0 == key) {
        match plan.spots.iter().find(|s| s.on == p).cloned() {
            Some(s) => (plan.spots, plan.bars) = (vec![Spot { r: all, ..s }], vec![]),
            // It was closed, or moved somewhere else.
            None => a.ui.fill = a.ui.fill.filter(|f| *f != (k, p)),
        }
    }
    if plan.spots.is_empty() {
        ui.painter().rect_filled(all, 0.0, BG);
        let t = "There are no panels in this window. The Window menu opens them here.";
        ui.painter().text(all.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.0), DIM);
    }
    let mut names = vec![];
    for s in &plan.spots {
        a.win.slots.insert(s.on, (key, s.r));
        let head = s.r.with_max_y((s.r.top() + s.head()).min(s.r.bottom()));
        if s.bare() {
            grip(a, ui, key, s, head)
        } else {
            names.append(&mut tabs(a, ui, key, s, head))
        }
        let body = s.r.with_min_y(head.bottom());
        if body.height() > 1.0 && body.width() > 1.0 {
            panel(a, ui, r, s.on, body);
        }
    }
    // Drawn last, so that they can be grabbed over the panels.
    for (i, b) in plan.bars.iter().enumerate() {
        let id = ui.scope_id().with(("bar", key, i));
        let resp = ui.interact(b.r.expand2(if b.row { vec2(2.0, 0.0) } else { vec2(0.0, 2.0) }), id, Sense::drag());
        let hot = resp.hovered() || resp.dragged();
        ui.painter().rect_filled(b.r, 0.0, if hot { Color32::from_rgb(0x5a, 0x4c, 0x1f) } else { LINE });
        let (d, end) = (resp.drag_delta(), resp.drag_stopped());
        resp.on_hover_cursor(if b.row { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
        let d = if b.row { d.x } else { d.y };
        if d != 0.0
            && let Some(t) = a.prefs.desk.tree_mut(w, key)
        {
            t.pull(b, d);
            ui.ctx().request_repaint();
        }
        if end {
            a.prefs.save();
        }
    }
    landing(a, ui, key, all, &plan.spots, &names);
}
fn panel(a: &mut App, ui: &mut Ui, r: &RenderState, p: Panel, all: Rect) {
    let fill = if matches!(p, Panel::Program | Panel::Source | Panel::Angles | Panel::Timeline) { BG } else { PANEL };
    let shelf = |a: &mut App, ui: &mut Ui, f: fn(&mut App, &mut Ui)| {
        ui.add_space(6.0);
        Frame::new().inner_margin(Margin { left: 8, right: 6, top: 0, bottom: 0 }).show(ui, |ui| f(a, ui));
    };
    pane(ui, all, fill, 0.0, p.key(), |ui| match p {
        Panel::Media => shelf(a, ui, super::library::bin),
        Panel::Effects => shelf(a, ui, super::library::effects),
        Panel::Transitions => shelf(a, ui, super::library::transitions),
        Panel::Titles => shelf(a, ui, super::library::titles),
        Panel::Templates => shelf(a, ui, super::library::templates),
        Panel::Inspector => super::inspector::show(a, ui),
        Panel::Source => super::viewer::source(a, ui, r),
        Panel::Program => super::viewer::program(a, ui, r),
        Panel::Angles => super::viewer::angles(a, ui, r),
        Panel::Timeline => super::shell::timeline(a, ui),
        Panel::Graph => super::curves::show(a, ui),
        Panel::Meter => super::sound::output(a, ui),
        Panel::Mixer => super::sound::mixer(a, ui),
        Panel::Levels => super::sound::levels(a, ui),
        Panel::Sound => super::sound::side(a, ui),
        Panel::Color => super::color::panel(a, ui),
        Panel::Looks => super::color::looks(a, ui),
        Panel::Scopes => super::color::scopes(a, ui),
        Panel::Nodes => super::nodes::show(a, ui),
        Panel::Captions => super::captions::panel(a, ui),
        Panel::Style => super::captions::style(a, ui),
        Panel::Export => super::deliver::settings(a, ui),
        Panel::Queue => super::deliver::queue(a, ui),
    });
}

// ---- titles --------------------------------------------------------------------------------
const HOW: &str = "Drag to move this panel. Right-click for more.";
fn lift(a: &mut App, l: Vec<Panel>, key: Key) {
    a.ui.fill = None;
    a.ui.dnd = Some(Dnd::Panels(l, key));
}
/// A thin line above panels without a title.
fn grip(a: &mut App, ui: &mut Ui, key: Key, s: &Spot, r: Rect) {
    ui.painter().rect_filled(r, 0.0, PANEL);
    let resp = ui.interact(r, ui.scope_id().with(("grip", s.on)), Sense::click_and_drag());
    let c = if resp.hovered() || resp.dragged() { MARK } else { Color32::from_gray(0x58) };
    let n = if r.width() < 60.0 { 3 } else { 5 };
    for i in 0..n {
        ui.painter().circle_filled(r.center() + vec2((i as f32 - (n - 1) as f32 / 2.0) * 5.0, 0.5), 1.1, c);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
    }
    let name = title(a, s.on);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Panel: {name}")));
    if resp.drag_started() {
        lift(a, s.tabs.clone(), key);
    }
    // Both buttons of the mouse open the same menu. Two menus on one place would both appear.
    let was = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    let open = if resp.secondary_clicked() { Some(true) } else { resp.clicked().then_some(!was) }.map(egui::SetOpenCommand::Bool);
    Popup::context_menu(&resp).open_memory(open).show(|ui| menu(a, ui, key, s));
    resp.on_hover_cursor(CursorIcon::Grab).on_hover_text(format!("{name}\n{HOW}"));
}
/// The names of the panels that share a place, and what the one in front has to say up here. Returns where the names are.
fn tabs(a: &mut App, ui: &mut Ui, key: Key, s: &Spot, r: Rect) -> Vec<(Panel, Rect)> {
    ui.painter().rect_filled(r, 0.0, PANEL);
    // The keys for playing work on this one.
    if s.on == Panel::Source && a.ui.focus == Focus::Source || s.on == Panel::Program && a.ui.focus != Focus::Source {
        ui.painter().rect_filled(r.with_max_y(r.top() + 2.0), 0.0, MARK);
    }
    let back = ui.interact(r, ui.scope_id().with(("head", s.on)), Sense::click_and_drag());
    if back.drag_started() {
        lift(a, s.tabs.clone(), key);
    }
    back.context_menu(|ui| menu(a, ui, key, s));
    let mut left = r.left() + 8.0;
    ui.scope_builder(
        UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 2.0))).id_salt(("extras", s.on)).layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (q, b) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::click());
            let c = if b.hovered() || b.has_focus() { Color32::WHITE } else { Color32::from_gray(0x78) };
            for i in 0..3 {
                ui.painter().circle_filled(q.center() + vec2(0.0, (i as f32 - 1.0) * 4.5), 1.4, c);
            }
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Panel menu: {}", s.on.name())));
            Popup::menu(&b).show(|ui| menu(a, ui, key, s));
            b.on_hover_text("Move, close or add panels");
            match s.on {
                Panel::Program => super::viewer::program_choices(a, ui),
                Panel::Source => {
                    if ib(ui, "x", "Close source", false) {
                        a.hide_panel(Panel::Source);
                    }
                }
                Panel::Angles => {
                    if ib(ui, "x", "Close angles", false) {
                        a.hide_panel(Panel::Angles);
                    }
                    if super::shell::small(ui, a.multicam().is_some(), "Switch by speaker…", "Cut to whoever is talking".into()) {
                        a.ui.dialog = Some(Dialog::Switch { listen: 0, min: 1.5, map: vec![] });
                    }
                }
                Panel::Nodes => super::nodes::choices(a, ui),
                Panel::Queue => super::deliver::queue_choices(a, ui),
                _ => {}
            }
            left = ui.cursor().right();
        },
    );
    // As many names as there is room for, and always the one in front.
    let w = (left - r.left() - 10.0).max(24.0);
    let font = FontId::proportional(12.5);
    let mut l: Vec<(Panel, String, f32)> = vec![];
    for p in &s.tabs {
        let t = title(a, *p);
        fonts_for(ui.ctx(), &t);
        let n = ui.painter().layout_no_wrap(t.clone(), font.clone(), INK).size().x;
        l.push((*p, t, n));
    }
    let mut show: Vec<usize> = vec![];
    let on = l.iter().position(|x| x.0 == s.on).unwrap_or(0);
    let need = |v: &[usize]| v.iter().map(|i| l[*i].2 + 6.0).sum::<f32>();
    for i in std::iter::once(on).chain((0..l.len()).filter(|i| *i != on)) {
        show.push(i);
        let rest = if show.len() < l.len() { 26.0 } else { 0.0 };
        if show.len() > 1 && need(&show) + rest > w {
            show.pop();
            break;
        }
    }
    show.sort_unstable();
    let more = l.len() - show.len();
    let room = w - if more > 0 { 26.0 } else { 0.0 };
    let pad = ((room - need(&show)) / show.len() as f32 + 6.0).clamp(6.0, 18.0);
    let (mut x, mut out) = (r.left() + if l.len() > 1 { 2.0 } else { 0.0 }, vec![]);
    for i in show {
        let (p, t, n) = &l[i];
        let q = Rect::from_min_size(pos2(x, r.top()), vec2((n + pad).min(room.max(24.0)), r.height()));
        x = q.right();
        out.push((*p, q));
        let resp = ui.interact(q, ui.scope_id().with(("title", *p)), Sense::click_and_drag());
        let front = *p == s.on;
        let c = if front || resp.hovered() { Color32::WHITE } else { DIM };
        let g = WidgetText::from(RichText::new(t).size(12.5).color(c)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (q.width() - 6.0).max(8.0),
            Font::Body,
        );
        let at = if l.len() > 1 { q.center().x - g.size().x / 2.0 } else { q.left() + 8.0 };
        ui.painter().galley(pos2(at, q.center().y - g.size().y / 2.0), g, c);
        if front && l.len() > 1 {
            ui.painter().rect_filled(q.with_min_y(q.bottom() - 2.0).shrink2(vec2(pad / 2.0 - 1.0, 0.0)), 0.0, MARK);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(q, 2.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
        }
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, front, t));
        if resp.clicked() && !front {
            a.show_panel(*p);
        }
        if resp.double_clicked() {
            a.fill((key, *p));
        }
        if resp.drag_started() {
            lift(a, vec![*p], key);
        }
        let one = Spot { on: *p, ..s.clone() };
        resp.context_menu(|ui| menu(a, ui, key, &one));
        resp.on_hover_text(format!("{HOW} Double-click to fill the window."));
    }
    if more > 0 {
        let q = Rect::from_min_size(pos2(x, r.top()), vec2(26.0, r.height()));
        let b = ui.interact(q, ui.scope_id().with(("more", s.on)), Sense::click());
        let c = if b.hovered() || b.has_focus() { Color32::WHITE } else { DIM };
        ui.painter().text(q.center(), Align2::CENTER_CENTER, format!("+{more}"), font, c);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{more} more panels")));
        Popup::menu(&b).show(|ui| {
            for (p, t, _) in &l {
                if item(ui, t, "", true, *p == s.on) {
                    a.show_panel(*p);
                }
            }
        });
    }
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    out
}
/// What can be done with a panel, also without dragging.
fn menu(a: &mut App, ui: &mut Ui, key: Key, s: &Spot) {
    let (w, p) = (a.ui.workspace, s.on);
    let k = a.keys_of("fill").first().cloned().unwrap_or_default();
    ui.add_enabled(false, Label::new(RichText::new(format!("     {}", p.name())).size(12.0)));
    if item(ui, "Fill the window", &k, true, a.ui.fill == Some((key, p))) {
        if a.ui.fill.take() != Some((key, p)) {
            a.fill((key, p));
        }
    }
    let alone = key.is_some() && a.prefs.desk.panels(w, key).len() == 1;
    if plain(ui, "Open in its own window", !alone) {
        take_out(a, &[p], key, None);
    }
    if let Some(id) = key {
        if plain(ui, "Put back into the main window", true) {
            a.prefs.desk.bring(w, p);
            a.arranged();
        }
        let all = a.prefs.desk.is_shared(key);
        if item(ui, "Keep this window in every workspace", "", true, all) {
            a.prefs.desk.share(w, id);
            a.arranged();
        }
    }
    ui.separator();
    ui.menu_button("     Move to", |ui| {
        for (n, side) in [("Left edge", Side::Left), ("Right edge", Side::Right), ("Top edge", Side::Top), ("Bottom edge", Side::Bottom)] {
            if plain(ui, n, true) {
                let size = a.win.slots.values().filter(|x| x.0 == key).fold(Rect::NOTHING, |r, x| r.union(x.1)).size();
                a.prefs.desk.drop(w, &[p], key, key, Target::Edge(side, side.along(size)));
                a.arranged();
            }
        }
    });
    ui.menu_button("     Stack with", |ui| {
        for o in a.prefs.desk.fronts(w, key) {
            if !s.tabs.contains(&o) && plain(ui, o.name(), true) {
                a.prefs.desk.drop(w, &[p], key, key, Target::With(o, None));
                a.arranged();
            }
        }
    });
    ui.menu_button("     Add here", |ui| {
        ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for o in Panel::ALL {
                if !s.tabs.contains(o) && plain(ui, o.name(), true) {
                    // It opens somewhere first, and moves here then.
                    if *o == Panel::Source {
                        a.prefs.desk.source = true;
                    }
                    a.prefs.desk.show(w, *o);
                    if let Some(from) = a.prefs.desk.where_is(w, *o) {
                        a.prefs.desk.drop(w, &[*o], from, key, Target::With(p, None));
                    }
                    a.arranged();
                }
            }
        });
    });
    ui.separator();
    if plain(ui, "Close panel", true) {
        a.hide_panel(p);
    }
}
fn take_out(a: &mut App, l: &[Panel], key: Key, at: Option<[i32; 4]>) {
    let old = l.first().and_then(|p| a.prefs.places.get(p.key())).copied();
    a.ui.fill = None;
    a.prefs.desk.take_out(a.ui.workspace, l, key, at.or(old));
    a.arranged();
}

// ---- letting go -----------------------------------------------------------------------------
/// Panels that were let go of outside of all windows get one of their own.
pub fn dropped_outside(a: &mut App, at: Pos2, k: f32) {
    if let Some(Dnd::Panels(l, key)) = a.ui.dnd.take() {
        let all = a.prefs.desk.panels(a.ui.workspace, key);
        // A window that is only this panel is moved by its own title bar.
        if key.is_some() && all.len() == l.len() {
            return;
        }
        let size = l.first().and_then(|p| a.win.slots.get(p)).map_or(vec2(600.0, 400.0), |s| s.1.size()) * k;
        let at = [at.x - 40.0, at.y - 10.0, size.x, size.y].map(|v| v.round() as i32);
        take_out(a, &l, key, Some(at));
    }
}
/// Shows where a panel would go, and moves it there.
fn landing(a: &mut App, ui: &mut Ui, key: Key, all: Rect, spots: &[Spot], names: &[(Panel, Rect)]) {
    let Some(Dnd::Panels(l, from)) = a.ui.dnd.clone() else { return };
    if ui.input(|i| i.key_pressed(Press::Escape)) {
        a.ui.dnd = None;
        return;
    }
    let Some(p) = carried_to(a, ui).filter(|p| all.contains(*p)) else { return };
    let hit = target(&l, from == key, all, spots, names, p);
    if let Some((_, r, _)) = &hit {
        let c = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("landing")));
        c.rect_filled(*r, 3.0, MARK.gamma_multiply(0.22));
        c.rect_stroke(*r, 3.0, Stroke::new(2.0, MARK), StrokeKind::Inside);
    }
    if let_go(a, ui) {
        a.ui.dnd = None;
        if let Some((t, ..)) = hit {
            a.prefs.desk.drop(a.ui.workspace, &l, from, key, t);
            a.arranged();
        }
    }
}
/// The place under the mouse, how it is shown, and what is said about it.
fn target(l: &[Panel], same: bool, all: Rect, spots: &[Spot], names: &[(Panel, Rect)], p: Pos2) -> Option<(Target, Rect, &'static str)> {
    let part = |r: Rect, side: Side, share: f32| {
        let (w, h) = (r.width() * share, r.height() * share);
        match side {
            Side::Left => r.with_max_x(r.left() + w),
            Side::Right => r.with_min_x(r.right() - w),
            Side::Top => r.with_max_y(r.top() + h),
            Side::Bottom => r.with_min_y(r.bottom() - h),
        }
    };
    let ends = |r: Rect| {
        [(Side::Left, p.x - r.left()), (Side::Right, r.right() - p.x), (Side::Top, p.y - r.top()), (Side::Bottom, r.bottom() - p.y)]
    };
    let want = |side: Side, have: f32, most: f32| {
        (l.iter().map(|p| side.along(p.want())).fold(0.0, f32::max).min(have * most) / have).clamp(0.05, 1.0)
    };
    let s = spots.iter().find(|s| s.r.expand(GAP / 2.0).contains(p))?;
    // The whole edge, when more than one place touches it.
    if let Some((side, _)) = ends(all).into_iter().filter(|e| e.1 < 16.0).min_by(|a, b| a.1.total_cmp(&b.1)) {
        let whole = if side.row() { s.r.height() < all.height() - 1.0 } else { s.r.width() < all.width() - 1.0 };
        let only = same && spots.iter().all(|s| s.tabs.iter().all(|t| l.contains(t)));
        if whole && !only {
            let have = side.along(all.size());
            return Some((Target::Edge(side, have), part(all, side, want(side, have, 0.4)), "Along the whole edge"));
        }
    }
    // Beside itself, or together with itself: nothing would change.
    let near = *s.tabs.iter().find(|t| !(same && l.contains(t)))?;
    let head = Rect::from_min_size(s.r.min, vec2(s.r.width(), s.head().max(14.0)));
    if head.contains(p) {
        let l: Vec<&(Panel, Rect)> = names.iter().filter(|n| s.tabs.contains(&n.0)).collect();
        let i = l.iter().position(|n| p.x < n.1.center().x);
        let at = i.map(|i| s.tabs.iter().position(|t| *t == l[i].0).unwrap_or(0));
        let x = i.map_or(l.last().map_or(s.r.left(), |n| n.1.right()), |i| l[i].1.left());
        let r = if l.is_empty() { s.r } else { Rect::from_min_size(pos2(x - 1.5, head.top()), vec2(4.0, head.height())) };
        return Some((Target::With(near, at), r, "Together"));
    }
    let share = |side: Side, d: f32| d / side.along(s.r.size()).max(1.0);
    let (side, d) = ends(s.r).into_iter().map(|(s, d)| (s, share(s, d))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    if d < 0.26 {
        let have = side.along(s.r.size());
        return Some((Target::Beside(near, side, have), part(s.r, side, want(side, have, 0.5)), "Beside"));
    }
    if same && s.tabs.iter().any(|t| l.contains(t)) {
        return None;
    }
    Some((Target::With(near, None), s.r.shrink(6.0), "Together"))
}

// ---- the Window menu ---------------------------------------------------------------------------
pub fn window_menu(a: &mut App, ui: &mut Ui) {
    let w = a.ui.workspace;
    ui.menu_button("     Panels", |ui| {
        for (i, p) in Panel::ALL.iter().enumerate() {
            // Groups of panels that belong together.
            if [5, 6, 9, 12, 15, 19, 21].contains(&i) {
                ui.separator();
            }
            let open = a.prefs.desk.where_is(w, *p).is_some();
            if item(ui, p.name(), "", true, open) {
                if open {
                    a.hide_panel(*p);
                } else {
                    a.prefs.desk.source |= *p == Panel::Source;
                    a.show_panel(*p);
                }
            }
        }
    });
    ui.menu_button("     In a window of its own", |ui| {
        for p in Panel::ALL.iter().filter(|p| p.fits()) {
            let at = a.prefs.desk.where_is(w, *p);
            let out = at.flatten();
            if item(ui, p.name(), "", true, out.is_some()) {
                match out {
                    Some(_) => {
                        a.prefs.desk.bring(w, *p);
                        a.arranged();
                    }
                    None => {
                        a.prefs.desk.source |= *p == Panel::Source;
                        a.prefs.desk.show(w, *p);
                        take_out(a, &[*p], None, None);
                    }
                }
            }
        }
    });
    let l: Vec<u32> = a.prefs.desk.windows(w).map(|x| x.id).collect();
    if plain(ui, "Put all panels back", !l.is_empty()) {
        l.into_iter().for_each(|id| a.prefs.desk.put_back(w, id));
        a.arranged();
    }
    super::shell::cmd(a, ui, "fill", "Fill the window with one panel", true, a.ui.fill.is_some());
    ui.separator();
    let (now, own) = (a.prefs.layout.clone(), a.prefs.layouts.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
    let list = |ui: &mut Ui, mark: bool| {
        let mut out = None;
        for (i, n) in layouts().iter().map(|l| l.0.to_string()).chain(own.iter().cloned()).enumerate() {
            if i == layouts().len() {
                ui.separator();
            }
            if item(ui, &n, "", true, mark && n == now) {
                out = Some(n);
            }
        }
        out
    };
    ui.menu_button("     Layouts", |ui| {
        if let Some(n) = list(ui, true) {
            a.choose_layout(&n);
        }
    });
    ui.menu_button("     Layout for this workspace only", |ui| {
        if let Some(n) = list(ui, false) {
            a.set_layout_here(&n);
        }
    });
    if plain(ui, "Reset this workspace", true) {
        let n = if a.layout_named(&now).is_some() { now.clone() } else { "Standard".into() };
        a.set_layout_here(&n);
    }
    if plain(ui, "Back to the arrangement before", a.prefs.layout_before.is_some())
        && let Some(b) = a.prefs.layout_before.take()
    {
        a.set_layout(&b.name, b.desk);
    }
    ui.separator();
    if plain(ui, "Save layout as…", true) {
        let n = if own.contains(&now) { now.clone() } else { "My layout".into() };
        a.rename("Save layout as", &n, |a, v| a.save_layout(&v));
    }
    let mine = a.prefs.layouts.iter().find(|l| l.name == now);
    if plain(ui, "Save changes to the layout", mine.is_some_and(|l| l.desk != a.prefs.desk)) {
        a.save_layout(&now);
    }
    ui.add_enabled_ui(!own.is_empty(), |ui| {
        ui.menu_button("     Delete layout", |ui| {
            for n in &own {
                if plain(ui, n, true) {
                    a.prefs.layouts.retain(|l| l.name != *n);
                    if now == *n {
                        a.prefs.layout.clear();
                    }
                    a.arranged();
                }
            }
        })
    });
    if plain(ui, "Save layout as a file…", true) {
        a.share_layout();
    }
    if plain(ui, "Open a layout file…", true) {
        a.open_layout();
    }
}
