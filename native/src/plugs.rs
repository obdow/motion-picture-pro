//! Sound plug-ins, seen from the editor: which ones there are, and the ones at work in other processes.
//! `plughost.rs` is the other side. Nothing here loads a plug-in, so a bad one can never take the editor along.
use crate::dsp::{Proc, Set};
use crate::looks::EffectDef;
use crate::media::Res;
use crate::model::{AudioFx, Plug, uid};
use crate::plughost::{SOUND, TALK, pack, receive, send};
use crate::vst::{About, Knob, MOST, Point};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, unbounded};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- what there is -----------------------------------------------------------------------
/// What is known about one file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    time: u64,
    list: Vec<About>,
    /// Video effects, as `looks.rs` reads them.
    films: Vec<Json>,
    /// Effects of the file that can't be used, with the reason.
    bad: Vec<String>,
    /// Why nothing in it can be used.
    err: Option<String>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Shelf {
    /// More folders to look in.
    folders: Vec<String>,
    files: std::collections::BTreeMap<String, Seen>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub about: About,
    pub path: String,
}
static SHELF: LazyLock<RwLock<Shelf>> = LazyLock::new(|| {
    let t = std::fs::read_to_string(shelf_file()).unwrap_or_default();
    RwLock::new(serde_json::from_str(&t).unwrap_or_default())
});
/// Files that are being looked at: done and all. Zero means that nothing is going on.
static LOOKING: (AtomicUsize, AtomicUsize) = (AtomicUsize::new(0), AtomicUsize::new(0));
static SEEN: AtomicU64 = AtomicU64::new(1);
/// Rises when something happened to a plug-in that chains have to know.
pub fn seen() -> u64 {
    SEEN.load(Relaxed)
}
fn shelf_file() -> PathBuf {
    crate::prefs::data().join("plugins.json")
}
fn save_shelf() {
    let t = serde_json::to_string(&*SHELF.read().unwrap()).unwrap_or_default();
    _ = std::fs::write(shelf_file(), t);
}
/// Where plug-ins are installed. The makers agreed on these places.
pub fn places() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let tests: Vec<PathBuf> = [env("MPP_VST3"), env("MPP_OFX")].into_iter().flatten().collect();
    if !tests.is_empty() {
        return tests;
    }
    let more: Vec<PathBuf> = std::env::var_os("OFX_PLUGIN_PATH").map_or(vec![], |p| std::env::split_paths(&p).collect());
    let mut l: Vec<PathBuf> = if cfg!(windows) {
        let all =
            env("CommonProgramW6432").or_else(|| env("CommonProgramFiles")).unwrap_or_else(|| r"C:\Program Files\Common Files".into());
        let mine = env("LOCALAPPDATA").map(|d| d.join("Programs").join("Common").join("VST3"));
        [Some(all.join("VST3")), mine, Some(all.join("OFX").join("Plugins"))].into_iter().flatten().collect()
    } else {
        vec![crate::prefs::home(".vst3"), "/usr/local/lib/vst3".into(), "/usr/lib/vst3".into(), "/usr/OFX/Plugins".into()]
    };
    l.extend(more);
    l
}
pub fn folders() -> Vec<String> {
    SHELF.read().unwrap().folders.clone()
}
pub fn set_folders(l: Vec<String>) {
    SHELF.write().unwrap().folders = l;
    save_shelf();
}
fn find(d: &Path, deep: usize, l: &mut Vec<PathBuf>) {
    for f in std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()) {
        if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("vst3")) || is_film(&f) {
            l.push(f);
        } else if deep > 0 && f.is_dir() {
            find(&f, deep - 1, l);
        }
    }
}
fn is_film(p: &Path) -> bool {
    p.to_string_lossy().to_lowercase().ends_with(".ofx.bundle")
}
fn changed_at(p: &Path) -> u64 {
    let f = if is_film(p) { crate::ofx::program(p) } else { crate::vst::program(p) };
    let t = std::fs::metadata(f).and_then(|m| m.modified()).ok();
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}
/// All effects, by name. Instruments are left out: they make sound, but change none.
pub fn list() -> Vec<Known> {
    let s = SHELF.read().unwrap();
    let mut l: Vec<Known> = vec![];
    for (p, f) in &s.files {
        for a in &f.list {
            let only_plays = a.sort.contains("Instrument") && !a.sort.contains("Fx");
            if !only_plays && !l.iter().any(|k| k.about.uid == a.uid) {
                l.push(Known { about: a.clone(), path: p.clone() });
            }
        }
    }
    l.sort_by_cached_key(|k| (k.about.name.to_lowercase(), k.about.vendor.to_lowercase()));
    l
}
/// Files that can't be used, and why.
pub fn troubles() -> Vec<(String, String)> {
    let s = SHELF.read().unwrap();
    s.files.iter().flat_map(|(p, f)| f.err.iter().chain(&f.bad).map(|e| (p.clone(), e.clone())).collect::<Vec<_>>()).collect()
}
// ---- video effects -----------------------------------------------------------------------
type Films = HashMap<String, (Json, &'static EffectDef)>;
static FILMS: LazyLock<RwLock<Films>> = LazyLock::new(|| RwLock::new(read_films(&Films::new())));
/// Descriptions stay in memory for good, because the rest of the app treats them like those of the built-in effects.
fn read_films(old: &Films) -> Films {
    let mut l = Films::new();
    for j in SHELF.read().unwrap().files.values().flat_map(|f| &f.films) {
        let Some(k) = j["type"].as_str() else { continue };
        let def = match old.get(k).filter(|o| o.0 == *j) {
            Some(o) => o.1,
            None => match serde_json::from_value::<EffectDef>(j.clone()) {
                Ok(d) => Box::leak(Box::new(d)),
                Err(_) => continue,
            },
        };
        l.entry(k.into()).or_insert((j.clone(), def));
    }
    l
}
pub fn film(kind: &str) -> Option<&'static EffectDef> {
    FILMS.read().unwrap().get(kind).map(|f| f.1)
}
/// All video effects, by group and name.
pub fn films() -> Vec<&'static EffectDef> {
    let mut l: Vec<_> = FILMS.read().unwrap().values().map(|f| f.1).collect();
    l.sort_by_cached_key(|d| (d.cat.is_empty(), d.cat.to_lowercase(), d.name.to_lowercase()));
    l
}
pub fn film_path(kind: &str) -> Option<String> {
    SHELF.read().unwrap().files.iter().find(|f| f.1.films.iter().any(|j| j["type"] == kind)).map(|f| f.0.clone())
}
/// Why the last export had to go without a plug-in.
static LOST: Mutex<Option<String>> = Mutex::new(None);
pub fn lost() -> Option<String> {
    lock(&LOST).take()
}
fn path_of(uid: &str) -> Option<String> {
    SHELF.read().unwrap().files.iter().find(|f| f.1.list.iter().any(|a| a.uid == uid)).map(|f| f.0.clone())
}
pub fn looking() -> Option<(usize, usize)> {
    let n = LOOKING.1.load(Relaxed);
    (n > 0).then(|| (LOOKING.0.load(Relaxed), n))
}
/// Looks for new and changed files, in the background. `all` also tries those again that failed.
pub fn look(all: bool) {
    // Two at the same time would only do the work twice.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    (LOOKING.0.store(0, Relaxed), LOOKING.1.store(1, Relaxed));
    _ = std::thread::Builder::new().name("plug-ins".into()).spawn(move || {
        look_now(all);
        LOOKING.1.store(0, Relaxed);
        BUSY.store(false, Relaxed);
        wake();
    });
}
fn look_now(all: bool) {
    let mut l = vec![];
    for d in places().into_iter().chain(folders().into_iter().map(PathBuf::from)) {
        find(&d, 4, &mut l);
    }
    l.sort();
    l.dedup();
    let there: HashSet<String> = l.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let mut todo: Vec<(String, u64)> = vec![];
    {
        let mut s = SHELF.write().unwrap();
        s.files.retain(|p, _| there.contains(p));
        for p in &l {
            let (k, t) = (p.to_string_lossy().into_owned(), changed_at(p));
            if s.files.get(&k).is_none_or(|f| f.time != t || all && (f.err.is_some() || !f.bad.is_empty())) {
                todo.push((k, t));
            }
        }
    }
    LOOKING.1.store(todo.len(), Relaxed);
    wake();
    let (next, todo) = (AtomicUsize::new(0), &todo);
    std::thread::scope(|s| {
        for _ in 0..3.min(todo.len()) {
            s.spawn(|| {
                while let Some((p, time)) = todo.get(next.fetch_add(1, Relaxed)) {
                    let seen = look_at(p).unwrap_or_else(|e| Seen { err: Some(e), ..Default::default() });
                    SHELF.write().unwrap().files.insert(p.clone(), Seen { time: *time, ..seen });
                    LOOKING.0.fetch_add(1, Relaxed);
                    wake();
                }
            });
        }
    });
    save_shelf();
    let new = read_films(&FILMS.read().unwrap());
    *FILMS.write().unwrap() = new;
    crate::films::TURN.fetch_add(1, Relaxed);
    SEEN.fetch_add(1, Relaxed);
}
pub fn process(what: &str, file: &str) -> Res<(Child, ChildStdin, std::process::ChildStdout)> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(exe);
    c.args([what, file]).stdin(Stdio::piped()).stdout(Stdio::piped());
    c.stderr(if std::env::var_os("MPP_LOUD").is_some() { Stdio::inherit() } else { Stdio::null() });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(NO_WINDOW);
    }
    let mut c = c.spawn().map_err(|e| format!("It could not start: {e}"))?;
    let (i, o) = (c.stdin.take().unwrap(), c.stdout.take().unwrap());
    Ok((c, i, o))
}
fn look_at(p: &str) -> Res<Seen> {
    let (mut c, _in, mut out) = process("--plugin-scan", p)?;
    let (tx, rx) = bounded(1);
    std::thread::spawn(move || _ = tx.send(receive(&mut out)));
    let r = rx.recv_timeout(Duration::from_secs(60));
    _ = c.kill();
    _ = c.wait();
    let b = match r {
        Ok(Some(b)) => b.2,
        Ok(None) => return Err("It crashed when it was loaded".into()),
        Err(_) => return Err("It did not answer within a minute".into()),
    };
    let j: Json = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    match j["err"].as_str() {
        Some(e) => Err(e.into()),
        None => {
            let list = serde_json::from_value(j["ok"].clone()).map_err(|e| e.to_string())?;
            let films = j["films"].as_array().cloned().unwrap_or_default();
            Ok(Seen { list, films, bad: serde_json::from_value(j["bad"].clone()).unwrap_or_default(), ..Default::default() })
        }
    }
}

