//! Everything that can be done to a timeline. The rules are the ones of version 1.
use crate::model::*;
use crate::time::{FOREVER, speed_integral};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

pub type Ids = HashSet<Id>;

pub fn linked(s: &Sequence, ids: &Ids) -> Ids {
    let links: HashSet<&Id> = s.clips().filter(|c| ids.contains(&c.id)).filter_map(|c| c.link_id.as_ref()).collect();
    let mut out = ids.clone();
    out.extend(s.clips().filter(|c| c.link_id.as_ref().is_some_and(|l| links.contains(l))).map(|c| c.id.clone()));
    out
}
impl Clip {
    /// Every value that can have keyframes.
    /// Position, size and the other settings of the picture.
    pub fn tf_params(&self) -> [&Param; 15] {
        let t = &self.tf;
        [
            &t.x,
            &t.y,
            &t.scale,
            &t.scale_x,
            &t.scale_y,
            &t.rotation,
            &t.tilt_x,
            &t.tilt_y,
            &t.anchor_x,
            &t.anchor_y,
            &t.opacity,
            &t.crop_l,
            &t.crop_t,
            &t.crop_r,
            &t.crop_b,
        ]
    }
    pub fn params_mut(&mut self) -> Vec<&mut Param> {
        let t = &mut self.tf;
        let mut v = vec![
            &mut t.x,
            &mut t.y,
            &mut t.scale,
            &mut t.scale_x,
            &mut t.scale_y,
            &mut t.rotation,
            &mut t.tilt_x,
            &mut t.tilt_y,
            &mut t.anchor_x,
            &mut t.anchor_y,
            &mut t.opacity,
            &mut t.crop_l,
            &mut t.crop_t,
            &mut t.crop_r,
            &mut t.crop_b,
            &mut t.radius,
            &mut self.audio.gain,
            &mut self.audio.pan,
        ];
        if self.grade.as_ref().is_some_and(|g| g.nodes.iter().flat_map(|n| n.params()).any(|p| p.animated())) {
            v.extend(Arc::make_mut(self.grade.as_mut().unwrap()).nodes.iter_mut().flat_map(|n| n.params_mut()));
        }
        for e in &mut self.effects {
            v.extend(e.params.values_mut().filter_map(|x| if let Value::P(p) = x { Some(p) } else { None }));
        }
        v.extend(self.audio.fx.iter_mut().flat_map(|f| f.params.values_mut()));
        for m in &mut self.masks {
            v.extend([&mut m.x, &mut m.y, &mut m.w, &mut m.h, &mut m.rotation, &mut m.feather, &mut m.opacity]);
            v.extend(m.expand.as_mut());
            v.extend(m.radius.as_mut());
        }
        if self.vector.as_ref().is_some_and(|q| q.moves()) {
            v.extend(Arc::make_mut(self.vector.as_mut().unwrap()).parts.iter_mut().flat_map(|p| p.set.values_mut()));
        }
        v
    }
    fn map_times(&mut self, f: impl Fn(f64) -> f64) {
        for p in self.params_mut() {
            p.map_keys(|k| k.t = f(k.t));
        }
        for s in self.masks.iter_mut().filter_map(|m| m.shapes.as_mut()).flatten() {
            s.t = f(s.t);
        }
        if let Some(v) = self.vector.as_mut().filter(|v| v.parts.iter().any(|p| p.shapes.is_some())) {
            Arc::make_mut(v).parts.iter_mut().filter_map(|p| p.shapes.as_mut()).flatten().for_each(|s| s.t = f(s.t));
        }
    }
    /// Moves every keyframe by d frames.
    pub fn shift_keys(&mut self, d: i64) {
        if d != 0 {
            self.map_times(|t| t + d as f64);
            self.speed.map_keys(|k| k.t += d as f64);
        }
    }
    pub fn scale_keys(&mut self, r: f64) {
        self.map_times(|t| (t * r).round());
    }
    /// A copy with a name of its own.
    pub fn copy(&self) -> Clip {
        Clip { id: uid(), ..self.clone() }
    }
    /// Removes d frames from the start, or adds them when d is negative. Does not check limits.
    pub fn trim_head(&mut self, d: i64, fps: f64) {
        if d == 0 {
            return;
        }
        if !self.reverse {
            self.src_in += speed_integral(&self.speed, d as f64) / fps;
        }
        for w in self.words.iter_mut().flatten() {
            w.t0 -= d as f64 / fps;
            w.t1 -= d as f64 / fps;
        }
        self.shift_keys(-d);
        self.start += d;
        self.dur -= d;
        self.audio.fade_in = self.audio.fade_in.min(self.dur as f64);
    }
    pub fn trim_tail(&mut self, d: i64, fps: f64) {
        if d == 0 {
            return;
        }
        if self.reverse {
            let n = self.dur as f64;
            self.src_in += (speed_integral(&self.speed, n) - speed_integral(&self.speed, n - d as f64)) / fps;
        }
        self.dur -= d;
        self.audio.fade_out = self.audio.fade_out.min(self.dur as f64);
    }
    /// Cuts at frame f of the timeline and returns the right part.
    pub fn cut(&mut self, f: i64, fps: f64) -> Option<Clip> {
        if f <= self.start || f >= self.end() {
            return None;
        }
        let mut r = self.copy();
        r.trim_head(f - self.start, fps);
        r.audio.fade_in = 0.0;
        self.trim_tail(self.end() - f, fps);
        self.audio.fade_out = 0.0;
        if let (Some(l), Some(q)) = (&mut self.words, &mut r.words) {
            let cut = self.dur as f64 / fps;
            l.retain(|w| (w.t0 + w.t1) / 2.0 < cut);
            q.retain(|w| (w.t0 + w.t1) / 2.0 >= 0.0);
            self.sync_caption();
            r.sync_caption();
        }
        Some(r)
    }
    pub fn sync_caption(&mut self) {
        if self.kind == ClipKind::Caption
            && let (Some(t), Some(w)) = (&mut self.text, &self.words)
            && !w.is_empty()
        {
            t.text = w.iter().map(|w| w.w.as_str()).collect::<Vec<_>>().join(" ");
        }
    }
    /// Shortens a title, shape or caption around a removed range, instead of cutting it in two.
    fn squeeze(&mut self, a: i64, b: i64, fps: f64) {
        let (la, lb, d) = ((a - self.start) as f64, (b - self.start) as f64, b - a);
        for p in self.params_mut() {
            if let Param::Keys(k) = p {
                let q: Vec<Key> = k
                    .iter()
                    .filter(|x| x.t <= la || x.t >= lb)
                    .map(|x| if x.t >= lb { Key { t: x.t - d as f64, ..*x } } else { *x })
                    .collect();
                *p = if q.is_empty() { Param::Num(k.first().map_or(0.0, |k| k.v)) } else { Param::Keys(Arc::new(q)) };
            }
        }
        for s in self.masks.iter_mut().filter_map(|m| m.shapes.as_mut()) {
            let first = s.first().cloned();
            s.retain(|x| x.t <= la || x.t >= lb);
            s.iter_mut().filter(|x| x.t >= lb).for_each(|x| x.t -= d as f64);
            if s.is_empty() {
                s.extend(first);
            }
        }
        self.dur -= d;
        if let Some(l) = &mut self.words {
            let at = |w: &Word| (w.t0 + w.t1) / 2.0 * fps;
            l.retain(|w| at(w) < la || at(w) >= lb);
            for w in l.iter_mut().filter(|w| at(w) >= lb) {
                w.t0 -= d as f64 / fps;
                w.t1 -= d as f64 / fps;
            }
            self.sync_caption();
        }
    }
}
impl Primary {
    pub fn params(&self) -> [&Param; 12] {
        [
            &self.exposure,
            &self.contrast,
            &self.pivot,
            &self.temp,
            &self.tint,
            &self.saturation,
            &self.vibrance,
            &self.highlights,
            &self.shadows,
            &self.whites,
            &self.blacks,
            &self.hue,
        ]
    }
    pub fn params_mut(&mut self) -> [&mut Param; 12] {
        [
            &mut self.exposure,
            &mut self.contrast,
            &mut self.pivot,
            &mut self.temp,
            &mut self.tint,
            &mut self.saturation,
            &mut self.vibrance,
            &mut self.highlights,
            &mut self.shadows,
            &mut self.whites,
            &mut self.blacks,
            &mut self.hue,
        ]
    }
}

