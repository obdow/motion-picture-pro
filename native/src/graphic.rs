//! Graphics: compositions in which every clip is a layer of its own. Layers that follow each other or show through each other, and
//! graphics from files of their own that are used live in other projects.
use crate::compose::{M3, clip_matrix, inv3, mul, zoom};
use crate::model::*;
use crate::ops::Ids;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

// ---- where layers are ----------------------------------------------------------------
/// The layers that one follows, the nearest first.
pub fn above<'a>(s: &'a Sequence, c: &Clip) -> Vec<&'a Arc<Clip>> {
    let mut l: Vec<&Arc<Clip>> = vec![];
    let mut next = c.parent.as_ref();
    while let Some(p) = next.and_then(|p| s.clip(p)) {
        // A loop cannot be made in the app, but a damaged file may have one.
        if p.id == c.id || l.iter().any(|x| x.id == p.id) {
            break;
        }
        next = p.parent.as_ref();
        l.push(p);
    }
    l
}
/// What the layers above do to a layer at frame f of its own time: from pixels of the sequence to pixels of the sequence.
pub fn ground(s: &Sequence, c: &Clip, f: f64) -> M3 {
    let (w, h) = (s.width as f64, s.height as f64);
    let mut m = zoom(1.0, 1.0);
    for p in above(s, c) {
        let t = mul(clip_matrix(p, f + (c.start - p.start) as f64, w, h, w, h), zoom(1.0 / w, 1.0 / h));
        m = mul(t, m);
    }
    m
}
/// Where a layer stands: from the corners of its content (0 to 1) to pixels of the sequence.
pub fn stand(s: &Sequence, c: &Clip, f: f64, cw: f64, ch: f64) -> M3 {
    let m = clip_matrix(c, f, cw, ch, s.width as f64, s.height as f64);
    if c.parent.is_none() { m } else { mul(ground(s, c, f), m) }
}
/// Does it move by itself or with a layer that it follows?
pub fn moves(s: &Sequence, c: &Clip) -> bool {
    let own = |c: &Clip| {
        let t = &c.tf;
        [&t.x, &t.y, &t.scale, &t.rotation, &t.scale_x, &t.scale_y].iter().any(|p| p.animated())
    };
    own(c) || c.parent.is_some() && above(s, c).iter().any(|p| own(p))
}
/// How much larger the layers above make it.
pub fn grown(s: &Sequence, c: &Clip, f: f64) -> f64 {
    let size = |p: &Clip| {
        let (f, t) = (f + (c.start - p.start) as f64, &p.tf);
        (t.scale.at(f) / 100.0 * t.scale_x.at(f).abs().max(t.scale_y.at(f).abs()) / 100.0).abs()
    };
    if c.parent.is_none() { 1.0 } else { above(s, c).iter().map(|p| size(p)).product() }
}
/// Position, size and turn out of a matrix that only moves, scales and turns.
fn parts(m: &M3) -> (f64, f64, f64) {
    let (a, b, c, d) = (m[0] / m[8], m[3] / m[8], m[1] / m[8], m[4] / m[8]);
    (b.atan2(a).to_degrees(), a.hypot(b), c.hypot(d))
}
/// Changes a layer so that it looks the same after `m` was put in front of everything it does.
fn undo(c: &mut Clip, m: &M3, w: f64, h: f64) {
    let (turn, sx, sy) = parts(m);
    let tf = &mut c.tf;
    let (ax, ay) = (tf.anchor_x.num().unwrap_or(0.0), tf.anchor_y.num().unwrap_or(0.0));
    let (cx, cy) = (w / 2.0 + ax, h / 2.0 + ay);
    let at = |x: f64, y: f64| {
        let (x, y) = (x + cx, y + cy);
        let z = m[6] * x + m[7] * y + m[8];
        [(m[0] * x + m[1] * y + m[2]) / z - cx, (m[3] * x + m[4] * y + m[5]) / z - cy]
    };
    if tf.x.animated() || tf.y.animated() {
        tf.pair();
        let l: Vec<(f64, [f64; 2], [[f64; 2]; 2])> = tf.stops().into_iter().map(|t| (t, [tf.x.at(t), tf.y.at(t)], tf.handles(t))).collect();
        let bent = tf.x.keys().iter().any(|k| k.s.is_some());
        for (t, p, hs) in l {
            let q = at(p[0], p[1]);
            tf.move_stop(t, q);
            if bent {
                let n = hs.map(|d| {
                    let e = at(p[0] + d[0], p[1] + d[1]);
                    [e[0] - q[0], e[1] - q[1]]
                });
                tf.set_handles(t, Some(n));
            }
        }
    } else {
        let q = at(tf.x.at(0.0), tf.y.at(0.0));
        (tf.x, tf.y) = (q[0].into(), q[1].into());
    }
    let all = |p: &mut Param, f: &dyn Fn(f64) -> f64| match p {
        Param::Num(v) => *v = f(*v),
        _ => p.map_keys(|k| k.v = f(k.v)),
    };
    all(&mut tf.rotation, &|v| clean(v + turn));
    if (sx - sy).abs() < 1e-6 {
        all(&mut tf.scale, &|v| clean(v * sx));
    } else {
        all(&mut tf.scale_x, &|v| clean(v * sx));
        all(&mut tf.scale_y, &|v| clean(v * sy));
    }
    for p in [&mut tf.x, &mut tf.y] {
        all(p, &clean);
    }
}
fn clean(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
impl Sequence {
    /// May `child` follow `parent`? Not itself, and nothing that follows it.
    pub fn may_follow(&self, child: &Id, parent: &Id) -> bool {
        child != parent && self.clip(parent).is_some_and(|p| !above(self, p).iter().any(|x| x.id == *child))
    }
    /// Lets layers follow another one, or nothing. They stay where they are at frame `at`.
    pub fn follow(&mut self, ids: &Ids, parent: Option<&Id>, at: i64) {
        for id in ids {
            let Some(c) = self.clip(id).cloned() else { continue };
            if c.parent.as_ref() == parent || parent.is_some_and(|p| !self.may_follow(id, p)) {
                continue;
            }
            let f = (at - c.start) as f64;
            let old = ground(self, &c, f);
            let new = ground(self, &Clip { parent: parent.cloned(), ..(*c).clone() }, f);
            let m = mul(inv3(new), old);
            let (w, h) = (self.width as f64, self.height as f64);
            if let Some(c) = self.clip_mut(id) {
                c.parent = parent.cloned();
                if m.iter().all(|v| v.is_finite()) {
                    undo(c, &m, w, h);
                }
            }
        }
    }
    /// Lets go of layers that are about to disappear. What followed them stays where it is at frame `at`.
    pub fn release(&mut self, gone: &Ids, at: i64) {
        let l: Ids = self
            .clips()
            .filter(|c| !gone.contains(&c.id) && c.parent.as_ref().is_some_and(|p| gone.contains(p)))
            .map(|c| c.id.clone())
            .collect();
        self.follow(&l, None, at);
    }
    /// Gives copies the right company: where the original followed something that was copied too, the copy follows that copy.
    pub fn regroup(&mut self, copies: &HashMap<Id, Id>) {
        for new in copies.values() {
            if let Some(c) = self.clip_mut(new) {
                let to = |x: &mut Id| {
                    if let Some(n) = copies.get(x) {
                        *x = n.clone()
                    }
                };
                c.parent.iter_mut().for_each(to);
                c.window.iter_mut().for_each(|w| to(&mut w.layer));
            }
        }
    }
    /// Gives every shape of a layer a layer of its own, in the same place. Returns their names.
    pub fn split_shapes(&mut self, id: &Id) -> Vec<Id> {
        let Some(c) = self.clip(id).cloned() else { return vec![] };
        let Some(v) = c.vector.as_ref().filter(|v| v.parts.len() > 1) else { return vec![] };
        let Some(i) = self.tracks.iter().position(|t| t.get(id).is_some()) else { return vec![] };
        let still = [&c.tf.x, &c.tf.y, &c.tf.scale, &c.tf.scale_x, &c.tf.scale_y, &c.tf.rotation].iter().all(|p| !p.animated());
        let mut new = vec![];
        for p in &v.parts {
            let (mut n, mut p) = (Clip { name: p.name.clone(), ..c.copy() }, p.clone());
            if let (true, Some(Param::Num(x)), Some(Param::Num(y))) = (still, p.get("x").cloned(), p.get("y").cloned()) {
                // Its own middle becomes the middle of the layer, so that it turns and grows around that.
                let at = |p: &Param| p.at(0.0);
                let (sin, cos) = at(&c.tf.rotation).to_radians().sin_cos();
                let (x, y) = (x * at(&c.tf.scale) * at(&c.tf.scale_x) / 1e4, y * at(&c.tf.scale) * at(&c.tf.scale_y) / 1e4);
                n.tf.x = clean(at(&c.tf.x) + x * cos - y * sin).into();
                n.tf.y = clean(at(&c.tf.y) + x * sin + y * cos).into();
                p = p.with(&[("x", 0.0), ("y", 0.0)]);
            }
            n.vector = Some(Arc::new(crate::vector::Vector { parts: vec![p] }));
            new.push(n);
        }
        let out: Vec<Id> = new.iter().map(|n| n.id.clone()).collect();
        let old = self.tracks.remove(i);
        for (k, n) in new.into_iter().enumerate() {
            self.tracks.insert(i + k, Arc::new(Track { id: uid(), clips: vec![Arc::new(n)], transitions: vec![], ..(*old).clone() }));
        }
        // What followed the old layer follows the lowest new one.
        self.regroup_to(id, &out[0]);
        self.normalize_tracks();
        out
    }
    fn regroup_to(&mut self, old: &Id, new: &Id) {
        let l: Vec<Id> = self.clips().map(|c| c.id.clone()).collect();
        for i in l {
            let Some(c) = self.clip_mut(&i) else { continue };
            c.parent.iter_mut().filter(|p| *p == old).for_each(|p| *p = new.clone());
            c.window.iter_mut().filter(|w| w.layer == *old).for_each(|w| w.layer = new.clone());
        }
    }
    /// Keeps a graphic a graphic: one clip on every track, none without, and nothing that follows a layer that is gone.
    pub fn settle(&mut self) {
        if !self.graphic {
            return;
        }
        if self.tracks.iter().any(|t| t.clips.len() != 1 && t.kind != TrackKind::Caption) {
            let mut l = vec![];
            for t in std::mem::take(&mut self.tracks) {
                if t.kind == TrackKind::Caption || t.clips.len() == 1 {
                    l.push(t);
                    continue;
                }
                for (i, c) in t.clips.iter().enumerate() {
                    let mut n = Track { clips: vec![c.clone()], transitions: vec![], ..(*t).clone() };
                    if i > 0 {
                        n.id = uid();
                        n.solo = false;
                    }
                    l.push(Arc::new(n));
                }
            }
            self.tracks = l;
            self.normalize_tracks();
        }
        let have: HashSet<Id> = self.clips().map(|c| c.id.clone()).collect();
        let lost =
            |c: &Clip| c.parent.as_ref().is_some_and(|p| !have.contains(p)) || c.window.as_ref().is_some_and(|w| !have.contains(&w.layer));
        let bad: Ids = self.clips().filter(|c| lost(c)).map(|c| c.id.clone()).collect();
        for id in &bad {
            if let Some(c) = self.clip_mut(id) {
                c.parent = c.parent.take().filter(|p| have.contains(p));
                c.window = c.window.take().filter(|w| have.contains(&w.layer));
            }
        }
    }
    /// Moves layers in the stack: to just above the layer `over`, or to the bottom.
    pub fn restack(&mut self, ids: &Ids, over: Option<&Id>) {
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let own = |t: &Arc<Track>| t.kind == kind && t.clips.iter().any(|c| ids.contains(&c.id));
            if over.is_some_and(|o| ids.contains(o) || self.track_of(o).is_some_and(|t| t.kind != kind)) {
                continue;
            }
            let (moved, mut rest): (Vec<_>, Vec<_>) = self.tracks.drain(..).partition(own);
            let first = rest.iter().position(|t| t.kind == kind).unwrap_or(if kind == TrackKind::Video { 0 } else { rest.len() });
            let at = over.and_then(|o| rest.iter().position(|t| t.get(o).is_some())).map_or(first, |i| i + 1);
            rest.splice(at..at, moved);
            self.tracks = rest;
        }
        self.normalize_tracks();
    }
}