// ---- news for the interface -----------------------------------------------------------------
#[derive(Clone, Debug)]
pub enum Event {
    /// A knob was moved in the plug-in's window.
    Edit {
        key: String,
        id: u32,
        v: f64,
        name: String,
    },
    /// The plug-in remembers something else now. With the values of all its settings.
    State {
        key: String,
        state: Arc<str>,
        values: HashMap<u32, f64>,
    },
    Stopped {
        name: String,
    },
    Error(String),
}
static EVENTS: Mutex<Vec<Event>> = Mutex::new(vec![]);
type Wake = Box<dyn Fn() + Send + Sync>;
static WAKE: RwLock<Option<Wake>> = RwLock::new(None);
pub fn on_news(f: impl Fn() + Send + Sync + 'static) {
    *WAKE.write().unwrap() = Some(Box::new(f));
}
pub fn wake() {
    if let Some(f) = &*WAKE.read().unwrap() {
        f();
    }
}
pub fn events() -> Vec<Event> {
    std::mem::take(&mut lock(&EVENTS))
}

// ---- plug-ins at work ---------------------------------------------------------------------------
/// A process with one plug-in file.
struct Host {
    child: Mutex<Child>,
    to: Mutex<ChildStdin>,
    at_work: Mutex<HashMap<u32, Arc<Inst>>>,
    dead: AtomicBool,
}
impl Host {
    fn send(&self, kind: u8, who: u32, b: &[u8]) -> bool {
        send(&mut *lock(&self.to), kind, who, &[b]).is_ok()
    }
    fn kill(&self) {
        _ = lock(&self.child).kill();
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.kill();
        _ = lock(&self.child).wait();
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Stage {
    Starting,
    Ready,
    Failed(String),
}
struct State {
    stage: Stage,
    knobs: Arc<Vec<Knob>>,
    window: bool,
    open: bool,
    lat: usize,
    values: HashMap<u32, f64>,
    /// What the plug-in remembers, as far as the editor knows.
    known: Arc<str>,
    /// The same before anything was changed. A project that says nothing about it means this.
    first: Arc<str>,
    /// The values that were sent last, by setting.
    sent: HashMap<u32, f64>,
    /// Knobs that someone holds or has just let go. The window is ahead of the project then.
    held: HashMap<u32, (bool, Instant, f64)>,
    words: HashMap<u32, (f64, String)>,
    asked: HashMap<u32, f64>,
    used: Instant,
    /// Sound went through it since it was last reset.
    ran: bool,
}
/// One plug-in at work, for one effect of one clip, track or sequence.
pub struct Inst {
    pub key: String,
    pub uid: String,
    name: String,
    offline: bool,
    id: u32,
    host: std::sync::OnceLock<Arc<Host>>,
    busy: AtomicBool,
    s: Mutex<State>,
    sound: (Sender<Vec<u8>>, Receiver<Vec<u8>>),
    calls: Mutex<HashMap<u64, Sender<Res<Json>>>>,
}
#[derive(Default)]
struct Pool {
    hosts: HashMap<(String, bool), Arc<Host>>,
    insts: Vec<Arc<Inst>>,
    /// Plug-ins that stopped by themselves. They stay off until someone wants to try again.
    failed: HashMap<String, String>,
    wanted: HashSet<String>,
}
static POOL: LazyLock<Mutex<Pool>> = LazyLock::new(Default::default);
pub fn key(owner: &str, fx: &str) -> String {
    format!("{owner}/{fx}")
}
fn host(path: &str, offline: bool) -> Res<Arc<Host>> {
    let mut pool = lock(&POOL);
    let k = (path.to_string(), offline);
    if let Some(h) = pool.hosts.get(&k).filter(|h| !h.dead.load(Relaxed)) {
        return Ok(h.clone());
    }
    let (child, to, mut from) = process("--plugins", path)?;
    let h = Arc::new(Host { child: Mutex::new(child), to: Mutex::new(to), at_work: Mutex::default(), dead: AtomicBool::new(false) });
    let weak = Arc::downgrade(&h);
    std::thread::spawn(move || {
        while let Some((kind, who, b)) = receive(&mut from) {
            let Some(h) = weak.upgrade() else { return };
            let i = lock(&h.at_work).get(&who).cloned();
            match (i, kind) {
                (Some(i), SOUND) => _ = i.sound.0.send(b),
                (Some(i), _) => _ = serde_json::from_slice(&b).map(|j| i.hear(&j)),
                _ => {}
            }
        }
        // The process has ended. Whoever still works with it has lost its plug-in.
        let Some(h) = weak.upgrade() else { return };
        h.dead.store(true, Relaxed);
        let l: Vec<Arc<Inst>> = lock(&h.at_work).drain().map(|x| x.1).collect();
        for i in l {
            i.fail("It stopped working");
        }
    });
    pool.hosts.insert(k, h.clone());
    Ok(h)
}
impl Inst {
    fn start(key: &str, p: &Plug, offline: bool) -> Arc<Inst> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let s = State {
            stage: Stage::Starting,
            knobs: Arc::default(),
            window: false,
            open: false,
            lat: 0,
            values: HashMap::new(),
            known: p.state.clone(),
            first: "".into(),
            sent: HashMap::new(),
            held: HashMap::new(),
            words: HashMap::new(),
            asked: HashMap::new(),
            used: Instant::now(),
            ran: false,
        };
        let i = Arc::new(Inst {
            key: key.into(),
            uid: p.uid.clone(),
            name: p.name.clone(),
            offline,
            id: NEXT.fetch_add(1, Relaxed),
            host: Default::default(),
            busy: AtomicBool::new(false),
            s: Mutex::new(s),
            sound: unbounded(),
            calls: Mutex::default(),
        });
        let (i2, state) = (i.clone(), p.state.clone());
        std::thread::spawn(move || {
            let r = i2.begin(&state);
            let mut s = lock(&i2.s);
            match r {
                Ok(j) => {
                    s.stage = Stage::Ready;
                    s.window = j["window"] == true;
                    s.first = j["first"].as_str().unwrap_or_default().into();
                    i2.learn(&mut s, &j);
                }
                Err(e) if s.stage == Stage::Starting => {
                    drop(s);
                    i2.fail(&e);
                }
                Err(_) => {}
            }
            SEEN.fetch_add(1, Relaxed);
            wake();
        });
        i
    }
    fn begin(self: &Arc<Self>, state: &str) -> Res<Json> {
        let path = path_of(&self.uid).ok_or("It is not installed")?;
        let h = host(&path, self.offline)?;
        lock(&h.at_work).insert(self.id, self.clone());
        self.host.set(h).ok();
        self.call(json!({ "do": "new", "uid": self.uid, "state": state, "offline": self.offline }), 60)
    }
    fn tell(&self, j: &Json) -> bool {
        self.host.get().is_some_and(|h| h.send(TALK, self.id, j.to_string().as_bytes()))
    }
    fn call(&self, mut j: Json, secs: u64) -> Res<Json> {
        static N: AtomicU64 = AtomicU64::new(1);
        let n = N.fetch_add(1, Relaxed);
        j["n"] = n.into();
        let (tx, rx) = bounded(1);
        lock(&self.calls).insert(n, tx);
        let r = if self.tell(&j) { rx.recv_timeout(Duration::from_secs(secs)) } else { Err(RecvTimeoutError::Disconnected) };
        lock(&self.calls).remove(&n);
        r.unwrap_or_else(|e| Err(if e == RecvTimeoutError::Timeout { "It does not answer" } else { "It stopped working" }.into()))
    }
    fn learn(&self, s: &mut State, j: &Json) {
        if let Ok(k) = serde_json::from_value::<Vec<Knob>>(j["knobs"].clone()) {
            s.knobs = Arc::new(k);
        }
        if let Ok(v) = serde_json::from_value::<Vec<(u32, f64)>>(j["values"].clone()) {
            s.values = v.into_iter().collect();
        }
        if let Some(l) = j["lat"].as_u64() {
            s.lat = l as usize;
        }
    }
    /// Something the other process says.
    fn hear(&self, j: &Json) {
        if let Some(n) = j["re"].as_u64() {
            let r = j["err"].as_str().map_or(Ok(j["ok"].clone()), |e| Err(e.to_string()));
            if let Some(t) = lock(&self.calls).remove(&n) {
                _ = t.send(r);
            } else if let Ok(j) = r
                && let Ok(l) = serde_json::from_value::<Vec<(u32, f64, String)>>(j)
            {
                lock(&self.s).words.extend(l.into_iter().map(|(id, v, t)| (id, (v, t))));
                wake();
            }
            return;
        }
        let mut s = lock(&self.s);
        if let Some(on) = j["open"].as_bool() {
            s.open = on;
        }
        self.learn(&mut s, j);
        if j["lat"].is_u64() {
            SEEN.fetch_add(1, Relaxed);
        }
        if let Ok((id, on)) = serde_json::from_value::<(u32, bool)>(j["hold"].clone()) {
            let v = s.held.get(&id).map_or(f64::NAN, |h| h.2);
            s.held.insert(id, (on, Instant::now(), v));
        }
        let mut news = None;
        if let Ok((id, v)) = serde_json::from_value::<(u32, f64)>(j["edit"].clone()) {
            let on = s.held.get(&id).is_some_and(|h| h.0);
            s.held.insert(id, (on, Instant::now(), v));
            s.values.insert(id, v);
            s.sent.insert(id, v);
            let name = s.knobs.iter().find(|k| k.id == id).map(|k| k.name.clone());
            // Settings that can't be animated are part of what the plug-in remembers.
            news = name.map(|name| Event::Edit { key: self.key.clone(), id, v, name });
        }
        if let Some(t) = j["state"].as_str() {
            s.known = t.into();
            (s.sent, news) =
                (s.values.clone(), Some(Event::State { key: self.key.clone(), state: s.known.clone(), values: s.values.clone() }));
        }
        drop(s);
        if let Some(n) = news {
            lock(&EVENTS).push(n);
        }
        wake();
    }
    fn fail(&self, e: &str) {
        let was = std::mem::replace(&mut lock(&self.s).stage, Stage::Failed(e.into()));
        if matches!(was, Stage::Failed(_)) {
            return;
        }
        lock(&self.s).open = false;
        // Whoever waits for an answer gets none.
        lock(&self.calls).clear();
        _ = self.sound.0.send(vec![]);
        if self.offline {
            *lock(&LOST) = Some(format!("The plug-in {} can't be used. {e}. Turn it off, or try again.", self.name));
        }
        let mut p = lock(&POOL);
        if p.failed.insert(self.uid.clone(), e.into()).is_none() {
            lock(&EVENTS).push(Event::Stopped { name: self.name.clone() });
        }
        drop(p);
        SEEN.fetch_add(1, Relaxed);
        wake();
    }
    fn stage(&self) -> Stage {
        lock(&self.s).stage.clone()
    }
    /// Waits until it works. Says whether it does.
    fn wait(&self, secs: u64) -> bool {
        let t = Instant::now();
        while self.stage() == Stage::Starting && t.elapsed().as_secs() < secs {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.stage() == Stage::Ready
    }
}
/// The one at work for an effect, or a new one. Only one user at a time gets it when `take` is set.
fn inst(key: &str, p: &Plug, offline: bool, take: bool) -> Option<Arc<Inst>> {
    let mut pool = lock(&POOL);
    if pool.failed.contains_key(&p.uid) {
        return None;
    }
    let fits = |i: &&Arc<Inst>| i.key == key && i.uid == p.uid && i.offline == offline && !matches!(i.stage(), Stage::Failed(_));
    let old = pool.insts.iter().filter(fits).find(|i| !take || !i.busy.load(Relaxed)).cloned();
    let i = match old {
        Some(i) => i,
        None => {
            SHELF.read().unwrap().files.values().find(|f| f.list.iter().any(|a| a.uid == p.uid))?;
            pool.insts.push(Inst::start(key, p, offline));
            pool.insts.last().unwrap().clone()
        }
    };
    if take {
        i.busy.store(true, Relaxed);
    }
    lock(&i.s).used = Instant::now();
    Some(i)
}
impl Inst {
    /// Brings the plug-in to the settings of the project, and returns the values that go to it with the next sound.
    fn catch_up(&self, fx: &AudioFx, p: &Plug, from: f64, to: f64, patient: bool) -> Vec<Point> {
        let mut s = lock(&self.s);
        if s.stage != Stage::Ready {
            return vec![];
        }
        let mut points = vec![];
        // Undo, or another program changed what the plug-in remembers.
        let state = if p.state.is_empty() { s.first.clone() } else { p.state.clone() };
        if s.known != p.state && !state.is_empty() {
            s.known = p.state.clone();
            s.sent.clear();
            drop(s);
            let r = self.call(json!({ "do": "state", "state": &*state }), if patient { 60 } else { 2 });
            s = lock(&self.s);
            if let Ok(j) = r {
                self.learn(&mut s, &j);
                s.sent = s.values.clone();
            }
        }
        for (k, v) in &fx.params {
            let Ok(id) = k.parse::<u32>() else { continue };
            let (a, b) = (v.at(from).clamp(0.0, 1.0), v.at(to).clamp(0.0, 1.0));
            if let Some((on, t, last)) = s.held.get(&id).copied() {
                // The window is ahead until the project has the same value.
                if on || t.elapsed() < Duration::from_millis(600) && (a - last).abs() > 1e-9 {
                    continue;
                }
                s.held.remove(&id);
            }
            if s.sent.get(&id).is_none_or(|q| (q - a).abs() > 1e-9) {
                points.push((id, 0, a));
            }
            if a != b {
                points.push((id, -1, b));
            }
            s.sent.insert(id, b);
            s.values.insert(id, b);
        }
        points
    }
}
/// While nothing plays, the sound doesn't take new settings to the plug-ins, but their windows should show an undo or the
/// values at the playhead. Each comes with its frame.
pub fn show<'a>(l: impl Iterator<Item = (&'a str, &'a AudioFx, f64)>) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.load(Relaxed) {
        return;
    }
    let mut todo = vec![];
    {
        let pool = lock(&POOL);
        for (key, f, t) in l {
            let (Some(p), Some(i)) = (&f.plug, pool.insts.iter().find(|i| i.key == key && !i.offline)) else { continue };
            let s = lock(&i.s);
            if s.stage != Stage::Ready {
                continue;
            }
            let other = |(k, v): (&String, &crate::model::Param)| {
                let Ok(id) = k.parse::<u32>() else { return false };
                let held = s.held.get(&id).is_some_and(|h| h.0 || h.1.elapsed() < Duration::from_millis(600));
                !held && s.sent.get(&id).is_none_or(|q| (q - v.at(t).clamp(0.0, 1.0)).abs() > 1e-9)
            };
            if s.known != p.state || f.params.iter().any(other) {
                todo.push((i.clone(), f.clone(), p.clone(), t));
            }
        }
    }
    if todo.is_empty() || BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        for (i, f, p, t) in todo {
            let l: Vec<(u32, f64)> = i.catch_up(&f, &p, t, t, false).into_iter().map(|p| (p.0, p.2)).collect();
            if !l.is_empty() {
                _ = i.call(json!({ "do": "set", "of": l }), 2);
            }
        }
        BUSY.store(false, Relaxed);
        wake();
    });
}
/// Keeps the plug-ins of a sequence ready, so that they sound from the first moment, and ends others that nobody used for a while.
pub fn want(l: &[(String, Arc<Plug>)]) {
    for (k, p) in l.iter().take(40) {
        inst(k, p, false, false);
    }
    let mut pool = lock(&POOL);
    pool.wanted = l.iter().map(|x| x.0.clone()).collect();
}
pub fn tidy() {
    let mut pool = lock(&POOL);
    let pool = &mut *pool;
    pool.insts.retain(|i| {
        let s = lock(&i.s);
        let long = Duration::from_secs(if i.offline { 5 } else { 90 });
        let keep = !matches!(s.stage, Stage::Failed(_))
            && (i.busy.load(Relaxed)
                || s.open
                || s.stage == Stage::Starting
                || !i.offline && pool.wanted.contains(&i.key)
                || s.used.elapsed() < long);
        if !keep && let Some(h) = i.host.get() {
            i.tell(&json!({ "do": "drop" }));
            lock(&h.at_work).remove(&i.id);
        }
        keep
    });
    pool.hosts.retain(|k, h| {
        !h.dead.load(Relaxed) && pool.insts.iter().any(|i| i.offline == k.1 && i.host.get().is_none_or(|q| Arc::ptr_eq(q, h)))
    });
}

