//! Titles, captions, shapes and masks, drawn like in version 1: into a picture that the graphics chip then uses.
use crate::fonts::{FONTS, Face, Shaped, shape};
use crate::model::{
    Align, Bar, CaptionAnim, CaptionStyle, Highlight, Mask, MaskKind, MaskMode, MaskPoint, Param, ShapeKey, ShapeKind, ShapeProps,
    TextAnim, TextLoop, TextProps, TextStyle, Unit, VAlign,
};
use crate::rich::Part;
use std::f64::consts::PI;
use std::sync::Arc;
use tiny_skia::{
    Color, FillRule, GradientStop, IntRect, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint,
    Point, Rect, Shader, SpreadMode, Stroke, Transform,
};
use unicode_segmentation::UnicodeSegmentation;

pub fn rgb(h: &str) -> [u8; 3] {
    let n = u32::from_str_radix(h.trim_start_matches('#').get(..6).unwrap_or("0"), 16).unwrap_or(0);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}
fn color(h: &str, a: f32) -> Color {
    let [r, g, b] = rgb(h);
    let mut c = Color::from_rgba8(r, g, b, 255);
    c.set_alpha(a.clamp(0.0, 1.0));
    c
}
fn solid(c: Color) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(c), anti_alias: true, ..Default::default() }
}

// ---- blur --------------------------------------------------------------------------
/// Softens a picture with `n` channels. Three passes of an average come very close to a real Gaussian blur.
fn blur(d: &mut [f32], w: usize, h: usize, n: usize, sigma: f32) {
    if sigma < 0.15 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0f32; d.len()];
    if sigma < 2.0 {
        let r = (sigma * 3.0).ceil() as isize;
        let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
        let sum: f32 = k.iter().sum();
        for (row, out) in d.chunks_exact(w * n).zip(tmp.chunks_exact_mut(w * n)) {
            for (i, k) in (-r..=r).zip(&k) {
                for x in 0..w {
                    let q = x as isize + i;
                    if q >= 0 && q < w as isize {
                        for c in 0..n {
                            out[x * n + c] += row[q as usize * n + c] * k / sum;
                        }
                    }
                }
            }
        }
        d.fill(0.0);
        for (i, k) in (-r..=r).zip(&k) {
            for y in 0..h as isize {
                if (0..h as isize).contains(&(y + i)) {
                    let (o, s) = (y as usize * w * n, (y + i) as usize * w * n);
                    d[o..o + w * n].iter_mut().zip(&tmp[s..s + w * n]).for_each(|(o, s)| *o += s * k / sum);
                }
            }
        }
        return;
    }
    let ideal = (4.0 * sigma * sigma + 1.0).sqrt();
    let mut small = ideal as usize;
    small -= 1 - small % 2;
    let m = ((12.0 * sigma * sigma - (3 * small * small + 12 * small + 9) as f32) / -(4.0 * small as f32 + 4.0)).round();
    for pass in 0..3 {
        let r = if (pass as f32) < m { small } else { small + 2 } / 2;
        let f = 1.0 / (2 * r + 1) as f32;
        for (row, out) in d.chunks_exact(w * n).zip(tmp.chunks_exact_mut(w * n)) {
            for c in 0..n {
                let mut s: f32 = (0..r.min(w)).map(|x| row[x * n + c]).sum();
                for x in 0..w {
                    if x + r < w {
                        s += row[(x + r) * n + c];
                    }
                    if x > r {
                        s -= row[(x - r - 1) * n + c];
                    }
                    out[x * n + c] = s * f;
                }
            }
        }
        let row = w * n;
        let mut s = vec![0f32; row];
        let add = |s: &mut [f32], y: usize, k: f32| s.iter_mut().zip(&tmp[y * row..(y + 1) * row]).for_each(|(s, v)| *s += v * k);
        for y in 0..r.min(h) {
            add(&mut s, y, 1.0);
        }
        for y in 0..h {
            if y + r < h {
                add(&mut s, y + r, 1.0);
            }
            if y > r {
                add(&mut s, y - r - 1, -1.0);
            }
            d[y * row..(y + 1) * row].iter_mut().zip(&s).for_each(|(o, s)| *o = s * f);
        }
    }
}
fn blur_bytes(b: &mut [u8], w: usize, h: usize, n: usize, sigma: f32) {
    let mut d: Vec<f32> = b.iter().map(|v| *v as f32).collect();
    blur(&mut d, w, h, n, sigma);
    b.iter_mut().zip(&d).for_each(|(b, d)| *b = (d + 0.5) as u8);
}

// ---- text layout -------------------------------------------------------------------
/// Letters that look alike.
struct Look {
    st: TextStyle,
    face: Arc<Face>,
    size: f32,
    gap: f32,
}
/// A part of a word with one look.
struct Run {
    s: Shaped,
    text: String,
    /// Where it begins in its word, in letters and in pixels.
    at: usize,
    x: f32,
    look: usize,
}
struct Word {
    text: String,
    /// Where it begins in the whole text. Counted in the letters that are shown.
    at: usize,
    x: f32,
    w: f32,
    i: usize,
    runs: Vec<Run>,
}
struct Line {
    words: Vec<Word>,
    w: f32,
    y: f32,
    /// Its height, and the size of its largest letters.
    h: f32,
    sz: f32,
}
impl Line {
    /// Where the letters stand, when the text begins at `top`.
    fn base(&self, top: f32) -> f32 {
        top + self.y + (self.h - self.sz) / 2.0 + self.sz * 0.76 + self.sz * 0.1
    }
}
struct Layout {
    lines: Vec<Line>,
    w: f32,
    h: f32,
    looks: Vec<Look>,
    /// The letter of the title for every letter that is shown. Capitals can be longer.
    from: Vec<usize>,
}
/// Scripts that are written without spaces.
fn dense(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0x0e00..=0x0e7f))
}
fn layout(text: &str, s: &TextStyle, parts: &[Part], max: f32, k: f32) -> Layout {
    let mut looks: Vec<Look> = vec![];
    for own in [None].into_iter().chain(parts.iter().map(|p| Some(&p.own))) {
        let st = own.map_or_else(|| s.clone(), |o| o.on(s));
        let size = st.size as f32 * k;
        looks.push(Look { face: FONTS.pick(&st), size, gap: st.tracking as f32 / 1000.0 * size, st });
    }
    // The look of every letter.
    let mut full = String::with_capacity(text.len());
    let (mut from, mut look): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    let mut next = 0;
    for (i, c) in text.chars().enumerate() {
        while next < parts.len() && parts[next].to <= i {
            next += 1;
        }
        let l = if parts.get(next).is_some_and(|p| p.from <= i) { next + 1 } else { 0 };
        let before = full.len();
        if looks[l].st.upper {
            full.extend(c.to_uppercase());
        } else {
            full.push(c);
        }
        for _ in full[before..].chars() {
            from.push(i);
            look.push(l);
        }
    }
    let make = |t: &str, l: usize| shape(t, &looks[l].face, &looks[l].st, looks[l].size, looks[l].gap);
    let spaces: Vec<f32> =
        (0..looks.len()).map(|l| make(" ", l).w + (looks[l].st.stroke.min(looks[l].st.size * 0.12) * 1.3) as f32 * k).collect();
    // The look of a letter, and of the one before the end.
    let of = |i: usize| look.get(i).or(look.last()).copied().unwrap_or(0);
    let word = |t: &str, at: usize| -> (Vec<Run>, f32) {
        let n = t.chars().count();
        let whole = parts.is_empty() || joined(t) || (at..at + n).all(|i| of(i) == of(at));
        if whole {
            let s = make(t, of(at));
            let w = s.w;
            return (vec![Run { s, text: t.into(), at: 0, x: 0.0, look: of(at) }], w);
        }
        let mut l: Vec<(String, usize, usize)> = vec![];
        let mut i = 0;
        for g in t.graphemes(true) {
            match l.last_mut() {
                Some(q) if q.2 == of(at + i) => q.0 += g,
                _ => l.push((g.into(), i, of(at + i))),
            }
            i += g.chars().count();
        }
        let mut x = 0.0;
        let runs = l.into_iter().map(|(text, at, look)| {
            let s = make(&text, look);
            x += s.w;
            Run { x: x - s.w, s, text, at, look }
        });
        (runs.collect(), x)
    };
    let mut lines: Vec<Line> = vec![];
    let mut n = 0;
    let mut start = 0;
    for para in full.split('\n') {
        let packed = dense(para);
        let words: Vec<&str> = if packed {
            para.split_word_bounds().collect()
        } else {
            // Several spaces count as one, but a space at an end keeps its place.
            let mut v: Vec<&str> = para.split(' ').collect();
            let last = v.len().saturating_sub(1);
            let mut i = 0;
            v.retain(|w| {
                i += 1;
                !w.is_empty() || i == 1 || i == last + 1
            });
            v
        };
        let first = lines.len();
        let (mut cur, mut x): (Vec<Word>, f32) = (vec![], 0.0);
        let push = |cur: &mut Vec<Word>, lines: &mut Vec<Line>| {
            let w = cur.last().map_or(0.0, |w| w.x + w.w);
            lines.push(Line { words: std::mem::take(cur), w, y: 0.0, h: 0.0, sz: 0.0 });
        };
        // Bytes and letters go on together.
        let (mut byte, mut letter) = (0, start);
        for t in words {
            let b = t.as_ptr() as usize - para.as_ptr() as usize;
            letter += para[byte..b].chars().count();
            byte = b;
            let (runs, w) = word(t, letter);
            if !cur.is_empty() && x + w > max {
                push(&mut cur, &mut lines);
                x = 0.0;
            }
            cur.push(Word { text: t.into(), at: letter, x, w, i: n, runs });
            n += 1;
            x += w + if packed { 0.0 } else { spaces[of(letter + t.chars().count())] };
        }
        push(&mut cur, &mut lines);
        // Lines with Arabic or Hebrew: put the words in the order in which they are seen.
        let bidi = unicode_bidi::BidiInfo::new(para, None);
        if bidi.has_rtl() {
            let byte = |i: usize| para.char_indices().nth(i - start).map_or(para.len(), |x| x.0);
            for l in &mut lines[first..] {
                let levels: Vec<_> =
                    l.words.iter().map(|w| bidi.levels.get(byte(w.at)).copied().unwrap_or(unicode_bidi::Level::ltr())).collect();
                let mut x = 0.0;
                for i in unicode_bidi::BidiInfo::reorder_visual(&levels) {
                    let w = &mut l.words[i];
                    w.x = x;
                    x += w.w + if packed { 0.0 } else { spaces[of(w.at + w.text.chars().count())] };
                    if levels[i].is_rtl() && w.runs.len() > 1 {
                        w.runs.iter_mut().for_each(|r| r.x = w.w - r.x - r.s.w);
                    }
                }
            }
        }
        start += para.chars().count() + 1;
    }
    let mut y = 0.0;
    for (i, l) in lines.iter_mut().enumerate() {
        let big = l.words.iter().flat_map(|w| &w.runs).map(|r| looks[r.look].size).fold(0f32, f32::max);
        l.sz = if parts.is_empty() || big == 0.0 { looks[0].size } else { big };
        l.h = l.sz * s.leading as f32;
        l.y = if parts.is_empty() { i as f32 * l.h } else { y };
        y += l.h;
        // Lines under the letters go on between the words.
        for w in 0..l.words.len() {
            let to = l.words.get(w + 1).filter(|n| looks[n.runs[0].look].st.underline).map_or(0.0, |n| n.x);
            let (x, last) = (l.words[w].x, l.words[w].runs.len() - 1);
            for (i, r) in l.words[w].runs.iter_mut().enumerate().filter(|(_, r)| looks[r.look].st.underline) {
                r.s.under = if i == last && to > x { to - x - r.x } else { r.s.w };
            }
        }
    }
    let w = lines.iter().fold(0f32, |m, l| m.max(l.w));
    let h = if parts.is_empty() { lines.len() as f32 * looks[0].size * s.leading as f32 } else { y };
    Layout { w, h, lines, looks, from }
}

