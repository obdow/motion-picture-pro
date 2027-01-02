//! The timeline: tracks, clips, and everything the mouse does with them.
use super::desk::Panel;
use super::pre::*;
use super::shell::{cmd, item, plain, tag};
use crate::anim;
use crate::library::Peaks;
use crate::looks::LOOKS;
use crate::ops::{Ids, Limits, Trim, linked};
use crate::smart::{Follow, Pace};
use std::collections::BTreeSet;

const RULER: f32 = 26.0;
const HEAD: f32 = 156.0;
const GAP: f32 = 2.0;
/// Height of a row of keyframes.
pub const LANE: f32 = 18.0;
const VC: Color32 = Color32::from_rgb(0x3f, 0x6b, 0x78);
const AC: Color32 = Color32::from_rgb(0x45, 0x6b, 0x4a);
const TC: Color32 = Color32::from_rgb(0x6d, 0x54, 0x87);
const GC: Color32 = Color32::from_rgb(0x7a, 0x62, 0x36);
const SC: Color32 = Color32::from_rgb(0x5b, 0x4a, 0x76);
const CC: Color32 = Color32::from_rgb(0x8a, 0x5a, 0x3a);
const NC: Color32 = Color32::from_rgb(0x3d, 0x5a, 0x86);
const LOST: Color32 = Color32::from_rgb(0x7a, 0x2f, 0x2a);

