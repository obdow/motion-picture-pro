//! Everything the menus, buttons and shortcuts can do.
use crate::anim::{self, Dot, Spot, Way};
use crate::app::{App, Dialog, Focus, Tab, Tool, Workspace};
use crate::library::short;
use crate::looks;
use crate::model::*;
use crate::ops::*;
use crate::prefs::{self, Saved};
use crate::suite;
use crate::ui::desk::Panel;
use crate::ui::draw::Draw;
use crate::ui::kit::Path as Setting;
use crate::ui::layers::Reveal;
use crate::ui::nodes::Join;
use crate::work::Ask as _;
use crate::work::Task;
use eframe::egui::{self, Key as K};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Clips that were copied, with the kind and number of their track.
#[derive(Clone)]
pub struct Copied {
    clips: Vec<(Arc<Clip>, TrackKind, usize)>,
    at: i64,
}
/// Which settings "Paste attributes" takes over.
#[derive(Clone, Copy, Default)]
pub struct Attrs {
    pub motion: bool,
    pub opacity: bool,
    pub effects: bool,
    pub grade: bool,
    pub masks: bool,
    pub audio: bool,
}

impl App {
    // ---- small helpers -------------------------------------------------------------
    pub fn seq(&self) -> &Arc<Sequence> {
        self.doc.p.seq()
    }
    pub fn fps(&self) -> f64 {
        self.seq().fps.val()
    }
    pub fn playhead(&self) -> i64 {
        self.program.frame()
    }
    pub fn sel(&self) -> Ids {
        self.ui.sel.iter().cloned().collect()
    }
    pub fn set_sel(&mut self, l: impl IntoIterator<Item = Id>) {
        self.ui.sel = l.into_iter().collect();
        self.ui.sel_trans = None;
        self.ui.keys.clear();
        self.ui.draw.part = None;
        (self.ui.typing, self.ui.letters) = (None, None);
    }
    /// Selects clips together with the sound or picture that belongs to them.
    pub fn pick(&mut self, l: impl IntoIterator<Item = Id>) {
        let l: Vec<Id> = l.into_iter().collect();
        if !self.ui.link_sel {
            return self.set_sel(l);
        }
        let own: Ids = l.iter().cloned().collect();
        let all = linked(self.seq(), &own);
        let mut out = l;
        let more: Vec<Id> = self.seq().clips().map(|c| c.id.clone()).filter(|i| all.contains(i) && !own.contains(i)).collect();
        out.extend(more);
        self.set_sel(out);
    }
    /// The first selected clip, or the first one of a kind.
    pub fn first(&self, kind: Option<TrackKind>) -> Option<Arc<Clip>> {
        self.chosen(kind).into_iter().next().cloned()
    }
    pub fn sel_of(&self, kind: TrackKind) -> Vec<Id> {
        self.chosen(Some(kind)).into_iter().map(|c| c.id.clone()).collect()
    }
    /// The selected clips, in the order they were selected. Quick also with thousands of them.
    fn chosen(&self, kind: Option<TrackKind>) -> Vec<&Arc<Clip>> {
        if self.ui.sel.is_empty() {
            return vec![];
        }
        let at: std::collections::HashMap<&Id, usize> = self.ui.sel.iter().enumerate().map(|(i, x)| (x, i)).collect();
        let l = self.seq().tracks.iter().filter(|t| kind.is_none_or(|k| t.kind == k)).flat_map(|t| &t.clips);
        let mut l: Vec<_> = l.filter_map(|c| Some((*at.get(&c.id)?, c))).collect();
        l.sort_by_key(|x| x.0);
        l.into_iter().map(|x| x.1).collect()
    }
    pub fn edit_seq<R>(&mut self, label: &str, f: impl FnOnce(&mut Sequence) -> R) -> R {
        self.doc.edit(label, false, |p| f(p.seq_mut()))
    }
    /// Like `edit_seq`, but quick changes of the same kind become one step.
    pub fn tune_seq<R>(&mut self, label: &str, f: impl FnOnce(&mut Sequence) -> R) -> R {
        self.doc.edit(label, true, |p| f(p.seq_mut()))
    }
    pub fn patch(&mut self, label: &str, ids: &[Id], merge: bool, mut f: impl FnMut(&mut Clip)) {
        self.doc.edit(label, merge, |p| {
            p.seq_mut().each_mut(&ids.iter().cloned().collect(), &mut f);
        });
    }
    /// Changes all selected clips. Quick changes become one step.
    pub fn tune(&mut self, label: &str, f: impl FnMut(&mut Clip)) {
        let ids = self.ui.sel.clone();
        self.patch(label, &ids, true, f);
    }
    pub fn tune_kind(&mut self, label: &str, kind: TrackKind, f: impl FnMut(&mut Clip)) {
        let ids = self.sel_of(kind);
        self.patch(label, &ids, true, f);
    }

