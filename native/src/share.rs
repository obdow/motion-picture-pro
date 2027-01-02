//! Things that leave the project: templates for every project, a folder with all files, and timelines for other editors.
use crate::app::{App, Dialog};
use crate::cmd::add_seq;
use crate::library::short;
use crate::lut::{from_base64, to_base64};
use crate::model::*;
use crate::time::FOREVER;
use crate::work::{Ask as _, Lane, Res, Task};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---- timelines for other editors ---------------------------------------------------------
impl App {
    pub fn export_xml(&mut self) {
        let (p, s) = (self.doc.p.clone(), self.seq().clone());
        if s.clips().next().is_none() {
            return self.error("This sequence is empty");
        }
        self.work.aside(
            move || {
                let d = rfd::FileDialog::new()
                    .set_title("Export timeline for Premiere or Resolve")
                    .set_file_name(format!("{}.xml", clean(&s.name)));
                let Some(to) = d.add_filter("Final Cut Pro 7 XML", &["xml"]).ask_save() else { return Ok(None) };
                let (x, n, lost) = crate::xmeml::write(&p, &s);
                std::fs::write(&to, x).map_err(|e| e.to_string()).map(|_| Some((n, lost)))
            },
            |a, r| match r {
                Ok(None) => {}
                Err(e) => a.error(format!("The timeline could not be saved: {e}")),
                Ok(Some((n, skip))) => {
                    a.ui.dialog = Some(Dialog::Report {
                        title: "Timeline exported".into(),
                        lines: vec![
                            format!("{n} clips were written with their cuts, positions, speed, volume and dissolves."),
                            "In Premiere use File, Import. In Resolve use File, Import, Timeline.".into(),
                        ],
                        skip_title: "Not carried over".into(),
                        skip,
                        show: None,
                    })
                }
            },
        );
    }
    pub fn import_xml(&mut self) {
        self.work.aside(
            || {
                let d = rfd::FileDialog::new().set_title("Import timeline").add_filter("Final Cut Pro 7 XML", &["xml"]);
                let Some(f) = d.ask_file() else { return Ok(None) };
                let x = std::fs::read(&f).map_err(|e| e.to_string())?;
                let mut x = crate::xmeml::read(&String::from_utf8_lossy(&x))?;
                // Files that moved are often next to the timeline.
                for q in x.files.values_mut().filter(|q| !Path::new(&q.path).exists()) {
                    let near = f.with_file_name(short(&q.path));
                    if near.exists() {
                        q.path = near.to_string_lossy().into_owned();
                    }
                }
                Ok(Some(x))
            },
            |a, r: Res<Option<crate::xmeml::Incoming>>| match r {
                Ok(None) => {}
                Err(e) => a.error(format!("Could not import the timeline: {e}")),
                Ok(Some(x)) => {
                    let l: Vec<String> = x.files.values().map(|q| q.path.clone()).filter(|p| Path::new(p).exists()).collect();
                    a.import(l, move |a, _| a.take_xml(x));
                }
            },
        );
    }
    fn take_xml(&mut self, x: crate::xmeml::Incoming) {
        let have: HashMap<String, Id> = self.doc.p.media.values().map(|m| (m.path.clone(), m.id.clone())).collect();
        let (mut ids, mut gone) = (HashMap::new(), vec![]);
        for (k, q) in &x.files {
            let id = have.get(&q.path).cloned().unwrap_or_else(|| {
                let m = Media {
                    id: uid(),
                    name: q.name.clone(),
                    kind: if q.video { MediaKind::Video } else { MediaKind::Audio },
                    path: q.path.clone(),
                    duration: q.dur,
                    width: q.w,
                    height: q.h,
                    fps: q.fps,
                    bit_depth: 8.0,
                    has_audio: q.audio,
                    channels: 2.0,
                    audio_streams: 1.0,
                    ..Default::default()
                };
                let id = m.id.clone();
                gone.push(Arc::new(m));
                id
            });
            ids.insert(k.clone(), id);
        }
        let (notes, seqs) = (x.notes.iter().map(|n| n.to_string()).collect(), x.sequences.len());
        let n = self.doc.edit("Import timeline", false, |p| {
            gone.iter().for_each(|m| _ = p.media.insert(m.id.clone(), m.clone()));
            x.finish(p, &ids)
        });
        gone.iter().for_each(|m| self.status.entry(m.id.clone()).or_default().offline = true);
        self.set_sel([]);
        self.seek(0);
        self.fit();
        if !gone.is_empty() {
            return self.open_relink();
        }
        self.ui.dialog = Some(Dialog::Report {
            title: "Timeline imported".into(),
            lines: vec![format!("{n} clips in {seqs} sequence{}.", if seqs == 1 { "" } else { "s" })],
            skip_title: "Worth checking".into(),
            skip: notes,
            show: None,
        });
    }
}