struct Row {
    t: Arc<Track>,
    y: f32,
    /// The height of the clips. Rows for keyframes come below.
    h: f32,
    lanes: usize,
}
impl Row {
    fn full(&self) -> f32 {
        self.h + self.lanes as f32 * LANE
    }
}
struct Rows {
    list: Vec<Row>,
    total: f32,
    split: f32,
}
/// The settings in every row of keyframes below a clip.
fn lanes_of(a: &App, c: &Clip) -> Vec<Vec<Spot>> {
    if a.seq().graphic {
        return super::layers::lines(a, c).into_iter().map(|l| l.spots).collect();
    }
    anim::moving(c).into_iter().map(|s| vec![s]).collect()
}
/// Rows for the current workspace: Color keeps only pictures, Audio only sound.
/// What a clip is called on the timeline. Titles show their words.
pub fn title_of(c: &Clip) -> String {
    match &c.text {
        Some(t) if !t.text.trim().is_empty() && (!crate::suite::graphics() || matches!(c.name.as_str(), "" | "Text" | "Title")) => {
            t.text.replace('\n', " ")
        }
        _ => c.name.clone(),
    }
}
fn rows(app: &App) -> Rows {
    let (s, w, open) = (app.seq(), app.ui.workspace, &app.ui.lanes);
    let of = |k| s.tracks.iter().filter(move |t| t.kind == k).cloned();
    let (mut v, mut a, mut c): (Vec<_>, Vec<_>, Vec<_>) =
        (of(TrackKind::Video).rev().collect(), of(TrackKind::Audio).collect(), of(TrackKind::Caption).collect());
    if w == Workspace::Color {
        let used: Vec<_> = v.iter().filter(|t| !t.clips.is_empty()).cloned().collect();
        v = if used.is_empty() { v.into_iter().next_back().into_iter().collect() } else { used };
        (a, c) = (vec![], vec![]);
    }
    if w == Workspace::Audio {
        (v, c) = (vec![], vec![]);
    }
    let (mut y, mut list) = (0.0, vec![]);
    if s.graphic {
        for t in v.into_iter().chain(a) {
            let lanes = t.clips.first().map_or(0, |c| super::layers::lines(app, c).len());
            let r = Row { t, y, h: super::layers::ROW, lanes };
            y += r.full();
            list.push(r);
        }
        return Rows { list, total: y + 60.0, split: y };
    }
    let mut put = |t: Arc<Track>, y: &mut f32| {
        let h = t.height as f32;
        // One empty row shows that they are open.
        let lanes = if open.contains(&t.id) { t.clips.iter().map(|c| anim::moving(c).len()).max().unwrap_or(0).max(1) } else { 0 };
        let r = Row { t, y: *y, h, lanes };
        *y += r.full() + GAP;
        list.push(r);
    };
    c.into_iter().chain(v).for_each(|t| put(t, &mut y));
    let split = y;
    y += 6.0;
    a.into_iter().for_each(|t| put(t, &mut y));
    Rows { list, total: y + 40.0, split }
}
// The line for the volume: 0 dB lies at 62 % of the height.
fn gain_y(db: f64, h: f32) -> f32 {
    let u = if db >= 0.0 { 0.62 + 0.38 * db / 12.0 } else { 0.62 * (1.0 - (db / -48.0).min(1.0)).powf(1.5) };
    h - 3.0 - u as f32 * (h - 20.0)
}
fn gain_at(y: f32, h: f32) -> f64 {
    let u = (((h - 3.0 - y) / (h - 20.0)) as f64).clamp(0.0, 1.0);
    if u >= 0.62 {
        (u - 0.62) / 0.38 * 12.0
    } else if u <= 0.0 {
        -96.0
    } else {
        -48.0 * (1.0 - (u / 0.62).powf(1.0 / 1.5))
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone {
    Body,
    In,
    Out,
    FadeIn,
    FadeOut,
    Gain(Option<usize>),
}
#[derive(Default)]
struct Hit {
    row: Option<usize>,
    f: f64,
    clip: Option<Arc<Clip>>,
    zone: Option<Zone>,
    /// A transition, and which end of it.
    trans: Option<(Transition, Option<Edge>)>,
    /// A row of keyframes: which one, its settings, and the keyframes under the mouse.
    lane: Option<(usize, Vec<Spot>, Vec<Dot>)>,
}
/// Where the timeline is on screen, and which part of it is shown.
#[derive(Clone, Copy)]
struct View {
    r: Rect,
    zoom: f64,
    sx: f64,
    sy: f32,
}
impl View {
    fn x(&self, f: f64) -> f32 {
        self.r.left() + (f * self.zoom - self.sx) as f32
    }
    fn f(&self, x: f32) -> f64 {
        ((x - self.r.left()) as f64 + self.sx) / self.zoom
    }
    fn top(&self) -> f32 {
        self.r.top() + RULER - self.sy
    }
}
/// The keyframes of these settings at one moment.
fn dots_at(c: &Clip, l: &[Spot], t: f64) -> Vec<Dot> {
    let has = |s: &&Spot| s.get(c).and_then(|p| p.keys().iter().find(|k| anim::same(k.t, t)));
    l.iter().filter_map(|s| has(&s).map(|k| Dot { clip: c.id.clone(), spot: s.clone(), t: k.t })).collect()
}
fn hit(a: &App, v: &View, rows: &Rows, p: Pos2) -> Hit {
    let mut h = Hit { f: v.f(p.x), ..Default::default() };
    if p.y < v.r.top() + RULER {
        return h;
    }
    let y = p.y - v.top();
    let Some(i) = rows.list.iter().position(|r| y >= r.y && y < r.y + r.full()) else { return h };
    h.row = Some(i);
    let (row, ly) = (&rows.list[i], y - rows.list[i].y);
    if ly >= row.h {
        let i = ((ly - row.h) / LANE) as usize;
        // Keyframes at the very edge of a clip can also be grabbed from beside it.
        let l = || row.t.clips.iter().map(|c| (c, (v.x(c.start as f64), v.x(c.end() as f64))));
        let near = |c: &Clip| {
            let l = lanes_of(a, c).into_iter().nth(i)?;
            let d = |t: &f64| (v.x(c.start as f64 + t) - p.x).abs();
            let t = super::layers::times(c, &l).into_iter().filter(|k| d(k) < 7.0).min_by(|a, b| d(a).total_cmp(&d(b)))?;
            Some((l, t, d(&t)))
        };
        let at = l().filter(|(_, x)| (x.0 - 7.0..x.1 + 7.0).contains(&p.x)).filter_map(|(c, _)| near(c).map(|n| (c, n)));
        if let Some((c, (l, t, _))) = at.min_by(|a, b| a.1.2.total_cmp(&b.1.2)) {
            h.clip = Some(c.clone());
            h.lane = Some((i, l.clone(), dots_at(c, &l, t)));
        } else {
            h.clip = l().find(|(_, x)| (x.0..x.1).contains(&p.x)).map(|x| x.0.clone());
            h.lane = Some((i, h.clip.as_ref().and_then(|c| lanes_of(a, c).into_iter().nth(i)).unwrap_or_default(), vec![]));
        }
        return h;
    }
    for t in &row.t.transitions {
        let Some((s, e)) = row.t.trans_range(t) else { continue };
        let (s, e) = (v.x(s as f64), v.x(e as f64));
        if p.x >= s - 2.0 && p.x <= e + 2.0 {
            let end = if p.x < s + 5.0 {
                Some(Edge::In)
            } else if p.x > e - 5.0 {
                Some(Edge::Out)
            } else {
                None
            };
            h.trans = Some((t.clone(), end));
            return h;
        }
    }
    let span = |c: &Clip| (v.x(c.start as f64), v.x(c.end() as f64));
    let near = |c: &&Arc<Clip>| (span(c).0 - 3.0..=span(c).1 + 3.0).contains(&p.x);
    let inside = |c: &&Arc<Clip>| (span(c).0..span(c).1).contains(&p.x);
    let l = &row.t.clips;
    let Some(c) = l.iter().find(inside).or_else(|| l.iter().rfind(near)) else { return h };
    h.clip = Some(c.clone());
    let (s, e) = span(c);
    let (edge, sound) = (8f32.min((e - s) / 3.0), row.t.kind == TrackKind::Audio && row.h > 32.0);
    if sound && a.ui.sel.contains(&c.id) && ly > 11.0 && ly < 24.0 && e - s > 24.0 {
        let at = |f: f64| (f * v.zoom) as f32;
        if (p.x - (s + at(c.audio.fade_in)).clamp(s + 4.0, e - 4.0)).abs() < 7.0 {
            h.zone = Some(Zone::FadeIn);
            return h;
        }
        if (p.x - (e - at(c.audio.fade_out)).clamp(s + 4.0, e - 4.0)).abs() < 7.0 {
            h.zone = Some(Zone::FadeOut);
            return h;
        }
    }
    h.zone = Some(if p.x < s + edge {
        Zone::In
    } else if p.x > e - edge {
        Zone::Out
    } else if sound {
        let g = &c.audio.gain;
        let key = g
            .keys()
            .iter()
            .position(|k| (v.x(c.start as f64 + k.t) - p.x).abs() < 6.0 && (gain_y(k.v, row.h - 2.0) + 1.0 - ly).abs() < 7.0);
        let line = (gain_y(g.at(h.f - c.start as f64), row.h - 2.0) + 1.0 - ly).abs() < 4.0;
        if key.is_some() || line { Zone::Gain(key) } else { Zone::Body }
    } else {
        Zone::Body
    });
    h
}
/// Beats of the music, as frames of the timeline.
pub fn beats(p: &Project, s: &Sequence) -> Vec<i64> {
    let fps = s.fps.val();
    let mut out = vec![];
    for c in s.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        let Some(b) = p.media_of(c).and_then(|m| m.beats.as_ref()) else { continue };
        let end = c.src_in + c.source_span(fps);
        out.extend(
            b.t.iter()
                .filter(|x| **x >= c.src_in && **x <= end)
                .map(|x| c.start + ((x - c.src_in) * fps / c.speed.num().unwrap_or(1.0).max(0.01)).round() as i64),
        );
    }
    out.sort();
    out
}

// ---- dragging ----------------------------------------------------------------------------
#[derive(Clone)]
enum Mode {
    Scroll(f64, f64),
    Marker(Marker),
    Scrub,
    Band {
        from: (f64, f32),
        add: Vec<Id>,
    },
    /// Selects keyframes with a frame.
    KeyBand {
        from: (f64, f32),
        add: Vec<Dot>,
    },
    /// Moves keyframes, or copies of them. The first one was grabbed.
    Keys {
        dots: Vec<Dot>,
        copy: bool,
        was: bool,
        keys: bool,
    },
    Transition {
        track: Id,
        t: Transition,
        edge: Edge,
    },
    Fade(Arc<Clip>, bool),
    Gain {
        c: Arc<Clip>,
        key: Option<usize>,
        h: f32,
        y: f32,
        at: i64,
    },
    Slip(Ids, bool),
    Trim {
        c: Arc<Clip>,
        ids: Ids,
        edge: Edge,
        how: Trim,
    },
    Move {
        c: Arc<Clip>,
        ids: Ids,
        kind: TrackKind,
        track: Id,
        copy: bool,
        was: bool,
        keys: bool,
    },
}
#[derive(Clone)]
struct Drag {
    mode: Mode,
    /// Where it began: the mouse, and the frame under it.
    p0: Pos2,
    f0: f64,
    base: Arc<Sequence>,
    points: Arc<Vec<i64>>,
    moved: bool,
    copies: Vec<Id>,
}
#[derive(Clone, Default)]
struct State {
    drag: Option<Drag>,
    snap: Option<i64>,
    tip: Option<(Pos2, String)>,
    band: Option<Rect>,
    typing: Option<String>,
    menu: Option<Pos2>,
}
/// Moves the edges to a point nearby. Gives back the changed distance.
fn snapped(st: &mut State, v: &View, d: f64, edges: &[i64], points: &[i64], on: bool) -> f64 {
    st.snap = None;
    let (mut best, mut out) = (8.0 / v.zoom, d);
    if on {
        for e in edges {
            // The points are sorted, so only the neighbours count.
            let at = *e as f64 + d;
            let i = points.partition_point(|p| (*p as f64) < at);
            for p in points[i.saturating_sub(1)..(i + 1).min(points.len())].iter() {
                if (at - *p as f64).abs() < best {
                    best = (at - *p as f64).abs();
                    out = (*p - *e) as f64;
                    st.snap = Some(*p);
                }
            }
        }
    }
    out
}
fn points(a: &App, skip: &Ids, playhead: i64) -> Arc<Vec<i64>> {
    let s = a.seq();
    let mut l = s.snap_points(skip, playhead);
    l.extend(beats(&a.doc.p, s));
    l.retain(|x| *x >= 0);
    l.sort();
    l.dedup();
    Arc::new(l)
}
fn signed(f: i64, fps: Fps) -> String {
    format!(
        "{}{}",
        if f > 0 {
            "+"
        } else if f < 0 {
            "-"
        } else {
            ""
        },
        timecode(f.abs(), fps)
    )
}
fn press(a: &mut App, st: &mut State, v: &View, rows: &Rows, p: Pos2, middle: bool, m: egui::Modifiers) {
    a.ui.focus = Focus::Timeline;
    let s = a.seq().clone();
    let tool = a.ui.tool;
    let begin =
        |mode: Mode, points: Arc<Vec<i64>>| Some(Drag { mode, p0: p, f0: v.f(p.x), base: s.clone(), points, moved: false, copies: vec![] });
    let none = Arc::new(vec![]);
    if middle || tool == Tool::Hand {
        st.drag = begin(Mode::Scroll(a.ui.scroll_x, a.ui.scroll_y), none);
        return;
    }
    if p.y < v.r.top() + RULER {
        let k = s.markers.iter().find(|k| (v.x(k.t as f64) - p.x).abs() < 6.0 && p.y > v.r.top() + 11.0);
        if let Some(k) = k.filter(|_| !m.shift) {
            a.doc.begin("Move marker");
            let l = points(a, &Ids::new(), a.playhead());
            st.drag = begin(Mode::Marker(k.clone()), l);
            return;
        }
        a.pause();
        st.drag = begin(Mode::Scrub, points(a, &Ids::new(), -1));
        return;
    }
    let h = hit(a, v, rows, p);
    let row = h.row.map(|i| &rows.list[i]);
    if row.is_some_and(|r| r.t.locked) && !m.shift {
        return a.set_sel([]);
    }
    if let Some((_, _, dots)) = h.lane {
        return press_lane(a, st, v, h.clip, dots, p, m);
    }
    if let Some((t, end)) = &h.trans
        && tool == Tool::Select
    {
        a.set_sel([]);
        a.ui.sel_trans = Some(t.id.clone());
        if let Some(edge) = *end {
            a.doc.begin("Change transition length");
            st.drag = begin(Mode::Transition { track: row.unwrap().t.id.clone(), t: t.clone(), edge }, none);
        }
        return;
    }
    if tool == Tool::Razor {
        if let Some(c) = &h.clip {
            let f = h.f.round() as i64;
            let f = f + snapped(st, v, 0.0, &[f], &[a.playhead()], a.ui.snap && !m.command) as i64;
            st.snap = None;
            let only = if a.ui.link_sel { linked(&s, &[c.id.clone()].into()) } else { [c.id.clone()].into() };
            a.edit_seq("Split", |s| _ = s.split(f, if m.shift { None } else { Some(&only) }));
        }
        return;
    }
    if tool == Tool::Forward {
        let here = row.map(|r| r.t.id.clone());
        let l: Vec<Id> = s
            .tracks
            .iter()
            .filter(|t| !t.locked && (!m.shift || Some(&t.id) == here.as_ref()))
            .flat_map(|t| t.clips.iter().filter(|c| c.end() as f64 > h.f).map(|c| c.id.clone()))
            .collect();
        a.set_sel(l);
    }
    let Some(c) = h.clip else {
        let add = if m.shift { a.ui.sel.clone() } else { vec![] };
        if !m.shift {
            a.set_sel([]);
        }
        st.drag = begin(Mode::Band { from: (h.f, p.y - v.top()), add }, none);
        return;
    };
    let row = row.unwrap();
    let alone = m.alt && !m.command;
    let was = a.ui.sel.contains(&c.id);
    let group = linked(&s, &[c.id.clone()].into());
    let zone = h.zone.unwrap_or(Zone::Body);
    if tool != Tool::Forward {
        if m.shift || m.command {
            if was && zone == Zone::Body {
                let l: Vec<Id> = a.ui.sel.iter().filter(|i| !group.contains(*i)).cloned().collect();
                return a.set_sel(l);
            }
            let mut l = a.ui.sel.clone();
            let more: Vec<Id> =
                if a.ui.link_sel { s.clips().map(|c| c.id.clone()).filter(|i| group.contains(i)).collect() } else { vec![c.id.clone()] };
            l.extend(more.into_iter().filter(|i| !a.ui.sel.contains(i)));
            a.set_sel(l);
        } else if alone {
            a.set_sel([c.id.clone()]);
        } else if !was {
            a.pick([c.id.clone()]);
        }
    }
    let group: Ids = if a.ui.link_sel && !alone { group } else { [c.id.clone()].into() };
    if let Zone::FadeIn | Zone::FadeOut = zone {
        let start = zone == Zone::FadeIn;
        a.doc.begin(if start { "Fade in" } else { "Fade out" });
        st.drag = begin(Mode::Fade(c, start), none);
        return;
    }
    if let Zone::Gain(key) = zone
        && tool == Tool::Select
    {
        let at = (h.f - c.start as f64).round() as i64;
        if m.command || m.alt {
            return a.patch("Adjust volume", &[c.id.clone()], false, |x| match (key, &mut x.audio.gain) {
                (Some(i), Param::Keys(k)) if k.len() > 1 => _ = Arc::make_mut(k).remove(i),
                (Some(i), g) => *g = Param::Num(g.keys()[i].v),
                (None, g) => {
                    let v = g.at(at as f64);
                    g.set_key(at as f64, v, Ease::Linear);
                }
            });
        }
        a.doc.begin("Adjust volume");
        let (hh, g) = (row.h - 2.0, &c.audio.gain);
        let y = gain_y(g.at(key.map_or(at as f64, |i| g.keys()[i].t)), hh);
        st.drag = begin(Mode::Gain { key, h: hh, y, at, c }, none);
        return;
    }
    if let Tool::Slip | Tool::Slide = tool {
        a.doc.begin(if tool == Tool::Slip { "Slip" } else { "Slide" });
        st.drag = begin(Mode::Slip(group, tool == Tool::Slip), none);
        return;
    }
    let edge = match zone {
        Zone::In => Some(Edge::In),
        Zone::Out => Some(Edge::Out),
        _ if matches!(tool, Tool::Ripple | Tool::Roll) => {
            Some(if h.f - (c.start as f64) < c.dur as f64 / 2.0 { Edge::In } else { Edge::Out })
        }
        _ => None,
    };
    if let Some(edge) = edge.filter(|_| tool != Tool::Forward) {
        let how = match tool {
            Tool::Ripple => Trim::Ripple,
            Tool::Select if m.command => Trim::Ripple,
            Tool::Roll => Trim::Roll,
            _ => Trim::Normal,
        };
        a.doc.begin(match how {
            Trim::Normal => "Trim",
            Trim::Ripple => "Ripple trim",
            Trim::Roll => "Roll edit",
        });
        let l = points(a, &group, a.playhead());
        st.drag = begin(Mode::Trim { c, ids: group, edge, how }, l);
        return;
    }
    a.doc.begin(if m.alt { "Duplicate" } else { "Move" });
    let ids = a.sel();
    let l = points(a, &ids, a.playhead());
    let (kind, track) = (row.t.kind, row.t.id.clone());
    st.drag = begin(Mode::Move { c, ids, kind, track, copy: m.alt, was: was && !alone, keys: m.shift || m.command }, l);
}
/// A click into a row of keyframes.
fn press_lane(a: &mut App, st: &mut State, v: &View, c: Option<Arc<Clip>>, dots: Vec<Dot>, p: Pos2, m: egui::Modifiers) {
    let base = a.seq().clone();
    let begin = |mode: Mode, points: Vec<i64>| {
        let (points, base) = (Arc::new(points), base.clone());
        Some(Drag { mode, p0: p, f0: v.f(p.x), base, points, moved: false, copies: vec![] })
    };
    let old = a.ui.keys.clone();
    if let Some(c) = c.as_ref().filter(|c| !a.ui.sel.contains(&c.id)) {
        a.pick([c.id.clone()]);
    }
    let more = m.shift || m.command;
    let Some(dot) = dots.first().cloned() else {
        a.ui.keys = if more { old } else { vec![] };
        let add = a.ui.keys.clone();
        st.drag = begin(Mode::KeyBand { from: (v.f(p.x), p.y - v.top()), add }, vec![]);
        return;
    };
    let was = old.contains(&dot);
    a.ui.keys = match (was, more) {
        (true, true) => return a.ui.keys = old.into_iter().filter(|d| !dots.contains(d)).collect(),
        (true, false) => old,
        (false, true) => old.into_iter().chain(dots.clone()).collect(),
        (false, false) => dots.clone(),
    };
    let mut dots = a.ui.keys.clone();
    dots.sort_by_key(|d| *d != dot);
    let mut l = (*points(a, &Ids::new(), a.playhead())).clone();
    // Other keyframes of the same clip attract as well.
    if let Some(c) = &c {
        let own = anim::moving(c);
        let of = own.iter().flat_map(|s| s.get(c).into_iter().flat_map(|p| p.keys()).map(move |k| (s, k.t)));
        l.extend(of.filter(|(s, t)| !dots.iter().any(|d| d.spot == **s && d.t == *t)).map(|(_, t)| c.start + t.round() as i64));
    }
    l.sort();
    l.dedup();
    a.doc.begin(if m.alt { "Copy keyframes" } else { "Move keyframes" });
    st.drag = begin(Mode::Keys { dots, copy: m.alt, was, keys: more }, l);
}
fn drag(a: &mut App, st: &mut State, v: &View, rows: &Rows, p: Pos2, m: egui::Modifiers) {
    let Some(mut d) = st.drag.take() else { return };
    // The frame that was grabbed stays under the mouse, also when the timeline scrolls meanwhile.
    let df = v.f(p.x) - d.f0;
    let (fps, snap) = (d.base.fps, a.ui.snap);
    let tip_y = d.p0.y;
    match &d.mode {
        Mode::Scroll(x, y) => {
            a.ui.scroll_x = (x - (p.x - d.p0.x) as f64).max(0.0);
            a.ui.scroll_y = (y - (p.y - d.p0.y) as f64).clamp(0.0, (rows.total - v.r.height() + RULER).max(0.0) as f64);
        }
        Mode::Marker(k) => {
            let to = k.t + snapped(st, v, df.round(), &[k.t], &d.points, snap && !m.command) as i64;
            a.doc.live(|p| {
                if let Some(x) = p.seq_mut().markers.iter_mut().find(|x| x.id == k.id) {
                    x.t = to.max(0);
                }
            });
        }
        Mode::Scrub => {
            let f = v.f(p.x).round().max(0.0) as i64;
            let f = f + snapped(st, v, 0.0, &[f], &d.points, m.command || m.shift) as i64;
            if f != a.playhead() {
                a.seek(f);
                a.program.scrub();
            }
        }
        Mode::Band { from, add } => {
            let (x0, y0, y1) = (v.x(from.0), from.1.min(p.y - v.top()), from.1.max(p.y - v.top()));
            st.band = Some(Rect::from_two_pos(pos2(x0, from.1 + v.top()), p));
            let (f0, f1) = (from.0.min(v.f(p.x)), from.0.max(v.f(p.x)));
            let own = |r: &Row| {
                let l = r.t.clips.iter().filter(|c| (c.start as f64) < f1 && c.end() as f64 > f0);
                l.map(|c| c.id.clone()).collect::<Vec<_>>()
            };
            let l: Vec<Id> = rows.list.iter().filter(|r| r.y < y1 && r.y + r.h > y0 && !r.t.locked).flat_map(own).collect();
            a.pick(add.iter().cloned().chain(l.into_iter().filter(|i| !add.contains(i))));
        }
        Mode::KeyBand { from, add } => {
            let b = Rect::from_two_pos(pos2(v.x(from.0), from.1 + v.top()), p);
            st.band = Some(b);
            let mut l = add.clone();
            for r in rows.list.iter().filter(|r| r.lanes > 0 && !r.t.locked) {
                for c in &r.t.clips {
                    for (i, s) in lanes_of(a, c).into_iter().enumerate().flat_map(|(i, l)| l.into_iter().map(move |s| (i, s))) {
                        let y = v.top() + r.y + r.h + (i as f32 + 0.5) * LANE;
                        let ks = s.get(c).into_iter().flat_map(|p| p.keys()).filter(|k| b.contains(pos2(v.x(c.start as f64 + k.t), y)));
                        l.extend(ks.map(|k| Dot { clip: c.id.clone(), spot: s.clone(), t: k.t }).filter(|d| !add.contains(d)));
                    }
                }
            }
            // The graph shows the clip whose keyframes are chosen.
            if let Some(d) = l.first().filter(|d| !a.ui.sel.contains(&d.clip)) {
                a.pick([d.clip.clone()]);
            }
            a.ui.keys = l;
        }
        Mode::Keys { dots, copy, .. } => {
            let Some(c) = d.base.clip(&dots[0].clip) else { return };
            let at = c.start + dots[0].t.round() as i64;
            let n = snapped(st, v, df, &[at], &d.points, snap && !m.shift).round() as i64;
            let n = n.clamp(-(dots[0].t as i64), (c.dur - dots[0].t as i64).max(0)) as f64;
            a.doc.live(|p| {
                anim::each_spot(p.seq_mut(), dots, |c, s, t| s.get_mut(c).into_iter().for_each(|p| p.move_keys(t, n, |v| v, *copy)))
            });
            a.ui.keys = dots.iter().map(|d| Dot { t: d.t + n, ..d.clone() }).collect();
            st.tip = Some((pos2(p.x, tip_y), format!("{}   {}", timecode(at + n as i64, fps), signed(n as i64, fps))));
        }
        Mode::Transition { track, t, edge } => {
            let both = if t.left.is_some() && t.right.is_some() { 2 } else { 1 };
            let n = (t.dur + df.round() as i64 * if *edge == Edge::In { -1 } else { 1 } * both).max(2);
            let got = a.doc.live(|p| {
                let s = p.seq_mut();
                let x = s.track_mut(track)?.transitions.iter_mut().find(|x| x.id == t.id)?;
                x.dur = n;
                s.tidy();
                Some(s.track(track)?.transitions.iter().find(|x| x.id == t.id)?.dur)
            });
            st.tip = Some((pos2(p.x, tip_y), format!("{:.2} s", got.unwrap_or(n) as f64 / fps.val())));
        }
        Mode::Fade(c, start) => {
            let f = v.f(p.x);
            let n = (if *start { f - c.start as f64 } else { c.end() as f64 - f }).round().clamp(0.0, c.dur as f64);
            a.doc.live(|p| {
                if let Some(x) = p.seq_mut().clip_mut(&c.id) {
                    *(if *start { &mut x.audio.fade_in } else { &mut x.audio.fade_out }) = n;
                }
            });
            st.tip = Some((pos2(p.x, tip_y), format!("{:.2} s", n / fps.val())));
        }
        Mode::Gain { c, key, h, y, at } => {
            let mut g = gain_at(y + p.y - d.p0.y, *h);
            g = if g.abs() < 0.6 { 0.0 } else { (g * 10.0).round() / 10.0 };
            let old = &c.audio.gain;
            let new = match (key, old) {
                (_, Param::Num(_)) => Param::Num(g),
                (Some(i), Param::Keys(k)) => {
                    let mut k = (**k).clone();
                    (k[*i].v, k[*i].t) = (g, (k[*i].t + df).round());
                    k.sort_by(|a, b| a.t.total_cmp(&b.t));
                    Param::Keys(Arc::new(k))
                }
                (None, Param::Keys(k)) => {
                    let by = g - old.at(*at as f64);
                    Param::Keys(Arc::new(k.iter().map(|k| Key { v: (k.v + by).clamp(-96.0, 12.0), ..*k }).collect()))
                }
            };
            a.doc.live(|p| {
                if let Some(x) = p.seq_mut().clip_mut(&c.id) {
                    x.audio.gain = new;
                }
            });
            st.tip = Some((p, format!("{}{g:.1} dB", if g > 0.0 { "+" } else { "" })));
        }
        Mode::Slip(ids, slip) => {
            let n = df.round() as i64;
            let lim = Limits::of(&a.doc.p);
            a.doc.live(|p| {
                let s = p.seq_mut();
                ids.iter().for_each(|id| if *slip { s.slip(&lim, id, n) } else { s.slide(&lim, id, n) });
            });
            st.tip = Some((pos2(p.x, tip_y), signed(n, fps)));
        }
        Mode::Trim { c, ids, edge, how } => {
            let at = |c: &Clip| if *edge == Edge::In { c.start } else { c.end() };
            let n = snapped(st, v, df, &[at(c)], &d.points, snap && !m.shift).round() as i64;
            let lim = Limits::of(&a.doc.p);
            let base = d.base.clone();
            let r = a.doc.live(|p| {
                let s = p.seq_mut();
                if *how == Trim::Ripple {
                    return s.ripple_trim(&lim, ids, *edge, n);
                }
                let same = ids.iter().filter(|i| base.clip(i).is_some_and(|x| at(x) == at(c)));
                same.fold(0, |_, i| s.trim(&lim, i, *edge, n, *how))
            });
            let len = a.seq().clip(&c.id).map_or(String::new(), |c| timecode(c.dur, fps));
            st.tip = Some((pos2(p.x, tip_y), format!("{}   {len}", signed(r, fps))));
        }
        Mode::Move { c, ids, kind, track, copy, .. } => {
            let edges: Vec<i64> = d.base.clips().filter(|c| ids.contains(&c.id)).flat_map(|c| [c.start, c.end()]).collect();
            let n = snapped(st, v, df, &edges, &d.points, snap && !m.shift).round() as i64;
            let y = p.y - v.top();
            let same: Vec<&Row> = rows.list.iter().filter(|r| r.t.kind == *kind).collect();
            let to = same.iter().find(|r| y < r.y + r.full() + GAP).or(same.last()).map_or(track, |r| &r.t.id);
            let all: Vec<&Id> = d.base.tracks.iter().filter(|t| t.kind == *kind).map(|t| &t.id).collect();
            let i = |id: &Id| all.iter().position(|x| *x == id).unwrap_or(0) as i64;
            // Layers change their order in the list, not here.
            let dt = if d.base.graphic { 0 } else { i(to) - i(track) };
            let (dv, da) = (if *kind == TrackKind::Video { dt } else { 0 }, if *kind == TrackKind::Audio { dt } else { 0 });
            d.copies = a.doc.live(|p| p.seq_mut().move_clips(ids, n, dv, da, *copy));
            st.tip = Some((p, timecode((c.start + n).max(0), fps)));
        }
    }
    st.drag = Some(d);
}
fn release(a: &mut App, st: &mut State) {
    let Some(d) = st.drag.take() else { return };
    a.doc.commit();
    match d.mode {
        Mode::Marker(k) if !d.moved => a.seek(k.t),
        Mode::Move { copy: true, .. } if d.moved => a.set_sel(d.copies),
        Mode::Keys { dots, was: true, keys: false, .. } if !d.moved => {
            // The others in the same row stay with it.
            let c = a.seq().clip(&dots[0].clip).cloned();
            let row = c.and_then(|c| Some(dots_at(&c, lanes_of(a, &c).iter().find(|l| l.contains(&dots[0].spot))?, dots[0].t)));
            a.ui.keys = row.unwrap_or(vec![dots[0].clone()]);
        }
        Mode::Move { c, was: true, keys: false, .. } if !d.moved => a.pick([c.id.clone()]),
        _ => {}
    }
    (st.snap, st.tip, st.band) = (None, None, None);
}

// ---- drawing ------------------------------------------------------------------------------
pub fn color_of(p: &Project, c: &Clip, t: &Track) -> Color32 {
    if let Some(l) = &c.label {
        return hex(l);
    }
    match (t.kind, c.kind) {
        (TrackKind::Caption, _) => CC,
        (TrackKind::Audio, _) => AC,
        (_, ClipKind::Text | ClipKind::Shape) => TC,
        (_, ClipKind::Adjustment) => SC,
        (_, ClipKind::Solid) => GC,
        _ if p.media_of(c).is_some_and(|m| m.sequence_id.is_some()) => NC,
        _ => VC,
    }
}
fn white(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}
fn bar_mesh(m: &mut Mesh, x0: f32, x1: f32, y0: f32, y1: f32, c: Color32) {
    m.add_colored_rect(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)), c);
}
#[allow(clippy::too_many_arguments)]
fn wave(p: &Painter, pk: &Peaks, c: &Clip, v: &View, r: Rect, fps: f64, seen: (f32, f32), fade: f32) {
    let h = r.height() - 16.0;
    let mid = r.top() + 15.0 + h / 2.0;
    let gain = |v: f64| 10f64.powf(v / 20.0) as f32;
    let fixed = c.audio.gain.num().map(gain);
    let col = Color32::from_rgba_unmultiplied(214, 238, 214, (209.0 * fade) as u8);
    let mut m = Mesh::default();
    let step = 1.0 / p.ctx().pixels_per_point().max(1.0);
    let n = pk.high.len() as i64;
    let mut x = (seen.0 / step).floor() * step;
    // With a steady speed the place in the file moves by the same amount with every pixel.
    let at = |x: f32| c.source_time(((x - r.left()) as f64) / v.zoom, fps) * Peaks::PER_SECOND;
    let steady = c.speed.num().map(|_| (at(x), at(x + step) - at(x)));
    let x0 = x;
    while x < seen.1 {
        let l = (x - r.left()) as f64 / v.zoom;
        let (s, e) = match steady {
            Some((s, d)) => {
                let i = ((x - x0) / step) as f64;
                (s + d * i, s + d * (i + 1.0))
            }
            None => (at(x), at(x + step)),
        };
        let (s, e) = (s.min(e), s.max(e));
        let (i0, i1) = ((s.floor() as i64).max(0), (e.floor() as i64).min(n - 1));
        let (mut lo, mut hi) = (0i8, 0i8);
        let inc = ((i1 - i0) / 24).max(1);
        let mut i = i0;
        while i <= i1.max(i0) && i < n {
            lo = lo.min(pk.low[i as usize]);
            hi = hi.max(pk.high[i as usize]);
            i += inc;
        }
        let mut q = fixed.unwrap_or_else(|| gain(c.audio.gain.at(l)));
        let (fi, fo, left) = (c.audio.fade_in, c.audio.fade_out, c.dur as f64 - l);
        if fi > 0.0 && l < fi {
            q *= (l / fi).max(0.0) as f32;
        }
        if fo > 0.0 && left < fo {
            q *= (left / fo).max(0.0) as f32;
        }
        let (up, down) = ((hi as f32 / 127.0 * q).min(1.0), (-(lo as f32) / 127.0 * q).min(1.0));
        let y = mid - up * h / 2.0;
        bar_mesh(&mut m, x, x + step, y, (mid + down * h / 2.0).max(y + 0.6), col);
        x += step;
    }
    p.add(Shape::mesh(m));
}
fn triangle(p: &Painter, l: [Pos2; 3], c: Color32) {
    p.add(Shape::convex_polygon(l.to_vec(), c, Stroke::NONE));
}
fn clip(a: &mut App, ui: &Ui, p: &Painter, v: &View, c: &Clip, row: &Row, fade: f32, on: bool) {
    let y = v.top() + row.y + 1.0;
    let (x0, x1) = (v.x(c.start as f64), v.x(c.end() as f64));
    let r = Rect::from_min_max(pos2(x0, y), pos2(x1.max(x0 + 1.5), y + row.h - 2.0));
    let (w, h, fps) = (r.width(), r.height(), a.fps());
    let seen = (r.left().max(v.r.left()), r.right().min(v.r.right()));
    let m = a.doc.p.media_of(c).cloned();
    let off = m.as_ref().is_some_and(|m| a.offline(&m.id));
    let fade = fade * if c.enabled { 1.0 } else { 0.35 };
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    // Cut to the visible part, because very long rectangles lose precision.
    let shown = Rect::from_min_max(pos2(seen.0 - 4.0, r.top()), pos2(seen.1 + 4.0, r.bottom())).intersect(r);
    p.rect_filled(shown, 0.0, if off { LOST } else { color_of(&a.doc.p, c, &row.t) }.gamma_multiply(fade));
    let picture = row.t.kind == TrackKind::Video;
    if let Some(m) = m.as_ref().filter(|m| picture && m.sequence_id.is_none() && h > 34.0 && w > 12.0 && !off) {
        let th = h - 16.0;
        let tw = th * if m.width > 0.0 { (m.width / m.height.max(1.0)) as f32 } else { 16.0 / 9.0 };
        let every = tw as f64 / v.zoom / fps * c.speed.num().unwrap_or(1.0).max(0.01);
        let proxy = a.proxies.get(&m.id).cloned();
        let mut i = ((seen.0 - r.left()) / tw).floor().max(0.0);
        while r.left() + i * tw < seen.1 {
            let f = ((i as f64 + 0.02) * tw as f64 / v.zoom).min(c.dur as f64 - 1.0);
            if let Some((id, _)) = a.thumbs.get(m, proxy.as_ref(), m.duration, c.source_time(f, fps), every) {
                let q = Rect::from_min_size(pos2(r.left() + i * tw, r.top() + 16.0), vec2(tw, th));
                p.image(id, q, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
            }
            i += 1.0;
        }
    }
    let small = FontId::proportional(11.0);
    if let Some(m) = m.as_ref().filter(|_| row.t.kind == TrackKind::Audio && w > 3.0) {
        match a.status.get(&m.id).and_then(|s| s.peaks.as_ref()) {
            Some(pk) => wave(&p, pk, c, v, r, fps, seen, fade),
            None if m.sequence_id.is_none() && !off && w > 90.0 && m.has_audio => {
                let at = pos2(seen.0 + 8.0, r.top() + 15.0 + (h - 16.0) / 2.0);
                p.text(at, Align2::LEFT_CENTER, "Preparing sound…", small.clone(), white(100));
            }
            None => {}
        }
        if let Some(b) = m.beats.as_ref().filter(|_| c.enabled && !c.reverse)
            && let Some(s) = c.speed.num()
        {
            let mut last = -9.0;
            for t in &b.t[b.t.partition_point(|t| *t < c.src_in)..] {
                let x = r.left() + ((t - c.src_in) * fps / s.max(0.01) * v.zoom) as f32;
                if x > seen.1 {
                    break;
                }
                if x >= seen.0 && x - last >= 4.0 {
                    last = x;
                    p.vline(x, r.top() + 15.0..=r.top() + 20.0, Stroke::new(1.0, white(190)));
                }
            }
        }
        if h > 30.0 {
            let line = Stroke::new(1.0, Color32::from_rgba_unmultiplied(242, 199, 68, 190));
            let g = &c.audio.gain;
            if g.animated() {
                let at = |x: f32| pos2(x, r.top() + gain_y(g.at((x - r.left()) as f64 / v.zoom), h));
                let n = ((seen.1 - seen.0) / 3.0).ceil().max(1.0) as usize;
                p.add(Shape::line((0..=n).map(|i| at(seen.0 + (seen.1 - seen.0) * i as f32 / n as f32)).collect(), line));
                for k in g.keys() {
                    let q = pos2(r.left() + (k.t * v.zoom) as f32, r.top() + gain_y(k.v, h));
                    p.rect_filled(Rect::from_center_size(q, Vec2::splat(6.0)), 0.0, MARK);
                }
            } else {
                p.hline(seen.0..=seen.1, (r.top() + gain_y(g.at(0.0), h)).round() + 0.5, line);
            }
            let (fi, fo) = ((c.audio.fade_in * v.zoom) as f32, (c.audio.fade_out * v.zoom) as f32);
            let dark = Color32::from_black_alpha(90);
            let t = r.top() + 15.0;
            if fi > 0.0 {
                triangle(&p, [pos2(r.left(), t), pos2(r.left() + fi, t), r.left_bottom()], dark);
            }
            if fo > 0.0 {
                triangle(&p, [pos2(r.right() - fo, t), pos2(r.right(), t), r.right_bottom()], dark);
            }
            if on && w > 24.0 {
                for x in [r.left() + fi, r.right() - fo] {
                    p.circle_filled(pos2(x.clamp(r.left() + 4.0, r.right() - 4.0), r.top() + 17.0), 3.5, Color32::WHITE);
                }
            }
        }
    }
    if h > 18.0 {
        p.rect_filled(shown.with_max_y(r.top() + 15.0), 0.0, Color32::from_black_alpha(72));
    }
    if w > 22.0 {
        let mut x = seen.0.max(r.left()) + 5.0;
        let mut signs = vec![];
        match &c.speed {
            Param::Num(s) if *s == 0.0 => signs.push("Freeze".to_string()),
            Param::Num(s) if *s != 1.0 => signs.push(format!("{:.0}%", s * 100.0)),
            Param::Keys(_) => signs.push("Ramp".into()),
            _ => {}
        }
        if c.reverse {
            signs.push("Reversed".into());
        }
        if let Some(n) = c.angle.filter(|_| m.as_ref().is_some_and(|m| m.angles.is_some())) {
            signs.push(format!("Angle {}", n + 1));
        }
        if off {
            signs.push("Missing file".into());
        }
        if c.effects.iter().any(|e| e.enabled)
            || c.grade.as_ref().is_some_and(|g| g.enabled)
            || !c.masks.is_empty()
            || !c.audio.fx.is_empty()
        {
            p.rect_filled(Rect::from_min_size(pos2(x, r.top() + 4.5), Vec2::splat(6.0)), 0.0, MARK);
            x += 11.0;
        }
        let name = title_of(c);
        fonts_for(ui.ctx(), &name);
        let t = if signs.is_empty() { name } else { format!("[{}] {name}", signs.join(", ")) };
        let t: String = t.chars().take(((r.right() - x) / 4.0).max(1.0) as usize + 2).collect();
        let y = r.top() + if h > 18.0 { 7.5 } else { h / 2.0 };
        p.text(pos2(x, y), Align2::LEFT_CENTER, t, small, white((242.0 * fade.max(0.5)) as u8));
    }
    if on && picture {
        let mut ks = BTreeSet::new();
        let mut add = |q: &Param| q.keys().iter().for_each(|k| _ = ks.insert(k.t as i64));
        c.tf_params().into_iter().for_each(&mut add);
        c.effects.iter().flat_map(|e| e.params.values()).for_each(|x| {
            if let Value::P(q) = x {
                add(q)
            }
        });
        add(&c.speed);
        if let Some(g) = &c.grade {
            g.nodes.iter().flat_map(|n| n.params()).for_each(&mut add);
        }
        for m in &c.masks {
            [&m.x, &m.y, &m.w, &m.h, &m.rotation, &m.feather, &m.opacity].into_iter().for_each(&mut add);
            m.expand.iter().chain(&m.radius).for_each(&mut add);
        }
        for t in ks {
            let q = pos2(r.left() + (t as f64 * v.zoom) as f32, r.bottom() - 5.0);
            p.add(Shape::convex_polygon(
                vec![q - vec2(0.0, 4.0), q + vec2(4.0, 0.0), q + vec2(0.0, 4.0), q - vec2(4.0, 0.0)],
                MARK,
                Stroke::NONE,
            ));
        }
    }
    let s = if on { Stroke::new(2.0, MARK) } else { Stroke::new(1.0, Color32::from_black_alpha(140)) };
    let edge = Rect::from_min_max(pos2(r.left().max(seen.0 - 9.0), r.top()), pos2(r.right().min(seen.1 + 9.0), r.bottom()));
    p.rect_stroke(edge, 0.0, s, StrokeKind::Inside);
}
/// A keyframe. Its shape tells how the movement passes it, like in other editors.
pub fn sign(p: &Painter, at: Pos2, s: f32, w: Option<Way>, c: Color32, on: bool) {
    let q = |l: &[(f32, f32)]| l.iter().map(|(x, y)| at + vec2(*x, *y) * s).collect::<Vec<_>>();
    let glass = [(-1.0, -1.0), (-1.0, 1.0), (0.0, 0.0), (1.0, 1.0), (1.0, -1.0), (0.0, 0.0)];
    let (left, right) = (&glass[..3], &glass[3..]);
    let (pl, pr) = ([(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0)], [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0)]);
    let parts: Vec<Vec<Pos2>> = match w {
        Some(Way::Linear) => vec![q(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)])],
        Some(Way::Hold) => vec![q(&[(-0.8, -0.8), (0.8, -0.8), (0.8, 0.8), (-0.8, 0.8)])],
        Some(Way::Ease) => vec![q(left), q(right)],
        Some(Way::In) => vec![q(left), q(&pr)],
        Some(Way::Out) => vec![q(&pl), q(right)],
        None => {
            p.circle_filled(at, s * 0.85, c);
            vec![]
        }
    };
    parts.into_iter().for_each(|l| _ = p.add(Shape::convex_polygon(l, c, Stroke::NONE)));
    if on {
        p.circle_stroke(at, s + 2.5, Stroke::new(1.5, Color32::WHITE));
    }
}
/// The rows with the keyframes of one clip.
fn lanes(a: &App, p: &Painter, v: &View, c: &Clip, row: &Row, on: bool) {
    let (x0, x1) = (v.x(c.start as f64), v.x(c.end() as f64));
    let seen = (x0.max(v.r.left()), x1.min(v.r.right()));
    let (list, graphic) = (lanes_of(a, c), a.seq().graphic);
    let y0 = v.top() + row.y + row.h;
    let field = Rect::from_min_max(pos2(x0.max(seen.0 - 4.0), y0), pos2(x1.min(seen.1 + 4.0), y0 + row.lanes as f32 * LANE - 1.0));
    p.rect_filled(
        field,
        0.0,
        Color32::from_gray(if graphic {
            0x24
        } else if on {
            0x30
        } else {
            0x2a
        }),
    );
    let inside = p.with_clip_rect(field.intersect(p.clip_rect()));
    let font = FontId::proportional(10.5);
    if list.is_empty() {
        inside.text(pos2(seen.0 + 5.0, y0 + LANE / 2.0), Align2::LEFT_CENTER, "No keyframes", font, white(70));
        return;
    }
    for (i, s) in list.iter().enumerate() {
        let y = y0 + (i as f32 + 0.5) * LANE;
        let k: Vec<Key> = match &s[..] {
            [s] => s.get(c).map_or(vec![], |p| p.keys().to_vec()),
            l => {
                let at = |t: f64| l.iter().filter_map(|s| s.get(c)?.keys().iter().find(|k| anim::same(k.t, t)).copied()).next();
                super::layers::times(c, l).into_iter().filter_map(at).collect()
            }
        };
        let k = &k[..];
        p.hline(field.x_range(), y + LANE / 2.0 - 0.5, Stroke::new(1.0, Color32::from_gray(0x22)));
        let x = |k: &Key| v.x(c.start as f64 + k.t);
        let color = if on { MARK } else { MARK.gamma_multiply(0.65) };
        if let [first, .., last] = k {
            inside.hline(x(first).max(seen.0 - 2.0)..=x(last).min(seen.1 + 2.0), y, Stroke::new(1.0, color.gamma_multiply(0.45)));
        }
        let name = if graphic { String::new() } else { s[0].name(c) };
        let g = inside.layout_no_wrap(name, font.clone(), white(if on { 190 } else { 130 }));
        // The name stands in the first gap between the keyframes that is wide enough.
        let mut left = seen.0 + 11.0;
        for q in k.iter().map(x).filter(|q| *q > seen.0 - 8.0) {
            if q - 7.0 > left + g.size().x {
                break;
            }
            left = left.max(q + 10.0);
        }
        if left + g.size().x > seen.1 {
            left = seen.0 + 11.0;
        }
        let b = Rect::from_min_size(pos2(left, y - g.size().y / 2.0), g.size());
        if !graphic {
            inside.rect_filled(b.expand2(vec2(2.0, 0.0)), 2.0, Color32::from_rgba_unmultiplied(0x2c, 0x2c, 0x2c, 215));
        }
        inside.galley(b.min, g, Color32::WHITE);
        for (j, q) in k.iter().enumerate() {
            let at = pos2(x(q), y);
            if at.x < v.r.left() - 8.0 || at.x > v.r.right() + 8.0 || q.t < -0.5 || q.t > c.dur as f64 + 0.5 {
                continue;
            }
            let chosen = !a.ui.keys.is_empty() && a.ui.keys.iter().any(|d| d.clip == c.id && s.contains(&d.spot) && anim::same(d.t, q.t));
            sign(p, at, 5.0, anim::way(k, j), if chosen { Color32::WHITE } else { color }, chosen);
        }
    }
}
/// What a click with the right button offers for keyframes.
pub fn key_menu(a: &mut App, ui: &mut Ui) {
    let k = a.ui.keys.clone();
    let first = k.first().and_then(|d| Some((d.clone(), a.seq().clip(&d.clip)?.clone())));
    let now = first.as_ref().and_then(|(d, c)| {
        let l = d.spot.get(c)?.keys();
        anim::way(l, l.iter().position(|q| anim::same(q.t, d.t))?)
    });
    for (w, n) in WAYS {
        if item(ui, n, "", !k.is_empty(), now == Some(w)) {
            a.ease_keys(w);
        }
    }
    ui.separator();
    cmd(a, ui, "copy", "Copy keyframes", !k.is_empty(), false);
    cmd(a, ui, "paste", "Paste keyframes", !a.copied_keys.is_empty(), false);
    cmd(a, ui, "delete", if k.len() > 1 { "Delete keyframes" } else { "Delete keyframe" }, !k.is_empty(), false);
    ui.separator();
    if plain(ui, "Show in graph", first.is_some()) {
        a.show_graph(first.map(|f| f.0.spot));
    }
}
pub const WAYS: [(Way, &str); 5] =
    [(Way::Linear, "Linear"), (Way::Ease, "Ease"), (Way::In, "Ease in"), (Way::Out, "Ease out"), (Way::Hold, "Hold")];
