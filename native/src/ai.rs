//! The models run in a process of their own. A graphics driver that fails, or a model that needs too much
//! memory, then ends that process and not the editor. Both sides talk in lines of JSON.
use crate::media::{Color, Frame, Res, VideoReader, check, convert, cstr};
use crate::model::Fps;
use crate::work::{CANCELED, Task};
use crossbeam_channel::{Receiver, RecvTimeoutError, unbounded};
use ort::session::Session;
use ort::value::TensorRef;
use rusty_ffmpeg::ffi::*;
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---- where things are ------------------------------------------------------------------
/// Models that come with the app lie beside it. Downloaded ones are in the user's folder.
pub fn model(id: &str) -> Option<PathBuf> {
    let here = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models")));
    let own = std::env::var_os("MPP_MODELS").map(PathBuf::from);
    let l = [own, here, Some(crate::prefs::data().join("models"))];
    let has = |d: &PathBuf| std::fs::read_dir(d).is_ok_and(|l| l.flatten().any(|f| f.path().extension().is_some_and(|e| e == "onnx")));
    l.into_iter().flatten().map(|d| d.join(id)).find(has)
}
pub fn need(id: &str) -> Res<String> {
    let d = model(id).ok_or("A model file is missing from this installation. Reinstall Motion Picture Pro to restore it.")?;
    Ok(d.to_string_lossy().into_owned())
}
pub fn library(folder: &str, windows: &str, linux: &str) -> PathBuf {
    let name = if cfg!(windows) { windows } else { linux };
    if let Some(d) = std::env::var_os("MPP_AI") {
        return PathBuf::from(d).join(folder).join(name);
    }
    let here = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("ai").join(folder).join(name)));
    here.unwrap_or_else(|| name.into())
}