impl Track {
    pub fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
    pub fn at(&self, f: i64) -> Option<usize> {
        let i = self.clips.partition_point(|c| c.start <= f).checked_sub(1)?;
        (f < self.clips[i].end()).then_some(i)
    }
    pub fn clip_at(&self, f: i64) -> Option<&Arc<Clip>> {
        self.at(f).map(|i| &self.clips[i])
    }
    pub fn free(&self, a: i64, b: i64) -> bool {
        !self.clips.iter().any(|c| c.start < b && c.end() > a)
    }
    pub fn get(&self, id: &str) -> Option<&Arc<Clip>> {
        self.clips.iter().find(|c| &*c.id == id)
    }
    fn shift_from(&mut self, at: i64, d: i64) {
        if d != 0 {
            for c in self.clips.iter_mut().filter(|c| c.start >= at) {
                Arc::make_mut(c).start += d;
            }
        }
    }
    pub fn split(&mut self, f: i64, fps: f64, only: Option<&Ids>) -> Option<Id> {
        let i = self.at(f)?;
        if only.is_some_and(|o| !o.contains(&self.clips[i].id)) || self.clips[i].start == f {
            return None;
        }
        let r = Arc::make_mut(&mut self.clips[i]).cut(f, fps)?;
        let (old, new) = (self.clips[i].id.clone(), r.id.clone());
        self.clips.insert(i + 1, Arc::new(r));
        self.relink(&old, &new);
        Some(new)
    }
    /// The transition at the end of a clip that was cut now belongs to its right part.
    fn relink(&mut self, old: &Id, new: &Id) {
        for x in self.transitions.iter_mut().filter(|x| x.left.as_ref() == Some(old)) {
            x.left = Some(new.clone());
        }
    }
    /// Clears a range, and trims or splits whatever is there.
    pub fn carve(&mut self, a: i64, b: i64, fps: f64, keep: Option<&Ids>) {
        if b <= a || self.clips.iter().all(|c| c.end() <= a || c.start >= b || keep.is_some_and(|k| k.contains(&c.id))) {
            return;
        }
        let mut out = Vec::with_capacity(self.clips.len() + 1);
        for mut c in std::mem::take(&mut self.clips) {
            if keep.is_some_and(|k| k.contains(&c.id)) || c.end() <= a || c.start >= b {
                out.push(c);
            } else if c.start < a && c.end() > b {
                let m = Arc::make_mut(&mut c);
                let mut r = m.cut(b, fps).unwrap();
                m.trim_tail(m.end() - a, fps);
                r.link_id = r.link_id.map(|l| format!("{l}~").into());
                let (old, new) = (c.id.clone(), r.id.clone());
                self.relink(&old, &new);
                out.push(c);
                out.push(Arc::new(r));
            } else if c.start < a {
                let m = Arc::make_mut(&mut c);
                m.trim_tail(m.end() - a, fps);
                out.push(c);
            } else if c.end() > b {
                let m = Arc::make_mut(&mut c);
                m.trim_head(b - m.start, fps);
                out.push(c);
            }
        }
        self.clips = out;
        self.sort();
    }
    fn tidy(&mut self) {
        let clips = &self.clips;
        self.transitions.retain_mut(|x| {
            let get = |id: &Option<Id>| id.as_ref().map(|id| clips.iter().find(|c| c.id == *id));
            let (l, r) = (get(&x.left), get(&x.right));
            let cap = match (l, r) {
                (Some(None), _) | (_, Some(None)) | (None, None) => return false,
                (Some(Some(l)), Some(Some(r))) => {
                    if l.end() != r.start {
                        return false;
                    }
                    2 * l.dur.min(r.dur)
                }
                (Some(Some(c)), None) | (None, Some(Some(c))) => c.dur,
            };
            x.dur = x.dur.min(cap);
            x.dur >= 2
        });
    }
}