fn draw(a: &mut App, ui: &Ui, v: &View, rows: &Rows, st: &State, ghost: Option<(i64, i64, Option<usize>, String)>) {
    let s = a.seq().clone();
    let (r, fps) = (v.r, s.fps.val());
    let all = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let p = all.with_clip_rect(r.with_min_y(r.top() + RULER).intersect(ui.clip_rect()));
    let top = v.top();
    p.rect_filled(r, 0.0, Color32::from_gray(0x1c));
    for q in &rows.list {
        let bg = Color32::from_gray(if q.t.locked { 0x20 } else { 0x26 });
        p.rect_filled(Rect::from_min_size(pos2(r.left(), top + q.y), vec2(r.width(), q.full())), 0.0, bg);
    }
    if !a.seq().graphic {
        p.rect_filled(Rect::from_min_size(pos2(r.left(), top + rows.split), vec2(r.width(), 4.0)), 0.0, Color32::from_gray(0x11));
    }
    let clamp = |x: f32| x.clamp(r.left() - 20.0, r.right() + 20.0);
    let range = (s.mark_in.is_some() || s.mark_out.is_some()).then(|| {
        let (i, o) = (s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(s.duration()));
        (v.x(i as f64), v.x(o as f64))
    });
    let tall = |x0: f32, x1: f32| Rect::from_min_max(pos2(clamp(x0), top), pos2(clamp(x1), top + rows.total));
    if let Some((i, o)) = range {
        p.rect_filled(tall(i, o), 0.0, Color32::from_rgba_unmultiplied(242, 199, 68, 18));
    }
    let (f0, f1) = (v.f(r.left()) as i64 - 1, v.f(r.right()) as i64 + 1);
    let sel = a.sel();
    for q in &rows.list {
        if top + q.y > r.bottom() || top + q.y + q.full() < r.top() + RULER {
            continue;
        }
        let fade = if q.t.muted { 0.42 } else { 1.0 };
        // Clips are in order and never overlap, so only the visible ones are looked at.
        let from = q.t.clips.partition_point(|c| c.end() < f0);
        for c in q.t.clips[from..].iter().take_while(|c| c.start <= f1) {
            clip(a, ui, &p, v, c, q, fade, sel.contains(&c.id));
            if q.lanes > 0 {
                lanes(a, &p, v, c, q, sel.contains(&c.id));
            }
        }
        for t in &q.t.transitions {
            let Some((s, e)) = q.t.trans_range(t).filter(|x| x.1 >= f0 && x.0 <= f1) else { continue };
            let on = a.ui.sel_trans.as_ref() == Some(&t.id);
            let b = Rect::from_min_max(pos2(v.x(s as f64), top + q.y + 1.0), pos2(v.x(e as f64), top + q.y + q.h - 1.0));
            p.rect_filled(b, 0.0, if on { Color32::from_rgba_unmultiplied(242, 199, 68, 140) } else { white(70) });
            let l = Stroke::new(1.0, if on { MARK } else { white(140) });
            p.rect_stroke(b, 0.0, l, StrokeKind::Inside);
            p.line_segment(if t.right.is_some() { [b.left_bottom(), b.right_top()] } else { [b.left_top(), b.right_bottom()] }, l);
        }
        if q.t.locked {
            let l = p.with_clip_rect(Rect::from_min_size(pos2(r.left(), top + q.y), vec2(r.width(), q.h)).intersect(p.clip_rect()));
            let mut x = r.left() - q.h - (v.sx % 12.0) as f32;
            while x < r.right() {
                l.line_segment([pos2(x, top + q.y + q.h), pos2(x + q.h, top + q.y)], Stroke::new(2.0, white(13)));
                x += 12.0;
            }
        }
    }
    for (i, o) in &a.ui.red {
        let (i, o) = (v.x(*i as f64), v.x(*o as f64));
        p.rect_filled(tall(i, o.max(i + 1.5)), 0.0, Color32::from_rgba_unmultiplied(214, 72, 60, 97));
    }
    if let Some((f, d, row, label)) = ghost {
        let (y, h) = row.map_or((0.0, 40.0), |i| (rows.list[i].y, rows.list[i].h));
        let b = Rect::from_min_size(pos2(v.x(f as f64), top + y), vec2(((d as f64 * v.zoom) as f32).max(3.0), h));
        p.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(242, 199, 68, 64));
        p.rect_stroke(b, 0.0, Stroke::new(1.0, MARK), StrokeKind::Inside);
        p.text(b.min + vec2(6.0, 10.0), Align2::LEFT_CENTER, label, FontId::proportional(11.0), Color32::WHITE);
    }
    if let Some(b) = st.band {
        p.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(242, 199, 68, 26));
        p.rect_stroke(b, 0.0, Stroke::new(1.0, MARK), StrokeKind::Inside);
    }
    // The ruler. A mark has at least 84 pixels for its number.
    let ruler = r.with_max_y(r.top() + RULER);
    all.rect_filled(ruler, 0.0, Color32::from_gray(0x23));
    let n = fps.round() as i64;
    let steps =
        [1, 2, 5, 10, 15, 30].into_iter().filter(|x| *x < n).chain([1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600].map(|x| x * n));
    let step = steps.into_iter().find(|x| *x as f64 * v.zoom >= 84.0).unwrap_or(7200 * n);
    let sub = step as f64
        / if step % 5 == 0 {
            5.0
        } else if step % 4 == 0 {
            4.0
        } else {
            2.0
        };
    let tick = Stroke::new(1.0, Color32::from_gray(0x4a));
    let mut f = (f0.max(0) / step) * step;
    while f <= f1 {
        let x = v.x(f as f64).round() + 0.5;
        all.vline(x, ruler.bottom() - 11.0..=ruler.bottom(), tick);
        all.text(
            pos2(x + 4.0, ruler.top() + 9.0),
            Align2::LEFT_CENTER,
            timecode(f, s.fps),
            FontId::proportional(11.0),
            Color32::from_gray(0xa8),
        );
        let mut k = sub;
        while k < step as f64 - 0.01 {
            all.vline(v.x(f as f64 + k).round() + 0.5, ruler.bottom() - 5.0..=ruler.bottom(), tick);
            k += sub;
        }
        f += step;
    }
    if let Some((i, o)) = range {
        let b = |x0: f32, x1: f32, h: f32| Rect::from_min_max(pos2(clamp(x0), ruler.bottom() - h), pos2(clamp(x1), ruler.bottom()));
        all.rect_filled(b(i, o, 4.0), 0.0, Color32::from_rgba_unmultiplied(242, 199, 68, 102));
        if s.mark_in.is_some() {
            all.rect_filled(b(i, i + 3.0, 12.0), 0.0, MARK);
        }
        if s.mark_out.is_some() {
            all.rect_filled(b(o - 3.0, o, 12.0), 0.0, MARK);
        }
    }
    if a.previews.seq.as_ref() == Some(&s.id) {
        for c in a.previews.list.iter().filter(|c| c.b >= f0 && c.a <= f1 && !c.empty) {
            let ok = a.previews.have.contains(&c.key);
            if ok || c.heavy {
                let b = Rect::from_min_max(pos2(v.x(c.a as f64), ruler.bottom() - 2.0), pos2(v.x(c.b as f64), ruler.bottom()));
                all.rect_filled(b, 0.0, if ok { Color32::from_rgb(0x4f, 0xae, 0x63) } else { Color32::from_rgb(0xc4, 0x55, 0x3f) });
            }
        }
    }
    for m in s.markers.iter().filter(|m| m.t >= f0 - 20 && m.t <= f1 + 20) {
        let (x, y, c) = (v.x(m.t as f64), ruler.top(), hex(&m.color));
        let l = [(-5.0, 13.0), (5.0, 13.0), (5.0, 20.0), (0.0, 25.0), (-5.0, 20.0)].map(|q| pos2(x + q.0, y + q.1));
        all.add(Shape::convex_polygon(l.to_vec(), c, Stroke::NONE));
        p.vline(x, ruler.bottom()..=r.bottom(), Stroke::new(1.0, c.gamma_multiply(0.25)));
        if !m.name.is_empty() {
            all.text(pos2(x + 8.0, y + 18.0), Align2::LEFT_CENTER, &m.name, FontId::proportional(11.0), Color32::from_gray(0xdd));
        }
    }
    if let Some(f) = st.snap {
        let x = v.x(f as f64) + 0.5;
        all.extend(Shape::dashed_line(&[pos2(x, ruler.bottom()), pos2(x, r.bottom())], Stroke::new(1.0, Color32::WHITE), 3.0, 3.0));
    }
    let x = v.x(a.playhead() as f64).round();
    if x > r.left() - 8.0 && x < r.right() + 8.0 {
        all.vline(x + 0.75, r.top() + 14.0..=r.bottom(), Stroke::new(1.5, MARK));
        let l = [(-6.0, 2.0), (7.0, 2.0), (7.0, 11.0), (0.5, 18.0), (-6.0, 11.0)].map(|q| pos2(x + q.0, r.top() + q.1));
        all.add(Shape::convex_polygon(l.to_vec(), MARK, Stroke::NONE));
    }
    if let Some((q, t)) = &st.tip {
        let y = (q.y - 28.0).clamp(ruler.bottom(), r.bottom() - 24.0);
        tag(&all, pos2((q.x + 12.0).clamp(r.left() + 2.0, r.right() - 130.0), y), t);
    }
}

