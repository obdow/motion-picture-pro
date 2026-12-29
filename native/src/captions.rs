//! Captions: from spoken words to readable lines, and as text files.
use crate::model::*;
use crate::time::speed_integral;
use std::sync::Arc;

/// A spoken word where it is heard on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub w: String,
    pub media: Id,
    pub clip: Id,
    /// Seconds in the file.
    pub t0: f64,
    pub t1: f64,
    /// Frames on the timeline.
    pub f0: f64,
    pub f1: f64,
}
pub fn spoken(p: &Project, s: &Sequence, track: Option<&str>) -> Vec<Spoken> {
    let fps = s.fps.val();
    let mut out = vec![];
    for t in s.tracks.iter().filter(|t| t.kind == TrackKind::Audio && track.map_or(!t.muted, |id| *t.id == *id)) {
        for c in t.clips.iter().filter(|c| c.enabled && !c.reverse) {
            let Some(m) = c.media_id.as_ref().and_then(|id| p.media.get(id)) else { continue };
            let Some(tr) = &m.transcript else { continue };
            let span = speed_integral(&c.speed, c.dur as f64) / fps;
            let to = |sec: f64| {
                let x = (sec - c.src_in) * fps;
                match c.speed.num() {
                    Some(v) => x / if v == 0.0 { 1.0 } else { v },
                    None => {
                        let (mut lo, mut hi) = (0.0, c.dur as f64);
                        for _ in 0..20 {
                            let m = (lo + hi) / 2.0;
                            if speed_integral(&c.speed, m) < x { lo = m } else { hi = m }
                        }
                        lo
                    }
                }
            };
            for w in &tr.words {
                let mid = (w.t0 + w.t1) / 2.0;
                if mid < c.src_in || mid >= c.src_in + span {
                    continue;
                }
                out.push(Spoken {
                    w: w.w.clone(),
                    media: m.id.clone(),
                    clip: c.id.clone(),
                    t0: w.t0,
                    t1: w.t1,
                    f0: c.start as f64 + to(w.t0).max(0.0),
                    f1: c.start as f64 + to(w.t1).min(c.dur as f64),
                });
            }
        }
    }
    out.sort_by(|a, b| a.f0.total_cmp(&b.f0));
    out
}
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub chars: usize,
    pub words: usize,
    /// A pause of this many seconds starts a new caption.
    pub gap: f64,
}
/// Groups words into readable captions, breaking at pauses, sentence ends and length limits.
pub fn group(ws: &[Spoken], fps: f64, o: Rules, who: Option<&dyn Fn(&Spoken) -> i64>) -> Vec<Vec<Spoken>> {
    let mut out: Vec<Vec<Spoken>> = vec![];
    let (mut cur, mut n) = (Vec::<Spoken>::new(), 0usize);
    for w in ws {
        let len = w.w.encode_utf16().count();
        if let Some(l) = cur.last() {
            let ends = |s: &str| l.w.ends_with(|c| s.contains(c));
            if who.is_some_and(|f| f(w) != f(l))
                || w.f0 - l.f1 > o.gap * fps
                || n + len + 1 > o.chars
                || cur.len() >= o.words
                || (ends(".!?…") && n as f64 > o.chars as f64 * 0.25)
                || (ends(",;:") && n as f64 > o.chars as f64 * 0.7)
            {
                out.push(std::mem::take(&mut cur));
                n = 0;
            }
        }
        cur.push(w.clone());
        n += len + 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
/// Puts the name in front whenever the voice changes.
pub fn name_speakers(gs: &mut [Vec<Spoken>], who: &dyn Fn(&Spoken) -> i64, name: &dyn Fn(&Spoken) -> String) {
    let mut last = -2;
    for g in gs {
        let first = g[0].clone();
        let k = who(&first);
        if k == last || k < 0 {
            continue;
        }
        last = k;
        let label = format!("{}:", name(&first));
        let l = label.split_whitespace().map(|w| Spoken { w: w.into(), f1: first.f0, ..first.clone() }).collect::<Vec<_>>();
        g.splice(0..0, l);
    }
}
fn cap(start: i64, dur: i64, words: Vec<Word>, text: Option<String>) -> Arc<Clip> {
    let t = text.unwrap_or_else(|| words.iter().map(|w| w.w.as_str()).collect::<Vec<_>>().join(" "));
    let mut c = Clip::new(ClipKind::Caption, start, dur);
    c.name = "Caption".into();
    c.words = (!words.is_empty()).then_some(words);
    c.text = Some(TextProps { text: t, ..Default::default() });
    Arc::new(c)
}
/// Words without times share the time by their length.
fn spread(ws: &[&str], a: f64, b: f64) -> Vec<Word> {
    let len = |w: &str| w.encode_utf16().count() as f64;
    let n = ws.iter().map(|w| len(w) + 1.0).sum::<f64>().max(1.0);
    let mut k = 0.0;
    ws.iter()
        .map(|w| {
            let t0 = a + (b - a) * k / n;
            k += len(w) + 1.0;
            Word { w: w.to_string(), t0, t1: a + (b - a) * (k - 1.0) / n }
        })
        .collect()
}
impl Sequence {
    pub fn captions(&self) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| t.kind == TrackKind::Caption)
    }
    fn captions_mut(&mut self) -> &mut Track {
        if self.captions().is_none() {
            let mut t = Track::new(TrackKind::Caption, "Captions");
            let mut style = CaptionStyle::default();
            style.text.size = (style.text.size * self.width.min(self.height) as f64 / 1080.0).round();
            t.caption = Some(style);
            self.tracks.push(Arc::new(t));
            self.normalize_tracks();
        }
        Arc::make_mut(self.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption).unwrap())
    }
    pub fn write_captions(&mut self, gs: &[Vec<Spoken>]) {
        let fps = self.fps.val();
        let l = gs
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let a = g[0].f0.round();
                let next = gs.get(i + 1).map_or(f64::INFINITY, |g| g[0].f0.round());
                let end = g.last().unwrap().f1;
                let close = if next - end < 0.4 * fps { next } else { 0.0 };
                let b = next.min((a + (0.6 * fps).round()).max((end + 0.18 * fps).round()).max(close));
                let words = g.iter().map(|w| Word { w: w.w.clone(), t0: (w.f0 - a) / fps, t1: (w.f1 - a) / fps }).collect();
                cap(a as i64, ((b - a) as i64).max(1), words, None)
            })
            .collect();
        self.captions_mut().clips = l;
    }
    /// Changes the words of a caption and keeps their times where that is possible.
    pub fn set_caption_text(&mut self, id: &str, text: &str) {
        let fps = self.fps.val();
        let Some(c) = self.clip_mut(id) else { return };
        let ws: Vec<&str> = text.split_whitespace().collect();
        let old = c.words.clone().unwrap_or_default();
        c.words = Some(if ws.len() == old.len() {
            old.into_iter().zip(&ws).map(|(o, w)| Word { w: w.to_string(), ..o }).collect()
        } else {
            let a = old.first().map_or(0.0, |w| w.t0);
            let b = old.last().map_or(c.dur as f64 / fps, |w| w.t1);
            spread(&ws, a, b)
        });
        if let Some(t) = &mut c.text {
            t.text = text.into();
        }
    }
    /// Makes one caption out of this one and the next.
    pub fn join_captions(&mut self, id: &str) {
        let fps = self.fps.val();
        let t = self.captions_mut();
        let Some(i) = t.clips.iter().position(|c| *c.id == *id).filter(|i| i + 1 < t.clips.len()) else { return };
        let b = t.clips.remove(i + 1);
        let a = Arc::make_mut(&mut t.clips[i]);
        let d = (b.start - a.start) as f64 / fps;
        let more = b.words.iter().flatten().map(|w| Word { t0: w.t0 + d, t1: w.t1 + d, ..w.clone() });
        a.words.get_or_insert_default().extend(more);
        if let (Some(x), Some(y)) = (&mut a.text, &b.text) {
            x.text = format!("{} {}", x.text, y.text);
        }
        a.dur = b.end() - a.start;
    }
    /// Drops the footage behind the chosen words.
    pub fn cut_words(&mut self, ws: &[Spoken], chosen: &std::collections::BTreeSet<usize>) {
        let fps = self.fps.val();
        let l: Vec<usize> = chosen.iter().copied().filter(|i| *i < ws.len()).collect();
        let mut ranges = vec![];
        for g in l.chunk_by(|a, b| a + 1 == *b) {
            let (i, j) = (g[0], g[g.len() - 1]);
            let (a, b) = (&ws[i], &ws[j]);
            let before = i.checked_sub(1).map(|i| &ws[i]).filter(|p| a.f0 - p.f1 < fps * 2.0);
            let after = ws.get(j + 1).filter(|n| n.f0 - b.f1 < fps * 2.0);
            let from = before.map_or(a.f0 - 0.05 * fps, |p| (p.f1 + a.f0) / 2.0);
            let to = after.map_or(b.f1 + 0.1 * fps, |n| (n.f0 + b.f1) / 2.0);
            ranges.push((from.round().max(0.0) as i64, to.round() as i64));
        }
        self.extract_many(&ranges);
    }
    pub fn import_captions(&mut self, l: &[(f64, f64, String)]) {
        let fps = self.fps.val();
        let mut end = 0;
        let clips = l
            .iter()
            .map(|(a, b, t)| {
                let a = ((a * fps).round() as i64).max(end);
                let b = ((b * fps).round() as i64).max(a + 1);
                end = b;
                let ws: Vec<&str> = t.split_whitespace().collect();
                cap(a, b - a, spread(&ws, 0.0, (b - a) as f64 / fps), Some(t.clone()))
            })
            .collect();
        self.captions_mut().clips = clips;
    }
    /// An empty caption at the playhead, if there is room.
    pub fn add_caption(&mut self, at: i64) -> Option<Id> {
        let d = (2.0 * self.fps.val()).round() as i64;
        let t = self.captions_mut();
        let next = t.clips.iter().find(|c| c.end() > at).map(|c| c.start);
        if next.is_some_and(|n| n <= at) {
            return None;
        }
        let c = cap(at, next.map_or(d, |n| d.min(n - at)), vec![], Some("New caption".into()));
        let id = c.id.clone();
        t.clips.push(c);
        t.sort();
        Some(id)
    }
}
/// Um, uh and the like.
pub fn is_filler(w: &str) -> bool {
    let w = w.trim_end_matches(['.', ',', '!', '?', '…']).to_lowercase();
    let run = |first: &str, many: char| w.strip_prefix(first).is_some_and(|r| r.chars().all(|c| c == many));
    matches!(w.as_str(), "erm" | "er" | "mhm")
        || run("um", 'm')
        || run("uh", 'h')
        || run("uhm", 'm')
        || run("erm", 'm')
        || run("ah", 'h')
        || run("hm", 'm')
        || run("mm", 'm')
}
fn stamp(sec: f64, dot: char) -> String {
    let ms = (sec * 1000.0).round().max(0.0) as i64;
    format!("{:02}:{:02}:{:02}{dot}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}
/// The captions as an SRT or VTT file, counted from a frame of the timeline.
pub fn to_srt(s: &Sequence, vtt: bool, from: i64) -> String {
    let Some(t) = s.captions() else { return String::new() };
    let (fps, dot) = (s.fps.val(), if vtt { '.' } else { ',' });
    let l: Vec<String> = t
        .clips
        .iter()
        .filter(|c| c.end() > from)
        .enumerate()
        .map(|(i, c)| {
            let n = if vtt { String::new() } else { format!("{}\n", i + 1) };
            let (a, b) = (stamp((c.start - from).max(0) as f64 / fps, dot), stamp((c.end() - from) as f64 / fps, dot));
            format!("{n}{a} --> {b}\n{}\n", c.text.as_ref().map_or("", |t| &t.text))
        })
        .collect();
    if l.is_empty() {
        return String::new();
    }
    format!("{}{}", if vtt { "WEBVTT\n\n" } else { "" }, l.join("\n"))
}
pub fn parse_srt(x: &str) -> Vec<(f64, f64, String)> {
    let time = |q: &str| -> f64 {
        let q = q.split_whitespace().next().unwrap_or("");
        let l: Vec<f64> = q.replace(',', ".").split(':').map(|v| v.parse().unwrap_or(0.0)).collect();
        l.iter().fold(0.0, |a, v| a * 60.0 + v)
    };
    let x = x.replace('\r', "");
    let mut out = vec![];
    let lines: Vec<&str> = x.trim_start_matches('\u{feff}').split('\n').collect();
    for block in lines.split(|l| l.trim().is_empty()) {
        let Some(i) = block.iter().position(|l| l.contains("-->")) else { continue };
        let (a, b) = block[i].split_once("-->").unwrap();
        let mut text = String::new();
        let mut tag = false;
        for c in block[i + 1..].join("\n").chars() {
            match c {
                '<' => tag = true,
                '>' if tag => tag = false,
                c if !tag => text.push(c),
                _ => {}
            }
        }
        if !text.trim().is_empty() {
            out.push((time(a), time(b), text.trim().into()));
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subtitles_survive_a_round_trip() {
        let l = parse_srt(
            "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\nHello <i>there</i>\r\nyou\r\n\r\n2\r\n01:00:04,000 --> 01:00:05,200\r\nBye\r\n",
        );
        assert_eq!(l, vec![(1.5, 3.0, "Hello there\nyou".into()), (3604.0, 3605.2, "Bye".into())]);
        let mut s = Sequence::default();
        s.import_captions(&l);
        assert_eq!(parse_srt(&to_srt(&s, false, 0)), l);
        assert_eq!(parse_srt(&to_srt(&s, true, 0)), l);
        let id = s.captions().unwrap().clips[0].id.clone();
        s.set_caption_text(&id, "Hi you");
        let c = &s.captions().unwrap().clips[0];
        assert_eq!(c.words.as_ref().unwrap().len(), 2);
        assert!((c.words.as_ref().unwrap()[1].t1 - 1.5).abs() < 0.3);
        assert!(s.add_caption(50).is_none() && s.add_caption(0).is_some());
    }
    #[test]
    fn fillers() {
        assert!(["Um,", "uhhh", "hmm", "er", "Mm-"].iter().take(4).all(|w| is_filler(w)));
        assert!(!["hum", "umbrella", "a", "here"].iter().any(|w| is_filler(w)));
    }
}