/// The tracks that may be edited.
fn open(s: &mut Sequence) -> impl Iterator<Item = &mut Track> {
    s.tracks.iter_mut().filter(|t| !t.locked).map(Arc::make_mut)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    In,
    Out,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trim {
    Normal,
    Ripple,
    Roll,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Insert,
    Overwrite,
    Top,
}
/// The video and the sound of one file, on their way to the timeline.
#[derive(Clone, Default, Debug)]
pub struct Pair {
    pub v: Option<Clip>,
    pub a: Option<Clip>,
}

impl Sequence {
    /// Drops transitions whose clips are gone or no longer touch, and shortens those that are too long.
    /// For another frame rate: everything stays at its moment, so the numbers of all frames change.
    pub fn stretch(&mut self, k: f64) {
        let r = |v: i64| (v as f64 * k).round() as i64;
        for t in &mut self.tracks {
            let t = Arc::make_mut(t);
            let mut end = 0;
            for c in &mut t.clips {
                let c = Arc::make_mut(c);
                let a = r(c.start).max(end);
                end = r(c.start + c.dur).max(a + 1);
                c.scale_keys(k);
                (c.start, c.dur) = (a, end - a);
                (c.audio.fade_in, c.audio.fade_out) = ((c.audio.fade_in * k).round(), (c.audio.fade_out * k).round());
            }
            t.transitions.iter_mut().for_each(|x| x.dur = r(x.dur).max(2));
        }
        self.markers.iter_mut().for_each(|m| m.t = r(m.t));
        (self.mark_in, self.mark_out) = (self.mark_in.map(r), self.mark_out.map(r));
        self.tidy();
    }
    pub fn tidy(&mut self) {
        for t in &mut self.tracks {
            if !t.transitions.is_empty() {
                Arc::make_mut(t).tidy();
            }
        }
    }
    /// Splits at f on every open track. The right parts of linked clips are linked with each other.
    pub fn split(&mut self, f: i64, only: Option<&Ids>) -> Vec<Id> {
        let fps = self.fps.val();
        let mut map: HashMap<Id, Id> = HashMap::new();
        let mut out = vec![];
        for t in open(self) {
            if let Some(id) = t.split(f, fps, only) {
                let c = t.clips.iter_mut().find(|c| c.id == id).unwrap();
                if let Some(l) = &c.link_id {
                    let new = map.entry(l.clone()).or_insert_with(uid).clone();
                    Arc::make_mut(c).link_id = Some(new);
                }
                out.push(id);
            }
        }
        out
    }
    pub fn insert_gap(&mut self, at: i64, len: i64) {
        let fps = self.fps.val();
        for t in open(self) {
            t.split(at, fps, None);
            t.shift_from(at, len);
        }
        self.markers.iter_mut().filter(|m| m.t >= at).for_each(|m| m.t += len);
        self.tidy();
    }
    /// Removes a range on every open track and closes the gap.
    pub fn extract(&mut self, a: i64, b: i64) {
        if b <= a {
            return;
        }
        let fps = self.fps.val();
        for t in open(self) {
            match t.clips.iter().position(|c| c.kind != ClipKind::Media && c.start < a && c.end() > b) {
                Some(i) => Arc::make_mut(&mut t.clips[i]).squeeze(a, b, fps),
                None => t.carve(a, b, fps, None),
            }
            t.shift_from(b, a - b);
        }
        self.markers.retain(|m| m.t < a || m.t >= b);
        self.markers.iter_mut().filter(|m| m.t >= b).for_each(|m| m.t -= b - a);
        self.heal_links();
        self.tidy();
    }
    pub fn extract_many(&mut self, ranges: &[(i64, i64)]) {
        let mut r = ranges.to_vec();
        r.sort_by_key(|x| -x.0);
        for (a, b) in r {
            self.extract(a, b);
        }
    }
    /// The right parts that `carve` made carry a mark in their link. Each group gets a link of its own.
    pub fn heal_links(&mut self) {
        let mut m: HashMap<Id, Id> = HashMap::new();
        for t in &mut self.tracks {
            if t.clips.iter().any(|c| c.link_id.as_ref().is_some_and(|l| l.ends_with('~'))) {
                for c in &mut Arc::make_mut(t).clips {
                    if let Some(l) = c.link_id.as_ref().filter(|l| l.ends_with('~')) {
                        let new = m.entry(l.clone()).or_insert_with(uid).clone();
                        Arc::make_mut(c).link_id = Some(new);
                    }
                }
            }
        }
    }
    pub fn lift(&mut self, a: i64, b: i64) {
        let fps = self.fps.val();
        open(self).for_each(|t| t.carve(a, b, fps, None));
        self.heal_links();
        self.tidy();
    }
    pub fn remove(&mut self, ids: &Ids, ripple: bool) {
        let mut spans: Vec<(i64, i64)> = vec![];
        for t in open(self) {
            t.clips.retain(|c| {
                let gone = ids.contains(&c.id);
                if gone {
                    spans.push((c.start, c.end()));
                }
                !gone
            });
        }
        if ripple {
            spans.sort();
            let mut merged: Vec<(i64, i64)> = vec![];
            for x in spans {
                match merged.last_mut() {
                    Some(l) if x.0 <= l.1 => l.1 = l.1.max(x.1),
                    _ => merged.push(x),
                }
            }
            for (a, b) in merged.into_iter().rev() {
                // When something else is still there, only the tracks that are empty at this place move up.
                let blocked = self.tracks.iter().any(|t| !t.locked && !t.free(a, b));
                for t in open(self) {
                    if !blocked || t.free(a, b) {
                        t.shift_from(b, a - b);
                    }
                }
                if !blocked {
                    self.markers.iter_mut().filter(|m| m.t >= b).for_each(|m| m.t -= b - a);
                }
            }
        }
        self.tidy();
    }
    pub fn close_gap(&mut self, track: &str, f: i64) {
        let Some(t) = self.track(track).filter(|t| !t.locked && t.at(f).is_none()) else { return };
        let a = t.clips.iter().filter(|c| c.end() <= f).map(|c| c.end()).max().unwrap_or(0);
        let Some(b) = t.clips.iter().filter(|c| c.start > f).map(|c| c.start).min().filter(|b| *b > a) else { return };
        let clear = self.tracks.iter().all(|x| x.locked || x.free(a, b));
        for x in open(self) {
            if clear || &*x.id == track {
                x.shift_from(b, a - b);
            }
        }
        self.tidy();
    }
    /// Slides the clip, which gets time from the neighbors it touches.
    /// Layers never stand in each other's way. Those with pictures may begin before the graphic does.
    fn move_layers(&mut self, ids: &Ids, dt: i64, copy: bool) -> Vec<Id> {
        let own = |t: &Track| !t.locked && t.clips.iter().any(|c| ids.contains(&c.id));
        let l: Vec<&Arc<Track>> = self.tracks.iter().filter(|t| own(t)).collect();
        let sound = l.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).map(|c| -c.start).max();
        let dt = dt.max(sound.unwrap_or(i64::MIN));
        // At least one frame stays inside.
        let dt = dt.max(l.iter().flat_map(|t| &t.clips).map(|c| 1 - c.end()).max().unwrap_or(0));
        let (mut out, mut names, mut links) = (vec![], HashMap::new(), HashMap::new());
        let mut i = 0;
        while i < self.tracks.len() {
            if !own(&self.tracks[i]) {
                i += 1;
                continue;
            }
            if !copy {
                for c in Arc::make_mut(&mut self.tracks[i]).clips.iter_mut().filter(|c| ids.contains(&c.id)) {
                    Arc::make_mut(c).start += dt;
                    out.push(c.id.clone());
                }
                i += 1;
                continue;
            }
            let mut t = (*self.tracks[i]).clone();
            (t.id, t.solo) = (uid(), false);
            t.clips.retain(|c| ids.contains(&c.id));
            for c in &mut t.clips {
                let mut n = c.copy();
                n.start += dt;
                n.link_id = n.link_id.map(|l| links.entry(l).or_insert_with(uid).clone());
                names.insert(c.id.clone(), n.id.clone());
                out.push(n.id.clone());
                *c = Arc::new(n);
            }
            self.tracks.insert(i + 1, Arc::new(t));
            i += 2;
        }
        self.regroup(&names);
        self.normalize_tracks();
        out
    }
    pub fn move_clips(&mut self, ids: &Ids, dt: i64, dv: i64, da: i64, copy: bool) -> Vec<Id> {
        if self.graphic {
            return self.move_layers(ids, dt, copy);
        }
        let fps = self.fps.val();
        let kind = |k: TrackKind, s: &Sequence| -> Vec<usize> { (0..s.tracks.len()).filter(|&i| s.tracks[i].kind == k).collect() };
        let items: Vec<(usize, Arc<Clip>)> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.locked)
            .flat_map(|(i, t)| t.clips.iter().filter(|c| ids.contains(&c.id)).map(move |c| (i, c.clone())))
            .collect();
        let Some(first) = items.iter().map(|x| x.1.start).min() else { return vec![] };
        let dt = dt.max(-first);
        let mut to: Vec<usize> = items.iter().map(|x| x.0).collect();
        for (k, d) in [(TrackKind::Video, dv), (TrackKind::Audio, da)] {
            let l = kind(k, self);
            let at = |i: usize| l.iter().position(|&x| x == i).unwrap() as i64;
            let mine: Vec<i64> = items.iter().filter(|x| self.tracks[x.0].kind == k).map(|x| at(x.0)).collect();
            let (Some(lo), Some(hi)) = (mine.iter().min(), mine.iter().max()) else { continue };
            let d = d.clamp(-lo, l.len() as i64 - 1 - hi);
            for (n, x) in items.iter().enumerate().filter(|(_, x)| self.tracks[x.0].kind == k) {
                let q = l[(at(x.0) + d) as usize];
                if !self.tracks[q].locked {
                    to[n] = q;
                }
            }
        }
        let mut links: HashMap<Id, Id> = HashMap::new();
        let mut placed: Vec<(Arc<Clip>, usize)> = vec![];
        for (n, (from, c)) in items.into_iter().enumerate() {
            let mut c = c;
            if copy {
                let mut x = c.copy();
                if let Some(l) = &x.link_id {
                    x.link_id = Some(links.entry(l.clone()).or_insert_with(uid).clone());
                }
                c = Arc::new(x);
            } else {
                let t = Arc::make_mut(&mut self.tracks[from]);
                t.clips.retain(|x| x.id != c.id);
                if from != to[n] {
                    t.transitions.retain(|x| x.left.as_ref() != Some(&c.id) && x.right.as_ref() != Some(&c.id));
                }
            }
            if dt != 0 {
                Arc::make_mut(&mut c).start += dt;
            }
            placed.push((c, to[n]));
        }
        let keep: Ids = placed.iter().map(|x| x.0.id.clone()).collect();
        for (c, t) in &placed {
            Arc::make_mut(&mut self.tracks[*t]).clips.push(c.clone());
        }
        for (c, t) in &placed {
            Arc::make_mut(&mut self.tracks[*t]).carve(c.start, c.end(), fps, Some(&keep));
        }
        open(self).for_each(|t| t.sort());
        self.heal_links();
        self.tidy();
        placed.into_iter().map(|x| x.0.id.clone()).collect()
    }
    /// Puts new clips on the timeline. A track is made when there is no room.
    pub fn place(&mut self, p: Pair, mode: Place, video: Option<&str>, audio: Option<&str>) -> Vec<Id> {
        let Some((at, len)) = p.v.as_ref().or(p.a.as_ref()).map(|c| (c.start, c.dur)) else { return vec![] };
        let fps = self.fps.val();
        if self.graphic {
            // Every new layer goes on top. Nothing is ever in its way.
            let mut out = vec![];
            for (kind, c) in [(TrackKind::Video, p.v), (TrackKind::Audio, p.a)] {
                let Some(c) = c else { continue };
                let t = self.add_track(kind);
                out.push(c.id.clone());
                self.track_mut(&t).unwrap().clips.push(Arc::new(c));
            }
            return out;
        }
        if mode == Place::Insert {
            self.insert_gap(at, len);
        }
        let mut out = vec![];
        for (kind, c, want) in [(TrackKind::Video, p.v, video), (TrackKind::Audio, p.a, audio)] {
            let Some(c) = c else { continue };
            let l: Vec<&Arc<Track>> = self.tracks.iter().filter(|t| t.kind == kind && !t.locked).collect();
            let i = want.and_then(|w| l.iter().position(|t| &*t.id == w)).or_else(|| l.iter().position(|t| t.target)).unwrap_or(0);
            let t = match mode {
                Place::Top => l.iter().skip(i).find(|t| t.free(at, at + len)),
                _ => l.get(i),
            };
            let id = match t {
                Some(t) => t.id.clone(),
                None => self.add_track(kind),
            };
            out.push(c.id.clone());
            let t = self.track_mut(&id).unwrap();
            t.carve(at, at + len, fps, None);
            t.clips.push(Arc::new(c));
            t.sort();
        }
        self.heal_links();
        self.tidy();
        out
    }
    pub fn add_track(&mut self, kind: TrackKind) -> Id {
        let t = Track::new(kind, "");
        let id = t.id.clone();
        self.tracks.push(Arc::new(t));
        self.normalize_tracks();
        id
    }
    /// Video tracks first, then sound, then captions, with numbers in order.
    pub fn normalize_tracks(&mut self) {
        let rank = |k| match k {
            TrackKind::Video => 0,
            TrackKind::Audio => 1,
            TrackKind::Caption => 2,
        };
        self.tracks.sort_by_key(|t| rank(t.kind));
        for (kind, l) in [(TrackKind::Video, 'V'), (TrackKind::Audio, 'A')] {
            for (i, t) in self.tracks.iter_mut().filter(|t| t.kind == kind).enumerate() {
                let auto =
                    t.name.is_empty() || t.name.strip_prefix(l).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                let name = format!("{l}{}", i + 1);
                if auto && t.name != name {
                    Arc::make_mut(t).name = name;
                }
            }
        }
    }
    pub fn add_transition(&mut self, track: &str, kind: &str, dur: i64, left: Option<Id>, right: Option<Id>) -> Option<Id> {
        let t = self.track_mut(track).filter(|t| !t.locked)?;
        t.transitions.retain(|x| {
            let same = x.left == left && x.right == right;
            let single =
                left.is_some() && right.is_some() && ((x.left == left && x.right.is_none()) || (x.right == right && x.left.is_none()));
            !(same || single)
        });
        let id = uid();
        t.transitions.push(Transition { id: id.clone(), kind: kind.into(), dur, left, right, params: Default::default() });
        t.tidy();
        t.transitions.iter().any(|x| x.id == id).then_some(id)
    }
    /// Places that a dragged edge sticks to.
    pub fn snap_points(&self, skip: &Ids, playhead: i64) -> Vec<i64> {
        let mut o: BTreeSet<i64> = [0, playhead].into();
        for c in self.clips().filter(|c| !skip.contains(&c.id)) {
            o.extend([c.start, c.end()]);
        }
        o.extend(self.markers.iter().map(|m| m.t));
        o.extend(self.mark_in);
        o.extend(self.mark_out);
        o.into_iter().collect()
    }
}