// ---- menus --------------------------------------------------------------------------------
fn context(a: &mut App, ui: &mut Ui, v: &View, rows: &Rows, at: Pos2) {
    let h = hit(a, v, rows, at);
    let f = h.f.round().max(0.0) as i64;
    let s = a.seq().clone();
    if at.y < v.r.top() + RULER {
        if let Some(m) = s.markers.iter().find(|m| (v.x(m.t as f64) - at.x).abs() < 7.0) {
            if plain(ui, "Edit marker…", true) {
                a.ui.dialog = Some(Dialog::Marker(m.clone()));
            }
            if plain(ui, "Delete marker", true) {
                a.edit_seq("Delete marker", |s| s.markers.retain(|x| x.id != m.id));
            }
            return;
        }
        for (id, label) in [("in", "Set in point"), ("out", "Set out point")] {
            let k = a.keys_of(id).first().cloned().unwrap_or_default();
            if item(ui, label, &k, true, false) {
                a.seek(f);
                a.mark(Some(if id == "in" { Edge::In } else { Edge::Out }));
            }
        }
        cmd(a, ui, "clearIO", "", true, false);
        ui.separator();
        if plain(ui, "Add marker here", true) {
            a.seek(f);
            a.add_marker();
        }
        if plain(ui, "Clear all markers", !s.markers.is_empty()) {
            a.edit_seq("Clear markers", |s| s.markers.clear());
        }
        return;
    }
    let Some(row) = h.row.map(|i| &rows.list[i]) else { return };
    if let Some((_, spots, dot)) = h.lane {
        let spot = spots.first().cloned();
        if !dot.is_empty() || !a.ui.keys.is_empty() {
            return key_menu(a, ui);
        }
        let Some(c) = h.clip else { return };
        if let Some(s) = spot {
            if plain(ui, "Add keyframe here", !row.t.locked) {
                a.add_key(&c, &s, f - c.start, None);
            }
            if plain(ui, "Select all keyframes in this row", true) {
                let ks = s.get(&c).into_iter().flat_map(|p| p.keys());
                a.ui.keys = ks.map(|k| Dot { clip: c.id.clone(), spot: s.clone(), t: k.t }).collect();
            }
            if plain(ui, "Show in graph", true) {
                a.show_graph(Some(s));
            }
        }
        cmd(a, ui, "paste", "Paste keyframes", !a.copied_keys.is_empty(), false);
        ui.separator();
        if !s.graphic {
            cmd(a, ui, "keyRows", "Hide keyframe rows", true, false);
        }
        return;
    }
    if let Some((t, _)) = h.trans {
        a.ui.sel_trans = Some(t.id.clone());
        a.ui.sel.clear();
        cmd(a, ui, "delete", "Delete transition", true, false);
        ui.separator();
        let l: Vec<(&str, &str)> = if row.t.kind == TrackKind::Audio {
            LOOKS.audio_transitions.iter().map(|x| (x.kind.as_str(), x.name.as_str())).collect()
        } else {
            LOOKS.transitions.iter().map(|x| (x.kind.as_str(), x.name.as_str())).collect()
        };
        ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            for (k, n) in l {
                if item(ui, n, "", true, k == t.kind) {
                    a.edit_seq("Change transition", |s| {
                        if let Some(x) = s.track_mut(&row.t.id).and_then(|q| q.transitions.iter_mut().find(|x| x.id == t.id)) {
                            x.kind = k.into();
                            x.params.clear();
                        }
                    });
                }
            }
        });
        return;
    }
    let Some(c) = h.clip else {
        let k = a.keys_of("paste").first().cloned().unwrap_or_default();
        if item(ui, "Paste here", &k, a.has_attrs(), false) {
            a.seek(f);
            a.paste(false);
        }
        if plain(ui, "Close gap", true) {
            a.edit_seq("Close gap", |s| s.close_gap(&row.t.id, f));
        }
        if plain(ui, "Close all gaps on this track", true) {
            a.edit_seq("Close gaps", |s| {
                let mut e = 0;
                for c in s.track_mut(&row.t.id).into_iter().flat_map(|t| &mut t.clips) {
                    if c.start > e {
                        Arc::make_mut(c).start = e;
                    }
                    e = c.end();
                }
                s.tidy();
            });
        }
        ui.separator();
        if plain(ui, "Add title", true) {
            a.add_made(ClipKind::Text, None, f, None);
        }
        if plain(ui, "Add adjustment layer", true) {
            a.add_made(ClipKind::Adjustment, None, f, None);
        }
        cmd(a, ui, "all", "", true, false);
        return;
    };
    let m = a.doc.p.media_of(&c).cloned();
    let video = row.t.kind == TrackKind::Video;
    cmd(a, ui, "cut", "", true, false);
    cmd(a, ui, "copy", "", true, false);
    cmd(a, ui, "pasteAttr", "Paste attributes…", a.has_attrs(), false);
    cmd(a, ui, "dup", "", true, false);
    cmd(a, ui, "delete", "", true, false);
    cmd(a, ui, "rdelete", "", true, false);
    ui.separator();
    cmd(a, ui, "split", "", true, false);
    cmd(a, ui, "speed", "Speed…", c.kind == ClipKind::Media && m.as_ref().is_some_and(|m| m.kind != MediaKind::Image), false);
    if video {
        let k = a.keys_of("freeze").first().cloned().unwrap_or_default();
        if item(ui, "Freeze frame here", &k, c.kind == ClipKind::Media, false) {
            a.seek(f);
            a.freeze();
        }
        if plain(ui, "Stabilize…", m.as_ref().is_some_and(|m| m.kind == MediaKind::Video && !m.path.is_empty())) {
            a.ui.dialog = Some(Dialog::Stabilize { id: c.id.clone(), smooth: 18.0, zoom: true });
        }
    }
    if plain(ui, "Remove silence…", m.as_ref().is_some_and(|m| m.has_audio && m.sequence_id.is_none())) {
        let of = |t: &Arc<Track>| t.clips.iter().find(|x| x.link_id == c.link_id && c.link_id.is_some()).cloned();
        let sound = if row.t.kind == TrackKind::Audio {
            Some(c.clone())
        } else {
            s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).find_map(of)
        };
        match sound {
            Some(x) => a.open_silence(x.id.clone()),
            None => a.say("This clip has no linked sound"),
        }
    }
    if video {
        let film = m.as_ref().is_some_and(|m| m.kind == MediaKind::Video && !m.path.is_empty());
        if plain(ui, "Find shots…", film) {
            a.ui.dialog = Some(Dialog::Shots { id: c.id.clone(), sens: 60.0, min: 0.4 });
        }
        if plain(ui, "Follow the subject…", film) {
            a.ui.dialog = Some(Dialog::Reframe { id: Some(c.id.clone()), shape: 0, follow: Follow::Auto, pace: Pace::Normal });
        }
        if plain(ui, "Remove background…", film) {
            a.ui.dialog = Some(Dialog::Matte { id: c.id.clone(), best: false });
        }
    }
    if let Some(m) = m.as_ref().filter(|m| m.has_audio && !m.path.is_empty()) {
        if plain(ui, if m.beats.is_some() { "Find the beat again" } else { "Find the beat" }, true) {
            a.find_beats(&m.id);
        }
        if m.beats.is_some() && plain(ui, "Shift beats by half a beat", true) {
            a.shift_beats(&m.id);
        }
        if plain(ui, "Find speakers", true) {
            a.find_speakers(&m.id, 0);
        }
    }
    ui.separator();
    cmd(a, ui, "enable", if c.enabled { "Disable" } else { "Enable" }, true, false);
    cmd(a, ui, "link", if c.link_id.is_some() { "Unlink" } else { "Link" }, true, false);
    cmd(a, ui, "nest", "Nest into one clip", true, false);
    if video || row.t.kind == TrackKind::Audio {
        cmd(a, ui, "toGraphic", "Turn into a graphic…", true, false);
    }
    if a.graphic_of(&c).is_some() {
        cmd(a, ui, "editGraphic", "", true, false);
    } else if let Some(q) = m.as_ref().and_then(|m| m.sequence_id.as_ref())
        && plain(ui, "Open nested sequence", true)
    {
        a.open_seq(q);
    }
    if let Some(m) = &m {
        if plain(ui, "Show in media panel", true) {
            a.reveal(super::desk::Panel::Media, Workspace::Edit);
            a.ui.bin = m.bin.clone();
            a.ui.find.clear();
            a.ui.sel_media = [m.id.clone()].into();
        }
        if !m.path.is_empty() && plain(ui, "Show file in folder", true) {
            show_in_folder(&m.path);
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.add_space(22.0);
        ui.label(dim("Color"));
        for (v, n) in [("#3f6b78", "Teal"), ("#7c3f4d", "Rose"), ("#7a6236", "Ochre"), ("#3d5a86", "Blue"), ("", "Default")] {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let col = if v.is_empty() { color_of(&a.doc.p, &Clip { label: None, ..(*c).clone() }, &row.t) } else { hex(v) };
            ui.painter().rect_filled(r.shrink(1.0), 3.0, col);
            if c.label.as_deref().unwrap_or("") == v {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
            }
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Clip color: {n}")));
            if resp.on_hover_text(n).clicked() {
                let ids = a.ui.sel.clone();
                a.patch("Clip color", &ids, false, |c| c.label = (!v.is_empty()).then(|| v.into()));
                ui.close();
            }
        }
    });
}
fn track_menu(a: &mut App, ui: &mut Ui, t: &Track) {
    if plain(ui, "Rename track…", true) {
        let id = t.id.clone();
        a.rename("Rename track", &t.name, move |a, v| {
            a.edit_seq("Rename track", |s| {
                if let Some(t) = s.track_mut(&id) {
                    t.name = v;
                }
            });
        });
    }
    if plain(ui, "Add video track", true) {
        a.add_track(TrackKind::Video);
    }
    if plain(ui, "Add audio track", true) {
        a.add_track(TrackKind::Audio);
    }
    if plain(ui, "Delete track", true) {
        a.remove_track(&t.id);
    }
    ui.separator();
    for (h, n) in [(28.0, "Small"), (56.0, "Medium"), (96.0, "Large"), (150.0, "Extra large")] {
        if plain(ui, &format!("{n} height"), true) {
            a.edit_seq("Resize tracks", |s| {
                for x in s.tracks.iter_mut().filter(|x| x.kind == t.kind) {
                    Arc::make_mut(x).height = h;
                }
            });
        }
    }
}

