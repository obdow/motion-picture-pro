//! The window as a whole: menus, tools, the arrangement of the panels, and messages.
use super::pre::*;
use super::windows::Part;
use crate::cmd::command;
use crate::previews::What;
use crate::smart::{Follow, Pace};
use crate::work::Task;
use eframe::egui_wgpu::RenderState;

/// A part of the window with its own background.
pub fn pane<T>(ui: &mut Ui, r: Rect, fill: Color32, margin: f32, id: &str, f: impl FnOnce(&mut Ui) -> T) -> T {
    ui.painter().rect_filled(r, 0.0, fill);
    ui.scope_builder(UiBuilder::new().max_rect(r.shrink(margin)).id_salt(id).layout(Layout::top_down(Align::Min)), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        f(ui)
    })
    .inner
}
/// A thin bar that can be dragged. Gives back how far.
fn split(ui: &mut Ui, r: Rect, vertical: bool, id: &str) -> f32 {
    let resp = ui.interact(r.expand2(if vertical { vec2(2.0, 0.0) } else { vec2(0.0, 2.0) }), ui.scope_id().with(id), Sense::drag());
    let hot = resp.hovered() || resp.dragged();
    ui.painter().rect_filled(r, 0.0, if hot { Color32::from_rgb(0x5a, 0x4c, 0x1f) } else { LINE });
    let d = resp.drag_delta();
    resp.on_hover_cursor(if vertical { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
    if vertical { d.x } else { d.y }
}
/// Shortcuts work in every window.
pub fn keys(a: &mut App, ctx: &Context) {
    // Keys belong to an open menu.
    if a.ui.dialog.is_none() && !egui::Popup::is_any_open(ctx) {
        super::masks::keys(a, ctx);
        super::captions::keys(a, ctx);
        super::nodes::keys(a, ctx);
        super::typing::keys(a, ctx);
        a.shortcuts();
    }
}
/// What lies above the panels of a window: dropped files, messages, and what the mouse carries.
pub fn finish(a: &mut App, ui: &mut Ui) {
    drops(a, ui);
    if super::windows::has_focus(a, ui.ctx()) {
        toast(a, ui.ctx());
    }
    if let Some(d) = &a.ui.dnd {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        carried(a, ui, d);
    }
}
/// Draws one part, in the main window or in its own.
pub fn part(a: &mut App, ui: &mut Ui, r: &RenderState, p: Part, all: Rect) {
    let w = a.ui.workspace;
    match p {
        Part::Left => pane(ui, all, PANEL, 0.0, "left", |ui| match w {
            Workspace::Edit | Workspace::Audio => super::library::show(a, ui),
            Workspace::Color => super::color::looks(a, ui),
            Workspace::Captions => super::captions::panel(a, ui),
            Workspace::Deliver => super::deliver::settings(a, ui),
        }),
        Part::Right => pane(ui, all, PANEL, 0.0, "right", |ui| match w {
            Workspace::Edit => super::inspector::show(a, ui),
            Workspace::Color => super::color::scopes(a, ui),
            Workspace::Audio => super::sound::side(a, ui),
            Workspace::Captions => super::captions::style(a, ui),
            Workspace::Deliver => super::deliver::queue(a, ui),
        }),
        Part::Viewer => {
            let cams = w == Workspace::Edit && a.ui.multiview;
            let mut m = all;
            if w == Workspace::Edit && (a.source.is_some() || cams) {
                let l = all.with_max_x(all.center().x - 1.0);
                m.min.x = all.center().x + 1.0;
                pane(ui, l, BG, 0.0, "source", |ui| if cams { super::viewer::angles(a, ui, r) } else { super::viewer::source(a, ui, r) });
            }
            pane(ui, m, BG, 0.0, "program", |ui| super::viewer::program(a, ui, r));
        }
        Part::Timeline => timeline(a, ui, all),
        Part::Color => pane(ui, all, PANEL, 0.0, "color", |ui| super::color::panel(a, ui)),
        Part::Mixer => pane(ui, all, PANEL, 0.0, "mixer", |ui| super::sound::mixer(a, ui)),
        Part::Nodes => pane(ui, all, PANEL, 0.0, "node view", |ui| super::nodes::show(a, ui)),
    }
}
/// The tools, the level, the graph and the timeline itself.
fn timeline(a: &mut App, ui: &mut Ui, b: Rect) {
    let tools = b.with_max_y(b.top() + 30.0);
    pane(ui, tools, PANEL, 0.0, "tools", |ui| tool_bar(a, ui));
    let mut t = b.with_min_y(tools.bottom());
    if a.ui.workspace != Workspace::Audio {
        let m = t.with_min_x(t.right() - 33.0);
        pane(ui, m, PANEL, 0.0, "meter", |ui| {
            // The same room on every side.
            super::sound::bars(a, ui, None, m.shrink(8.0));
            ui.interact(m, ui.scope_id().with("level"), Sense::hover()).on_hover_text("Output level");
        });
        t.max.x = m.left() - 1.0;
    }
    if a.ui.curves.is_some() {
        let wide = if a.prefs.curves > 0.0 { a.prefs.curves } else { t.width() * 0.48 };
        let g = t.with_min_x(t.right() - wide.min(t.width() - 330.0).max(300.0));
        pane(ui, g, PANEL, 0.0, "curves", |ui| super::curves::show(a, ui));
        t.max.x = g.left() - 4.0;
        let d = split(ui, Rect::from_min_max(pos2(t.max.x, g.top()), g.left_bottom()), true, "s4");
        if d != 0.0 {
            a.prefs.curves = (g.width() - d).max(300.0);
        }
    }
    pane(ui, t, BG, 0.0, "timeline", |ui| super::timeline::show(a, ui));
}
/// The places of the parts in the main window, and the bars between them.
#[derive(Default, Debug)]
struct Plan {
    parts: Vec<(Part, Rect)>,
    left: Option<Rect>,
    right: Option<Rect>,
    low: Option<Rect>,
    /// Between the picture and the nodes, and what both have together.
    mid: Option<Rect>,
    both: f32,
}
/// `size` holds the width on the left and right, the height below, and the share of the nodes. Parts that are missing leave their room to the others.
fn arrange(all: Rect, w: Workspace, [left, right, low, share]: [f32; 4], here: impl Fn(Part) -> bool) -> Plan {
    let mut o = Plan::default();
    let mut rest = all;
    // The transcript and the export settings are long, so they get the full height.
    let tall = matches!(w, Workspace::Captions | Workspace::Deliver) && here(Part::Left);
    let extra = match w {
        Workspace::Color => Some(Part::Color),
        Workspace::Audio => Some(Part::Mixer),
        _ => None,
    }
    .filter(|p| here(*p));
    let below = here(Part::Timeline) || extra.is_some();
    let nodes = w == Workspace::Color && here(Part::Nodes);
    let above = here(Part::Viewer) || nodes || here(Part::Right) || here(Part::Left) && !tall;
    let x1 = all.left() + left;
    if tall && !below && !above {
        o.parts.push((Part::Left, all));
        return o;
    }
    if tall {
        o.parts.push((Part::Left, all.with_max_x(x1)));
        o.left = Some(Rect::from_min_max(pos2(x1, all.top()), pos2(x1 + 4.0, all.bottom())));
        rest.min.x = x1 + 4.0;
    }
    let (mut up, mut down) = (rest, rest);
    if above && below {
        let y = all.bottom() - low - 4.0;
        (up.max.y, down.min.y) = (y, y + 4.0);
        o.low = Some(Rect::from_min_max(pos2(rest.left(), y), pos2(rest.right(), y + 4.0)));
    }
    if above {
        let bar = |x: f32| Some(Rect::from_min_max(pos2(x, up.top()), pos2(x + 4.0, up.bottom())));
        let (view, side) = (here(Part::Viewer) || nodes, here(Part::Right));
        let first = here(Part::Left) && !tall;
        let x2 = all.right() - right;
        let mut m = up;
        if first {
            let end = if view {
                x1
            } else if side {
                x2 - 4.0
            } else {
                up.right()
            };
            o.parts.push((Part::Left, up.with_max_x(end)));
            if view {
                o.left = bar(x1);
                m.min.x = x1 + 4.0;
            }
        }
        if side {
            let alone = !view && !first;
            o.parts.push((Part::Right, if alone { up } else { up.with_min_x(x2) }));
            if !alone {
                o.right = bar(x2 - 4.0);
                m.max.x = x2 - 4.0;
            }
        }
        if view {
            if nodes && here(Part::Viewer) {
                o.both = m.width();
                let x = (m.right() - m.width() * share).min(m.right() - 180.0).max(m.left() + 180.0).round();
                o.parts.push((Part::Nodes, m.with_min_x(x + 4.0)));
                o.mid = Some(Rect::from_min_max(pos2(x, m.top()), pos2(x + 4.0, m.bottom())));
                m.max.x = x;
            }
            o.parts.push((if here(Part::Viewer) { Part::Viewer } else { Part::Nodes }, m));
        }
    }
    if below {
        if let Some(p) = extra {
            let c = match p {
                _ if !here(Part::Timeline) => down,
                Part::Color => down.with_max_y(down.top() + 272.0f32.min(down.height() - 120.0)),
                _ => down.with_min_y(down.bottom() - 210.0f32.min(down.height() - 120.0)),
            };
            o.parts.push((p, c));
            if p == Part::Color { down.min.y = c.bottom() + 2.0 } else { down.max.y = c.top() - 2.0 }
        }
        if here(Part::Timeline) {
            o.parts.push((Part::Timeline, down));
        }
    }
    o
}
pub fn show(a: &mut App, ui: &mut Ui, r: &RenderState) {
    let all = ui.max_rect();
    ui.painter().rect_filled(all, 0.0, LINE);
    super::windows::check_main(a, ui.ctx());
    super::windows::note(a, ui.ctx());
    keys(a, ui.ctx());
    let w = a.ui.workspace;
    let top = Rect::from_min_size(all.min, vec2(all.width(), 34.0));
    let room = all.height() - 34.0 - 240.0;
    let [left, right, low, low_color] = a.prefs.panels;
    let bottom = match w {
        Workspace::Color => low_color,
        Workspace::Audio => low.max(400.0),
        Workspace::Deliver => low.min(240.0),
        _ => low,
    }
    .min(room);
    pane(ui, top, PANEL, 0.0, "top", |ui| top_bar(a, ui));
    let most = all.width() * 0.35;
    let body = all.with_min_y(top.bottom());
    let here = |p| !super::windows::is_out(a, p) && (p != Part::Nodes || a.prefs.nodes);
    let plan = arrange(body, w, [left.min(most), right.min(most), bottom, a.prefs.nodes_width], here);
    for (p, q) in plan.parts.iter().copied() {
        a.win.slots.insert(p, q);
        part(a, ui, r, p, q);
    }
    if plan.parts.is_empty() {
        ui.painter().rect_filled(body, 0.0, BG);
        let t = "All panels are in windows of their own. Window > Put all panels back brings them here.";
        ui.painter().text(body.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.0), DIM);
    }
    // Drawn last, so that they can be grabbed over the panels.
    let dl = plan.left.map_or(0.0, |b| split(ui, b, true, "s1"));
    let dr = plan.right.map_or(0.0, |b| split(ui, b, true, "s2"));
    let db = plan.low.map_or(0.0, |b| split(ui, b, false, "s3"));
    let dm = plan.mid.map_or(0.0, |b| split(ui, b, true, "s5"));
    if dm != 0.0 {
        a.prefs.nodes_width = (a.prefs.nodes_width - dm / plan.both).clamp(0.2, 0.8);
    }
    if dl != 0.0 {
        a.prefs.panels[0] = (left + dl).clamp(200.0, 560.0);
    }
    if dr != 0.0 {
        a.prefs.panels[1] = (right - dr).clamp(240.0, 620.0);
    }
    if db != 0.0 {
        a.prefs.panels[if w == Workspace::Color { 3 } else { 2 }] = (bottom - db).clamp(160.0, room);
    }
    super::perf::window(a, ui.ctx());
    super::dialogs::show(a, ui.ctx());
    finish(a, ui);
    super::windows::show(a, ui.ctx(), r);
}
/// The name of what is being dragged, next to the mouse.
fn carried(a: &App, ui: &Ui, d: &Dnd) {
    let t = match d {
        Dnd::Media(l) if l.len() > 1 => format!("{} clips", l.len()),
        Dnd::Media(l) => a.doc.p.media.get(&l[0]).map_or(String::new(), |m| m.name.clone()),
        Dnd::Effect(k) => crate::looks::effect(k).map_or(String::new(), |e| e.name.clone()),
        Dnd::Trans(k, false) => crate::looks::transition(k).name.clone(),
        Dnd::Trans(..) => "Crossfade".into(),
        Dnd::Made(k, c) => c.as_ref().map_or(k.name().into(), |c| c.name.clone()),
    };
    let Some(p) = super::windows::carried_to(a, ui) else { return };
    let l = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried")));
    tag(&l, p + vec2(14.0, 10.0), &t);
}
/// Small text on a dark field.
pub fn tag(p: &Painter, at: Pos2, t: &str) {
    let g = p.layout_no_wrap(t.into(), FontId::proportional(12.0), Color32::WHITE);
    let r = Rect::from_min_size(at, g.size() + vec2(14.0, 6.0));
    p.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(13, 13, 13, 232));
    p.galley(at + vec2(7.0, 3.0), g, Color32::WHITE);
}
/// Files that were dropped anywhere but on the timeline go to the media panel.
fn drops(a: &mut App, ui: &Ui) {
    let l: Vec<String> =
        ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).filter(|f| !f.is_empty()).collect());
    if l.is_empty() {
        return;
    }
    let project = l.iter().find(|f| matches!(crate::library::ext(f).as_str(), "mppro" | "rwproj")).cloned();
    if let Some(f) = project {
        a.guard(|a| a.open_file(f, None));
    } else if !super::timeline::dropped(a, ui, &l) {
        a.import(l, |_, _| ());
    }
}
fn toast(a: &mut App, ctx: &Context) {
    let Some((t, mood, at)) = &a.toast else { return };
    let (age, stay) = (at.elapsed().as_secs_f32(), if *mood == Mood::Bad { 7.0 } else { 3.5 });
    if age > stay {
        a.toast = None;
        return;
    }
    ctx.request_repaint_after_secs(stay - age + 0.05);
    let edge = match mood {
        Mood::Info => Color32::from_gray(0x66),
        Mood::Good => GREEN,
        Mood::Bad => RED,
    };
    let r = egui::Area::new(egui::Id::unique("toast"))
        .sense(Sense::click())
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, [0.0, -60.0])
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgb(0x30, 0x30, 0x30))
                .stroke(Stroke::new(1.0, edge))
                .corner_radius(4)
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.set_max_width(620.0);
                    ui.add(Label::new(t.as_str()).selectable(false))
                });
        });
    // Screen readers say it as well.
    r.response.widget_info(|| WidgetInfo::labeled(Role::Label, true, t));
    if r.response.clicked() {
        a.toast = None;
    }
}