// ---- edits that depend on how long the files are -----------------------------------
/// How long each file is, in seconds, taken out of the project so that its open sequence can be edited meanwhile.
pub struct Limits(HashMap<Id, f64>);
impl Limits {
    pub fn of(p: &Project) -> Self {
        Limits(p.media.values().filter(|m| m.kind != MediaKind::Image).map(|m| (m.id.clone(), p.length(m))).collect())
    }
    fn source(&self, c: &Clip) -> Option<f64> {
        if c.kind != ClipKind::Media {
            return None;
        }
        self.0.get(c.media_id.as_ref()?).copied()
    }
    /// The longest the clip can get by dragging its end.
    pub fn max_dur(&self, c: &Clip, fps: f64) -> i64 {
        let Some(len) = self.source(c) else { return FOREVER };
        let n = c.speed.num();
        if c.reverse {
            return c.dur + (c.src_in * fps / n.unwrap_or(1.0).max(0.001) + 1e-6).floor().max(0.0) as i64;
        }
        if let Some(v) = n {
            return if v <= 0.0001 { FOREVER } else { (((len - c.src_in) * fps / v + 0.01).floor() as i64).max(1) };
        }
        let past = |n: i64| speed_integral(&c.speed, n as f64) / fps + c.src_in > len + 1e-6;
        let (mut lo, mut hi) = (1, 1);
        while !past(hi) && hi < 1_000_000 {
            hi *= 2;
        }
        while lo < hi {
            let m = (lo + hi + 1) / 2;
            if past(m) {
                hi = m - 1;
            } else {
                lo = m;
            }
        }
        lo
    }
    /// How many frames can be added at the start.
    pub fn head_room(&self, c: &Clip, fps: f64) -> i64 {
        let Some(len) = self.source(c) else { return FOREVER };
        let v = c.speed.num().unwrap_or(1.0);
        if v <= 0.0001 {
            return FOREVER;
        }
        let left = if c.reverse { len - c.src_in - c.source_span(fps) } else { c.src_in };
        (left * fps / v + 0.01).floor() as i64
    }
}
/// Keeps a change within a limit. Not changing anything is always allowed, so two limits can be applied one after the other.
fn within(v: i64, lo: i64, hi: i64) -> i64 {
    v.clamp(lo.min(0), hi.max(0))
}
impl Sequence {
    /// Drags one edge of a clip by up to `delta` frames, and returns by how many it moved.
    pub fn trim(&mut self, lim: &Limits, id: &str, edge: Edge, delta: i64, mode: Trim) -> i64 {
        let Some((ti, i)) = self.find(id).filter(|x| !self.tracks[x.0].locked) else { return 0 };
        let fps = self.fps.val();
        let t = Arc::make_mut(&mut self.tracks[ti]);
        let c = t.clips[i].clone();
        let prev = i.checked_sub(1).map(|k| t.clips[k].clone());
        let next = t.clips.get(i + 1).cloned();
        let edit = |t: &mut Track, i: usize| -> *mut Clip { Arc::make_mut(&mut t.clips[i]) };
        // SAFETY for the uses below: each pointer is used at once, before the track is touched again.
        let head = |t: &mut Track, i: usize, d: i64| unsafe { (*edit(t, i)).trim_head(d, fps) };
        let tail = |t: &mut Track, i: usize, d: i64| unsafe { (*edit(t, i)).trim_tail(d, fps) };
        let d;
        if edge == Edge::In {
            let far = if mode == Trim::Ripple { FOREVER } else { c.start };
            let mut x = within(delta, -lim.head_room(&c, fps).min(far), c.dur - 1);
            let touching = prev.as_ref().filter(|p| p.end() == c.start);
            if let (Trim::Roll, Some(p)) = (mode, touching) {
                x = within(x, -(p.dur - 1), lim.max_dur(p, fps) - p.dur);
                head(t, i, x);
                tail(t, i - 1, -x);
            } else if mode == Trim::Ripple {
                head(t, i, x);
                Arc::make_mut(&mut t.clips[i]).start = c.start;
                for y in t.clips.iter_mut().filter(|y| y.start > c.start) {
                    Arc::make_mut(y).start -= x;
                }
            } else {
                if let Some(p) = &prev {
                    x = within(x, p.end() - c.start, FOREVER);
                }
                head(t, i, x);
            }
            d = x;
        } else {
            let mut x = within(delta, -(c.dur - 1), lim.max_dur(&c, fps) - c.dur);
            let touching = next.as_ref().filter(|n| n.start == c.end());
            if let (Trim::Roll, Some(n)) = (mode, touching) {
                x = within(x, -lim.head_room(n, fps), n.dur - 1);
                tail(t, i, -x);
                head(t, i + 1, x);
            } else if mode == Trim::Ripple {
                tail(t, i, -x);
                for (_, y) in t.clips.iter_mut().enumerate().filter(|(k, y)| *k != i && y.start >= c.end()) {
                    Arc::make_mut(y).start += x;
                }
            } else {
                if let Some(n) = &next {
                    x = x.min(n.start - c.end());
                }
                tail(t, i, -x);
            }
            d = x;
        }
        self.tidy();
        d
    }
    /// Trims linked clips and moves everything after them along, where there is room.
    pub fn ripple_trim(&mut self, lim: &Limits, ids: &Ids, edge: Edge, delta: i64) -> i64 {
        let fps = self.fps.val();
        let items: Vec<(usize, Arc<Clip>)> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.locked)
            .flat_map(|(i, t)| t.clips.iter().filter(|c| ids.contains(&c.id)).map(move |c| (i, c.clone())))
            .collect();
        let Some(old_end) = items.iter().map(|x| x.1.end()).max() else { return 0 };
        let mut d = delta;
        for (_, c) in &items {
            d = match edge {
                Edge::In => within(d, -lim.head_room(c, fps), c.dur - 1),
                Edge::Out => within(d, -(c.dur - 1), lim.max_dur(c, fps) - c.dur),
            };
        }
        let change = if edge == Edge::In { -d } else { d };
        let own: HashSet<usize> = items.iter().map(|x| x.0).collect();
        for (ti, c) in &items {
            let t = Arc::make_mut(&mut self.tracks[*ti]);
            let i = t.clips.iter().position(|x| x.id == c.id).unwrap();
            // An earlier clip on the same track may have moved this one.
            let (start, stop) = (t.clips[i].start, t.clips[i].end());
            let x = Arc::make_mut(&mut t.clips[i]);
            if edge == Edge::In {
                x.trim_head(d, fps);
                x.start = start;
            } else {
                x.trim_tail(-d, fps);
            }
            for (_, y) in t.clips.iter_mut().enumerate().filter(|(k, y)| *k != i && y.start >= stop) {
                Arc::make_mut(y).start += change;
            }
        }
        for (i, t) in self.tracks.iter_mut().enumerate() {
            if t.locked || own.contains(&i) {
                continue;
            }
            let Some(first) = t.clips.iter().map(|c| c.start).find(|s| *s >= old_end) else { continue };
            let floor = t.clips.iter().filter(|c| c.start < old_end).map(|c| c.end()).max().unwrap_or(0);
            if first + change >= floor {
                Arc::make_mut(t).shift_from(old_end, change);
            }
        }
        self.markers.iter_mut().filter(|m| m.t >= old_end).for_each(|m| m.t += change);
        self.tidy();
        d
    }
    /// Shows another part of the file in the same place.
    pub fn slip(&mut self, lim: &Limits, id: &str, delta: i64) {
        let fps = self.fps.val();
        let Some(c) = self.clip_mut(id) else { return };
        let Some(len) = lim.source(c) else { return };
        let d = delta as f64 / fps * c.speed.num().unwrap_or(1.0);
        c.src_in = (c.src_in - d).min(len - c.source_span(fps)).max(0.0);
    }
    /// Moves a clip between its neighbors, which give and take the time.
    pub fn slide(&mut self, lim: &Limits, id: &str, delta: i64) {
        let fps = self.fps.val();
        let Some((ti, i)) = self.find(id).filter(|x| !self.tracks[x.0].locked) else { return };
        let t = Arc::make_mut(&mut self.tracks[ti]);
        let c = t.clips[i].clone();
        let a = i.checked_sub(1).map(|k| t.clips[k].clone());
        let b = t.clips.get(i + 1).cloned();
        let ta = a.as_ref().filter(|a| a.end() == c.start);
        let tb = b.as_ref().filter(|b| b.start == c.end());
        let mut lo = -ta.map_or_else(|| c.start - a.as_ref().map_or(0, |a| a.end()), |a| a.dur - 1);
        let mut hi = ta.map_or(FOREVER, |a| lim.max_dur(a, fps) - a.dur);
        if let Some(n) = tb {
            hi = hi.min(n.dur - 1);
            lo = lo.max(-lim.head_room(n, fps));
        } else if let Some(b) = &b {
            hi = hi.min(b.start - c.end());
        }
        let d = within(delta, lo, hi);
        if ta.is_some() {
            Arc::make_mut(&mut t.clips[i - 1]).trim_tail(-d, fps);
        }
        if tb.is_some() {
            Arc::make_mut(&mut t.clips[i + 1]).trim_head(d, fps);
        }
        Arc::make_mut(&mut t.clips[i]).start += d;
        self.tidy();
    }
    pub fn set_speed(&mut self, lim: &Limits, id: &str, speed: f64, ripple: bool) {
        let fps = self.fps.val();
        let Some((ti, i)) = self.find(id).filter(|x| !self.tracks[x.0].locked) else { return };
        let t = Arc::make_mut(&mut self.tracks[ti]);
        let speed = speed.clamp(0.05, 100.0);
        let next = t.clips.get(i + 1).map(|n| n.start);
        let c = Arc::make_mut(&mut t.clips[i]);
        let old_end = c.end();
        let left = lim.source(c).map_or(FOREVER, |len| ((len - c.src_in) * fps / speed + 0.01) as i64);
        let nd = ((c.source_span(fps) * fps / speed).round() as i64).min(left).max(1);
        c.scale_keys(nd as f64 / c.dur as f64);
        c.speed = Param::Num(speed);
        c.dur = nd;
        let d = c.end() - old_end;
        if ripple {
            t.clips[i + 1..].iter_mut().for_each(|x| Arc::make_mut(x).start += d);
        } else if let Some(n) = next.filter(|n| c.end() > *n) {
            c.dur = n - c.start;
        }
        self.tidy();
    }
}
pub const RAMPS: [(&str, &str, &[(f64, f64)]); 6] = [
    ("hero", "Hero moment", &[(0.0, 1.0), (0.3, 1.0), (0.42, 0.35), (0.62, 0.35), (0.75, 1.6), (1.0, 1.6)]),
    ("bullet", "Bullet time", &[(0.0, 2.5), (0.35, 2.5), (0.45, 0.25), (0.65, 0.25), (0.75, 2.5), (1.0, 2.5)]),
    ("montage", "Montage", &[(0.0, 0.7), (0.25, 3.0), (0.5, 0.7), (0.75, 3.0), (1.0, 0.7)]),
    ("jump", "Jump", &[(0.0, 0.6), (0.4, 0.6), (0.5, 4.0), (0.6, 0.6), (1.0, 0.6)]),
    ("flashIn", "Fast start", &[(0.0, 4.0), (0.4, 1.0), (1.0, 1.0)]),
    ("flashOut", "Fast finish", &[(0.0, 1.0), (0.6, 1.0), (1.0, 4.0)]),
];
impl Clip {
    /// Turns the speed into a ramp that can be edited.
    pub fn ramp(&mut self, name: &str) {
        if let Some(r) = RAMPS.iter().find(|r| r.0 == name) {
            let n = self.dur as f64;
            self.speed =
                Param::Keys(Arc::new(r.2.iter().map(|(t, v)| Key { t: (t * n).round(), v: *v, e: Ease::Ease, s: None }).collect()));
        }
    }
}

