//! Titles in which single letters look different from the rest.
use crate::model::{TextProps, TextStyle};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What a part of a title has of its own. Everything else comes from the style of the title.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Own {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
}
/// Letters `from..to`, counted in characters.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Part {
    pub from: usize,
    pub to: usize,
    #[serde(flatten)]
    pub own: Own,
}
macro_rules! fields {
    ($m:ident) => {
        $m!(font, size, weight, italic, underline, upper, color, tracking, stroke, stroke_color)
    };
}
impl Own {
    pub fn on(&self, s: &TextStyle) -> TextStyle {
        let mut s = s.clone();
        macro_rules! put {
            ($($k:ident),*) => {$(
                if let Some(v) = &self.$k {
                    s.$k = v.clone();
                }
            )*};
        }
        fields!(put);
        if self.color.is_some() {
            s.gradient = false;
        }
        s
    }
    fn is_empty(&self) -> bool {
        *self == Own::default()
    }
    /// Takes over everything that is different between two styles.
    fn take(&mut self, old: &TextStyle, new: &TextStyle) {
        macro_rules! put {
            ($($k:ident),*) => {$(
                if old.$k != new.$k {
                    self.$k = Some(new.$k.clone());
                }
            )*};
        }
        fields!(put);
    }
    fn forget(&mut self, old: &TextStyle, new: &TextStyle) {
        macro_rules! put {
            ($($k:ident),*) => {$(
                if old.$k != new.$k {
                    self.$k = None;
                }
            )*};
        }
        fields!(put);
    }
}
impl TextProps {
    /// The style of the letter with this number.
    pub fn style_at(&self, i: usize) -> TextStyle {
        self.parts.iter().find(|p| (p.from..p.to).contains(&i)).map_or_else(|| self.style.clone(), |p| p.own.on(&self.style))
    }
    fn tidy(&mut self) {
        let n = self.text.chars().count();
        self.parts.iter_mut().for_each(|p| p.to = p.to.min(n));
        self.parts.retain(|p| p.from < p.to && !p.own.is_empty());
        self.parts.sort_by_key(|p| p.from);
        let mut l: Vec<Part> = vec![];
        for p in self.parts.drain(..) {
            match l.last_mut() {
                Some(q) if q.to == p.from && q.own == p.own => q.to = p.to,
                _ => l.push(p),
            }
        }
        self.parts = l;
    }
    /// Replaces the text. New letters look like the one before them, as in every word processor.
    pub fn set_text(&mut self, new: &str) {
        let (a, b): (Vec<char>, Vec<char>) = (self.text.chars().collect(), new.chars().collect());
        let same = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        let end = a[same..].iter().rev().zip(b[same..].iter().rev()).take_while(|(a, b)| a == b).count();
        let gone = a.len() - end;
        // Letters that take the place of others look like them.
        let like = if gone > same { same } else { same.saturating_sub(1) };
        let of = |i: usize| self.parts.iter().position(|p| (p.from..p.to).contains(&i));
        let l: Vec<Option<usize>> = (0..b.len())
            .map(|i| {
                of(if i < same {
                    i
                } else if i < b.len() - end {
                    like
                } else {
                    i + a.len() - b.len()
                })
            })
            .collect();
        let mut parts: Vec<Part> = vec![];
        let mut last = None;
        for (i, p) in l.into_iter().enumerate() {
            match (p, parts.last_mut()) {
                (Some(_), Some(q)) if p == last => q.to = i + 1,
                (Some(p), _) => parts.push(Part { from: i, to: i + 1, own: self.parts[p].own.clone() }),
                _ => {}
            }
            last = p;
        }
        self.parts = parts;
        self.text = new.into();
        self.tidy();
    }
    /// Changes the style of some letters, or of the whole title. Whatever cannot belong to single letters goes to the title.
    pub fn restyle(&mut self, letters: Option<Range<usize>>, f: &dyn Fn(&mut TextStyle)) {
        let old = self.style.clone();
        let Some(r) = letters.filter(|r| !r.is_empty()) else {
            f(&mut self.style);
            let new = &self.style;
            for p in &mut self.parts {
                // Different sizes keep their proportions.
                if old.size != new.size
                    && let Some(s) = &mut p.own.size
                {
                    *s = (*s * new.size / old.size.max(0.01)).round().max(1.0);
                    let keep = p.own.size;
                    p.own.forget(&old, new);
                    p.own.size = keep;
                } else {
                    p.own.forget(&old, new);
                }
            }
            return self.tidy();
        };
        let was = self.style_at(r.start);
        let mut now = was.clone();
        f(&mut now);
        // Divides the parts at both ends of the range, and fills the gaps between them.
        let mut l: Vec<Part> = vec![];
        let mut at = r.start;
        for p in std::mem::take(&mut self.parts) {
            let cut = |from: usize, to: usize| Part { from, to, own: p.own.clone() };
            l.push(cut(p.from, p.to.min(r.start)));
            let (a, b) = (p.from.max(r.start), p.to.min(r.end));
            if a < b {
                l.push(Part { from: at, to: a, own: Own::default() });
                l.push(cut(a, b));
                at = b;
            }
            l.push(cut(p.from.max(r.end), p.to));
        }
        l.push(Part { from: at, to: r.end, own: Own::default() });
        l.retain(|p| p.from < p.to);
        l.iter_mut().filter(|p| p.from >= r.start && p.to <= r.end).for_each(|p| p.own.take(&was, &now));
        self.parts = l;
        // The rest, like the alignment, is for all.
        let mut whole = was.clone();
        f(&mut whole);
        let mut title = old.clone();
        f(&mut title);
        macro_rules! back {
            ($($k:ident),*) => {$(title.$k = old.$k.clone();)*};
        }
        fields!(back);
        if now.gradient && !was.gradient {
            // The gradient runs over the whole title, so these letters give up their own color.
            self.parts.iter_mut().filter(|p| p.from >= r.start && p.to <= r.end).for_each(|p| p.own.color = None);
        }
        self.style = title;
        self.tidy();
    }
    /// Lets letters look like the rest again.
    pub fn plain(&mut self, r: Range<usize>) {
        let l = std::mem::take(&mut self.parts);
        self.parts = l
            .into_iter()
            .flat_map(|p| [Part { to: p.to.min(r.start), ..p.clone() }, Part { from: p.from.max(r.end), ..p }])
            .filter(|p| p.from < p.to)
            .collect();
        self.tidy();
    }
    /// Makes all letters larger or smaller.
    pub fn scale(&mut self, k: f64) {
        let sizes = self.parts.iter_mut().filter_map(|p| p.own.size.as_mut());
        [&mut self.style.size].into_iter().chain(sizes).for_each(|s| *s = (*s * k).round());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn title(t: &str) -> TextProps {
        TextProps { text: t.into(), ..Default::default() }
    }
    fn red(t: &mut TextProps, r: Range<usize>) {
        t.restyle(Some(r), &|s| s.color = "#ff0000".into());
    }
    fn ranges(t: &TextProps) -> Vec<(usize, usize)> {
        t.parts.iter().map(|p| (p.from, p.to)).collect()
    }
    #[test]
    fn letters_get_their_own_style() {
        let mut t = title("Hello big world");
        red(&mut t, 6..9);
        assert_eq!(ranges(&t), [(6, 9)]);
        t.restyle(Some(4..8), &|s| s.size = 200.0);
        assert_eq!(ranges(&t), [(4, 6), (6, 8), (8, 9)]);
        assert_eq!((t.style_at(5).size, t.style_at(5).color.as_str()), (200.0, "#ffffff"));
        assert_eq!((t.style_at(7).size, t.style_at(7).color.as_str()), (200.0, "#ff0000"));
        // The whole title: sizes keep their proportions, and one color wins.
        t.restyle(None, &|s| s.size *= 0.5);
        assert_eq!((t.style.size, t.style_at(5).size), (48.0, 100.0));
        t.restyle(None, &|s| s.color = "#00ff00".into());
        assert_eq!(ranges(&t), [(4, 8)]);
        assert_eq!(t.style_at(7).color, "#00ff00");
        t.plain(5..6);
        assert_eq!(ranges(&t), [(4, 5), (6, 8)]);
        t.plain(6..8);
        t.restyle(Some(4..8), &|s| s.size = 100.0);
        // The alignment is not for single letters.
        t.restyle(Some(0..2), &|s| s.align = crate::model::Align::Left);
        assert_eq!((t.style.align, t.parts.len()), (crate::model::Align::Left, 1));
        let s = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<TextProps>(&s).unwrap(), t);
        assert!(!serde_json::to_string(&title("x")).unwrap().contains("parts"));
    }
    #[test]
    fn styles_follow_the_letters_while_typing() {
        let edit = |r: Range<usize>, new: &str| {
            let mut t = title("one two three");
            red(&mut t, r);
            t.set_text(new);
            t.text.chars().enumerate().filter(|(i, _)| t.style_at(*i).color == "#ff0000").map(|x| x.1).collect::<String>()
        };
        assert_eq!(edit(4..7, "one two! three"), "two!");
        assert_eq!(edit(4..7, "one, two three"), "two");
        assert_eq!(edit(4..7, "one twenty three"), "twenty");
        assert_eq!(edit(4..7, "one  three"), "");
        assert_eq!(edit(4..7, "four two three"), "two");
        assert_eq!(edit(0..3, "Zone two three"), "Zone");
        assert_eq!(edit(0..13, "x"), "x");
        assert_eq!(edit(4..7, ""), "");
        assert_eq!(edit(4..7, "on three"), "");
        // Whatever happens, parts stay in order and inside the text.
        let mut t = title("äbc déf 你好 ghi");
        for i in 0..2000usize {
            let n = t.text.chars().count();
            let (a, b) = (i * 7 % (n + 1), i * 13 % (n + 1));
            let (a, b) = (a.min(b), a.max(b));
            if i % 3 == 0 {
                t.restyle((i % 9 > 0).then_some(a..b), &|s| s.size = 20.0 + (i % 5) as f64);
            } else {
                let mut c: Vec<char> = t.text.chars().collect();
                c.splice(a..b.min(a + 4), "xyzüß\n".chars().take(i % 7));
                t.set_text(&c.into_iter().collect::<String>());
            }
            let n = t.text.chars().count();
            assert!(t.parts.windows(2).all(|w| w[0].to <= w[1].from) && t.parts.iter().all(|p| p.from < p.to && p.to <= n), "{t:?}");
        }
    }
}