// ---- drawing glyphs ----------------------------------------------------------------
#[derive(Clone)]
enum Ink<'a> {
    Fill(&'a Shader<'static>),
    Stroke(Color, f32),
}
fn shader_of(i: &Ink) -> Shader<'static> {
    match i {
        Ink::Fill(s) => (*s).clone(),
        Ink::Stroke(c, _) => Shader::SolidColor(*c),
    }
}
/// Draws glyphs that start at x on the baseline y. Everything is moved by `t` afterwards.
fn glyphs(px: &mut PixmapMut, s: &Shaped, size: f32, x: f32, y: f32, t: Transform, ink: &Ink, alpha: f32) {
    if s.under > 0.0
        && let Some(r) = Rect::from_xywh(x, y + size * 0.11, s.under, size * 0.065)
    {
        let mut shader = shader_of(ink);
        shader.apply_opacity(alpha);
        let (p, paint) = (PathBuilder::from_rect(r), Paint { shader, anti_alias: true, ..Default::default() });
        match ink {
            Ink::Fill(_) => px.fill_path(&p, &paint, FillRule::Winding, t, None),
            Ink::Stroke(_, w) => {
                px.stroke_path(&p, &paint, &Stroke { width: *w, line_join: LineJoin::Round, ..Default::default() }, t, None)
            }
        }
    }
    for g in &s.glyphs {
        let local = g.face.place(size, x + g.x, y + g.y);
        if let Ink::Fill(_) = ink
            && g.face.paint(g.id, px, t.pre_concat(local), alpha)
        {
            continue;
        }
        let Some(p) = g.face.path(g.id) else { continue };
        // Glyphs outside the picture cost nothing.
        let Some(p) = Path::clone(&p).transform(local) else { continue };
        match ink {
            Ink::Fill(shader) => {
                let mut shader = (*shader).clone();
                shader.apply_opacity(alpha);
                px.fill_path(&p, &Paint { shader, anti_alias: true, ..Default::default() }, FillRule::Winding, t, None);
                if g.face.fake_bold {
                    let mut shader = shader_of(ink);
                    shader.apply_opacity(alpha);
                    let st = Stroke { width: size / 32.0, line_join: LineJoin::Miter, ..Default::default() };
                    px.stroke_path(&p, &Paint { shader, anti_alias: true, ..Default::default() }, &st, t, None);
                }
            }
            Ink::Stroke(c, w) => {
                let mut c = *c;
                c.apply_opacity(alpha);
                let w = *w + if g.face.fake_bold { size / 32.0 } else { 0.0 };
                let st = Stroke { width: w, line_join: LineJoin::Round, miter_limit: 2.0, ..Default::default() };
                px.stroke_path(&p, &solid(c), &st, t, None);
            }
        }
    }
}
/// Where glyphs can be, with room around them.
fn area(px: &PixmapMut, s: &Shaped, size: f32, x: f32, y: f32, t: Transform, room: f32) -> Option<IntRect> {
    let r = Rect::from_ltrb(x - size * 0.4, y - size * 1.4, x + s.w.max(s.under) + size * 0.4, y + size * 0.7)?;
    let r = r.transform(t)?.outset(room, room)?;
    let whole = IntRect::from_xywh(0, 0, px.width(), px.height())?;
    whole.intersect(&r.round_out()?)
}
struct Shadow<'a> {
    color: &'a str,
    sigma: f32,
    x: f32,
    y: f32,
}
/// Like `glyphs`, but softened, with a shadow, or cut off above and below.
#[allow(clippy::too_many_arguments)]
fn special(
    px: &mut PixmapMut,
    s: &Shaped,
    size: f32,
    x: f32,
    y: f32,
    t: Transform,
    inks: &[Ink],
    alpha: f32,
    soft: f32,
    shadow: Option<&Shadow>,
    rows: Option<(f32, f32)>,
    cols: Option<(f32, f32)>,
) {
    let wide = inks.iter().fold(0f32, |m, i| if let Ink::Stroke(_, w) = i { m.max(*w) } else { m });
    let far = shadow.map_or(0.0, |d| d.sigma * 3.0 + d.x.abs().max(d.y.abs()));
    let Some(r) = area(px, s, size, x, y, t, wide + soft * 3.0 + far + 2.0) else { return };
    let (w, h) = (r.width(), r.height());
    let Some(mut l) = Pixmap::new(w, h) else { return };
    let t = t.post_translate(-r.x() as f32, -r.y() as f32);
    let cut = |l: &mut Pixmap| {
        if let Some((a, b)) = cols {
            // Soft edges, because this one moves slowly.
            let (a, b) = (a - r.x() as f32, b - r.x() as f32);
            for (i, p) in l.data_mut().chunks_exact_mut(4).enumerate() {
                let x = (i % w as usize) as f32;
                let k = (x + 1.0 - a).clamp(0.0, 1.0) * (b - x).clamp(0.0, 1.0);
                if k < 1.0 {
                    p.iter_mut().for_each(|v| *v = (*v as f32 * k + 0.5) as u8);
                }
            }
        }
        let Some((a, b)) = rows else { return };
        let (a, b) = (((a - r.y() as f32).round().max(0.0) as usize).min(h as usize), (b - r.y() as f32).round().max(0.0) as usize);
        let row = w as usize * 4;
        let d = l.data_mut();
        d[..a * row].fill(0);
        d[b.min(h as usize) * row..].fill(0);
    };
    let paint = PixmapPaint { opacity: alpha, ..Default::default() };
    for ink in inks {
        l.fill(Color::TRANSPARENT);
        glyphs(&mut l.as_mut(), s, size, x, y, t, ink, 1.0);
        if soft > 0.3 {
            blur_bytes(l.data_mut(), w as usize, h as usize, 4, soft);
        }
        if let Some(d) = shadow {
            let mut a: Vec<f32> = l.pixels().iter().map(|p| p.alpha() as f32).collect();
            blur(&mut a, w as usize, h as usize, 1, d.sigma);
            let [cr, cg, cb] = rgb(d.color).map(|v| v as f32 / 255.0);
            let (dx, dy) = (d.x.round() as i64, d.y.round() as i64);
            let mut m = Pixmap::new(w, h).unwrap();
            for (i, p) in m.data_mut().chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as i64 % w as i64 - dx, i as i64 / w as i64 - dy);
                if x >= 0 && y >= 0 && x < w as i64 && y < h as i64 {
                    let v = a[(y * w as i64 + x) as usize] + 0.5;
                    p.copy_from_slice(&[(v * cr) as u8, (v * cg) as u8, (v * cb) as u8, v as u8]);
                }
            }
            cut(&mut m);
            px.draw_pixmap(r.x(), r.y(), m.as_ref(), &paint, Transform::identity(), None);
        }
        cut(&mut l);
        px.draw_pixmap(r.x(), r.y(), l.as_ref(), &paint, Transform::identity(), None);
    }
}
fn round_rect(b: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if r < 0.01 {
        if let Some(q) = Rect::from_xywh(x, y, w, h) {
            b.push_rect(q);
        }
        return;
    }
    let c = r * 0.447_715_2;
    let (x1, y1) = (x + w, y + h);
    b.move_to(x + r, y);
    b.line_to(x1 - r, y);
    b.cubic_to(x1 - c, y, x1, y + c, x1, y + r);
    b.line_to(x1, y1 - r);
    b.cubic_to(x1, y1 - c, x1 - c, y1, x1 - r, y1);
    b.line_to(x + r, y1);
    b.cubic_to(x + c, y1, x, y1 - c, x, y1 - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + c, x + c, y, x + r, y);
    b.close();
}