// ---- for the interface ----------------------------------------------------------------------------
/// What the panel shows of one plug-in.
#[derive(Clone)]
pub struct Face {
    pub stage: Stage,
    pub knobs: Arc<Vec<Knob>>,
    pub window: bool,
    pub open: bool,
    pub values: HashMap<u32, f64>,
}
pub fn face(key: &str, p: &Plug) -> Face {
    let none = |e: &str| Face { stage: Stage::Failed(e.into()), knobs: Arc::default(), window: false, open: false, values: HashMap::new() };
    let Some(i) = inst(key, p, false, false) else {
        let e = lock(&POOL).failed.get(&p.uid).cloned();
        return none(e.as_deref().unwrap_or("It is not installed"));
    };
    let s = lock(&i.s);
    Face { stage: s.stage.clone(), knobs: s.knobs.clone(), window: s.window, open: s.open, values: s.values.clone() }
}
/// A value in the plug-in's words. The first time it is not known yet, and the interface is woken when it is.
pub fn words(key: &str, p: &Plug, id: u32, v: f64) -> Option<String> {
    let i = inst(key, p, false, false)?;
    let mut s = lock(&i.s);
    let (now, t) = s.words.get(&id).map_or((f64::NAN, None), |w| (w.0, Some(w.1.clone())));
    if now != v && s.asked.get(&id) != Some(&v) {
        s.asked.insert(id, v);
        drop(s);
        i.tell(&json!({ "do": "words", "of": [[id, v]], "n": 0 }));
    }
    t
}
/// Reads a value that was typed, in the plug-in's own way.
pub fn number(key: &str, p: &Plug, id: u32, t: &str) -> Option<f64> {
    inst(key, p, false, false)?.call(json!({ "do": "number", "id": id, "text": t }), 1).ok()?.as_f64()
}
/// Opens the plug-in's own window. That may take a moment, so it happens in the background.
pub fn open(key: &str, p: &Arc<Plug>, title: String) {
    let (key, p) = (key.to_string(), p.clone());
    std::thread::spawn(move || {
        if let Err(e) = open_now(&key, &p, &title) {
            lock(&EVENTS).push(Event::Error(format!("The window of {} did not open. {e}.", p.name)));
        }
        wake();
    });
}
fn open_now(key: &str, p: &Plug, title: &str) -> Res<()> {
    let i = inst(key, p, false, false).ok_or("It is not installed")?;
    i.wait(60);
    #[cfg(windows)]
    if let Some(h) = i.host.get() {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(lock(&h.child).id()) };
    }
    i.call(json!({ "do": "open", "title": title }), 20)?;
    lock(&i.s).open = true;
    Ok(())
}
pub fn close(key: &str) {
    for i in lock(&POOL).insts.iter().filter(|i| i.key == key) {
        if std::mem::take(&mut lock(&i.s).open) {
            i.tell(&json!({ "do": "close" }));
        }
    }
}
/// Gives a plug-in that stopped another chance.
pub fn again(uid: &str) {
    lock(&POOL).failed.remove(uid);
    SEEN.fetch_add(1, Relaxed);
}
/// Why a plug-in does not work at the moment.
pub fn trouble(p: &Plug) -> Option<String> {
    let e = lock(&POOL).failed.get(&p.uid).cloned();
    e.or_else(|| path_of(&p.uid).is_none().then(|| "It is not installed".into()))
}
pub fn new_fx(k: &Known) -> AudioFx {
    let plug = Plug { uid: k.about.uid.clone(), name: k.about.name.clone(), vendor: k.about.vendor.clone(), ..Default::default() };
    AudioFx { id: uid(), kind: "vst3".into(), enabled: true, params: Default::default(), plug: Some(Arc::new(plug)) }
}