// ---- the side of the editor --------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Helper {
    /// Answers clicks, also while something long is running.
    Click = 0,
    Vision = 1,
    Speech = 2,
}
struct Running {
    child: Child,
    to: ChildStdin,
    from: Receiver<Json>,
    used: Instant,
}
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}
#[derive(Default)]
struct Slot {
    run: Mutex<Option<Running>>,
}
/// The helpers. They start when they are needed first, and end when they have been idle for a while.
#[derive(Default)]
pub struct Ai {
    slots: [Slot; 3],
    hold: AtomicBool,
    /// The graphics chip made a helper crash, so only the processor is used from now on.
    pub careful: AtomicBool,
}
impl Ai {
    pub fn hold(&self, on: bool) {
        self.hold.store(on, Relaxed);
    }
    /// Gives memory back that nobody needs at the moment.
    pub fn tidy(&self) {
        for s in &self.slots {
            if let Ok(mut r) = s.run.try_lock()
                && r.as_ref().is_some_and(|r| r.used.elapsed() > Duration::from_secs(180))
            {
                *r = None;
            }
        }
    }
    fn start(&self) -> Res<Running> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut c = Command::new(exe);
        c.arg("--helper").stdin(Stdio::piped()).stdout(Stdio::piped());
        c.stderr(if std::env::var_os("MPP_LOUD").is_some() { Stdio::inherit() } else { Stdio::null() });
        crate::work::quiet(&mut c);
        let mut child = c.spawn().map_err(|e| format!("The analysis could not start: {e}"))?;
        let (to, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tx, from) = unbounded();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(j) = serde_json::from_str(&l)
                    && tx.send(j).is_err()
                {
                    break;
                }
            }
        });
        Ok(Running { child, to, from, used: Instant::now() })
    }
    /// Runs one order and waits for its answer. `part` gets results that come early.
    pub fn call<T: DeserializeOwned>(&self, h: Helper, cmd: &str, mut order: Json, t: &Task, mut part: impl FnMut(&Json)) -> Res<T> {
        let mut slot = loop {
            t.check()?;
            if let Ok(s) = self.slots[h as usize].run.try_lock() {
                break s;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        order["cmd"] = cmd.into();
        for again in [false, true] {
            let careful = self.careful.load(Relaxed);
            order["cpu"] = careful.into();
            if slot.is_none() {
                *slot = Some(self.start()?);
            }
            match self.talk(slot.as_mut().unwrap(), &order, t, &mut part) {
                Ok(r) => {
                    slot.as_mut().unwrap().used = Instant::now();
                    return r.and_then(|r| serde_json::from_value(r).map_err(|e| e.to_string()));
                }
                // The process is gone. If the graphics chip was in use, the processor gets a chance.
                Err(e) => {
                    *slot = None;
                    if again || careful || e == CANCELED || h == Helper::Speech {
                        return Err(e);
                    }
                    self.careful.store(true, Relaxed);
                }
            }
        }
        unreachable!()
    }
    /// The outer error means that the helper has ended.
    fn talk(&self, r: &mut Running, order: &Json, t: &Task, part: &mut impl FnMut(&Json)) -> Result<Res<Json>, String> {
        const GONE: &str = "The analysis stopped unexpectedly. The computer may be low on memory";
        let mut say = |j: &Json| writeln!(r.to, "{j}").and_then(|_| r.to.flush()).map_err(|_| GONE.to_string());
        let mut held = false;
        say(order)?;
        loop {
            if t.stopped() {
                return Err(CANCELED.into());
            }
            let hold = self.hold.load(Relaxed);
            if hold != held {
                held = hold;
                t.held.store(hold, Relaxed);
                say(&json!({ "hold": hold }))?;
            }
            match r.from.recv_timeout(Duration::from_millis(100)) {
                Ok(j) => {
                    if let Some(p) = j["progress"].as_f64() {
                        t.set(p);
                    }
                    if let Some(e) = j["err"].as_str() {
                        if held {
                            say(&json!({ "hold": false }))?;
                        }
                        return Ok(Err(e.into()));
                    }
                    if !j["ok"].is_null() {
                        if held {
                            say(&json!({ "hold": false }))?;
                        }
                        return Ok(Ok(j["ok"].clone()));
                    }
                    part(&j);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(GONE.into()),
            }
        }
    }
}

// ---- the side of the helper ----------------------------------------------------------------
static HOLD: AtomicBool = AtomicBool::new(false);
/// Waits while the editor plays something.
pub fn hold() {
    while HOLD.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(60));
    }
}
pub fn tell(j: Json) {
    let mut o = std::io::stdout().lock();
    _ = writeln!(o, "{j}");
    _ = o.flush();
}
pub fn progress(p: f64) {
    tell(json!({ "progress": p.min(0.99) }));
}
pub fn helper() {
    crate::media::quiet();
    let (tx, rx) = unbounded::<Json>();
    std::thread::spawn(move || {
        for l in std::io::stdin().lines().map_while(Result::ok) {
            let Ok(j) = serde_json::from_str::<Json>(&l) else { continue };
            if let Some(h) = j["hold"].as_bool() {
                HOLD.store(h, Relaxed);
            } else if tx.send(j).is_err() {
                break;
            }
        }
        // The editor has closed.
        std::process::exit(0);
    });
    let mut v = crate::vision::Vision::default();
    let mut s = crate::speech::Speech::default();
    for j in rx {
        CPU.store(j["cpu"].as_bool().unwrap_or(false), Relaxed);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match j["cmd"].as_str().unwrap_or("") {
            "asr" => s.words(&j),
            "speakers" => s.speakers(&j),
            "clean" => s.clean(&j),
            "erase" => crate::erase::erase(&j),
            c => v.run(c, &j),
        }));
        match r.unwrap_or_else(|_| Err("A mistake in the app".into())) {
            Ok(r) => tell(json!({ "ok": r })),
            Err(e) => tell(json!({ "err": e })),
        }
    }
}
/// Reads the fields of an order.
pub fn field<T: DeserializeOwned>(j: &Json, k: &str) -> Res<T> {
    serde_json::from_value(j[k].clone()).map_err(|e| format!("{k}: {e}"))
}

