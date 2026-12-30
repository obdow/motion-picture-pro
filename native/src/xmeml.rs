//! Timelines for and from Premiere and Resolve, as Final Cut Pro 7 XML.
use crate::model::*;
use crate::ops::Limits;
use indexmap::{IndexMap, IndexSet};
use roxmltree::Node;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::Arc;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn file_name(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}
pub fn to_url(p: &str) -> String {
    let u = p.replace('\\', "/");
    let part = |s: &str| {
        s.bytes().fold(String::new(), |mut o, b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                o.push(b as char)
            } else {
                _ = write!(o, "%{b:02X}")
            }
            o
        })
    };
    let drive = |s: &str| s.len() == 2 && s.ends_with(':') && s.as_bytes()[0].is_ascii_alphabetic();
    let l: Vec<String> = u
        .strip_prefix('/')
        .unwrap_or(&u)
        .split('/')
        .enumerate()
        .map(|(i, s)| if i == 0 && drive(s) { format!("{}%3a", &s[..1]) } else { part(s) })
        .collect();
    format!("file://localhost/{}", l.join("/"))
}
pub fn from_url(u: &str) -> String {
    let u = u.trim();
    let is = |p: &str| u.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    let rest = if is("file://") { &u[7..] } else { u };
    let (host, rest) = match rest {
        r if is("file://localhost") => ("", &r[9..]),
        r if is("file://") && !r.starts_with('/') => r.split_at(r.find('/').unwrap_or(r.len())),
        r => ("", r),
    };
    let b = rest.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()).filter(|_| b[i] == b'%') {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    let p = String::from_utf8(out).unwrap_or_else(|_| rest.into());
    let b = p.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        p[1..].replace('/', "\\")
    } else if !host.is_empty() {
        format!("\\\\{host}{}", p.replace('/', "\\"))
    } else if p.starts_with("//") {
        p.replace('/', "\\")
    } else {
        p
    }
}
fn rate(f: Fps) -> String {
    format!("<rate><timebase>{}</timebase><ntsc>{}</ntsc></rate>", f.val().round(), yes(f.den == 1001))
}
fn yes(b: bool) -> &'static str {
    if b { "TRUE" } else { "FALSE" }
}
/// Up to four decimals, without zeros at the end.
fn n4(x: f64) -> String {
    let v = (x * 1e4).round() / 1e4;
    if v == 0.0 { "0".into() } else { v.to_string() }
}

