//! Colors and controls that all panels share.
use super::icons::ICONS;
use crate::anim::Spot;
use crate::app::App;
use crate::model::*;
use eframe::egui::{Align, Id, Key, Stroke, TextStyle, *};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
pub const PANEL: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
pub const RAISE: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
pub const RAISE2: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
pub const LINE: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
pub const INK: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe4);
pub const DIM: Color32 = Color32::from_rgb(0xa2, 0xa2, 0xa2);
pub const MARK: Color32 = Color32::from_rgb(0xf2, 0xc7, 0x44);
pub const DARK: Color32 = Color32::from_rgb(0x1c, 0x17, 0x00);
pub const RED: Color32 = Color32::from_rgb(0xd6, 0x48, 0x3c);
pub const GREEN: Color32 = Color32::from_rgb(0x57, 0xa5, 0x67);
pub const BAD: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x80);
pub const DEEP: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);

pub fn hex(s: &str) -> Color32 {
    let [r, g, b] = crate::paint::rgb(s);
    Color32::from_rgb(r, g, b)
}
pub fn style(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, d: FontData, first: bool| {
        f.font_data.insert(name.into(), Arc::new(d));
        let l = f.families.get_mut(&FontFamily::Proportional).unwrap();
        if first { l.insert(0, name.into()) } else { l.push(name.into()) }
    };
    // The font of Windows itself, and one of our own when it is not there.
    match std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        Ok(b) => add("ui", FontData::from_owned(b), true),
        Err(_) => add("ui", FontData::from_static(include_bytes!("../../assets/fonts/IBMPlexSans.ttf")), true),
    }
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = Color32::from_rgb(0x2b, 0x2b, 0x2b);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x44, 0x44, 0x44));
    v.extreme_bg_color = DEEP;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = Color32::from_rgb(0x6b, 0x5a, 0x24);
    v.selection.stroke = Stroke::new(1.0, MARK);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.weak_bg_fill = RAISE2;
    v.widgets.inactive.bg_fill = RAISE2;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x4d, 0x4d, 0x4d);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x5a, 0x4c, 0x1f);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = 3.into();
        w.expansion = 0.0;
        w.bg_stroke = Stroke::NONE;
    }
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        for (t, n) in [
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Small, 11.5),
            (TextStyle::Monospace, 13.0),
            (TextStyle::Heading, 18.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&t) {
                f.size = n;
            }
        }
        s.spacing.button_padding = vec2(9.0, 3.0);
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.interact_size.y = 20.0;
        s.interaction.tooltip_delay = 0.4;
    });
}
/// Fonts for other scripts are big, so they are only read when a name needs one.
pub fn fonts_for(ctx: &Context, text: &str) {
    const SETS: [(&str, fn(u32) -> bool, &[&str]); 5] = [
        (
            "cjk",
            |c| matches!(c, 0x3000..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef),
            &["msyh.ttc", "YuGothM.ttc", "meiryo.ttc", "simsun.ttc"],
        ),
        ("korean", |c| matches!(c, 0x1100..=0x11ff | 0xac00..=0xd7af), &["malgun.ttf"]),
        ("indic", |c| matches!(c, 0x0900..=0x0dff), &["Nirmala.ttc", "Nirmala.ttf"]),
        ("thai", |c| matches!(c, 0x0e00..=0x0eff), &["LeelawUI.ttf", "tahoma.ttf"]),
        ("arabic", |c| matches!(c, 0x0590..=0x08ff), &["segoeui.ttf", "tahoma.ttf"]),
    ];
    if text.is_ascii() {
        return;
    }
    for (name, of, files) in SETS {
        let id = Id::unique(("font", name));
        if text.chars().any(|c| of(c as u32)) && ctx.data(|d| d.get_temp::<bool>(id)).is_none() {
            ctx.data_mut(|d| d.insert_temp(id, true));
            if let Some(b) = files.iter().find_map(|f| std::fs::read(format!(r"C:\Windows\Fonts\{f}")).ok()) {
                ctx.add_font(epaint::text::FontInsert::new(
                    name,
                    FontData::from_owned(b),
                    vec![epaint::text::InsertFontFamily { family: FontFamily::Proportional, priority: epaint::text::FontPriority::Lowest }],
                ));
            }
        }
    }
}