// ---- track names -----------------------------------------------------------------------------
fn heads(a: &mut App, ui: &mut Ui, r: Rect, rows: &Rows, sy: f32) {
    let any_solo = a.seq().tracks.iter().any(|t| t.solo);
    // The track that the mixer and the sound settings are about.
    let heard = if a.seen(Panel::Mixer) || a.seen(Panel::Sound) { super::sound::chosen(a) } else { None };
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        for q in &rows.list {
            let b = Rect::from_min_size(pos2(r.left(), r.top() - sy + q.y), vec2(r.width() - 1.0, q.full()));
            if !b.intersects(r) {
                continue;
            }
            let t = &q.t;
            let id = ui.scope_id().with(&t.id);
            let bg = ui.interact(b, id, Sense::click());
            bg.context_menu(|ui| track_menu(a, ui, t));
            let on = heard.as_ref() == Some(&t.id);
            ui.painter().rect_filled(b, 0.0, if on { Color32::from_rgb(0x42, 0x3b, 0x24) } else { RAISE });
            if on {
                ui.painter().rect_filled(b.with_max_x(b.left() + 3.0), 0.0, MARK);
            }
            let toggle = |a: &mut App, name: &str, f: fn(&mut Track)| {
                a.edit_seq(name, |s| _ = s.track_mut(&t.id).map(f));
            };
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(b.shrink2(vec2(5.0, 0.0)).with_max_y(b.top() + b.height().min(26.0)))
                    .id_salt(id)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let name = match t.kind {
                        TrackKind::Caption => "CC".to_string(),
                        _ if t.name.chars().count() > 7 => format!("{}…", t.name.chars().take(6).collect::<String>()),
                        _ => t.name.clone(),
                    };
                    fonts_for(ui.ctx(), &name);
                    let text = RichText::new(&name).size(12.0).strong().color(if t.target { DARK } else { INK });
                    let g = ui
                        .add(Button::new(text).fill(if t.target { MARK.gamma_multiply(0.85) } else { RAISE2 }).min_size(vec2(30.0, 18.0)));
                    g.widget_info(|| WidgetInfo::selected(Role::Button, true, t.target, format!("Edit target {name}")));
                    g.context_menu(|ui| track_menu(a, ui, t));
                    if g.on_hover_text("Edit target: shortcuts and pasted clips use this track").clicked() {
                        toggle(a, "Target track", |t| t.target ^= true);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let flag = |ui: &mut Ui, on: bool, icon: &'static str, letter: &str, hint: &str, col: Color32| {
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            if on || resp.hovered() {
                                ui.painter().rect_filled(r, 3.0, if on { col } else { RAISE2 });
                            }
                            let c = if on { DARK } else { Color32::from_gray(0xb0) };
                            if letter.is_empty() {
                                paint_icon(ui, icon, r.center(), 12.0, c);
                            } else {
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, letter, FontId::proportional(11.5), c);
                            }
                            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{hint} {name}")));
                            resp.on_hover_text(hint).clicked()
                        };
                        if flag(
                            ui,
                            t.locked,
                            if t.locked { "lock" } else { "unlock" },
                            "",
                            if t.locked { "Unlock track" } else { "Lock track" },
                            MARK,
                        ) {
                            toggle(a, "Lock track", |t| t.locked ^= true);
                        }
                        if t.kind == TrackKind::Audio {
                            if flag(ui, t.solo, "", "S", "Solo", MARK) {
                                toggle(a, "Solo track", |t| t.solo ^= true);
                            }
                            if flag(ui, t.muted, "", "M", "Mute", RED) {
                                toggle(a, "Toggle track", |t| t.muted ^= true);
                            }
                        } else if flag(
                            ui,
                            t.muted,
                            if t.muted { "eyeoff" } else { "eye" },
                            "",
                            if t.muted { "Show track" } else { "Hide track" },
                            MARK,
                        ) {
                            toggle(a, "Toggle track", |t| t.muted ^= true);
                        }
                        let open = a.ui.lanes.contains(&t.id);
                        if t.kind != TrackKind::Caption
                            && flag(ui, open, "diamond", "", if open { "Hide keyframe rows" } else { "Show keyframe rows" }, MARK)
                            && !a.ui.lanes.remove(&t.id)
                        {
                            a.ui.lanes.insert(t.id.clone());
                        }
                    });
                },
            );
            if t.kind == TrackKind::Audio && any_solo && !t.solo {
                ui.painter().rect_filled(b, 0.0, Color32::from_black_alpha(90));
            }
            let e = ui.interact(
                Rect::from_min_max(pos2(b.left(), b.bottom() - 3.0), pos2(b.right(), b.bottom() + 3.0)),
                id.with("size"),
                Sense::drag(),
            );
            if e.drag_started() {
                a.doc.begin("Resize track");
            }
            if e.dragged()
                && let (Some(o), Some(p)) = (ui.input(|i| i.pointer.press_origin()), e.interact_pointer_pos())
            {
                a.doc.live(|p2| {
                    if let Some(x) = p2.seq_mut().track_mut(&t.id) {
                        x.height = (x.height + (p.y - o.y) as f64).clamp(22.0, 220.0);
                    }
                });
            }
            if e.drag_stopped() {
                a.doc.commit();
            }
            e.on_hover_cursor(CursorIcon::ResizeVertical);
        }
    });
}
/// The time at the playhead. A click makes it a field to type into.
fn clock(a: &mut App, ui: &mut Ui, r: Rect, st: &mut State) {
    let (f, fps) = (a.playhead(), a.seq().fps);
    ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 3.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
        if let Some(t) = &mut st.typing {
            let e = ui.add(TextEdit::singleline(t).desired_width(120.0).font(FontId::proportional(14.0)));
            if e.lost_focus() {
                if ui.input(|i| i.key_pressed(Press::Enter))
                    && let Some(f) = crate::time::parse_timecode(t, fps, f)
                {
                    a.seek(f);
                }
                st.typing = None;
            } else if !e.has_focus() {
                e.request_focus();
            }
        } else {
            let t = RichText::new(timecode(f, fps)).size(15.0).color(MARK);
            let e = ui.add(Label::new(t).selectable(false).sense(Sense::click()));
            if e.on_hover_text("Click to type a timecode. Try +24 or 1:10:00").clicked() {
                st.typing = Some(timecode(f, fps));
            }
        }
    });
}