// ---- models ---------------------------------------------------------------------------------
static CPU: AtomicBool = AtomicBool::new(false);
/// Numbers with their shape.
#[derive(Clone, Default)]
pub struct Tensor {
    pub d: Arc<Vec<f32>>,
    pub shape: Vec<i64>,
}
pub fn tensor(d: Vec<f32>, shape: &[i64]) -> Tensor {
    debug_assert_eq!(d.len() as i64, shape.iter().product::<i64>());
    Tensor { d: Arc::new(d), shape: shape.to_vec() }
}
pub type Named<'a> = [(&'a str, &'a Tensor)];
pub type Out = HashMap<String, Tensor>;
fn runtime() -> Res<&'static ort::environment::Environment> {
    static E: OnceLock<Res<ort::environment::Environment>> = OnceLock::new();
    E.get_or_init(|| {
        let l = library("", "onnxruntime.dll", "libonnxruntime.so.1");
        // It asks for DirectML by name, so the one that came with the app has to be there first.
        #[cfg(windows)]
        std::mem::forget(load(&l.with_file_name("DirectML.dll")));
        ort::init_from(&l)
            .map_err(|e| format!("The AI engine could not be loaded: {e}"))?
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| e.clone())
}
/// Loads a library together with the ones beside it.
pub fn load(p: &Path) -> Res<libloading::Library> {
    let bad = |e: libloading::Error| format!("A part of the app could not be loaded: {e}");
    #[cfg(windows)]
    unsafe {
        use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
        Library::load_with_flags(p, LOAD_WITH_ALTERED_SEARCH_PATH).map(Into::into).map_err(bad)
    }
    #[cfg(not(windows))]
    unsafe {
        libloading::Library::new(p).map_err(bad)
    }
}
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 16)
}
/// A model that has been loaded, on the graphics chip or the processor.
struct Loaded(Session);
impl Loaded {
    fn open(file: &str, gpu: bool) -> Res<Self> {
        let no = |e: String| format!("A model could not be loaded: {e}");
        let e = runtime()?;
        let mut b = Session::builder(e)
            .and_then(|b| Ok(b.with_intra_threads(threads())?))
            .and_then(|b| Ok(b.with_log_level(ort::logging::LogLevel::Error)?))
            .map_err(|e| no(e.to_string()))?;
        if gpu {
            b = b
                .with_memory_pattern(false)
                .and_then(|b| b.with_parallel_execution(false))
                .and_then(|b| b.with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()]))
                .map_err(|e| no(e.to_string()))?;
        }
        b.commit_from_file(file).map(Loaded).map_err(|e| no(e.to_string()))
    }
    fn run(&mut self, feed: &Named) -> Res<Out> {
        let bad = |e: ort::Error| format!("A model stopped: {e}");
        let mut l = vec![];
        for (n, t) in feed {
            l.push((*n, TensorRef::from_array_view((t.shape.clone(), t.d.as_slice())).map_err(bad)?));
        }
        let r = self.0.run(l).map_err(bad)?;
        let mut o = Out::new();
        for (n, v) in r.iter() {
            let (s, d) = v.try_extract_tensor::<f32>().map_err(bad)?;
            o.insert(n.to_string(), tensor(d.to_vec(), s));
        }
        Ok(o)
    }
}
#[derive(Default)]
struct Pair {
    gpu: Option<Loaded>,
    cpu: Option<Loaded>,
    /// True once the graphics chip has proved itself.
    proved: bool,
    slow: bool,
}
/// Runs a model on the graphics chip only after it has proved itself: the first time, the processor does the
/// same work and the answers must match. The faster of the two is kept.
#[derive(Default)]
pub struct Models(HashMap<String, Pair>);
impl Models {
    pub fn run(&mut self, file: &str, feed: &Named) -> Res<Out> {
        let p = self.0.entry(file.into()).or_default();
        if CPU.load(Relaxed) || !cfg!(windows) {
            p.slow = true;
        }
        if !p.slow && p.gpu.is_none() {
            p.gpu = Loaded::open(file, true).ok();
            p.slow = p.gpu.is_none();
        }
        if !p.slow && p.proved {
            match p.gpu.as_mut().unwrap().run(feed) {
                Ok(o) => return Ok(o),
                Err(_) => p.slow = true,
            }
        }
        if p.cpu.is_none() {
            p.cpu = Some(Loaded::open(file, false)?);
        }
        let t = Instant::now();
        let want = p.cpu.as_mut().unwrap().run(feed)?;
        let slow = t.elapsed();
        if !p.slow {
            let g = p.gpu.as_mut().unwrap();
            // The first run prepares the chip, so only the second one is timed.
            let r = g.run(feed).and_then(|_| {
                let t = Instant::now();
                Ok((g.run(feed)?, t.elapsed()))
            });
            p.proved = r.is_ok_and(|(got, fast)| same(&got, &want) && fast < slow.mul_f64(1.1));
            p.slow = !p.proved;
            if p.proved {
                p.cpu = None;
            } else {
                p.gpu = None;
            }
        }
        Ok(want)
    }
}
/// The same answer, allowing for rounding: the difference must be small next to the size of the numbers.
fn same(a: &Out, b: &Out) -> bool {
    b.iter().all(|(k, y)| {
        let Some(x) = a.get(k).filter(|x| x.d.len() == y.d.len()) else { return false };
        let (mut d, mut n) = (0f64, 0f64);
        for i in (0..y.d.len()).step_by((y.d.len() / 20000).max(1)) {
            let (x, y) = (x.d[i] as f64, y.d[i] as f64);
            if !x.is_finite() {
                return false;
            }
            d += (x - y).powi(2);
            n += y * y;
        }
        d.sqrt() <= 0.02 * n.sqrt() + 1e-3
    })
}

