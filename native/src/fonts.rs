//! Fonts and the shapes of letters. Finds the right font for every sign, also for languages that the chosen one lacks.
use crate::model::TextStyle;
use fontdb::{Database, ID, Source, Style};
use harfrust::{Buffer, BufferFlags, Direction, Feature, ShapeOptions, ShaperFont, Tag};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    color::{Brush, ColorPainter, CompositeMode, Transform as Move},
    instance::{Location, Size},
    outline::{DrawSettings, OutlinePen},
};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use tiny_skia::*;
use unicode_segmentation::UnicodeSegmentation;

type Data = Arc<dyn AsRef<[u8]> + Send + Sync>;
macro_rules! bundled {
    ($($f:literal),* $(,)?) => { [$(include_bytes!(concat!("../assets/fonts/", $f, ".ttf")) as &'static [u8]),*] };
}
static BUNDLED: [&[u8]; 22] = bundled![
    "Archivo",
    "Archivo-Italic",
    "IBMPlexSans",
    "IBMPlexSans-Italic",
    "IBMPlexMono-Regular",
    "IBMPlexMono-Bold",
    "Anton",
    "CormorantGaramond",
    "CormorantGaramond-Italic",
    "Caveat",
    "BebasNeue",
    "PlayfairDisplay",
    "PlayfairDisplay-Italic",
    "Oswald",
    "Poppins-Regular",
    "Poppins-Medium",
    "Poppins-SemiBold",
    "Poppins-Bold",
    "Poppins-Black",
    "Poppins-Italic",
    "RobotoSlab",
    "PermanentMarker",
];
/// Tried in this order when the chosen font has no such sign.
const HELP: [&str; 18] = [
    "Segoe UI",
    "Yu Gothic UI",
    "Yu Gothic",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Malgun Gothic",
    "Microsoft JhengHei",
    "Nirmala UI",
    "Leelawadee UI",
    "Segoe UI Symbol",
    "Segoe UI Historic",
    "Ebrima",
    "Gadugi",
    "Noto Sans",
    "Noto Sans CJK JP",
    "DejaVu Sans",
    "IBM Plex Sans",
    "Segoe UI Emoji",
];

/// One font at one weight.
pub struct Face {
    pub font: harfrust::Font,
    data: Data,
    index: u32,
    loc: Location,
    pub upem: f32,
    /// Made bold or slanted by us, because the font has no such version.
    pub fake_bold: bool,
    fake_slant: bool,
    colored: bool,
    paths: Mutex<HashMap<u32, Option<Arc<Path>>>>,
}
struct Pen(PathBuilder);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
impl Face {
    fn raw(&self) -> FontRef<'_> {
        FontRef::from_index((*self.data).as_ref(), self.index).expect("was read before")
    }
    /// The outline in the font's own units, with y upwards.
    pub fn path(&self, glyph: u32) -> Option<Arc<Path>> {
        if let Some(p) = self.paths.lock().unwrap().get(&glyph) {
            return p.clone();
        }
        let mut pen = Pen(PathBuilder::new());
        let g = self.raw().outline_glyphs().get(GlyphId::new(glyph));
        let ok = g.is_some_and(|g| g.draw(DrawSettings::unhinted(Size::unscaled(), &self.loc), &mut pen).is_ok());
        let p = if ok { pen.0.finish() } else { None };
        let p = p.map(Arc::new);
        self.paths.lock().unwrap().insert(glyph, p.clone());
        p
    }
    /// From font units to a size in pixels, with y downwards.
    pub fn place(&self, size: f32, x: f32, y: f32) -> Transform {
        let k = size / self.upem;
        Transform::from_row(k, 0.0, if self.fake_slant { k * 0.25 } else { 0.0 }, -k, x, y)
    }
    fn has(&self, c: char) -> bool {
        self.raw().charmap().map(c).is_some()
    }
    /// Draws an emoji. False when this glyph has no colors of its own.
    pub fn paint(&self, glyph: u32, px: &mut PixmapMut, tr: Transform, alpha: f32) -> bool {
        if !self.colored {
            return false;
        }
        let f = self.raw();
        let Some(g) = f.color_glyphs().get(GlyphId::new(glyph)) else { return false };
        let colors = match f.color_palettes().get(0) {
            Some(p) => p.colors().iter().map(|c| [c.red, c.green, c.blue, c.alpha]).collect(),
            None => vec![],
        };
        let mut p = Painter { face: self, px, tr: vec![tr], clip: vec![], colors, alpha };
        g.paint(&self.loc, &mut p).is_ok()
    }
}
struct Painter<'a, 'b> {
    face: &'a Face,
    px: &'a mut PixmapMut<'b>,
    tr: Vec<Transform>,
    clip: Vec<(Arc<Path>, Transform)>,
    colors: Vec<[u8; 4]>,
    alpha: f32,
}
impl Painter<'_, '_> {
    fn color(&self, i: u16, a: f32) -> Color {
        let c = self.colors.get(i as usize).copied().unwrap_or([0, 0, 0, 255]);
        let f = |v: u8| v as f32 / 255.0;
        Color::from_rgba(f(c[0]), f(c[1]), f(c[2]), (f(c[3]) * a * self.alpha).clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
    }
    fn stops(&self, l: &[skrifa::color::ColorStop]) -> Vec<GradientStop> {
        l.iter().map(|s| GradientStop::new(s.offset.clamp(0.0, 1.0), self.color(s.palette_index, s.alpha))).collect()
    }
}
impl ColorPainter for Painter<'_, '_> {
    fn push_transform(&mut self, t: Move) {
        let now = *self.tr.last().unwrap();
        self.tr.push(now.pre_concat(Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy)));
    }
    fn pop_transform(&mut self) {
        self.tr.pop();
    }
    fn push_clip_glyph(&mut self, g: GlyphId) {
        let t = *self.tr.last().unwrap();
        let p =
            self.face.path(g.to_u32()).unwrap_or_else(|| Arc::new(PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, 0.01, 0.01).unwrap())));
        self.clip.push((p, t));
    }
    fn push_clip_box(&mut self, b: skrifa::metrics::BoundingBox) {
        let r = Rect::from_ltrb(b.x_min, b.y_min, b.x_max.max(b.x_min + 1.0), b.y_max.max(b.y_min + 1.0));
        self.clip.push((Arc::new(PathBuilder::from_rect(r.unwrap())), *self.tr.last().unwrap()));
    }
    fn pop_clip(&mut self) {
        self.clip.pop();
    }
    fn fill(&mut self, b: Brush<'_>) {
        let Some((path, t)) = self.clip.last().cloned() else { return };
        // The brush lives in its own coordinates, the shape in others.
        let inside = t.invert().map_or(Transform::identity(), |i| i.pre_concat(*self.tr.last().unwrap()));
        let at = |p: skrifa::raw::types::Point<f32>| Point::from_xy(p.x, p.y);
        let first = |l: &[skrifa::color::ColorStop]| l.first().map_or(Color::TRANSPARENT, |s| self.color(s.palette_index, s.alpha));
        let shader = match b {
            Brush::Solid { palette_index, alpha } => Shader::SolidColor(self.color(palette_index, alpha)),
            Brush::LinearGradient { p0, p1, color_stops, .. } => {
                LinearGradient::new(at(p0), at(p1), self.stops(color_stops), SpreadMode::Pad, inside)
                    .unwrap_or_else(|| Shader::SolidColor(first(color_stops)))
            }
            Brush::RadialGradient { c0, r0, c1, r1, color_stops, .. } => {
                RadialGradient::new(at(c0), r0.max(0.0), at(c1), r1.max(0.01), self.stops(color_stops), SpreadMode::Pad, inside)
                    .unwrap_or_else(|| Shader::SolidColor(first(color_stops)))
            }
            Brush::SweepGradient { color_stops, .. } => Shader::SolidColor(first(color_stops)),
        };
        self.px.fill_path(&path, &Paint { shader, anti_alias: true, ..Default::default() }, FillRule::Winding, t, None);
    }
    fn push_layer(&mut self, _: CompositeMode) {}
}