    // ---- playback ------------------------------------------------------------------
    /// The monitor that the keys work on.
    fn on_source(&self) -> bool {
        self.ui.focus == Focus::Source && self.source.is_some() && self.seen(Panel::Source)
    }
    pub fn seek(&mut self, f: i64) {
        self.pause_source();
        self.program.seek(f.max(0));
    }
    pub fn pause_source(&mut self) {
        if let Some(s) = &mut self.source
            && s.player.playing
        {
            s.player.stop();
        }
    }
    pub fn playing(&self) -> bool {
        self.program.playing || self.source.as_ref().is_some_and(|s| s.player.playing)
    }
    pub fn pause(&mut self) {
        self.pause_source();
        if self.program.playing {
            self.program.stop();
        }
    }
    pub fn play(&mut self, rate: f64) {
        let on_source = self.on_source();
        let looped = self.ui.looped;
        self.pause();
        let (p, s) = match &mut self.source {
            Some(s) if on_source => (&mut s.player, s.seq.clone()),
            _ => (&mut self.program, self.doc.p.seq().clone()),
        };
        let d = s.duration();
        if d == 0 {
            return;
        }
        if p.frame() >= d - 1 && rate > 0.0 {
            p.seek(s.mark_in.filter(|_| looped).unwrap_or(0));
        }
        p.play(rate);
    }
    pub fn toggle_play(&mut self) {
        if self.playing() { self.pause() } else { self.play(1.0) }
    }
    /// J, K and L: pressing again goes faster.
    fn shuttle(&mut self, dir: f64) {
        let r = match &self.source {
            Some(s) if s.player.playing => s.player.rate,
            _ if self.program.playing => self.program.rate,
            _ => 0.0,
        };
        let n = if r * dir > 0.0 { (r.abs() * 2.0).min(8.0) * dir } else { dir };
        self.play(n);
    }
    fn step(&mut self, n: i64) {
        if self.on_source() {
            let s = self.source.as_mut().unwrap();
            if s.player.playing {
                s.player.stop();
            }
            let f = s.player.frame() + n;
            return s.player.seek(f.clamp(0, (s.seq.duration() - 1).max(0)));
        }
        self.pause();
        self.seek(self.playhead() + n);
        self.program.scrub();
    }
    fn to_end(&mut self, end: bool) {
        if self.on_source() {
            let s = self.source.as_mut().unwrap();
            return s.player.seek(if end { (s.seq.duration() - 1).max(0) } else { 0 });
        }
        self.seek(if end { self.seq().duration() } else { 0 });
    }
    fn to_key(&mut self, dir: i64) {
        let (f, ids) = (self.playhead(), self.sel());
        let l = self.seq().clips().filter(|c| ids.is_empty() || ids.contains(&c.id));
        let l = l.flat_map(|c| {
            anim::moving(c).into_iter().flat_map(|s| s.get(c).map_or(vec![], |p| p.keys().to_vec())).map(|k| c.start + k.t.round() as i64)
        });
        let to = if dir > 0 { l.filter(|x| *x > f).min() } else { l.filter(|x| *x < f).max() };
        if let Some(t) = to {
            self.seek(t);
        }
    }
    fn nav(&mut self, dir: i64) {
        let (f, s) = (self.playhead(), self.seq());
        let edges =
            s.tracks.iter().filter(|t| t.target || t.kind == TrackKind::Video).flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]);
        let l = edges.chain(s.markers.iter().map(|m| m.t)).chain([0]);
        let to = if dir > 0 { l.filter(|x| *x > f).min() } else { l.filter(|x| *x < f).max() };
        if let Some(t) = to {
            self.seek(t);
        }
    }

    // ---- editing -------------------------------------------------------------------
    pub fn split(&mut self, all: bool) {
        let (f, s) = (self.playhead(), self.seq().clone());
        let sel = self.sel();
        let hit = |c: &Clip| f > c.start && f < c.end();
        let of = |g: &dyn Fn(&Track, &Clip) -> bool| -> Ids {
            s.tracks.iter().flat_map(|t| t.clips.iter().filter(|c| hit(c) && g(t, c))).map(|c| c.id.clone()).collect()
        };
        let mut only = if all { of(&|_, _| true) } else { of(&|_, c| sel.contains(&c.id)) };
        if only.is_empty() && !all {
            only = of(&|t, _| t.target);
        }
        if only.is_empty() {
            return self.say("Move the playhead over a clip to split it");
        }
        self.edit_seq("Split", |s| _ = s.split(f, Some(&only)));
    }
    pub fn delete(&mut self, ripple: bool) {
        if let Some(id) = self.ui.sel_trans.take() {
            return self.edit_seq("Delete transition", |s| {
                for t in s.tracks.iter_mut().filter(|t| t.transitions.iter().any(|x| x.id == id)) {
                    Arc::make_mut(t).transitions.retain(|x| x.id != id);
                }
            });
        }
        if self.ui.focus == Focus::Bin && !self.ui.sel_media.is_empty() {
            return self.delete_media();
        }
        if !self.ui.keys.is_empty() {
            return self.delete_keys();
        }
        let ids = self.sel();
        if ids.is_empty() {
            return;
        }
        let f = self.playhead();
        self.edit_seq(if ripple { "Ripple delete" } else { "Delete" }, |s| {
            s.release(&ids, f);
            s.remove(&ids, ripple && !s.graphic)
        });
        self.set_sel([]);
    }
    pub fn delete_media(&mut self) {
        let ids = self.ui.sel_media.clone();
        let of = move |c: &Clip| c.media_id.as_ref().is_some_and(|m| ids.contains(m));
        let used = self.doc.p.sequences.values().any(|s| s.clips().any(|c| of(c)));
        if used {
            self.confirm(
                "Remove media that is in use?",
                "Clips made from it will be removed from every sequence. The original files stay on your computer.",
                "Remove",
                |a| a.remove_media(),
            );
        } else {
            self.remove_media();
        }
    }
    fn remove_media(&mut self) {
        let ids = std::mem::take(&mut self.ui.sel_media);
        if self.source.as_ref().is_some_and(|s| ids.contains(&s.media.id)) {
            self.drop_source();
        }
        self.doc.edit("Remove media", false, |p| {
            remove_uses(p, &ids);
            p.media.retain(|k, _| !ids.contains(k));
        });
        self.set_sel([]);
    }
    /// Sets the in or out point, of the source file when its monitor is active.
    pub fn mark(&mut self, which: Option<Edge>) {
        if self.on_source() {
            let s = self.source.as_ref().unwrap();
            let (id, one) = (s.media.id.clone(), 1.0 / s.seq.fps.val());
            let t = s.player.frame() as f64 * one;
            return self.doc.edit("Set source range", true, |p| {
                let Some(m) = p.media.get_mut(&id).map(Arc::make_mut) else { return };
                match which {
                    None => (m.mark_in, m.mark_out) = (None, None),
                    Some(Edge::In) => (m.mark_in, m.mark_out) = (Some(t), m.mark_out.filter(|o| *o > t)),
                    Some(Edge::Out) => (m.mark_out, m.mark_in) = (Some(t + one), m.mark_in.filter(|i| *i < t)),
                }
            });
        }
        let f = self.playhead();
        self.tune_seq("Set range", |s| match which {
            None => (s.mark_in, s.mark_out) = (None, None),
            Some(Edge::In) => (s.mark_in, s.mark_out) = (Some(f), s.mark_out.filter(|o| *o > f)),
            Some(Edge::Out) => (s.mark_out, s.mark_in) = (Some(f + 1), s.mark_in.filter(|i| *i <= f)),
        });
    }
    pub fn from_source(&mut self, mode: Place) {
        let id = self.source.as_ref().map(|s| s.media.id.clone()).or_else(|| self.ui.sel_media.iter().next().cloned());
        let Some(m) = id.and_then(|i| self.doc.p.media.get(&i).cloned()) else {
            return self.say("Open a clip in the source monitor first");
        };
        if m.sequence_id.as_ref().is_some_and(|q| self.doc.p.contains(q, &self.doc.p.active)) {
            return self.error("A sequence cannot be placed inside itself");
        }
        let pair = self.doc.p.clips_from(&m, self.playhead(), None);
        let e = pair.v.as_ref().or(pair.a.as_ref()).map_or(0, |c| c.end());
        let ids = self.edit_seq(if mode == Place::Insert { "Insert" } else { "Overwrite" }, |s| s.place(pair, mode, None, None));
        self.set_sel(ids);
        self.seek(e);
    }
    /// Puts files on the timeline. The first one may decide the size of the sequence.
    pub fn add_clips(&mut self, ids: Vec<Id>, at: i64, video: Option<Id>, audio: Option<Id>, mode: Place) {
        let Some(m) = ids.first().and_then(|i| self.doc.p.media.get(i)).cloned() else { return };
        let s = self.seq();
        let first = s.clips().next().is_none();
        let other = m.width != s.width as f64 || m.height != s.height as f64 || (m.fps.snap().val() - s.fps.val()).abs() > 0.01;
        if first && m.kind == MediaKind::Video && m.width > 0.0 && other {
            self.ui.dialog = Some(Dialog::Match { media: m, then: Box::new(move |a, y| a.add_clips_now(ids, at, video, audio, mode, y)) });
        } else {
            self.add_clips_now(ids, at, video, audio, mode, false);
        }
    }
    fn add_clips_now(&mut self, ids: Vec<Id>, at: i64, video: Option<Id>, audio: Option<Id>, mode: Place, matching: bool) {
        let first = self.seq().clips().next().is_none();
        let label = if ids.len() > 1 { format!("Add {} clips", ids.len()) } else { "Add clip".into() };
        let out = self.doc.edit(&label, false, |p| {
            if let Some(m) = p.media.get(&ids[0]).cloned().filter(|_| matching) {
                let s = p.seq_mut();
                (s.width, s.height, s.fps) = (m.width as u32 & !1, m.height as u32 & !1, m.fps.snap());
            }
            let (mut t, mut out) = (at, vec![]);
            for id in &ids {
                let Some(m) = p.media.get(id).cloned() else { continue };
                if m.sequence_id.as_ref().is_some_and(|q| p.contains(q, &p.active)) {
                    continue;
                }
                let pair = p.clips_from(&m, t, None);
                let Some(e) = pair.v.as_ref().or(pair.a.as_ref()).map(|c| c.end()) else { continue };
                t = e;
                out.extend(p.seq_mut().place(pair, mode, video.as_deref(), audio.as_deref()));
            }
            out
        });
        if out.is_empty() {
            return self.error("A sequence cannot be placed inside itself");
        }
        self.set_sel(out);
        if first {
            self.fit();
        }
    }
    pub fn nudge(&mut self, n: i64) {
        if !self.ui.keys.is_empty() {
            let d = self.ui.keys.clone();
            return self.move_dots("Move keyframes", &d, n);
        }
        let ids = self.sel();
        if ids.is_empty() {
            return self.step(n);
        }
        self.tune_seq("Nudge", |s| _ = s.move_clips(&ids, n, 0, 0, false));
    }
    /// The top video clip under the playhead, unless one is selected.
    pub fn video_here(&self) -> Option<Arc<Clip>> {
        let f = self.playhead();
        self.first(Some(TrackKind::Video))
            .or_else(|| self.seq().tracks.iter().filter(|t| t.kind == TrackKind::Video).filter_map(|t| t.clip_at(f)).next_back().cloned())
    }
    fn trim_to_playhead(&mut self, edge: Edge) {
        let (f, s) = (self.playhead(), self.seq().clone());
        let inside = |c: &Clip| f > c.start && f < c.end();
        let mut ids: Ids = self.ui.sel.iter().filter(|i| s.clip(i).is_some_and(|c| inside(c))).cloned().collect();
        if ids.is_empty()
            && let Some(c) = s.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && t.target).find_map(|t| t.clip_at(f))
        {
            ids = linked(&s, &[c.id.clone()].into());
        }
        let Some(c) = s.clips().find(|c| ids.contains(&c.id)).cloned() else { return };
        let d = if edge == Edge::In { f - c.start } else { f - c.end() };
        let label = if edge == Edge::In { "Trim start to playhead" } else { "Trim end to playhead" };
        let lim = Limits::of(&self.doc.p);
        self.edit_seq(label, |s| _ = s.ripple_trim(&lim, &ids, edge, d));
        if edge == Edge::In {
            self.seek(c.start);
        }
    }
    pub fn add_marker(&mut self) {
        let f = self.playhead();
        self.edit_seq("Add marker", |s| {
            if !s.markers.iter().any(|m| m.t == f) {
                s.markers.push(Marker { id: uid(), t: f, dur: 0, name: "".into(), color: "#f2c744".into(), note: "".into() });
                s.markers.sort_by_key(|m| m.t);
            }
        });
    }
    fn cut_range(&mut self, lift: bool) {
        let (Some(a), Some(b)) = (self.seq().mark_in, self.seq().mark_out) else {
            return self.say("Set an in and out point first (I and O)");
        };
        self.edit_seq(if lift { "Lift range" } else { "Extract range" }, |s| {
            if lift {
                s.lift(a, b)
            } else {
                s.extract(a, b)
            }
            (s.mark_in, s.mark_out) = (None, None);
        });
        self.seek(a);
    }
    /// At the selected or nearest cut. Without a kind it is a dissolve.
    pub fn default_transition(&mut self, kind: Option<&str>) {
        let (f, fps, ids) = (self.playhead(), self.fps(), self.sel());
        let d = (fps * 0.6).round() as i64;
        let n = self.edit_seq("Add transition", |s| {
            let mut cuts = vec![];
            for t in s.tracks.iter().filter(|t| !t.locked && t.kind != TrackKind::Caption) {
                for w in t.clips.windows(2) {
                    let (c, n, cut) = (&w[0], &w[1], w[0].end());
                    let close = ((cut - f).abs() as f64) < fps / 2.0;
                    let (a, b) = (ids.contains(&c.id), ids.contains(&n.id));
                    let near = if ids.is_empty() { t.target && close } else { a || b };
                    if n.start == cut && near && (ids.len() < 2 || a && b || close) {
                        let kind = if t.kind == TrackKind::Audio { "xfade" } else { kind.unwrap_or("dissolve") };
                        cuts.push((t.id.clone(), kind, c.id.clone(), n.id.clone()));
                    }
                }
            }
            cuts.into_iter().filter(|(t, k, a, b)| s.add_transition(t, k, d, Some(a.clone()), Some(b.clone())).is_some()).count()
        });
        if n == 0 {
            self.say("Select two clips that touch, or park the playhead on a cut");
        }
    }
    pub fn copy(&mut self, cut: bool) {
        if !self.ui.keys.is_empty() {
            return self.copy_keys(cut);
        }
        self.copied_keys.clear();
        let (s, ids) = (self.seq(), self.sel());
        let own = |(i, t): (usize, &Arc<Track>)| {
            let k = t.kind;
            t.clips.iter().filter(|c| ids.contains(&c.id)).map(move |c| (c.clone(), k, i)).collect::<Vec<_>>()
        };
        let l: Vec<_> = s.tracks.iter().enumerate().flat_map(own).collect();
        let Some(at) = l.iter().map(|x| x.0.start).min() else { return };
        self.copied = Some(Copied { clips: l, at });
        // Windows only reports pasting when there is something to paste.
        self.ctx.copy_text(format!("{} clips", suite::me().name()));
        self.offer();
        if cut {
            self.delete(false);
        }
    }
    pub fn paste(&mut self, insert: bool) {
        if let Some(b) = self.take_offer() {
            if let Some(t) = b.clips {
                return self.add_packed("Paste", t);
            }
            self.copied_keys = b.keys;
        }
        if !self.copied_keys.is_empty() {
            return self.paste_keys();
        }
        let Some(Copied { clips, at }) = self.copied.clone() else { return };
        let (f, fps) = (self.playhead(), self.fps());
        let len = clips.iter().map(|x| x.0.end()).max().unwrap_or(at) - at;
        let out = self.edit_seq("Paste", |s| {
            if insert {
                s.insert_gap(f, len);
            }
            let (mut links, mut out, mut names) = (HashMap::new(), vec![], HashMap::new());
            for (c, kind, track) in &clips {
                if s.graphic {
                    // Layers land on top, at the time they had.
                    let mut n = c.copy();
                    n.link_id = n.link_id.map(|l| links.entry(l).or_insert_with(uid).clone());
                    names.insert(c.id.clone(), n.id.clone());
                    out.push(n.id.clone());
                    let t = s.add_track(*kind);
                    s.track_mut(&t).unwrap().clips.push(Arc::new(n));
                    continue;
                }
                let i = match s.tracks.get(*track) {
                    Some(t) if t.kind == *kind => Some(*track),
                    _ => s.tracks.iter().position(|t| t.kind == *kind && !t.locked),
                };
                let id = match i {
                    Some(i) => s.tracks[i].id.clone(),
                    None => s.add_track(*kind),
                };
                let t = s.track_mut(&id).unwrap();
                if t.locked {
                    continue;
                }
                let mut n = c.copy();
                n.start = c.start - at + f;
                n.link_id = n.link_id.map(|l| links.entry(l).or_insert_with(uid).clone());
                t.carve(n.start, n.end(), fps, None);
                out.push(n.id.clone());
                t.clips.push(Arc::new(n));
                t.sort();
            }
            s.regroup(&names);
            s.heal_links();
            s.tidy();
            out
        });
        self.set_sel(out);
        if !self.seq().graphic {
            self.seek(f + len);
        }
    }
    pub fn has_attrs(&self) -> bool {
        self.copied.is_some() && self.copied_keys.is_empty()
    }
    pub fn paste_attrs(&mut self, w: Attrs) {
        let Some(k) = self.copied.as_ref().map(|c| c.clips[0].0.clone()) else { return };
        let ids = self.ui.sel.clone();
        self.patch("Paste attributes", &ids, false, |c| {
            if w.motion {
                c.tf = Transform { opacity: c.tf.opacity.clone(), ..k.tf.clone() };
                c.fit = k.fit;
            }
            if w.opacity {
                c.tf.opacity = k.tf.opacity.clone();
                c.blend = k.blend;
            }
            if w.effects {
                c.effects = k.effects.iter().map(|e| Effect { id: uid(), ..e.clone() }).collect();
            }
            if w.grade {
                c.grade = k.grade.clone();
            }
            if w.masks {
                c.masks = k.masks.clone();
            }
            if w.audio {
                c.audio = ClipAudio { fade_in: c.audio.fade_in, fade_out: c.audio.fade_out, ..k.audio.clone() };
            }
        });
    }
    pub fn duplicate(&mut self) {
        let (ids, s) = (self.sel(), self.seq());
        let l: Vec<_> = s.clips().filter(|c| ids.contains(&c.id)).collect();
        let (Some(a), Some(b)) = (l.iter().map(|c| c.start).min(), l.iter().map(|c| c.end()).max()) else { return };
        let by = if s.graphic { 0 } else { b - a };
        let out = self.edit_seq("Duplicate", |s| s.move_clips(&ids, by, 0, 0, true));
        self.set_sel(out);
    }
    pub fn link(&mut self, on: bool) {
        let (ids, id) = (self.ui.sel.clone(), uid());
        self.patch(if on { "Link clips" } else { "Unlink clips" }, &ids, false, |c| c.link_id = on.then(|| id.clone()));
    }
    pub fn nest(&mut self) {
        let ids = self.sel();
        if !ids.is_empty() {
            let n = self.doc.p.seq_order.len();
            let name = if suite::graphics() { format!("Composition {}", n + 1) } else { format!("Nest {n}") };
            self.doc.edit("Nest clips", false, |p| _ = p.nest(&ids, &name));
            self.set_sel([]);
        }
    }
    pub fn enable(&mut self) {
        if let Some(on) = self.first(None).map(|c| !c.enabled) {
            let ids = self.ui.sel.clone();
            self.patch(if on { "Enable clip" } else { "Disable clip" }, &ids, false, |c| c.enabled = on);
        }
    }
    /// Holds the current frame for two seconds and moves later clips along.
    pub fn freeze(&mut self) {
        let (f, fps) = (self.playhead(), self.fps());
        let c = self.video_here().filter(|c| c.kind == ClipKind::Media && f >= c.start && f < c.end());
        let Some(c) = c else { return self.say("Move the playhead over a video clip first") };
        let len = (fps * 2.0).round() as i64;
        self.edit_seq("Freeze frame", |s| {
            let Some((ti, _)) = s.find(&c.id).filter(|x| !s.tracks[x.0].locked) else { return };
            s.insert_gap(f, len);
            let mut h = Clip { start: f, dur: len, speed: 0.0.into(), reverse: false, link_id: None, ..c.copy() };
            h.src_in = c.source_time((f - c.start) as f64, fps);
            h.name += " (freeze)";
            let t = Arc::make_mut(&mut s.tracks[ti]);
            t.carve(f, f + len, fps, None);
            t.clips.push(Arc::new(h));
            t.sort();
            s.tidy();
        });
    }
    pub fn match_frame(&mut self) {
        let (f, fps) = (self.playhead(), self.fps());
        let Some(c) = self.video_here() else { return };
        let Some(m) = c.media_id.clone() else { return };
        let t = c.source_time((f - c.start) as f64, fps);
        self.open_source(&m);
        if let Some(s) = &mut self.source {
            s.player.seek((t * s.seq.fps.val() + 0.01) as i64);
        }
    }
    pub fn add_track(&mut self, k: TrackKind) {
        self.edit_seq(&format!("Add {} track", k.name()), |s| _ = s.add_track(k));
    }
    pub fn remove_track(&mut self, id: &str) {
        self.edit_seq("Delete track", |s| {
            s.tracks.retain(|t| &*t.id != id);
            s.normalize_tracks();
        });
    }
    /// A title, shape, color or adjustment layer. `like` holds settings that differ from the usual ones.
    pub fn add_made(&mut self, kind: ClipKind, like: Option<Clip>, at: i64, track: Option<Id>) -> Option<Id> {
        let fps = self.fps();
        let dur = (fps * if kind == ClipKind::Adjustment { 5.0 } else { 4.0 }).round() as i64;
        let (name, word) = match kind {
            ClipKind::Text => ("Title", "title"),
            ClipKind::Solid => ("Solid color", "solid"),
            ClipKind::Adjustment => ("Adjustment layer", "adjustment"),
            ClipKind::Null => ("Null", "null"),
            _ => ("Shape", "shape"),
        };
        let mut c = like.unwrap_or_else(|| Clip {
            name: name.into(),
            text: (kind == ClipKind::Text).then(TextProps::default),
            color: (kind == ClipKind::Solid).then(|| "#2f6f8f".into()),
            shape: (kind == ClipKind::Shape).then(|| ShapeProps { fill: "#f2c744".into(), h: 300.0, radius: 24.0, ..Default::default() }),
            ..Clip::new(kind, 0, 1)
        });
        (c.id, c.start) = (uid(), at);
        if self.seq().graphic {
            // A layer stays to the end, or is there all the time.
            (c.start, c.dur) =
                if at > 0 && at < self.seq().duration() { (at, self.seq().duration() - at) } else { (0, self.seq().duration()) };
        } else if c.dur <= 1 {
            c.dur = dur;
        }
        let (a, b) = (at, at + c.dur);
        let ids = self.edit_seq(&format!("Add {word}"), |s| {
            if let Some(t) = &mut c.text {
                let k = s.width.min(s.height) as f64 / 1080.0;
                if k != 1.0 {
                    t.scale(k);
                    t.pos_x *= s.width as f64 / 1920.0;
                    t.pos_y *= s.height as f64 / 1080.0;
                }
            }
            // Above everything that is visible at this moment.
            let v: Vec<&Arc<Track>> = s.tracks.iter().filter(|t| t.kind == TrackKind::Video).collect();
            let top = v.iter().rposition(|t| !t.free(a, b)).map_or(0, |i| (i + 1).min(v.len().saturating_sub(1)));
            let want = track.clone().or_else(|| v.get(top).map(|t| t.id.clone()));
            let mode = if track.is_some() { Place::Overwrite } else { Place::Top };
            s.place(Pair { v: Some(c), a: None }, mode, want.as_deref(), None)
        });
        self.set_sel(ids.clone());
        self.ui.tab = if kind == ClipKind::Text { Tab::Text } else { Tab::Video };
        ids.into_iter().next()
    }
    pub fn add_effect(&mut self, kind: &str, ids: Option<Vec<Id>>) {
        let Some(d) = looks::effect(kind) else { return };
        let ids = ids.unwrap_or_else(|| self.sel_of(TrackKind::Video));
        let s = self.seq();
        let ids: Vec<Id> = ids.into_iter().filter(|i| s.find(i).is_some_and(|x| s.tracks[x.0].kind == TrackKind::Video)).collect();
        if ids.is_empty() {
            return self.say("Select a video clip first");
        }
        let one = ids.first().cloned();
        self.patch(&format!("Add {}", d.name), &ids, false, |c| c.effects.push(looks::new_effect(kind)));
        let new = one.and_then(|c| self.seq().clip(&c)?.effects.last().map(|e| e.id.clone()));
        self.ui.new_fx = new.clone();
        self.ui.sel_fx = new.filter(|_| !d.grips.is_empty());
        self.ui.tab = Tab::Effects;
    }
    pub fn select_all(&mut self) {
        let l: Vec<Id> = self.seq().clips().map(|c| c.id.clone()).collect();
        self.set_sel(l);
    }

    // ---- values and keyframes --------------------------------------------------------
    /// Writes a value to all selected clips. Adds a keyframe where the setting is animated.
    pub fn set_param(&mut self, label: &str, p: &Setting, v: f64) {
        let f = self.playhead();
        self.tune(label, |c| {
            let t = (f - c.start) as f64;
            if let Some(q) = p.0(c) {
                q.put(t, v);
            }
        });
    }
    // ---- chosen keyframes ------------------------------------------------------------
    /// Forgets chosen keyframes that are gone.
    pub fn check_keys(&mut self) {
        let s = self.seq().clone();
        self.ui.keys.retain(|d| {
            let k = s.clip(&d.clip).and_then(|c| d.spot.get(c)).map(|p| p.keys());
            k.is_some_and(|k| k.iter().any(|k| anim::same(k.t, d.t)))
        });
    }
    pub fn delete_keys(&mut self) {
        let l = std::mem::take(&mut self.ui.keys);
        let n = if l.len() > 1 { "Delete keyframes" } else { "Delete keyframe" };
        self.edit_seq(n, |s| anim::each_spot(s, &l, |c, k, t| k.get_mut(c).into_iter().for_each(|p| p.remove_keys(t))));
    }
    pub fn ease_keys(&mut self, w: Way) {
        let l = self.ui.keys.clone();
        self.edit_seq("Keyframe easing", |s| anim::each_spot(s, &l, |c, k, t| anim::ease_keys(c, k, t, w)));
    }
    pub fn move_dots(&mut self, label: &str, l: &[Dot], n: i64) {
        let n = n as f64;
        self.tune_seq(label, |s| {
            anim::each_spot(s, l, |c, k, t| k.get_mut(c).into_iter().for_each(|p| p.move_keys(t, n, |v| v, false)));
        });
        self.ui.keys = l.iter().map(|d| Dot { t: d.t + n, ..d.clone() }).collect();
    }
    fn copy_keys(&mut self, cut: bool) {
        // One clip at a time. The first one that was chosen counts.
        let Some(c) = self.ui.keys.first().and_then(|d| self.seq().clip(&d.clip)).cloned() else { return };
        let l = anim::copy_keys(&c, &self.ui.keys);
        if l.is_empty() {
            return self.say("Keyframes of the speed cannot be copied. Use a ready-made speed ramp instead");
        }
        self.copied_keys = l;
        self.ctx.copy_text(format!("{} keyframes", suite::me().name()));
        self.offer();
        if cut {
            self.delete_keys();
        }
    }
    /// Puts copied keyframes at the playhead, into all selected clips.
    fn paste_keys(&mut self) {
        let (ids, f, l) = (self.sel(), self.playhead(), self.copied_keys.clone());
        let mut out = vec![];
        self.edit_seq("Paste keyframes", |s| {
            s.each_mut(&ids, &mut |c: &mut Clip| {
                if (c.start..=c.end()).contains(&f) {
                    out.extend(anim::paste_keys(c, &l, (f - c.start) as f64));
                }
            })
        });
        if out.is_empty() {
            return self.say("Select a clip under the playhead to paste keyframes into it");
        }
        self.open_lanes(&out[0].clip.clone());
        self.ui.keys = out;
    }
    /// Adds a keyframe and chooses it. Without a value, it does not change anything yet.
    pub fn add_key(&mut self, c: &Clip, s: &Spot, t: i64, v: Option<f64>) {
        let d = Dot { clip: c.id.clone(), spot: s.clone(), t: t.clamp(0, c.dur) as f64 };
        self.edit_seq("Add keyframe", |q| {
            anim::each_spot(q, std::slice::from_ref(&d), |c, s, _| {
                if matches!(s, Spot::Tf(anim::X | anim::Y)) && c.tf.x.animated() && c.tf.y.animated() {
                    c.tf.add_stop(d.t);
                } else {
                    s.get_mut(c).into_iter().for_each(|p| p.split_key(d.t));
                }
                let (lo, hi) = s.limits(c);
                if let (Some(v), Some(p)) = (v, s.get_mut(c)) {
                    // As many digits as somebody can see.
                    let v = if v.abs() >= 100.0 { v.round() } else { (v * 100.0).round() / 100.0 };
                    p.move_keys(&[d.t], 0.0, |_| v.clamp(lo, hi), false);
                }
            })
        });
        self.ui.keys = vec![d];
    }
    /// Shows the keyframe rows of the track that a clip is on.
    pub fn open_lanes(&mut self, clip: &Id) {
        if self.seq().graphic {
            self.ui.layers.open.entry(clip.clone()).or_insert(Reveal::Moving);
            return;
        }
        if let Some((t, _)) = self.seq().find(clip) {
            let id = self.seq().tracks[t].id.clone();
            self.ui.lanes.insert(id);
        }
    }
    /// Shows or hides the rows for the selected clips, or for everything that has keyframes.
    pub fn toggle_lanes(&mut self) {
        if self.seq().graphic {
            return self.reveal_lines(Reveal::Moving);
        }
        let (s, sel) = (self.seq().clone(), self.sel());
        if sel.is_empty() && !self.ui.lanes.is_empty() {
            return self.ui.lanes.clear();
        }
        let own = |t: &&Arc<Track>| {
            t.kind != TrackKind::Caption
                && if sel.is_empty() {
                    t.clips.iter().any(|c| !anim::moving(c).is_empty())
                } else {
                    t.clips.iter().any(|c| sel.contains(&c.id))
                }
        };
        let l: Vec<Id> = s.tracks.iter().filter(own).map(|t| t.id.clone()).collect();
        if l.is_empty() {
            return self.say("No clip has keyframes yet. Click the diamond next to a setting to add one");
        }
        if l.iter().all(|t| self.ui.lanes.contains(t)) {
            l.iter().for_each(|t| _ = self.ui.lanes.remove(t));
        } else {
            self.ui.lanes.extend(l);
        }
    }
    /// Opens the graph for one setting, or closes it when it already shows it.
    pub fn show_graph(&mut self, spot: Option<Spot>) {
        if !self.seen(Panel::Graph) {
            // The timeline gets narrower.
            self.ui.reveal = self.first(Some(TrackKind::Video)).or_else(|| self.first(None)).map(|c| c.id.clone());
        }
        self.show_panel(Panel::Graph);
        if let Some(s) = spot {
            self.ui.curves.only(s);
        }
    }
    pub fn toggle_key(&mut self, label: &str, p: &Setting, id: &Id) {
        let f = self.playhead();
        self.patch(label, std::slice::from_ref(id), false, |c| {
            let t = (f - c.start) as f64;
            if let Some(q) = p.0(c) {
                q.toggle_key(t);
            }
        });
    }
    pub fn clear_keys(&mut self, label: &str, p: &Setting, id: &Id) {
        let f = self.playhead();
        self.patch(label, std::slice::from_ref(id), false, |c| {
            let t = (f - c.start) as f64;
            if let Some(q) = p.0(c) {
                *q = Param::Num(q.at(t));
            }
        });
    }

    // ---- sequences -------------------------------------------------------------------
    pub fn new_seq(&mut self, s: Sequence) {
        self.doc.edit("New sequence", false, |p| add_seq(p, s));
        self.set_sel([]);
        self.seek(0);
    }
    pub fn open_seq(&mut self, id: &Id) {
        if self.doc.p.active == *id || !self.doc.p.sequences.contains_key(id) {
            return;
        }
        self.pause();
        // Only another view of the same project, so not a step that can be undone.
        Arc::make_mut(&mut self.doc.p).active = id.clone();
        self.set_sel([]);
        self.ui.scroll_x = 0.0;
        self.program.seek(0);
    }
    pub fn duplicate_seq(&mut self, shape: Option<(u32, u32, &str)>) {
        let s = self.seq().clone();
        let (w, h, tag) = shape.unwrap_or((s.width, s.height, "copy"));
        let mut n = reframe(&s, w, h, &format!("{} {tag}", s.name));
        if shape.is_none() {
            for (t, old) in n.tracks.iter_mut().zip(&s.tracks) {
                for (c, old) in Arc::make_mut(t).clips.iter_mut().zip(&old.clips) {
                    Arc::make_mut(c).fit = old.fit;
                }
            }
        }
        self.doc.edit("Duplicate sequence", false, |p| add_seq(p, n));
        self.set_sel([]);
    }
    pub fn delete_seq(&mut self, id: &Id) {
        if self.doc.p.seq_order.len() < 2 {
            return self.say("A project needs at least one sequence");
        }
        self.pause();
        self.doc.edit("Delete sequence", false, |p| {
            let ms = p.media.values().filter(|m| m.sequence_id.as_ref() == Some(id)).map(|m| m.id.clone()).collect();
            remove_uses(p, &ms);
            p.media.retain(|k, _| !ms.contains(k));
            p.sequences.shift_remove(id);
            p.seq_order.retain(|x| x != id);
            if p.active == *id {
                p.active = p.seq_order[0].clone();
            }
        });
        self.set_sel([]);
    }
    /// The file entry that stands for a sequence on another timeline.
    pub fn seq_as_media(&mut self, id: &Id) -> Id {
        if let Some(m) = self.doc.p.media.values().find(|m| m.sequence_id.as_ref() == Some(id)) {
            return m.id.clone();
        }
        let m = Media::of_sequence(&self.doc.p.sequences[id], false);
        let out = m.id.clone();
        self.doc.edit("Use sequence as clip", true, |p| _ = p.media.insert(m.id.clone(), Arc::new(m)));
        out
    }
    /// Cuts to another camera at the playhead. Works while playing.
    pub fn switch_angle(&mut self, n: usize) {
        let (f, p) = (self.playhead(), self.doc.p.clone());
        let multi =
            |c: &Clip| p.media_of(c).filter(|m| m.kind == MediaKind::Multicam).and_then(|m| m.angles.as_ref()).map_or(0, |a| a.len());
        let hit = p.seq().tracks.iter().filter(|t| !t.locked && t.kind == TrackKind::Video).filter_map(|t| t.clip_at(f));
        let Some(c) = hit.filter(|c| multi(c) > 0).next_back() else { return };
        if n >= multi(c) || c.angle == Some(n) {
            return;
        }
        self.edit_seq(&format!("Switch to angle {}", n + 1), |s| {
            let mut id = c.id.clone();
            if f > c.start
                && let Some(r) = s.split(f, Some(&[c.id.clone()].into())).into_iter().next()
            {
                id = r;
            }
            if let Some(c) = s.clip_mut(&id) {
                c.angle = Some(n);
            }
        });
    }

    // ---- silence ---------------------------------------------------------------------
    /// Quiet parts of a clip as ranges of the timeline, and the loudness limit that was used.
    pub fn find_silence(&self, id: &str, limit: Option<f64>, min: f64, pad: f64) -> Result<(Vec<(i64, i64)>, f64), String> {
        let Some(c) = self.seq().clip(id) else { return Ok((vec![], limit.unwrap_or(-40.0))) };
        let m = c.media_id.as_ref().ok_or("This clip has no sound")?;
        let peaks = self.status.get(m).and_then(|s| s.peaks.clone()).ok_or("The sound for this clip is still being prepared")?;
        let (env, fps, n) = (&peaks.env, self.fps(), c.dur);
        let limit = limit.unwrap_or_else(|| {
            let mut v = env.clone();
            v.sort_by(f32::total_cmp);
            let at = |k: f64| v.get((v.len() as f64 * k) as usize).copied().unwrap_or(-60.0) as f64;
            let (lo, hi) = (at(0.1), at(0.9));
            (lo + (hi - lo) * 0.35).max(hi - 32.0).clamp(-65.0, -18.0).round()
        });
        let quiet = |i: i64| {
            let at = |i: i64| (c.source_time(i as f64, fps) * 100.0) as i64;
            let (a, b) = (at(i), at(i + 1));
            let (a, b) = (a.min(b), a.max(b).max(a.min(b) + 1));
            (a..b).all(|k| env.get(k.max(0) as usize).copied().unwrap_or(-90.0) as f64 <= limit)
        };
        let (mut out, mut from, pad) = (vec![], None, (pad * fps).round() as i64);
        for i in 0..=n {
            let q = i < n && quiet(i);
            match from {
                None if q => from = Some(i),
                Some(s) if !q => {
                    let (a, b) = (if s == 0 { 0 } else { s + pad }, if i >= n { n } else { i - pad });
                    if (i - s) as f64 / fps >= min && b - a >= 2 {
                        out.push((c.start + a, c.start + b));
                    }
                    from = None;
                }
                _ => {}
            }
        }
        Ok((out, limit))
    }
    pub fn remove_ranges(&mut self, label: &str, r: &[(i64, i64)]) {
        if r.is_empty() {
            return;
        }
        self.edit_seq(label, |s| s.extract_many(r));
        self.set_sel([]);
        let f = self.playhead();
        self.seek(f - r.iter().map(|(a, b)| (f.min(*b) - a).max(0)).sum::<i64>());
    }

    // ---- files made from others ----------------------------------------------------------
    pub fn stabilize(&mut self, id: Id, smoothing: i64, zoom: bool) {
        let Some(m) = self.seq().clip(&id).and_then(|c| self.doc.p.media_of(c)).filter(|m| !m.path.is_empty()).cloned() else { return };
        let src = m.derived_from.as_ref().and_then(|d| self.doc.p.media.get(d)).cloned().unwrap_or(m);
        let out = self.prefs.cache().join(format!(
            "{}_steady{smoothing}{}.{}",
            prefs::cache_key(&src.path, ""),
            zoom as u8,
            crate::motion::ending(&src)
        ));
        let t = Task::new("stabilize", &format!("Stabilizing {}", src.name), Some(src.id.clone()));
        let (name, from) = (format!("{} (stabilized)", src.name), src.id.clone());
        self.work.task(
            t,
            crate::work::Lane::Heavy,
            move |t| crate::derive::stabilize(&src, &out, smoothing, zoom, t),
            move |a, f| a.swap_file(id, from, f, name, 0.0),
        );
    }
    pub fn smooth_slow(&mut self, id: Id) {
        let fps = self.fps();
        let Some(c) = self.seq().clip(&id).cloned() else { return };
        let Some(m) = self.doc.p.media_of(&c).filter(|m| !m.path.is_empty()).cloned() else { return };
        let sp = c.speed.num().unwrap_or(0.5);
        if sp >= 1.0 {
            return self.say("Slow the clip down first, then add smooth motion");
        }
        // It begins exactly with a frame.
        let start = ((c.src_in - 0.5).max(0.0) * m.fps.val()).floor() / m.fps.val();
        let len = c.dur as f64 / fps * sp + 1.0;
        let want = (fps / sp.max(0.05)).round().min(240.0);
        let part = format!("{want}_{:.0}_{:.0}", start * 1000.0, len * 1000.0);
        let out = self.prefs.cache().join(format!("{}_fluent{part}.{}", prefs::cache_key(&m.path, ""), crate::motion::ending(&m)));
        let t = Task::new("smooth", &format!("Creating in-between frames for {}", m.name), Some(m.id.clone()));
        let (name, from) = (format!("{} (smooth {want} fps)", m.name), m.id.clone());
        self.work.task(
            t,
            crate::work::Lane::Heavy,
            move |t| crate::derive::smooth(&m, &out, start, len, want, t),
            move |a, f| a.swap_file(id, from, f, name, start),
        );
    }
    /// Puts a processed copy of its file under a clip.
    pub fn swap_file(&mut self, clip: Id, from: Id, file: String, name: String, off: f64) {
        self.import(vec![file], move |a, ids| {
            let Some(mid) = ids.first() else { return };
            a.doc.edit("Apply processed clip", false, |p| {
                if let Some(m) = p.media.get_mut(mid).map(Arc::make_mut) {
                    (m.name, m.derived_from) = (name, Some(from));
                }
                for s in p.sequences.values_mut().filter(|s| s.find(&clip).is_some()) {
                    if let Some(c) = Arc::make_mut(s).clip_mut(&clip) {
                        c.media_id = Some(mid.clone());
                        c.src_in = (c.src_in - off).max(0.0);
                    }
                }
            });
        });
    }

    // ---- project files -------------------------------------------------------------------
    pub fn save(&mut self, other: bool, then: impl FnOnce(&mut App) + Send + 'static) {
        self.doc.commit();
        if let Some(f) = self.doc.path.clone().filter(|_| !other) {
            return self.save_to(f, then);
        }
        let name = format!("{}.{}", self.doc.p.name, suite::me().ext());
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new()
                    .set_title("Save project")
                    .set_file_name(name)
                    .add_filter(suite::me().work(), &[suite::me().ext()]);
                d.ask_save().map(|p| p.to_string_lossy().into_owned())
            },
            |a, f| {
                if let Some(f) = f {
                    let name = short(&f);
                    let name = suite::bare(name).to_string();
                    Arc::make_mut(&mut a.doc.p).name = name;
                    a.save_to(f, then);
                }
            },
        );
    }
    fn save_to(&mut self, f: String, then: impl FnOnce(&mut App) + Send + 'static) {
        let p = self.doc.p.clone();
        self.saving = true;
        self.work.aside(
            move || (prefs::write_safely(std::path::Path::new(&f), p.to_json().as_bytes()), f, p),
            |a, (r, f, p)| {
                a.saving = false;
                match r {
                    Err(e) => a.error(format!("Could not save: {e}")),
                    Ok(()) => {
                        a.doc.path = Some(f.clone());
                        if Arc::ptr_eq(&a.doc.p, &p) {
                            a.doc.dirty = false;
                            prefs::autosave_done();
                        }
                        a.prefs.remember(&f);
                        a.done("Project saved");
                        then(a);
                    }
                }
            },
        );
    }
    /// Asks about unsaved work before going on.
    pub fn guard(&mut self, then: impl FnOnce(&mut App) + Send + 'static) {
        if self.doc.dirty { self.ui.dialog = Some(Dialog::Unsaved(Box::new(then))) } else { then(self) }
    }
    pub fn open_project(&mut self) {
        self.guard(|a| {
            a.work.aside(
                || {
                    let d = rfd::FileDialog::new().set_title("Open project").add_filter(suite::me().work(), suite::me().opens());
                    d.ask_file().map(|p| p.to_string_lossy().into_owned())
                },
                |a, f| {
                    if let Some(f) = f {
                        a.open_file(f, None);
                    }
                },
            );
        });
    }
    /// Opens a project, or a saved state of one that never closed properly.
    pub fn open_file(&mut self, f: String, recovered: Option<Saved>) {
        self.busy += 1;
        self.work.aside(
            move || {
                let r = std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|s| Project::from_json(&s));
                (r.map(|p| crate::library::find_beside(p, &f)), f)
            },
            move |a, (r, f)| {
                a.busy -= 1;
                match r {
                    Err(e) => a.error(format!("Could not open {}: {e}", short(&f))),
                    Ok(p) => {
                        a.load(p);
                        if recovered.is_some() {
                            a.doc.dirty = true;
                        } else {
                            a.doc.path = Some(f.clone());
                            a.prefs.remember(&f);
                        }
                        a.check_media();
                    }
                }
            },
        );
    }
    /// Replaces the open project.
    pub fn load(&mut self, p: Project) {
        self.pause();
        self.drop_source();
        self.doc = crate::doc::Doc::new(p);
        self.status.clear();
        self.thumbs = crate::library::Thumbs::new(&self.ctx);
        self.work.list.iter().for_each(|t| t.stop());
        self.ui.reset();
        self.update_proxies();
        self.program.seek(0);
        self.fit();
    }
    pub fn create_project(&mut self) {
        self.guard(|a| {
            a.load(Project::start("Untitled"));
            prefs::autosave_done();
            a.ui.dialog = Some(Dialog::Welcome);
        });
    }

    // ---- view ------------------------------------------------------------------------------
    pub fn zoom_by(&mut self, k: f64, anchor: Option<f64>) {
        let w = self.ui.lane as f64;
        let a = anchor.unwrap_or_else(|| (self.playhead() as f64 * self.ui.zoom - self.ui.scroll_x).clamp(0.0, w));
        let f = (self.ui.scroll_x + a) / self.ui.zoom;
        self.ui.zoom = (self.ui.zoom * k).clamp(0.005, 60.0);
        self.ui.scroll_x = (f * self.ui.zoom - a).max(0.0);
    }
    pub fn fit(&mut self) {
        let d = self.seq().duration().max(1) as f64;
        self.ui.zoom = ((self.ui.lane as f64 - 60.0) / d).clamp(0.005, 60.0);
        self.ui.scroll_x = 0.0;
    }
    pub fn workspace(&mut self, w: Workspace) {
        if w == Workspace::Color
            && self.ui.workspace != w
            && self.ui.sel.is_empty()
            && let Some(c) = self.video_here()
        {
            self.pick([c.id.clone()]);
        }
        self.ui.workspace = w;
    }
}
pub fn add_seq(p: &mut Project, s: Sequence) {
    p.seq_order.push(s.id.clone());
    p.active = s.id.clone();
    p.sequences.insert(s.id.clone(), Arc::new(s));
}
/// Takes all clips of some files out of every sequence, also from locked tracks.
fn remove_uses(p: &mut Project, ids: &HashSet<Id>) {
    let of = |c: &Clip| c.media_id.as_ref().is_some_and(|m| ids.contains(m));
    for s in p.sequences.values_mut().filter(|s| s.clips().any(|c| of(c))) {
        let s = Arc::make_mut(s);
        for t in s.tracks.iter_mut().filter(|t| t.clips.iter().any(|c| of(c))) {
            Arc::make_mut(t).clips.retain(|c| !of(c));
        }
        s.tidy();
    }
}

