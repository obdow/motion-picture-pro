//! Video plug-ins at work, seen from the editor. `filmhost.rs` is the other side.
//!
//! Every thread that draws has its own copies of the plug-ins, so the preview, an export and the panel never wait for
//! each other's settings. Exports also have processes of their own.
use crate::filmhost::Shared;
use crate::looks::{self, PLUG};
use crate::media::Res;
use crate::model::{Effect, Id, Value};
use crate::ofx::Params;
use crate::plughost::{TALK, receive, send};
use crate::plugs;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::process::{Child, ChildStdin};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- processes ------------------------------------------------------------------------------
struct Host {
    child: Child,
    to: ChildStdin,
    from: Receiver<Json>,
    n: u64,
}
impl Drop for Host {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}
/// Empty once the process has ended.
type Line = Mutex<Option<Host>>;
type Lines = HashMap<(String, bool), Weak<Line>>;
static LINES: LazyLock<Mutex<Lines>> = LazyLock::new(Default::default);
enum Stop {
    /// The plug-in is fine, but could not do this.
    Said(String),
    /// Its process has ended.
    Gone(String),
}
impl Stop {
    fn text(self) -> String {
        match self {
            Stop::Said(t) | Stop::Gone(t) => t,
        }
    }
}
fn line(path: &str, export: bool) -> Res<Arc<Line>> {
    let mut all = lock(&LINES);
    let k = (path.to_string(), export);
    if let Some(l) = all.get(&k).and_then(|l| l.upgrade()) {
        // Someone who holds it is at work with it, so it lives.
        if l.try_lock().map_or(true, |l| l.is_some()) {
            return Ok(l);
        }
    }
    let (child, to, mut out) = plugs::process("--video-plugins", path)?;
    let (tx, from) = unbounded();
    std::thread::spawn(move || {
        while let Some((_, _, b)) = receive(&mut out) {
            if serde_json::from_slice(&b).map(|j| tx.send(j)).is_err() {
                return;
            }
        }
    });
    let l = Arc::new(Mutex::new(Some(Host { child, to, from, n: 0 })));
    all.retain(|_, l| l.strong_count() > 0);
    all.insert(k, Arc::downgrade(&l));
    Ok(l)
}
fn call(l: &Line, who: u32, mut j: Json, wait: Duration) -> Result<(Json, Vec<(bool, String)>), Stop> {
    let mut g = lock(l);
    let gone = |g: &mut Option<Host>, t: &str| {
        *g = None;
        Err(Stop::Gone(t.into()))
    };
    let Some(h) = &mut *g else { return Err(Stop::Gone("It stopped working".into())) };
    h.n += 1;
    let n = h.n;
    j["n"] = n.into();
    if send(&mut h.to, TALK, who, &[j.to_string().as_bytes()]).is_err() {
        return gone(&mut g, "It crashed");
    }
    loop {
        match h.from.recv_timeout(wait) {
            // An answer that nobody waits for any more, or a sign that it is still at work.
            Ok(r) if r["n"] != n => {}
            Ok(mut r) => {
                let says: Vec<(bool, String)> = serde_json::from_value(r["says"].take()).unwrap_or_default();
                return match r["err"].as_str() {
                    Some(e) => Err(Stop::Said(e.into())),
                    None => Ok((r["ok"].take(), says)),
                };
            }
            Err(RecvTimeoutError::Disconnected) => return gone(&mut g, "It crashed"),
            Err(RecvTimeoutError::Timeout) => return gone(&mut g, "It did not answer any more"),
        }
    }
}

