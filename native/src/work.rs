//! Work beside the window. Results come back as a function that runs with the whole app at hand.
use crate::app::App;
use crate::model::{Id, uid};
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Instant;

pub type Res<T> = Result<T, String>;
pub type Then = Box<dyn FnOnce(&mut App) + Send>;
pub const CANCELED: &str = "Canceled";

/// A task that is shown at the top of the window. There it is called a job.
pub struct Task {
    pub id: Id,
    pub kind: &'static str,
    pub label: String,
    pub media: Option<Id>,
    progress: AtomicU32,
    pub running: AtomicBool,
    pub cancel: AtomicBool,
    /// It rests while something plays.
    pub held: AtomicBool,
    began: OnceLock<Instant>,
    /// How far it was in the last seconds, to tell how long it still takes.
    steps: Mutex<VecDeque<(Instant, f32)>>,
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
            held: false.into(),
            began: OnceLock::new(),
            steps: Default::default(),
            child: Mutex::new(None),
        })
    }
    pub fn set(&self, p: f64) {
        let p = p.clamp(0.0, 1.0) as f32;
        self.progress.store(p.to_bits(), Relaxed);
        self.step(Instant::now(), p);
    }
    fn step(&self, now: Instant, p: f32) {
        let mut l = self.steps.lock().unwrap();
        if l.back().is_none_or(|s| (now - s.0).as_secs_f32() >= 0.5) {
            // A new stage may begin at 0 again.
            if l.back().is_some_and(|s| s.1 > p) {
                l.clear();
            }
            l.push_back((now, p));
            if l.len() > 60 {
                l.pop_front();
            }
        }
    }
    /// Seconds since it started.
    pub fn since(&self) -> Option<f64> {
        self.began.get().map(|t| t.elapsed().as_secs_f64())
    }
    /// Seconds that it will still take, when that can be told.
    pub fn left(&self) -> Option<f64> {
        let l = self.steps.lock().unwrap();
        let (a, b) = (l.front()?, l.back()?);
        let (t, p) = ((b.0 - a.0).as_secs_f64(), (b.1 - a.1) as f64);
        (t >= 3.0 && p > 0.005).then(|| (t / p * (1.0 - b.1 as f64) - b.0.elapsed().as_secs_f64()).max(1.0))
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
        // One that still waits for its turn doesn't have to wait for it now.
        LANES.iter().for_each(Gate::wake);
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
/// Lets a few tasks of one kind run at the same time. The others wait in a line, first come, first served.
struct Gate {
    /// How many run, and who waits.
    line: Mutex<(usize, VecDeque<Id>)>,
    moved: Condvar,
    most: usize,
}
static LANES: [Gate; 2] = [Gate::new(3), Gate::new(1)];
impl Gate {
    const fn new(most: usize) -> Self {
        Gate { line: Mutex::new((0, VecDeque::new())), moved: Condvar::new(), most }
    }
    fn queue(&self, t: &Task) {
        self.line.lock().unwrap().1.push_back(t.id.clone());
    }
    /// Waits until it is the turn of this task. False when it was canceled before.
    fn enter(&self, t: &Task) -> bool {
        let mut l = self.line.lock().unwrap();
        while !t.stopped() && (l.0 >= self.most || l.1.front() != Some(&t.id)) {
            l = self.moved.wait(l).unwrap();
        }
        l.1.retain(|id| *id != t.id);
        let go = !t.stopped();
        l.0 += go as usize;
        self.moved.notify_all();
        go
    }
    fn leave(&self) {
        self.line.lock().unwrap().0 -= 1;
        self.moved.notify_all();
    }
    fn wake(&self) {
        // With the lock, so that nobody misses it between looking and waiting.
        let _l = self.line.lock().unwrap();
        self.moved.notify_all();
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
    ctx: eframe::egui::Context,
}
impl Work {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = unbounded();
        Work { tx, rx, list: vec![], failed: vec![], ctx }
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
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let g = &LANES[lane as usize];
        g.queue(&t);
        std::thread::spawn(move || {
            let r = if g.enter(&t) {
                _ = t.began.set(Instant::now());
                t.running.store(true, Relaxed);
                low_priority();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&t)));
                g.leave();
                r.unwrap_or_else(|_| Err("A mistake in the app".into()))
            } else {
                Err(CANCELED.into())
            };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn begin(g: &'static Gate, t: &Arc<Task>, order: &Arc<Mutex<Vec<String>>>) -> std::thread::JoinHandle<bool> {
        let (t, order) = (t.clone(), order.clone());
        std::thread::spawn(move || {
            let go = g.enter(&t);
            if go {
                order.lock().unwrap().push(t.label.clone());
                std::thread::sleep(Duration::from_millis(15));
                g.leave();
            }
            go
        })
    }
    #[test]
    fn jobs_wait_in_line_and_leave_when_canceled() {
        static G: Gate = Gate::new(1);
        let order = Arc::new(Mutex::new(vec![]));
        let l: Vec<_> = (0..8).map(|i| Task::new("t", &i.to_string(), None)).collect();
        let first = Task::new("t", "first", None);
        G.queue(&first);
        assert!(G.enter(&first));
        l.iter().for_each(|t| G.queue(t));
        // They come to the gate in another order than they were added.
        let mut h: Vec<_> = l.iter().rev().map(|t| Some(begin(&G, t, &order))).collect();
        // Canceled ones leave while the first still runs.
        for i in [0, 5] {
            l[i].cancel.store(true, Relaxed);
            G.wake();
            assert!(!h[7 - i].take().unwrap().join().unwrap());
        }
        assert_eq!(G.line.lock().unwrap().1.len(), 6);
        G.leave();
        assert!(h.into_iter().flatten().all(|h| h.join().unwrap()));
        assert_eq!(*order.lock().unwrap(), ["1", "2", "3", "4", "6", "7"]);
        let l = G.line.lock().unwrap();
        assert!(l.0 == 0 && l.1.is_empty());
    }
    #[test]
    fn time_left_follows_the_last_seconds() {
        let t = Task::new("t", "", None);
        let now = Instant::now() - Duration::from_secs(40);
        assert!(t.left().is_none());
        // One percent each second.
        (0..=40).for_each(|i| t.step(now + Duration::from_secs(i), i as f32 / 100.0));
        assert!((t.left().unwrap() - 60.0).abs() < 1.5, "{:?}", t.left());
        // The next stage counts from the beginning.
        t.step(Instant::now() + Duration::from_secs(1), 0.0);
        assert!(t.left().is_none());
    }
}
