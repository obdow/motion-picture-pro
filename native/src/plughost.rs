//! The process that runs plug-ins, one for each plug-in file. When a plug-in crashes, only this process ends.
//! Orders and answers are JSON, sound is numbers, both in packets: length, kind, number of the plug-in at work.
use crate::media::Res;
use crate::vst::{File, News, Point, Sound, Unit};
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---- packets ---------------------------------------------------------------------------
pub const TALK: u8 = b'J';
pub const SOUND: u8 = b'A';
pub fn send(w: &mut impl Write, kind: u8, who: u32, parts: &[&[u8]]) -> std::io::Result<()> {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let mut b = Vec::with_capacity(n + 9);
    b.extend((n as u32).to_le_bytes());
    b.push(kind);
    b.extend(who.to_le_bytes());
    parts.iter().for_each(|p| b.extend(*p));
    w.write_all(&b)?;
    w.flush()
}
pub fn receive(r: &mut impl Read) -> Option<(u8, u32, Vec<u8>)> {
    let mut h = [0u8; 9];
    r.read_exact(&mut h).ok()?;
    let n = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    if n > 1 << 30 {
        return None;
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b).ok()?;
    Some((h[4], u32::from_le_bytes(h[5..].try_into().unwrap()), b))
}
/// A piece of sound on its way to a plug-in, with changes of its settings.
pub struct Piece {
    pub at: i64,
    pub points: Vec<Point>,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}
pub fn pack(at: i64, points: &[Point], l: &[f32], r: &[f32]) -> Vec<u8> {
    let mut b = at.to_le_bytes().to_vec();
    b.extend((points.len() as u32).to_le_bytes());
    for (id, o, v) in points {
        b.extend(id.to_le_bytes());
        b.extend(o.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    b.extend(bytemuck::cast_slice::<f32, u8>(l));
    b.extend(bytemuck::cast_slice::<f32, u8>(r));
    b
}
fn unpack(b: &[u8]) -> Option<Piece> {
    let at = i64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    let n = u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize;
    let (p, s) = b.get(12..)?.split_at_checked(n * 16)?;
    let four = |b: &[u8]| -> [u8; 4] { b.try_into().unwrap() };
    let points = p
        .chunks_exact(16)
        .map(|c| (u32::from_le_bytes(four(&c[..4])), i32::from_le_bytes(four(&c[4..8])), f64::from_le_bytes(c[8..].try_into().unwrap())));
    let (l, r) = s.split_at(s.len() / 8 * 4);
    Some(Piece { at, points: points.collect(), l: bytemuck::pod_collect_to_vec(l), r: bytemuck::pod_collect_to_vec(&r[..l.len()]) })
}

// ---- pipes -------------------------------------------------------------------------------
/// Takes the pipes to the editor for itself, so that a plug-in that prints something doesn't get in between.
pub fn pipes() -> Res<(std::fs::File, std::fs::File)> {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::{FromRawHandle, IntoRawHandle};
        use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let me = GetCurrentProcess();
        let own = |h: HANDLE| {
            let mut to: HANDLE = std::ptr::null_mut();
            match DuplicateHandle(me, h, me, &mut to, 0, 0, DUPLICATE_SAME_ACCESS) {
                0 => Err(std::io::Error::last_os_error().to_string()),
                _ => Ok(std::fs::File::from_raw_handle(to)),
            }
        };
        let r = (own(GetStdHandle(STD_INPUT_HANDLE))?, own(GetStdHandle(STD_OUTPUT_HANDLE))?);
        // What a plug-in prints goes nowhere. Libraries of C that are loaded already have noted the old place.
        let nowhere = std::fs::OpenOptions::new().write(true).open("NUL").map_err(|e| e.to_string())?;
        SetStdHandle(STD_OUTPUT_HANDLE, nowhere.into_raw_handle());
        SetStdHandle(STD_INPUT_HANDLE, std::ptr::null_mut());
        for lib in [c"msvcrt.dll", c"ucrtbase.dll"] {
            let m = GetModuleHandleA(lib.as_ptr() as *const u8);
            if m.is_null() {
                continue;
            }
            let get = |n: &std::ffi::CStr| GetProcAddress(m, n.as_ptr() as *const u8);
            if let (Some(open), Some(dup2)) = (get(c"_open"), get(c"_dup2")) {
                let open: unsafe extern "C" fn(*const std::ffi::c_char, i32, ...) -> i32 = std::mem::transmute(open);
                let dup2: unsafe extern "C" fn(i32, i32) -> i32 = std::mem::transmute(dup2);
                let n = open(c"NUL".as_ptr(), 1);
                if n >= 0 {
                    dup2(n, 1);
                }
            }
        }
        Ok(r)
    }
    #[cfg(not(windows))]
    unsafe {
        use std::os::fd::FromRawFd;
        unsafe extern "C" {
            fn dup(a: i32) -> i32;
            fn dup2(a: i32, b: i32) -> i32;
        }
        let (i, o) = (dup(0), dup(1));
        dup2(2, 1);
        Ok((std::fs::File::from_raw_fd(i), std::fs::File::from_raw_fd(o)))
    }
}

/// Reads what a file offers and says it in one packet.
pub fn scan(file: &str) {
    let Ok((_, mut out)) = pipes() else { return };
    init();
    let path = Path::new(file);
    let video = file.to_lowercase().trim_end_matches(['/', '\\']).ends_with(".ofx.bundle");
    let j = if video {
        crate::ofx::File::open(path).map(|f| f.list()).map(|(l, bad)| json!({ "ok": [], "films": l, "bad": bad }))
    } else {
        File::open(path).map(|f| json!({ "ok": f.list() }))
    };
    let j = j.unwrap_or_else(|e| json!({ "err": e }));
    _ = send(&mut out, TALK, 0, &[j.to_string().as_bytes()]);
    // Without cleaning up: some plug-ins crash while they are unloaded.
    end();
}
pub fn end() -> ! {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
    }
    #[cfg(not(windows))]
    unsafe {
        unsafe extern "C" {
            fn _exit(c: i32) -> !;
        }
        _exit(0)
    }
    #[allow(unreachable_code)]
    std::process::exit(0)
}
pub fn init() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Ole::OleInitialize(std::ptr::null());
        use windows_sys::Win32::UI::HiDpi::*;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