// ---- pictures in and out ---------------------------------------------------------------------
/// Red, green and blue, one byte each.
#[derive(Clone)]
pub struct Pic {
    pub d: Vec<u8>,
    pub w: usize,
    pub h: usize,
}
/// Reads the pictures of a part of a file, in one size and with a steady rhythm.
pub struct Reel {
    r: VideoReader,
    pub w: usize,
    pub h: usize,
    a: f64,
    step: f64,
    still: bool,
}
impl Reel {
    /// `a` is where picture 0 starts, in seconds.
    pub fn open(file: &str, a: f64, fps: f64, w: usize, h: usize, still: bool) -> Res<Self> {
        Ok(Reel { r: VideoReader::open(file, false)?, w, h, a, step: 1.0 / fps, still })
    }
    pub fn pic(&mut self, i: usize) -> Res<Pic> {
        self.at(i, AV_PIX_FMT_RGB24, 3)
    }
    pub fn gray(&mut self, i: usize) -> Res<Vec<u8>> {
        self.at(i, AV_PIX_FMT_GRAY8, 1).map(|p| p.d)
    }
    fn at(&mut self, i: usize, to: AVPixelFormat, n: usize) -> Res<Pic> {
        let t = if self.still { 0.0 } else { self.a + (i as f64 + 0.25) * self.step };
        let g = self.r.got(t, false)?;
        packed(&g.a, g.rotation, &g.color, self.w, self.h, to, n)
    }
}
/// A picture without gaps between its rows, turned the right way up.
fn packed(f: &Frame, rotation: u32, m: &Color, w: usize, h: usize, to: AVPixelFormat, n: usize) -> Res<Pic> {
    let (cw, ch) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    let c = convert(f, cw as u32, ch as u32, to, Some(m))?;
    let (d, step) = c.plane(0, ch as u32).ok_or("The picture is empty")?;
    let step = step as usize;
    if rotation == 0 {
        let d = (0..h).flat_map(|y| &d[y * step..y * step + w * n]).copied().collect();
        return Ok(Pic { d, w, h });
    }
    let mut o = vec![0u8; w * h * n];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = match rotation {
                90 => (y, w - 1 - x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (h - 1 - y, x),
            };
            let (p, q) = ((y * w + x) * n, v * step + u * n);
            o[p..p + n].copy_from_slice(&d[q..q + n]);
        }
    }
    Ok(Pic { d: o, w, h })
}
/// Writes a helper video that is quick to read from any position. It gets its real name when it is complete.
pub struct Film {
    c: crate::export::CodecCtx,
    f: crate::export::File,
    pkt: *mut AVPacket,
    to: String,
    w: usize,
    h: usize,
    n: i64,
    sws: *mut SwsContext,
}
impl Drop for Film {
    fn drop(&mut self) {
        unsafe {
            av_packet_free(&mut self.pkt);
            sws_freeContext(self.sws);
        }
        _ = std::fs::remove_file(format!("{}.part", self.to));
    }
}
impl Film {
    pub fn new(to: &str, w: usize, h: usize, fps: Fps, crf: u32) -> Res<Self> {
        const BAD: &str = "The result could not be saved";
        let part = format!("{to}.part");
        unsafe {
            let mut fc = null_mut();
            check(avformat_alloc_output_context2(&mut fc, null(), c"mp4".as_ptr(), cstr(&part).as_ptr()), BAD)?;
            let f = crate::export::File(fc);
            let e = avcodec_find_encoder_by_name(c"libx264".as_ptr());
            let v = crate::export::CodecCtx(avcodec_alloc_context3(e));
            let c = &mut *v.0;
            (c.width, c.height, c.pix_fmt) = (w as i32, h as i32, AV_PIX_FMT_YUV420P);
            c.framerate = AVRational { num: fps.num as i32, den: fps.den as i32 };
            c.time_base = AVRational { num: fps.den as i32, den: fps.num as i32 };
            (c.gop_size, c.max_b_frames, c.color_range) = (12, 0, AVCOL_RANGE_MPEG);
            (c.colorspace, c.color_primaries, c.color_trc) = (AVCOL_SPC_BT709, AVCOL_PRI_BT709, AVCOL_TRC_BT709);
            c.flags |= AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            let mut d = crate::export::Dict(null_mut());
            d.set("preset", "veryfast");
            d.set("crf", &crf.to_string());
            check(avcodec_open2(v.0, e, &mut d.0), BAD)?;
            let st = avformat_new_stream(f.0, null());
            check(avcodec_parameters_from_context((*st).codecpar, v.0), BAD)?;
            ((*st).time_base, (*st).avg_frame_rate) = (c.time_base, c.framerate);
            check(avio_open(&mut (*f.0).pb, cstr(&part).as_ptr(), AVIO_FLAG_WRITE as i32), BAD)?;
            let mut o = crate::export::Dict(null_mut());
            o.set("movflags", "+faststart");
            check(avformat_write_header(f.0, &mut o.0), BAD)?;
            Ok(Film { c: v, f, pkt: av_packet_alloc(), to: to.into(), w, h, n: 0, sws: null_mut() })
        }
    }
    fn blank(&mut self) -> Res<Frame> {
        let f = Frame::new();
        unsafe {
            ((*f.0).width, (*f.0).height, (*f.0).format) = (self.w as i32, self.h as i32, AV_PIX_FMT_YUV420P as i32);
            check(av_frame_get_buffer(f.0, 0), "Out of memory")?;
            (*f.0).pts = self.n;
        }
        self.n += 1;
        Ok(f)
    }
    /// A mask: one byte per pixel.
    pub fn gray(&mut self, d: &[u8]) -> Res<()> {
        let f = self.blank()?;
        let g = f.get();
        unsafe {
            for y in 0..self.h {
                let o = std::slice::from_raw_parts_mut(g.data[0].add(y * g.linesize[0] as usize), self.w);
                o.iter_mut().zip(&d[y * self.w..]).for_each(|(o, v)| *o = 16 + ((*v as u32 * 219 + 127) / 255) as u8);
            }
            for i in 1..3 {
                std::ptr::write_bytes(g.data[i], 128, g.linesize[i] as usize * self.h.div_ceil(2));
            }
        }
        self.send(f.0)
    }
    pub fn rgb(&mut self, d: &[u8]) -> Res<()> {
        let f = self.blank()?;
        let (w, h) = (self.w as i32, self.h as i32);
        unsafe {
            if self.sws.is_null() {
                let s =
                    sws_getContext(w, h, AV_PIX_FMT_RGB24, w, h, AV_PIX_FMT_YUV420P, SWS_BICUBIC as i32, null_mut(), null_mut(), null());
                let k = sws_getCoefficients(SWS_CS_ITU709 as i32);
                sws_setColorspaceDetails(s, k, 1, k, 0, 0, 1 << 16, 1 << 16);
                self.sws = s;
            }
            let (src, step) = ([d.as_ptr()], [w * 3]);
            sws_scale(self.sws, src.as_ptr(), step.as_ptr(), 0, h, f.get().data.as_ptr(), f.get().linesize.as_ptr());
        }
        self.send(f.0)
    }
    fn send(&mut self, f: *mut AVFrame) -> Res<()> {
        const BAD: &str = "The result could not be saved. The disk may be full";
        unsafe {
            check(avcodec_send_frame(self.c.0, f), BAD)?;
            while avcodec_receive_packet(self.c.0, self.pkt) >= 0 {
                let st = &**(*self.f.0).streams;
                av_packet_rescale_ts(self.pkt, (*self.c.0).time_base, st.time_base);
                if (*self.pkt).duration == 0 {
                    (*self.pkt).duration = av_rescale_q(1, (*self.c.0).time_base, st.time_base);
                }
                check(av_interleaved_write_frame(self.f.0, self.pkt), BAD)?;
            }
        }
        Ok(())
    }
    pub fn end(mut self) -> Res<()> {
        const BAD: &str = "The result could not be saved. The disk may be full";
        self.send(null_mut())?;
        unsafe {
            check(av_write_trailer(self.f.0), BAD)?;
            check(avio_closep(&mut (*self.f.0).pb), BAD)?;
        }
        std::fs::rename(format!("{}.part", self.to), &self.to).map_err(|e| format!("{BAD}: {e}"))
    }
}