impl Project {
    pub fn clips_from(&self, m: &Media, at: i64, range: Option<(f64, f64)>) -> Pair {
        let fps = self.seq().fps.val();
        let (a, b) = range.unwrap_or_else(|| (m.mark_in.unwrap_or(0.0), m.mark_out.unwrap_or_else(|| self.length(m))));
        let image = m.kind == MediaKind::Image;
        let dur = if image { (5.0 * fps).round() as i64 } else { (((b - a) * fps).round() as i64).max(1) };
        let nested = matches!(m.kind, MediaKind::Sequence | MediaKind::Multicam);
        // A graphic without sound leaves nothing behind on the sound tracks.
        let silent = m.sequence_id.as_ref().and_then(|q| self.sequences.get(q)).is_some_and(|q| q.graphic && !self.sounds(q, 0));
        let (vis, aud) = (m.kind != MediaKind::Audio, (m.has_audio || nested) && !silent);
        let link = (vis && aud).then(uid);
        let make = || Clip {
            media_id: Some(m.id.clone()),
            name: m.name.clone(),
            src_in: if image { 0.0 } else { a },
            link_id: link.clone(),
            angle: (m.kind == MediaKind::Multicam).then_some(0),
            ..Clip::new(ClipKind::Media, at, dur)
        };
        Pair { v: vis.then(make), a: aud.then(make) }
    }
    /// Is there any sound in it?
    fn sounds(&self, s: &Sequence, depth: u32) -> bool {
        let of = |c: &Clip| {
            let Some(m) = self.media_of(c) else { return false };
            match m.sequence_id.as_ref().and_then(|q| self.sequences.get(q)) {
                Some(q) => depth < 8 && self.sounds(q, depth + 1),
                None => m.has_audio,
            }
        };
        s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).any(|c| of(c))
    }
    /// Moves clips into a sequence of their own and leaves one clip in their place.
    pub fn nest(&mut self, ids: &Ids, name: &str) -> Option<Id> {
        let s = self.seq().clone();
        let own = |t: &Track| !t.locked && t.clips.iter().any(|c| ids.contains(&c.id));
        let items: Vec<&Arc<Clip>> = s.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id)).collect();
        let a = items.iter().map(|c| c.start).min()?;
        let b = items.iter().map(|c| c.end()).max()?;
        let of = |k| s.tracks.iter().find(|t| t.kind == k && own(t)).map(|t| t.id.clone());
        let (vt, at) = (of(TrackKind::Video), of(TrackKind::Audio));
        // A composition inside of another one is as long as that one, so the layers keep their times.
        let (a, b) = if s.graphic { (0, s.duration()) } else { (a, b) };
        // The new layer takes the place of the highest one that goes.
        let under = s.tracks.iter().rposition(|t| t.kind == TrackKind::Video && own(t)).and_then(|i| {
            s.tracks[..i].iter().rev().find(|t| t.kind == TrackKind::Video && !own(t)).and_then(|t| Some(t.clips.first()?.id.clone()))
        });
        if s.graphic {
            self.seq_mut().release(ids, a);
        }
        let mut q = Sequence {
            id: uid(),
            name: name.into(),
            markers: vec![],
            mark_in: None,
            mark_out: None,
            master_fx: vec![],
            master_gain: 0.0,
            ..(*s).clone()
        };
        q.tracks.retain(|t| own(t));
        for t in &mut q.tracks {
            let t = Arc::make_mut(t);
            t.clips.retain(|c| ids.contains(&c.id));
            t.clips.iter_mut().for_each(|c| Arc::make_mut(c).start -= a);
            let has = |x: &Option<Id>| x.as_ref().is_none_or(|x| t.clips.iter().any(|c| c.id == *x));
            t.transitions.retain(|x| has(&x.left) && has(&x.right));
            t.id = uid();
            t.solo = false;
            t.duck.on = false;
        }
        if !q.tracks.iter().any(|t| t.kind == TrackKind::Video) {
            q.tracks.insert(0, Arc::new(Track::new(TrackKind::Video, "V1")));
        }
        q.normalize_tracks();
        let m = Media::of_sequence(&q, false);
        let id = q.id.clone();
        self.seq_order.push(id.clone());
        self.sequences.insert(id.clone(), Arc::new(q));
        self.media.insert(m.id.clone(), Arc::new(m.clone()));
        let mut pair = self.clips_from(&m, a, Some((0.0, (b - a) as f64 / s.fps.val())));
        pair.v = pair.v.filter(|_| vt.is_some());
        pair.a = pair.a.filter(|_| at.is_some());
        let s = self.seq_mut();
        s.remove(ids, false);
        let new = s.place(pair, Place::Overwrite, vt.as_deref(), at.as_deref());
        if s.graphic {
            s.restack(&new.into_iter().collect(), under.as_ref());
        }
        Some(id)
    }
    /// Would putting sequence `child` into `target` make a loop?
    pub fn contains(&self, child: &str, target: &str) -> bool {
        fn go(p: &Project, child: &str, target: &str, depth: u32) -> bool {
            if child == target || depth > 12 {
                return true;
            }
            p.sequences.get(child).is_some_and(|s| {
                s.clips().any(|c| p.media_of(c).and_then(|m| m.sequence_id.as_ref()).is_some_and(|q| go(p, q, target, depth + 1)))
            })
        }
        go(self, child, target, 0)
    }
}
impl Media {
    /// A sequence as something that can be put on a timeline.
    pub fn of_sequence(q: &Sequence, multicam: bool) -> Media {
        Media {
            id: uid(),
            name: q.name.clone(),
            kind: if multicam { MediaKind::Multicam } else { MediaKind::Sequence },
            duration: q.duration() as f64 / q.fps.val(),
            width: q.width as f64,
            height: q.height as f64,
            fps: q.fps,
            bit_depth: 8.0,
            has_alpha: true,
            has_audio: true,
            channels: 2.0,
            audio_streams: 1.0,
            sequence_id: Some(q.id.clone()),
            input_transform: InputTransform::None,
            angles: multicam.then(|| q.tracks.iter().filter(|t| t.kind == TrackKind::Video).map(|t| t.name.clone()).collect()),
            ..Default::default()
        }
    }
}
/// The same edit in another shape, for example upright.
pub fn reframe(s: &Sequence, w: u32, h: u32, name: &str) -> Sequence {
    let mut n = Sequence { id: uid(), name: name.into(), width: w, height: h, ..s.clone() };
    let mut map: HashMap<Id, Id> = HashMap::new();
    let mut re = |x: &Id| map.entry(x.clone()).or_insert_with(uid).clone();
    let k = w.min(h) as f64 / s.width.min(s.height) as f64;
    let (rx, ry) = (w as f64 / s.width as f64, h as f64 / s.height as f64);
    let scale = |p: &mut Param, r: f64| match p {
        Param::Num(v) => *v *= r,
        Param::Keys(_) => p.map_keys(|k| {
            k.v *= r;
            k.s = k.s.map(|s| s.map(|x| x * r));
        }),
    };
    for t in &mut n.tracks {
        let t = Arc::make_mut(t);
        t.id = re(&t.id);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            c.id = re(&c.id);
            c.link_id = c.link_id.as_ref().map(&mut re);
            if c.kind == ClipKind::Media && c.fit == Fit::Fit {
                c.fit = Fit::Fill;
            }
            if let Some(x) = &mut c.text {
                x.scale(k);
            }
            scale(&mut c.tf.x, rx);
            scale(&mut c.tf.y, ry);
        }
        for x in &mut t.transitions {
            x.id = uid();
            x.left = x.left.as_ref().map(&mut re);
            x.right = x.right.as_ref().map(&mut re);
        }
    }
    for t in &mut n.tracks {
        if !t.duck.source.is_empty() {
            let to = re(&t.duck.source);
            Arc::make_mut(t).duck.source = to;
        }
    }
    n
}

