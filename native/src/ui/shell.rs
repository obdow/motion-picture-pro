//! The window as a whole: menus, tools, the arrangement of the panels, and messages.
use super::desk::Panel;
use super::pre::*;
use crate::cmd::command;
use crate::previews::What;
use crate::smart::{Follow, Pace};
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
/// Shortcuts work in every window.
pub fn keys(a: &mut App, ctx: &Context) {
    // Keys belong to an open menu.
    if a.ui.dialog.is_none() && !egui::Popup::is_any_open(ctx) {
        super::masks::keys(a, ctx);
        super::captions::keys(a, ctx);
        super::nodes::keys(a, ctx);
        super::typing::keys(a, ctx);
        super::draw::keys(a, ctx);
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
/// The tools and the timeline below them.
pub fn timeline(a: &mut App, ui: &mut Ui) {
    let b = ui.max_rect();
    // With little room, the tools take two lines.
    let tools = b.with_max_y(b.top() + if b.width() < 670.0 { 54.0 } else { 28.0 });
    pane(ui, tools, PANEL, 0.0, "tools", |ui| tool_bar(a, ui));
    pane(ui, b.with_min_y(tools.bottom()), BG, 0.0, "lanes", |ui| super::timeline::show(a, ui));
}
pub fn show(a: &mut App, ui: &mut Ui, r: &RenderState) {
    let all = ui.max_rect();
    ui.painter().rect_filled(all, 0.0, LINE);
    super::windows::check_main(a, ui.ctx());
    super::windows::note(a, ui.ctx());
    keys(a, ui.ctx());
    let top = Rect::from_min_size(all.min, vec2(all.width(), 34.0));
    pane(ui, top, PANEL, 0.0, "top", |ui| top_bar(a, ui));
    super::dock::show(a, ui, r, None, all.with_min_y(top.bottom()));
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
        Dnd::Panels(l, _) => l.iter().map(|p| p.name()).collect::<Vec<_>>().join(", "),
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
    let project = l.iter().find(|f| suite::opens(f)).cloned();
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
    if item(ui, &suite::words(if label.is_empty() { c.label } else { label }), &k, on, checked) {
        (c.run)(a);
    }
}
pub const SPACES: [(Workspace, &str, &str); 5] = [
    (Workspace::Edit, "Edit", "wEdit"),
    (Workspace::Color, "Color", "wColor"),
    (Workspace::Audio, "Audio", "wAudio"),
    (Workspace::Captions, "Captions", "wCap"),
    (Workspace::Deliver, "Deliver", "wDel"),
];
const DESIGN: [(Workspace, &str, &str); 3] =
    [(Workspace::Edit, "Design", "wEdit"), (Workspace::Color, "Color", "wColor"), (Workspace::Deliver, "Export", "wDel")];
/// The workspaces of the program that is running.
pub fn spaces() -> &'static [(Workspace, &'static str, &'static str)] {
    if suite::graphics() { &DESIGN } else { &SPACES }
}
/// The menus for compositions and layers.
fn design_menus(a: &mut App, ui: &mut Ui) {
    let has = !a.ui.sel.is_empty();
    ui.menu_button("Composition", |ui| {
        cmd(a, ui, "newComp", "New composition…", true, false);
        cmd(a, ui, "compSettings", "Composition settings…", true, false);
        if plain(ui, "Duplicate composition", true) {
            a.duplicate_seq(None);
        }
        ui.separator();
        for id in ["marker", "in", "out", "clearIO"] {
            cmd(a, ui, id, "", true, false);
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
        if plain(ui, "Save this frame as an image…", true) {
            a.snapshot();
        }
        cmd(a, ui, "export", "Export…", true, false);
    });
    ui.menu_button("Layer", |ui| {
        ui.menu_button("     Add", |ui| {
            cmd(a, ui, "drawText", "Text", true, false);
            for id in ["drawRect", "drawEllipse", "drawPolygon", "drawStar", "drawPen"] {
                cmd(a, ui, id, "", true, false);
            }
            ui.separator();
            cmd(a, ui, "addSolid", "Solid color", true, false);
            cmd(a, ui, "addNull", "Null, for others to follow", true, false);
            cmd(a, ui, "addAdjust", "Adjustment layer", true, false);
        });
        ui.separator();
        cmd(a, ui, "dup", "", has, false);
        cmd(a, ui, "splitLayer", "", has, false);
        cmd(a, ui, "nest", "Turn into a composition", has, false);
        cmd(a, ui, "center", "", has, false);
        ui.separator();
        for id in ["layerIn", "layerOut", "layerTrimIn", "layerTrimOut"] {
            cmd(a, ui, id, "", has, false);
        }
        ui.menu_button("     Order", |ui| {
            for id in ["layerTop", "layerUp", "layerDown", "layerBottom"] {
                cmd(a, ui, id, "", has, false);
            }
        });
        ui.separator();
        ui.menu_button("     Show settings", |ui| {
            for id in ["showPlace", "showScale", "showTurn", "showSeen", "showPivot", "showMoving", "showFx", "showMasks"] {
                cmd(a, ui, id, "", true, false);
            }
        });
        cmd(a, ui, "graph", "", true, false);
        cmd(a, ui, "easeKeys", "", !a.ui.keys.is_empty(), false);
        cmd(a, ui, "prevKey", "", true, false);
        cmd(a, ui, "nextKey", "", true, false);
        ui.separator();
        cmd(a, ui, "speed", "Speed…", has, false);
    });
}
fn menus(a: &mut App, ui: &mut Ui) {
    let has = !a.ui.sel.is_empty();
    let film = !suite::graphics();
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
        if film {
            if plain(ui, "Import timeline from Premiere or Resolve…", true) {
                a.import_xml();
            }
            cmd(a, ui, "record", "Record…", true, false);
            ui.separator();
        }
        cmd(a, ui, "export", "Export…", true, false);
        if film && plain(ui, "Export timeline for Premiere or Resolve…", true) {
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
        cmd(a, ui, "paste", "", a.can_paste(), false);
        if film {
            cmd(a, ui, "pasteIns", "", a.has_attrs(), false);
        }
        cmd(a, ui, "pasteAttr", "Paste attributes…", has && a.has_attrs(), false);
        cmd(a, ui, "dup", "", has, false);
        ui.separator();
        cmd(a, ui, "delete", "", has || a.ui.sel_trans.is_some(), false);
        if film {
            cmd(a, ui, "rdelete", "", has, false);
        }
        cmd(a, ui, "all", "", true, false);
        cmd(a, ui, "none", "", true, false);
        ui.separator();
        if plain(ui, "Keyboard shortcuts…", true) {
            a.ui.dialog = Some(Dialog::Shortcuts { find: String::new(), wait: None });
        }
    });
    if film {
        film_menus(a, ui);
    } else {
        design_menus(a, ui);
    }
    ui.menu_button("View", |ui| {
        for (w, n, id) in spaces().iter().copied() {
            cmd(a, ui, id, &format!("{n} workspace"), true, a.ui.workspace == w);
        }
        ui.separator();
        if film && item(ui, "Multicam angles", "", true, a.seen(Panel::Angles)) {
            a.toggle_panel(Panel::Angles, Workspace::Edit);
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
        if !film {
            cmd(a, ui, "grid", "", true, a.ui.grid);
            if plain(ui, "Show the whole picture", a.ui.look != (1.0, Vec2::ZERO)) {
                a.ui.look = (1.0, Vec2::ZERO);
            }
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
            a.open_guide(if suite::graphics() { "graphics" } else { "first-video" });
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
        if plain(ui, "Check for updates", true) {
            a.check_for_updates();
        }
        if plain(ui, &format!("About {}", suite::name()), true) {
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
    let n = spaces().len() as f32;
    let w = 78.0 * n;
    let c = Rect::from_center_size(r.center(), vec2(w, 26.0));
    let c = c.translate(vec2((end + 8.0 - c.left()).max(0.0), 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(c).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (k, n, id) in spaces().iter().copied() {
            let on = a.ui.workspace == k;
            let t = RichText::new(n).color(if on { Color32::WHITE } else { DIM });
            let b = ui.add_sized([76.0, 24.0], Button::new(t).fill(if on { RAISE2 } else { Color32::TRANSPARENT }));
            b.widget_info(|| WidgetInfo::selected(Role::Button, true, on, n));
            if b.on_hover_text(a.hint(&format!("{n} workspace"), id)).clicked() {
                a.workspace(k);
            }
        }
    });
    let right = Rect::from_min_max(pos2(c.right() + 10.0, r.top()), pos2(r.right() - 8.0, r.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
        super::perf::readout(a, ui);
        super::jobs::show(a, ui);
        update(a, ui);
    });
}
/// Says that there is a newer version, without getting in the way.
fn update(a: &mut App, ui: &mut Ui) {
    let Some(o) = a.offered().cloned() else { return };
    if a.work.list.iter().any(|t| t.kind == "update") {
        return;
    }
    let ready = a.update_ready(&o);
    let long = if ready { format!("Install version {}", o.version) } else { format!("Version {} is available", o.version) };
    let t = if ui.available_width() > 190.0 { &long } else { "Update" };
    if ui.available_width() < 56.0 {
        return;
    }
    let b = Button::new(RichText::new(t).color(MARK).size(12.0)).fill(RAISE);
    if ui.add(b).on_hover_text(if ready { "Close the app and install it" } else { "See what's new" }).clicked() {
        a.ui.dialog = Some(Dialog::Update(o));
    }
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
    let r = ui.max_rect().shrink2(vec2(8.0, 2.0));
    let wraps = ui.max_rect().height() > 40.0;
    let row = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
        if wraps {
            ui.horizontal_wrapped(f)
        } else {
            ui.with_layout(Layout::left_to_right(Align::Center), f)
        };
    };
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        row(ui, &mut |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
            let graphic = suite::graphics();
            for (t, icon, name, id) in TOOLS.into_iter().filter(|t| !graphic || matches!(t.0, Tool::Select | Tool::Hand)) {
                let h = a.hint(name, id);
                if ib(ui, icon, h, a.ui.tool == t && a.ui.draw.tool.is_none()) {
                    (a.ui.tool, a.ui.draw.tool) = (t, None);
                }
            }
            gap(ui);
            if graphic {
                return design_tools(a, ui);
            }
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
            if ib(ui, "graph", h, a.seen(Panel::Graph)) {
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
            if ib(ui, "cams", "Multicam angles", a.seen(Panel::Angles)) {
                a.toggle_panel(Panel::Angles, Workspace::Edit);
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
            zoom_tools(a, ui, wraps);
        });
    });
}
/// Drawing, and layers that are made with one click.
fn design_tools(a: &mut App, ui: &mut Ui) {
    for (d, icon, name, id) in super::draw::Draw::ALL {
        let h = a.hint(name, id);
        if ib(ui, icon, h, a.ui.draw.tool == Some(d)) {
            a.draw(d);
        }
    }
    gap(ui);
    for (icon, name, id) in [
        ("drop", "Add solid color", "addSolid"),
        ("target", "Add null, for others to follow", "addNull"),
        ("compare", "Add adjustment layer", "addAdjust"),
        ("marker", "Add marker", "marker"),
    ] {
        let h = a.hint(name, id);
        if ib(ui, icon, h, false) {
            (command(id).run)(a);
        }
    }
    gap(ui);
    let h = a.hint("Keyframe graph", "graph");
    if ib(ui, "graph", h, a.seen(Panel::Graph)) {
        (command("graph").run)(a);
    }
    let h = a.hint("Snapping", "snap");
    if ib(ui, "magnet", h, a.ui.snap) {
        a.ui.snap ^= true;
    }
    gap(ui);
    if small(ui, !a.doc.past.is_empty(), "Undo", a.hint("Undo", "undo")) {
        a.undo();
    }
    if small(ui, !a.doc.future.is_empty(), "Redo", a.hint("Redo", "redo")) {
        a.redo();
    }
    let wraps = ui.layout().main_wrap();
    zoom_tools(a, ui, wraps);
}
fn zoom_tools(a: &mut App, ui: &mut Ui, wraps: bool) {
    let mut zoom = |ui: &mut Ui, l: [&str; 3]| {
        for t in l {
            match t {
                "+" if small(ui, true, "+", a.hint("Zoom in", "zin")) => a.zoom_by(1.4, None),
                "Fit" if small(ui, true, "Fit", a.hint(&suite::words("Show the whole sequence"), "zfit")) => a.fit(),
                "−" if small(ui, true, "−", a.hint("Zoom out", "zout")) => a.zoom_by(1.0 / 1.4, None),
                _ => {}
            }
        }
    };
    if wraps {
        gap(ui);
        zoom(ui, ["−", "Fit", "+"]);
    } else {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| zoom(ui, ["+", "Fit", "−"]));
    }
}

/// "Add Gaussian blur" becomes "add Gaussian blur". Names keep their capitals.
fn lower(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}

/// The menus for clips and sequences.
fn film_menus(a: &mut App, ui: &mut Ui) {
    let has = !a.ui.sel.is_empty();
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
        ui.separator();
        cmd(a, ui, "newGraphic", "New graphic…", true, false);
        cmd(a, ui, "toGraphic", "Turn into a graphic…", has, false);
        cmd(a, ui, "editGraphic", "", has, false);
        ui.separator();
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
            a.reveal(Panel::Inspector, Workspace::Edit);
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
}