// ---- writing --------------------------------------------------------------------------
struct Writer<'a> {
    p: &'a Project,
    clips: usize,
    lost: IndexMap<&'static str, usize>,
    files: HashSet<Id>,
    seqs: HashSet<Id>,
}
fn filter(id: &str, name: &str, cat: &str, kind: &str, params: &str) -> String {
    let media = if kind == "audiolevels" { "audio" } else { "video" };
    format!(
        "<filter><effect><name>{name}</name><effectid>{id}</effectid><effectcategory>{cat}</effectcategory><effecttype>{kind}</effecttype><mediatype>{media}</mediatype>{params}</effect></filter>"
    )
}
fn param(id: &str, lo: f64, hi: f64, v: &str, keys: &str) -> String {
    format!(
        "<parameter><parameterid>{id}</parameterid><name>{id}</name><valuemin>{lo}</valuemin><valuemax>{hi}</valuemax><value>{v}</value>{keys}</parameter>"
    )
}
fn keyframes(v: &Param, f: impl Fn(f64) -> String, t0: i64) -> String {
    v.keys().iter().map(|k| format!("<keyframe><when>{}</when><value>{}</value></keyframe>", (k.t + t0 as f64).round(), f(k.v))).collect()
}
/// The file's text, how many clips it has, and what other editors can't get.
pub fn write(p: &Project, s: &Sequence) -> (String, usize, Vec<String>) {
    let mut w = Writer { p, clips: 0, lost: IndexMap::new(), files: HashSet::new(), seqs: HashSet::new() };
    let body = w.sequence(s, 0);
    let lost = w.lost.iter().map(|(k, n)| format!("{n} {k}{}", if *n > 1 && !k.ends_with(')') { "s" } else { "" })).collect();
    (format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"4\">{body}</xmeml>\n"), w.clips, lost)
}
struct Link {
    id: String,
    kind: &'static str,
    track: usize,
    clip: usize,
}
impl Writer<'_> {
    fn miss(&mut self, k: &'static str) {
        *self.lost.entry(k).or_default() += 1;
    }
    fn file(&mut self, m: &Media, fps: Fps) -> String {
        let id = format!("file-{}", m.id);
        if !self.files.insert(m.id.clone()) {
            return format!("<file id=\"{id}\"/>");
        }
        let f = if m.kind == MediaKind::Video { m.fps.snap() } else { fps };
        let len = if m.kind == MediaKind::Image { 10.0 } else { m.duration };
        let len = (len * f.val()).round().max(1.0);
        let (r, name, url) = (rate(f), esc(file_name(&m.path)), esc(&to_url(&m.path)));
        let v = if m.width > 0.0 {
            format!(
                "<video><samplecharacteristics>{r}<width>{}</width><height>{}</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio><fielddominance>none</fielddominance></samplecharacteristics></video>",
                m.width, m.height
            )
        } else {
            String::new()
        };
        let a = if m.has_audio {
            let n = if m.channels > 0.0 { m.channels.min(2.0) } else { 2.0 };
            format!(
                "<audio><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics><channelcount>{n}</channelcount></audio>"
            )
        } else {
            String::new()
        };
        format!(
            "<file id=\"{id}\"><name>{name}</name><pathurl>{url}</pathurl>{r}<duration>{len}</duration><timecode>{r}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode><media>{v}{a}</media></file>"
        )
    }
    fn usable(&mut self, c: &Clip, video: bool, depth: u32) -> bool {
        if c.kind != ClipKind::Media {
            if video {
                self.miss(match c.kind {
                    ClipKind::Text => "title",
                    ClipKind::Adjustment => "adjustment layer",
                    ClipKind::Solid => "solid color",
                    _ => c.kind.name(),
                });
            }
            return false;
        }
        self.p.media_of(c).is_some_and(|m| !m.path.is_empty() || m.sequence_id.is_some()) && depth < 6
    }
    fn sequence(&mut self, s: &Sequence, depth: u32) -> String {
        if !self.seqs.insert(s.id.clone()) {
            return format!("<sequence id=\"seq-{}\"/>", s.id);
        }
        let of = |k| s.tracks.iter().filter(move |t| t.kind == k).cloned().collect::<Vec<_>>();
        let (vt, at) = (of(TrackKind::Video), of(TrackKind::Audio));
        let mut lay = |l: &[Arc<Track>], video| -> Vec<Vec<Arc<Clip>>> {
            l.iter().map(|t| t.clips.iter().filter(|c| self.usable(c, video, depth)).cloned().collect()).collect()
        };
        let (vl, al) = (lay(&vt, true), lay(&at, false));
        let mut links: HashMap<Id, Vec<Link>> = HashMap::new();
        for (l, kind) in [(&vl, "video"), (&al, "audio")] {
            for (ti, l) in l.iter().enumerate() {
                for (ci, c) in l.iter().enumerate() {
                    let Some(k) = &c.link_id else { continue };
                    let e = links.entry(k.clone()).or_default();
                    if kind == "video" {
                        e.push(Link { id: format!("clip-{}", c.id), kind, track: ti + 1, clip: ci + 1 });
                    } else {
                        (1..=2).for_each(|z| e.push(Link { id: format!("clip-{}-{z}", c.id), kind, track: 2 * ti + z, clip: ci + 1 }));
                    }
                }
            }
        }
        let mut v = String::new();
        for (t, l) in vt.iter().zip(&vl) {
            v += "<track>";
            for c in l {
                v += &self.item(s, t, c, None, &links, depth);
                v += &self.transitions(s, t, c);
            }
            _ = write!(v, "<enabled>{}</enabled><locked>{}</locked></track>", yes(!t.muted), yes(t.locked));
        }
        let mut a = String::new();
        for (t, l) in at.iter().zip(&al) {
            for ch in 0..2 {
                _ = write!(a, "<track currentExplodedTrackIndex=\"{ch}\" totalExplodedTrackCount=\"2\" premiereTrackType=\"Stereo\">");
                for c in l {
                    a += &self.item(s, t, c, Some(ch), &links, depth);
                }
                _ = write!(
                    a,
                    "<enabled>{}</enabled><locked>{}</locked><outputchannelindex>{}</outputchannelindex></track>",
                    yes(!t.muted),
                    yes(t.locked),
                    ch + 1
                );
            }
        }
        if s.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.clips.is_empty()) {
            self.miss("caption track (export it as SRT)");
        }
        let mk: String = s
            .markers
            .iter()
            .map(|m| {
                let out = if m.dur > 0 { m.t + m.dur } else { -1 };
                format!("<marker><comment>{}</comment><name>{}</name><in>{}</in><out>{out}</out></marker>", esc(&m.note), esc(&m.name), m.t)
            })
            .collect();
        let mark = |n: &str, v: Option<i64>| v.map_or(String::new(), |v| format!("<{n}>{v}</{n}>"));
        let (r, name, dur) = (rate(s.fps), esc(&s.name), s.duration());
        let (i, o) = (mark("in", s.mark_in), mark("out", s.mark_out));
        format!(
            "<sequence id=\"seq-{}\"><name>{name}</name><duration>{dur}</duration>{r}<timecode>{r}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode>{i}{o}<media><video><format><samplecharacteristics>{r}<width>{}</width><height>{}</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio><fielddominance>none</fielddominance></samplecharacteristics></format>{v}</video><audio><numOutputChannels>2</numOutputChannels><format><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics></format>{a}</audio></media>{mk}</sequence>",
            s.id, s.width, s.height
        )
    }
    /// One clip. Sound is written once for each of its two channels.
    fn item(&mut self, s: &Sequence, t: &Track, c: &Clip, ch: Option<usize>, links: &HashMap<Id, Vec<Link>>, depth: u32) -> String {
        let p = self.p;
        let m = p.media_of(c).unwrap().clone();
        let (fps, len, video) = (s.fps.val(), p.length(&m), ch.is_none());
        let sp = c.speed.num().unwrap_or_else(|| c.source_span(fps) * fps / c.dur as f64);
        let k = if sp > 0.001 { sp } else { 1.0 };
        let in0 = if c.reverse { len - c.src_in - c.source_span(fps) } else { c.src_in } * fps / k;
        let mut a = in0.round() as i64;
        let (mut b, mut st, mut en) = (a + c.dur, c.start, c.end());
        if video {
            for x in &t.transitions {
                let Some(r) = t.trans_range(x).filter(|_| x.left.is_some() && x.right.is_some()) else { continue };
                if x.left.as_ref() == Some(&c.id) {
                    b += r.1 - c.end();
                    en = -1;
                }
                if x.right.as_ref() == Some(&c.id) {
                    a -= c.start - r.0;
                    st = -1;
                }
            }
            if c.speed.animated() {
                self.miss("speed ramp (sent as its average speed)");
            }
            if c.effects.iter().any(|e| e.enabled) {
                self.miss("clip with effects");
            }
            if c.grade.as_ref().is_some_and(|g| g.enabled) {
                self.miss("color grade");
            }
            if !c.masks.is_empty() {
                self.miss("masked clip");
            }
            if c.matte.as_ref().is_some_and(|m| m.on) {
                self.miss("background removal");
            }
        }
        a = a.max(0);
        let total = (if m.kind == MediaKind::Image { c.dur as f64 / fps + 10.0 } else { len } * fps / k).round().max(1.0);
        let mut fx = String::new();
        if k != 1.0 || c.reverse {
            let speed = param("speed", -100000.0, 100000.0, &n4(if c.reverse { -k } else { k } * 100.0), "");
            let l = format!(
                "<parameter><parameterid>variablespeed</parameterid><name>variablespeed</name><valuemin>0</valuemin><valuemax>1</valuemax><value>0</value></parameter>{speed}<parameter><parameterid>reverse</parameterid><name>reverse</name><value>{}</value></parameter><parameter><parameterid>frameblending</parameterid><name>frameblending</name><value>{}</value></parameter>",
                yes(c.reverse),
                yes(c.frame_blend)
            );
            fx += &filter("timeremap", "Time Remap", "motion", "motion", &l);
        }
        if video {
            let or = |v: f64, d: u32| if v > 0.0 { v } else { d as f64 };
            let (w, h) = (or(m.width, s.width), or(m.height, s.height));
            let (rw, rh) = (s.width as f64 / w, s.height as f64 / h);
            let base = match c.fit {
                Fit::Fill => rw.max(rh),
                Fit::Fit => rw.min(rh),
                _ => 1.0,
            };
            let tf = &c.tf;
            let center = |t: f64| {
                let [x, y] = tf.pos(t);
                format!("<horiz>{}</horiz><vert>{}</vert>", n4(x / w), n4(y / h))
            };
            let mut ts: Vec<f64> = tf.x.keys().iter().chain(tf.y.keys()).map(|k| k.t).collect();
            // This format only knows straight lines, so a curve becomes many short ones.
            let bent = tf.x.keys().iter().chain(tf.y.keys()).any(|k| k.s.is_some());
            if let Some((lo, hi)) = ts.iter().copied().reduce(f64::min).zip(ts.iter().copied().reduce(f64::max)).filter(|_| bent) {
                ts.extend((lo as i64..hi as i64).step_by(3).map(|t| t as f64));
            }
            ts.sort_by(f64::total_cmp);
            ts.dedup();
            if (base - 1.0).abs() > 1e-3 || !tf.scale.is(100.0) || !ts.is_empty() || !tf.x.is(0.0) || !tf.y.is(0.0) || !tf.rotation.is(0.0)
            {
                let keys: String = ts
                    .iter()
                    .map(|q| format!("<keyframe><when>{}</when><value>{}</value></keyframe>", (q + a as f64).round(), center(*q)))
                    .collect();
                let l = param("scale", 0.0, 1000.0, &n4(tf.scale.at(0.0) * base), &keyframes(&tf.scale, |v| n4(v * base), a))
                    + &param("rotation", -8640.0, 8640.0, &n4(tf.rotation.at(0.0)), &keyframes(&tf.rotation, n4, a))
                    + &format!(
                        "<parameter><parameterid>center</parameterid><name>Center</name><value>{}</value>{keys}</parameter>",
                        center(0.0)
                    );
                fx += &filter("basic", "Basic Motion", "motion", "motion", &l);
            }
            if !tf.opacity.is(100.0) {
                let l = param("opacity", 0.0, 100.0, &n4(tf.opacity.at(0.0)), &keyframes(&tf.opacity, n4, a));
                fx += &filter("opacity", "Opacity", "motion", "motion", &l);
            }
        } else {
            let g = |v: f64| n4(10f64.powf(v / 20.0));
            if !c.audio.gain.is(0.0) {
                let l = param("level", 0.0, 3.98107, &g(c.audio.gain.at(0.0)), &keyframes(&c.audio.gain, g, a));
                fx += &filter("audiolevels", "Audio Levels", "audiolevels", "audiolevels", &l);
            }
            if ch == Some(0) && !c.audio.fx.is_empty() {
                self.miss("clip with audio effects");
            }
        }
        if ch != Some(1) {
            self.clips += 1;
        }
        let links: String = c
            .link_id
            .as_ref()
            .and_then(|l| links.get(l))
            .into_iter()
            .flatten()
            .map(|l| format!("<link><linkclipref>{}</linkclipref><mediatype>{}</mediatype><trackindex>{}</trackindex><clipindex>{}</clipindex></link>", l.id, l.kind, l.track, l.clip))
            .collect();
        let body = match m.sequence_id.as_ref().and_then(|q| p.sequences.get(q)) {
            Some(q) => self.sequence(q, depth + 1),
            None => self.file(&m, s.fps),
        };
        if m.kind == MediaKind::Multicam && video {
            self.miss("multicam clip (sent as a nested sequence)");
        }
        let (id, stereo, src) = match ch {
            Some(n) => (
                format!("{}-{}", c.id, n + 1),
                " premiereChannelType=\"stereo\"",
                format!("<sourcetrack><mediatype>audio</mediatype><trackindex>{}</trackindex></sourcetrack>", n + 1),
            ),
            None => (c.id.to_string(), "", String::new()),
        };
        format!(
            "<clipitem id=\"clip-{id}\"{stereo}><masterclipid>master-{}</masterclipid><name>{}</name><enabled>{}</enabled><duration>{total}</duration>{}<start>{st}</start><end>{en}</end><in>{a}</in><out>{b}</out>{body}{src}{fx}{links}</clipitem>",
            m.id,
            esc(&c.name),
            yes(c.enabled),
            rate(s.fps)
        )
    }
    fn transitions(&mut self, s: &Sequence, t: &Track, c: &Clip) -> String {
        let mut o = String::new();
        for x in t.transitions.iter().filter(|x| x.left.as_ref() == Some(&c.id) && x.right.as_ref().is_some_and(|r| t.get(r).is_some())) {
            let Some(r) = t.trans_range(x) else { continue };
            let black = x.kind == "dipblack";
            if !black && x.kind != "dissolve" {
                self.miss("styled transition (sent as a dissolve)");
            }
            let (name, id) = if black { ("Dip to Black", "Dip to Color Dissolve") } else { ("Cross Dissolve", "Cross Dissolve") };
            _ = write!(
                o,
                "<transitionitem>{}<start>{}</start><end>{}</end><alignment>center</alignment><effect><name>{name}</name><effectid>{id}</effectid><effectcategory>Dissolve</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype></effect></transitionitem>",
                rate(s.fps),
                r.0,
                r.1
            );
        }
        o
    }
}

