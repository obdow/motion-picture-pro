//! What connects the programs of the suite: graphics from files that renew themselves, and one clipboard for both.
use crate::app::App;
use crate::graphic::{Graft, finished, graft};
use crate::library::{ext, short};
use crate::model::*;
use crate::ops::{Ids, Place};
use crate::prefs;
use crate::share::Template;
use crate::suite::{self, Program};
use crate::work::Ask as _;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Files that become a sequence of their own in the editor.
pub fn is_graphic(f: &str) -> bool {
    matches!(ext(f).as_str(), "mgpro" | "svg")
}
/// When a file was changed, and its size.
pub fn stamp(f: &str) -> Option<(f64, f64)> {
    let m = std::fs::metadata(f).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((t.as_millis() as f64, m.len() as f64))
}
/// The project in a file, and whether something in it could not be taken over.
fn read(f: &str) -> Result<(Project, bool), String> {
    if ext(f) == "svg" {
        return crate::svg::project(f, bare(f));
    }
    let t = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
    Ok((crate::library::find_beside(Project::read(&t, Program::Graphics)?, f), false))
}
fn bare(f: &str) -> &str {
    let n = short(f);
    n.rsplit_once('.').map_or(n, |x| x.0)
}
/// The compositions of a file, ready for the media panel.
pub fn open(f: &str, bin: &str) -> Result<(Vec<(Media, Graft)>, bool), String> {
    let (mtime, size) = stamp(f).ok_or("The file is not there")?;
    let (p, less) = read(f)?;
    let l = finished(&p);
    let one = l.len() == 1;
    let of = |q: &Id| {
        let s = p.sequences.get(q)?;
        let name = if one { bare(f).to_string() } else { format!("{}: {}", bare(f), s.name) };
        let m = Media { name, path: f.into(), bin: bin.into(), comp: Some(q.clone()), mtime, size, ..Media::of_sequence(s, false) };
        let g = graft(&p, q, &m.id);
        Some((m, g))
    };
    Ok((l.iter().filter_map(of).collect(), less))
}
/// Looks at the files of all graphics once in a while, without waking the window.
#[derive(Default)]
pub struct Watch {
    /// The file, and how it was when it was read.
    files: Arc<Mutex<HashMap<String, (f64, f64)>>>,
    seen: Option<Arc<Project>>,
    runs: bool,
}
impl App {
    pub fn watch_graphics(&mut self) {
        if suite::graphics() {
            self.watch_calls();
        }
        if self.links.seen.as_ref().is_some_and(|p| Arc::ptr_eq(p, &self.doc.p)) {
            return;
        }
        self.links.seen = Some(self.doc.p.clone());
        let l = self.doc.p.media.values().filter(|m| m.comp.is_some() && m.owner.is_none());
        let new: HashMap<String, (f64, f64)> = l.map(|m| (m.path.clone(), (m.mtime, m.size))).collect();
        let some = !new.is_empty();
        *self.links.files.lock().unwrap() = new;
        if some && !self.links.runs {
            self.links.runs = true;
            let (files, post) = (self.links.files.clone(), self.work.post());
            std::thread::spawn(move || {
                loop {
                    let l = files.lock().unwrap().clone();
                    for (f, old) in l {
                        let Some(now) = stamp(&f).filter(|n| *n != old) else { continue };
                        // Also when it can't be read, so that it isn't tried again and again.
                        if let Some(x) = files.lock().unwrap().get_mut(&f) {
                            *x = now;
                        }
                        let r = read(&f);
                        post(Box::new(move |a: &mut App| a.renew(&f, now, r)));
                    }
                    std::thread::sleep(Duration::from_millis(700));
                }
            });
        }
    }
    /// A graphic was saved again.
    fn renew(&mut self, f: &str, (mtime, size): (f64, f64), p: Result<(Project, bool), String>) {
        let l: Vec<Arc<Media>> = self.doc.p.media.values().filter(|m| m.path == f && m.owner.is_none()).cloned().collect();
        if l.is_empty() {
            return;
        }
        let p = match p {
            Ok(p) => p.0,
            Err(e) => {
                for m in l {
                    self.doc.fact(&m.id, |m| (m.mtime, m.size) = (mtime, size));
                }
                return self.error(format!("{} was changed, but could not be read: {e}", short(f)));
            }
        };
        for m in l {
            let Some(q) = m.comp.as_ref().filter(|q| p.sequences.contains_key(*q)) else {
                self.say(format!("The composition of {} is no longer in its file", m.name));
                self.doc.fact(&m.id, |m| (m.mtime, m.size) = (mtime, size));
                continue;
            };
            self.doc.graphic(&m.id, &graft(&p, q, &m.id));
            self.doc.fact(&m.id, |m| (m.mtime, m.size) = (mtime, size));
            self.ready_graphic(&m.id);
        }
        self.done(format!("{} was updated", bare(f)));
    }
    /// The films and pictures inside of a graphic need the same care as others.
    pub fn ready_graphic(&mut self, id: &Id) {
        let l: Vec<Arc<Media>> = self.doc.p.media.values().filter(|m| m.owner.as_ref() == Some(id)).cloned().collect();
        for m in l {
            self.status.entry(m.id.clone()).or_default().offline = !m.path.is_empty() && !Path::new(&m.path).exists();
            self.prepare(&m);
        }
        self.status.entry(id.clone()).or_default().offline = false;
        self.update_proxies();
    }
    /// Another file for a graphic. The composition with the same name counts, otherwise the first one.
    pub fn relink_graphic(&mut self, id: Id, path: String) {
        self.work.aside(
            move || open(&path, ""),
            move |a, r| {
                let l = match r {
                    Ok(l) => l.0,
                    Err(e) => return a.error(format!("That file could not be used: {e}")),
                };
                let Some(old) = a.doc.p.media.get(&id).cloned() else { return };
                let Some((new, _)) = l.iter().find(|x| x.0.comp == old.comp).or(l.first()) else { return };
                let Ok((p, _)) = read(&new.path) else { return };
                let Some(q) = &new.comp else { return };
                let m = Media { id: id.clone(), name: old.name.clone(), bin: old.bin.clone(), ..new.clone() };
                let g = graft(&p, q, &id);
                a.doc.edit(&format!("Relink {}", old.name), false, |p| {
                    p.media.insert(id.clone(), Arc::new(m));
                    p.take_graphic(&id, g);
                });
                a.ready_graphic(&id);
            },
        );
    }
    /// Opens a graphic where it was made.
    pub fn edit_graphic(&mut self, f: &str) {
        if ext(f) == "svg" {
            return self.say("This is a drawing. Open it in a drawing program, and it is updated here when you save it");
        }
        if !Path::new(f).exists() {
            return self.error("The file of this graphic is missing. Use Replace file… in the media panel to find it");
        }
        if self.has_graphics() && !call(f) && !suite::launch(Program::Graphics, f) {
            self.error("Motion Graphics Pro could not be started. Run the installer again to repair it");
        }
    }
    /// People can leave out Motion Graphics Pro when they install the editor. Says so when it is needed.
    fn has_graphics(&mut self) -> bool {
        let there = Program::Graphics.exe().is_some();
        if !there {
            self.error("Motion Graphics Pro isn't installed. Run the installer again and tick it");
        }
        there
    }
    pub fn split_shapes(&mut self, id: &Id) {
        let l = self.edit_seq("Split shapes into layers", |s| s.split_shapes(id));
        self.set_sel(l);
    }
    /// A drawing from a file becomes shapes that can be changed here. Its file no longer matters to them.
    pub fn into_shapes(&mut self, id: &Id) {
        let p = self.doc.p.clone();
        let (s, c) = (p.seq(), self.seq().clip(id).cloned());
        let of = |c: &Clip| {
            let q = p.sequences.get(p.media_of(c)?.sequence_id.as_ref()?)?;
            let v = q.clips().find_map(|c| c.vector.clone())?;
            let (x, y) = (s.width as f64 / q.width as f64, s.height as f64 / q.height as f64);
            Some((
                v,
                if c.fit == Fit::Fill {
                    x.max(y)
                } else if c.fit == Fit::Fit {
                    x.min(y)
                } else {
                    1.0
                },
            ))
        };
        let Some((v, k)) = c.as_ref().and_then(|c| of(c)) else { return };
        self.edit_seq("Turn into shapes", |s| {
            if let Some(c) = s.clip_mut(id) {
                (c.kind, c.media_id, c.vector) = (ClipKind::Vector, None, Some(Arc::new((*v).clone().resized(k))));
            }
        });
    }
    /// Opens the graphic of the selected clip, or the one that is selected in the media panel.
    pub fn edit_chosen(&mut self) {
        let clip = self.ui.sel.iter().filter_map(|i| self.seq().clip(i)).find_map(|c| self.graphic_of(c));
        let of = |i: &Id| self.doc.p.media.get(i).filter(|m| m.comp.is_some()).map(|m| m.path.clone());
        match clip.or_else(|| self.ui.sel_media.iter().find_map(of)) {
            Some(f) => self.edit_graphic(&f),
            None => self.say("Select a graphic first"),
        }
    }
    pub fn can_paste(&self) -> bool {
        self.copied.is_some() || !self.copied_keys.is_empty() || board().exists()
    }
    /// The graphic behind a clip, if it is one.
    pub fn graphic_of(&self, c: &Clip) -> Option<String> {
        let m = self.doc.p.media_of(c)?;
        (m.comp.is_some() && m.owner.is_none()).then(|| m.path.clone())
    }
    fn ask_graphic(&self, title: &'static str, name: &str, then: impl FnOnce(&mut App, String) + Send + 'static) {
        let folder = self.doc.path.as_ref().and_then(|f| Path::new(f).parent()).map(|p| p.to_path_buf());
        let name = format!("{name}.mgpro");
        self.work.aside(
            move || {
                let mut d = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter(Program::Graphics.work(), &["mgpro"]);
                if let Some(f) = folder {
                    d = d.set_directory(f);
                }
                d.ask_save().map(|p| p.to_string_lossy().into_owned())
            },
            move |a, f| {
                if let Some(f) = f {
                    then(a, if ext(&f) == "mgpro" { f } else { format!("{f}.mgpro") });
                }
            },
        );
    }
    /// An empty graphic in the size of this sequence, at the playhead.
    pub fn new_graphic(&mut self) {
        if !self.has_graphics() {
            return;
        }
        self.ask_graphic("New graphic", "Graphic", |a, f| {
            let s = a.seq();
            let n = bare(&f).to_string();
            let p = Project {
                app: Program::Graphics.file().into(),
                ..Project::with(&n, Sequence::composition(&n, s.width, s.height, s.fps, 5.0))
            };
            if let Err(e) = prefs::write_safely(Path::new(&f), p.to_json().as_bytes()) {
                return a.error(format!("Could not save: {e}"));
            }
            let at = a.playhead();
            a.import(vec![f.clone()], move |a, ids| {
                if !ids.is_empty() {
                    a.add_clips(ids, at, None, None, Place::Top);
                    a.edit_graphic(&f);
                }
            });
        });
    }
    /// The selected clips become the layers of a graphic, which takes their place.
    pub fn into_graphic(&mut self) {
        let sel = self.sel();
        if sel.is_empty() {
            return self.say("Select the clips for the graphic first");
        }
        if !self.has_graphics() {
            return;
        }
        self.ask_graphic("Turn clips into a graphic", "Graphic", move |a, f| {
            let n = bare(&f).to_string();
            let made = crate::share::graphic(&a.doc.p, a.seq(), &sel, &n).and_then(|p| {
                prefs::write_safely(Path::new(&f), p.to_json().as_bytes())?;
                Ok(p.seq().clips().count())
            });
            if let Err(e) = made {
                return a.error(format!("The graphic could not be made: {e}"));
            }
            a.import(vec![f.clone()], move |a, ids| {
                let Some(m) = ids.first().and_then(|i| a.doc.p.media.get(i)).cloned() else { return };
                let new = a.doc.edit("Turn into a graphic", false, |p| p.swap(&sel, &m));
                a.set_sel(new);
                a.edit_graphic(&f);
            });
        });
    }
}