// ---- one effect at work -------------------------------------------------------------------------
struct Inst {
    who: u32,
    kind: String,
    line: Arc<Line>,
    sent: Params,
    size: [f64; 2],
    area: Option<Shared>,
    used: Instant,
    /// What the plug-in needed at the frame that was asked last.
    needs: Option<(f64, Vec<f64>, f64)>,
}
impl Drop for Inst {
    fn drop(&mut self) {
        // Nobody waits for the answer.
        if let Some(h) = &mut *lock(&self.line) {
            _ = send(&mut h.to, TALK, self.who, &[br#"{"do":"drop"}"#]);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Draws,
    Exports,
    /// The window itself. It must never wait for a plug-in.
    Window,
}
thread_local! {
    static ROLE: Cell<Role> = const { Cell::new(Role::Draws) };
    static MINE: RefCell<HashMap<Id, Inst>> = RefCell::default();
}
/// This thread makes something to keep: it waits longer, and a plug-in that fails is an error.
pub fn for_export() {
    ROLE.set(Role::Exports);
}
pub fn for_window() {
    ROLE.set(Role::Window);
}
/// Plug-ins that stopped by themselves. They stay off until someone wants to try again.
static FAILED: LazyLock<Mutex<HashMap<Id, String>>> = LazyLock::new(Default::default);
/// Why an effect doesn't work now, though the plug-in runs.
static TROUBLE: LazyLock<Mutex<HashMap<Id, String>>> = LazyLock::new(Default::default);

pub fn is(e: &Effect) -> bool {
    e.kind.starts_with(PLUG)
}
pub fn exporting() -> bool {
    ROLE.get() == Role::Exports
}
/// Changes when pictures with plug-ins have to be drawn again, though the project is the same.
pub static TURN: AtomicU64 = AtomicU64::new(0);
pub fn name(e: &Effect) -> String {
    match (looks::effect(&e.kind), e.params.get(looks::NAME)) {
        (Some(d), _) => d.name.clone(),
        (_, Some(Value::Text(t))) => t.clone(),
        _ => e.kind.trim_start_matches(PLUG).into(),
    }
}
/// Why it can't be used, when it can't.
pub fn failed(e: &Effect) -> Option<String> {
    lock(&FAILED).get(&e.id).cloned()
}
pub fn trouble(e: &Effect) -> Option<String> {
    lock(&TROUBLE).get(&e.id).cloned()
}
pub fn again(e: &Effect) {
    lock(&FAILED).remove(&e.id);
    lock(&TROUBLE).remove(&e.id);
    lock(&PANEL).remove(&e.id);
    TURN.fetch_add(1, Relaxed);
}
pub static PATIENCE: AtomicU64 = AtomicU64::new(30);
fn wait() -> Duration {
    // Some work for a long time before the first picture. The preview does not wait for ever.
    Duration::from_secs(if ROLE.get() == Role::Exports { 600 } else { PATIENCE.load(Relaxed) })
}
impl Inst {
    fn new(e: &Effect, l: &Params, size: [f64; 2], dur: f64, fps: f64) -> Result<Inst, Stop> {
        static WHO: AtomicU32 = AtomicU32::new(1);
        let path = plugs::film_path(&e.kind).ok_or(Stop::Said("It is not installed".into()))?;
        let export = ROLE.get() == Role::Exports;
        let line = line(&path, export).map_err(Stop::Gone)?;
        let who = WHO.fetch_add(1, Relaxed);
        let uid = e.kind.trim_start_matches(PLUG);
        let j = json!({ "do": "new", "uid": uid, "set": l, "size": size, "dur": dur, "fps": fps, "export": export });
        call(&line, who, j, wait())?;
        Ok(Inst { who, kind: e.kind.clone(), line, sent: l.clone(), size, area: None, used: Instant::now(), needs: None })
    }
    /// An order with the settings, when they have changed.
    fn order(&mut self, mut j: Json, l: &Params) -> Result<(Json, Vec<(bool, String)>), Stop> {
        if self.sent != *l {
            j["set"] = json!(l);
            self.sent = l.clone();
            self.needs = None;
        }
        call(&self.line, self.who, j, wait())
    }
}
/// Does something with the plug-in of an effect. Starts it when it isn't running.
fn with<T>(e: &Effect, start: &Params, size: Option<[f64; 2]>, dur: f64, fps: f64, f: impl FnOnce(&mut Inst) -> Result<T, Stop>) -> Res<T> {
    if let Some(t) = failed(e) {
        return Err(t);
    }
    let r = MINE.with_borrow_mut(|m| {
        // Another plug-in in the same process may have taken it down.
        m.retain(|id, i| {
            let there = *id != e.id || i.kind == e.kind && lock(&i.line).is_some();
            there && i.used.elapsed().as_secs() < 60
        });
        let i = match m.entry(e.id.clone()) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(Inst::new(e, start, size.unwrap_or([1920.0, 1080.0]), dur, fps)?),
        };
        i.used = Instant::now();
        f(i)
    });
    let export = ROLE.get() == Role::Exports;
    match r {
        Ok(v) => {
            if !export && !lock(&TROUBLE).is_empty() && lock(&TROUBLE).remove(&e.id).is_some() {
                plugs::wake();
            }
            Ok(v)
        }
        Err(s) => {
            let gone = matches!(s, Stop::Gone(_));
            let t = s.text();
            if export {
                return Err(t);
            }
            if gone {
                MINE.with_borrow_mut(|m| _ = m.remove(&e.id));
                lock(&FAILED).insert(e.id.clone(), t.clone());
                tell(Event::Stopped(name(e)));
            } else if lock(&TROUBLE).insert(e.id.clone(), t.clone()).as_ref() != Some(&t) {
                plugs::wake();
            }
            Err(t)
        }
    }
}
fn needs(e: &Effect, f: f64, fps: f64, dur: f64, size: Option<[f64; 2]>) -> (Vec<f64>, f64) {
    if ROLE.get() == Role::Window {
        return Default::default();
    }
    let r = with(e, &e.params, size, dur, fps, |i| {
        let same = size.is_none_or(|s| s == i.size);
        if let Some((t, l, far)) = &i.needs
            && *t == f
            && same
            && i.sent == e.params
        {
            return Ok((l.clone(), *far));
        }
        let (j, _) = i.order(json!({ "do": "needs", "t": f, "size": size }), &e.params)?;
        let (l, far): (Vec<f64>, f64) = serde_json::from_value(j).unwrap_or_default();
        i.size = size.unwrap_or(i.size);
        i.needs = Some((f, l.clone(), far));
        Ok((l, far))
    });
    r.unwrap_or_default()
}
/// Other moments of the clip that a frame needs.
pub fn moments(e: &Effect, f: f64, fps: f64, dur: f64) -> Vec<f64> {
    needs(e, f, fps, dur, None).0
}
/// How far its picture reaches beyond the clip, as a part of the clip's height.
pub fn reach(e: &Effect, f: f64, fps: f64, dur: f64, size: [f64; 2]) -> f64 {
    needs(e, f, fps, dur, Some(size)).1
}
/// One picture to draw.
pub struct Job<'a> {
    pub t: f64,
    pub dur: f64,
    pub fps: f64,
    /// The clip in pixels of the sequence, and how much smaller the picture is.
    pub size: [f64; 2],
    pub scale: f64,
    pub w: usize,
    pub h: usize,
    /// What lies outside of the clip on the left and at the bottom.
    pub off: [i32; 2],
    /// The moments of the pictures. The first one is this one.
    pub times: &'a [f64],
}
/// `put` writes the pictures into the memory, one after the other, as half floats. `take` finds the result behind them.
pub fn draw(e: &Effect, j: &Job, put: impl FnOnce(&Shared), take: impl FnOnce(&Shared, usize)) -> Res<()> {
    let one = j.w * j.h * 8;
    let len = one * (j.times.len() + 1);
    let says = with(e, &e.params, Some(j.size), j.dur, j.fps, |i| {
        if i.area.as_ref().is_none_or(|a| a.len < len) {
            i.area = None;
            i.area = Some(Shared::new(len).map_err(Stop::Said)?);
        }
        i.size = j.size;
        let a = i.area.as_ref().unwrap();
        put(a);
        let o = json!({
            "do": "draw", "t": j.t, "dur": j.dur, "size": j.size, "scale": j.scale, "w": j.w, "h": j.h, "off": j.off, "times": j.times,
            "area": a.name, "len": a.len, "draft": ROLE.get() != Role::Exports,
        });
        let (_, says) = i.order(o, &e.params)?;
        take(i.area.as_ref().unwrap(), one * j.times.len());
        Ok(says)
    })?;
    if ROLE.get() != Role::Exports {
        says.into_iter().for_each(|(bad, t)| tell(Event::Says(name(e), t, bad)));
    }
    Ok(())
}

// ---- the panel ---------------------------------------------------------------------------------------
/// News for the interface.
pub enum Event {
    /// The plug-in has changed settings by itself, because of the undo step with this name.
    Edits {
        id: Id,
        label: Option<String>,
        edits: Vec<(String, Value)>,
    },
    Says(String, String, bool),
    Stopped(String),
}
static EVENTS: Mutex<Vec<Event>> = Mutex::new(vec![]);
fn tell(e: Event) {
    lock(&EVENTS).push(e);
    plugs::wake();
}
pub fn events() -> Vec<Event> {
    std::mem::take(&mut lock(&EVENTS))
}
/// How the plug-in wants its settings to look now.
#[derive(Default, Debug)]
pub struct Face {
    pub hide: Vec<String>,
    pub off: Vec<String>,
    pub opts: Vec<(String, Vec<String>)>,
    pub note: Option<String>,
}
#[derive(Default)]
struct Shown {
    seen: Params,
    face: Option<Arc<Face>>,
}
static PANEL: LazyLock<Mutex<HashMap<Id, Shown>>> = LazyLock::new(Default::default);
struct Order {
    e: Effect,
    was: Params,
    t: f64,
    dur: f64,
    fps: f64,
    size: [f64; 2],
    label: Option<String>,
    press: Option<String>,
}
static ORDERS: LazyLock<Sender<Order>> = LazyLock::new(|| {
    let (tx, rx) = unbounded::<Order>();
    _ = std::thread::Builder::new().name("plug-in panel".into()).spawn(move || {
        while let Ok(mut o) = rx.recv() {
            // While a slider moves, only its latest place counts.
            let mut later = vec![];
            while o.press.is_none()
                && let Ok(n) = rx.try_recv()
            {
                if n.press.is_none() && n.e.id == o.e.id {
                    o = Order { was: o.was, ..n };
                } else {
                    later.push(n);
                    break;
                }
            }
            ask(o);
            later.into_iter().for_each(ask);
        }
    });
    tx
});
fn ask(o: Order) {
    let e = &o.e;
    let r = with(e, &o.was, Some(o.size), o.dur, o.fps, |i| {
        let mut j = json!({ "do": "edited", "t": o.t, "set": e.params });
        if let Some(k) = &o.press {
            j["do"] = "press".into();
            j["k"] = json!(k);
        }
        i.sent = e.params.clone();
        i.order(j, &e.params)
    });
    let Ok((mut j, says)) = r else { return };
    let edits: Vec<(String, Value)> = serde_json::from_value(j["edits"].take()).unwrap_or_default();
    let list = |j: &mut Json| serde_json::from_value(j.take()).unwrap_or_default();
    let face = Face {
        hide: list(&mut j["hide"]),
        off: list(&mut j["off"]),
        opts: serde_json::from_value(j["opts"].take()).unwrap_or_default(),
        note: j["note"].as_str().map(String::from),
    };
    lock(&PANEL).entry(e.id.clone()).or_default().face = Some(Arc::new(face));
    if !edits.is_empty() {
        tell(Event::Edits { id: e.id.clone(), label: o.label, edits });
    }
    says.into_iter().for_each(|(bad, t)| tell(Event::Says(name(e), t, bad)));
    plugs::wake();
}
/// Where an effect is used, for its plug-in.
#[derive(Clone, Copy)]
pub struct Site {
    pub t: f64,
    pub dur: f64,
    pub fps: f64,
    pub size: [f64; 2],
}
/// Tells the plug-in of an effect in the panel what has changed since the last time, unless it should wait. `label` is the latest undo step.
pub fn face(e: &Effect, s: Site, wait: bool, label: Option<&String>) -> Option<Arc<Face>> {
    if failed(e).is_some() || looks::effect(&e.kind).is_none() {
        return None;
    }
    let mut p = lock(&PANEL);
    let new = !p.contains_key(&e.id);
    let x = p.entry(e.id.clone()).or_default();
    if new || !wait && x.seen != e.params {
        let was = if new { e.params.clone() } else { x.seen.clone() };
        x.seen = e.params.clone();
        _ = ORDERS.send(Order { e: e.clone(), was, t: s.t, dur: s.dur, fps: s.fps, size: s.size, label: label.cloned(), press: None });
    }
    x.face.clone()
}
/// The project has taken over what the plug-in changed, so that is no news for it.
pub fn applied(id: &Id, was: &Params, now: &Params) {
    if let Some(x) = lock(&PANEL).get_mut(id).filter(|x| x.seen == *was) {
        x.seen = now.clone();
    }
}
pub fn press(e: &Effect, k: &str, s: Site) {
    let (was, press) = (e.params.clone(), Some(k.to_string()));
    _ = ORDERS.send(Order { e: e.clone(), was, t: s.t, dur: s.dur, fps: s.fps, size: s.size, label: None, press });
}