// ---- the plug-ins at work -------------------------------------------------------------------
struct Here {
    unit: Unit,
    /// Changes from the plug-in's window that the sound does not know yet.
    late: Arc<Mutex<Vec<(u32, f64)>>>,
    heard: Arc<Mutex<Instant>>,
    to: Sender<Piece>,
    window: Option<win::Win>,
    /// What the plug-in remembered when it was last asked.
    last: Vec<u8>,
    ask: Option<Instant>,
}
enum Order {
    Talk(u32, Json),
    /// Values for the window: changes that came with the sound, and meters.
    Show(u32, Vec<(u32, f64)>),
}
struct Shop {
    file: Res<File>,
    orders: Receiver<Order>,
    out: Arc<Mutex<std::fs::File>>,
    sounds: Sounds,
    units: HashMap<u32, Here>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
type Sounds = Arc<Mutex<HashMap<u32, Sender<Piece>>>>;
thread_local! {
    static SHOP: RefCell<Option<Shop>> = const { RefCell::new(None) };
}
/// Does what has come in. On Windows this is called by a window message, so it also works while a plug-in shows a menu.
fn turn() -> Option<Duration> {
    SHOP.with(|s| match s.try_borrow_mut() {
        Ok(mut s) => s.as_mut().and_then(|s| s.turn()),
        Err(_) => Some(Duration::from_millis(20)),
    })
}
pub fn host(file: &str) {
    let Ok((mut inp, out)) = pipes() else { return };
    init();
    let out = Arc::new(Mutex::new(out));
    let (tx, orders) = unbounded();
    let sounds = Sounds::default();
    let wake = win::waker();
    let (tx2, sounds2, wake2) = (tx.clone(), sounds.clone(), wake.clone());
    std::thread::spawn(move || {
        while let Some((kind, who, b)) = receive(&mut inp) {
            match kind {
                SOUND => {
                    let to = sounds2.lock().unwrap().get(&who).cloned();
                    if let (Some(to), Some(p)) = (to, unpack(&b)) {
                        _ = to.send(p);
                    }
                }
                _ => {
                    if let Ok(j) = serde_json::from_slice(&b) {
                        _ = tx2.send(Order::Talk(who, j));
                        wake2();
                    }
                }
            }
        }
        // The editor has closed.
        end();
    });
    LATER.set(tx).ok();
    let file = File::open(Path::new(file));
    SHOP.set(Some(Shop { file, orders, out, sounds, units: HashMap::new(), wake }));
    win::run(turn);
}
static LATER: OnceLock<Sender<Order>> = OnceLock::new();

impl Shop {
    fn say(&self, who: u32, j: Json) {
        _ = send(&mut *self.out.lock().unwrap(), TALK, who, &[j.to_string().as_bytes()]);
    }
    /// Says when it wants to be called again.
    fn turn(&mut self) -> Option<Duration> {
        let mut shown: HashMap<(u32, u32), f64> = HashMap::new();
        while let Ok(o) = self.orders.try_recv() {
            match o {
                Order::Talk(who, j) => {
                    let r = self.order(who, &j);
                    if let Some(n) = j["n"].as_u64() {
                        self.say(who, if let Err(e) = r { json!({ "re": n, "err": e }) } else { json!({ "re": n, "ok": r.unwrap() }) });
                    }
                }
                Order::Show(who, l) => l.into_iter().for_each(|(id, v)| _ = shown.insert((who, id), v)),
            }
        }
        for ((who, id), v) in shown {
            if let Some(h) = self.units.get(&who) {
                h.unit.show(id, v);
            }
        }
        let used = win::used();
        let mut again: Option<Duration> = None;
        let ids: Vec<u32> = self.units.keys().copied().collect();
        for who in ids {
            let h = self.units.get_mut(&who).unwrap();
            let mut talk = vec![];
            for n in h.unit.news() {
                match n {
                    News::Edit(id, v) => {
                        h.late.lock().unwrap().push((id, v));
                        talk.push(json!({ "edit": [id, v] }));
                    }
                    News::Hold(id, on) => {
                        talk.push(json!({ "hold": [id, on] }));
                        if !on {
                            h.ask = Some(Instant::now());
                        }
                    }
                    News::Dirty => h.ask = Some(Instant::now()),
                    News::Restart(f) => {
                        use vst3::Steinberg::Vst::RestartFlags_::*;
                        let is = |k| f & k as i32 != 0;
                        if is(kLatencyChanged) || is(kReloadComponent) || is(kIoChanged) {
                            h.unit.reset();
                            talk.push(json!({ "lat": h.unit.latency() }));
                        }
                        if is(kReloadComponent) || is(kParamTitlesChanged) {
                            talk.push(json!({ "knobs": h.unit.knobs(), "values": values(&h.unit) }));
                        }
                        if is(kReloadComponent) || is(kParamValuesChanged) {
                            h.ask = Some(Instant::now());
                        }
                    }
                }
            }
            if let Some(w) = &h.window {
                w.above();
                if used {
                    h.ask = Some(Instant::now());
                }
            }
            let closing = h.window.as_ref().is_some_and(|w| w.closing());
            if closing {
                h.window = None;
                talk.push(json!({ "open": false }));
            }
            if let Some(t) = h.ask {
                let left = Duration::from_millis(400).saturating_sub(t.elapsed());
                if left.is_zero() || closing {
                    h.ask = None;
                    talk.extend(h.remember());
                } else {
                    again = Some(again.map_or(left, |a| a.min(left)));
                }
            } else if closing {
                talk.extend(h.remember());
            }
            if h.window.is_some() {
                let t = Duration::from_millis(250);
                again = Some(again.map_or(t, |a| a.min(t)));
            }
            talk.into_iter().for_each(|j| self.say(who, j));
        }
        again
    }
    fn order(&mut self, who: u32, j: &Json) -> Res<Json> {
        let s = |k: &str| j[k].as_str().unwrap_or_default();
        if s("do") == "new" {
            let f = self.file.as_ref().map_err(|e| e.clone())?;
            let unit = Unit::new(f, s("uid"), j["offline"] == true)?;
            let first = crate::lut::to_base64(&unit.state());
            if let Some(d) = crate::lut::from_base64(s("state")).filter(|d| !d.is_empty()) {
                unit.set_state(&d);
            }
            let (to, pieces) = unbounded();
            let (late, heard) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(Instant::now())));
            let (sound, out, wake) = (unit.sound.clone(), self.out.clone(), self.wake.clone());
            let (l2, h2) = (late.clone(), heard.clone());
            std::thread::spawn(move || work(who, &pieces, &sound, &l2, &h2, &out, &*wake));
            self.sounds.lock().unwrap().insert(who, to.clone());
            let can = win::WORKS && unit.view().is_some();
            let r = json!({ "knobs": unit.knobs(), "values": values(&unit), "lat": unit.latency(), "window": can, "first": first });
            let last = unit.state();
            self.units.insert(who, Here { unit, late, heard, to, window: None, last, ask: None });
            return Ok(r);
        }
        let h = self.units.get_mut(&who).ok_or("This plug-in is not running")?;
        Ok(match s("do") {
            "drop" => {
                self.sounds.lock().unwrap().remove(&who);
                self.units.remove(&who);
                true.into()
            }
            "reset" => {
                h.unit.reset();
                true.into()
            }
            "state" => {
                let d = crate::lut::from_base64(s("state")).ok_or("The settings can't be read")?;
                h.late.lock().unwrap().clear();
                h.unit.set_state(&d).ok_or("The settings can't be read")?;
                // Compared with what it says now, and not with what was given: some write the same settings in another way.
                (h.last, h.ask) = (h.unit.state(), None);
                json!({ "values": values(&h.unit), "lat": h.unit.latency() })
            }
            "set" => {
                let l: Vec<(u32, f64)> = serde_json::from_value(j["of"].clone()).map_err(|e| e.to_string())?;
                l.iter().for_each(|(id, v)| h.unit.show(*id, *v));
                h.late.lock().unwrap().extend(l);
                h.settle();
                // The project has these already, so they are no news.
                h.last = h.unit.state();
                true.into()
            }
            "words" => {
                let l: Vec<(u32, f64)> = serde_json::from_value(j["of"].clone()).map_err(|e| e.to_string())?;
                json!(l.into_iter().map(|(id, v)| (id, v, h.unit.words(id, v))).collect::<Vec<_>>())
            }
            "number" => json!(h.unit.number(j["id"].as_u64().unwrap_or(0) as u32, s("text"))),
            // For tests: everything it remembers, whether it has changed or not.
            "save" => crate::lut::to_base64(&h.unit.state()).into(),
            "open" => {
                match &h.window {
                    Some(w) => w.front(),
                    None => h.window = Some(win::Win::new(h.unit.view().ok_or("It has no window of its own")?, s("title"))?),
                }
                true.into()
            }
            "close" => {
                if h.window.take().is_some() {
                    let l = h.remember();
                    l.into_iter().for_each(|j| self.say(who, j));
                }
                false.into()
            }
            _ => return Err("Unknown order".into()),
        })
    }
}
fn values(u: &Unit) -> Vec<(u32, f64)> {
    u.knobs().iter().map(|k| (k.id, u.value(k.id))).collect()
}
impl Here {
    /// While nothing plays, changes have not reached the half that sounds. A moment of silence takes them there.
    fn settle(&self) {
        if !self.late.lock().unwrap().is_empty() && self.heard.lock().unwrap().elapsed() > Duration::from_millis(150) {
            let points: Vec<Point> = std::mem::take(&mut *self.late.lock().unwrap()).into_iter().map(|(id, v)| (id, 0, v)).collect();
            let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
            self.unit.sound.lock().unwrap().run(&mut l, &mut r, 0, false, &points);
        }
    }
    /// Reads everything that the plug-in remembers. Says it when it has changed.
    fn remember(&mut self) -> Option<Json> {
        self.settle();
        let s = self.unit.state();
        if s == self.last {
            return None;
        }
        self.last = s;
        Some(json!({ "state": crate::lut::to_base64(&self.last), "values": values(&self.unit) }))
    }
}
impl Drop for Here {
    fn drop(&mut self) {
        // The window goes before the plug-in.
        self.window = None;
        _ = &self.to;
    }
}
/// The thread that makes the sound of one plug-in.
fn work(
    who: u32,
    pieces: &Receiver<Piece>,
    sound: &Mutex<Sound>,
    late: &Mutex<Vec<(u32, f64)>>,
    heard: &Mutex<Instant>,
    out: &Mutex<std::fs::File>,
    wake: &dyn Fn(),
) {
    for mut p in pieces {
        *heard.lock().unwrap() = Instant::now();
        let mut show: HashMap<u32, f64> = p.points.iter().map(|p| (p.0, p.2)).collect();
        let mut points: Vec<Point> = std::mem::take(&mut *late.lock().unwrap()).into_iter().map(|(id, v)| (id, 0, v)).collect();
        points.append(&mut p.points);
        show.extend(sound.lock().unwrap().run(&mut p.l, &mut p.r, p.at, true, &points));
        let b = [bytemuck::cast_slice(&p.l), bytemuck::cast_slice(&p.r)];
        if send(&mut *out.lock().unwrap(), SOUND, who, &b).is_err() {
            return;
        }
        if !show.is_empty() && LATER.get().is_some_and(|t| t.send(Order::Show(who, show.into_iter().collect())).is_ok()) {
            wake();
        }
    }
}