/// A small graphic for tests: a square that turns with a null, and a bar that is only there where a star is. Without a background.
pub fn sample(red: f64) -> Project {
    use crate::vector::{Form, Part, Vector};
    let mut s = Sequence::composition("Sample", 640, 360, Fps { num: 30, den: 1 }, 2.0);
    s.id = "sample".into();
    let mut add = |c: Clip| {
        let id = c.id.clone();
        s.tracks.push(Arc::new(Track { clips: vec![Arc::new(c)], ..Track::new(TrackKind::Video, "") }));
        id
    };
    let shape = |form, set: &[(&str, f64)]| {
        let p = Part::new(form, "Shape").with(set);
        Clip { vector: Some(Arc::new(Vector { parts: vec![p] })), ..Clip::new(ClipKind::Vector, 0, 60) }
    };
    let bar = add(shape(Form::Rect, &[("w", 300.0), ("h", 40.0), ("y", 120.0), ("r", 0.0), ("g", 0.0), ("b", 255.0)]));
    let star = add(shape(Form::Star, &[("w", 120.0), ("h", 120.0), ("y", 120.0)]));
    let square = add(shape(Form::Rect, &[("w", 80.0), ("h", 80.0), ("x", 100.0), ("r", red), ("g", 0.0), ("b", 0.0)]));
    let mut null = Clip::new(ClipKind::Null, 0, 60);
    null.tf.rotation.set_key(0.0, 0.0, Ease::Linear);
    null.tf.rotation.set_key(30.0, 90.0, Ease::Linear);
    let null = add(null);
    s.follow(&[square].into(), Some(&null), 0);
    if let Some(t) = s.tracks.iter_mut().find(|t| t.get(&star).is_some()) {
        Arc::make_mut(t).muted = true;
    }
    if let Some(c) = s.clip_mut(&bar) {
        c.window = Some(Window { layer: star, how: Through::Alpha });
    }
    Project { app: Program::Graphics.file().into(), ..Project::with("Sample", s) }
}