// ---- titles ------------------------------------------------------------------------
fn back(p: f32) -> f32 {
    1.0 + 2.7 * (p - 1.0).powi(3) + 1.7 * (p - 1.0).powi(2)
}
#[derive(Clone, Copy)]
struct State {
    a: f32,
    dx: f32,
    dy: f32,
    s: f32,
    r: f32,
    b: f32,
    /// How wide and how high it is besides, and how much of it is uncovered.
    w: f32,
    h: f32,
    cut: f32,
    /// How far the letters are pushed apart.
    far: f32,
}
const STILL: State = State { a: 1.0, dx: 0.0, dy: 0.0, s: 1.0, r: 0.0, b: 0.0, w: 1.0, h: 1.0, cut: 1.0, far: 0.0 };
/// Something that falls and is thrown up again, a little less high each time.
fn bounce(p: f32) -> f32 {
    let q = |a: f32, b: f32| 7.5625 * (p - a).powi(2) + b;
    if p < 1.0 / 2.75 {
        q(0.0, 0.0)
    } else if p < 2.0 / 2.75 {
        q(1.5 / 2.75, 0.75)
    } else if p < 2.5 / 2.75 {
        q(2.25 / 2.75, 0.9375)
    } else {
        q(2.625 / 2.75, 0.984_375)
    }
}
/// A movement that goes on all the time. `u` counts the rounds.
fn around(a: TextLoop, u: f32, sz: f32, i: usize) -> State {
    let mut o = STILL;
    let turn = 2.0 * PI as f32;
    match a {
        TextLoop::None => {}
        TextLoop::Wave => o.dy = -((u - i as f32 * 0.09) * turn).sin() * sz * 0.12,
        TextLoop::Pulse => o.s = 1.0 + (0.5 - 0.5 * ((u - i as f32 * 0.05) * turn).cos()) * 0.09,
        TextLoop::Float => o.dy = -(u * turn + i as f32 * 1.7).sin() * sz * 0.06,
        TextLoop::Swing => o.r = ((u - i as f32 * 0.07) * turn).sin() * 0.09,
        TextLoop::Blink => o.a = if (u - i as f32 * 0.04).rem_euclid(1.0) < 0.6 { 1.0 } else { 0.0 },
        TextLoop::Shake => {
            // Eight places in every round, the same on every computer.
            let n = (u * 8.0).floor() as i64 * 31 + i as i64 * 7;
            let of = |k: i64| ((n * 7919 + k * 104_729).rem_euclid(2003) as f32 / 1001.0) - 1.0;
            (o.dx, o.dy, o.r) = (of(1) * sz * 0.03, of(2) * sz * 0.03, of(3) * 0.03);
        }
    }
    o
}
fn moving(a: TextAnim, p: f32, sz: f32, sign: f32) -> State {
    let mut o = STILL;
    if a == TextAnim::None || p >= 1.0 {
        return o;
    }
    let q = (1.0 - p).powi(3);
    let shown = if p > 0.0 { 1.0 } else { 0.0 };
    o.a = (p * 2.0).clamp(0.0, 1.0);
    match a {
        TextAnim::None => {}
        TextAnim::Fade => o.a = p,
        TextAnim::SlideUp => o.dy = q * sz * 0.8 * sign,
        TextAnim::SlideDown => o.dy = -q * sz * 0.8 * sign,
        TextAnim::SlideLeft => o.dx = q * sz * 1.2 * sign,
        TextAnim::Pop => (o.s, o.a) = (back(p).max(0.001), (p * 4.0).clamp(0.0, 1.0)),
        TextAnim::Blur => (o.b, o.a) = (q * sz * 0.35, p),
        TextAnim::Rise => (o.dy, o.a) = (q * sz * 1.1 * sign, shown),
        TextAnim::Spin => (o.r, o.s) = (q * 0.9 * sign, 0.4 + 0.6 * (1.0 - q)),
        TextAnim::Typewriter => o.a = shown,
        TextAnim::SlideRight => o.dx = -q * sz * 1.2 * sign,
        TextAnim::Bounce => o.dy = -(1.0 - bounce(p)) * sz * 1.4,
        TextAnim::Drop => (o.s, o.a) = (1.0 + 1.6 * (1.0 - p).powi(2), p),
        TextAnim::Grow => (o.s, o.a) = (1.0 - q * 0.6, p),
        TextAnim::Shrink => (o.s, o.a) = (1.0 + q * 0.5, p),
        TextAnim::Flip => o.h = (1.0 - q).max(0.001),
        TextAnim::Wipe => (o.cut, o.a) = (1.0 - (1.0 - p).powi(2), shown),
        TextAnim::Spread => (o.far, o.a) = (q * 0.5, p),
    }
    o
}
/// A better frame for writing in a title, when its letters are moving in or out at frame f.
pub fn still_frame(t: &TextProps, f: i64, dur: i64) -> Option<i64> {
    let span = (t.anim_dur + t.stagger * t.text.chars().count() as f64 + 1.0) as i64;
    let first = if t.anim_in == TextAnim::None { 0 } else { span };
    let last = if t.anim_out == TextAnim::None { dur - 1 } else { dur - 1 - span };
    let to = if first > last { dur / 2 } else { f.clamp(first, last) };
    (to != f).then_some(to)
}
/// Whether a title looks different from frame to frame at this moment.
pub fn text_moves(t: &TextProps, f: f64, dur: i64) -> bool {
    if t.anim_loop != TextLoop::None {
        return true;
    }
    let span = t.anim_dur + t.stagger * t.text.encode_utf16().count() as f64 + 2.0;
    (t.anim_in != TextAnim::None && f < span) || (t.anim_out != TextAnim::None && f > dur as f64 - span)
}
/// Letters of these scripts depend on their neighbors, so they only move as whole words.
fn joined(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x0590..=0x0dff | 0x0f00..=0x109f | 0x1780..=0x17ff | 0xfb1d..=0xfefc))
}
struct Piece<'a> {
    /// Glyphs, where they begin, and their look.
    parts: Vec<(&'a Shaped, f32, usize)>,
    own: Option<(Shaped, usize)>,
    x: f32,
    y: f32,
    w: f32,
    /// The size of its largest letters.
    sz: f32,
    /// The middle of its line.
    mid: f32,
}
fn title_layout(t: &TextProps, sw: f64, k: f32) -> Layout {
    layout(&t.text, &t.style, &t.parts, sw as f32 * k * t.style.max_width as f32 / 100.0, k)
}
/// Where the text of a title is, in pixels of the sequence.
pub fn title_box(t: &TextProps, sw: f64, sh: f64) -> [f64; 4] {
    let l = layout(&t.text, &t.style, &t.parts, (sw * t.style.max_width / 100.0) as f32, 1.0);
    let (x, top) = title_place(t, &l, sw as f32, sh as f32, 1.0);
    [x(l.w) as f64, top as f64, l.w as f64, l.h as f64]
}
/// Where the cursor stands before a letter: x, the top, and the height of the line.
pub type Caret = [f64; 3];
/// The places of the cursor before every letter and at the end, in pixels of the sequence.
pub fn carets(t: &TextProps, sw: f64, sh: f64) -> Vec<Caret> {
    let l = title_layout(t, sw, 1.0);
    let (at, top) = title_place(t, &l, sw as f32, sh as f32, 1.0);
    let n = t.text.chars().count();
    let mut out: Vec<Option<Caret>> = vec![None; n + 1];
    let shown = l.from.len();
    let mut put = |i: usize, c: Caret| {
        // Letter i of the shown text. The end belongs to the last letter.
        let i = if i >= shown { n } else { l.from[i] };
        out[i].get_or_insert(c);
    };
    for q in &l.lines {
        let x0 = at(q.w);
        let c = |x: f32| [(x0 + x) as f64, (top + q.y) as f64, q.h as f64];
        for w in &q.words {
            let count = w.text.chars().count();
            for r in &w.runs {
                let look = &l.looks[r.look];
                let rtl = unicode_bidi::BidiInfo::new(&r.text, None).has_rtl();
                let mut i = 0;
                for (b, g) in r.text.grapheme_indices(true) {
                    let x = shape(&r.text[..b], &look.face, &look.st, look.size, look.gap).w;
                    put(w.at + r.at + i, c(w.x + if rtl { r.x + r.s.w - x } else { r.x + x }));
                    i += g.chars().count();
                }
                if r.at + i == count {
                    put(w.at + count, c(w.x + if rtl { r.x } else { r.x + r.s.w }));
                }
            }
        }
    }
    // Letters that have no place of their own, like the second of two spaces.
    let mut last = [at(0.0) as f64, top as f64, l.lines.first().map_or(0.0, |l| l.h) as f64];
    out.into_iter()
        .map(|c| {
            last = c.unwrap_or(last);
            last
        })
        .collect()
}
fn title_place(t: &TextProps, l: &Layout, sw: f32, sh: f32, k: f32) -> (impl Fn(f32) -> f32 + use<>, f32) {
    let s = &t.style;
    let bw = sw * k * s.max_width as f32 / 100.0;
    let bx = sw * k / 2.0 - bw / 2.0 + t.pos_x as f32 * k;
    let top = match s.valign {
        VAlign::Top => sh * k * 0.08,
        VAlign::Bottom => sh * k * 0.92 - l.h,
        VAlign::Middle => sh * k / 2.0 - l.h / 2.0,
    } + t.pos_y as f32 * k;
    let (align, point) = (s.align, t.point);
    let mid = sw * k / 2.0 + t.pos_x as f32 * k;
    let at = move |w: f32| match align {
        Align::Left if point => mid,
        Align::Right if point => mid - w,
        Align::Left => bx,
        Align::Right => bx + bw - w,
        Align::Center => bx + (bw - w) / 2.0,
    };
    (at, top)
}
/// The line beside a text. It grows together with the first letters.
fn accent(px: &mut PixmapMut, s: &TextStyle, b: [f32; 4], k: f32, shown: f32) {
    let (w, gap) = (s.bar_size as f32 * k, s.bar_gap as f32 * k);
    let ([x0, y0, x1, y1], u) = (b, 1.0 - (1.0 - shown).powi(3));
    let (mw, mh) = ((x1 - x0) * u, (y1 - y0) * u);
    let from = match s.align {
        Align::Left => x0,
        Align::Right => x1 - mw,
        Align::Center => (x0 + x1 - mw) / 2.0,
    };
    let r = match s.bar {
        Bar::None => return,
        Bar::Left => (x0 - gap - w, y0 + (y1 - y0 - mh) / 2.0, w, mh),
        Bar::Right => (x1 + gap, y0 + (y1 - y0 - mh) / 2.0, w, mh),
        Bar::Under => (from, y1 + gap, mw, w),
        Bar::Over => (from, y0 - gap - w, mw, w),
    };
    if let Some(r) = Rect::from_xywh(r.0, r.1, r.2.max(0.01), r.3.max(0.01)).filter(|_| shown > 0.0) {
        px.fill_path(&PathBuilder::from_rect(r), &solid(color(&s.bar_color, 1.0)), FillRule::Winding, Transform::identity(), None);
    }
}
/// Draws a title. `k` is the size of a sequence pixel, `f` the frame of the clip.
pub fn title(px: &mut PixmapMut, t: &TextProps, sw: f64, sh: f64, k: f64, f: f64, dur: i64) {
    let l = title_layout(t, sw, k as f32);
    let (sw, sh, k, f, dur) = (sw as f32, sh as f32, k as f32, f as f32, dur as f32);
    let s = &t.style;
    let (at, top) = title_place(t, &l, sw, sh, k);
    let typed = t.anim_in == TextAnim::Typewriter || t.anim_out == TextAnim::Typewriter;
    let unit = if typed { Unit::Char } else { t.anim_unit };
    let mut us: Vec<Piece> = vec![];
    for q in &l.lines {
        let x0 = at(q.w);
        let y = q.base(top);
        let mid = x0 + q.w / 2.0;
        if matches!(unit, Unit::All | Unit::Line) {
            if !q.words.is_empty() {
                let parts = q.words.iter().flat_map(|w| w.runs.iter().map(|r| (&r.s, w.x + r.x, r.look))).collect();
                us.push(Piece { parts, own: None, x: x0, y, w: q.w, sz: q.sz, mid });
            }
            continue;
        }
        for w in &q.words {
            if unit == Unit::Word || joined(&w.text) {
                let sz = w.runs.iter().map(|r| l.looks[r.look].size).fold(0f32, f32::max);
                let parts = w.runs.iter().map(|r| (&r.s, r.x, r.look)).collect();
                us.push(Piece { parts, own: None, x: x0 + w.x, y, w: w.w, sz, mid });
                continue;
            }
            for r in &w.runs {
                let look = &l.looks[r.look];
                let make = |t: &str| shape(t, &look.face, &look.st, look.size, look.gap);
                let mut a = 0.0;
                for (i, g) in r.text.grapheme_indices(true) {
                    let end = i + g.len();
                    let b = make(&r.text[..end]).w;
                    let mut own = make(g);
                    if r.s.under > 0.0 {
                        own.under = if end == r.text.len() { r.s.under - a } else { b - a };
                    }
                    us.push(Piece { parts: vec![], own: Some((own, r.look)), x: x0 + w.x + r.x + a, y, w: b - a, sz: look.size, mid });
                    a = b;
                }
            }
        }
    }
    let n = if unit == Unit::All { 1 } else { us.len() };
    let step = |a: TextAnim| (t.stagger as f32).max(if a == TextAnim::Typewriter { 1.0 } else { 0.0 });
    let d = (t.anim_dur as f32).max(1.0);
    let round = (t.loop_dur as f32).max(2.0);
    let mut start = 0f32;
    let states: Vec<State> = (0..us.len())
        .map(|j| {
            let i = if unit == Unit::All { 0 } else { j };
            // Lines that belong together move by the same amount.
            let sz = if unit == Unit::All { l.looks[0].size } else { us[j].sz };
            let (p0, p1) = ((f + 1.0 - i as f32 * step(t.anim_in)) / d, (dur - f - (n - 1 - i) as f32 * step(t.anim_out)) / d);
            let a = moving(t.anim_in, p0.clamp(0.0, 1.0), sz, 1.0);
            let b = moving(t.anim_out, p1.clamp(0.0, 1.0), sz, -1.0);
            let still = |a: TextAnim, p: f32| if a == TextAnim::None { 1.0 } else { p.clamp(0.0, 1.0) };
            start = start.max(still(t.anim_in, p0).min(still(t.anim_out, p1)));
            let c = around(t.anim_loop, f / round, sz, i);
            State {
                a: a.a * b.a * c.a,
                dx: a.dx + b.dx + c.dx,
                dy: a.dy + b.dy + c.dy,
                s: a.s * b.s * c.s,
                r: a.r + b.r + c.r,
                b: a.b + b.b,
                w: a.w * b.w,
                h: a.h * b.h,
                cut: a.cut.min(b.cut),
                far: a.far + b.far,
            }
        })
        .collect();
    let rises = t.anim_in == TextAnim::Rise || t.anim_out == TextAnim::Rise;
    if s.boxed {
        let most = states.iter().fold(0f32, |m, x| m.max(x.a));
        let pad = s.box_pad as f32 * k;
        let mut b = PathBuilder::new();
        if s.box_full {
            round_rect(&mut b, 0.0, top - pad, sw * k, l.h + pad * 2.0, 0.0);
        } else if s.box_lines {
            for q in l.lines.iter().filter(|q| q.w > 0.0) {
                // A little taller than the line, so that no gap can be seen between them.
                round_rect(&mut b, at(q.w) - pad, top + q.y - pad * 0.25, q.w + 2.0 * pad, q.h + pad * 0.5, s.box_radius as f32 * k);
            }
        } else {
            round_rect(&mut b, at(l.w) - pad, top - pad * 0.6, l.w + pad * 2.0, l.h + pad * 1.2, s.box_radius as f32 * k);
        }
        if let Some(p) = b.finish() {
            let c = color(&s.box_color, s.box_opacity as f32 / 100.0 * most);
            px.fill_path(&p, &solid(c), FillRule::Winding, Transform::identity(), None);
        }
    }
    let x = at(l.w);
    accent(px, s, [x, top, x + l.w, top + l.h], k, start);
    let plain = |c: &str| Shader::SolidColor(color(c, 1.0));
    let fills: Vec<Shader> = l
        .looks
        .iter()
        .map(|q| {
            if !q.st.gradient {
                return plain(&q.st.color);
            }
            let stops = vec![GradientStop::new(0.0, color(&s.color, 1.0)), GradientStop::new(1.0, color(&s.color2, 1.0))];
            let (a, b) = (Point::from_xy(0.0, top), Point::from_xy(0.0, top + l.h.max(1.0)));
            LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity()).unwrap_or(plain(&s.color))
        })
        .collect();
    let dark = plain(&s.shadow_color);
    let mut each = |inks: &[Vec<Ink>], shadow: Option<&Shadow>| {
        for (u, q) in us.iter().zip(&states).filter(|(_, q)| q.a > 0.001) {
            let (cx, cy) = (u.x + u.w / 2.0, u.y - u.sz * 0.35);
            let (dx, wide) = match unit {
                // Words and letters move apart, whole lines get wider.
                Unit::Word | Unit::Char => (q.dx + (cx - u.mid) * q.far, 1.0),
                _ => (q.dx, 1.0 + q.far * 0.5),
            };
            let t = Transform::from_translate(cx + dx, cy + q.dy)
                .pre_concat(Transform::from_rotate(q.r.to_degrees()))
                .pre_scale(q.s * q.w * wide, q.s * q.h)
                .pre_translate(-cx, -cy);
            let asc = u.sz * 0.76;
            let rows = rises.then(|| (u.y - asc - u.sz * 0.22, u.y - asc + u.sz * 1.06));
            let edge = u.sz * 0.2;
            let cols = (q.cut < 1.0).then(|| (u.x - edge, u.x - edge + (u.w + edge * 2.0) * q.cut));
            for (g, x, look) in u.parts.iter().copied().chain(u.own.iter().map(|g| (&g.0, 0.0, g.1))) {
                let (inks, sz) = (&inks[look], l.looks[look].size);
                if inks.is_empty() {
                    continue;
                }
                if q.b <= 0.3 && shadow.is_none() && rows.is_none() && cols.is_none() && (q.a > 0.999 || !g.two_steps()) {
                    inks.iter().for_each(|i| glyphs(px, g, sz, u.x + x, u.y, t, i, q.a));
                } else {
                    special(px, g, sz, u.x + x, u.y, t, inks, q.a, q.b, shadow, rows, cols);
                }
            }
        }
    };
    let edge = |i: usize, c: Option<&str>| {
        let st = &l.looks[i].st;
        (st.stroke > 0.0).then(|| Ink::Stroke(color(c.unwrap_or(&st.stroke_color), 1.0), st.stroke as f32 * 2.0 * k))
    };
    let all = 0..l.looks.len();
    if s.shadow > 0.0 || s.shadow_x != 0.0 {
        let d = Shadow { color: &s.shadow_color, sigma: s.shadow as f32 * k / 2.0, x: s.shadow_x as f32 * k, y: s.shadow_y as f32 * k };
        each(
            &all.clone().map(|i| edge(i, Some(&s.shadow_color)).into_iter().chain([Ink::Fill(&dark)]).collect()).collect::<Vec<_>>(),
            Some(&d),
        );
    }
    if l.looks.iter().any(|q| q.st.stroke > 0.0) {
        each(&all.clone().map(|i| edge(i, None).into_iter().collect()).collect::<Vec<_>>(), None);
    }
    each(&all.map(|i| vec![Ink::Fill(&fills[i])]).collect::<Vec<_>>(), None);
}
/// A movement takes this long, in seconds: the entrance, the way out, and going over to the next word.
const ENTER: f64 = 0.34;
const LEAVE: f64 = 0.12;
const TURN: f64 = 0.16;
/// Words light up a little early, so that the light is there when the word is heard.
const EARLY: f64 = 0.06;
/// Whether a caption looks different in the next frame.
pub fn caption_moves(c: &CaptionStyle, words: &[crate::model::Word], sec: f64, dur: f64) -> bool {
    if !c.smooth {
        return c.anim != CaptionAnim::None && (sec <= 0.2 || dur - sec <= 0.13);
    }
    let turns = || words.iter().any(|w| (-0.02..ENTER + 0.05).contains(&(sec - w.t0 + EARLY)));
    let late = if c.anim == CaptionAnim::Bounce { words.len() as f64 * 0.04 } else { 0.0 };
    c.anim != CaptionAnim::None && (sec < ENTER + late + 0.05 || dur - sec < LEAVE + 0.05)
        || (c.word_by_word || c.highlight != Highlight::None) && turns()
}
fn soft(p: f64) -> f32 {
    let p = p.clamp(0.0, 1.0) as f32;
    p * p * (3.0 - 2.0 * p)
}
fn slow_down(p: f64) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0) as f32).powi(4)
}
/// A caption whose words go over into each other.
#[allow(clippy::too_many_arguments)]
fn lively(
    px: &mut PixmapMut,
    c: &CaptionStyle,
    l: &Layout,
    ws: Option<&[&crate::model::Word]>,
    at: &dyn Fn(f32) -> f32,
    top: f32,
    cx: f32,
    k: f32,
    sec: f64,
    dur: f64,
) {
    let s = &c.text;
    let sz = s.size as f32 * k;
    let count = l.lines.iter().map(|q| q.words.len()).sum::<usize>().max(1);
    // When the words come in one after another
    let step = 0.04f64.min(dur * 0.3 / count as f64);
    let start = |i: usize| ws.and_then(|w| w.get(i)).map_or(f64::MAX, |w| w.t0 - EARLY);
    // Short captions move faster.
    let enter = ENTER.min(dur * 0.5).max(0.01);
    let leave = if c.anim == CaptionAnim::None { 0.0 } else { LEAVE.min(dur * 0.25) };
    let gone = if leave > 0.0 { 1.0 - soft((dur - sec) / leave) } else { 0.0 };
    let (mut zoom, mut alpha, mut dy) = (1.0 - 0.04 * gone, 1.0 - gone, 0.0);
    let p = sec / enter;
    match c.anim {
        CaptionAnim::Pop => {
            zoom *= 0.8 + 0.2 * back(p.clamp(0.0, 1.0) as f32);
            alpha *= soft(p * 2.5);
        }
        CaptionAnim::Slide => {
            dy = (1.0 - slow_down(p)) * sz * 0.7;
            alpha *= soft(p * 1.8);
        }
        CaptionAnim::Fade => alpha *= soft(p),
        // Every word moves on its own, see below. The box behind them fades in.
        CaptionAnim::Bounce | CaptionAnim::None => {}
    }
    if alpha <= 0.0 {
        return;
    }
    let cy = top + l.h / 2.0;
    let whole = Transform::from_translate(cx, cy + dy).pre_scale(zoom, zoom).pre_translate(-cx, -cy);
    if s.boxed {
        let p = s.box_pad as f32 * k;
        let mut b = PathBuilder::new();
        for q in l.lines.iter().filter(|q| q.w > 0.0) {
            round_rect(&mut b, at(q.w) - p, top + q.y - p * 0.25, q.w + 2.0 * p, q.h + p * 0.5, s.box_radius as f32 * k);
        }
        let a = if c.anim == CaptionAnim::Bounce { alpha * soft(sec / enter * 2.0) } else { alpha };
        if let Some(b) = b.finish() {
            px.fill_path(&b, &solid(color(&s.box_color, s.box_opacity as f32 / 100.0 * a)), FillRule::Winding, whole, None);
        }
    }
    /// One word: where it is, how visible, and how much it is lit.
    struct Spoken<'a> {
        w: &'a Word,
        x: f32,
        y: f32,
        t: Transform,
        alpha: f32,
        lit: f32,
    }
    let mut all: Vec<Spoken> = vec![];
    for q in &l.lines {
        for w in &q.words {
            let (x, y) = (at(q.w) + w.x, q.base(top));
            let (mid, base) = (x + w.w / 2.0, y - sz * 0.35);
            let (mut a, mut up, mut z) = (alpha, 0.0, 1.0);
            if c.word_by_word && ws.is_some() {
                let p = (sec - start(w.i)) / (enter * 0.7);
                if p <= 0.0 {
                    continue;
                }
                a *= soft(p * 2.0);
                up = (1.0 - slow_down(p)) * sz * 0.3;
                z = 0.88 + 0.12 * back(p.min(1.0) as f32);
            } else if c.anim == CaptionAnim::Bounce {
                let p = (sec - w.i as f64 * step) / enter;
                if p <= 0.0 {
                    continue;
                }
                a *= soft(p * 2.5);
                up = (1.0 - back(p.min(1.0) as f32)) * sz * 0.8;
            }
            let (on, off) = (start(w.i), start(w.i + 1));
            let (mut lit, mut grow) = (0.0, 0.0);
            if ws.is_some() && c.highlight != Highlight::None {
                let still = 1.0 - soft((sec - off) / (TURN * 1.3));
                lit = soft((sec - on) / TURN) * still;
                grow = if sec > on { back(((sec - on) / (TURN * 1.6)).min(1.0) as f32) * still } else { 0.0 };
            }
            if c.highlight == Highlight::Scale {
                z *= 1.0 + 0.14 * grow;
            }
            let t = whole.pre_translate(mid, base + up).pre_scale(z, z).pre_translate(-mid, -base);
            all.push(Spoken { w, x, y, t, alpha: a, lit });
        }
    }
    if c.highlight == Highlight::Box
        && let Some(i) = all.iter().rposition(|w| sec >= start(w.w.i))
    {
        let edge = |w: &Spoken| [w.x - sz * 0.16, w.y - sz * 0.88, w.w.w + sz * 0.32];
        let (now, p) = (&all[i], (sec - start(all[i].w.i)) / TURN);
        // It glides to the next word in a line. In a new line it opens up.
        let old = i.checked_sub(1).map(|j| &all[j]).filter(|o| (o.y - now.y).abs() < 1.0);
        let to = edge(now);
        let (r, a, z) = match old.map(edge) {
            Some(o) => (std::array::from_fn(|n| o[n] + (to[n] - o[n]) * slow_down(p)), 1.0, 1.0),
            None => (to, soft(p * 1.5), 0.7 + 0.3 * slow_down(p)),
        };
        let mut b = PathBuilder::new();
        round_rect(&mut b, r[0], r[1], r[2], sz * 1.14, sz * 0.18);
        let (mx, my) = (r[0] + r[2] / 2.0, r[1] + sz * 0.57);
        let t = now.t.pre_translate(mx, my).pre_scale(z, z).pre_translate(-mx, -my);
        if let Some(b) = b.finish() {
            px.fill_path(&b, &solid(color(&c.highlight_color, now.alpha * a)), FillRule::Winding, t, None);
        }
    }
    if s.shadow > 0.0 {
        let dark = Shader::SolidColor(color(&s.shadow_color, 1.0));
        let d = Shadow { color: &s.shadow_color, sigma: s.shadow as f32 * k / 2.0, x: s.shadow_x as f32 * k, y: s.shadow_y as f32 * k };
        for w in &all {
            special(px, &w.w.runs[0].s, sz, w.x, w.y, w.t, &[Ink::Fill(&dark)], w.alpha, 0.0, Some(&d), None, None);
        }
    }
    let edge = Ink::Stroke(color(&s.stroke_color, 1.0), s.stroke as f32 * 2.0 * k);
    // Outlines first, so that none covers the letters next to it. A word that is half there is drawn in one piece,
    // because its outline would show through.
    for w in all.iter().filter(|w| s.stroke > 0.0 && w.alpha > 0.999) {
        glyphs(px, &w.w.runs[0].s, sz, w.x, w.y, w.t, &edge, 1.0);
    }
    let (plain, bright) = (rgb(&s.color), rgb(&c.highlight_color));
    let marks = matches!(c.highlight, Highlight::Color | Highlight::Scale);
    for w in &all {
        let m = if marks { w.lit } else { 0.0 };
        let [r, g, b]: [u8; 3] = std::array::from_fn(|n| (plain[n] as f32 + (bright[n] as f32 - plain[n] as f32) * m).round() as u8);
        let fill = Shader::SolidColor(Color::from_rgba8(r, g, b, 255));
        if w.alpha > 0.999 {
            glyphs(px, &w.w.runs[0].s, sz, w.x, w.y, w.t, &Ink::Fill(&fill), 1.0);
        } else {
            in_one_piece(px, &w.w.runs[0].s, sz, w.x, w.y, w.t, (s.stroke > 0.0).then_some(&edge), &Ink::Fill(&fill), w.alpha);
        }
    }
}
/// A word with its outline, partly transparent.
#[allow(clippy::too_many_arguments)]
fn in_one_piece(px: &mut PixmapMut, s: &Shaped, size: f32, x: f32, y: f32, t: Transform, edge: Option<&Ink>, fill: &Ink, alpha: f32) {
    let wide = if let Some(Ink::Stroke(_, w)) = edge { *w } else { 0.0 };
    let Some(r) = area(px, s, size, x, y, t, wide + 2.0) else { return };
    let Some(mut l) = Pixmap::new(r.width(), r.height()) else { return };
    let t = t.post_translate(-r.x() as f32, -r.y() as f32);
    for ink in edge.into_iter().chain([fill]) {
        glyphs(&mut l.as_mut(), s, size, x, y, t, ink, 1.0);
    }
    let paint = PixmapPaint { opacity: alpha, ..Default::default() };
    px.draw_pixmap(r.x(), r.y(), l.as_ref(), &paint, Transform::identity(), None);
}
/// Draws one caption. `sec` counts from its start.
#[allow(clippy::too_many_arguments)]
pub fn caption(
    px: &mut PixmapMut,
    c: &CaptionStyle,
    text: &str,
    words: Option<&[crate::model::Word]>,
    sw: f64,
    sh: f64,
    k: f64,
    sec: f64,
    dur: f64,
) {
    let s = &c.text;
    let ws: Option<Vec<_>> = words.filter(|w| !w.is_empty()).map(|w| w.iter().filter(|w| !w.w.is_empty()).collect());
    let line = ws.as_ref().map(|w| w.iter().map(|w| w.w.as_str()).collect::<Vec<_>>().join(" "));
    let text = line.as_deref().unwrap_or(text);
    if text.trim().is_empty() {
        return;
    }
    let (sw, sh, k) = (sw as f32, sh as f32, k as f32);
    let bw = sw * k * s.max_width as f32 / 100.0;
    let l = layout(text, s, &[], bw, k);
    let sz = s.size as f32 * k;
    let top = sh * k * c.pos_y as f32 / 100.0 - l.h / 2.0;
    let cx = sw * k / 2.0;
    let at = |w: f32| match s.align {
        Align::Left => cx - bw / 2.0,
        Align::Right => cx + bw / 2.0 - w,
        Align::Center => cx - w / 2.0,
    };
    if c.smooth {
        return lively(px, c, &l, ws.as_deref(), &at, top, cx, k, sec, dur);
    }
    let now = ws.as_ref().and_then(|w| w.iter().rposition(|w| sec >= w.t0 - 0.02));
    let (mut zoom, mut alpha) = (1.0, 1.0);
    match c.anim {
        CaptionAnim::Pop => {
            zoom = 0.7 + 0.3 * back((sec / 0.18).clamp(0.0, 1.0) as f32);
            alpha = (sec / 0.06).clamp(0.0, 1.0) as f32;
        }
        CaptionAnim::None => {}
        _ => alpha = (sec / 0.12).min((dur - sec) / 0.12).clamp(0.0, 1.0) as f32,
    }
    if alpha <= 0.0 {
        return;
    }
    let cy = top + l.h / 2.0;
    let whole = Transform::from_translate(cx, cy).pre_scale(zoom, zoom).pre_translate(-cx, -cy);
    if s.boxed {
        let p = s.box_pad as f32 * k;
        let mut b = PathBuilder::new();
        for q in l.lines.iter().filter(|q| q.w > 0.0) {
            round_rect(&mut b, at(q.w) - p, top + q.y - p * 0.25, q.w + 2.0 * p, q.h + p * 0.5, s.box_radius as f32 * k);
        }
        if let Some(b) = b.finish() {
            px.fill_path(&b, &solid(color(&s.box_color, s.box_opacity as f32 / 100.0 * alpha)), FillRule::Winding, whole, None);
        }
    }
    let mut pass = |f: &mut dyn FnMut(&mut PixmapMut, &Word, f32, f32, bool, Transform)| {
        for q in &l.lines {
            for w in &q.words {
                let on = ws.is_some() && Some(w.i) == now;
                if c.word_by_word && ws.is_some() && now.is_none_or(|n| w.i > n) {
                    continue;
                }
                let x = at(q.w) + w.x;
                let y = q.base(top);
                let mut t = whole;
                if on && c.highlight == Highlight::Scale {
                    let (a, b) = (x + w.w / 2.0, y - sz * 0.35);
                    t = t.pre_translate(a, b).pre_scale(1.14, 1.14).pre_translate(-a, -b);
                }
                f(px, w, x, y, on, t);
            }
        }
    };
    if c.highlight == Highlight::Box {
        pass(&mut |px, w, x, y, on, t| {
            let mut b = PathBuilder::new();
            round_rect(&mut b, x - sz * 0.16, y - sz * 0.76 - sz * 0.12, w.w + sz * 0.32, sz * 1.14, sz * 0.16);
            if let Some(b) = b.finish().filter(|_| on) {
                px.fill_path(&b, &solid(color(&c.highlight_color, alpha)), FillRule::Winding, t, None);
            }
        });
    }
    if s.shadow > 0.0 {
        let dark = Shader::SolidColor(color(&s.shadow_color, 1.0));
        let d = Shadow { color: &s.shadow_color, sigma: s.shadow as f32 * k / 2.0, x: s.shadow_x as f32 * k, y: s.shadow_y as f32 * k };
        pass(&mut |px, w, x, y, _, t| special(px, &w.runs[0].s, sz, x, y, t, &[Ink::Fill(&dark)], alpha, 0.0, Some(&d), None, None));
    }
    if s.stroke > 0.0 {
        let ink = Ink::Stroke(color(&s.stroke_color, 1.0), s.stroke as f32 * 2.0 * k);
        pass(&mut |px, w, x, y, _, t| glyphs(px, &w.runs[0].s, sz, x, y, t, &ink, alpha));
    }
    let (off, lit) = (Shader::SolidColor(color(&s.color, 1.0)), Shader::SolidColor(color(&c.highlight_color, 1.0)));
    let marks = matches!(c.highlight, Highlight::Color | Highlight::Scale);
    pass(&mut |px, w, x, y, on, t| {
        let ink = Ink::Fill(if on && marks { &lit } else { &off });
        if alpha > 0.999 || !w.runs[0].s.two_steps() {
            glyphs(px, &w.runs[0].s, sz, x, y, t, &ink, alpha);
        } else {
            special(px, &w.runs[0].s, sz, x, y, t, &[ink], alpha, 0.0, None, None, None);
        }
    });
}
pub fn shape_clip(px: &mut PixmapMut, p: &ShapeProps, sw: f64, sh: f64, k: f64) {
    let k = k as f32;
    let (w, h) = (p.w as f32 * k, p.h as f32 * k);
    let (x, y) = (sw as f32 * k / 2.0 - w / 2.0, sh as f32 * k / 2.0 - h / 2.0);
    let id = Transform::identity();
    let mut b = PathBuilder::new();
    let ink = solid(color(&p.stroke, 1.0));
    match p.shape {
        ShapeKind::Rect => round_rect(&mut b, x, y, w, h, p.radius as f32 * k),
        ShapeKind::Ellipse => {
            if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
                b.push_oval(r);
            }
        }
        ShapeKind::Triangle => {
            b.move_to(x + w / 2.0, y);
            b.line_to(x + w, y + h);
            b.line_to(x, y + h);
            b.close();
        }
        ShapeKind::Star => {
            for i in 0..10 {
                let a = -PI / 2.0 + i as f64 * PI / 5.0;
                let r = if i % 2 == 1 { 0.4 } else { 1.0 };
                let q = (x + w / 2.0 + a.cos() as f32 * w / 2.0 * r, y + h / 2.0 + a.sin() as f32 * h / 2.0 * r);
                if i == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
            }
            b.close();
        }
        ShapeKind::Line | ShapeKind::Arrow => {
            let lw = (p.stroke_w as f32 * k).max(1.0);
            let y0 = y + h / 2.0;
            let hd = if p.shape == ShapeKind::Arrow { (lw * 3.0).max(h / 2.0) } else { 0.0 };
            b.move_to(x, y0);
            b.line_to((x + w - hd * 0.8).max(x + 0.01), y0);
            if let Some(q) = b.finish() {
                px.stroke_path(&q, &ink, &Stroke { width: lw, line_cap: LineCap::Round, ..Default::default() }, id, None);
            }
            if hd > 0.0 {
                let mut b = PathBuilder::new();
                b.move_to(x + w, y0);
                b.line_to(x + w - hd, y0 - hd * 0.6);
                b.line_to(x + w - hd, y0 + hd * 0.6);
                b.close();
                if let Some(q) = b.finish() {
                    px.fill_path(&q, &ink, FillRule::Winding, id, None);
                }
            }
            return;
        }
    }
    let Some(q) = b.finish() else { return };
    if p.fill_on {
        px.fill_path(&q, &solid(color(&p.fill, 1.0)), FillRule::Winding, id, None);
    }
    if p.stroke_w > 0.0 {
        px.stroke_path(&q, &ink, &Stroke { width: p.stroke_w as f32 * k, line_join: LineJoin::Round, ..Default::default() }, id, None);
    }
}

