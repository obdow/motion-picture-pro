//! Works out what is visible at a frame, and which pictures of which files that takes. Preview and export both start here.
use crate::looks::moments;
use crate::model::*;
use std::sync::Arc;

#[derive(Clone)]
pub struct Layer {
    pub clip: Arc<Clip>,
    /// Frames since the start of the clip. A transition can reach past both ends.
    pub local: f64,
}
pub enum View<'a> {
    Clip(Layer),
    Trans { x: &'a Transition, p: f64, a: Option<Layer>, b: Option<Layer> },
}
/// Which tracks of a sequence are drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which {
    All,
    /// One camera angle.
    Angle(usize),
    /// The first few, for an adjustment layer that looks back in time.
    Below(usize),
}
impl Which {
    /// Everything under a row of the tracks that are drawn now.
    pub fn below(self, row: usize) -> Which {
        if let Which::Angle(_) = self { self } else { Which::Below(row) }
    }
}
/// The effects of a clip that show other moments, with their number in the list.
pub fn pasts(c: &Clip, upto: usize) -> impl Iterator<Item = (usize, &Effect)> {
    c.effects.iter().enumerate().take(upto).filter(|(_, e)| e.enabled && crate::looks::effect(&e.kind).is_some_and(|d| d.past.is_some()))
}
/// The pictures of other moments have places of their own. The reader knows by this name that they belong together.
pub fn past_key(key: &str, e: &Effect, i: usize) -> String {
    format!("{key}~{}.{i}", e.id)
}
impl Track {
    pub fn trans_range(&self, x: &Transition) -> Option<(i64, i64)> {
        let get = |id: &Option<Id>| id.as_ref().and_then(|i| self.get(i));
        match (get(&x.left), get(&x.right)) {
            (Some(_), Some(r)) => {
                let a = r.start - x.dur / 2;
                Some((a, a + x.dur))
            }
            (Some(l), None) => Some((l.end() - x.dur, l.end())),
            (None, Some(r)) => Some((r.start, r.start + x.dur)),
            (None, None) => None,
        }
    }
    pub fn view(&self, f: i64) -> Option<View<'_>> {
        for x in &self.transitions {
            let Some((a, _)) = self.trans_range(x).filter(|r| f >= r.0 && f < r.1) else { continue };
            let side = |id: &Option<Id>| {
                let c = self.get(id.as_ref()?).filter(|c| c.enabled)?;
                Some(Layer { clip: c.clone(), local: (f - c.start) as f64 })
            };
            return Some(View::Trans { x, p: ((f - a) as f64 + 0.5) / x.dur as f64, a: side(&x.left), b: side(&x.right) });
        }
        let c = self.clip_at(f).filter(|c| c.enabled)?;
        Some(View::Clip(Layer { clip: c.clone(), local: (f - c.start) as f64 }))
    }
}
/// One picture that has to be decoded.
#[derive(Clone, Debug)]
pub struct Need {
    /// Says where it goes. The same place keeps the same key from frame to frame.
    pub key: String,
    pub media: Arc<Media>,
    pub path: String,
    /// Seconds in the file.
    pub t: f64,
    /// Also the picture after it, to blend the two.
    pub next: bool,
    /// A black and white helper picture instead of footage.
    pub side: bool,
    pub reverse: bool,
}
impl Project {
    pub fn source_second(&self, c: &Clip, m: &Media, local: f64, fps: f64) -> f64 {
        if m.kind == MediaKind::Image {
            return 0.0;
        }
        let f = if m.fps.val() > 0.0 { m.fps.val() } else { 30.0 };
        c.source_time(local, fps).clamp(0.0, (self.length(m) - 0.5 / f).max(0.0))
    }
    /// The layer that another one shows through at a frame.
    pub fn window<'a>(&self, s: &'a Sequence, c: &Clip, f: i64) -> Option<&'a Arc<Clip>> {
        s.clip(&c.window.as_ref()?.layer).filter(|x| f >= x.start && f < x.end())
    }
    pub fn matte_at<'a>(&self, c: &Clip, m: &'a Media, t: f64) -> Option<&'a MatteFile> {
        c.matte.as_ref().filter(|x| x.on)?;
        m.mattes.as_ref()?.iter().find(|q| t >= q.a - 0.02 && t <= q.b + 0.02)
    }
    /// Every picture that frame f of a sequence needs.
    pub fn needs(&self, s: &Sequence, f: i64, only: Which) -> Vec<Need> {
        let mut out = vec![];
        self.collect(s, f, "", only, &mut out, 0);
        out
    }
    fn collect(&self, s: &Sequence, f: i64, prefix: &str, only: Which, out: &mut Vec<Need>, depth: u32) {
        if depth > 8 {
            return;
        }
        let fps = s.fps.val();
        for (row, t) in s.visible(only).into_iter().enumerate() {
            let layers = match t.view(f) {
                None => continue,
                Some(View::Clip(l)) => [Some(l), None],
                Some(View::Trans { a, b, .. }) => [a, b],
            };
            for Layer { clip: c, local } in layers.into_iter().flatten() {
                let key = format!("{prefix}{}", c.id);
                if c.kind == ClipKind::Adjustment {
                    // An adjustment layer that looks back in time does so with everything below it.
                    for (_, e) in pasts(&c, c.effects.len()) {
                        for (i, t) in moments(e, local, fps, c.dur as f64).into_iter().enumerate() {
                            if t != local {
                                self.collect(s, c.start + t as i64, &format!("{}/", past_key(&key, e, i)), only.below(row), out, depth + 1);
                            }
                        }
                    }
                    continue;
                }
                self.clip_needs(s, &c, local, &key, c.effects.len(), out, depth);
                // The layers that it shows through, which may be hidden themselves.
                let (mut w, mut n) = (self.window(s, &c, f), 0);
                while let Some(x) = w.filter(|_| n < 8) {
                    let key = format!("{prefix}{}", x.id);
                    if !out.iter().any(|o| o.key == key) {
                        self.clip_needs(s, x, (f - x.start) as f64, &key, x.effects.len(), out, depth);
                    }
                    (w, n) = (self.window(s, x, f), n + 1);
                }
            }
        }
    }
    /// The pictures of one clip at one moment. Only the first `upto` effects count.
    #[allow(clippy::too_many_arguments)]
    fn clip_needs(&self, s: &Sequence, c: &Arc<Clip>, local: f64, key: &str, upto: usize, out: &mut Vec<Need>, depth: u32) {
        if c.kind != ClipKind::Media || depth > 8 {
            return;
        }
        let fps = s.fps.val();
        let Some(m) = self.media_of(c).filter(|m| m.kind != MediaKind::Audio) else { return };
        for (n, e) in pasts(c, upto) {
            for (i, t) in moments(e, local, fps, c.dur as f64).into_iter().enumerate() {
                if t != local {
                    self.clip_needs(s, c, t, &past_key(key, e, i), n, out, depth + 1);
                }
            }
        }
        let time = self.source_second(c, m, local, fps);
        if let Some(q) = &m.sequence_id {
            if let Some(q) = self.sequences.get(q) {
                let only = if m.kind == MediaKind::Multicam { Which::Angle(c.angle.unwrap_or(0)) } else { Which::All };
                self.collect(q, (time * q.fps.val() + 0.01).floor() as i64, &format!("{key}/"), only, out, depth + 1);
            }
            return;
        }
        let last = 0.5 / if m.fps.val() > 0.0 { m.fps.val() } else { 30.0 };
        let mut side = |k: &str, path: &str, a: f64, b: f64| {
            let t = (time.min(b - last).max(a) - a).max(0.0);
            out.push(Need {
                key: format!("{key}{k}"),
                media: m.clone(),
                path: path.into(),
                t,
                next: false,
                side: true,
                reverse: c.reverse,
            });
        };
        if let Some(q) = self.matte_at(c, m, time) {
            side("#matte", &q.path, q.a, f64::INFINITY);
        }
        for k in c.masks.iter().filter(|k| k.kind == MaskKind::Magic && k.enabled) {
            if let Some(sel) = &k.sel
                && let Some(p) = &sel.path
            {
                side(&format!("#s{}", k.id), p, sel.a, sel.b.max(sel.a));
            }
        }
        if let Some(e) = c.erase.as_ref().filter(|e| e.on && time >= e.a - 0.02 && time <= e.b + 0.02) {
            side("#fill", &e.path, e.a, e.b);
            side("#hole", &e.hole, e.a, e.b);
        }
        out.push(Need {
            key: key.into(),
            media: m.clone(),
            path: m.path.clone(),
            t: time,
            next: c.frame_blend,
            side: false,
            reverse: c.reverse,
        });
    }
}
impl Sequence {
    /// The tracks that are drawn, from bottom to top.
    pub fn visible(&self, only: Which) -> Vec<&Arc<Track>> {
        let v = self.tracks.iter().filter(|t| t.kind == TrackKind::Video);
        match only {
            // In a graphic, the eye of a layer and its solo button work like those of sound.
            Which::All if self.graphic && self.tracks.iter().any(|t| t.solo && t.kind == TrackKind::Video) => {
                v.filter(|t| t.solo).collect()
            }
            Which::All => v.filter(|t| !t.muted).collect(),
            Which::Angle(n) => v.skip(n).take(1).collect(),
            Which::Below(n) => v.filter(|t| !t.muted).take(n).collect(),
        }
    }
}