type FaceKey = (ID, u16, bool);
pub struct Fonts {
    db: Database,
    faces: Mutex<HashMap<FaceKey, Option<Arc<Face>>>>,
    help: Mutex<HashMap<(char, bool), Option<ID>>>,
}
/// Reading the list of installed fonts takes a moment, so the app does it once, in the background, when it starts.
pub static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let mut db = Database::new();
    for f in &BUNDLED {
        db.load_font_source(Source::Binary(Arc::new(*f)));
    }
    db.load_system_fonts();
    Fonts { db, faces: Mutex::default(), help: Mutex::default() }
});
fn is_emoji(g: &str) -> bool {
    g.contains('\u{fe0f}') || g.chars().any(|c| matches!(c as u32, 0x1f000..=0x1faff))
}
/// Signs that need no picture of their own.
fn silent(c: char) -> bool {
    matches!(c as u32, 0..=0x1f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2069 | 0xfe00..=0xfe0f | 0xe0020..=0xe007f)
}
impl Fonts {
    /// The names of all fonts, for the list in the interface.
    pub fn families(&self) -> Vec<String> {
        let mut l: Vec<String> = self.db.faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
        l.retain(|n| !n.starts_with('.') && !n.starts_with('@'));
        l.sort_by_key(|n| n.to_lowercase());
        l.dedup();
        l
    }
    fn find(&self, family: &str, weight: u16, italic: bool) -> Option<ID> {
        self.db
            .faces()
            .filter(|f| f.families.iter().any(|n| n.0.eq_ignore_ascii_case(family)))
            .min_by_key(|f| ((f.style == Style::Normal) == italic, f.stretch != Default::default(), f.weight.0.abs_diff(weight)))
            .map(|f| f.id)
    }
    fn face(&self, id: ID, weight: u16, italic: bool) -> Option<Arc<Face>> {
        let key = (id, weight, italic);
        if let Some(f) = self.faces.lock().unwrap().get(&key) {
            return f.clone();
        }
        let made = self.open(id, weight, italic).map(Arc::new);
        self.faces.lock().unwrap().insert(key, made.clone());
        made
    }
    fn open(&self, id: ID, weight: u16, italic: bool) -> Option<Face> {
        let info = self.db.face(id)?;
        let data: Data = match &info.source {
            Source::Binary(d) => d.clone(),
            Source::File(p) | Source::SharedFile(p, _) => Arc::new(std::fs::read(p).ok()?),
        };
        let raw = FontRef::from_index((*data).as_ref(), info.index).ok()?;
        let wght = raw.axes().iter().find(|a| a.tag() == Tag::new(b"wght"));
        let w = wght.as_ref().map(|a| (weight as f32).clamp(a.min_value(), a.max_value()));
        let loc = raw.axes().location(w.map(|w| ("wght", w)));
        let font = harfrust::Font::new(harfrust::font::Blob::from(data.clone()), info.index)?;
        let font = match w {
            Some(w) => font.instance_builder().variations([("wght", w)]).build(),
            None => font,
        };
        let have = w.map_or(info.weight.0, |w| w as u16);
        let colored = raw.color_glyphs().any_color();
        Some(Face {
            upem: (font.units_per_em() as f32).max(1.0),
            font,
            loc,
            index: info.index,
            fake_bold: weight >= 600 && have < 550,
            fake_slant: italic && info.style == Style::Normal,
            colored,
            paths: Mutex::default(),
            data,
        })
    }
    /// The font that a title asks for, or the one that stands in for it.
    pub fn pick(&self, s: &TextStyle) -> Arc<Face> {
        let w = s.weight.clamp(1.0, 1000.0) as u16;
        [s.font.as_str(), "Segoe UI", "Noto Sans", "IBM Plex Sans"]
            .iter()
            .find_map(|n| self.face(self.find(n, w, s.italic)?, w, s.italic))
            .expect("IBM Plex Sans is part of the program")
    }
    /// A font that has this sign.
    fn help(&self, c: char, japanese: bool, w: u16, italic: bool) -> Option<Arc<Face>> {
        let known = self.help.lock().unwrap().get(&(c, japanese)).copied();
        let id = known.unwrap_or_else(|| {
            let has = |id: &ID| {
                self.db.with_face_data(*id, |d, i| FontRef::from_index(d, i).is_ok_and(|f| f.charmap().map(c).is_some())) == Some(true)
            };
            let chinese = matches!(c as u32, 0x3400..=0x9fff | 0x20000..=0x3ffff) && !japanese;
            let first = chinese.then_some(["Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans CJK SC"]).into_iter().flatten();
            let emoji = (c as u32 >= 0x1f000).then_some(["Segoe UI Emoji", "Noto Color Emoji"]).into_iter().flatten();
            let id = emoji.chain(first).chain(HELP).filter_map(|n| self.find(n, 400, false)).find(has);
            let id = id.or_else(|| self.db.faces().map(|f| f.id).find(has));
            self.help.lock().unwrap().insert((c, japanese), id);
            id
        })?;
        // The same family may have a heavier version.
        let name = self.db.face(id)?.families.first()?.0.clone();
        let better = self.find(&name, w, italic).and_then(|i| self.face(i, w, italic)).filter(|f| f.has(c));
        better.or_else(|| self.face(id, w, italic))
    }
}
trait AnyColor {
    fn any_color(&self) -> bool;
}
impl AnyColor for skrifa::color::ColorGlyphCollection<'_> {
    /// Whether the font has colors at all. Its table says so, a look at some glyphs is not needed.
    fn any_color(&self) -> bool {
        (0..20000).step_by(7).any(|g| self.get(GlyphId::new(g)).is_some())
    }
}