// ---- icons -------------------------------------------------------------------------
fn draw_icon(name: &str, px: u32) -> ColorImage {
    use tiny_skia::*;
    let mut p = Pixmap::new(px, px).unwrap();
    let d = ICONS.iter().find(|i| i.0 == name).map_or("", |i| i.1);
    if let Ok(b) = kurbo::BezPath::from_svg(d) {
        let mut o = PathBuilder::new();
        for e in b.elements() {
            let f = |p: &kurbo::Point| (p.x as f32, p.y as f32);
            match e {
                kurbo::PathEl::MoveTo(a) => o.move_to(f(a).0, f(a).1),
                kurbo::PathEl::LineTo(a) => o.line_to(f(a).0, f(a).1),
                kurbo::PathEl::QuadTo(a, b) => o.quad_to(f(a).0, f(a).1, f(b).0, f(b).1),
                kurbo::PathEl::CurveTo(a, b, c) => o.cubic_to(f(a).0, f(a).1, f(b).0, f(b).1, f(c).0, f(c).1),
                kurbo::PathEl::ClosePath => o.close(),
            }
        }
        if let Some(path) = o.finish() {
            let paint = Paint { shader: Shader::SolidColor(Color::WHITE), anti_alias: true, ..Default::default() };
            let k = px as f32 / 16.0;
            p.fill_path(&path, &paint, FillRule::EvenOdd, Transform::from_scale(k, k), None);
        }
    }
    ColorImage::from_rgba_premultiplied([px as usize, px as usize], p.data())
}
pub fn paint_icon(ui: &Ui, name: &'static str, center: Pos2, size: f32, color: Color32) {
    let px = (size * ui.ctx().pixels_per_point()).round().max(4.0) as u32;
    let id = Id::unique(("icon", name, px));
    let t = ui.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let t = ui.ctx().load_texture(name, draw_icon(name, px), TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    let r = Rect::from_center_size(center, Vec2::splat(size));
    ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
}
pub struct Ib {
    pub icon: &'static str,
    pub hint: String,
    pub on: bool,
    pub enabled: bool,
    pub size: f32,
}
/// A button with only a sign on it. The hint is also what screen readers say.
pub fn ib(ui: &mut Ui, icon: &'static str, hint: impl Into<String>, on: bool) -> bool {
    icon_button(ui, Ib { icon, hint: hint.into(), on, enabled: true, size: 14.0 }).clicked()
}
pub fn icon_button(ui: &mut Ui, b: Ib) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(b.size + 8.0), if b.enabled { Sense::click() } else { Sense::hover() });
    let bg = if b.on {
        Some(MARK)
    } else if resp.hovered() && b.enabled {
        Some(RAISE2)
    } else {
        None
    };
    if let Some(c) = bg {
        ui.painter().rect_filled(r, 3.0, c);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.5, MARK), StrokeKind::Outside);
    }
    let c = match (b.on, b.enabled) {
        (true, _) => DARK,
        (_, false) => Color32::from_gray(0x5c),
        _ if resp.hovered() => Color32::WHITE,
        _ => Color32::from_gray(0xbd),
    };
    paint_icon(ui, b.icon, r.center(), b.size, c);
    resp.widget_info(|| WidgetInfo::selected(Role::Button, b.enabled, b.on, &b.hint));
    resp.on_hover_text(b.hint)
}