// ---- one clipboard for both ---------------------------------------------------------------
/// What was copied last, in a file that the other program can read.
#[derive(Serialize, Deserialize)]
pub struct Board {
    pub id: Id,
    pub from: String,
    #[serde(default)]
    pub clips: Option<Template>,
    #[serde(default)]
    pub keys: Vec<crate::anim::Copied>,
}
fn board() -> PathBuf {
    prefs::data().join("clipboard.json")
}
impl App {
    /// Lets the other program have what was just copied.
    pub fn offer(&mut self) {
        let sel = self.sel();
        let clips = if self.copied_keys.is_empty() { crate::share::pack(&self.doc.p, self.seq(), &sel).ok() } else { None };
        let b = Board { id: uid(), from: suite::me().file().into(), clips, keys: self.copied_keys.clone() };
        self.offered = Some(b.id.clone());
        self.work.aside(move || prefs::write_safely(&board(), serde_json::to_string(&b).unwrap_or_default().as_bytes()), |_, _| ());
    }
    /// Something that the other program copied after this one.
    pub fn take_offer(&mut self) -> Option<Board> {
        let b: Board = serde_json::from_str(&std::fs::read_to_string(board()).ok()?).ok()?;
        if self.offered.as_ref() == Some(&b.id) || b.from == suite::me().file() {
            return None;
        }
        Some(b)
    }
}