pub struct Glyph {
    pub face: Arc<Face>,
    pub id: u32,
    pub x: f32,
    pub y: f32,
}
#[derive(Default)]
pub struct Shaped {
    pub glyphs: Vec<Glyph>,
    pub w: f32,
    /// How long the line under it is.
    pub under: f32,
}
impl Shaped {
    /// Bold made by us is drawn in two steps, which would show when the letters are transparent.
    pub fn two_steps(&self) -> bool {
        self.glyphs.iter().any(|g| g.face.fake_bold)
    }
}
/// Turns a piece of text into glyphs at a size in pixels. `gap` is the extra space after every letter.
pub fn shape(text: &str, main: &Arc<Face>, s: &TextStyle, size: f32, gap: f32) -> Shaped {
    let mut out = Shaped::default();
    if text.is_empty() {
        return out;
    }
    let japanese = text.chars().any(|c| matches!(c as u32, 0x3040..=0x30ff));
    let w = s.weight.clamp(1.0, 1000.0) as u16;
    let bidi = unicode_bidi::BidiInfo::new(text, None);
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let rtl = levels[run.start].is_rtl();
            // Pieces that one font can show.
            let mut parts: Vec<(Arc<Face>, std::ops::Range<usize>)> = vec![];
            for (i, g) in text[run.clone()].grapheme_indices(true) {
                let r = run.start + i..run.start + i + g.len();
                let missing = g.chars().find(|c| !silent(*c) && !main.has(*c));
                let missing = if is_emoji(g) && !main.colored { g.chars().next() } else { missing };
                let face = match missing {
                    None => main.clone(),
                    Some(c) => {
                        let last = parts.last().map(|p| &p.0).filter(|f| !Arc::ptr_eq(f, main) && f.has(c)).cloned();
                        last.or_else(|| FONTS.help(c, japanese, w, s.italic)).unwrap_or_else(|| main.clone())
                    }
                };
                match parts.last_mut() {
                    Some(p) if Arc::ptr_eq(&p.0, &face) => p.1.end = r.end,
                    _ => parts.push((face, r)),
                }
            }
            if rtl {
                parts.reverse();
            }
            for (face, r) in parts {
                let mut b = Buffer::new();
                b.push_str(&text[r.clone()]);
                b.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
                b.set_flags(BufferFlags::default());
                b.guess_segment_properties();
                // Letters that are set apart don't melt into one.
                let apart = [Feature::new(Tag::new(b"liga"), 0, ..), Feature::new(Tag::new(b"clig"), 0, ..)];
                let o = ShapeOptions::new().features(if gap != 0.0 { &apart } else { &[] });
                if harfrust::shape(&ShaperFont::new(&face.font), &mut b, o).is_err() {
                    continue;
                }
                let k = size / face.upem;
                let infos = b.glyph_infos();
                for (i, (g, p)) in infos.iter().zip(b.glyph_positions()).enumerate() {
                    out.glyphs.push(Glyph {
                        face: face.clone(),
                        id: g.glyph_id,
                        x: out.w + p.x_offset as f32 * k,
                        y: -p.y_offset as f32 * k,
                    });
                    out.w += p.x_advance as f32 * k;
                    if infos.get(i + 1).is_none_or(|n| n.cluster != g.cluster) {
                        out.w += gap;
                    }
                }
            }
        }
    }
    out
}