// ---- masks -------------------------------------------------------------------------
/// The outline of a free shape at a frame, between its animated versions.
pub fn outline_at(m: &Mask, f: f64) -> Vec<MaskPoint> {
    outline(&m.points, m.shapes.as_ref(), f)
}
pub fn outline(points: &[MaskPoint], shapes: Option<&Vec<ShapeKey>>, f: f64) -> Vec<MaskPoint> {
    let k = match shapes {
        Some(k) if !k.is_empty() => k,
        _ => return points.to_vec(),
    };
    let z = k.last().unwrap();
    if f <= k[0].t {
        return k[0].p.clone();
    }
    if f >= z.t {
        return z.p.clone();
    }
    let i = k.partition_point(|x| x.t <= f) - 1;
    let (a, b) = (&k[i], &k[i + 1]);
    if a.p.len() != b.p.len() {
        return a.p.clone();
    }
    let u = (f - a.t) / (b.t - a.t);
    let l = |x: f64, y: f64| x + (y - x) * u;
    a.p.iter()
        .zip(&b.p)
        .map(|(p, q)| MaskPoint {
            x: l(p.x, q.x),
            y: l(p.y, q.y),
            ix: l(p.ix, q.ix),
            iy: l(p.iy, q.iy),
            ox: l(p.ox, q.ox),
            oy: l(p.oy, q.oy),
        })
        .collect()
}
/// Masks that are drawn. The others are worked out from the picture.
pub fn drawable(m: &Mask) -> bool {
    !matches!(m.kind, MaskKind::Magic | MaskKind::Color | MaskKind::Luma)
}
pub fn masks_move(l: &[&Mask]) -> bool {
    l.iter().any(|m| {
        [&m.x, &m.y, &m.w, &m.h, &m.rotation, &m.feather, &m.opacity].iter().any(|p| p.animated())
            || [&m.expand, &m.radius].iter().any(|p| p.as_ref().is_some_and(|p| p.animated()))
            || m.shapes.as_ref().is_some_and(|s| s.len() > 1)
    })
}
fn or(p: &Option<Param>, f: f64) -> f64 {
    p.as_ref().map_or(0.0, |p| p.at(f))
}
/// Where the points of a mask are in a picture of this size, from its center in units of its width and height.
pub fn mask_transform(m: &Mask, f: f64, w: f64, h: f64) -> Transform {
    let (s, c) = (m.rotation.at(f).to_radians()).sin_cos();
    let (mw, mh) = (m.w.at(f) / 100.0 * w, m.h.at(f) / 100.0 * h);
    let v = [mw * c, mw * s, -mh * s, mh * c, m.x.at(f) / 100.0 * w, m.y.at(f) / 100.0 * h].map(|v| v as f32);
    Transform::from_row(v[0], v[1], v[2], v[3], v[4], v[5])
}
pub fn mask_path(m: &Mask, f: f64, w: f64, h: f64) -> Option<Path> {
    let t = mask_transform(m, f, w, h);
    let mut b = PathBuilder::new();
    match m.kind {
        MaskKind::Rect => {
            let r = or(&m.radius, f);
            if r > 0.0 {
                let (mw, mh) = ((m.w.at(f) / 100.0 * w).abs() as f32, (m.h.at(f) / 100.0 * h).abs() as f32);
                round_rect(&mut b, -mw / 2.0, -mh / 2.0, mw, mh, mw.min(mh) / 2.0 * (r.min(100.0) / 100.0) as f32);
                let turn = Transform::from_translate(t.tx, t.ty).pre_concat(Transform::from_rotate(m.rotation.at(f) as f32));
                return b.finish()?.transform(turn);
            }
            b.push_rect(Rect::from_xywh(-0.5, -0.5, 1.0, 1.0)?);
        }
        MaskKind::Ellipse => b.push_oval(Rect::from_xywh(-0.5, -0.5, 1.0, 1.0)?),
        _ => {
            let p = outline_at(m, f);
            if p.len() < 2 {
                return None;
            }
            let v = |x: f64| x as f32;
            b.move_to(v(p[0].x), v(p[0].y));
            for (i, a) in p.iter().enumerate() {
                let z = &p[(i + 1) % p.len()];
                b.cubic_to(v(a.x + a.ox), v(a.y + a.oy), v(z.x + z.ix), v(z.y + z.iy), v(z.x), v(z.y));
            }
            b.close();
        }
    }
    b.finish()?.transform(t)
}
fn one_mask(m: &Mask, f: f64, w: u32, h: u32) -> Option<Vec<u8>> {
    let (wf, hf) = (w as f64, h as f64);
    let soft = m.feather.at(f) / 1080.0 * hf * 0.5;
    let grow = or(&m.expand, f) / 1080.0 * hf;
    let id = Transform::identity();
    if m.kind == MaskKind::Linear {
        let (s, c) = m.rotation.at(f).to_radians().sin_cos();
        let (cx, cy) = (m.x.at(f) / 100.0 * wf, m.y.at(f) / 100.0 * hf);
        let l = ((m.h.at(f).abs() / 100.0 * hf) / 2.0).max(0.5);
        let at = |i: usize| {
            let (x, y) = ((i % w as usize) as f64 + 0.5 - cx, (i / w as usize) as f64 + 0.5 - cy);
            let u = ((y * c - x * s) / l / 2.0 + 0.5).clamp(0.0, 1.0);
            let a = 1.0 - u * u * (3.0 - 2.0 * u);
            ((if m.invert { 1.0 - a } else { a }) * 255.0 + 0.5) as u8
        };
        return Some((0..(w * h) as usize).map(at).collect());
    }
    let mut a = tiny_skia::Mask::new(w, h)?;
    if m.kind == MaskKind::Brush {
        let t = Transform::from_translate((m.x.at(f) / 100.0 * wf) as f32, (m.y.at(f) / 100.0 * hf) as f32)
            .pre_concat(Transform::from_rotate(m.rotation.at(f) as f32))
            .pre_scale((m.w.at(f) / 100.0) as f32, (m.h.at(f) / 100.0) as f32)
            .pre_translate(-(w as f32) / 2.0, -(h as f32) / 2.0);
        for s in m.strokes.iter().flatten() {
            let d = (s.s / 100.0 * hf + grow * 2.0).max(0.5);
            let fuzzy = (1.0 - s.hard) * d * 0.25;
            let p: Vec<(f32, f32)> = s.p.chunks_exact(2).map(|p| ((p[0] / 100.0 * wf) as f32, (p[1] / 100.0 * hf) as f32)).collect();
            let Some((first, last)) = p.first().zip(p.last()) else { continue };
            let mut b = PathBuilder::new();
            b.move_to(first.0, first.1);
            if p.len() == 1 {
                b.line_to(first.0 + 0.01, first.1);
            } else {
                for q in p[1..].windows(2) {
                    b.quad_to(q[0].0, q[0].1, (q[0].0 + q[1].0) / 2.0, (q[0].1 + q[1].1) / 2.0);
                }
                b.line_to(last.0, last.1);
            }
            let st = Stroke {
                width: (d - fuzzy * 2.0).max(0.5) as f32,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            let Some(o) = b.finish().and_then(|b| b.stroke(&st, 1.0)) else { continue };
            let mut one = tiny_skia::Mask::new(w, h)?;
            one.fill_path(&o, FillRule::Winding, true, t);
            if fuzzy > 0.3 {
                blur_bytes(one.data_mut(), w as usize, h as usize, 1, fuzzy as f32);
            }
            for (a, o) in a.data_mut().iter_mut().zip(one.data()) {
                let (x, y) = (*a as u32, *o as u32);
                *a = if s.erase { (x * (255 - y) / 255) as u8 } else { (x + y - x * y / 255) as u8 };
            }
        }
    } else if let Some(p) = mask_path(m, f, wf, hf) {
        let rule = if grow != 0.0 || m.radius.is_some() && m.kind == MaskKind::Rect { FillRule::Winding } else { FillRule::EvenOdd };
        a.fill_path(&p, rule, true, id);
        if grow != 0.0 {
            let st = Stroke { width: grow.abs() as f32 * 2.0, line_join: LineJoin::Round, ..Default::default() };
            if let Some(o) = p.stroke(&st, 1.0) {
                let mut one = tiny_skia::Mask::new(w, h)?;
                one.fill_path(&o, FillRule::Winding, true, id);
                for (a, o) in a.data_mut().iter_mut().zip(one.data()) {
                    *a = if grow > 0.0 { (*a).max(*o) } else { (*a as u32 * (255 - *o as u32) / 255) as u8 };
                }
            }
        }
    }
    let mut a = a.take();
    if m.invert {
        a.iter_mut().for_each(|v| *v = 255 - *v);
    }
    if soft > 0.2 {
        soften(&mut a, w as usize, h as usize, soft as f32, m.invert);
    }
    Some(a)
}
/// Outside the picture an inverted mask goes on, so its edge must not fade there.
fn soften(a: &mut [u8], w: usize, h: usize, sigma: f32, on_outside: bool) {
    if on_outside {
        a.iter_mut().for_each(|v| *v = 255 - *v);
    }
    blur_bytes(a, w, h, 1, sigma);
    if on_outside {
        a.iter_mut().for_each(|v| *v = 255 - *v);
    }
}
/// Several masks as one picture in shades of gray.
pub fn masks(l: &[&Mask], f: f64, w: u32, h: u32) -> Vec<u8> {
    let on: Vec<&&Mask> = l.iter().filter(|m| m.enabled).collect();
    let full = on.first().is_some_and(|m| m.mode != MaskMode::Add);
    let mut out = vec![if full { 255u8 } else { 0 }; (w * h) as usize];
    for m in on.into_iter().filter(|m| drawable(m)) {
        let Some(a) = one_mask(m, f, w, h) else { continue };
        let op = (m.opacity.at(f) / 100.0).clamp(0.0, 1.0) as f32;
        for (o, a) in out.iter_mut().zip(&a) {
            let (x, a) = (*o as f32, *a as f32 / 255.0);
            let v = match m.mode {
                MaskMode::Add => x + (255.0 - x) * a * op,
                MaskMode::Subtract => x * (1.0 - a * op),
                MaskMode::Intersect => x * (1.0 - op + a * op),
            };
            *o = (v + 0.5) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn style(font: &str, size: f64) -> TextStyle {
        TextStyle { font: font.into(), size, ..Default::default() }
    }
    fn ink(p: &Pixmap) -> usize {
        p.pixels().iter().filter(|p| p.alpha() > 100).count()
    }
    #[test]
    fn all_our_fonts_and_languages_draw() {
        for f in &crate::looks::LOOKS.looks.fonts {
            let s = style(f, 80.0);
            assert!(FONTS.families().contains(f), "{f} is missing");
            let l = layout("Hamburg", &s, &[], 2000.0, 1.0);
            assert!(l.w > 100.0 && l.w < 600.0, "{f} {}", l.w);
        }
        // Whatever the font lacks comes from another one, if this computer has it.
        for t in ["Привет мир", "Ελληνικά", "Zażółć gęślą", "Tiếng Việt"] {
            let l = layout(t, &style("IBM Plex Sans", 50.0), &[], 2000.0, 1.0);
            assert!(l.lines[0].words.iter().all(|w| w.runs[0].s.glyphs.iter().all(|g| g.id != 0)), "{t}");
        }
        // Words of a language that is written from right to left.
        let l = layout("שלום עולם", &style("IBM Plex Sans", 50.0), &[], 2000.0, 1.0);
        assert!(l.lines[0].words[0].x > l.lines[0].words[1].x);
    }
    #[test]
    fn every_title_of_the_library_draws_at_every_moment() {
        for n in &crate::looks::LOOKS.looks.titles {
            for f in [0.0, 3.0, 40.0, 88.0] {
                let mut p = Pixmap::new(640, 360).unwrap();
                title(&mut p.as_mut(), &n.text, 1920.0, 1080.0, 1.0 / 3.0, f, 90);
                if f == 40.0 {
                    assert!(ink(&p) > 100, "{}", n.name);
                }
            }
        }
    }
    /// Every template can be drawn and fits into the picture, wide and tall.
    #[test]
    fn templates_fit() {
        let l = &crate::looks::LOOKS.looks.titles;
        let (cols, w, h) = (6, 320, 180);
        let mut all = Pixmap::new(w * cols, h * (l.len() as u32).div_ceil(cols)).unwrap();
        all.fill(color("#4a6572", 1.0));
        for (i, t) in l.iter().enumerate() {
            for (sw, sh) in [(1920.0, 1080.0), (1080.0, 1920.0)] {
                let [x, y, bw, bh] = title_box(&t.text, sw, sh);
                assert!(y > 0.0 && y + bh < sh && x > -1.0 && x + bw < sw + 1.0, "{} at {sw}x{sh}: {x} {y} {bw} {bh}", t.name);
            }
            let mut p = Pixmap::new(w, h).unwrap();
            title(&mut p.as_mut(), &t.text, 1920.0, 1080.0, w as f64 / 1920.0, 60.0, 120);
            assert!(p.data().iter().any(|v| *v > 0), "{} is empty", t.name);
            let (x, y) = (i as u32 % cols * w, i as u32 / cols * h);
            all.draw_pixmap(x as i32, y as i32, p.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        if let Ok(f) = std::env::var("TITLES_PICTURE") {
            all.save_png(f).unwrap();
        }
        // Pictures for the guide: single titles without a background.
        if let Ok(d) = std::env::var("TITLES_FOLDER") {
            for t in l {
                let mut p = Pixmap::new(400, 225).unwrap();
                title(&mut p.as_mut(), &t.text, 1920.0, 1080.0, 400.0 / 1920.0, 60.0, 120);
                p.save_png(format!("{d}/{}.png", t.name.to_lowercase().replace(' ', "-"))).unwrap();
            }
        }
    }
    /// The first moments of every caption style. CAPTIONS_PICTURE names a file for the pictures.
    #[test]
    fn captions_move_softly() {
        let words: Vec<crate::model::Word> = serde_json::from_str(
            r#"[{"w":"These","t0":0.1,"t1":0.4},{"w":"words","t0":0.45,"t1":0.8},{"w":"are","t0":0.85,"t1":1.0},{"w":"spoken","t0":1.05,"t1":1.6}]"#,
        )
        .unwrap();
        let l = &crate::looks::LOOKS.looks.captions;
        let times: Vec<f64> = (0..14).map(|i| i as f64 * 0.066 + 0.02).chain([1.0, 1.1, 1.2, 1.75, 1.93, 1.97]).collect();
        let (w, h) = (320, 100);
        let mut all = Pixmap::new(w * 5, h * (times.len() as u32).div_ceil(5) * l.len() as u32).unwrap();
        all.fill(Color::from_rgba8(70, 80, 90, 255));
        for (n, v) in l.iter().enumerate() {
            let mut s: CaptionStyle = serde_json::from_value(v["style"].clone()).unwrap();
            s.pos_y = 50.0;
            let at = |sec: f64, w: u32, h: u32, k: f64| {
                let mut p = Pixmap::new(w, h).unwrap();
                caption(&mut p.as_mut(), &s, "", Some(&words), w as f64 / k, h as f64 / k, k, sec, 2.0);
                p
            };
            for (i, t) in times.iter().enumerate() {
                let (x, y) = (i as u32 % 5 * w, (n as u32 * 4 + i as u32 / 5) * h);
                let p = at(*t, w, h, 0.25);
                all.draw_pixmap(x as i32, y as i32, p.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
            // Between two pictures of a video with 60, nothing jumps, and what counts as still does not move.
            let mut last = at(0.0, w, h, 0.25);
            for f in 1..120 {
                let sec = f as f64 / 60.0;
                let p = at(sec, w, h, 0.25);
                let far: f64 = p.data().iter().zip(last.data()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / p.data().len() as f64;
                if s.smooth {
                    assert!(far < 9.0, "{} jumps at {sec}: {far}", v["name"]);
                }
                if !caption_moves(&s, &words, sec - 1.0 / 60.0, 2.0) && !caption_moves(&s, &words, sec, 2.0) && s.smooth {
                    assert!(far == 0.0, "{} moves at {sec}: {far}", v["name"]);
                }
                last = p;
            }
        }
        if let Ok(f) = std::env::var("CAPTIONS_PICTURE") {
            all.save_png(f).unwrap();
        }
    }
    /// Writes checksums of old titles and captions to the file that TEXT_SUMS names. Make one before and one after
    /// a change of the drawing: when both are alike, old projects look the same. Other computers have other fonts.
    #[test]
    fn old_texts_can_be_compared() {
        let old: serde_json::Value = serde_json::from_str(include_str!("../assets/looks.json")).unwrap();
        let sum = |p: &Pixmap| p.data().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
        let mut out = String::new();
        let mut texts: Vec<(String, TextProps)> = vec![];
        for t in old["looks"]["titles"].as_array().unwrap().iter().take(13) {
            texts.push((t["name"].as_str().unwrap().into(), serde_json::from_value(t["text"].clone()).unwrap()));
        }
        let anims = TextAnim::ALL.iter().take(10);
        for (i, a) in anims.enumerate() {
            let unit = Unit::ALL[i % Unit::ALL.len()];
            let mut t = TextProps { text: "Two lines\nof שלום text, long enough to be broken twice".into(), ..Default::default() };
            (t.anim_in, t.anim_out, t.anim_unit) = (*a, *a, unit);
            t.style = TextStyle {
                stroke: 4.0,
                shadow: 9.0 * (i % 2) as f64,
                tracking: 40.0 * (i % 3) as f64,
                boxed: i % 4 == 0,
                upper: i % 5 == 0,
                max_width: 50.0,
                ..t.style
            };
            texts.push((format!("{a:?}"), t));
        }
        for (name, t) in &texts {
            for f in [0.0, 5.0, 11.0, 45.0, 84.0] {
                let mut p = Pixmap::new(640, 360).unwrap();
                title(&mut p.as_mut(), t, 1920.0, 1080.0, 1.0 / 3.0, f, 90);
                out += &format!("{name} {f} {:x}\n", sum(&p));
            }
        }
        let words: Vec<crate::model::Word> =
            serde_json::from_str(r#"[{"w":"Say","t0":0,"t1":0.3},{"w":"it","t0":0.3,"t1":0.6},{"w":"loud","t0":0.6,"t1":1}]"#).unwrap();
        for c in old["looks"]["captions"].as_array().unwrap().iter().take(6) {
            let s: CaptionStyle = serde_json::from_value(c["style"].clone()).unwrap();
            for t in [0.03, 0.4, 0.8] {
                let mut p = Pixmap::new(640, 360).unwrap();
                caption(&mut p.as_mut(), &s, "Say it loud", Some(&words), 1920.0, 1080.0, 1.0 / 3.0, t, 1.0);
                out += &format!("{} {t} {:x}\n", c["name"], sum(&p));
            }
        }
        if let Ok(f) = std::env::var("TEXT_SUMS") {
            std::fs::write(f, &out).unwrap();
        }
    }
    #[test]
    fn letters_with_their_own_style() {
        let mut t = TextProps { text: "Small BIG small\nnext שלום line  end".into(), ..Default::default() };
        t.style = TextStyle { size: 60.0, ..t.style };
        let old = title_box(&t, 1920.0, 1080.0);
        let same = |t: &TextProps| carets(t, 1920.0, 1080.0);
        let before = same(&t);
        // Only the color: nothing moves.
        t.restyle(Some(6..9), &|s| s.color = "#ff0000".into());
        assert!(same(&t).iter().zip(&before).all(|(a, b)| (0..3).all(|i| (a[i] - b[i]).abs() < 0.6)));
        t.restyle(Some(6..9), &|s| (s.size, s.underline) = (180.0, true));
        let new = title_box(&t, 1920.0, 1080.0);
        assert!(new[2] > old[2] + 100.0 && (new[3] - old[3] - 120.0 * 1.15).abs() < 1.0, "{old:?} {new:?}");
        // The cursor goes on with every letter, from line to line, and stays in the box.
        let c = same(&t);
        assert_eq!(c.len(), t.text.chars().count() + 1);
        assert!((1..16).all(|i| c[i][0] > c[i - 1][0] || i == 15), "{c:?}");
        assert!(c[16][1] > c[15][1]);
        assert!((c[7][2] - 180.0 * 1.15).abs() < 0.1);
        assert!(c.iter().all(|c| c[0] > new[0] - 1.0 && c[0] < new[0] + new[2] + 1.0));
        // Hebrew runs to the left.
        assert!(c[22][0] > c[23][0]);
        // Capitals that are longer than the letter keep their places.
        let mut u = TextProps { text: "Maß ab".into(), ..Default::default() };
        u.style.upper = true;
        assert_eq!(same(&u).len(), 7);
        assert!(same(&u).windows(2).all(|w| w[1][0] > w[0][0]));
        if let Ok(f) = std::env::var("STYLE_PICTURE") {
            let mut p = Pixmap::new(1280, 720 * 3).unwrap();
            p.fill(color("#30506a", 1.0));
            let mut draw = |t: &TextProps, y: i32, f: f64| {
                let mut q = Pixmap::new(1280, 720).unwrap();
                title(&mut q.as_mut(), t, 1920.0, 1080.0, 2.0 / 3.0, f, 120);
                p.draw_pixmap(0, y, q.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            };
            t.text += " and more words";
            t.restyle(Some(0..5), &|s| (s.font, s.weight) = ("Caveat".into(), 400.0));
            t.restyle(None, &|s| (s.bar, s.align, s.shadow) = (Bar::Left, Align::Left, 12.0));
            draw(&t, 0, 60.0);
            t.restyle(None, &|s| (s.bar, s.align, s.boxed, s.box_lines) = (Bar::None, Align::Center, true, true));
            (t.anim_in, t.anim_unit, t.anim_dur) = (TextAnim::Spread, Unit::Char, 30.0);
            draw(&t, 720, 8.0);
            (t.anim_in, t.anim_unit, t.anim_loop) = (TextAnim::Wipe, Unit::Word, TextLoop::Wave);
            t.restyle(Some(16..60), &|s| (s.stroke, s.stroke_color, s.underline) = (6.0, "#203040".into(), true));
            draw(&t, 1440, 24.0);
            p.save_png(f).unwrap();
        }
    }
    /// Saves a picture to look at when TEXT_PICTURE names a file.
    #[test]
    fn many_languages() {
        let mut t = TextProps {
            text: "Hello Привет 你好世界\nمرحبا بالعالم Hi 123\nनमस्ते दुनिया こんにちは\nשלום עולם สวัสดีชาวโลก 한국어 🎬👍🏽".into(),
            ..Default::default()
        };
        t.style = TextStyle { font: "Poppins".into(), size: 100.0, stroke: 6.0, shadow: 20.0, ..style("Poppins", 100.0) };
        let mut p = Pixmap::new(1600, 900).unwrap();
        p.fill(color("#336699", 1.0));
        title(&mut p.as_mut(), &t, 1600.0, 900.0, 1.0, 40.0, 90);
        if let Ok(f) = std::env::var("TEXT_PICTURE") {
            crate::frames::png(&f, 1600, 900, p.data()).unwrap();
        }
    }
    #[test]
    fn masks_have_the_right_size() {
        let m = Mask { w: 50.0.into(), h: 50.0.into(), feather: 0.0.into(), ..Mask::default() };
        let share = |m: &Mask| masks(&[m], 0.0, 400, 200).iter().map(|v| *v as f64 / 255.0).sum::<f64>() / 80000.0;
        let near = |a: f64, b: f64| assert!((a - b).abs() < 0.01, "{a} instead of {b}");
        near(share(&Mask { kind: MaskKind::Rect, ..m.clone() }), 0.25);
        near(share(&Mask { kind: MaskKind::Ellipse, ..m.clone() }), 0.25 * PI / 4.0);
        near(share(&Mask { kind: MaskKind::Rect, invert: true, ..m.clone() }), 0.75);
        near(share(&Mask { kind: MaskKind::Rect, feather: 60.0.into(), ..m.clone() }), 0.25);
        near(share(&Mask { kind: MaskKind::Rect, expand: Some(108.0.into()), ..m.clone() }), 240.0 * 140.0 / 80000.0);
        near(share(&Mask { kind: MaskKind::Rect, mode: MaskMode::Subtract, ..m.clone() }), 0.75);
        near(share(&Mask { kind: MaskKind::Linear, ..m }), 0.5);
    }
    #[test]
    fn blurring_keeps_the_amount_of_light() {
        for s in [0.8, 1.7, 3.0, 11.0] {
            let mut d = vec![0f32; 101 * 101];
            d[50 * 101 + 50] = 1000.0;
            blur(&mut d, 101, 101, 1, s);
            assert!((d.iter().sum::<f32>() - 1000.0).abs() < 5.0, "{s}: {}", d.iter().sum::<f32>());
            let var: f32 = d.iter().enumerate().map(|(i, v)| v * ((i % 101) as f32 - 50.0).powi(2)).sum::<f32>() / 1000.0;
            assert!((var.sqrt() - s).abs() < s * 0.06 + 0.02, "{s}: {}", var.sqrt());
        }
    }
}