// ---- one folder with everything --------------------------------------------------------
/// A name that Windows accepts for a file.
pub fn clean(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() { "Project".into() } else { t }
}
/// Every file that the project needs. Selections and erased areas are files too.
fn each_file(p: &mut Project, f: &mut dyn FnMut(&mut String)) {
    for m in p.media.values_mut().filter(|m| !m.path.is_empty()) {
        let m = Arc::make_mut(m);
        f(&mut m.path);
        m.mattes.iter_mut().flatten().for_each(|x| f(&mut x.path));
    }
    for s in p.sequences.values_mut() {
        for t in &mut Arc::make_mut(s).tracks {
            let has = |c: &Clip| c.erase.is_some() || c.masks.iter().any(|m| m.sel.is_some());
            if !t.clips.iter().any(|c| has(c)) {
                continue;
            }
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| has(c)) {
                let c = Arc::make_mut(c);
                c.masks.iter_mut().filter_map(|m| m.sel.as_mut()?.path.as_mut()).for_each(&mut *f);
                if let Some(e) = &mut c.erase {
                    [&mut e.path, &mut e.hole].into_iter().filter(|p| !p.is_empty()).for_each(&mut *f);
                }
            }
        }
    }
}
fn only_used(p: &mut Project) {
    let mut used: HashSet<Id> = HashSet::new();
    let mut l: Vec<Id> = p.seq_order.clone();
    let mut seen: HashSet<Id> = l.iter().cloned().collect();
    while let Some(s) = l.pop() {
        for id in p.sequences.get(&s).iter().flat_map(|s| s.clips()).filter_map(|c| c.media_id.clone()) {
            let q = p.media.get(&id).and_then(|m| m.sequence_id.clone());
            l.extend(q.filter(|q| seen.insert(q.clone())));
            used.insert(id);
        }
    }
    p.media.retain(|k, _| used.contains(k));
}
/// Copies the project and its files. Returns the new project file, the number of files and their size.
fn collect(mut p: Project, dir: &Path, t: &Task) -> Res<(String, usize, u64)> {
    let media = dir.join("Media");
    let bad = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&media).map_err(bad)?;
    let mut l: Vec<(String, u64)> = vec![];
    each_file(&mut p, &mut |f| {
        if !l.iter().any(|x| x.0 == *f)
            && let Ok(m) = std::fs::metadata(&*f)
        {
            l.push((f.clone(), m.len()));
        }
    });
    let total: u64 = l.iter().map(|x| x.1).sum();
    if let Some(free) = crate::perf::free_space(dir).filter(|f| (*f as f64) < total as f64 * 1.01) {
        return Err(format!("This needs {:.1} GB, but the drive has {:.1} GB free", total as f64 / 1e9, free as f64 / 1e9));
    }
    let (mut names, mut map, mut done) = (HashSet::new(), HashMap::new(), 0u64);
    for (f, size) in &l {
        let from = Path::new(f);
        let part = |s: Option<&std::ffi::OsStr>| s.map_or(String::new(), |s| s.to_string_lossy().into_owned());
        let (stem, ext) = (part(from.file_stem()), part(from.extension()));
        let ext = if ext.is_empty() { ext } else { format!(".{ext}") };
        let mut name = format!("{stem}{ext}");
        let mut i = 2;
        while !names.insert(name.to_lowercase()) {
            name = format!("{stem} ({i}){ext}");
            i += 1;
        }
        let to = media.join(name);
        let own = to.canonicalize().is_ok_and(|a| from.canonicalize().is_ok_and(|b| a == b));
        // A file that is already there from an earlier time does not have to be copied again.
        if own || std::fs::metadata(&to).is_ok_and(|m| m.len() == *size) {
            done += size;
        } else {
            let tmp = PathBuf::from(format!("{}.part", to.display()));
            let r = (|| -> Res<()> {
                let mut a = std::fs::File::open(from).map_err(bad)?;
                let mut b = std::fs::File::create(&tmp).map_err(bad)?;
                let mut buf = vec![0; 1 << 20];
                loop {
                    t.check()?;
                    let n = a.read(&mut buf).map_err(bad)?;
                    if n == 0 {
                        return b.flush().map_err(bad);
                    }
                    b.write_all(&buf[..n]).map_err(bad)?;
                    done += n as u64;
                    t.set(done as f64 / total.max(1) as f64);
                }
            })();
            if let Err(e) = r.and_then(|_| std::fs::rename(&tmp, &to).map_err(bad)) {
                _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
        map.insert(f.clone(), to.to_string_lossy().into_owned());
    }
    each_file(&mut p, &mut |f| {
        if let Some(n) = map.get(f) {
            f.clone_from(n);
        }
    });
    let out = dir.join(format!("{}.{}", clean(&p.name), crate::suite::me().ext())).to_string_lossy().into_owned();
    crate::prefs::write_safely(Path::new(&out), p.to_json().as_bytes())?;
    Ok((out, l.len(), total))
}
impl App {
    /// The open project keeps using the originals.
    pub fn collect(&mut self, used: bool) {
        self.work.aside(
            || rfd::FileDialog::new().set_title("Choose where to put the project folder").ask_folder(),
            move |a, dir| {
                let Some(dir) = dir else { return };
                let mut p = (*a.doc.p).clone();
                if used {
                    only_used(&mut p);
                }
                let skip: Vec<String> =
                    p.media.values().filter(|m| !m.path.is_empty() && a.offline(&m.id)).map(|m| m.name.clone()).collect();
                let dir = dir.join(clean(&p.name));
                let t = Task::new("collect", "Copying the project's files", None);
                a.work.task(
                    t,
                    Lane::Fast,
                    move |t| collect(p, &dir, t),
                    |a, (f, n, size)| {
                        let line = format!(
                            "{n} files, {:.0} MB, copied with the project. Move the whole folder anywhere and it opens with its media.",
                            size as f64 / 1e6
                        );
                        a.ui.dialog = Some(Dialog::Report {
                            title: "Project collected".into(),
                            lines: vec![line],
                            skip_title: "Missing, so not copied".into(),
                            skip,
                            show: Some(f),
                        });
                    },
                );
            },
        );
    }
}

// ---- templates --------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Clips,
    Effects,
    Captions,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Piece {
    pub kind: TrackKind,
    pub row: usize,
    pub c: Clip,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Joint {
    pub kind: TrackKind,
    pub row: usize,
    pub x: Transition,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Looks {
    pub effects: Vec<Effect>,
    pub grade: Option<Grade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<Vec<AudioFx>>,
}
/// Written the same way as in version 1, so that its templates can be taken over.
#[derive(Clone, Serialize, Deserialize)]
pub struct Template {
    pub id: Id,
    pub name: String,
    pub kind: Part,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<Arc<str>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<Piece>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trans: Vec<Joint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<Media>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seqs: Vec<Sequence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub luts: Vec<Lut>,
    #[serde(default)]
    pub w: f64,
    #[serde(default)]
    pub h: f64,
    #[serde(default)]
    pub fps: f64,
    #[serde(default)]
    pub dur: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx: Option<Looks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionStyle>,
}
/// The list, with the picture of each as a file that the panel can show.
#[derive(Default)]
pub struct Templates {
    pub list: Vec<(Arc<Template>, Option<Arc<Media>>)>,
}
fn file() -> PathBuf {
    crate::prefs::data().join("templates.json")
}
/// Reads one entry after the other, so that a damaged one does not take the rest along.
fn load() -> Vec<Template> {
    let own = std::fs::read_to_string(file()).ok();
    let old = || {
        if std::env::var_os("MPP_DATA").is_some() {
            None
        } else {
            std::fs::read_to_string(crate::prefs::version1().join("templates.json")).ok()
        }
    };
    let l: Vec<serde_json::Value> = own.or_else(old).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    l.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
}
/// The picture goes into a small file in the cache.
fn picture(t: &Template) -> Option<Arc<Media>> {
    let (head, data) = t.thumb.as_ref()?.split_once(',')?;
    let ext = if head.contains("jpeg") { "jpg" } else { "png" };
    let d = crate::prefs::data().join("templates");
    std::fs::create_dir_all(&d).ok()?;
    let f = d.join(format!("{}.{ext}", clean(&t.id)));
    if !f.exists() {
        std::fs::write(&f, from_base64(data)?).ok()?;
    }
    let m = crate::media::probe(&f.to_string_lossy()).ok()?;
    Some(Arc::new(Media { id: format!("template {}", t.id).as_str().into(), ..m }))
}
fn luts_of<'a>(p: &Project, clips: impl Iterator<Item = &'a Clip>, media: &[Media]) -> Vec<Lut> {
    let ids: indexmap::IndexSet<Id> = clips
        .flat_map(|c| c.grade.iter().flat_map(|g| g.luts()).cloned())
        .chain(media.iter().filter_map(|m| m.input_lut.clone()))
        .collect();
    ids.iter().filter_map(|i| Some((**p.luts.get(i)?).clone())).collect()
}
fn blank(name: &str, kind: Part) -> Template {
    Template {
        id: uid(),
        name: name.into(),
        kind,
        thumb: None,
        clips: vec![],
        trans: vec![],
        media: vec![],
        seqs: vec![],
        luts: vec![],
        w: 0.0,
        h: 0.0,
        fps: 0.0,
        dur: 0.0,
        fx: None,
        caption: None,
    }
}
/// The chosen clips with everything they need, to take them to another project.
pub fn pack(p: &Project, s: &Sequence, sel: &HashSet<Id>) -> Res<Template> {
    let mut t = blank("Clips", Part::Clips);
    pack_clips(p, s, sel, &mut t)?;
    Ok(t)
}
/// The chosen clips as the layers of a composition in a project of its own.
pub fn graphic(p: &Project, s: &Sequence, sel: &HashSet<Id>, name: &str) -> Res<Project> {
    let mut t = pack(p, s, sel)?;
    t.clips.retain(|c| c.kind != TrackKind::Caption);
    if t.clips.is_empty() {
        return Err("Captions stay in the editor. Select other clips".into());
    }
    let q = Sequence::composition(name, s.width, s.height, s.fps, t.dur / s.fps.val());
    let mut q = Project { app: crate::suite::Program::Graphics.file().into(), ..Project::with(name, q) };
    unpack(&mut q, t, 0);
    q.settle();
    Ok(q)
}
fn pack_clips(p: &Project, s: &Sequence, sel: &HashSet<Id>, t: &mut Template) -> Res<()> {
    for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Caption] {
        for (row, q) in s.tracks.iter().filter(|q| q.kind == k).enumerate() {
            t.clips.extend(q.clips.iter().filter(|c| sel.contains(&c.id)).map(|c| Piece { kind: k, row, c: (**c).clone() }));
            let whole = |x: &&Transition| [&x.left, &x.right].into_iter().flatten().all(|i| sel.contains(i));
            t.trans.extend(q.transitions.iter().filter(whole).map(|x| Joint { kind: k, row, x: x.clone() }));
        }
    }
    let Some(a) = t.clips.iter().map(|i| i.c.start).min() else { return Err("Select the clips to save first".into()) };
    let low = t.clips.iter().filter(|i| i.kind == TrackKind::Video).map(|i| i.row).min().unwrap_or(0);
    t.clips.iter_mut().for_each(|i| i.c.start -= a);
    t.clips.iter_mut().filter(|i| i.kind == TrackKind::Video).for_each(|i| i.row -= low);
    t.trans.iter_mut().filter(|i| i.kind == TrackKind::Video).for_each(|i| i.row -= low);
    t.dur = t.clips.iter().map(|i| i.c.end()).max().unwrap() as f64;
    (t.w, t.h, t.fps) = (s.width as f64, s.height as f64, s.fps.val());
    let mut todo: Vec<Id> = t.clips.iter().filter_map(|i| i.c.media_id.clone()).collect();
    let mut seen = HashSet::new();
    while let Some(id) = todo.pop() {
        let Some(m) = p.media.get(&id).filter(|_| seen.insert(id.clone())) else { continue };
        t.media.push(Media { transcript: None, ..(**m).clone() });
        if let Some(q) = m.sequence_id.as_ref().and_then(|q| p.sequences.get(q)).filter(|q| !t.seqs.iter().any(|x| x.id == q.id)) {
            todo.extend(q.clips().filter_map(|c| c.media_id.clone()));
            t.seqs.push((**q).clone());
        }
    }
    t.luts = luts_of(p, t.clips.iter().map(|i| &i.c).chain(t.seqs.iter().flat_map(|q| q.clips().map(|c| &**c))), &t.media);
    Ok(())
}
/// Adds the clips at a frame. Returns their names and the media that was not in the project yet.
fn unpack(p: &mut Project, t: Template, at: i64) -> (Vec<Id>, Vec<Id>) {
    let s = p.seq().clone();
    let (w, h) = (s.width as f64, s.height as f64);
    let r = if t.fps > 0.0 { s.fps.val() / t.fps } else { 1.0 };
    let (tw, th) = (if t.w > 0.0 { t.w } else { w }, if t.h > 0.0 { t.h } else { h });
    let k = w.min(h) / tw.min(th);
    p.luts.extend(t.luts.into_iter().map(|l| (l.id.clone(), Arc::new(l))));
    let sm: HashMap<Id, Id> = t.seqs.iter().filter(|q| q.owner.is_none()).map(|q| (q.id.clone(), uid())).collect();
    // What a graphic brought along is named after its entry in the media panel.
    let moved = |id: &Id, o: &Id, n: &Id| -> Id { format!("{n}{}", id.strip_prefix(&**o).unwrap_or(id)).into() };
    let (mut mm, mut fresh): (HashMap<Id, Id>, _) = (HashMap::new(), vec![]);
    for m in t.media {
        if let Some((o, n)) = m.owner.as_ref().and_then(|o| Some((o, mm.get(o)?.clone()))) {
            let id = moved(&m.id, o, &n);
            if fresh.contains(&n) {
                let q = m.sequence_id.as_ref().map(|q| moved(q, o, &n));
                fresh.push(id.clone());
                p.media.insert(id.clone(), Arc::new(Media { id: id.clone(), owner: Some(n), sequence_id: q, ..m.clone() }));
            }
            mm.insert(m.id, id);
            continue;
        }
        let same = |x: &&Arc<Media>| !m.path.is_empty() && x.path == m.path && x.comp == m.comp && x.owner.is_none();
        let have = p.media.values().find(same).map(|x| x.id.clone());
        let id = have.unwrap_or_else(|| {
            let new = uid();
            let q = m.sequence_id.as_ref();
            let q = if m.comp.is_some() { q.map(|q| moved(q, &m.id, &new)) } else { q.and_then(|q| sm.get(q).cloned()) };
            let n = Media { id: new, bin: String::new(), sequence_id: q, owner: None, ..m.clone() };
            fresh.push(n.id.clone());
            let id = n.id.clone();
            p.media.insert(id.clone(), Arc::new(n));
            id
        });
        mm.insert(m.id, id);
    }
    for mut q in t.seqs {
        let whose = q.owner.as_ref().and_then(|o| Some((o.clone(), mm.get(o)?.clone())));
        match &whose {
            Some((_, n)) if !fresh.contains(n) => continue,
            Some((o, n)) => (q.id, q.owner) = (moved(&q.id, o, n), Some(n.clone())),
            None => (q.id, q.owner) = (sm.get(&q.id).cloned().unwrap_or_else(uid), None),
        }
        for t in &mut q.tracks {
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                c.media_id = c.media_id.as_ref().and_then(|m| mm.get(m).cloned());
            }
        }
        if whose.is_some() {
            p.sequences.insert(q.id.clone(), Arc::new(q));
            continue;
        }
        let now = p.active.clone();
        add_seq(p, q);
        p.active = now;
    }
    let (mut links, mut ids) = (HashMap::<Id, Id>::new(), HashMap::<Id, Id>::new());
    let len = ((t.dur * r).round() as i64).max(1);
    let mut clips = t.clips;
    for i in &mut clips {
        let c = &mut i.c;
        let old = std::mem::replace(&mut c.id, uid());
        ids.insert(old, c.id.clone());
        c.media_id = c.media_id.as_ref().and_then(|m| mm.get(m).cloned());
        c.link_id = c.link_id.take().map(|l| links.entry(l).or_insert_with(uid).clone());
        if (r - 1.0).abs() > 1e-6 {
            c.scale_keys(r);
            c.speed.map_keys(|k| k.t = (k.t * r).round());
        }
        let scale = |f: i64| (f as f64 * r).round() as i64;
        let a = scale(c.start);
        let b = scale(c.end()).max(a + 1);
        (c.start, c.dur) = (at + a, b - a);
        if k != 1.0 || w / h != tw / th {
            if let Some(x) = &mut c.vector {
                *x = Arc::new((**x).clone().resized(k));
            }
            if let Some(x) = &mut c.text {
                x.scale(k);
                x.pos_x *= w / tw;
                x.pos_y *= h / th;
            }
            for (v, z) in [(&mut c.tf.x, w / tw), (&mut c.tf.y, h / th)] {
                match v {
                    Param::Num(n) => *n *= z,
                    Param::Keys(_) => v.map_keys(|q| {
                        q.v *= z;
                        q.s = q.s.map(|s| s.map(|x| x * z));
                    }),
                }
            }
        }
    }
    let (s, mut place, mut out) = (p.seq_mut(), HashMap::new(), vec![]);
    for kind in [TrackKind::Video, TrackKind::Audio, TrackKind::Caption] {
        let rows: std::collections::BTreeSet<usize> = clips.iter().filter(|i| i.kind == kind).map(|i| i.row).collect();
        let mut from = 0;
        for row in rows {
            // Pictures need free tracks above as well, so that nothing covers them.
            let l: Vec<&Arc<Track>> = s.tracks.iter().filter(|q| q.kind == kind && !q.locked).collect();
            let free = |t: &Arc<Track>| t.free(at, at + len);
            let i = (from..l.len()).find(|z| free(l[*z]) && (kind != TrackKind::Video || l[*z..].iter().all(|t| free(t))));
            let id = match i {
                Some(i) => l[i].id.clone(),
                None => s.add_track(kind),
            };
            from = s.tracks.iter().filter(|q| q.kind == kind && !q.locked).position(|t| t.id == id).unwrap_or(0) + 1;
            let q = s.track_mut(&id).unwrap();
            for i in clips.iter().filter(|i| i.kind == kind && i.row == row) {
                out.push(i.c.id.clone());
                q.clips.push(Arc::new(i.c.clone()));
            }
            q.sort();
            place.insert((kind as u8, row), id);
        }
    }
    for x in t.trans {
        let Some(q) = place.get(&(x.kind as u8, x.row)).and_then(|i| s.track_mut(i)) else { continue };
        let to = |i: &Option<Id>| i.as_ref().and_then(|i| ids.get(i).cloned());
        q.transitions.push(Transition {
            id: uid(),
            dur: ((x.x.dur as f64 * r).round() as i64).max(2),
            left: to(&x.x.left),
            right: to(&x.x.right),
            ..x.x
        });
    }
    s.regroup(&ids);
    s.tidy();
    (out, fresh)
}
impl App {
    pub fn load_templates(&mut self) {
        self.work.aside(
            || load().into_iter().map(|t| (picture(&t), t)).collect::<Vec<_>>(),
            |a, l| {
                a.templates.list = l.into_iter().map(|(m, t)| (Arc::new(t), m)).collect();
            },
        );
    }
    fn keep_templates(&mut self) {
        let l: Vec<Arc<Template>> = self.templates.list.iter().map(|x| x.0.clone()).collect();
        self.work.aside(
            move || crate::prefs::write_safely(&file(), serde_json::to_string(&l).unwrap_or_default().as_bytes()),
            |a, r| {
                if let Err(e) = r {
                    a.error(format!("The templates could not be saved: {e}"));
                }
            },
        );
    }
    pub fn save_template(&mut self, name: &str, kind: Part) {
        let (s, p) = (self.seq().clone(), self.doc.p.clone());
        let sel: HashSet<Id> = self.ui.sel.iter().cloned().collect();
        let mut t = blank(name, kind);
        match kind {
            Part::Captions => {
                let Some(c) = s.captions().and_then(|t| t.caption.clone()) else { return self.error("Add captions first") };
                (t.caption, t.h) = (Some(c), s.width.min(s.height) as f64);
            }
            Part::Effects => {
                let first = |k| s.tracks.iter().filter(|t| t.kind == k).flat_map(|t| &t.clips).find(|c| sel.contains(&c.id)).cloned();
                let (v, a) = (first(TrackKind::Video), first(TrackKind::Audio));
                if v.is_none() && a.is_none() {
                    return self.error("Select a clip first");
                }
                t.luts = luts_of(&p, v.iter().map(|c| &**c), &[]);
                t.fx = Some(Looks {
                    effects: v.as_ref().map_or(vec![], |v| v.effects.clone()),
                    grade: v.and_then(|v| v.grade.as_deref().cloned()),
                    audio: a.map(|a| a.audio.fx.clone()),
                });
            }
            Part::Clips => {
                if let Err(e) = pack_clips(&p, &s, &sel, &mut t) {
                    return self.error(e);
                }
            }
        }
        let (progs, f) = (self.progs.clone(), self.playhead());
        self.work.aside(
            move || {
                let k = 200.0 / s.width.max(s.height) as f64;
                let (w, h) = (((s.width as f64 * k).round() as u32).max(8), ((s.height as f64 * k).round() as u32).max(8));
                let mut png = vec![];
                if let Ok(px) = crate::frames::pixels(progs, &p, &s, f, w, h)
                    && crate::frames::png_to(&mut png, w, h, &px).is_ok()
                {
                    t.thumb = Some(format!("data:image/png;base64,{}", to_base64(&png)).into());
                }
                (picture(&t), t)
            },
            |a, (m, t)| {
                a.done(format!("{} saved. It is available in every project.", t.name));
                a.templates.list.insert(0, (Arc::new(t), m));
                a.keep_templates();
            },
        );
    }
    pub fn remove_template(&mut self, id: &Id) {
        self.templates.list.retain(|t| t.0.id != *id);
        self.keep_templates();
    }
    pub fn rename_template(&mut self, id: &Id, name: String) {
        for t in self.templates.list.iter_mut().filter(|t| t.0.id == *id) {
            Arc::make_mut(&mut t.0).name = name.clone();
        }
        self.keep_templates();
    }
    pub fn use_template(&mut self, id: &Id) {
        let Some(t) = self.templates.list.iter().find(|t| t.0.id == *id).map(|t| (*t.0).clone()) else { return };
        match t.kind {
            Part::Captions => {
                if self.seq().captions().is_none() {
                    return self.error("Add captions first, then apply this style");
                }
                let Some(mut c) = t.caption else { return };
                self.edit_seq("Apply caption style", |s| {
                    let k = s.width.min(s.height) as f64 / if t.h > 0.0 { t.h } else { 1080.0 };
                    c.text.size = (c.text.size * k).round();
                    if let Some(q) = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption) {
                        Arc::make_mut(q).caption = Some(c);
                    }
                });
            }
            Part::Effects => {
                let (ids, fx) = (self.ui.sel.clone(), t.fx.unwrap_or_default());
                if ids.is_empty() {
                    return self.say("Select the clips to change first");
                }
                self.doc.edit("Apply saved effects", false, |p| {
                    p.luts.extend(t.luts.into_iter().map(|l| (l.id.clone(), Arc::new(l))));
                    for t in p.seq_mut().tracks.iter_mut().filter(|t| !t.locked && t.clips.iter().any(|c| ids.contains(&c.id))) {
                        let kind = t.kind;
                        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| ids.contains(&c.id)).map(Arc::make_mut) {
                            if kind == TrackKind::Video {
                                c.effects.extend(fx.effects.iter().map(|e| Effect { id: uid(), ..e.clone() }));
                                if let Some(g) = &fx.grade {
                                    c.grade = Some(Arc::new(g.clone()));
                                }
                            } else if kind == TrackKind::Audio {
                                c.audio.fx.extend(fx.audio.iter().flatten().map(|e| AudioFx { id: uid(), ..e.clone() }));
                            }
                        }
                    }
                });
            }
            Part::Clips => {
                let n = format!("Add {}", t.name);
                self.add_packed(&n, t);
            }
        }
    }
    /// Puts packed clips at the playhead.
    pub fn add_packed(&mut self, label: &str, t: Template) {
        let at = self.playhead().min(FOREVER);
        let (ids, fresh) = self.doc.edit(label, false, |p| unpack(p, t, at));
        self.set_sel(ids);
        if fresh.iter().any(|m| self.doc.p.media.get(m).is_some_and(|m| !m.path.is_empty())) {
            self.check_media();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> Project {
        let mut p = Project::new("T");
        p.media.insert(
            "m".into(),
            Arc::new(Media { path: "/x/a.mp4".into(), ..(*crate::ops::tests::media("m", 20.0, MediaKind::Video)).clone() }),
        );
        let clip =
            |start, dur| Arc::new(Clip { media_id: Some("m".into()), link_id: Some("l".into()), ..Clip::new(ClipKind::Media, start, dur) });
        let s = p.seq_mut();
        for t in &mut s.tracks {
            if t.name == "V2" || t.name == "A1" {
                Arc::make_mut(t).clips.push(clip(100, 50));
            }
        }
        p
    }
    #[test]
    fn a_template_fits_another_sequence() {
        let p = project();
        let sel = p.seq().clips().map(|c| c.id.clone()).collect();
        let mut t: Template = serde_json::from_str(r#"{"id":"t","name":"Mine","kind":"clips","at":5}"#).unwrap();
        pack_clips(&p, p.seq(), &sel, &mut t).unwrap();
        let t: Template = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!((t.clips.len(), t.clips[0].row, t.clips[0].c.start, t.dur), (2, 0, 0, 50.0));
        let mut q = Project::new("Other");
        q.seq_mut().fps = Fps { num: 60, den: 1 };
        let r = (60.0 / t.fps * 50.0f64).round() as i64;
        let (ids, fresh) = unpack(&mut q, t.clone(), 30);
        assert_eq!((ids.len(), fresh.len()), (2, 1));
        assert!(q.seq().clips().all(|c| c.start == 30 && c.dur == r && c.link_id.is_some() && c.media_id.as_ref() == Some(&fresh[0])));
        let on: Vec<&str> = q.seq().tracks.iter().filter(|t| !t.clips.is_empty()).map(|t| &t.name[..]).collect();
        assert_eq!(on, ["V1", "A1"]);
        // The second time the first track is taken, and the file is known.
        let (_, fresh) = unpack(&mut q, t, 30);
        assert_eq!((fresh.len(), q.seq().clips().count(), q.media.len()), (0, 4, 1));
        assert!(q.seq().tracks.iter().all(|t| t.clips.len() < 2));
    }
    #[test]
    fn clips_become_layers_and_graphics_travel_along() {
        let mut p = project();
        // A graphic with a shape in it, used as a clip above the others.
        let mut g = Project::with("G", Sequence::composition("C", 640, 360, Fps::default(), 2.0));
        let v = crate::vector::Vector {
            parts: vec![crate::vector::Part::new(crate::vector::Form::Star, "a"), crate::vector::Part::new(crate::vector::Form::Rect, "b")],
        };
        let c = Clip { vector: Some(Arc::new(v)), ..Clip::new(ClipKind::Vector, 0, 50) };
        let shape = c.id.clone();
        g.seq_mut().tracks.push(Arc::new(Track { clips: vec![Arc::new(c)], ..Track::new(TrackKind::Video, "1") }));
        assert_eq!(g.seq_mut().split_shapes(&shape).len(), 2);
        let m = Media { path: "x.mgpro".into(), comp: Some(g.active.clone()), ..Media::of_sequence(g.seq(), false) };
        let id = m.id.clone();
        p.media.insert(id.clone(), Arc::new(m.clone()));
        p.take_graphic(&id, crate::graphic::graft(&g, &g.active, &id));
        let pair = p.clips_from(&p.media[&id].clone(), 10, None);
        p.seq_mut().place(pair, crate::ops::Place::Top, None, None);
        let all: HashSet<Id> = p.seq().clips().map(|c| c.id.clone()).collect();
        let q = graphic(&p, p.seq(), &all, "New").unwrap();
        let q = Project::read(&q.to_json(), crate::suite::Program::Graphics).unwrap();
        assert!(q.seq().graphic && q.seq().tracks.iter().all(|t| t.clips.len() == 1));
        assert_eq!(q.seq().clips().count(), all.len());
        let m = q.media.values().find(|m| m.comp.is_some() && m.owner.is_none()).unwrap();
        let inner = &q.sequences[m.sequence_id.as_ref().unwrap()];
        assert_eq!((inner.owner.as_ref(), inner.clips().count(), q.seq_order.len()), (Some(&m.id), 2, 1));
        // A second time it is known already, and nothing is there twice.
        let mut r = p.clone();
        let (n, k) = (r.sequences.len(), r.media.len());
        let t = pack(&p, p.seq(), &all).unwrap();
        unpack(&mut r, serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap(), 500);
        assert_eq!((r.sequences.len(), r.media.len()), (n, k));
    }
    #[test]
    fn a_project_moves_into_one_folder() {
        let d = std::env::temp_dir().join(format!("mpp-test-{}", uid()));
        for (f, t) in [("a/x.mp4", "one"), ("b/X.mp4", "twoo")] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), t).unwrap();
        }
        let mut p = project();
        let of = |f: &str| d.join(f).to_string_lossy().into_owned();
        Arc::make_mut(p.media.get_mut("m").unwrap()).path = of("a/x.mp4");
        p.media.insert("n".into(), Arc::new(Media { id: "n".into(), path: of("b/X.mp4"), ..Default::default() }));
        let mut u = p.clone();
        only_used(&mut u);
        assert_eq!(u.media.len(), 1);
        let (f, n, size) = collect(p, &d.join("out"), &Task::new("t", "t", None)).unwrap();
        assert_eq!((n, size), (2, 7));
        let q = Project::from_json(&std::fs::read_to_string(f).unwrap()).unwrap();
        let read = |id: &str| std::fs::read_to_string(&q.media[id].path).unwrap();
        assert_eq!((read("m"), read("n")), ("one".into(), "twoo".into()));
        assert!(q.media.values().all(|m| Path::new(&m.path).starts_with(d.join("out/Media"))));
        std::fs::remove_dir_all(d).unwrap();
    }
}