// ---- text and buttons --------------------------------------------------------------
pub fn dim(s: impl Into<String>) -> RichText {
    RichText::new(s).color(DIM)
}
pub fn note(ui: &mut Ui, s: impl Into<String>) -> Response {
    ui.add(Label::new(RichText::new(crate::suite::words(&s.into())).color(DIM).size(12.0)).wrap())
}
pub fn bold(s: impl Into<String>) -> RichText {
    RichText::new(s).strong().color(Color32::WHITE)
}
pub fn primary(ui: &mut Ui, enabled: bool, s: &str) -> Response {
    ui.add_enabled(enabled, Button::new(RichText::new(s).color(DARK).strong()).fill(MARK))
}
pub fn link(ui: &mut Ui, s: &str) -> Response {
    ui.add(Label::new(RichText::new(s).color(MARK).size(12.0)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand)
}
/// One line of text that ends with dots when there is no room.
pub fn line(ui: &mut Ui, s: impl Into<WidgetText>) -> Response {
    ui.add(Label::new(s).truncate())
}
pub fn empty(ui: &mut Ui, s: &str) {
    ui.add_space(26.0);
    ui.vertical_centered(|ui| ui.add(Label::new(dim(crate::suite::words(s))).wrap()));
}
pub fn hr(ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), ui.cursor().top(), Stroke::new(1.0, LINE));
    ui.add_space(3.0);
}
pub fn toggle(ui: &mut Ui, on: bool, label: &str) -> Option<bool> {
    let g = ui.painter().layout_no_wrap(label.into(), FontId::proportional(12.5), INK);
    let w = 26.0 + if label.is_empty() { 0.0 } else { 7.0 + g.size().x };
    let (r, resp) = ui.allocate_exact_size(vec2(w, 20.0), Sense::click());
    let b = Rect::from_min_size(pos2(r.left(), r.center().y - 7.0), vec2(26.0, 14.0));
    ui.painter().rect_filled(b, 7.0, if on { Color32::from_rgb(0x8a, 0x73, 0x30) } else { LINE });
    let x = if on { b.right() - 7.0 } else { b.left() + 7.0 };
    ui.painter().circle_filled(pos2(x, b.center().y), 5.0, if on { MARK } else { Color32::from_gray(0x99) });
    if resp.has_focus() {
        ui.painter().rect_stroke(b, 7.0, Stroke::new(1.5, MARK), StrokeKind::Outside);
    }
    ui.painter().galley(pos2(b.right() + 7.0, r.center().y - g.size().y / 2.0), g, INK);
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
    resp.clicked().then_some(!on)
}
/// One of several, side by side.
pub fn seg<T: PartialEq + Copy>(ui: &mut Ui, v: T, l: &[(T, &str)]) -> Option<T> {
    let mut out = None;
    Frame::new().fill(Color32::from_rgb(0x1a, 0x1a, 0x1a)).corner_radius(3).inner_margin(2).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
            for (k, t) in l {
                let on = *k == v;
                let t = RichText::new(*t).size(12.0).color(if on { Color32::WHITE } else { DIM });
                let r = ui.add(Button::new(t).fill(if on { RAISE2 } else { Color32::TRANSPARENT }).selected(false));
                if r.clicked() && !on {
                    out = Some(*k);
                }
            }
        })
    });
    out
}
pub fn choose<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    v: &T,
    l: &[(T, String)],
    width: f32,
) -> Option<T> {
    let mut out = None;
    let now = l.iter().find(|x| x.0 == *v).map_or("", |x| &x.1);
    let b = ComboBox::from_id_salt(id).selected_text(now).height(420.0);
    let b = if width > 0.0 { b.width(width).truncate() } else { b };
    b.show_ui(ui, |ui| {
        for (k, t) in l {
            if ui.selectable_label(k == v, t).clicked() && k != v {
                out = Some(k.clone());
            }
        }
    });
    out
}
pub fn options<T: Copy>(l: &[(T, &str)]) -> Vec<(T, String)> {
    l.iter().map(|(k, v)| (*k, v.to_string())).collect()
}