// ---- things that are dropped --------------------------------------------------------------------
type Ghost = (i64, i64, Option<usize>, String);
fn ghost(a: &App, st: &mut State, v: &View, rows: &Rows, p: Pos2, d: Option<&Dnd>, m: egui::Modifiers) -> Option<Ghost> {
    let h = hit(a, v, rows, p);
    let fps = a.fps();
    let (len, label) = match d {
        Some(Dnd::Media(l)) => {
            let l: Vec<&Arc<Media>> = l.iter().filter_map(|i| a.doc.p.media.get(i)).collect();
            let of = |x: &Arc<Media>| {
                if x.kind == MediaKind::Image { 5.0 } else { x.mark_out.unwrap_or(a.doc.p.length(x)) - x.mark_in.unwrap_or(0.0) }
            };
            let n = l.iter().map(|x| of(x)).sum::<f64>() * fps;
            (
                n as i64,
                if m.command {
                    "Insert".into()
                } else if l.len() > 1 {
                    format!("{} clips", l.len())
                } else {
                    l.first()?.name.clone()
                },
            )
        }
        Some(Dnd::Panels(..)) => return None,
        Some(Dnd::Made(..)) => ((4.0 * fps) as i64, "Add".into()),
        None => (60, "Import here".into()),
        Some(Dnd::Effect(_)) => return h.clip.map(|c| (c.start, c.dur, h.row, String::new())),
        Some(Dnd::Trans(..)) => {
            let c = h.clip?;
            let e = if h.f - c.start as f64 > c.dur as f64 / 2.0 { c.end() } else { c.start };
            let w = c.dur.min((fps * 0.6).round() as i64);
            return Some((e - w / 2, w, h.row, String::new()));
        }
    };
    let f = h.f.round().max(0.0) as i64;
    let l = points(a, &Ids::new(), a.playhead());
    let f = f + snapped(st, v, 0.0, &[f, f + len], &l, a.ui.snap && !m.shift).round() as i64;
    Some((f.max(0), len, h.row, label))
}
fn place(a: &mut App, v: &View, rows: &Rows, p: Pos2, d: Dnd, g: Option<Ghost>, m: egui::Modifiers) {
    let h = hit(a, v, rows, p);
    let on = |k: TrackKind| h.row.map(|i| &rows.list[i].t).filter(|t| t.kind == k).map(|t| t.id.clone());
    let (video, audio) = (on(TrackKind::Video), on(TrackKind::Audio));
    match (d, g, h.clip) {
        (Dnd::Media(l), Some(g), _) => {
            let mode = if m.command {
                Place::Insert
            } else if video.is_some() || audio.is_some() {
                Place::Overwrite
            } else {
                Place::Top
            };
            a.add_clips(l, g.0, video, audio, mode);
        }
        (Dnd::Made(k, c), Some(g), _) => _ = a.add_made(k, c.map(|c| *c), g.0, video),
        (Dnd::Effect(k), _, Some(c)) => {
            a.pick([c.id.clone()]);
            a.add_effect(&k, Some(vec![c.id.clone()]));
        }
        (Dnd::Trans(k, sound), _, Some(c)) => {
            let t = rows.list[h.row.unwrap()].t.clone();
            if (t.kind == TrackKind::Audio) != sound {
                return a.say(if sound { "Use a video transition on video clips" } else { "Use an audio transition on audio clips" });
            }
            add_transition(a, &t, &c, &k, h.f - (c.start as f64) < c.dur as f64 / 2.0);
        }
        _ => {}
    }
}
/// Puts a transition on one end of a clip, across the cut if another clip touches there.
pub fn add_transition(a: &mut App, t: &Track, c: &Clip, kind: &str, at_start: bool) {
    let Some(i) = t.clips.iter().position(|x| x.id == c.id) else { return };
    let n = if at_start { i.checked_sub(1).and_then(|i| t.clips.get(i)) } else { t.clips.get(i + 1) };
    let n = n.filter(|n| if at_start { n.end() == c.start } else { n.start == c.end() }).map(|n| n.id.clone());
    let me = Some(c.id.clone());
    let (l, r) = if at_start { (n, me) } else { (me, n) };
    let dur = (a.fps() * 0.6).round() as i64;
    let id = a.edit_seq("Add transition", |s| s.add_transition(&t.id, kind, dur, l, r));
    if id.is_some() {
        a.set_sel([]);
        a.ui.sel_trans = id;
    }
}
fn state_id() -> egui::Id {
    egui::Id::unique("timeline state")
}
/// Files from outside. Says whether they landed on the timeline.
pub fn dropped(a: &mut App, ui: &Ui, files: &[String]) -> bool {
    let Some(p) = mouse(ui.ctx()) else { return false };
    let Some(r) = ui.data(|d| d.get_temp::<Rect>(state_id())).filter(|r| r.contains(p)) else { return false };
    let v = View { r, zoom: a.ui.zoom, sx: a.ui.scroll_x, sy: a.ui.scroll_y as f32 };
    let rows = rows(a);
    let m = ui.input(|i| i.modifiers);
    let g = ghost(a, &mut State::default(), &v, &rows, p, None, m);
    a.import(files.to_vec(), move |a, ids| {
        if !ids.is_empty() {
            place(a, &v, &self::rows(a), p, Dnd::Media(ids), g, m);
        }
    });
    true
}