// ---- in a chain of effects ---------------------------------------------------------------------------
/// A plug-in as one effect of a chain. The sound stays as it is while the plug-in is not there.
pub struct Plugged {
    key: String,
    patient: bool,
    inst: Option<Arc<Inst>>,
    points: Vec<Point>,
    at: i64,
}
impl Plugged {
    pub fn new(f: &AudioFx, owner: &str, patient: bool) -> Option<Self> {
        f.plug.as_ref()?;
        let mut p = Plugged { key: key(owner, &f.id), patient, inst: None, points: vec![], at: 0 };
        p.take(f);
        Some(p)
    }
    fn take(&mut self, f: &AudioFx) {
        let Some(p) = &f.plug else { return };
        self.inst = inst(&self.key, p, self.patient, true);
        let Some(i) = &self.inst else { return };
        if self.patient && !i.wait(60) && i.stage() == Stage::Starting {
            i.fail("It did not start within a minute");
        }
        if i.stage() == Stage::Ready && std::mem::take(&mut lock(&i.s).ran) {
            _ = i.call(json!({ "do": "reset" }), 3);
        }
    }
}
impl Drop for Plugged {
    fn drop(&mut self) {
        if let Some(i) = &self.inst {
            lock(&i.s).used = Instant::now();
            i.busy.store(false, Relaxed);
        }
    }
}
impl Proc for Plugged {
    fn lat(&self) -> usize {
        self.inst.as_ref().map_or(0, |i| {
            let s = lock(&i.s);
            if s.stage == Stage::Ready { s.lat } else { 0 }
        })
    }
    fn place(&mut self, at: i64) {
        self.at = at;
    }
    fn set(&mut self, set: &Set) {
        self.points.clear();
        if self.inst.as_ref().is_none_or(|i| matches!(i.stage(), Stage::Failed(_))) {
            if let Some(i) = self.inst.take() {
                i.busy.store(false, Relaxed);
            }
            self.take(set.fx);
        }
        let (Some(i), Some(p)) = (&self.inst, &set.fx.plug) else { return };
        self.points = i.catch_up(set.fx, p, set.from, set.to, self.patient);
    }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let Some(i) = &self.inst else { return };
        {
            let mut s = lock(&i.s);
            if s.stage != Stage::Ready {
                return;
            }
            s.ran = true;
        }
        let Some(h) = i.host.get() else { return };
        let mut from = 0;
        for (l, r) in l.chunks_mut(MOST).zip(r.chunks_mut(MOST)) {
            let n = l.len();
            let points: Vec<Point> = self.points.drain(..).map(|(id, o, v)| (id, if o < 0 { n as i32 - 1 } else { o }, v)).collect();
            while i.sound.1.try_recv().is_ok() {}
            if !h.send(SOUND, i.id, &pack(self.at + from, &points, l, r)) {
                return;
            }
            from += n as i64;
            match i.sound.1.recv_timeout(Duration::from_secs(if self.patient { 60 } else { 3 })) {
                Ok(b) if b.len() == n * 8 => {
                    let (x, y) = b.split_at(n * 4);
                    let copy = |to: &mut [f32], b: &[u8]| {
                        to.iter_mut().zip(b.chunks_exact(4)).for_each(|(t, b)| *t = f32::from_le_bytes(b.try_into().unwrap()));
                    };
                    copy(l, x);
                    copy(r, y);
                }
                Ok(_) => return,
                Err(_) => {
                    i.fail("It stopped answering");
                    h.kill();
                    return;
                }
            }
        }
    }
}