// ---- menus -------------------------------------------------------------------------------
/// One line of a menu.
pub fn item(ui: &mut Ui, label: &str, keys: &str, on: bool, checked: bool) -> bool {
    let r = ui.add_enabled(on, Button::new(format!("     {label}")).shortcut_text(keys).min_size(vec2(210.0, 22.0)));
    if checked {
        paint_icon(ui, "check", pos2(r.rect.left() + 11.0, r.rect.center().y), 10.0, MARK);
    }
    r.widget_info(|| WidgetInfo::selected(Role::Button, on, checked, label));
    if r.clicked() {
        ui.close();
        return true;
    }
    false
}
pub fn plain(ui: &mut Ui, label: &str, on: bool) -> bool {
    item(ui, label, "", on, false)
}
/// A command with its shortcut. `label` replaces its usual name.
pub fn cmd(a: &mut App, ui: &mut Ui, id: &str, label: &str, on: bool, checked: bool) {
    let c = command(id);
    let k = a.keys_of(id).first().cloned().unwrap_or_default();
    if item(ui, if label.is_empty() { c.label } else { label }, &k, on, checked) {
        (c.run)(a);
    }
}
const SPACES: [(Workspace, &str, &str); 5] = [
    (Workspace::Edit, "Edit", "wEdit"),
    (Workspace::Color, "Color", "wColor"),
    (Workspace::Audio, "Audio", "wAudio"),
    (Workspace::Captions, "Captions", "wCap"),
    (Workspace::Deliver, "Deliver", "wDel"),
];
fn menus(a: &mut App, ui: &mut Ui) {
    let has = !a.ui.sel.is_empty();
    ui.menu_button("File", |ui| {
        cmd(a, ui, "new", "New project", true, false);
        cmd(a, ui, "open", "Open project…", true, false);
        ui.separator();
        cmd(a, ui, "save", "", true, false);
        cmd(a, ui, "saveAs", "Save project as…", true, false);
        if plain(ui, "Open an autosave…", true) {
            let l = crate::prefs::autosaves();
            let own: Vec<_> = l.iter().filter(|s| *s.id == *a.doc.p.id).cloned().collect();
            a.ui.dialog = Some(Dialog::Autosaves(if own.is_empty() { l } else { own }));
        }
        ui.separator();
        cmd(a, ui, "import", "Import media…", true, false);
        if plain(ui, "Import folder…", true) {
            a.import_dialog(true);
        }
        let missing = a.status.values().any(|s| s.offline);
        if plain(ui, "Find missing files…", missing) {
            a.open_relink();
        }
        ui.separator();
        if plain(ui, "Import timeline from Premiere or Resolve…", true) {
            a.import_xml();
        }
        cmd(a, ui, "record", "Record…", true, false);
        ui.separator();
        cmd(a, ui, "export", "Export…", true, false);
        if plain(ui, "Export timeline for Premiere or Resolve…", true) {
            a.export_xml();
        }
        if plain(ui, "Collect project files…", true) {
            a.ui.dialog = Some(Dialog::Collect { used: true });
        }
        ui.separator();
        if plain(ui, "Plug-ins…", true) {
            a.open_plugins(None);
        }
        if plain(ui, "Preferences…", true) {
            a.ui.dialog = Some(Dialog::Prefs { cache: None });
        }
        if plain(ui, "Quit", true) {
            a.quit();
        }
    });
    ui.menu_button("Edit", |ui| {
        let last = |l: Option<&crate::doc::Step>, w: &str| l.map_or(w.to_string(), |s| format!("{w} {}", lower(&s.label)));
        let (u, r) = (last(a.doc.past.last(), "Undo"), last(a.doc.future.last(), "Redo"));
        cmd(a, ui, "undo", &u, !a.doc.past.is_empty(), false);
        cmd(a, ui, "redo", &r, !a.doc.future.is_empty(), false);
        if plain(ui, "History…", true) {
            a.ui.dialog = Some(Dialog::History);
        }
        ui.separator();
        cmd(a, ui, "cut", "", has, false);
        cmd(a, ui, "copy", "", has, false);
        cmd(a, ui, "paste", "", a.has_attrs() || !a.copied_keys.is_empty(), false);
        cmd(a, ui, "pasteIns", "", a.has_attrs(), false);
        cmd(a, ui, "pasteAttr", "Paste attributes…", has && a.has_attrs(), false);
        cmd(a, ui, "dup", "", has, false);
        ui.separator();
        cmd(a, ui, "delete", "", has || a.ui.sel_trans.is_some(), false);
        cmd(a, ui, "rdelete", "", has, false);
        cmd(a, ui, "all", "", true, false);
        cmd(a, ui, "none", "", true, false);
        ui.separator();
        if plain(ui, "Keyboard shortcuts…", true) {
            a.ui.dialog = Some(Dialog::Shortcuts { find: String::new(), wait: None });
        }
    });
    ui.menu_button("Clip", |ui| {
        for id in ["split", "splitAll", "trimIn", "trimOut"] {
            cmd(a, ui, id, "", true, false);
        }
        ui.separator();
        cmd(a, ui, "speed", "Speed…", has, false);
        cmd(a, ui, "freeze", "", true, false);
        cmd(a, ui, "transition", "", true, false);
        ui.separator();
        for id in ["keyRows", "graph"] {
            cmd(a, ui, id, "", true, false);
        }
        ui.separator();
        for id in ["enable", "link", "nest"] {
            cmd(a, ui, id, "", has, false);
        }
        let sound = a.first(Some(TrackKind::Audio));
        if plain(ui, "Remove silence…", sound.is_some()) {
            a.open_silence(sound.unwrap().id.clone());
        }
        let clip = a
            .first(Some(TrackKind::Video))
            .filter(|c| a.doc.p.media_of(c).is_some_and(|m| m.kind == MediaKind::Video && !m.path.is_empty()));
        let clip_id = clip.map(|c| c.id.clone());
        let clip = a.first(Some(TrackKind::Video)).filter(|_| clip_id.is_some());
        if plain(ui, "Stabilize…", clip.is_some()) {
            a.ui.dialog = Some(Dialog::Stabilize { id: clip.unwrap().id.clone(), smooth: 18.0, zoom: true });
        }
        let id = clip_id;
        if plain(ui, "Find shots…", id.is_some()) {
            a.ui.dialog = Some(Dialog::Shots { id: id.clone().unwrap(), sens: 60.0, min: 0.4 });
        }
        if plain(ui, "Magic select", id.is_some()) {
            a.workspace(Workspace::Edit);
            a.ui.tab = Tab::Masks;
            a.add_mask(id.as_ref().unwrap(), Mask::new(MaskKind::Magic));
        }
        if plain(ui, "Find faces…", id.is_some()) {
            a.ui.dialog = Some(Dialog::Faces { id: id.clone().unwrap(), how: Some("blur") });
        }
        if plain(ui, "Remove background…", id.is_some()) {
            a.ui.dialog = Some(Dialog::Matte { id: id.unwrap(), best: false });
        }
        let many = a.sel_of(TrackKind::Video).len();
        if plain(ui, "Cut selected clips to the beat…", many > 1) {
            a.ui.dialog = Some(Dialog::Beat { every: 4 });
        }
        ui.separator();
        cmd(a, ui, "match", "", true, false);
    });
    ui.menu_button("Sequence", |ui| {
        if plain(ui, "New sequence…", true) {
            a.open_sequence(None);
        }
        if plain(ui, "Sequence settings…", true) {
            let id = a.doc.p.active.clone();
            a.open_sequence(Some(id));
        }
        if plain(ui, "Duplicate sequence", true) {
            a.duplicate_seq(None);
        }
        if plain(ui, "Auto reframe…", true) {
            a.ui.dialog = Some(Dialog::Reframe { id: None, shape: 0, follow: Follow::Auto, pace: Pace::Normal });
        }
        if plain(ui, "Make vertical copy (9:16)", true) {
            a.duplicate_seq(Some((1080, 1920, "9x16")));
        }
        if plain(ui, "Make square copy (1:1)", true) {
            a.duplicate_seq(Some((1080, 1080, "1x1")));
        }
        if plain(ui, "Switch angles by speaker…", a.multicam().is_some()) {
            a.ui.dialog = Some(Dialog::Switch { listen: 0, min: 1.5, map: vec![] });
        }
        ui.separator();
        cmd(a, ui, "renderPv", "", true, false);
        if plain(ui, "Render whole timeline", true) {
            a.render_previews(What::All);
        }
        if plain(ui, "Delete rendered previews", true) {
            a.clear_previews();
        }
        ui.separator();
        if plain(ui, "Add video track", true) {
            a.add_track(TrackKind::Video);
        }
        if plain(ui, "Add audio track", true) {
            a.add_track(TrackKind::Audio);
        }
        ui.separator();
        for id in ["marker", "in", "out", "clearIO", "extract", "lift"] {
            cmd(a, ui, id, "", true, false);
        }
        ui.separator();
        cmd(a, ui, "goto", "Go to timecode…", true, false);
    });
    ui.menu_button("View", |ui| {
        for (w, n, id) in SPACES {
            cmd(a, ui, id, &format!("{n} workspace"), true, a.ui.workspace == w);
        }
        ui.separator();
        if item(ui, "Multicam angles", "", true, a.ui.multiview) {
            a.ui.multiview ^= true;
            a.ui.workspace = Workspace::Edit;
        }
        if item(ui, "Render previews when idle", "", true, a.prefs.auto_previews) {
            a.prefs.auto_previews ^= true;
            a.prefs.save();
        }
        if item(ui, "Use proxies", "", true, a.prefs.use_proxies) {
            a.prefs.use_proxies ^= true;
            a.prefs.save();
            a.update_proxies();
        }
        if item(ui, "Performance…", "", true, a.perf.open) {
            a.perf.open ^= true;
        }
        if item(ui, "Safe margins", "", true, a.ui.safe) {
            a.ui.safe ^= true;
        }
        cmd(a, ui, "snap", "", true, a.ui.snap);
        ui.separator();
        for id in ["zin", "zout", "zfit"] {
            cmd(a, ui, id, "", true, false);
        }
        ui.separator();
        cmd(a, ui, "full", "", true, false);
    });
    ui.menu_button("Window", |ui| super::windows::menu(a, ui));
    ui.menu_button("Help", |ui| {
        cmd(a, ui, "help", "Guide", true, false);
        if plain(ui, "Getting started", true) {
            a.open_guide("first-video");
        }
        if plain(ui, "Troubleshooting", true) {
            a.open_guide("troubleshooting");
        }
        ui.separator();
        if plain(ui, "Keyboard shortcuts…", true) {
            a.ui.dialog = Some(Dialog::Shortcuts { find: String::new(), wait: None });
        }
        if plain(ui, "What's new", true) {
            a.ui.dialog = Some(Dialog::News { seen: true });
        }
        if plain(ui, "About Motion Picture Pro", true) {
            a.ui.dialog = Some(Dialog::About);
        }
    });
}
fn top_bar(a: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let mut end = 0.0;
    ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().button_padding.x = 7.0;
            menus(a, ui);
            end = ui.cursor().left();
        });
        ui.add_space(12.0);
        let name = format!("{}{}", a.doc.p.name, if a.doc.dirty { " (unsaved)" } else { "" });
        ui.scope(|ui| {
            ui.set_max_width((r.width() * 0.5 - 150.0 - ui.cursor().left() + r.left()).max(40.0));
            line(ui, dim(name));
        });
    });
    // The workspaces stay in the middle of the window, or right of the menus when it is narrow.
    let w = 390.0;
    let c = Rect::from_center_size(r.center(), vec2(w, 26.0));
    let c = c.translate(vec2((end + 8.0 - c.left()).max(0.0), 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(c).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (k, n, id) in SPACES {
            let on = a.ui.workspace == k;
            let t = RichText::new(n).color(if on { Color32::WHITE } else { DIM });
            let b = ui.add_sized([w / 5.0 - 2.0, 24.0], Button::new(t).fill(if on { RAISE2 } else { Color32::TRANSPARENT }));
            b.widget_info(|| WidgetInfo::selected(Role::Button, true, on, n));
            if b.on_hover_text(a.hint(&format!("{n} workspace"), id)).clicked() {
                a.workspace(k);
            }
        }
    });
    let right = Rect::from_min_max(pos2(c.right() + 10.0, r.top()), pos2(r.right() - 8.0, r.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
        super::perf::readout(a, ui);
        tasks(a, ui)
    });
}
/// A button that is also a progress bar.
pub fn bar(ui: &mut Ui, t: &str, p: f32, width: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    ui.painter().rect_filled(r, 3.0, BG);
    ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * p.clamp(0.0, 1.0)), 3.0, Color32::from_rgb(0x5c, 0x4e, 0x22));
    let g = WidgetText::from(RichText::new(t).size(12.0)).into_galley(ui, Some(egui::TextWrapMode::Truncate), width - 14.0, Font::Body);
    ui.painter().galley(pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, INK);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, t));
    resp
}
fn tasks(a: &mut App, ui: &mut Ui) {
    let l: Vec<Arc<Task>> = a.work.list.clone();
    if let Some(t) = l.iter().find(|t| t.running.load(std::sync::atomic::Ordering::Relaxed)).or(l.first()) {
        let more = if l.len() > 1 { format!(" and {} more", l.len() - 1) } else { String::new() };
        let b = bar(ui, &format!("{}{more}", t.label), t.progress(), ui.available_width().min(250.0));
        ui.ctx().request_repaint_after_secs(0.25);
        egui::Popup::menu(&b).show(|ui| {
            for t in l.iter().take(20) {
                if ui.button(format!("Cancel: {}", t.label)).clicked() {
                    t.stop();
                }
            }
        });
        b.on_hover_text(l.iter().take(12).map(|t| t.label.as_str()).collect::<Vec<_>>().join("\n"));
    } else if !a.work.failed.is_empty() {
        let n = a.work.failed.len();
        let t = format!("{n} background task{} failed", if n > 1 { "s" } else { "" });
        let hint: Vec<String> = a.work.failed.iter().map(|(l, e)| format!("{l}: {e}")).collect();
        let b = ui.add(Button::new(RichText::new(t).color(BAD).size(12.0)).fill(RAISE));
        if b.on_hover_text(format!("{}\n\nClick to hide this", hint.join("\n"))).clicked() {
            a.work.failed.clear();
        }
    } else if a.busy > 0 || a.saving {
        ui.add(egui::Spinner::new().size(16.0));
    }
}

