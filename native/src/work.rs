//! Work beside the window. Results come back as a function that runs with the whole app at hand.
use crate::app::App;
use crate::model::{Id, uid};
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

pub type Res<T> = Result<T, String>;
pub type Then = Box<dyn FnOnce(&mut App) + Send>;
pub const CANCELED: &str = "Canceled";

/// A task that is shown at the top of the window.
pub struct Task {
    pub id: Id,
    pub kind: &'static str,
    pub label: String,
    pub media: Option<Id>,
    progress: AtomicU32,
    pub running: AtomicBool,
    pub cancel: AtomicBool,
    child: Mutex<Option<Child>>,
}
impl Task {
    pub fn new(kind: &'static str, label: &str, media: Option<Id>) -> Arc<Self> {
        Arc::new(Task {
            id: uid(),
            kind,
            label: label.into(),
            media,
            progress: 0.into(),
            running: false.into(),
            cancel: false.into(),
            child: Mutex::new(None),
        })
    }
    pub fn set(&self, p: f64) {
        self.progress.store((p.clamp(0.0, 1.0) as f32).to_bits(), Relaxed);
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Relaxed))
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Relaxed)
    }
    /// For use with `?` in long loops.
    pub fn check(&self) -> Res<()> {
        if self.stopped() { Err(CANCELED.into()) } else { Ok(()) }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Relaxed);
        if let Some(c) = &mut *self.child.lock().unwrap() {
            _ = c.kill();
        }
    }
    /// Runs FFmpeg. `each` gets the lines it prints.
    pub fn ffmpeg(&self, args: &[&str], length: f64, span: (f64, f64), mut each: impl FnMut(&str)) -> Res<()> {
        use std::io::{BufRead, Read};
        let mut c = Command::new(ffmpeg());
        c.args(["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1"]).args(args);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        quiet(&mut c);
        let mut c = c.spawn().map_err(|e| format!("FFmpeg could not start: {e}"))?;
        let (out, mut errors) = (c.stdout.take().unwrap(), c.stderr.take().unwrap());
        *self.child.lock().unwrap() = Some(c);
        if self.stopped() {
            self.stop();
        }
        let e = std::thread::spawn(move || {
            let mut v = vec![];
            _ = errors.read_to_end(&mut v);
            String::from_utf8_lossy(&v).into_owned()
        });
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(t) = l.strip_prefix("out_time_us=")
                && let Ok(t) = t.parse::<f64>()
                && length > 0.0
            {
                self.set(span.0 + (span.1 - span.0) * (t / 1e6 / length).min(1.0));
            } else {
                each(&l);
            }
        }
        let errors = e.join().unwrap_or_default();
        let c = self.child.lock().unwrap().take();
        let ok = c.is_some_and(|mut c| c.wait().is_ok_and(|s| s.success()));
        self.check()?;
        if ok {
            return Ok(());
        }
        let l: Vec<&str> = errors.trim().lines().collect();
        Err(if l.is_empty() { "FFmpeg stopped early".into() } else { l[l.len().saturating_sub(2)..].join(" ") })
    }
}
/// FFmpeg's program lies beside the app, with the libraries that the app uses itself.
pub fn ffmpeg() -> PathBuf {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(d) = std::env::var_os("MPP_FFMPEG") {
        return PathBuf::from(d);
    }
    let here = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(name)));
    here.filter(|p| p.exists()).unwrap_or_else(|| name.into())
}
/// No black window, and playback goes first.
pub fn quiet(_c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL: u32 = 0x4000;
        _c.creation_flags(NO_WINDOW | BELOW_NORMAL);
    }
}
/// How many tasks of one kind run at the same time.
struct Gate(Mutex<usize>, Condvar, usize);
impl Gate {
    fn enter(&self) {
        let mut n = self.0.lock().unwrap();
        while *n >= self.2 {
            n = self.1.wait(n).unwrap();
        }
        *n += 1;
    }
    fn leave(&self) {
        *self.0.lock().unwrap() -= 1;
        self.1.notify_one();
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Lane {
    /// Light work: waveforms, reading files.
    Fast,
    /// One at a time: encoding and AI.
    Heavy,
}
pub struct Work {
    tx: Sender<Then>,
    pub rx: Receiver<Then>,
    pub list: Vec<Arc<Task>>,
    /// Failed ones, until they are clicked away.
    pub failed: Vec<(String, String)>,
    gates: Arc<[Gate; 2]>,
    ctx: eframe::egui::Context,
}
impl Work {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = unbounded();
        let gate = |n| Gate(Mutex::new(0), Condvar::new(), n);
        Work { tx, rx, list: vec![], failed: vec![], gates: Arc::new([gate(3), gate(1)]), ctx }
    }
    /// Something quick that is not shown, such as a file dialog.
    pub fn aside<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = f();
            _ = tx.send(Box::new(move |a: &mut App| then(a, r)));
            ctx.request_repaint();
        });
    }
    /// For work that reports back more than once.
    pub fn post(&self) -> impl Fn(Then) + Send + Clone + 'static {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        move |f| {
            _ = tx.send(f);
            ctx.request_repaint();
        }
    }
    /// A task with progress. `then` runs only if it worked.
    pub fn task<T: Send + 'static>(
        &mut self,
        t: Arc<Task>,
        lane: Lane,
        f: impl FnOnce(&Task) -> Res<T> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.task_or(t, lane, f, |a, t, r| match r {
            Ok(v) => then(a, v),
            Err(e) => a.failed(&t.label, &e),
        });
    }
    pub fn task_or<T: Send + 'static>(
        &mut self,
        t: Arc<Task>,
        lane: Lane,
        f: impl FnOnce(&Task) -> Res<T> + Send + 'static,
        then: impl FnOnce(&mut App, &Task, Res<T>) + Send + 'static,
    ) {
        self.list.push(t.clone());
        let (tx, ctx, gates) = (self.tx.clone(), self.ctx.clone(), self.gates.clone());
        std::thread::spawn(move || {
            let g = &gates[lane as usize];
            g.enter();
            t.running.store(true, Relaxed);
            low_priority();
            let r = if t.stopped() {
                Err(CANCELED.into())
            } else {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&t))).unwrap_or_else(|_| Err("A mistake in the app".into()))
            };
            g.leave();
            _ = tx.send(Box::new(move |a: &mut App| {
                a.work.list.retain(|x| x.id != t.id);
                then(a, &t, r);
            }));
            ctx.request_repaint();
        });
    }
}
/// Background work gives way to playback.
fn low_priority() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
/// File dialogs. In tests, `MPP_PICK` names a file with the paths to answer with, one line for each dialog.
pub trait Ask: Sized {
    fn ask_file(self) -> Option<PathBuf>;
    fn ask_files(self) -> Option<Vec<PathBuf>>;
    fn ask_folder(self) -> Option<PathBuf>;
    fn ask_save(self) -> Option<PathBuf>;
}
fn planned() -> Option<PathBuf> {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = std::env::var_os("MPP_PICK")?;
    let n = N.fetch_add(1, Relaxed);
    Some(std::fs::read_to_string(f).ok()?.lines().nth(n)?.into())
}
impl Ask for rfd::FileDialog {
    fn ask_file(self) -> Option<PathBuf> {
        planned().or_else(|| self.pick_file())
    }
    fn ask_files(self) -> Option<Vec<PathBuf>> {
        planned().map(|p| vec![p]).or_else(|| self.pick_files())
    }
    fn ask_folder(self) -> Option<PathBuf> {
        planned().or_else(|| self.pick_folder())
    }
    fn ask_save(self) -> Option<PathBuf> {
        planned().or_else(|| self.save_file())
    }
}