// ---- shortcuts ---------------------------------------------------------------------------
pub struct Cmd {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub keys: &'static [&'static str],
    pub run: fn(&mut App),
}
macro_rules! cmds {
    ($($group:literal: { $($id:literal $label:literal [$($k:literal),*] $run:expr;)* })*) => {
        pub const COMMANDS: &[Cmd] = &[$($(Cmd { id: $id, label: $label, group: $group, keys: &[$($k),*], run: $run },)*)*];
    };
}
cmds! {
    "Playback": {
        "play" "Play or pause" ["Space"] |a| a.toggle_play();
        "jklJ" "Shuttle backward" ["J"] |a| a.shuttle(-1.0);
        "jklK" "Stop" ["K"] |a| a.pause();
        "jklL" "Shuttle forward" ["L"] |a| a.shuttle(1.0);
        "back1" "Back one frame" ["Left"] |a| a.step(-1);
        "fwd1" "Forward one frame" ["Right"] |a| a.step(1);
        "back10" "Back ten frames" ["Shift+Left"] |a| a.step(-10);
        "fwd10" "Forward ten frames" ["Shift+Right"] |a| a.step(10);
        "prevEdit" "Previous edit" ["Up"] |a| a.nav(-1);
        "nextEdit" "Next edit" ["Down"] |a| a.nav(1);
        "home" "Go to start" ["Home"] |a| a.to_end(false);
        "end" "Go to end" ["End"] |a| a.to_end(true);
        "goto" "Go to timecode" ["Ctrl+G"] |a| a.ui.dialog = Some(Dialog::GoTo(String::new()));
        "loop" "Loop playback" ["Ctrl+L"] |a| a.ui.looped = !a.ui.looped;
        "renderPv" "Render previews" ["Enter"] |a| a.render_previews(crate::previews::What::Usual);
    }
    "Tools": {
        "select" "Selection tool" ["V"] |a| (a.ui.tool, a.ui.draw.tool) = (Tool::Select, None);
        "razor" "Razor tool" ["C"] |a| a.ui.tool = Tool::Razor;
        "ripple" "Ripple trim tool" ["B"] |a| a.ui.tool = Tool::Ripple;
        "roll" "Roll trim tool" ["N"] |a| a.ui.tool = Tool::Roll;
        "slip" "Slip tool" ["Y"] |a| a.ui.tool = Tool::Slip;
        "slide" "Slide tool" ["U"] |a| a.ui.tool = Tool::Slide;
        "hand" "Hand tool" ["H"] |a| (a.ui.tool, a.ui.draw.tool) = (Tool::Hand, None);
        "trackfwd" "Select forward tool" ["A"] |a| a.ui.tool = Tool::Forward;
    }
    "Drawing": {
        "drawRect" "Draw rectangle" [] |a| a.draw(Draw::Rect);
        "drawEllipse" "Draw ellipse" [] |a| a.draw(Draw::Ellipse);
        "drawPolygon" "Draw polygon" [] |a| a.draw(Draw::Polygon);
        "drawStar" "Draw star" [] |a| a.draw(Draw::Star);
        "drawPen" "Pen" [] |a| a.draw(Draw::Pen);
        "drawText" "Write text" [] |a| a.draw(Draw::Text);
    }
    "Graphics": {
        "newGraphic" "New graphic" [] |a| a.new_graphic();
        "toGraphic" "Turn clips into a graphic" [] |a| a.into_graphic();
        "editGraphic" "Edit graphic" ["Ctrl+Shift+G"] |a| a.edit_chosen();
    }
    "Layers": {
        "splitLayer" "Split layer at playhead" [] |a| a.split(false);
        "layerIn" "Move start to playhead" [] |a| a.to_playhead(Edge::In, false);
        "layerOut" "Move end to playhead" [] |a| a.to_playhead(Edge::Out, false);
        "layerTrimIn" "Trim start to playhead" [] |a| a.to_playhead(Edge::In, true);
        "layerTrimOut" "Trim end to playhead" [] |a| a.to_playhead(Edge::Out, true);
        "layerUp" "Move up" [] |a| a.restack(true, false);
        "layerDown" "Move down" [] |a| a.restack(false, false);
        "layerTop" "Move to the top" [] |a| a.restack(true, true);
        "layerBottom" "Move to the bottom" [] |a| a.restack(false, true);
        "center" "Center in frame" [] |a| a.center();
        "addSolid" "Add solid color" [] |a| _ = a.add_made(ClipKind::Solid, None, 0, None);
        "addNull" "Add null" [] |a| a.add_null();
        "addAdjust" "Add adjustment layer" [] |a| _ = a.add_made(ClipKind::Adjustment, None, 0, None);
        "showPlace" "Show position" [] |a| a.reveal_lines(Reveal::Only(vec![anim::X]));
        "showScale" "Show scale" [] |a| a.reveal_lines(Reveal::Only(vec![anim::SCALE]));
        "showTurn" "Show rotation" [] |a| a.reveal_lines(Reveal::Only(vec![anim::ROTATION]));
        "showSeen" "Show opacity" [] |a| a.reveal_lines(Reveal::Only(vec![anim::OPACITY]));
        "showPivot" "Show pivot" [] |a| a.reveal_lines(Reveal::Only(vec![8]));
        "showMoving" "Show keyframes" [] |a| a.reveal_lines(Reveal::Moving);
        "showFx" "Show effects" [] |a| a.reveal_lines(Reveal::Effects);
        "showMasks" "Show masks" [] |a| a.reveal_lines(Reveal::Masks);
        "prevKey" "Previous keyframe" [] |a| a.to_key(-1);
        "nextKey" "Next keyframe" [] |a| a.to_key(1);
        "easeKeys" "Ease keyframes" [] |a| a.ease_keys(Way::Ease);
        "compSettings" "Composition settings" [] |a| {
            let id = a.doc.p.active.clone();
            a.open_sequence(Some(id));
        };
        "newComp" "New composition" [] |a| a.open_sequence(None);
        "grid" "Transparency grid" [] |a| a.ui.grid ^= true;
    }
    "Editing": {
        "split" "Split at playhead" ["Ctrl+K", "S"] |a| a.split(false);
        "splitAll" "Split all tracks" ["Ctrl+Shift+K"] |a| a.split(true);
        "delete" "Delete" ["Delete", "Backspace"] |a| a.delete(false);
        "rdelete" "Ripple delete" ["Shift+Delete", "Shift+Backspace"] |a| a.delete(true);
        "trimIn" "Ripple trim start to playhead" ["Q"] |a| a.trim_to_playhead(Edge::In);
        "trimOut" "Ripple trim end to playhead" ["W"] |a| a.trim_to_playhead(Edge::Out);
        "insert" "Insert from source" [","] |a| a.from_source(Place::Insert);
        "overwrite" "Overwrite from source" ["."] |a| a.from_source(Place::Overwrite);
        "extract" "Extract range" ["'"] |a| a.cut_range(false);
        "lift" "Lift range" [";"] |a| a.cut_range(true);
        "nudgeL" "Nudge left" ["Alt+Left"] |a| a.nudge(-1);
        "nudgeR" "Nudge right" ["Alt+Right"] |a| a.nudge(1);
        "transition" "Add cross dissolve" ["Ctrl+D"] |a| a.default_transition(None);
        "freeze" "Freeze frame" ["Shift+F"] |a| a.freeze();
        "nest" "Nest selected clips" ["Ctrl+Alt+N"] |a| a.nest();
        "enable" "Enable or disable clip" ["Shift+E"] |a| a.enable();
        "link" "Link or unlink" ["Ctrl+Alt+L"] |a| {
            let on = a.first(None).is_some_and(|c| c.link_id.is_none());
            a.link(on);
        };
        "keyRows" "Keyframe rows" ["Shift+K"] |a| a.toggle_lanes();
        "graph" "Keyframe graph" ["G"] |a| {
            if a.seen(Panel::Graph) { a.hide_panel(Panel::Graph) } else { a.show_graph(None) }
        };
        "speed" "Clip speed" ["Ctrl+R"] |a| a.open_speed();
        "marker" "Add marker" ["M"] |a| a.add_marker();
        "in" "Set in point" ["I"] |a| a.mark(Some(Edge::In));
        "out" "Set out point" ["O"] |a| a.mark(Some(Edge::Out));
        "clearIO" "Clear in and out" ["Alt+X"] |a| a.mark(None);
        "match" "Match frame" ["F"] |a| a.match_frame();
        "title" "Add title" ["Ctrl+T"] |a| {
            let f = a.playhead();
            if let Some(id) = a.add_made(ClipKind::Text, None, f, None) {
                // The first letter that is typed takes the place of the example.
                a.start_typing(&id, true);
            }
        };
    }
    "General": {
        "undo" "Undo" ["Ctrl+Z"] |a| a.undo();
        "redo" "Redo" ["Ctrl+Shift+Z", "Ctrl+Y"] |a| a.redo();
        "cut" "Cut" ["Ctrl+X"] |a| a.copy(true);
        "copy" "Copy" ["Ctrl+C"] |a| a.copy(false);
        "paste" "Paste" ["Ctrl+V"] |a| a.paste(false);
        "pasteIns" "Paste insert" ["Ctrl+Shift+V"] |a| a.paste(true);
        "pasteAttr" "Paste attributes" ["Ctrl+Alt+V"] |a| a.open_attrs();
        "dup" "Duplicate" ["Ctrl+Shift+D"] |a| a.duplicate();
        "all" "Select all" ["Ctrl+A"] |a| a.select_all();
        "none" "Clear selection" ["Escape"] |a| {
            // The first press only lets go of keyframes.
            if !a.ui.keys.is_empty() {
                return a.ui.keys.clear();
            }
            a.set_sel([]);
            (a.ui.tool, a.ui.sel_mask, a.ui.picking) = (Tool::Select, None, None);
        };
        "save" "Save project" ["Ctrl+S"] |a| a.save(false, |_| ());
        "saveAs" "Save project as" ["Ctrl+Shift+S"] |a| a.save(true, |_| ());
        "open" "Open project" ["Ctrl+O"] |a| a.open_project();
        "new" "New project" ["Ctrl+N"] |a| a.create_project();
        "import" "Import media" ["Ctrl+I"] |a| a.import_dialog(false);
        "export" "Export" ["Ctrl+M", "Ctrl+E"] |a| a.workspace(Workspace::Deliver);
        "record" "Record screen, webcam or voice" ["Ctrl+Alt+R"] |a| a.open_recorder();
        "help" "Open the guide" ["F1"] |a| a.open_guide("");
    }
    "View": {
        "snap" "Snapping" ["Shift+S"] |a| a.ui.snap = !a.ui.snap;
        "zin" "Zoom in" ["=", "Shift+="] |a| a.zoom_by(1.4, None);
        "zout" "Zoom out" ["-"] |a| a.zoom_by(1.0 / 1.4, None);
        "zfit" "Fit timeline" ["\\", "Shift+Z"] |a| a.fit();
        "full" "Full screen" ["F11"] |a| {
            let on = a.ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            a.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
        };
        "video" "Full-screen video" ["Shift+F11"] |a| crate::ui::windows::toggle_video(a);
        "fill" "Fill the window with one panel" ["Shift+Space", "`"] |a| a.fill_window();
        "before" "Compare with original" ["Shift+D"] |a| a.ui.compare = !a.ui.compare;
        "wEdit" "Edit workspace" ["Shift+1"] |a| a.workspace(Workspace::Edit);
        "wColor" "Color workspace" ["Shift+2"] |a| a.workspace(Workspace::Color);
        "wAudio" "Audio workspace" ["Shift+3"] |a| a.workspace(Workspace::Audio);
        "wCap" "Captions workspace" ["Shift+4"] |a| a.workspace(Workspace::Captions);
        "wDel" "Deliver workspace" ["Shift+5"] |a| a.workspace(Workspace::Deliver);
    }
    "Color": {
        "nodeAfter" "Add node after" ["Alt+S"] |a| a.add_node(Join::After);
        "nodeBefore" "Add node before" ["Alt+B"] |a| a.add_node(Join::Before);
        "nodeBeside" "Add node side by side" ["Alt+P"] |a| a.add_node(Join::Beside(NodeKind::Together));
        "nodeLayer" "Add layer node" ["Alt+L"] |a| a.add_node(Join::Beside(NodeKind::Layers));
        "nodeOn" "Turn node on or off" ["Alt+D"] |a| a.toggle_node();
        "nodes" "Show nodes" ["Alt+N"] |a| a.show_nodes();
    }
    "Multicam": {
        "cam1" "Cut to camera angle 1" ["1"] |a| a.switch_angle(0);
        "cam2" "Cut to camera angle 2" ["2"] |a| a.switch_angle(1);
        "cam3" "Cut to camera angle 3" ["3"] |a| a.switch_angle(2);
        "cam4" "Cut to camera angle 4" ["4"] |a| a.switch_angle(3);
        "cam5" "Cut to camera angle 5" ["5"] |a| a.switch_angle(4);
        "cam6" "Cut to camera angle 6" ["6"] |a| a.switch_angle(5);
        "cam7" "Cut to camera angle 7" ["7"] |a| a.switch_angle(6);
        "cam8" "Cut to camera angle 8" ["8"] |a| a.switch_angle(7);
        "cam9" "Cut to camera angle 9" ["9"] |a| a.switch_angle(8);
    }
}
/// Shortcuts of Motion Graphics Pro that differ from those of the editor. People who switch from other programs know them.
const GRAPHICS: &[(&str, &[&str])] = &[
    ("select", &["V"]),
    ("hand", &["H"]),
    ("drawRect", &["Q"]),
    ("drawPen", &["G"]),
    ("drawText", &["Ctrl+T"]),
    ("splitLayer", &["Ctrl+Shift+D"]),
    ("dup", &["Ctrl+D"]),
    ("nest", &["Ctrl+Shift+C"]),
    ("layerIn", &["["]),
    ("layerOut", &["]"]),
    ("layerTrimIn", &["Alt+["]),
    ("layerTrimOut", &["Alt+]"]),
    ("layerUp", &["Ctrl+]"]),
    ("layerDown", &["Ctrl+["]),
    ("layerTop", &["Ctrl+Shift+]"]),
    ("layerBottom", &["Ctrl+Shift+["]),
    ("center", &["Ctrl+Home"]),
    ("addSolid", &["Ctrl+Y"]),
    ("redo", &["Ctrl+Shift+Z"]),
    ("addNull", &["Ctrl+Alt+Shift+Y"]),
    ("addAdjust", &["Ctrl+Alt+Y"]),
    ("showPlace", &["P"]),
    ("showScale", &["S"]),
    ("showTurn", &["R"]),
    ("showSeen", &["T"]),
    ("showPivot", &["A"]),
    ("showMoving", &["U"]),
    ("showFx", &["E"]),
    ("showMasks", &["M"]),
    ("prevKey", &["J"]),
    ("nextKey", &["K"]),
    ("easeKeys", &["F9"]),
    ("graph", &["Shift+F3"]),
    ("compSettings", &["Ctrl+K"]),
    ("newComp", &["Ctrl+N"]),
    ("new", &["Ctrl+Alt+N"]),
    ("in", &["B"]),
    ("out", &["N"]),
    ("marker", &["*", "Shift+8"]),
    ("back1", &["PageUp", "Left"]),
    ("fwd1", &["PageDown", "Right"]),
    ("back10", &["Shift+PageUp", "Shift+Left"]),
    ("fwd10", &["Shift+PageDown", "Shift+Right"]),
    ("export", &["Ctrl+M"]),
    ("grid", &["Shift+G"]),
    ("zfit", &["\\"]),
];
/// Commands for cutting films. A graphic has no use for them.
const FILM: &[&str] = &[
    "jklJ",
    "jklK",
    "jklL",
    "razor",
    "ripple",
    "roll",
    "slip",
    "slide",
    "trackfwd",
    "split",
    "splitAll",
    "rdelete",
    "trimIn",
    "trimOut",
    "insert",
    "overwrite",
    "extract",
    "lift",
    "transition",
    "freeze",
    "link",
    "keyRows",
    "match",
    "title",
    "pasteIns",
    "wAudio",
    "wCap",
    "cam1",
    "cam2",
    "cam3",
    "cam4",
    "cam5",
    "cam6",
    "cam7",
    "cam8",
    "cam9",
    "goto",
];
impl Cmd {
    /// The shortcuts that it has in this program when nobody changed them.
    pub fn usual(&self) -> &'static [&'static str] {
        self.keys_in(suite::me())
    }
    pub fn keys_in(&self, p: suite::Program) -> &'static [&'static str] {
        match GRAPHICS.iter().find(|g| g.0 == self.id) {
            Some(g) if p == suite::Program::Graphics => g.1,
            _ if p == suite::Program::Graphics && !self.fits(p) => &[],
            _ => self.keys,
        }
    }
    /// Is it of any use in this program?
    pub fn fits(&self, p: suite::Program) -> bool {
        match p {
            suite::Program::Graphics => !FILM.contains(&self.id) && self.group != "Graphics",
            suite::Program::Picture => !matches!(self.group, "Drawing" | "Layers"),
        }
    }
}
pub fn command(id: &str) -> &'static Cmd {
    COMMANDS.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no command {id}"))
}
/// The name of a key, as version 1 wrote it in the settings.
fn key_name(k: K) -> Option<String> {
    Some(
        match k {
            K::ArrowLeft => "Left",
            K::ArrowRight => "Right",
            K::ArrowUp => "Up",
            K::ArrowDown => "Down",
            K::Equals | K::Plus => "=",
            K::Minus => "-",
            K::Comma => ",",
            K::Period => ".",
            K::Semicolon | K::Colon => ";",
            K::Quote => "'",
            K::Backslash | K::Pipe => "\\",
            K::Slash => "/",
            K::Backtick => "`",
            K::OpenBracket => "[",
            K::CloseBracket => "]",
            K::Num0 => "0",
            K::Num1 => "1",
            K::Num2 => "2",
            K::Num3 => "3",
            K::Num4 => "4",
            K::Num5 => "5",
            K::Num6 => "6",
            K::Num7 => "7",
            K::Num8 => "8",
            K::Num9 => "9",
            K::Copy | K::Cut | K::Paste => return None,
            k => k.name(),
        }
        .to_string(),
    )
}
fn combo(k: &str, m: egui::Modifiers) -> String {
    let p = |on: bool, s: &'static str| if on { s } else { "" };
    format!("{}{}{}{k}", p(m.command, "Ctrl+"), p(m.alt, "Alt+"), p(m.shift, "Shift+"))
}
/// The key combinations that were pressed since the last screen refresh, and whether they repeat.
pub fn pressed(ctx: &egui::Context) -> Vec<(String, bool)> {
    ctx.input(|i| {
        let of = |e: &egui::Event| match e {
            egui::Event::Key { key, physical_key, pressed: true, repeat, modifiers } => {
                // The number row works on every keyboard, also where it types other signs.
                let k = physical_key.filter(|p| {
                    matches!(
                        p,
                        K::Num0 | K::Num1 | K::Num2 | K::Num3 | K::Num4 | K::Num5 | K::Num6 | K::Num7 | K::Num8 | K::Num9 | K::Equals
                    )
                });
                Some((combo(&key_name(k.unwrap_or(*key))?, *modifiers), *repeat))
            }
            // These three arrive as events of their own.
            egui::Event::Copy => Some((combo("C", i.modifiers | egui::Modifiers::COMMAND), false)),
            egui::Event::Cut => Some((combo("X", i.modifiers | egui::Modifiers::COMMAND), false)),
            egui::Event::Paste(_) => Some((combo("V", i.modifiers | egui::Modifiers::COMMAND), false)),
            _ => None,
        };
        i.events.iter().filter_map(of).collect()
    })
}
impl App {
    pub fn undo(&mut self) {
        self.doc.undo();
        self.after_jump();
    }
    pub fn redo(&mut self) {
        self.doc.redo();
        self.after_jump();
    }
    /// After stepping through history, things that were selected may be gone.
    pub fn after_jump(&mut self) {
        let s = self.seq().clone();
        let there: Ids = s.clips().map(|c| c.id.clone()).collect();
        self.ui.sel.retain(|i| there.contains(i));
        self.check_keys();
        self.ui.sel_trans = None;
        let p = self.doc.p.clone();
        self.ui.sel_media.retain(|i| p.media.contains_key(i));
        if self.source.as_ref().is_some_and(|s| !p.media.contains_key(&s.media.id)) {
            self.drop_source();
        }
    }
    pub fn keys_of(&self, id: &str) -> Vec<String> {
        self.prefs.keys.get(id).cloned().unwrap_or_else(|| command(id).usual().iter().map(|k| k.to_string()).collect())
    }
    /// The shortcut in brackets, for hints.
    pub fn hint(&self, text: &str, id: &str) -> String {
        self.keys_of(id).first().map_or_else(|| text.into(), |k| format!("{text} ({k})"))
    }
    pub fn shortcuts(&mut self) {
        if self.ui.dialog.is_some() {
            return;
        }
        let typing = self.ctx.egui_wants_keyboard_input();
        let focus = self.ctx.memory(|m| m.focused().is_some());
        for (k, repeat) in pressed(&self.ctx) {
            let Some(c) = COMMANDS.iter().filter(|c| c.fits(suite::me())).find(|c| self.keys_of(c.id).contains(&k)) else { continue };
            let always = matches!(k.as_str(), "Ctrl+S" | "Ctrl+O" | "Ctrl+E" | "Ctrl+M" | "Ctrl+I" | "F11" | "Shift+F11" | "F1");
            if typing && !always || focus && matches!(k.as_str(), "Enter" | "Space" | "Escape") && !typing && k != "Space" {
                continue;
            }
            let ok = ["back", "fwd", "nudge", "z", "undo", "redo", "prev", "next"].iter().any(|p| c.id.starts_with(p));
            if !repeat || ok {
                // The keys belong to the timeline from here on, not to a button that was clicked before.
                self.ctx.memory_mut(|m| {
                    if let Some(f) = m.focused().filter(|_| !typing) {
                        m.surrender_focus(f);
                    }
                });
                (c.run)(self);
            }
        }
    }
}