// ---- graphics from files --------------------------------------------------------------
/// Compositions that no other one uses. Those are the ones to put into a film.
pub fn finished(p: &Project) -> Vec<Id> {
    let used: HashSet<&Id> = p
        .sequences
        .values()
        .filter(|s| s.owner.is_none())
        .flat_map(|s| s.clips())
        .filter_map(|c| p.media_of(c)?.sequence_id.as_ref())
        .collect();
    let l: Vec<Id> = p.seq_order.iter().filter(|q| !used.contains(q)).cloned().collect();
    if l.is_empty() { vec![p.active.clone()] } else { l }
}
/// One composition of a file, with everything it needs, under names that cannot collide with others.
#[derive(Clone)]
pub struct Graft {
    pub seq: Id,
    pub sequences: Vec<Sequence>,
    pub media: Vec<Media>,
    pub luts: Vec<(Id, Arc<Lut>)>,
}
/// Takes a composition out of a project for the media entry `owner` of another one.
pub fn graft(p: &Project, seq: &Id, owner: &Id) -> Graft {
    let to = |id: &Id| -> Id { format!("{owner}.{id}").into() };
    let mut g = Graft { seq: to(seq), sequences: vec![], media: vec![], luts: vec![] };
    let (mut open, mut seen) = (vec![seq.clone()], HashSet::new());
    let mut files = HashSet::new();
    while let Some(id) = open.pop() {
        let Some(s) = p.sequences.get(&id).filter(|_| seen.insert(id.clone())) else { continue };
        let mut s = (**s).clone();
        (s.id, s.owner) = (to(&id), Some(owner.clone()));
        for t in &mut s.tracks {
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                let Some(m) = c.media_id.as_ref().and_then(|m| p.media.get(m)) else { continue };
                c.media_id = Some(to(&m.id));
                if files.insert(m.id.clone()) {
                    open.extend(m.sequence_id.clone());
                    g.media.push(Media {
                        id: to(&m.id),
                        owner: Some(owner.clone()),
                        sequence_id: m.sequence_id.as_ref().map(to),
                        ..(**m).clone()
                    });
                }
            }
        }
        g.sequences.push(s);
    }
    g.luts = p.luts.iter().map(|(k, l)| (k.clone(), l.clone())).collect();
    g
}
impl Project {
    /// Puts a composition from a file into this project, or renews it. The entry in the media panel has to exist.
    pub fn take_graphic(&mut self, owner: &Id, g: Graft) {
        self.drop_graphic(owner);
        for l in g.luts {
            self.luts.entry(l.0).or_insert(l.1);
        }
        if let Some(q) = g.sequences.iter().find(|s| s.id == g.seq)
            && let Some(m) = self.media.get_mut(owner)
        {
            let m = Arc::make_mut(m);
            (m.sequence_id, m.width, m.height) = (Some(g.seq), q.width as f64, q.height as f64);
            (m.duration, m.fps) = (q.duration() as f64 / q.fps.val(), q.fps);
            m.has_audio = q.tracks.iter().any(|t| t.kind == TrackKind::Audio && !t.clips.is_empty());
        }
        self.media.extend(g.media.into_iter().map(|m| (m.id.clone(), Arc::new(m))));
        self.sequences.extend(g.sequences.into_iter().map(|s| (s.id.clone(), Arc::new(s))));
    }
    /// Takes away what a graphic brought along.
    pub fn drop_graphic(&mut self, owner: &Id) {
        self.media.retain(|_, m| m.owner.as_ref() != Some(owner));
        self.sequences.retain(|_, s| s.owner.as_ref() != Some(owner));
    }
    /// Keeps every graphic in order after a change, and lets go of compositions whose file left the project.
    pub fn settle(&mut self) {
        for s in self.sequences.values_mut() {
            if s.graphic && s.owner.is_none() {
                let lost = |s: &Sequence| {
                    let of = |id: Option<&Id>| id.is_some_and(|p| s.clip(p).is_none());
                    s.clips().any(|c| of(c.parent.as_ref()) || of(c.window.as_ref().map(|w| &w.layer)))
                };
                if s.tracks.iter().any(|t| t.clips.len() != 1 && t.kind != TrackKind::Caption) || lost(s) {
                    Arc::make_mut(s).settle();
                }
            }
        }
        let gone: Vec<Id> = self
            .sequences
            .values()
            .filter_map(|s| s.owner.clone())
            .chain(self.media.values().filter_map(|m| m.owner.clone()))
            .filter(|o| !self.media.contains_key(o))
            .collect();
        gone.iter().for_each(|o| self.drop_graphic(o));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn layer(x: f64, y: f64) -> Clip {
        let mut c = Clip::new(ClipKind::Solid, 0, 100);
        (c.tf.x, c.tf.y) = (x.into(), y.into());
        c
    }
    fn comp(l: Vec<Clip>) -> Sequence {
        let mut s = Sequence::composition("C", 1920, 1080, Fps::default(), 5.0);
        for c in l {
            s.tracks.push(Arc::new(Track { clips: vec![Arc::new(c)], ..Track::new(TrackKind::Video, "") }));
        }
        s
    }
    fn corners(s: &Sequence, id: &Id, f: i64) -> Vec<[f64; 2]> {
        let c = s.clip(id).unwrap();
        let m = stand(s, c, (f - c.start) as f64, 1920.0, 1080.0);
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
            .iter()
            .map(|(x, y)| {
                let z = m[6] * x + m[7] * y + m[8];
                [(m[0] * x + m[1] * y + m[2]) / z, (m[3] * x + m[4] * y + m[5]) / z]
            })
            .collect()
    }
    fn near(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
        a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3)
    }
    #[test]
    fn a_layer_stays_in_place_when_it_starts_to_follow_another() {
        let (mut a, mut b) = (layer(200.0, -50.0), layer(-300.0, 120.0));
        a.tf.rotation.set_key(0.0, 0.0, Ease::Linear);
        a.tf.rotation.set_key(50.0, 90.0, Ease::Linear);
        a.tf.scale = 150.0.into();
        a.start = 10;
        (b.tf.rotation, b.tf.anchor_x) = (20.0.into(), 80.0.into());
        for (t, x, y) in [(0.0, 0.0, 0.0), (40.0, 400.0, 100.0), (80.0, 0.0, 300.0)] {
            b.tf.x.set_key(t, x, Ease::Linear);
            b.tf.y.set_key(t, y, Ease::Linear);
        }
        b.tf.smooth(40.0);
        let (ia, ib) = (a.id.clone(), b.id.clone());
        let mut s = comp(vec![a, b]);
        let before = corners(&s, &ib, 30);
        s.follow(&[ib.clone()].into(), Some(&ia), 30);
        assert_eq!(s.clip(&ib).unwrap().parent, Some(ia.clone()));
        assert!(near(&before, &corners(&s, &ib, 30)), "{before:?} {:?}", corners(&s, &ib, 30));
        // It follows: where the other one turns on, it is somewhere else than it would be alone.
        assert!(!near(&before, &corners(&s, &ib, 55)));
        assert!(!s.may_follow(&ia, &ib) && !s.may_follow(&ia, &ia));
        let now = corners(&s, &ib, 45);
        s.release(&[ia.clone()].into(), 45);
        assert!(s.clip(&ib).unwrap().parent.is_none() && near(&now, &corners(&s, &ib, 45)));
    }
    #[test]
    fn a_graphic_stays_a_graphic() {
        let (a, b) = (layer(0.0, 0.0), layer(1.0, 0.0));
        let (ia, ib) = (a.id.clone(), b.id.clone());
        let mut p = Project::with("T", comp(vec![a, b]));
        p.seq_mut().follow(&[ib.clone()].into(), Some(&ia), 0);
        // A cut makes two layers out of one.
        p.seq_mut().split(40, None);
        p.settle();
        assert_eq!(p.seq().tracks.len(), 4);
        assert!(p.seq().tracks.iter().all(|t| t.clips.len() == 1));
        p.seq_mut().remove(&[ia].into(), false);
        p.settle();
        assert_eq!(p.seq().tracks.len(), 3);
        assert!(p.seq().clips().all(|c| c.parent.is_none()));
        let top = p.seq().tracks[2].clips[0].id.clone();
        p.seq_mut().restack(&[top.clone()].into(), None);
        assert_eq!(p.seq().tracks[0].clips[0].id, top);
        p.seq_mut().restack(&[top.clone()].into(), Some(&ib));
        assert_eq!(
            p.seq().tracks.iter().position(|t| t.get(&top).is_some()),
            p.seq().tracks.iter().position(|t| t.get(&ib).is_some()).map(|i| i + 1)
        );
    }
    #[test]
    fn a_graphic_from_a_file_comes_with_everything_and_goes_again() {
        let mut g = Project::with("G", comp(vec![layer(0.0, 0.0), layer(5.0, 5.0)]));
        let ids: Ids = g.seq().clips().map(|c| c.id.clone()).collect();
        g.nest(&ids, "Inner");
        g.settle();
        let root = g.active.clone();
        assert_eq!(finished(&g), [root.clone()]);
        let mut p = Project::with("Film", Sequence::new("S", 1920, 1080, Fps::default(), 2, 1));
        let m = Media { id: "m".into(), path: "x.mgpro".into(), kind: MediaKind::Sequence, ..Default::default() };
        p.media.insert("m".into(), Arc::new(m));
        for _ in 0..2 {
            p.take_graphic(&"m".into(), graft(&g, &root, &"m".into()));
            p.settle();
        }
        assert_eq!((p.sequences.len(), p.media.len(), p.seq_order.len()), (3, 2, 1));
        let q = p.media["m"].sequence_id.clone().unwrap();
        assert!(p.sequences[&q].clips().all(|c| p.media_of(c).is_some_and(|m| p.sequences.contains_key(m.sequence_id.as_ref().unwrap()))));
        // Saved and read again, it stays hidden.
        let r = Project::from_json(&p.to_json()).unwrap();
        assert_eq!((r.sequences.len(), r.seq_order.len()), (3, 1));
        p.media.shift_remove("m");
        p.settle();
        assert_eq!((p.sequences.len(), p.media.len()), (1, 0));
    }
}