// ---- windows ----------------------------------------------------------------------------------
/// The app is for Windows, so only there plug-ins show their own windows. Linux is for tests.
#[cfg(not(windows))]
pub mod win {
    use super::*;
    use vst3::{ComPtr, Steinberg::IPlugView};
    pub const WORKS: bool = false;
    pub struct Win;
    impl Win {
        pub fn new(_v: ComPtr<IPlugView>, _title: &str) -> Res<Win> {
            Err("Windows of plug-ins need Windows".into())
        }
        pub fn front(&self) {}
        pub fn above(&self) {}
        pub fn closing(&self) -> bool {
            false
        }
    }
    pub fn used() -> bool {
        false
    }
    static BELL: OnceLock<(Sender<()>, Receiver<()>)> = OnceLock::new();
    pub fn waker() -> Arc<dyn Fn() + Send + Sync> {
        let b = BELL.get_or_init(unbounded);
        Arc::new(|| _ = b.0.send(()))
    }
    pub fn run(turn: fn() -> Option<Duration>) {
        loop {
            let t = turn().unwrap_or(Duration::from_secs(5));
            _ = BELL.get().unwrap().1.recv_timeout(t);
        }
    }
}
#[cfg(windows)]
pub mod win {
    use super::*;
    use std::cell::Cell;
    use std::ptr::{null, null_mut};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
    use vst3::Steinberg::*;
    use vst3::{Class, ComPtr, ComWrapper};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::HiDpi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub const WORKS: bool = true;
    const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    static BELL: AtomicIsize = AtomicIsize::new(0);
    static RUNG: AtomicBool = AtomicBool::new(false);
    static USED: AtomicBool = AtomicBool::new(false);
    static TURN: OnceLock<fn() -> Option<Duration>> = OnceLock::new();
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn class(name: &str, f: WNDPROC) -> Vec<u16> {
        let n = wide(name);
        unsafe {
            let c = WNDCLASSW {
                lpfnWndProc: f,
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hIcon: LoadIconW(GetModuleHandleW(null()), 1 as _),
                hbrBackground: GetStockObject(BLACK_BRUSH),
                lpszClassName: n.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&c);
        }
        n
    }
    /// An invisible window takes the orders. Its messages arrive even while a plug-in shows a menu of its own.
    unsafe extern "system" fn bell(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_APP || m == WM_TIMER {
            RUNG.store(false, Relaxed);
            unsafe {
                KillTimer(h, 1);
                if let Some(t) = TURN.get().and_then(|t| t()) {
                    SetTimer(h, 1, (t.as_millis() as u32).max(10), None);
                }
            }
            return 0;
        }
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    pub fn waker() -> Arc<dyn Fn() + Send + Sync> {
        let c = class("MotionPictureProPlugins", Some(bell));
        unsafe {
            let h = CreateWindowExW(0, c.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), GetModuleHandleW(null()), null());
            BELL.store(h as isize, Relaxed);
        }
        Arc::new(|| {
            if !RUNG.swap(true, Relaxed) {
                unsafe { PostMessageW(BELL.load(Relaxed) as HWND, WM_APP, 0, 0) };
            }
        })
    }
    pub fn run(turn: fn() -> Option<Duration>) {
        TURN.set(turn).ok();
        unsafe {
            PostMessageW(BELL.load(Relaxed) as HWND, WM_APP, 0, 0);
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
                // Not everything that is changed in a window is reported, so look after every click.
                if [WM_LBUTTONUP, WM_RBUTTONUP, WM_KEYUP, WM_MOUSEWHEEL].contains(&m.message) {
                    USED.store(true, Relaxed);
                    PostMessageW(BELL.load(Relaxed) as HWND, WM_APP, 0, 0);
                }
            }
        }
    }

    struct Frame(Rc<Inner>);
    impl Class for Frame {
        type Interfaces = (IPlugFrame,);
    }
    #[allow(non_snake_case)]
    impl IPlugFrameTrait for Frame {
        unsafe fn resizeView(&self, _v: *mut IPlugView, r: *mut ViewRect) -> tresult {
            if r.is_null() || self.0.h.get().is_null() {
                return kInvalidArgument;
            }
            let (w, h) = unsafe { ((*r).right - (*r).left, (*r).bottom - (*r).top) };
            self.0.fit(w, h);
            self.0.tell();
            kResultOk
        }
    }
    struct Inner {
        h: Cell<HWND>,
        view: ComPtr<IPlugView>,
        closing: Cell<bool>,
        /// The size changes because the plug-in or this program wants it, not by the mouse.
        own: Cell<bool>,
        top: Cell<bool>,
    }
    impl Inner {
        fn style(&self) -> u32 {
            unsafe { GetWindowLongPtrW(self.h.get(), GWL_STYLE) as u32 }
        }
        fn fit(&self, w: i32, h: i32) {
            self.own.set(true);
            unsafe {
                let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
                AdjustWindowRectExForDpi(&mut r, self.style(), 0, WS_EX_TOOLWINDOW, GetDpiForWindow(self.h.get()));
                SetWindowPos(
                    self.h.get(),
                    null_mut(),
                    0,
                    0,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.own.set(false);
        }
        fn inside(&self) -> ViewRect {
            let mut r = RECT::default();
            unsafe { GetClientRect(self.h.get(), &mut r) };
            ViewRect { left: 0, top: 0, right: r.right, bottom: r.bottom }
        }
        fn tell(&self) {
            unsafe { self.view.onSize(&mut self.inside()) };
        }
        fn scale(&self) -> bool {
            let s = self.view.cast::<IPlugViewContentScaleSupport>();
            s.is_some_and(|s| unsafe { s.setContentScaleFactor(GetDpiForWindow(self.h.get()) as f32 / 96.0) } == kResultOk)
        }
    }
    unsafe extern "system" fn frame(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Inner;
            if !p.is_null() {
                // Kept while this runs: a plug-in may close its window in between.
                Rc::increment_strong_count(p);
                let i = Rc::from_raw(p);
                match m {
                    WM_CLOSE => {
                        i.closing.set(true);
                        PostMessageW(BELL.load(Relaxed) as HWND, WM_APP, 0, 0);
                        return 0;
                    }
                    WM_SIZE if !i.own.get() && w as u32 != SIZE_MINIMIZED => i.tell(),
                    WM_SIZING => {
                        let r = &mut *(l as *mut RECT);
                        let mut e = RECT::default();
                        AdjustWindowRectExForDpi(&mut e, i.style(), 0, WS_EX_TOOLWINDOW, GetDpiForWindow(h));
                        let (bw, bh) = (e.right - e.left, e.bottom - e.top);
                        let mut v = ViewRect { left: 0, top: 0, right: r.right - r.left - bw, bottom: r.bottom - r.top - bh };
                        i.view.checkSizeConstraint(&mut v);
                        let (vw, vh) = (v.right - v.left + bw, v.bottom - v.top + bh);
                        let side = w as u32;
                        if [WMSZ_LEFT, WMSZ_TOPLEFT, WMSZ_BOTTOMLEFT].contains(&side) {
                            r.left = r.right - vw
                        } else {
                            r.right = r.left + vw
                        }
                        if [WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT].contains(&side) {
                            r.top = r.bottom - vh
                        } else {
                            r.bottom = r.top + vh
                        }
                        return 1;
                    }
                    WM_DPICHANGED => {
                        let r = &*(l as *const RECT);
                        i.own.set(true);
                        SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                        i.own.set(false);
                        i.scale();
                        i.tell();
                        return 0;
                    }
                    _ => {}
                }
            }
            DefWindowProcW(h, m, w, l)
        }
    }
    /// Whether someone clicked or typed in one of the windows since the last call.
    pub fn used() -> bool {
        USED.swap(false, Relaxed)
    }
    pub struct Win {
        i: Rc<Inner>,
        _frame: ComWrapper<Frame>,
        editor: u32,
    }
    impl Win {
        pub fn new(view: ComPtr<IPlugView>, title: &str) -> Res<Win> {
            static C: OnceLock<Vec<u16>> = OnceLock::new();
            let c = C.get_or_init(|| class("MotionPictureProPlugin", Some(frame)));
            unsafe {
                // Old plug-ins know nothing of screens with a scale. Windows enlarges their picture.
                let old = view.cast::<IPlugViewContentScaleSupport>().is_none();
                let before = if old { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED) } else { null_mut() };
                let near = GetForegroundWindow();
                let mut editor = 0;
                GetWindowThreadProcessId(near, &mut editor);
                let style = STYLE | if view.canResize() == kResultOk { WS_THICKFRAME | WS_MAXIMIZEBOX } else { 0 };
                let h = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    c.as_ptr(),
                    wide(title).as_ptr(),
                    style,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    400,
                    300,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if h.is_null() {
                    return Err("Its window could not be opened".into());
                }
                let i = Rc::new(Inner { h: Cell::new(h), view, closing: Cell::new(false), own: Cell::new(false), top: Cell::new(false) });
                SetWindowLongPtrW(h, GWLP_USERDATA, Rc::as_ptr(&i) as isize);
                let f = ComWrapper::new(Frame(i.clone()));
                i.view.setFrame(f.as_com_ref::<IPlugFrame>().unwrap().as_ptr());
                i.scale();
                let mut r: ViewRect = std::mem::zeroed();
                i.view.getSize(&mut r);
                if r.right > r.left && r.bottom > r.top {
                    i.fit(r.right - r.left, r.bottom - r.top);
                }
                let w = Win { i, _frame: f, editor };
                if w.i.view.attached(h as *mut _, kPlatformTypeHWND) != kResultOk {
                    if old {
                        SetThreadDpiAwarenessContext(before);
                    }
                    return Err("Its window could not be opened".into());
                }
                // Some know their size only now.
                if w.i.view.getSize(&mut r) == kResultOk && r.right > r.left && r.bottom > r.top {
                    w.i.fit(r.right - r.left, r.bottom - r.top);
                }
                w.center(near);
                ShowWindow(h, SW_SHOW);
                w.front();
                if old {
                    SetThreadDpiAwarenessContext(before);
                }
                Ok(w)
            }
        }
        fn center(&self, near: HWND) {
            unsafe {
                let mut a = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                GetMonitorInfoW(MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST), &mut a);
                let (mut r, s) = (RECT::default(), a.rcWork);
                GetWindowRect(self.i.h.get(), &mut r);
                let x = (s.left + s.right - (r.right - r.left)) / 2;
                let y = (s.top + s.bottom - (r.bottom - r.top)) / 2;
                SetWindowPos(self.i.h.get(), null_mut(), x.max(s.left), y.max(s.top), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        pub fn front(&self) {
            unsafe {
                ShowWindow(self.i.h.get(), SW_SHOW);
                SetForegroundWindow(self.i.h.get());
            }
            self.above();
        }
        /// Stays above the editor, but not above other programs.
        pub fn above(&self) {
            unsafe {
                let mut p = 0;
                GetWindowThreadProcessId(GetForegroundWindow(), &mut p);
                let on = p == self.editor || p == GetCurrentProcessId();
                if self.i.top.replace(on) != on {
                    let z = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
                    SetWindowPos(self.i.h.get(), z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
        pub fn closing(&self) -> bool {
            self.i.closing.get()
        }
    }
    impl Drop for Win {
        fn drop(&mut self) {
            unsafe {
                self.i.view.setFrame(null_mut());
                self.i.view.removed();
                SetWindowLongPtrW(self.i.h.get(), GWLP_USERDATA, 0);
                DestroyWindow(self.i.h.get());
            }
        }
    }
}

#[test]
fn packets_arrive_whole() {
    let (l, r): (Vec<f32>, Vec<f32>) = (0..300).map(|i| (i as f32, -i as f32)).unzip();
    let points = [(7, 0, 0.25), (u32::MAX, 299, 1.0)];
    let mut b = vec![];
    send(&mut b, SOUND, 3, &[&pack(-5, &points, &l, &r)]).unwrap();
    send(&mut b, TALK, 4, &[b"{}"]).unwrap();
    let mut b = &b[..];
    let (kind, who, p) = receive(&mut b).unwrap();
    let p2 = unpack(&p).unwrap();
    assert_eq!((kind, who, p2.at, p2.l, p2.r), (SOUND, 3, -5, l, r));
    assert_eq!(p2.points, points);
    assert_eq!(receive(&mut b).unwrap(), (TALK, 4, b"{}".to_vec()));
    // Half a packet is no packet.
    assert!(receive(&mut b).is_none() && unpack(&p[..15]).is_none());
}