#[cfg(test)]
pub mod tests {
    use super::*;
    struct Dice(u64);
    impl Dice {
        fn unit(&mut self) -> f64 {
            self.0 = self.0 * 16807 % 2147483647;
            self.0 as f64 / 2147483647.0
        }
        fn int(&mut self, a: i64, b: i64) -> i64 {
            a + (self.unit() * (b - a + 1) as f64) as i64
        }
        fn pick<T: Clone>(&mut self, l: &[T]) -> T {
            l[self.int(0, l.len() as i64 - 1) as usize].clone()
        }
    }
    pub fn media(id: &str, d: f64, kind: MediaKind) -> Arc<Media> {
        Arc::new(Media {
            id: id.into(),
            name: id.into(),
            kind,
            duration: d,
            width: 1920.0,
            height: 1080.0,
            has_audio: true,
            ..Default::default()
        })
    }
    fn check(p: &Project, tag: &str) {
        let s = p.seq();
        let mut ids = HashSet::new();
        for t in &s.tracks {
            let mut e = 0;
            for c in &t.clips {
                assert!(ids.insert(c.id.clone()), "{tag}: the same clip twice");
                assert!(c.dur > 0 && c.dur < 1_000_000, "{tag}: length {}", c.dur);
                assert!(c.start >= e, "{tag}: clips overlap on {}", t.name);
                e = c.end();
                if let Some(m) = p.media_of(c) {
                    let f = s.fps.val();
                    assert!(c.src_in > -0.04, "{tag}: starts before the file");
                    assert!(c.src_in + c.source_span(f) < m.duration + 0.2, "{tag}: goes past the end of the file");
                }
            }
            for x in &t.transitions {
                let l = x.left.as_ref().map(|i| t.get(i).expect(tag));
                let r = x.right.as_ref().map(|i| t.get(i).expect(tag));
                if let (Some(l), Some(r)) = (l, r) {
                    assert_eq!(l.end(), r.start, "{tag}");
                }
            }
        }
    }
    fn storm(seed: u64) {
        let mut r = Dice(seed);
        for run in 0..60 {
            let mut p = Project::new("x");
            if run % 3 == 1 {
                p.seq_mut().fps = Fps { num: 30000, den: 1001 };
            }
            for m in [media("a", 20.0, MediaKind::Video), media("b", 7.3, MediaKind::Video), media("m", 40.0, MediaKind::Audio)] {
                p.media.insert(m.id.clone(), m);
            }
            for step in 0..200 {
                let lim = Limits::of(&p);
                let all: Vec<Id> = p.seq().clips().map(|c| c.id.clone()).collect();
                let c = if all.is_empty() { None } else { Some(r.pick(&all)) };
                let l = c.as_ref().map(|c| linked(p.seq(), &[c.clone()].into())).unwrap_or_default();
                let op = r.int(0, 18);
                let before = p.clone();
                match (op, &c) {
                    (0 | 1, _) => {
                        let m = p.media[&*r.pick(&["a", "b", "m"])].clone();
                        let a = r.unit() * 3.0;
                        let pair = p.clips_from(&m, r.int(0, 900), Some((a, a + 0.5 + r.unit() * 3.5)));
                        p.seq_mut().place(pair, r.pick(&[Place::Insert, Place::Overwrite, Place::Top]), None, None);
                    }
                    (2, _) => _ = p.seq_mut().split(r.int(0, 900), None),
                    (3, Some(c)) => _ = p.seq_mut().trim(&lim, c, Edge::In, r.int(-90, 90), r.pick(&[Trim::Normal, Trim::Roll])),
                    (4, Some(c)) => _ = p.seq_mut().trim(&lim, c, Edge::Out, r.int(-90, 90), r.pick(&[Trim::Normal, Trim::Roll])),
                    (5, Some(_)) => _ = p.seq_mut().ripple_trim(&lim, &l, r.pick(&[Edge::In, Edge::Out]), r.int(-60, 60)),
                    (6, Some(_)) => {
                        let copy = r.unit() < 0.2;
                        p.seq_mut().move_clips(&l, r.int(-200, 200), r.int(-2, 2), r.int(-2, 2), copy);
                    }
                    (7, Some(c)) => p.seq_mut().slip(&lim, c, r.int(-90, 90)),
                    (8, Some(c)) => p.seq_mut().slide(&lim, c, r.int(-60, 60)),
                    (9, Some(_)) => p.seq_mut().remove(&l, r.unit() < 0.5),
                    (10, _) => {
                        let a = r.int(0, 800);
                        p.seq_mut().extract(a, a + r.int(1, 60));
                    }
                    (11, Some(_)) => {
                        for id in &l {
                            if p.seq().clip(id).unwrap().kind == ClipKind::Media {
                                p.seq_mut().set_speed(&lim, id, 0.3 + r.unit() * 2.5, r.unit() < 0.5);
                            }
                        }
                    }
                    (12, Some(c)) => {
                        let (ti, i) = p.seq().find(c).unwrap();
                        let t = p.seq().tracks[ti].clone();
                        let next = t.clips.get(i + 1).filter(|n| n.start == t.clips[i].end()).map(|n| n.id.clone());
                        p.seq_mut().add_transition(&t.id, "dissolve", r.int(4, 60), Some(c.clone()), next);
                    }
                    (13, _) => {
                        let a = r.int(0, 800);
                        p.seq_mut().lift(a, a + 40);
                    }
                    (14, Some(c)) => {
                        let id = p.seq().tracks[p.seq().find(c).unwrap().0].id.clone();
                        p.seq_mut().close_gap(&id, r.int(0, 900));
                    }
                    (15, _) => {
                        let v = Clip { text: Some(TextProps::default()), ..Clip::new(ClipKind::Text, r.int(0, 900), 90) };
                        p.seq_mut().place(Pair { v: Some(v), a: None }, Place::Top, None, None);
                    }
                    (16, Some(c)) => {
                        let c = p.seq_mut().clip_mut(c).unwrap();
                        c.reverse = c.kind == ClipKind::Media && !c.reverse;
                    }
                    (17, _) => p.seq_mut().insert_gap(r.int(0, 800), r.int(1, 50)),
                    (18, Some(_)) if r.unit() < 0.1 && all.len() > 3 => _ = p.nest(&l, "N"),
                    _ => {}
                }
                check(&p, &format!("run {run}, step {step}, edit {op}"));
                // The undo history shares its parts with the project, so an edit must never reach back.
                if step % 20 == 0 {
                    check(&before, "history");
                }
            }
            let q = Project::from_json(&p.to_json()).unwrap();
            assert!(q == p, "a saved project reads back the same");
        }
    }
    #[test]
    fn every_timeline_stays_valid() {
        std::thread::scope(|s| {
            for seed in 1..=8 {
                s.spawn(move || storm(seed * 7919));
            }
        });
    }
    #[test]
    fn a_split_never_changes_the_picture() {
        let k = |t, v| Key { t, v, e: Ease::Ease, s: None };
        let ramp = Param::Keys(Arc::new(vec![k(0.0, 1.0), k(60.0, 3.0), k(120.0, 0.5)]));
        for speed in [1.0.into(), 0.5.into(), 2.0.into(), ramp] {
            for reverse in [false, true] {
                let mut c = Clip { src_in: 2.0, speed: speed.clone(), reverse, ..Clip::new(ClipKind::Media, 10, 120) };
                let want: Vec<f64> = (0..120).map(|i| c.source_time(i as f64, 30.0)).collect();
                let r = c.cut(55, 30.0).unwrap();
                for (i, w) in want.iter().enumerate() {
                    let g = if i < 45 { c.source_time(i as f64, 30.0) } else { r.source_time(i as f64 - 45.0, 30.0) };
                    assert!((g - w).abs() < 0.02, "{speed:?} {reverse} {i}");
                }
            }
        }
    }
    #[test]
    fn trimming_keeps_keyframes_on_the_picture() {
        let mut c = Clip::new(ClipKind::Text, 0, 100);
        c.tf.x.set_key(10.0, 5.0, Ease::Ease);
        c.tf.x.set_key(50.0, 80.0, Ease::Ease);
        let v = c.tf.x.at(40.0);
        c.trim_head(20, 30.0);
        assert!((c.tf.x.at(20.0) - v).abs() < 1e-6);
    }
    #[test]
    fn titles_get_shorter_and_nesting_is_not_circular() {
        let mut p = Project::new("x");
        let v = Clip { text: Some(TextProps::default()), ..Clip::new(ClipKind::Text, 0, 100) };
        p.seq_mut().place(Pair { v: Some(v), a: None }, Place::Top, None, None);
        p.seq_mut().extract(40, 60);
        assert_eq!(p.seq().tracks[0].clips.iter().map(|c| c.dur).collect::<Vec<_>>(), [80]);
        let m = media("a", 10.0, MediaKind::Video);
        p.media.insert(m.id.clone(), m.clone());
        let pair = p.clips_from(&m, 200, None);
        let ids: Ids = p.seq_mut().place(pair, Place::Overwrite, None, None).into_iter().collect();
        let outer = p.active.clone();
        let q = p.nest(&ids, "N").unwrap();
        assert_eq!(p.sequences[&q].tracks[0].clips[0].start, 0);
        assert!(p.contains(&outer, &q) && !p.contains(&q, &outer));
    }
    #[test]
    fn a_project_of_version_1_1_opens() {
        let p = Project::from_json(include_str!("../../tests/media/samples/from-1.1/old project.rwproj")).unwrap();
        let m = p.media.values().next().unwrap();
        assert_eq!(m.mattes.as_ref().unwrap().len(), 1);
        assert!(p.seq().clips().count() >= 1);
        assert!(Project::from_json("{}").is_err());
    }
}