// ---- reading --------------------------------------------------------------------------
pub struct FileInfo {
    pub path: String,
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub dur: f64,
    pub fps: Fps,
    pub video: bool,
    pub audio: bool,
}
/// What can only be worked out once the real files are known.
#[derive(Default)]
struct Later {
    scale: Option<Param>,
    /// Frame, across and down, as parts of the picture.
    center: Vec<[f64; 3]>,
}
/// Clips name their media `file:<id>` or `seq:<id>` until `finish` swaps in the real ones.
#[derive(Default)]
pub struct Incoming {
    pub sequences: Vec<Sequence>,
    pub files: IndexMap<String, FileInfo>,
    pub notes: IndexSet<&'static str>,
    top: Option<Id>,
    later: HashMap<Id, Later>,
}
fn kids<'a, 'b: 'a>(e: Node<'a, 'b>, n: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    e.children().filter(move |c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case(n))
}
fn kid<'a, 'b: 'a>(e: Option<Node<'a, 'b>>, n: &str) -> Option<Node<'a, 'b>> {
    e?.children().find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case(n))
}
fn text(e: Option<Node>, n: &str) -> String {
    kid(e, n).map_or(String::new(), |k| k.descendants().filter(|x| x.is_text()).filter_map(|x| x.text()).collect::<String>().trim().into())
}
/// A number at the start of the text, like browsers read it.
fn number(e: Option<Node>, n: &str) -> Option<f64> {
    let t = text(e, n);
    let end = t.char_indices().find(|(_, c)| !(c.is_ascii_digit() || "+-.eE".contains(*c))).map_or(t.len(), |x| x.0);
    t[..end].parse::<f64>().ok().filter(|v| v.is_finite())
}
fn num(e: Option<Node>, n: &str) -> f64 {
    number(e, n).unwrap_or(0.0)
}
fn has(t: &str, w: &str) -> bool {
    t.to_lowercase().contains(w)
}
fn read_rate(e: Option<Node>) -> Option<Fps> {
    let r = kid(e, "rate");
    r?;
    let b = number(r, "timebase").filter(|b| *b >= 1.0).unwrap_or(30.0).round() as u32;
    Some(if has(&text(r, "ntsc"), "true") { Fps { num: b * 1000, den: 1001 } } else { Fps { num: b, den: 1 } })
}
const FPS30: Fps = Fps { num: 30, den: 1 };
type Defs<'a, 'b> = HashMap<(bool, &'a str), Node<'a, 'b>>;
struct Reader<'a, 'b> {
    defs: Defs<'a, 'b>,
    seen: HashMap<String, Id>,
    out: Incoming,
}
fn full(n: &Node) -> bool {
    n.children().any(|c| c.is_element())
}
pub fn read(xml: &str) -> Result<Incoming, String> {
    let wrong = "This is not a Final Cut Pro 7 XML file. In Premiere use File, Export, Final Cut Pro XML. In Resolve use File, Export, Timeline, FCP 7 XML.";
    let o = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml.trim_start_matches('\u{feff}'), o).map_err(|_| wrong)?;
    let root = doc.root_element();
    if root.tag_name().name() != "xmeml" {
        return Err(wrong.into());
    }
    let is = |n: &Node, t: &str| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(t);
    let mut defs: Defs = HashMap::new();
    for n in root.descendants().filter(full) {
        if let Some(id) = n.attribute("id") {
            if is(&n, "file") {
                defs.insert((true, id), n);
            } else if is(&n, "sequence") {
                defs.insert((false, id), n);
            }
        }
    }
    let mut r = Reader { defs, seen: HashMap::new(), out: Incoming::default() };
    let tops: Vec<Node> =
        root.descendants().filter(|n| is(n, "sequence") && full(n) && !n.ancestors().skip(1).any(|a| is(&a, "sequence"))).collect();
    if tops.is_empty() {
        return Err("No timeline was found in this file".into());
    }
    for t in tops {
        let id = r.sequence(t, 0);
        r.out.top.get_or_insert(id);
    }
    r.out.sequences.reverse();
    Ok(r.out)
}
impl<'a, 'b> Reader<'a, 'b> {
    fn file(&mut self, e: Node<'a, 'b>) -> Option<String> {
        let id = e.attribute("id").unwrap_or("");
        if self.out.files.contains_key(id) {
            return Some(id.into());
        }
        let d = Some(self.defs.get(&(true, id)).copied().unwrap_or(e));
        let path = from_url(&text(d, "pathurl"));
        if path.is_empty() {
            return None;
        }
        let md = kid(d, "media");
        let (v, a) = (kid(md, "video"), kid(md, "audio"));
        let sc = kid(v, "samplecharacteristics");
        let fps = read_rate(d).unwrap_or(FPS30);
        let name = Some(text(d, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| file_name(&path).into());
        let (w, h, dur) = (num(sc, "width"), num(sc, "height"), num(d, "duration") / fps.val());
        self.out.files.insert(id.into(), FileInfo { path, name, w, h, dur, fps, video: v.is_some() || a.is_none(), audio: a.is_some() });
        Some(id.into())
    }
    fn sequence(&mut self, e: Node<'a, 'b>, depth: u32) -> Id {
        let own = e.attribute("id").map_or_else(|| uid().to_string(), |s| s.to_string());
        if let Some(id) = self.seen.get(&own) {
            return id.clone();
        }
        let e = Some(e.attribute("id").and_then(|i| self.defs.get(&(false, i)).copied()).unwrap_or(e));
        let fps = read_rate(e).unwrap_or(FPS30);
        let md = kid(e, "media");
        let (vm, am) = (kid(md, "video"), kid(md, "audio"));
        let sc = kid(kid(vm, "format"), "samplecharacteristics");
        let side = |n, d: f64| number(sc, n).filter(|v| *v >= 2.0).unwrap_or(d).min(16384.0) as u32;
        let name = Some(text(e, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Imported sequence".into());
        let mut s = Sequence::new(&name, side("width", 1920.0), side("height", 1080.0), fps, 0, 0);
        self.seen.insert(own, s.id.clone());
        let mut links: HashMap<String, Id> = HashMap::new();
        if depth < 12 {
            for t in vm.into_iter().flat_map(|v| kids(v, "track")).collect::<Vec<_>>() {
                let t = self.track(t, TrackKind::Video, fps, &mut links, depth);
                s.tracks.push(Arc::new(t));
            }
            // Two sound tracks with the same clips are the left and right channel of one.
            let mut prev = String::new();
            for t in am.into_iter().flat_map(|v| kids(v, "track")).collect::<Vec<_>>() {
                if t.attribute("currentExplodedTrackIndex").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0) > 0 {
                    continue;
                }
                let g = signature(t);
                let ch = text(kid(kid(Some(t), "clipitem"), "sourcetrack"), "trackindex");
                if !g.is_empty() && g == prev && ch != "1" {
                    prev.clear();
                    continue;
                }
                prev = g;
                let t = self.track(t, TrackKind::Audio, fps, &mut links, depth);
                s.tracks.push(Arc::new(t));
            }
        }
        for k in [TrackKind::Video, TrackKind::Audio] {
            if !s.tracks.iter().any(|t| t.kind == k) {
                s.tracks.push(Arc::new(Track::new(k, "")));
            }
        }
        s.normalize_tracks();
        for m in e.into_iter().flat_map(|e| kids(e, "marker")) {
            let m = Some(m);
            let t = num(m, "in").max(0.0) as i64;
            let dur = (number(m, "out").unwrap_or(-1.0) as i64 - t).max(0);
            s.markers.push(Marker { id: uid(), t, dur, name: text(m, "name"), note: text(m, "comment"), color: "#f2c744".into() });
        }
        s.tidy();
        let id = s.id.clone();
        self.out.sequences.push(s);
        id
    }
    fn track(&mut self, te: Node<'a, 'b>, kind: TrackKind, fps: Fps, links: &mut HashMap<String, Id>, depth: u32) -> Track {
        let mut t = Track::new(kind, "");
        t.muted = has(&text(Some(te), "enabled"), "false");
        t.locked = has(&text(Some(te), "locked"), "true");
        let tag = |n: &Node| n.tag_name().name().to_lowercase();
        let l: Vec<Node> =
            te.children().filter(|c| c.is_element() && matches!(&tag(c)[..], "clipitem" | "transitionitem" | "generatoritem")).collect();
        // The cut inside a transition, with its start and end.
        let cut = |i: Option<usize>| {
            let q = l.get(i?).filter(|q| tag(q) == "transitionitem")?;
            let (a, b, al) = (num(Some(*q), "start"), num(Some(*q), "end"), text(Some(*q), "alignment"));
            Some((
                a,
                b,
                if has(&al, "start") {
                    a
                } else if has(&al, "end") {
                    b
                } else {
                    ((a + b) / 2.0).round()
                },
            ))
        };
        let (mut trans, mut clips) = (vec![], vec![]);
        for (i, x) in l.iter().enumerate() {
            let n = Some(*x);
            match &tag(x)[..] {
                "transitionitem" => {
                    trans.push((num(n, "start"), num(n, "end"), text(kid(n, "effect"), "name")));
                    continue;
                }
                "generatoritem" => {
                    self.out.notes.insert("Titles and generators from the other editor were skipped");
                    continue;
                }
                _ => {}
            }
            let or = |k| number(n, k).unwrap_or(-1.0);
            let (mut st, mut en, mut a, mut b) = (or("start"), or("end"), num(n, "in"), num(n, "out"));
            if st < 0.0
                && let Some((ts, _, mid)) = cut(i.checked_sub(1))
            {
                a += mid - ts;
                st = mid;
            }
            if en < 0.0
                && let Some((_, te, mid)) = cut(Some(i + 1))
            {
                b -= te - mid;
                en = mid;
            }
            if st < 0.0 {
                st = (en - (b - a)).max(0.0);
            }
            if en < 0.0 {
                en = st + (b - a);
            }
            if en <= st || en > 1e8 {
                continue;
            }
            let media = if let Some(q) = kid(n, "sequence") {
                format!("seq:{}", self.sequence(q, depth + 1))
            } else if let Some(f) = kid(n, "file") {
                let Some(id) = self.file(f) else {
                    self.out.notes.insert("Some clips had no file and were skipped");
                    continue;
                };
                format!("file:{id}")
            } else {
                continue;
            };
            let mut c = Clip::new(ClipKind::Media, st.round() as i64, (en - st).round() as i64);
            (c.media_id, c.name, c.enabled) = (Some(media.as_str().into()), text(n, "name"), !has(&text(n, "enabled"), "false"));
            let own = read_rate(n).unwrap_or(fps).val();
            let (speed, later) = self.filters(*x, &mut c, a);
            c.speed = speed.into();
            c.src_in = a / own * speed;
            self.out.later.insert(c.id.clone(), later);
            let mut refs: Vec<String> = kids(*x, "link").map(|l| text(Some(l), "linkclipref")).filter(|r| !r.is_empty()).collect();
            if refs.len() > 1 {
                refs.sort();
                c.link_id = Some(links.entry(refs.swap_remove(0)).or_insert_with(uid).clone());
            }
            clips.push(c);
        }
        clips.sort_by_key(|c| c.start);
        for mut c in clips {
            if let Some(over) = t.clips.last().map(|l| l.end() - c.start).filter(|d| *d > 0) {
                if over >= c.dur {
                    continue;
                }
                c.trim_head(over, fps.val());
            }
            t.clips.push(Arc::new(c));
        }
        if kind == TrackKind::Video {
            for (a, b, name) in trans {
                let mid = (a + b) / 2.0;
                let l = t.clips.iter().find(|c| (c.end() as f64 - mid).abs() <= (b - a) / 2.0 + 1.0);
                let Some((l, r)) = l.and_then(|l| Some((l, t.clips.iter().find(|c| c.start == l.end())?))) else { continue };
                let is = |w: &str| has(&name, w);
                let kind = if is("dip") || is("black") {
                    "dipblack"
                } else if is("wipe") {
                    "wipe"
                } else if is("push") {
                    "push"
                } else {
                    "dissolve"
                };
                let x = Transition {
                    id: uid(),
                    kind: kind.into(),
                    dur: ((b - a).round() as i64).max(2),
                    left: Some(l.id.clone()),
                    right: Some(r.id.clone()),
                    params: Default::default(),
                };
                t.transitions.push(x);
            }
        }
        t
    }
    /// Speed, position, opacity and volume. `a` is the clip's first frame, from which the file counts keyframes.
    fn filters(&mut self, x: Node<'a, 'b>, c: &mut Clip, a: f64) -> (f64, Later) {
        let (mut speed, mut later) = (1.0, Later::default());
        for f in kids(x, "filter") {
            let ef = kid(Some(f), "effect");
            let find = |k: &str| kids(ef?, "parameter").find(|q| text(Some(*q), "parameterid").eq_ignore_ascii_case(k));
            let val = |k: &str, m: fn(f64) -> f64| -> Option<Param> {
                let q = find(k)?;
                let mut l: Vec<Key> = kids(q, "keyframe")
                    .map(|z| Key { t: (num(Some(z), "when") - a).round(), v: m(num(Some(z), "value")), e: Ease::Linear, s: None })
                    .collect();
                l.sort_by(|a, b| a.t.total_cmp(&b.t));
                Some(match &l[..] {
                    [] => m(num(Some(q), "value")).into(),
                    [k] => k.v.into(),
                    _ => Param::Keys(Arc::new(l)),
                })
            };
            match &text(ef, "effectid").to_lowercase()[..] {
                "timeremap" => {
                    let v = number(find("speed"), "value").unwrap_or(100.0);
                    speed = Some(v.abs() / 100.0).filter(|v| *v > 0.0).unwrap_or(1.0);
                    c.reverse = v < 0.0 || has(&text(find("reverse"), "value"), "true");
                    if find("graphdict").or(ef).is_some_and(|g| kids(g, "keyframe").count() > 2) {
                        self.out.notes.insert("Speed ramps were read as constant speed");
                    }
                }
                "basic" => {
                    later.scale = val("scale", |v| v);
                    if let Some(r) = val("rotation", |v| v) {
                        c.tf.rotation = r;
                    }
                    if let Some(q) = find("center") {
                        let at = |z: Node<'a, 'b>, t: f64| {
                            let v = kid(Some(z), "value");
                            [t, num(v, "horiz"), num(v, "vert")]
                        };
                        let l: Vec<_> = kids(q, "keyframe").map(|z| at(z, (num(Some(z), "when") - a).round())).collect();
                        later.center = match l.len() {
                            0 => vec![at(q, 0.0)],
                            1 => vec![[0.0, l[0][1], l[0][2]]],
                            _ => l,
                        };
                    }
                }
                "opacity" => {
                    if let Some(o) = val("opacity", |v| v) {
                        c.tf.opacity = o;
                    }
                }
                "audiolevels" => {
                    if let Some(g) = val("level", |v| (20.0 * v.max(1e-5).log10()).max(-96.0)) {
                        c.audio.gain = g;
                    }
                }
                "" => {}
                _ => _ = self.out.notes.insert("Effects from the other editor were not carried over"),
            }
        }
        (speed, later)
    }
}
fn signature(e: Node) -> String {
    let of = |c: Node| {
        let c = Some(c);
        let source = ["file", "sequence"].iter().find_map(|n| Some(kid(c, n)?.attribute("id")?.to_string())).unwrap_or_default();
        format!("{},{},{},{},{source}", text(c, "start"), text(c, "end"), text(c, "in"), text(c, "out"))
    };
    e.children().filter(|c| c.tag_name().name().eq_ignore_ascii_case("clipitem")).map(of).collect::<Vec<_>>().join("|")
}
impl Incoming {
    /// Puts the sequences into the project. `ids` says which media each file became. Returns the number of clips.
    pub fn finish(mut self, p: &mut Project, ids: &HashMap<String, Id>) -> usize {
        let mut nests: HashMap<String, Id> = HashMap::new();
        // Inner sequences come last in the list, and their lengths are needed first.
        for s in &self.sequences {
            let m = Media::of_sequence(s, false);
            nests.insert(s.id.to_string(), m.id.clone());
            let used = |c: &Arc<Clip>| c.media_id.as_deref() == Some(&format!("seq:{}", s.id));
            if self.sequences.iter().any(|q| q.clips().any(used)) {
                p.media.insert(m.id.clone(), Arc::new(m));
            }
            p.seq_order.push(s.id.clone());
            p.sequences.insert(s.id.clone(), Arc::new(s.clone()));
        }
        let mut n = 0;
        for s in self.sequences.iter_mut().rev() {
            for t in &mut s.tracks {
                let t = Arc::make_mut(t);
                for c in &mut t.clips {
                    let c = Arc::make_mut(c);
                    let k = c.media_id.take().unwrap_or_else(|| "".into());
                    c.media_id = match k.split_once(':') {
                        Some(("file", id)) => ids.get(id).cloned(),
                        Some((_, id)) => nests.get(id).cloned(),
                        None => None,
                    }
                    .filter(|m| p.media.contains_key(m));
                }
                t.clips.retain(|c| c.media_id.is_some());
            }
            settle(p, s, &self.later);
            n += s.clips().count();
            p.sequences.insert(s.id.clone(), Arc::new(s.clone()));
        }
        if let Some(t) = self.top {
            p.active = t;
        }
        n
    }
}
fn round(v: f64, k: f64) -> f64 {
    (v * k).round() / k
}
fn settle(p: &Project, s: &mut Sequence, later: &HashMap<Id, Later>) {
    let (fps, lim) = (s.fps.val(), Limits::of(p));
    let (sw, sh) = (s.width as f64, s.height as f64);
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            let Some(m) = p.media_of(c).cloned() else { continue };
            if t.kind == TrackKind::Video {
                let (w, h) = (if m.width > 0.0 { m.width } else { sw }, if m.height > 0.0 { m.height } else { sh });
                let base = (sw / w).min(sh / h);
                c.fit = Fit::Fit;
                let l = later.get(&c.id);
                let mut scale = l.and_then(|l| l.scale.clone()).unwrap_or(Param::Num(100.0));
                match &mut scale {
                    Param::Num(v) => *v = round(*v / base, 100.0),
                    Param::Keys(k) => Arc::make_mut(k).iter_mut().for_each(|k| k.v = round(k.v / base, 100.0)),
                }
                c.tf.scale = scale;
                let q = l.map_or(&[][..], |l| &l.center[..]);
                let of = |i: usize, z: f64| -> Param {
                    match q {
                        [one] => round(one[i] * z, 10.0).into(),
                        _ => Param::Keys(Arc::new(
                            q.iter().map(|v| Key { t: v[0], v: round(v[i] * z, 10.0), e: Ease::Linear, s: None }).collect(),
                        )),
                    }
                };
                if !q.is_empty() {
                    (c.tf.x, c.tf.y) = (of(1, w), of(2, h));
                }
            }
            if m.kind == MediaKind::Image {
                c.src_in = 0.0;
                continue;
            }
            let len = p.length(&m);
            if c.reverse {
                c.src_in = (len - c.src_in - c.source_span(fps)).max(0.0);
            }
            c.src_in = c.src_in.clamp(0.0, (len - 1.0 / fps).max(0.0));
            if m.duration > 0.0 || m.sequence_id.is_some() {
                c.dur = c.dur.min(lim.max_dur(c, fps) + 1).max(1);
            }
        }
    }
    s.tidy();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_go_both_ways() {
        for p in ["C:\\Clips\\My film #1 100%.mp4", "/home/me/Größe & co.mov", "\\\\nas\\video\\a b.mp4"] {
            assert_eq!(from_url(&to_url(p)), p);
        }
        assert_eq!(to_url("C:\\a b\\c.mp4"), "file://localhost/C%3a/a%20b/c.mp4");
        assert_eq!(from_url("file:///D:/x%20y.mov"), "D:\\x y.mov");
        assert_eq!(from_url("file://nas/video/a.mov"), "\\\\nas\\video\\a.mov");
    }
    #[test]
    fn a_timeline_comes_back() {
        let mut p = Project::new("T");
        let mut m = Media {
            width: 1280.0,
            height: 720.0,
            fps: FPS30,
            path: "C:\\a & b.mp4".into(),
            has_audio: true,
            ..(*crate::ops::tests::media("m", 20.0, MediaKind::Video)).clone()
        };
        m.channels = 2.0;
        p.media.insert(m.id.clone(), Arc::new(m.clone()));
        let s = p.seq_mut();
        let clip = |start, dur, src: f64, k: Option<&str>| Clip {
            media_id: Some("m".into()),
            name: "A <1>".into(),
            src_in: src,
            link_id: k.map(|k| k.into()),
            ..Clip::new(ClipKind::Media, start, dur)
        };
        let mut a = clip(0, 60, 1.0, Some("l"));
        a.tf.x = 128.0.into();
        a.tf.opacity = Param::Keys(Arc::new(vec![
            Key { t: 0.0, v: 0.0, e: Ease::Linear, s: None },
            Key { t: 20.0, v: 100.0, e: Ease::Linear, s: None },
        ]));
        let mut b = clip(60, 45, 4.0, None);
        (b.speed, b.reverse) = (2.0.into(), true);
        let sound = Clip { audio: ClipAudio { gain: (-6.0).into(), ..Default::default() }, ..clip(0, 60, 1.0, Some("l")) };
        let (vi, ai) = (
            s.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap(),
            s.tracks.iter().position(|t| t.kind == TrackKind::Audio).unwrap(),
        );
        let x = Transition {
            id: uid(),
            kind: "wipe".into(),
            dur: 10,
            left: Some(a.id.clone()),
            right: Some(b.id.clone()),
            params: Default::default(),
        };
        let t = Arc::make_mut(&mut s.tracks[vi]);
        t.clips = vec![Arc::new(a), Arc::new(b)];
        t.transitions.push(x);
        Arc::make_mut(&mut s.tracks[ai]).clips.push(Arc::new(sound));
        s.markers.push(Marker { id: uid(), t: 12, dur: 0, name: "Here".into(), color: String::new(), note: "a & b".into() });
        let before = p.seq().clone();
        let (xml, n, lost) = write(&p, &before);
        assert_eq!((n, &lost[..]), (3, &["1 styled transition (sent as a dissolve)".to_string()][..]));
        let i = read(&xml).unwrap();
        assert_eq!(i.files["file-m"].path, "C:\\a & b.mp4");
        assert_eq!(i.finish(&mut p, &[("file-m".to_string(), m.id.clone())].into()), 3);
        let s = p.seq();
        assert_ne!(s.id, before.id);
        let of = |s: &Sequence, k| s.tracks.iter().filter(|t| t.kind == k).flat_map(|t| t.clips.clone()).collect::<Vec<_>>();
        let (v, w) = (of(&before, TrackKind::Video), of(s, TrackKind::Video));
        for (a, b) in v.iter().zip(&w) {
            assert_eq!((a.start, a.dur, a.reverse, &a.speed, &a.name), (b.start, b.dur, b.reverse, &b.speed, &b.name));
            assert!((a.src_in - b.src_in).abs() < 0.02, "{} {}", a.src_in, b.src_in);
            assert_eq!((a.tf.x.num(), &a.tf.opacity, &a.tf.scale), (b.tf.x.num(), &b.tf.opacity, &b.tf.scale));
        }
        let snd = of(s, TrackKind::Audio);
        assert_eq!((snd.len(), snd[0].link_id.is_some()), (1, true));
        assert_eq!(snd[0].link_id, w[0].link_id);
        assert!((snd[0].audio.gain.num().unwrap() + 6.0).abs() < 0.01);
        let tr = &s.tracks.iter().find(|t| !t.transitions.is_empty()).unwrap().transitions[0];
        assert_eq!((&tr.kind[..], tr.dur), ("dissolve", 10));
        assert_eq!((s.markers[0].t, &s.markers[0].note[..]), (12, "a & b"));
        assert!(read("<html/>").is_err());
    }
}