// ---- numbers -----------------------------------------------------------------------
#[derive(Clone, Copy)]
pub struct Span<'a> {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub def: Option<f64>,
    pub unit: &'a str,
    pub log: bool,
}
pub fn span(min: f64, max: f64) -> Span<'static> {
    Span { min, max, step: 1.0, def: None, unit: "", log: false }
}
impl<'a> Span<'a> {
    pub fn step(self, step: f64) -> Self {
        Span { step, ..self }
    }
    pub fn def(self, d: f64) -> Self {
        Span { def: Some(d), ..self }
    }
    pub fn unit(self, unit: &'a str) -> Self {
        Span { unit, ..self }
    }
    pub fn log(self) -> Self {
        Span { log: true, ..self }
    }
    fn round(&self, v: f64) -> f64 {
        ((v / self.step).round() * self.step * 1e6).round() / 1e6
    }
    fn part(&self, v: f64) -> f64 {
        let u = if self.log { (v.max(1e-9) / self.min).ln() / (self.max / self.min).ln() } else { (v - self.min) / (self.max - self.min) };
        u.clamp(0.0, 1.0)
    }
    fn value(&self, u: f64) -> f64 {
        if self.log { self.min * (self.max / self.min).powf(u) } else { self.min + (self.max - self.min) * u }
    }
}
fn calc(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').replace(',', ".");
    if let Ok(v) = s.parse() {
        return Some(v);
    }
    let i = s.char_indices().skip(1).find(|(_, c)| "+-*/".contains(*c))?.0;
    let (a, b): (f64, f64) = (s[..i].trim().parse().ok()?, s[i + 1..].trim().parse().ok()?);
    let r = match &s[i..i + 1] {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        _ => a / b,
    };
    r.is_finite().then_some(r)
}
/// Drag to change, click to type. Understands small sums such as 50+12.
pub fn number(ui: &mut Ui, v: f64, s: Span, width: f32, label: &str) -> Option<f64> {
    let mut x = v;
    let digits = if s.step >= 1.0 {
        0
    } else if s.step >= 0.1 {
        1
    } else {
        2
    };
    let d = DragValue::new(&mut x)
        .range(s.min..=s.max)
        .speed(s.step)
        .suffix(s.unit)
        .custom_formatter(move |v, _| {
            let t = format!("{v:.digits$}");
            let t = if digits > 0 { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
            if t == "-0" { "0".into() } else { t.into() }
        })
        .custom_parser(calc)
        .update_while_editing(false);
    let r = ui
        .scope(|ui| {
            ui.visuals_mut().widgets.inactive.weak_bg_fill = DEEP;
            ui.spacing_mut().button_padding = vec2(4.0, 1.0);
            ui.add_sized([width, 18.0], d)
        })
        .inner;
    r.widget_info(|| WidgetInfo::slider(true, v, label));
    let r = r.on_hover_text("Drag to change, click to type");
    if let Some(d) = s.def
        && r.secondary_clicked()
    {
        return Some(d);
    }
    (x != v).then_some(s.round(x).clamp(s.min, s.max))
}
pub fn slider(ui: &mut Ui, v: f64, s: Span, width: f32, label: &str) -> Option<f64> {
    let (r, resp) = ui.allocate_exact_size(vec2(width.max(24.0), 18.0), Sense::click_and_drag());
    let (u, z) = (s.part(v), s.def.map_or(0.0, |d| s.part(d)));
    let x = |u: f64| r.left() + (r.width() as f64 * u) as f32;
    let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a, r.top() + 8.0), pos2(b, r.top() + 11.0));
    let p = ui.painter();
    p.rect_filled(bar(r.left(), r.right()), 2.0, LINE);
    p.rect_filled(bar(x(u.min(z)), x(u.max(z))), 0.0, Color32::from_gray(0x8f));
    let c = if resp.hovered() || resp.dragged() || resp.has_focus() { MARK } else { Color32::from_gray(0xda) };
    p.rect_filled(Rect::from_center_size(pos2(x(u), r.top() + 9.5), vec2(4.0, 13.0)), 1.0, c);
    resp.widget_info(|| WidgetInfo::slider(true, v, label));
    let mut out = None;
    if resp.double_clicked() {
        out = s.def;
    } else if (resp.dragged() || resp.is_pointer_button_down_on())
        && let Some(q) = resp.interact_pointer_pos()
    {
        let u = ((q.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64;
        out = Some(match s.def {
            Some(d) if (u - z).abs() < 0.015 => d,
            _ => s.round(s.value(u)),
        });
    } else if resp.has_focus() {
        let k = ui.input_mut(|i| {
            let n = if i.modifiers.shift { 10.0 } else { 1.0 };
            let m = i.modifiers;
            i.consume_key(m, Key::ArrowRight) as i32 as f64 * n - i.consume_key(m, Key::ArrowLeft) as i32 as f64 * n
        });
        if k != 0.0 {
            out = Some((v + k * s.step).clamp(s.min, s.max));
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand);
    out.filter(|x| (x - v).abs() > 1e-9)
}
pub const LABEL: f32 = 94.0;
pub fn label(ui: &mut Ui, l: &str, width: f32) -> Response {
    // A long name may take a third more, so it is rarely cut off.
    let text = WidgetText::from(RichText::new(l).size(12.5).color(Color32::from_gray(0xbc)));
    let g = text.into_galley(ui, Some(TextWrapMode::Truncate), width * 1.34, TextStyle::Body);
    let (r, resp) = ui.allocate_exact_size(vec2(width.max(g.size().x), 20.0), Sense::click());
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g.clone(), INK);
    if g.elided { resp.on_hover_text(l) } else { resp }
}
/// A name on the left and anything on the right.
pub fn row<T>(ui: &mut Ui, l: &str, f: impl FnOnce(&mut Ui) -> T) -> T {
    ui.horizontal(|ui| {
        ui.set_min_height(23.0);
        label(ui, l, LABEL);
        f(ui)
    })
    .inner
}
/// Slider and number for a plain value.
pub fn sld(ui: &mut Ui, l: &str, v: f64, s: Span) -> Option<f64> {
    row(ui, l, |ui| {
        let w = ui.available_width() - 70.0;
        let a = slider(ui, v, s, w, l);
        let b = number(ui, v, s, 62.0, l);
        a.or(b)
    })
}
pub fn color(ui: &mut Ui, v: &str) -> Option<String> {
    let [r, g, b] = crate::paint::rgb(v);
    let mut c = [r, g, b];
    let a = ui.color_edit_button_srgb(&mut c).changed().then(|| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
    let id = ui.next_auto_id();
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| v.to_string());
    let e = ui.add(TextEdit::singleline(&mut t).desired_width(64.0).font(FontId::proportional(12.0)));
    if e.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    let ok = t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit());
    a.or_else(|| (e.changed() && ok && t != v).then(|| t.to_lowercase()))
}
pub fn text(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, v: &str, width: f32) -> Option<String> {
    let mut t = v.to_string();
    let r = ui.add(TextEdit::singleline(&mut t).id_salt(id).desired_width(width));
    r.changed().then_some(t)
}