// ---- a graphic that is open already ---------------------------------------------------------
/// A running Motion Graphics Pro says which file it has open. The lock ends with the program, also after a crash.
pub struct Seat {
    _lock: std::fs::File,
    at: PathBuf,
    told: Option<String>,
}
fn seats() -> PathBuf {
    prefs::data().join("open")
}
fn same(a: &str, b: &str) -> bool {
    let full = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    full(a) == full(b)
}
impl App {
    fn watch_calls(&mut self) {
        if self.seat.is_none() {
            let d = seats();
            let at = d.join(std::process::id().to_string());
            let f = std::fs::create_dir_all(&d).and_then(|_| std::fs::File::create(at.with_extension("lock")));
            let Some(f) = f.ok().filter(|f| f.try_lock().is_ok()) else { return };
            let call = at.with_extension("call");
            _ = std::fs::remove_file(&call);
            self.seat = Some(Seat { _lock: f, at, told: None });
            let post = self.work.post();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(400));
                    if std::fs::remove_file(&call).is_ok() {
                        post(Box::new(|a: &mut App| {
                            use eframe::egui::{ViewportCommand, ViewportId};
                            a.ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
                            a.ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                        }));
                    }
                }
            });
        }
        let now = self.doc.path.clone();
        if let Some(s) = self.seat.as_mut().filter(|s| s.told != now) {
            _ = std::fs::write(s.at.with_extension("file"), now.as_deref().unwrap_or(""));
            s.told = now;
        }
    }
}
/// Brings the program to the front that has this file open. Says no when none has.
pub fn call(file: &str) -> bool {
    let Ok(l) = std::fs::read_dir(seats()) else { return false };
    for f in l.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "lock")) {
        let gone = std::fs::File::options().write(true).open(&f).is_ok_and(|x| x.try_lock().is_ok());
        if gone {
            ["lock", "file", "call"].iter().for_each(|e| _ = std::fs::remove_file(f.with_extension(e)));
        } else if std::fs::read_to_string(f.with_extension("file")).is_ok_and(|t| same(&t, file)) {
            #[cfg(windows)]
            if let Some(id) = f.file_stem().and_then(|n| n.to_str()?.parse().ok()) {
                // Otherwise Windows only lets its button in the taskbar blink.
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(id) };
            }
            return std::fs::write(f.with_extension("call"), "").is_ok();
        }
    }
    false
}
/// Everything of a selection that one layer above the others takes the place of.
impl Project {
    fn swap(&mut self, ids: &Ids, m: &Arc<Media>) -> Vec<Id> {
        let s = self.seq().clone();
        let l = s.tracks.iter().filter(|t| !t.locked);
        let of = |k| l.clone().filter(|t| t.kind == k && t.clips.iter().any(|c| ids.contains(&c.id))).map(|t| t.id.clone()).next();
        let (v, a) = (of(TrackKind::Video), of(TrackKind::Audio));
        let Some(at) = l.clone().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id)).map(|c| c.start).min() else { return vec![] };
        let mut pair = self.clips_from(m, at, None);
        pair.v = pair.v.filter(|_| v.is_some());
        pair.a = pair.a.filter(|_| a.is_some());
        let s = self.seq_mut();
        s.remove(ids, false);
        // Clips in between that were not chosen stay, so it goes above them.
        let end = [&pair.v, &pair.a].into_iter().flatten().map(|c| c.end()).max().unwrap_or(at);
        let free = [&v, &a].into_iter().flatten().all(|t| s.tracks.iter().any(|q| q.id == *t && q.free(at, end)));
        if free { s.place(pair, Place::Overwrite, v.as_deref(), a.as_deref()) } else { s.place(pair, Place::Top, None, None) }
    }
}