// ---- tools --------------------------------------------------------------------------------
const TOOLS: [(Tool, &str, &str, &str); 8] = [
    (Tool::Select, "select", "Select", "select"),
    (Tool::Forward, "trackfwd", "Select forward", "trackfwd"),
    (Tool::Razor, "razor", "Razor", "razor"),
    (Tool::Ripple, "ripple", "Ripple trim", "ripple"),
    (Tool::Roll, "roll", "Roll trim", "roll"),
    (Tool::Slip, "slip", "Slip", "slip"),
    (Tool::Slide, "slide", "Slide", "slide"),
    (Tool::Hand, "hand", "Hand", "hand"),
];
fn gap(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 18.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, Color32::from_gray(0x45)));
}
pub fn small(ui: &mut Ui, on: bool, t: &str, hint: String) -> bool {
    let b = Button::new(RichText::new(t).size(12.0)).min_size(vec2(24.0, 20.0));
    ui.add_enabled(on, b).on_hover_text(hint).clicked()
}
fn tool_bar(a: &mut App, ui: &mut Ui) {
    let r = ui.max_rect().shrink2(vec2(8.0, 3.0));
    ui.scope_builder(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (t, icon, name, id) in TOOLS {
            let h = a.hint(name, id);
            if ib(ui, icon, h, a.ui.tool == t) {
                a.ui.tool = t;
            }
        }
        gap(ui);
        for (icon, name, id) in [
            ("split", "Split at playhead", "split"),
            ("trash", "Delete", "delete"),
            ("text", "Add title", "title"),
            ("marker", "Add marker", "marker"),
        ] {
            let h = a.hint(name, id);
            if ib(ui, icon, h, false) {
                (command(id).run)(a);
            }
        }
        let h = a.hint("Keyframe rows under the clips", "keyRows");
        if ib(ui, "diamond", h, !a.ui.lanes.is_empty()) {
            a.toggle_lanes();
        }
        let h = a.hint("Keyframe graph", "graph");
        if ib(ui, "graph", h, a.ui.curves.is_some()) {
            (command("graph").run)(a);
        }
        gap(ui);
        let h = a.hint("Snapping", "snap");
        if ib(ui, "magnet", h, a.ui.snap) {
            a.ui.snap ^= true;
        }
        if ib(ui, "link", "Select linked picture and sound together", a.ui.link_sel) {
            a.ui.link_sel ^= true;
        }
        if ib(ui, "cams", "Multicam angles", a.ui.multiview) {
            a.ui.multiview ^= true;
            a.ui.workspace = Workspace::Edit;
        }
        if ib(ui, "mic", "Record a voice-over from the playhead", a.recorder.voice.is_some()) {
            if a.recorder.voice.is_some() { a.stop_recording() } else { a.start_voice_over() }
        }
        gap(ui);
        if small(ui, !a.doc.past.is_empty(), "Undo", a.hint("Undo", "undo")) {
            a.undo();
        }
        if small(ui, !a.doc.future.is_empty(), "Redo", a.hint("Redo", "redo")) {
            a.redo();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small(ui, true, "+", a.hint("Zoom in", "zin")) {
                a.zoom_by(1.4, None);
            }
            if small(ui, true, "Fit", a.hint("Show the whole sequence", "zfit")) {
                a.fit();
            }
            if small(ui, true, "−", a.hint("Zoom out", "zout")) {
                a.zoom_by(1.0 / 1.4, None);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever is taken out, the rest fills the window without gaps or overlaps.
    #[test]
    fn panels_fill_the_window() {
        let all = Rect::from_min_size(pos2(0.0, 34.0), vec2(1440.0, 826.0));
        for w in SPACES.map(|s| s.0) {
            for out in 0..128u32 {
                let here = |p: Part| out >> Part::ALL.iter().position(|q| *q == p).unwrap() & 1 == 0;
                let o = arrange(all, w, [300.0, 330.0, 400.0, 0.45], here);
                let area = |r: &Rect| r.width() as f64 * r.height() as f64;
                let mut sum: f64 = [o.left, o.right, o.low, o.mid].iter().flatten().map(area).sum();
                for (i, (p, r)) in o.parts.iter().enumerate() {
                    assert!(here(*p) && all.contains_rect(*r) && r.width() > 150.0 && r.height() > 100.0, "{w:?} {out} {p:?} {r:?}");
                    for (_, q) in &o.parts[i + 1..] {
                        let x = r.intersect(*q);
                        assert!(x.width() <= 0.0 || x.height() <= 0.0, "{w:?} {out}: {r:?} covers {q:?}");
                    }
                    sum += area(r);
                }
                // Two of the parts have a thin line between them that is not a bar.
                assert!(
                    o.parts.is_empty() || (area(&all) - sum).abs() < 2.0 * 1440.0 + 1.0,
                    "{w:?} {out}: {} missing in {o:?}",
                    area(&all) - sum
                );
            }
        }
    }
}
/// "Add Gaussian blur" becomes "add Gaussian blur". Names keep their capitals.
fn lower(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}