// ---- foldable sections -------------------------------------------------------------
/// Remembers between sessions which ones are closed.
pub fn section(a: &mut App, ui: &mut Ui, title: &str, right: impl FnOnce(&mut App, &mut Ui), body: impl FnOnce(&mut App, &mut Ui)) {
    let open = !a.prefs.closed.iter().any(|c| c == title);
    let r = ui
        .horizontal(|ui| {
            ui.set_min_height(26.0);
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
            paint_icon(ui, if open { "down" } else { "right" }, r.center(), 9.0, DIM);
            let t = ui.add(Label::new(bold(title)).selectable(false).sense(Sense::click()));
            t.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, title));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| right(a, ui));
            t.clicked() || t.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        })
        .inner;
    if r {
        if open {
            a.prefs.closed.push(title.into())
        } else {
            a.prefs.closed.retain(|c| c != title)
        }
        a.prefs.save();
    }
    if open {
        body(a, ui);
        ui.add_space(5.0);
    }
    hr(ui);
}

// ---- settings of a clip that can be animated ---------------------------------------
/// Where the mouse is. When a button was just pressed: where that happened, even if the mouse has moved on since.
pub fn mouse_at(ui: &Ui) -> Option<Pos2> {
    ui.input(|i| if i.pointer.primary_pressed() { i.pointer.press_origin().or(i.pointer.latest_pos()) } else { i.pointer.latest_pos() })
}
/// Finds a setting inside a clip.
#[derive(Clone)]
pub struct Path(pub Arc<dyn Fn(&mut Clip) -> Option<&mut Param> + Send + Sync>);
pub fn path(f: impl Fn(&mut Clip) -> Option<&mut Param> + Send + Sync + 'static) -> Path {
    Path(Arc::new(f))
}
/// What someone did with a setting that can have keyframes.
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Set(f64),
    /// Something was typed that only a plug-in understands.
    Say(String),
    /// Adds a keyframe here, or removes it.
    Toggle,
    Clear,
    Reset,
    Graph,
    /// Shows another keyframe.
    Go(f64),
}
/// Name, slider, value and keyframe buttons. `t` is the frame to show, and `words` the value as a plug-in says it.
pub fn keyed(ui: &mut Ui, l: &str, now: &Param, t: f64, s: Span, words: Option<&str>, graph: bool) -> Option<Act> {
    let v = now.at(t);
    let on = now.keys().iter().any(|k| (k.t - t).abs() < 0.5);
    let mut act = None;
    ui.horizontal(|ui| {
        ui.set_min_height(23.0);
        ui.spacing_mut().item_spacing.x = 5.0;
        label(ui, l, LABEL).context_menu(|ui| {
            if ui.button("Reset").clicked() {
                act = Some(Act::Reset);
            }
            if ui.add_enabled(now.animated(), Button::new("Remove keyframes")).clicked() {
                act = Some(Act::Clear);
            }
            if graph && ui.add_enabled(now.animated(), Button::new("Show keyframe graph")).clicked() {
                act = Some(Act::Graph);
            }
        });
        let w = ui.available_width() - 62.0 - 40.0 - 10.0;
        if let Some(v) = slider(ui, v, s, w, l) {
            act = Some(Act::Set(v));
        }
        let wide = Span { min: s.min.min(s.min * 10.0), max: s.max * 10.0, ..s };
        match words {
            Some(t) => act = said(ui, l, t).map(Act::Say).or(act.take()),
            None => act = number(ui, v, wide, 62.0, l).map(Act::Set).or(act.take()),
        }
        ui.spacing_mut().item_spacing.x = 1.0;
        let small = |ui: &mut Ui, icon, size: f32, color: Color32, hint: &str, show: bool| {
            let (r, resp) = ui.allocate_exact_size(vec2(12.0, 18.0), if show { Sense::click() } else { Sense::hover() });
            if show {
                paint_icon(ui, icon, r.center(), size, if resp.hovered() { Color32::WHITE } else { color });
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hint}: {l}")));
                resp.on_hover_text(hint).clicked()
            } else {
                false
            }
        };
        let anim = now.animated();
        let gray = Color32::from_gray(0x66);
        if small(ui, "back", 8.0, gray, "Previous keyframe", anim)
            && let Some(k) = now.keys().iter().rev().find(|k| k.t < t - 0.5)
        {
            act = Some(Act::Go(k.t));
        }
        let (col, hint) = match (on, anim) {
            (true, _) => (MARK, "Remove keyframe here"),
            (_, true) => (Color32::from_rgb(0xa0, 0x8a, 0x3a), "Add keyframe here"),
            _ => (gray, "Animate this setting"),
        };
        if small(ui, "diamond", 10.0, col, hint, true) {
            act = Some(Act::Toggle);
        }
        if small(ui, "fwd", 8.0, gray, "Next keyframe", anim)
            && let Some(k) = now.keys().iter().find(|k| k.t > t + 0.5)
        {
            act = Some(Act::Go(k.t));
        }
    });
    act
}
/// A value in someone else's words. A click makes it a field to type in.
fn said(ui: &mut Ui, l: &str, t: &str) -> Option<String> {
    let id = ui.next_auto_id().with("said");
    let size = vec2(62.0, 18.0);
    if let Some(mut now) = ui.data(|d| d.get_temp::<String>(id)) {
        let r = ui.add_sized(size, TextEdit::singleline(&mut now).id(id).font(FontId::proportional(12.0)));
        let done = r.lost_focus();
        let ok = done && !ui.input(|i| i.key_pressed(Key::Escape));
        ui.data_mut(|d| if done { d.remove::<String>(id) } else { _ = d.insert_temp(id, now.clone()) });
        return (ok && now != t).then_some(now);
    }
    let r = ui.add_sized(size, Button::new(RichText::new(t).size(12.0)).fill(DEEP).truncate());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{l}: {t}")));
    if r.on_hover_text(format!("{t}\nClick to type")).clicked() {
        ui.data_mut(|d| d.insert_temp(id, t.to_string()));
        ui.memory_mut(|m| m.request_focus(id));
    }
    None
}
/// A setting of a clip. The change goes to every selected clip.
pub fn prow(a: &mut App, ui: &mut Ui, c: &Clip, l: &str, now: &Param, s: Span, p: Path) {
    let t = (a.playhead() - c.start).clamp(0, c.dur) as f64;
    match keyed(ui, l, now, t, s, None, true) {
        Some(Act::Set(v)) => a.set_param(l, &p, v),
        Some(Act::Toggle) => {
            a.toggle_key(l, &p, &c.id);
            // The new keyframe can be seen at once.
            if !now.animated() {
                a.open_lanes(&c.id);
            }
        }
        Some(Act::Clear) => a.clear_keys(l, &p, &c.id),
        Some(Act::Reset) => {
            a.clear_keys(l, &p, &c.id);
            if let Some(d) = s.def {
                a.set_param(l, &p, d);
            }
        }
        Some(Act::Graph) => a.show_graph(Spot::of(c, &*p.0)),
        Some(Act::Go(t)) => a.seek(c.start + t.round() as i64),
        Some(Act::Say(_)) | None => {}
    }
}