// ---- all of it -------------------------------------------------------------------------------------
pub fn show(a: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    let mut st: State = ui.data_mut(|d| d.remove_temp(state_id())).unwrap_or_default();
    let low = 14.0;
    let graphic = a.seq().graphic;
    let head = if graphic { super::layers::width(a, all.width()) } else { HEAD };
    let r = Rect::from_min_max(pos2(all.left() + head, all.top()), pos2(all.right() - 1.0, all.bottom() - low));
    ui.data_mut(|d| d.insert_temp(state_id(), r));
    a.ui.lane = r.width();
    if graphic && a.ui.fitted.as_ref() != Some(&a.doc.p.active) {
        a.ui.fitted = Some(a.doc.p.active.clone());
        a.fit();
    }
    let rows = self::rows(a);
    let most = (rows.total - r.height() + RULER).max(0.0) as f64;
    a.ui.scroll_y = a.ui.scroll_y.clamp(0.0, most);
    if let Some(c) = a.ui.reveal.take().and_then(|i| a.seq().clip(&i).cloned()) {
        let (x0, x1, w) = (c.start as f64 * a.ui.zoom, c.end() as f64 * a.ui.zoom, r.width() as f64);
        if x0 > a.ui.scroll_x + w * 0.7 || x1 < a.ui.scroll_x + w * 0.1 {
            a.ui.scroll_x = (x0 - w * 0.15).max(0.0);
        }
    }
    let resp = ui.interact(r, ui.scope_id().with("lane"), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, format!("Timeline of {}", a.seq().name)));
    // The wheel zooms with Ctrl or Alt, and otherwise scrolls.
    if resp.hovered() || resp.dragged() {
        let (d, zoom, m) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers));
        let x = ui.input(|i| i.pointer.hover_pos()).map(|p| (p.x - r.left()) as f64);
        if zoom != 1.0 {
            a.zoom_by(zoom as f64, x);
        } else if m.alt && d.y != 0.0 {
            a.zoom_by((d.y as f64 * 0.005).exp(), x);
        } else if d.x != 0.0 && d.x.abs() >= d.y.abs() {
            a.ui.scroll_x = (a.ui.scroll_x - d.x as f64).max(0.0);
        } else if d.y != 0.0 {
            if most > 0.0 && !m.shift {
                a.ui.scroll_y = (a.ui.scroll_y - d.y as f64).clamp(0.0, most);
            } else {
                a.ui.scroll_x = (a.ui.scroll_x - d.y as f64).max(0.0);
            }
        }
    }
    let view = |a: &App| View { r, zoom: a.ui.zoom, sx: a.ui.scroll_x, sy: a.ui.scroll_y as f32 };
    let mut v = view(a);
    let (at, m) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers));
    let pressed = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.button_pressed(PointerButton::Middle)));
    let down = ui.input(|i| i.pointer.primary_down() || i.pointer.middle_down());
    if let Some(p) = at.filter(|_| resp.contains_pointer() && (pressed.0 || pressed.1) && st.drag.is_none()) {
        st.menu = None;
        press(a, &mut st, &v, &rows, p, pressed.1, m);
        if matches!(st.drag, Some(Drag { mode: Mode::Scrub, .. })) {
            drag(a, &mut st, &v, &rows, p, m);
        }
    }
    if let (Some(d), Some(p)) = (&mut st.drag, at) {
        if ui.input(|i| i.key_pressed(Press::Escape)) {
            a.doc.cancel();
            st = State { typing: st.typing.take(), ..Default::default() };
        } else if !down {
            release(a, &mut st);
        } else {
            d.moved |= (p - d.p0).length() >= 3.0;
            if d.moved {
                let still = matches!(d.mode, Mode::Scroll(..));
                let push = if still {
                    0.0
                } else if p.x < r.left() + 20.0 {
                    -1.0
                } else if p.x > r.right() - 20.0 {
                    1.0
                } else {
                    0.0
                };
                if push != 0.0 {
                    let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
                    a.ui.scroll_x = (a.ui.scroll_x + push * dt * 460.0).max(0.0);
                    v = view(a);
                    ui.ctx().request_repaint();
                }
                drag(a, &mut st, &v, &rows, p, m);
            }
        }
    }
    // The rows may have changed by dragging.
    let v = view(a);
    let rows = self::rows(a);
    if resp.double_clicked()
        && let Some(p) = at
    {
        double(a, &v, &rows, p);
    }
    if resp.secondary_clicked()
        && let Some(p) = at
    {
        st.menu = Some(p);
        let h = hit(a, &v, &rows, p);
        if let Some(c) = h.clip.filter(|c| h.trans.is_none() && !a.ui.sel.contains(&c.id)) {
            a.pick([c.id.clone()]);
        }
        match h.lane.map(|l| l.2).filter(|l| !l.is_empty()) {
            Some(d) if d.iter().any(|d| a.ui.keys.contains(d)) => {}
            Some(d) => a.ui.keys = d,
            None => a.ui.keys.clear(),
        }
    }
    if let Some(p) = st.menu {
        resp.context_menu(|ui| context(a, ui, &v, &rows, p));
    }
    let mut g = None;
    let (at, m) = if a.ui.dnd.is_some() { (super::windows::carried_to(a, ui), super::windows::held(a, ui)) } else { (at, m) };
    if let Some(p) = at.filter(|p| r.contains(*p)) {
        if let Some(d) = a.ui.dnd.clone().filter(|d| !matches!(d, Dnd::Panels(..))) {
            g = ghost(a, &mut st, &v, &rows, p, Some(&d), m);
            if super::windows::let_go(a, ui) {
                a.ui.dnd = None;
                place(a, &v, &rows, p, d, g.take(), m);
                st.snap = None;
            }
        } else if st.drag.is_none() && resp.hovered() {
            let h = hit(a, &v, &rows, p);
            if h.lane.as_ref().is_some_and(|l| !l.2.is_empty()) {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            } else {
                ui.ctx().set_cursor_icon(match (a.ui.tool, &h.trans, h.zone) {
                    (Tool::Razor, ..) => CursorIcon::Crosshair,
                    (Tool::Hand, ..) => CursorIcon::Grab,
                    (Tool::Slip | Tool::Slide, ..) => CursorIcon::ResizeHorizontal,
                    (_, Some((_, None)), _) => CursorIcon::PointingHand,
                    (_, Some(_), _) | (_, _, Some(Zone::In | Zone::Out)) => CursorIcon::ResizeColumn,
                    (_, _, Some(Zone::Gain(_))) => CursorIcon::ResizeVertical,
                    (_, _, Some(Zone::FadeIn | Zone::FadeOut)) => CursorIcon::ResizeHorizontal,
                    _ => CursorIcon::Default,
                });
            }
        }
    } else if st.drag.is_none() {
        st.snap = None;
    }
    if ui.input(|i| !i.raw.hovered_files.is_empty())
        && let Some(p) = mouse(ui.ctx()).filter(|p| r.contains(*p))
    {
        g = ghost(a, &mut st, &v, &rows, p, None, m);
        ui.ctx().request_repaint_after_secs(0.05);
    }
    draw(a, ui, &v, &rows, &st, g);
    let side = Rect::from_min_max(all.min, pos2(r.left(), all.bottom()));
    ui.painter().rect_filled(side, 0.0, PANEL);
    if graphic {
        let l: Vec<_> = rows.list.iter().map(|r| (r.t.clone(), r.y, r.full())).collect();
        super::layers::heads(a, ui, side.with_min_y(all.top() + RULER), &l, v.sy);
    } else {
        heads(a, ui, side.with_min_y(all.top() + RULER), &rows, v.sy);
    }
    ui.painter().rect_filled(side.with_max_y(all.top() + RULER), 0.0, PANEL);
    clock(a, ui, side.with_max_y(all.top() + RULER), &mut st);
    if graphic {
        super::layers::titles(ui, side.with_max_y(all.top() + RULER));
        // The edge between the list and the time can be dragged.
        let e = ui.interact(
            Rect::from_x_y_ranges(r.left() - 4.0..=r.left() + 1.0, all.y_range()),
            ui.scope_id().with("list edge"),
            Sense::drag(),
        );
        if e.dragged()
            && let Some(p) = e.interact_pointer_pos()
        {
            a.prefs.layers = p.x - all.left();
        }
        if e.drag_stopped() {
            a.prefs.layers = super::layers::width(a, all.width());
            a.prefs.save();
        }
        e.on_hover_cursor(CursorIcon::ResizeColumn);
    }
    scroll_bar(a, ui, Rect::from_min_max(pos2(r.left(), r.bottom()), pos2(r.right(), all.bottom())));
    // Two values live under the same id: this one, and the place on screen.
    ui.data_mut(|d| d.insert_temp(state_id(), st));
}
fn double(a: &mut App, v: &View, rows: &Rows, p: Pos2) {
    let h = hit(a, v, rows, p);
    if p.y < v.r.top() + RULER {
        if let Some(m) = a.seq().markers.iter().find(|m| (v.x(m.t as f64) - p.x).abs() < 7.0).cloned() {
            a.ui.dialog = Some(Dialog::Marker(m));
        }
        return;
    }
    let Some(c) = h.clip else { return };
    if let Some((_, spots, dots)) = h.lane {
        if let (Some(s), true) = (spots.first(), dots.is_empty())
            && !rows.list[h.row.unwrap()].t.locked
        {
            a.add_key(&c, s, h.f.round() as i64 - c.start, None);
        }
        return;
    }
    if let Some(m) = a.doc.p.media_of(&c).cloned() {
        match &m.sequence_id {
            _ if m.comp.is_some() => a.edit_graphic(&m.path),
            Some(q) if m.kind == MediaKind::Sequence => a.open_seq(q),
            _ => a.open_source(&m.id),
        }
    } else if c.text.is_some() {
        if rows.list[h.row.unwrap()].t.kind == TrackKind::Caption {
            a.workspace(Workspace::Captions);
        } else {
            a.ui.tab = Tab::Text;
        }
    }
}
/// Scrolls, and its ends change the zoom.
fn scroll_bar(a: &mut App, ui: &mut Ui, r: Rect) {
    ui.painter().rect_filled(r, 0.0, Color32::from_gray(0x20));
    let (w, z) = (r.width() as f64, a.ui.zoom);
    let total = (a.seq().duration() as f64 + w / z * 0.5).max((a.ui.scroll_x + w) / z);
    let (s, e) = (a.ui.scroll_x / z, (a.ui.scroll_x + w) / z);
    let x = |f: f64| r.left() + (f / total * w) as f32;
    let b = Rect::from_min_max(pos2(x(s), r.top() + 2.0), pos2(x(e).max(x(s) + 24.0).min(r.right()), r.bottom() - 2.0));
    let id = ui.scope_id().with("scroll");
    let body = ui.interact(b, id, Sense::drag());
    let ends = [b.with_max_x(b.left() + 8.0), b.with_min_x(b.right() - 8.0)];
    let l = ui.interact(ends[0], id.with(0), Sense::drag());
    let q = ui.interact(ends[1], id.with(1), Sense::drag());
    let hot = body.hovered() || body.dragged() || l.hovered() || q.hovered();
    ui.painter().rect_filled(b, 4.0, Color32::from_gray(if hot { 0x5a } else { 0x46 }));
    for e in ends {
        ui.painter().circle_filled(e.center(), 2.5, Color32::from_gray(0x90));
    }
    let f = |d: f32| d as f64 / w * total;
    if body.dragged() {
        a.ui.scroll_x = ((s + f(body.drag_delta().x)) * z).max(0.0);
    }
    for (e2, left) in [(&l, true), (&q, false)] {
        if e2.dragged() {
            let d = f(e2.drag_delta().x);
            let (s, e) = if left { ((s + d).clamp(0.0, e - 5.0), e) } else { (s, (e + d).max(s + 5.0)) };
            let z = (w / (e - s)).clamp(0.005, 60.0);
            (a.ui.zoom, a.ui.scroll_x) = (z, s * z);
        }
    }
    l.on_hover_cursor(CursorIcon::ResizeHorizontal);
    q.on_hover_cursor(CursorIcon::ResizeHorizontal);
}
