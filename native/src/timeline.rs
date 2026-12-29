//! The project: media, clips on a timeline, edits and undo.
//! Timeline positions are whole frames. Positions inside a media file are seconds.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fps {
    pub num: i32,
    pub den: i32,
}
impl Fps {
    pub fn val(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    pub id: u64,
    pub path: String,
    pub name: String,
    pub duration: f64,
    /// Size as shown, after rotation.
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub codec: String,
    pub pix: String,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub media: u64,
    pub start: i64,
    pub dur: i64,
    pub src_in: f64,
    /// Amount of Gaussian blur, 0 to 200 like in the current app.
    pub blur: f32,
}
impl Clip {
    pub fn end(&self) -> i64 {
        self.start + self.dur
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub fps: Fps,
    pub width: u32,
    pub height: u32,
    pub media: Vec<Arc<Media>>,
    /// One track for now: sorted by start, never overlapping.
    pub clips: Vec<Clip>,
    next: u64,
}
impl Default for Project {
    fn default() -> Self {
        Self { fps: Fps { num: 30, den: 1 }, width: 1920, height: 1080, media: vec![], clips: vec![], next: 1 }
    }
}

impl Project {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    pub fn media(&self, id: u64) -> Option<&Arc<Media>> {
        self.media.iter().find(|m| m.id == id)
    }
    pub fn clip(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }
    pub fn at(&self, frame: i64) -> Option<&Clip> {
        let i = self.clips.partition_point(|c| c.end() <= frame);
        self.clips.get(i).filter(|c| c.start <= frame)
    }
    pub fn len(&self) -> i64 {
        self.clips.last().map_or(0, Clip::end)
    }
    /// Where in the source file a clip is at a timeline frame, in seconds.
    pub fn src_time(&self, c: &Clip, frame: i64) -> f64 {
        c.src_in + (frame - c.start) as f64 / self.fps.val()
    }
    /// Whole frames of this file that are available from a source position.
    fn room(&self, media: u64, from: f64) -> i64 {
        self.media(media).map_or(0, |m| ((m.duration - from) * self.fps.val() + 1e-3).floor() as i64)
    }
    pub fn add_media(&mut self, mut m: Media) -> u64 {
        if let Some(old) = self.media.iter().find(|x| x.path == m.path) {
            return old.id;
        }
        m.id = self.id();
        let id = m.id;
        self.media.push(Arc::new(m));
        id
    }
    /// The first clip decides the size and speed of the timeline, like in the current app.
    fn adopt(&mut self, media: u64) {
        if !self.clips.is_empty() {
            return;
        }
        if let Some(m) = self.media(media).cloned().filter(|m| m.has_video) {
            self.fps = m.fps;
            self.width = (m.width & !1).max(2);
            self.height = (m.height & !1).max(2);
        }
    }
    /// Puts a whole file on the timeline, replacing what is there.
    pub fn place(&mut self, media: u64, at: i64) -> Option<u64> {
        self.adopt(media);
        let dur = self.room(media, 0.0);
        if dur < 1 {
            return None;
        }
        let c = Clip { id: self.id(), media, start: at.max(0), dur, src_in: 0.0, blur: 0.0 };
        let id = c.id;
        self.overwrite(c);
        Some(id)
    }
    fn overwrite(&mut self, c: Clip) {
        self.clear(c.start, c.end());
        let i = self.clips.partition_point(|x| x.start < c.start);
        self.clips.insert(i, c);
    }
    /// Empties a range. Clips that reach into it are shortened, and one that spans it becomes two.
    fn clear(&mut self, a: i64, b: i64) {
        let f = self.fps.val();
        for c in std::mem::take(&mut self.clips) {
            if c.end() <= a || c.start >= b {
                self.clips.push(c);
                continue;
            }
            let (keep_left, keep_right) = (c.start < a, c.end() > b);
            if keep_left {
                self.clips.push(Clip { dur: a - c.start, ..c.clone() });
            }
            if keep_right {
                let id = if keep_left { self.id() } else { c.id };
                self.clips.push(Clip { id, start: b, dur: c.end() - b, src_in: c.src_in + (b - c.start) as f64 / f, ..c });
            }
        }
    }
    pub fn split(&mut self, frame: i64) -> Option<u64> {
        let i = self.clips.iter().position(|c| c.start < frame && c.end() > frame)?;
        let c = self.clips[i].clone();
        let id = self.id();
        self.clips[i].dur = frame - c.start;
        let src_in = self.src_time(&c, frame);
        self.clips.insert(i + 1, Clip { id, start: frame, dur: c.end() - frame, src_in, ..c });
        Some(id)
    }
    pub fn delete(&mut self, id: u64, close_gap: bool) -> bool {
        let Some(i) = self.clips.iter().position(|c| c.id == id) else {
            return false;
        };
        let c = self.clips.remove(i);
        if close_gap {
            for x in &mut self.clips[i..] {
                x.start -= c.dur;
            }
        }
        true
    }
    /// Moves a clip, replacing what is there. The clip keeps its length.
    pub fn move_to(&mut self, id: u64, start: i64) -> bool {
        let Some(i) = self.clips.iter().position(|c| c.id == id) else {
            return false;
        };
        let mut c = self.clips.remove(i);
        c.start = start.max(0);
        self.overwrite(c);
        true
    }
    /// Drags the left edge. Stops at the start of the file and at the neighbor.
    pub fn trim_start(&mut self, id: u64, to: i64) -> bool {
        let Some(i) = self.clips.iter().position(|c| c.id == id) else {
            return false;
        };
        let f = self.fps.val();
        let c = &self.clips[i];
        let before = (c.src_in * f + 1e-3).floor() as i64;
        let low = (c.start - before).max(if i > 0 { self.clips[i - 1].end() } else { 0 });
        let to = to.clamp(low, c.end() - 1);
        let d = to - c.start;
        let c = &mut self.clips[i];
        c.start = to;
        c.dur -= d;
        c.src_in = (c.src_in + d as f64 / f).max(0.0);
        d != 0
    }
    /// Drags the right edge. Stops at the end of the file and at the neighbor.
    pub fn trim_end(&mut self, id: u64, to: i64) -> bool {
        let Some(i) = self.clips.iter().position(|c| c.id == id) else {
            return false;
        };
        let c = &self.clips[i];
        let mut high = c.start + self.room(c.media, c.src_in).max(c.dur);
        if let Some(n) = self.clips.get(i + 1) {
            high = high.min(n.start);
        }
        let dur = to.clamp(c.start + 1, high) - c.start;
        let changed = dur != c.dur;
        self.clips[i].dur = dur;
        changed
    }
    pub fn set_blur(&mut self, id: u64, v: f32) {
        if let Some(c) = self.clips.iter_mut().find(|c| c.id == id) {
            c.blur = v.clamp(0.0, 200.0);
        }
    }
    /// What is wrong with the timeline, if anything. Used by the tests.
    #[cfg(test)]
    pub fn problem(&self) -> Option<String> {
        let mut ids = std::collections::HashSet::new();
        for (i, c) in self.clips.iter().enumerate() {
            if c.start < 0 || c.dur < 1 {
                return Some(format!("clip {i} is empty or before the start: {c:?}"));
            }
            if c.src_in < 0.0 || self.room(c.media, c.src_in) < c.dur {
                return Some(format!("clip {i} reaches outside its file: {c:?}"));
            }
            if !ids.insert(c.id) {
                return Some(format!("id {} is used twice", c.id));
            }
            if i > 0 && self.clips[i - 1].end() > c.start {
                return Some(format!("clips {} and {i} overlap", i - 1));
            }
        }
        None
    }
}

/// Drop-frame aware timecode, the same as in the current app.
pub fn timecode(frame: i64, f: Fps) -> String {
    let base = f.val().round() as i64;
    let mut n = frame.max(0);
    let drop = f.den == 1001 && (f.num == 30000 || f.num == 60000);
    if drop {
        let d = if base == 60 { 4 } else { 2 };
        let (per10, per_min) = (base * 600 - d * 9, base * 60 - d);
        let (tens, rem) = (n / per10, n % per10);
        n += d * 9 * tens + if rem > d { d * ((rem - d) / per_min) } else { 0 };
    }
    let (ff, s) = (n % base, n / base);
    let sep = if drop { ';' } else { ':' };
    format!("{:02}:{:02}:{:02}{sep}{ff:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The project and its undo steps. Steps share what they have in common.
#[derive(Default)]
pub struct History {
    pub now: Arc<Project>,
    past: Vec<(&'static str, Arc<Project>)>,
    future: Vec<(&'static str, Arc<Project>)>,
    sealed: bool,
}
impl History {
    pub fn edit<T>(&mut self, name: &'static str, f: impl FnOnce(&mut Project) -> T) -> T {
        let mut p = (*self.now).clone();
        let r = f(&mut p);
        self.past.push((name, std::mem::replace(&mut self.now, Arc::new(p))));
        if self.past.len() > 300 {
            self.past.remove(0);
        }
        self.future.clear();
        self.sealed = false;
        r
    }
    /// Changes the project without a new undo step, for the rest of a drag that has one already.
    pub fn amend(&mut self, p: Project) {
        self.now = Arc::new(p);
    }
    /// Takes back the last step for good, for a drag that is given up.
    pub fn cancel(&mut self) {
        if let Some((_, p)) = self.past.pop() {
            self.now = p;
        }
    }
    /// The step that may still be amended.
    pub fn last(&self) -> Option<&'static str> {
        if self.sealed { None } else { self.past.last().map(|p| p.0) }
    }
    pub fn seal(&mut self) {
        self.sealed = true;
    }
    pub fn undo(&mut self) -> Option<&'static str> {
        let (n, p) = self.past.pop()?;
        self.future.push((n, std::mem::replace(&mut self.now, p)));
        Some(n)
    }
    pub fn redo(&mut self) -> Option<&'static str> {
        let (n, p) = self.future.pop()?;
        self.past.push((n, std::mem::replace(&mut self.now, p)));
        Some(n)
    }
    pub fn can(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn media(p: &mut Project, name: &str, duration: f64, fps: Fps) -> u64 {
        p.add_media(Media {
            id: 0,
            path: name.into(),
            name: name.into(),
            duration,
            width: 1920,
            height: 1080,
            fps,
            codec: "h264".into(),
            pix: "yuv420p".into(),
            has_video: true,
            has_audio: true,
        })
    }
    const F30: Fps = Fps { num: 30, den: 1 };

    #[test]
    fn split_keeps_the_picture_in_place() {
        let mut p = Project::default();
        let m = media(&mut p, "a", 10.0, F30);
        p.place(m, 0);
        let before = p.src_time(p.at(150).unwrap(), 150);
        assert!(p.split(100).is_some());
        assert_eq!(p.clips.len(), 2);
        assert!((p.src_time(p.at(150).unwrap(), 150) - before).abs() < 1e-9);
        assert!(p.split(100).is_none(), "nothing to split at a cut");
    }
    #[test]
    fn deleting_can_close_the_gap() {
        let mut p = Project::default();
        let m = media(&mut p, "a", 10.0, F30);
        p.place(m, 0);
        let b = p.split(100).unwrap();
        p.split(200);
        p.delete(b, true);
        assert_eq!(p.clips.iter().map(|c| (c.start, c.dur)).collect::<Vec<_>>(), [(0, 100), (100, 100)]);
    }
    #[test]
    fn dropping_a_clip_inside_another_leaves_both_ends() {
        let mut p = Project::default();
        let a = media(&mut p, "a", 10.0, F30);
        let b = media(&mut p, "b", 2.0, F30);
        p.place(a, 0);
        p.place(b, 100);
        assert_eq!(p.clips.iter().map(|c| (c.media, c.start, c.dur)).collect::<Vec<_>>(), [(a, 0, 100), (b, 100, 60), (a, 160, 140)]);
        assert_eq!(p.problem(), None);
    }
    #[test]
    fn timecode_matches_the_current_app() {
        let d = Fps { num: 30000, den: 1001 };
        assert_eq!(timecode(1799, d), "00:00:59;29");
        assert_eq!(timecode(1800, d), "00:01:00;02");
        assert_eq!(timecode(17982, d), "00:10:00;00");
        assert_eq!(timecode(3661 * 25 + 7, Fps { num: 25, den: 1 }), "01:01:01:07");
    }
    #[test]
    fn random_edits_leave_a_valid_timeline() {
        let mut seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64);
        let mut rnd = move |n: i64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as i64 % n.max(1)
        };
        for fps in [F30, Fps { num: 24000, den: 1001 }, Fps { num: 60000, den: 1001 }] {
            let mut h = History::default();
            let ids: Vec<u64> = h.edit("Import", |p| (0..4).map(|i| media(p, &format!("m{i}"), 0.7 + 3.3 * i as f64, fps)).collect());
            for step in 0..20_000 {
                let clip = |p: &Project, r: i64| p.clips.get(r as usize % p.clips.len().max(1)).map_or(0, |c| c.id);
                let (what, r, at) = (rnd(9), rnd(1 << 30), rnd(900) - 20);
                let before = serde_json::to_string(&h.now.clips).unwrap();
                match what {
                    0 => _ = h.edit("Place", |p| p.place(ids[r as usize % 4], at)),
                    1 | 2 => _ = h.edit("Split", |p| p.split(at)),
                    3 => _ = h.edit("Delete", |p| p.delete(clip(p, r), r % 2 == 0)),
                    4 => _ = h.edit("Move", |p| p.move_to(clip(p, r), at)),
                    5 => _ = h.edit("Trim", |p| p.trim_start(clip(p, r), at)),
                    6 => _ = h.edit("Trim", |p| p.trim_end(clip(p, r), at)),
                    7 => {
                        h.undo();
                        continue;
                    }
                    _ => {
                        h.redo();
                        continue;
                    }
                }
                if let Some(e) = h.now.problem() {
                    panic!("step {step}, edit {what}: {e}");
                }
                if step % 50 == 0 {
                    let after = serde_json::to_string(&h.now.clips).unwrap();
                    h.undo();
                    assert_eq!(serde_json::to_string(&h.now.clips).unwrap(), before);
                    h.redo();
                    assert_eq!(serde_json::to_string(&h.now.clips).unwrap(), after);
                }
            }
        }
    }
}
