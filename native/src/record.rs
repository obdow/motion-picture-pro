//! Records the screen, a webcam, a microphone and what the computer plays.
//!
//! FFmpeg runs beside the app for every picture source. All files begin at the same moment, `t0`: pictures repeat their
//! first frame until then, and sound begins with silence. So the files fit together without searching for the offset.
use crate::app::{App, Dialog};
use crate::model::*;
use crate::ops::Place;
use crate::work::{Res, quiet};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The choices in the dialog. They are kept for the next time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub screen: bool,
    pub sound: bool,
    pub cam: String,
    /// The name of the microphone. Empty for none, "-" for the usual one.
    pub mic: String,
    pub fps: u32,
    pub hide: bool,
    pub count: u32,
}
impl Default for Choice {
    fn default() -> Self {
        Choice { screen: true, sound: true, cam: String::new(), mic: "-".into(), fps: 60, hide: true, count: 3 }
    }
}
/// A screen or window that can be recorded.
#[derive(Clone)]
pub struct Source {
    pub name: String,
    pub window: bool,
    pub handle: isize,
    /// Left, top, width and height on the desktop.
    pub at: [i32; 4],
    /// The number that Desktop Duplication gives a screen.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub index: usize,
    pub picture: Option<egui::ColorImage>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Screen,
    Webcam,
    Microphone,
    VoiceOver,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Screen => "Screen",
            Kind::Webcam => "Webcam",
            Kind::Microphone => "Microphone",
            Kind::VoiceOver => "Voice-over",
        }
    }
}
/// A finished file. `late` is how many seconds passed until the source delivered something.
pub struct Take {
    pub kind: Kind,
    pub file: String,
    pub late: f64,
    pub fps: Option<u32>,
}

// ---- pictures ---------------------------------------------------------------------------
struct Camera {
    kind: Kind,
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    raw: PathBuf,
    out: PathBuf,
    fps: u32,
    late: f64,
    ended: Arc<AtomicBool>,
    errors: Arc<Mutex<String>>,
}
/// Where the pictures come from: the inputs and the start of the filter.
type From = (Vec<String>, String);
fn words(s: &str) -> Vec<String> {
    s.split(' ').map(|s| s.to_string()).collect()
}
/// Ways to record a screen or window, the best first. Which ones work depends on the version of Windows and the graphics driver.
#[cfg(windows)]
fn screen_ways(s: &Source, fps: u32) -> Vec<From> {
    let down = "hwdownload,format=bgra";
    let what = if s.window { format!("hwnd={}", s.handle as usize) } else { format!("hmonitor={}", s.handle as usize) };
    let mut l = vec![(vec![], format!("gfxcapture={what}:max_framerate={fps}:resize_mode=scale_aspect,{down}"))];
    if s.window {
        l.push((words(&format!("-f gdigrab -framerate {fps} -i hwnd={}", s.handle as usize)), "[0:v]null".into()));
    } else {
        let [x, y, w, h] = s.at;
        l.push((vec![], format!("ddagrab=output_idx={}:framerate={fps},{down}", s.index)));
        l.push((
            words(&format!("-f gdigrab -framerate {fps} -offset_x {x} -offset_y {y} -video_size {w}x{h} -i desktop")),
            "[0:v]null".into(),
        ));
    }
    l
}
#[cfg(not(windows))]
fn screen_ways(s: &Source, fps: u32) -> Vec<From> {
    let [x, y, w, h] = s.at;
    let d = std::env::var("DISPLAY").unwrap_or_default();
    vec![
        (vec!["-f".into(), "no such thing".into(), "-i".into(), "x".into()], "[0:v]null".into()),
        (words(&format!("-f x11grab -framerate {fps} -video_size {w}x{h} -i {d}+{x},{y}")), "[0:v]null".into()),
    ]
}
#[cfg(windows)]
fn cam_ways(id: &str) -> Vec<From> {
    let of = |o: &str| {
        let mut l = words("-f dshow -rtbufsize 256M");
        l.extend(words(o).into_iter().filter(|x| !x.is_empty()));
        l.extend(["-i".into(), format!("video={id}")]);
        (l, "[0:v]null".to_string())
    };
    // Webcams reach full resolution only with compressed pictures.
    [
        "-vcodec mjpeg -video_size 1920x1080 -framerate 30",
        "-video_size 1920x1080 -framerate 30",
        "-vcodec mjpeg -video_size 1280x720 -framerate 30",
        "-video_size 1280x720 -framerate 30",
        "",
    ]
    .map(of)
    .into()
}
#[cfg(not(windows))]
fn cam_ways(_: &str) -> Vec<From> {
    vec![(words("-re -f lavfi -i testsrc2=s=1280x720:r=30"), "[0:v]null".into())]
}
fn coder(name: &str, rate: u64) -> Vec<String> {
    let extra = match name.rsplit('_').next() {
        Some("nvenc") => "-preset p4 -rc vbr",
        Some("amf") => "-quality balanced -rc vbr_peak",
        Some("qsv") => "-preset veryfast",
        _ => return words(&format!("-c:v libx264 -preset superfast -crf 18 -maxrate {} -bufsize {}", rate * 3 / 2, rate * 2)),
    };
    words(&format!("-c:v {name} {extra} -b:v {rate} -maxrate {} -bufsize {}", rate * 3 / 2, rate * 2))
}
fn now_us() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as i64)
}
/// The common beginning of all files, on the clock on the wall and on the one that never jumps.
#[derive(Clone, Copy)]
struct Zero {
    wall: i64,
    at: Instant,
}
impl Camera {
    /// Tries one way after the other until pictures arrive.
    fn start(kind: Kind, ways: Vec<From>, fps: u32, rate: u64, base: &Path, zero: Zero, quit: &AtomicBool) -> Res<Self> {
        let works = crate::export::working_encoders();
        let mut coders: Vec<&str> = works.iter().filter(|e| e.starts_with("h264_")).map(|e| &e[..]).collect();
        coders.push("libx264");
        let mut last = String::new();
        for c in &coders {
            for w in &ways {
                if quit.load(Relaxed) {
                    return Err(crate::work::CANCELED.into());
                }
                match Self::attempt(kind, w, c, fps, rate, base, zero, quit) {
                    Ok(x) => return Ok(x),
                    Err(e) => last = e,
                }
            }
        }
        let low = last.to_lowercase();
        Err(if ["denied", "e_accessdenied", "0x80070005", "permission"].iter().any(|w| low.contains(w)) {
            "Windows is blocking access. Check Settings, Privacy and security, for Camera and Microphone.".into()
        } else if kind == Kind::Webcam {
            "The camera could not be started. It may be in use by another app.".into()
        } else {
            format!("The screen could not be recorded: {}", last.lines().last().unwrap_or("no pictures arrived"))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn attempt(kind: Kind, (input, first): &From, c: &str, fps: u32, rate: u64, base: &Path, zero: Zero, quit: &AtomicBool) -> Res<Self> {
        // The file can be read even when the PC goes off in the middle.
        let raw = with_ending(base, ".recording.nut");
        let filter = format!(
            "{first},settb=AVTB,setpts='if(eq(N,0),st(0,RTCTIME-{}-PTS)+PTS,PTS+ld(0))',fps=fps={fps}:start_time=0,scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=bilinear:out_color_matrix=bt709:out_range=tv,format=nv12[v]",
            zero.wall
        );
        let mut p = Command::new(crate::work::ffmpeg());
        p.args(["-hide_banner", "-y", "-v", "error", "-progress", "pipe:1", "-stats_period", "0.1"]).args(input);
        p.args(["-filter_complex", &filter, "-map", "[v]"]).args(coder(c, rate));
        p.args(words(&format!(
            "-bf 0 -g {} -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -flush_packets 1 -f nut",
            fps * 2
        )));
        p.arg(&raw).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        no_window(&mut p);
        let mut child = p.spawn().map_err(|e| format!("FFmpeg could not start: {e}"))?;
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (errors, ended) = (Arc::new(Mutex::new(String::new())), Arc::new(AtomicBool::new(false)));
        let e = errors.clone();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                let mut t = e.lock().unwrap();
                if t.len() < 20000 {
                    t.push_str(&l);
                    t.push('\n');
                }
            }
        });
        let (tx, rx) = crossbeam_channel::bounded(1);
        let done = ended.clone();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if l.strip_prefix("frame=").and_then(|n| n.trim().parse::<i64>().ok()).is_some_and(|n| n > 0) {
                    _ = tx.try_send(());
                }
            }
            done.store(true, Relaxed);
        });
        let since = Instant::now();
        let mut me = Camera {
            kind,
            stdin: Mutex::new(child.stdin.take()),
            child: Mutex::new(child),
            raw,
            out: with_ending(base, ".mp4"),
            fps,
            late: 0.0,
            ended,
            errors,
        };
        loop {
            if rx.recv_timeout(Duration::from_millis(50)).is_ok() {
                me.late = zero.at.elapsed().as_secs_f64();
                return Ok(me);
            }
            let slow = since.elapsed().as_secs() >= 8;
            if slow || quit.load(Relaxed) || me.ended.load(Relaxed) {
                me.kill();
                _ = std::fs::remove_file(&me.raw);
                std::thread::sleep(Duration::from_millis(30));
                let e = me.errors.lock().unwrap().trim().to_string();
                return Err(if e.is_empty() { "no pictures arrived".into() } else { e });
            }
        }
    }
    fn kill(&self) {
        let mut c = self.child.lock().unwrap();
        _ = c.kill();
        _ = c.wait();
    }
    fn stop(&self) {
        // FFmpeg ends its file properly when it reads a q.
        if let Some(mut i) = self.stdin.lock().unwrap().take() {
            _ = i.write_all(b"q");
            _ = i.flush();
        }
        let t = Instant::now();
        while t.elapsed().as_secs() < 6 {
            if self.child.lock().unwrap().try_wait().is_ok_and(|s| s.is_some()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.kill();
    }
    /// Puts pictures and sound into one file that every program reads. Nothing is encoded again but the sound.
    fn finish(&self, length: f64, sound: Option<&Path>) -> Res<()> {
        // A still screen sends no new pictures, so the last one stays until the end.
        let hold = format!("setts=duration=if(eq(NEXT_PTS\\,NOPTS)\\,max(1\\,round({length:.4}/TB)-PTS)\\,DURATION)");
        let mut p = Command::new(crate::work::ffmpeg());
        p.args(["-hide_banner", "-nostdin", "-y", "-v", "error", "-i"]).arg(&self.raw);
        if let Some(s) = sound {
            p.arg("-i").arg(s).args(["-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac", "-b:a", "256k"]);
        }
        p.args(["-c:v", "copy", "-bsf:v", &hold, "-movflags", "+faststart"]).arg(&self.out);
        quiet(&mut p);
        let o = p.output().map_err(|e| e.to_string())?;
        if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
    }
}
/// Unlike other helpers, recordings must not give way.
fn no_window(_c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const ABOVE_NORMAL: u32 = 0x8000;
        _c.creation_flags(NO_WINDOW | ABOVE_NORMAL);
    }
}
fn with_ending(base: &Path, e: &str) -> PathBuf {
    let mut s = base.as_os_str().to_owned();
    s.push(e);
    s.into()
}

// ---- sound --------------------------------------------------------------------------------
/// A sound file with 24 bits. Its header is brought up to date all the time, so that it can be read after a crash.
struct Wav {
    f: std::io::BufWriter<File>,
    ch: usize,
    rate: u32,
    frames: u64,
    told: u64,
}
impl Wav {
    fn new(path: &Path, ch: usize, rate: u32) -> Res<Self> {
        let f = File::create(path).map_err(|e| format!("The recording could not be saved: {e}"))?;
        let mut w = Wav { f: std::io::BufWriter::with_capacity(1 << 17, f), ch, rate, frames: 0, told: 0 };
        w.header().map_err(|e| e.to_string())?;
        Ok(w)
    }
    fn header(&mut self) -> std::io::Result<()> {
        let align = self.ch as u32 * 3;
        let data = self.frames.saturating_mul(align as u64).min(u32::MAX as u64 - 36) as u32;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((data + 36).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend((self.ch as u16).to_le_bytes());
        h.extend(self.rate.to_le_bytes());
        h.extend((self.rate * align).to_le_bytes());
        h.extend((align as u16).to_le_bytes());
        h.extend(24u16.to_le_bytes());
        h.extend(b"data");
        h.extend(data.to_le_bytes());
        self.f.seek(SeekFrom::Start(0))?;
        self.f.write_all(&h)?;
        self.f.seek(SeekFrom::End(0))?;
        self.told = self.frames;
        Ok(())
    }
    fn silence(&mut self, n: u64) -> std::io::Result<()> {
        self.frames += n;
        std::io::copy(&mut std::io::repeat(0).take(n * self.ch as u64 * 3), &mut self.f).map(|_| ())
    }
    /// `v` holds `from` channels. More than two are mixed down.
    fn write(&mut self, v: &[f32], from: usize) -> std::io::Result<()> {
        let mut b = Vec::with_capacity(v.len() * 3);
        for s in v.chunks_exact(from) {
            let get = |i: usize| s.get(i).copied().unwrap_or(0.0);
            // Front left and right, center, bass, and the ones at the back.
            let both = [get(0) + 0.707 * get(2) + 0.707 * get(4), get(1) + 0.707 * get(2) + 0.707 * get(5)];
            for c in 0..self.ch {
                let x = if from > 2 { both[c] } else { s[c] };
                let x = (x.clamp(-1.0, 1.0) as f64 * 8388607.0).round() as i32;
                b.extend(&x.to_le_bytes()[..3]);
            }
            self.frames += 1;
        }
        self.f.write_all(&b)?;
        if self.frames - self.told > self.rate as u64 * 2 {
            self.header()?;
        }
        Ok(())
    }
}
struct Mic {
    kind: Kind,
    quit: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    out: PathBuf,
    late: f64,
    /// The loudest sample lately, as the bits of a number.
    level: Arc<AtomicU32>,
    thread: Mutex<Option<std::thread::JoinHandle<Res<()>>>>,
}
fn input_devices() -> Vec<cpal::Device> {
    cpal::default_host().input_devices().map_or(vec![], |l| l.collect())
}
fn name_of(d: &cpal::Device) -> String {
    d.description().map_or(String::new(), |d| d.name().to_string())
}
pub fn microphones() -> Vec<String> {
    let mut l: Vec<String> = input_devices().iter().map(name_of).filter(|n| !n.is_empty()).collect();
    if let Some(d) = cpal::default_host().default_input_device().map(|d| name_of(&d)) {
        l.sort_by_key(|n| *n != d);
    }
    l.dedup();
    l
}
impl Mic {
    /// `name` is a microphone, or nothing for what the computer plays.
    fn start(kind: Kind, name: Option<&str>, out: PathBuf, zero: Zero) -> Res<Self> {
        let host = cpal::default_host();
        let blocked = "No microphone was found, or Windows is blocking access. Check Settings, Privacy, Microphone.";
        let dev = match name {
            Some("-") => host.default_input_device().ok_or(blocked)?,
            Some(n) => input_devices().into_iter().find(|d| name_of(d) == n).or_else(|| host.default_input_device()).ok_or(blocked)?,
            // Windows hands out what a loudspeaker plays when it is opened as an input.
            None if cfg!(windows) => host.default_output_device().ok_or("No sound device was found")?,
            None => host.default_input_device().ok_or("No sound device was found")?,
        };
        let conf = match name {
            None if cfg!(windows) => dev.default_output_config(),
            _ => dev.default_input_config(),
        };
        let bad = |e: String| {
            if name.is_some() {
                format!("The microphone could not be started. It may be in use by another app. ({e})")
            } else {
                format!("The PC sound could not be recorded: {e}")
            }
        };
        let conf = conf.map_err(|e| bad(e.to_string()))?;
        let (ch, rate) = (conf.channels().max(1) as usize, conf.sample_rate());
        let conf = cpal::StreamConfig { channels: ch as _, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let mut wav = Wav::new(&out, ch.min(2), rate)?;
        let (quit, ended, level) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (ready, first) = crossbeam_channel::bounded::<Res<f64>>(1);
        let (q, e2, lv) = (quit.clone(), ended.clone(), level.clone());
        let loopback = name.is_none();
        // The stream has to stay on the thread that opened it.
        let thread = std::thread::spawn(move || -> Res<()> {
            let (tx, rx) = crossbeam_channel::unbounded::<(Option<Instant>, Vec<f32>)>();
            let gone = e2.clone();
            let st = dev
                .build_input_stream(
                    conf,
                    move |v: &[f32], i: &cpal::InputCallbackInfo| {
                        // The driver knows best when the first of these samples was recorded.
                        let (t, len) = (i.timestamp(), Duration::from_secs_f64((v.len() / ch) as f64 / rate as f64));
                        let ago = t.callback.checked_duration_since(t.capture).filter(|d| *d < Duration::from_secs(3)).unwrap_or(len);
                        _ = tx.send((Instant::now().checked_sub(ago), v.to_vec()));
                    },
                    move |_| gone.store(true, Relaxed),
                    None,
                )
                .and_then(|s| s.play().map(|_| s));
            let _st = match st {
                Ok(s) => s,
                Err(e) => {
                    _ = ready.send(Err(e.to_string()));
                    return Ok(());
                }
            };
            if loopback {
                // Nothing arrives while the PC is silent.
                _ = ready.send(Ok(0.0));
            }
            let lost = |e: std::io::Error| format!("The recording could not be saved: {e}");
            let mut heard = false;
            while !q.load(Relaxed) && !e2.load(Relaxed) {
                let Ok((t, v)) = rx.recv_timeout(Duration::from_millis(100)) else { continue };
                let begin = (t.map_or(0.0, |t| t.saturating_duration_since(zero.at).as_secs_f64()) * rate as f64) as u64;
                if wav.frames > begin + rate as u64 {
                    // The device runs far too fast, so this can't be real.
                    continue;
                }
                let gap = begin.saturating_sub(wav.frames);
                if !heard || gap > rate as u64 / 5 {
                    wav.silence(gap).map_err(lost)?;
                }
                if !std::mem::replace(&mut heard, true) {
                    _ = ready.try_send(Ok(begin as f64 / rate as f64));
                }
                let top = v.iter().fold(0f32, |a, x| a.max(x.abs()));
                lv.store(top.to_bits(), Relaxed);
                if let Err(e) = wav.write(&v, ch) {
                    e2.store(true, Relaxed);
                    return Err(lost(e));
                }
            }
            // Everything ends at the same moment, too.
            let all = (zero.at.elapsed().as_secs_f64() * rate as f64) as u64;
            wav.silence(all.saturating_sub(wav.frames)).map_err(lost)?;
            wav.header().and_then(|_| wav.f.flush()).map_err(lost)
        });
        let r = first.recv_timeout(Duration::from_secs(6)).unwrap_or(Err("no sound arrived".into()));
        match r {
            Ok(late) => Ok(Mic { kind, quit, ended, out, late, level, thread: Mutex::new(Some(thread)) }),
            Err(e) => {
                quit.store(true, Relaxed);
                _ = std::fs::remove_file(&out);
                Err(bad(e))
            }
        }
    }
    fn stop(&self) -> Res<()> {
        self.quit.store(true, Relaxed);
        self.thread.lock().unwrap().take().map_or(Ok(()), |t| t.join().unwrap_or(Err("The recording stopped early".into())))
    }
}

// ---- a recording ----------------------------------------------------------------------------
pub struct Rec {
    zero: Zero,
    cams: Vec<Camera>,
    mics: Vec<Mic>,
    /// What the computer plays, which becomes part of the screen's file.
    pc: Option<Mic>,
    /// When everything was running.
    pub began: Instant,
    key: Option<system::Key>,
}
fn stamp() -> String {
    // The local time, without a library for time zones.
    let (y, mo, d, h, mi, s) = system::local_time();
    format!("{y:04}-{mo:02}-{d:02} {h:02}-{mi:02}-{s:02}")
}
impl Rec {
    /// Takes as long as the devices need to start. `quit` gives up.
    fn start(c: &Choice, screen: Option<Source>, dir: &Path, quit: &AtomicBool) -> Res<Self> {
        std::fs::create_dir_all(dir).map_err(|e| format!("The folder for recordings could not be made: {e}"))?;
        let (stamp, zero) = (stamp(), Zero { wall: now_us(), at: Instant::now() });
        let base = |k: Kind| dir.join(format!("{} {stamp}", k.name()));
        let screen = screen.filter(|_| c.screen);
        // Side by side, because a webcam alone can take two seconds.
        let (pics, sounds) = std::thread::scope(|s| {
            let mut pics = vec![];
            let mut sounds = vec![];
            if let Some(x) = &screen {
                let rate = (x.at[2] as f64 * x.at[3] as f64 * c.fps as f64 * 0.11).clamp(6e6, 60e6) as u64;
                pics.push(
                    s.spawn(move || Camera::start(Kind::Screen, screen_ways(x, c.fps), c.fps, rate, &base(Kind::Screen), zero, quit)),
                );
                if c.sound {
                    let f = with_ending(&base(Kind::Screen), ".recording.wav");
                    sounds.push((true, s.spawn(move || Mic::start(Kind::Screen, None, f, zero))));
                }
            }
            if !c.cam.is_empty() {
                pics.push(s.spawn(|| Camera::start(Kind::Webcam, cam_ways(&c.cam), 30, 7_000_000, &base(Kind::Webcam), zero, quit)));
            }
            if !c.mic.is_empty() {
                let f = with_ending(&base(Kind::Microphone), ".wav");
                sounds.push((false, s.spawn(move || Mic::start(Kind::Microphone, Some(&c.mic), f, zero))));
            }
            let lost = || "The recording could not be started".to_string();
            let pics: Vec<Res<Camera>> = pics.into_iter().map(|t| t.join().unwrap_or(Err(lost()))).collect();
            let sounds: Vec<(bool, Res<Mic>)> = sounds.into_iter().map(|(p, t)| (p, t.join().unwrap_or(Err(lost())))).collect();
            (pics, sounds)
        });
        let mut r = Rec { zero, cams: vec![], mics: vec![], pc: None, began: Instant::now(), key: None };
        let mut bad = None;
        for p in pics {
            match p {
                Ok(p) => r.cams.push(p),
                Err(e) => bad = Some(e),
            }
        }
        for (pc, m) in sounds {
            match m {
                Ok(m) if pc => r.pc = Some(m),
                Ok(m) => r.mics.push(m),
                Err(e) => bad = bad.or(Some(e)),
            }
        }
        if let Some(e) = bad.or_else(|| quit.load(Relaxed).then(|| crate::work::CANCELED.into())) {
            r.discard();
            return Err(e);
        }
        if r.cams.is_empty() && r.mics.is_empty() {
            return Err("Choose at least one thing to record".into());
        }
        r.began = Instant::now();
        Ok(r)
    }
    pub fn voice(mic: &str, dir: &Path) -> Res<Self> {
        std::fs::create_dir_all(dir).map_err(|e| format!("The folder for recordings could not be made: {e}"))?;
        let zero = Zero { wall: now_us(), at: Instant::now() };
        let m = Mic::start(Kind::VoiceOver, Some(mic), dir.join(format!("{} {}.wav", Kind::VoiceOver.name(), stamp())), zero)?;
        Ok(Rec { zero, cams: vec![], mics: vec![m], pc: None, began: Instant::now(), key: None })
    }
    fn discard(self) {
        for c in &self.cams {
            c.kill();
            _ = std::fs::remove_file(&c.raw);
        }
        for m in self.mics.iter().chain(&self.pc) {
            _ = m.stop();
            _ = std::fs::remove_file(&m.out);
        }
    }
    /// A window was closed, a device was unplugged, or the disk is full.
    fn ended(&self) -> bool {
        self.cams.iter().any(|c| c.ended.load(Relaxed)) || self.mics.iter().chain(&self.pc).any(|m| m.ended.load(Relaxed))
    }
    pub fn level(&self) -> f32 {
        self.mics.first().map_or(0.0, |m| f32::from_bits(m.level.load(Relaxed)))
    }
    /// Closes the files. Returns what was recorded and what went wrong.
    fn finish(self) -> (Vec<Take>, Vec<String>) {
        let mut bad = vec![];
        let length = self.zero.at.elapsed().as_secs_f64();
        std::thread::scope(|s| {
            self.cams.iter().for_each(|c| _ = s.spawn(|| c.stop()));
        });
        for m in self.mics.iter().chain(&self.pc) {
            bad.extend(m.stop().err());
        }
        let mut out = vec![];
        for c in &self.cams {
            let pc = self.pc.as_ref().filter(|_| c.kind == Kind::Screen);
            let mut take = Take { kind: c.kind, file: c.out.to_string_lossy().into_owned(), late: c.late, fps: Some(c.fps) };
            match c.finish(length, pc.map(|m| m.out.as_path())) {
                Ok(()) => {
                    _ = std::fs::remove_file(&c.raw);
                    pc.iter().for_each(|m| _ = std::fs::remove_file(&m.out));
                }
                Err(e) => {
                    _ = std::fs::remove_file(&c.out);
                    bad.push(format!("{} was kept as recorded: {} ({e})", c.kind.name(), c.raw.display()));
                    take.file = c.raw.to_string_lossy().into_owned();
                }
            }
            out.push(take);
        }
        out.extend(self.mics.iter().map(|m| Take { kind: m.kind, file: m.out.to_string_lossy().into_owned(), late: m.late, fps: None }));
        (out, bad)
    }
}

/// Records two seconds of the first screen in every way that Windows offers, and once as the dialog does it.
pub fn test(dir: &Path) -> Res<()> {
    let l = system::sources();
    for s in &l {
        println!("{} {:?}, thumbnail {}", if s.window { "Window" } else { "Screen" }, s.at, s.picture.is_some());
    }
    println!("{} webcams, {} microphones", webcams().len(), microphones().len());
    let screen = l.iter().find(|s| !s.window).ok_or("FAIL No screen was found")?;
    let look = |name: &str, r: Res<(Vec<Take>, Vec<String>)>| {
        let r = r.and_then(|(l, bad)| {
            let m = crate::media::probe(&l.first().ok_or("Nothing was recorded")?.file)?;
            l.iter().for_each(|t| _ = std::fs::remove_file(&t.file));
            let text =
                format!("{}x{}, {} fps, {:.2} s, late {:.2} s {}", m.width, m.height, m.fps.val(), m.duration, l[0].late, bad.join("; "));
            if m.duration > 1.0 && bad.is_empty() { Ok(text) } else { Err(text) }
        });
        println!("{} {name}: {}", if r.is_ok() { "ok  " } else { "no  " }, r.as_ref().unwrap_or_else(|e| e));
        r.is_ok()
    };
    let quit = AtomicBool::new(false);
    let run = |c: Camera, zero: Zero| {
        std::thread::sleep(Duration::from_secs(2));
        Rec { zero, cams: vec![c], mics: vec![], pc: None, began: Instant::now(), key: None }.finish()
    };
    let mut any = false;
    for (i, w) in screen_ways(screen, 30).into_iter().enumerate() {
        let name = w.1.split(['=', ',']).next().unwrap_or("").to_string() + w.0.get(1).map_or("", |s| s);
        let zero = Zero { wall: now_us(), at: Instant::now() };
        let c = Camera::start(Kind::Screen, vec![w], 30, 8_000_000, &dir.join(format!("way {i}")), zero, &quit);
        any |= look(&name, c.map(|c| run(c, zero)));
    }
    let c = Choice { sound: false, mic: String::new(), ..Default::default() };
    let r = Rec::start(&c, Some(screen.clone()), dir, &quit).map(|r| {
        std::thread::sleep(Duration::from_secs(2));
        r.finish()
    });
    if !look("As the app does it", r) || !any {
        println!("FAIL Recording does not work here");
    }
    Ok(())
}

// ---- in the app -----------------------------------------------------------------------------
#[derive(Default)]
pub enum Stage {
    #[default]
    Set,
    Count(Instant),
    Starting,
    Running(Rec),
    Saving,
}
#[derive(Default)]
pub struct Recorder {
    pub stage: Stage,
    pub sources: Vec<Source>,
    pub looking: bool,
    pub textures: Vec<Option<egui::TextureHandle>>,
    pub windows: bool,
    pub picked: Option<isize>,
    /// Webcams: what FFmpeg calls them, and their names.
    pub cams: Vec<(String, String)>,
    pub mics: Vec<String>,
    pub error: String,
    pub preview: Option<Preview>,
    quit: Arc<AtomicBool>,
    /// Set by the shortcut that works everywhere.
    stop: Arc<AtomicBool>,
    /// The voice-over begins at this frame of the timeline.
    pub voice: Option<i64>,
    volume: f32,
}
impl Recorder {
    pub fn busy(&self) -> bool {
        !matches!(self.stage, Stage::Set)
    }
}
impl App {
    pub fn open_recorder(&mut self) {
        if self.recorder.busy() {
            return;
        }
        self.pause();
        self.recorder.error.clear();
        self.ui.dialog = Some(Dialog::Record);
        self.find_sources();
        self.work.aside(
            || (webcams(), microphones()),
            |a, (cams, mics)| {
                let c = &mut a.prefs.record;
                if !cams.iter().any(|x| x.0 == c.cam) {
                    c.cam.clear();
                }
                if mics.is_empty() {
                    c.mic.clear();
                } else if !c.mic.is_empty() && !mics.contains(&c.mic) {
                    c.mic = "-".into();
                }
                (a.recorder.cams, a.recorder.mics) = (cams, mics);
            },
        );
    }
    pub fn find_sources(&mut self) {
        if std::mem::replace(&mut self.recorder.looking, true) {
            return;
        }
        self.work.aside(system::sources, |a, l| {
            let r = &mut a.recorder;
            r.textures = l.iter().map(|s| Some(a.ctx.load_texture("source", s.picture.clone()?, egui::TextureOptions::LINEAR))).collect();
            if !l.iter().any(|s| Some(s.handle) == r.picked) {
                r.picked = l.iter().find(|s| !s.window).or(l.first()).map(|s| s.handle);
            }
            (r.sources, r.looking) = (l, false);
        });
    }
    pub fn record_folder(&self) -> PathBuf {
        match &self.prefs.record_dir {
            Some(d) if !d.is_empty() => d.into(),
            _ => crate::prefs::home("Videos").join("Motion Picture Pro recordings"),
        }
    }
    pub fn count_down(&mut self) {
        let c = &self.prefs.record;
        let screen = c.screen && self.recorder.picked.is_some();
        if !screen && c.cam.is_empty() && c.mic.is_empty() {
            self.recorder.error = "Choose at least one thing to record".into();
            return;
        }
        self.prefs.save();
        (self.recorder.preview, self.recorder.error) = (None, String::new());
        self.recorder.stage = Stage::Count(Instant::now());
    }
    pub fn cancel_recording(&mut self) {
        self.recorder.quit.store(true, Relaxed);
        self.recorder.preview = None;
        if matches!(self.recorder.stage, Stage::Count(_)) {
            self.recorder.stage = Stage::Set;
        }
    }
    fn start_recording(&mut self) {
        let c = self.prefs.record.clone();
        let screen = self.recorder.sources.iter().find(|s| Some(s.handle) == self.recorder.picked).cloned();
        let (dir, quit, stop) = (self.record_folder(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        (self.recorder.stage, self.recorder.quit, self.recorder.stop) = (Stage::Starting, quit.clone(), stop.clone());
        if c.hide {
            self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(true));
        }
        let ctx = self.ctx.clone();
        self.work.aside(
            move || {
                if c.hide {
                    // Until the window is out of the picture.
                    std::thread::sleep(Duration::from_millis(350));
                }
                let mut r = Rec::start(&c, screen, &dir, &quit)?;
                r.key = system::Key::new(stop, ctx);
                Ok(r)
            },
            |a, r: Res<Rec>| match r {
                Ok(r) => {
                    if r.key.is_none() {
                        a.say("Ctrl+Shift+F9 is used by another app, so stop from this window instead");
                        system::restore(&a.ctx);
                    }
                    a.recorder.stage = Stage::Running(r);
                }
                Err(e) => {
                    system::restore(&a.ctx);
                    a.recorder.stage = Stage::Set;
                    if e != crate::work::CANCELED {
                        a.recorder.error = e;
                    }
                }
            },
        );
    }
    pub fn stop_recording(&mut self) {
        if !matches!(self.recorder.stage, Stage::Running(_)) {
            return;
        }
        let Stage::Running(r) = std::mem::replace(&mut self.recorder.stage, Stage::Saving) else { return };
        let voice = self.recorder.voice.take();
        if voice.is_some() {
            self.program.set_volume(self.recorder.volume);
            self.pause();
        }
        system::restore(&self.ctx);
        self.work.aside(
            move || r.finish(),
            move |a, (l, bad)| {
                a.recorder.stage = Stage::Set;
                if matches!(a.ui.dialog, Some(Dialog::Record | Dialog::VoiceOver)) {
                    a.ui.dialog = None;
                }
                if let Some(e) = bad.first() {
                    a.error(e.clone());
                }
                let ok = bad.is_empty();
                a.import(l.iter().map(|t| t.file.clone()).collect(), move |a, _| {
                    let of = |a: &App, t: &Take| a.doc.p.media.values().find(|m| m.path == t.file).map(|m| m.id.clone());
                    let l: Vec<(Take, Id)> = l.into_iter().filter_map(|t| of(a, &t).map(|i| (t, i))).collect();
                    for (t, id) in &l {
                        if let Some(f) = t.fps {
                            a.doc.fact(id, |m| (m.fps, m.vfr) = (Fps { num: f, den: 1 }, false));
                        }
                    }
                    a.place_recording(l, voice, ok);
                });
            },
        );
    }
    /// Puts each source on a track of its own.
    fn place_recording(&mut self, l: Vec<(Take, Id)>, voice: Option<i64>, ok: bool) {
        if l.is_empty() {
            return;
        }
        let empty = self.seq().clips().next().is_none();
        let (out, at) =
            self.doc.edit(if voice.is_some() { "Add voice-over" } else { "Add recording" }, false, |p| place(p, &l, voice, empty));
        self.set_sel(out);
        self.seek(at);
        if empty {
            self.fit();
        }
        if ok {
            self.done(if voice.is_some() { "Voice-over added" } else { "Recording added to the timeline" });
        }
    }
    pub fn start_voice_over(&mut self) {
        if self.recorder.busy() {
            return;
        }
        self.pause();
        let (at, dir) = (self.playhead(), self.record_folder());
        let mic = if self.prefs.record.mic.is_empty() { "-".into() } else { self.prefs.record.mic.clone() };
        (self.recorder.stage, self.recorder.stop) = (Stage::Starting, Arc::new(AtomicBool::new(false)));
        self.work.aside(
            move || {
                let mic = if microphones().contains(&mic) { mic } else { "-".into() };
                Rec::voice(&mic, &dir)
            },
            move |a, r| match r {
                Err(e) => {
                    a.recorder.stage = Stage::Set;
                    a.error(e);
                }
                Ok(mut r) => {
                    // The timeline starts now, and what was recorded before is cut off.
                    r.began = Instant::now();
                    r.mics[0].late = r.zero.at.elapsed().as_secs_f64();
                    (a.recorder.volume, a.recorder.voice) = (a.prefs.volume, Some(at));
                    a.program.set_volume(a.prefs.volume * 0.15);
                    a.recorder.stage = Stage::Running(r);
                    a.ui.dialog = Some(Dialog::VoiceOver);
                    a.program.play(1.0);
                }
            },
        );
    }
    /// Once per screen refresh.
    pub fn watch_recorder(&mut self) {
        if self.recorder.preview.is_some() && !(matches!(self.ui.dialog, Some(Dialog::Record)) && matches!(self.recorder.stage, Stage::Set))
        {
            self.recorder.preview = None;
        }
        match &self.recorder.stage {
            Stage::Count(t) => {
                let left = self.prefs.record.count as f32 - t.elapsed().as_secs_f32();
                if left <= 0.0 {
                    self.start_recording();
                }
                self.ctx.request_repaint_after_secs(left.clamp(0.02, 0.1));
            }
            Stage::Running(r) => {
                if r.ended() || self.recorder.stop.load(Relaxed) {
                    self.stop_recording();
                }
                self.ctx.request_repaint_after_secs(0.1);
            }
            _ => {}
        }
    }
}
fn place(p: &mut Project, l: &[(Take, Id)], voice: Option<i64>, empty: bool) -> (Vec<Id>, i64) {
    let find = |k: Kind| l.iter().find(|x| x.0.kind == k);
    let screen = find(Kind::Screen);
    if let Some(m) = screen.or_else(|| find(Kind::Webcam)).filter(|_| empty && voice.is_none()).map(|x| p.media[&x.1].clone()) {
        let s = p.seq_mut();
        (s.width, s.height) = ((m.width as u32 & !1).max(16), (m.height as u32 & !1).max(16));
        s.fps = Fps { num: if m.fps.val() > 45.0 { 60 } else { 30 }, den: 1 };
    }
    let at = voice.unwrap_or_else(|| p.seq().duration());
    // Every file begins at the same moment. What lies before the last source began is cut off.
    let late = l.iter().map(|x| x.0.late).fold(0.0, f64::max);
    let short = l.iter().map(|x| p.length(&p.media[&x.1])).fold(f64::MAX, f64::min);
    let (link, mut out, mut row) = (uid(), vec![], [0usize; 2]);
    for (t, id) in [Kind::Screen, Kind::Webcam, Kind::Microphone, Kind::VoiceOver].iter().filter_map(|k| find(*k)) {
        let m = p.media[id].clone();
        let end = p.length(&m);
        // They stop within a moment of each other, and nobody needs the ragged end.
        let end = if end - short < 1.5 { short } else { end };
        let mut c = p.clips_from(&m, at, Some((late.min(end * 0.9), end)));
        let s = p.seq_mut();
        let ids = |k| s.tracks.iter().filter(|t| t.kind == k && !t.locked).map(|t| t.id.clone()).collect::<Vec<_>>();
        let (vt, au) = (ids(TrackKind::Video), ids(TrackKind::Audio));
        if let Some(v) = &mut c.v {
            v.link_id = Some(link.clone());
            if t.kind == Kind::Webcam && screen.is_some() {
                let (w, h, q) = (s.width as f64, s.height as f64, 0.26);
                let (k, pad) = ((w / m.width).min(h / m.height), h * 0.03);
                v.tf.scale = (q * 100.0).into();
                v.tf.radius = 60.0.into();
                v.tf.x = (w / 2.0 - m.width * k * q / 2.0 - pad).round().into();
                v.tf.y = (h / 2.0 - m.height * k * q / 2.0 - pad).round().into();
            }
        }
        if let Some(a) = &mut c.a {
            a.link_id = Some(link.clone());
        }
        let (v, a) = (c.v.is_some(), c.a.is_some());
        out.extend(s.place(c, Place::Top, vt.get(row[0]).map(|x| &**x), au.get(row[1]).map(|x| &**x)));
        row[0] += v as usize;
        row[1] += a as usize;
    }
    if l.len() == 1 && out.len() == 1 {
        for t in &mut p.seq_mut().tracks {
            if t.clips.iter().any(|c| c.id == out[0]) {
                Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == out[0]).for_each(|c| Arc::make_mut(c).link_id = None);
            }
        }
    }
    (out, at)
}

// ---- webcams ------------------------------------------------------------------------------
/// FFmpeg prints `"Name" (video)` and in the next line `Alternative name "…"`, which is the same after a restart.
fn parse_webcams(t: &str) -> Vec<(String, String)> {
    let quoted = |l: &str| Some(l.split_once('"')?.1.rsplit_once('"')?.0.to_string());
    let mut out: Vec<(String, String)> = vec![];
    let mut video = false;
    for l in t.lines() {
        if l.contains("Alternative name") {
            if let Some((x, n)) = out.last_mut().filter(|_| video).zip(quoted(l)) {
                x.0 = n;
            }
        } else if let Some(n) = quoted(l) {
            video = l.trim_end().ends_with("(video)") || l.contains("(video, audio)") || l.contains("(audio, video)");
            if video {
                out.push((n.clone(), n));
            }
        }
    }
    out
}
fn webcams() -> Vec<(String, String)> {
    if !cfg!(windows) {
        return if std::env::var_os("MPP_PICK").is_some() { vec![("test".into(), "Test camera".into())] } else { vec![] };
    }
    let mut p = Command::new(crate::work::ffmpeg());
    p.args(["-hide_banner", "-nostdin", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]);
    quiet(&mut p);
    p.output().map_or(vec![], |o| parse_webcams(&String::from_utf8_lossy(&o.stderr)))
}
/// Small live pictures from a webcam while the dialog is open.
pub struct Preview {
    pub cam: String,
    child: Child,
    now: Arc<Mutex<Option<egui::ColorImage>>>,
    pub texture: Option<egui::TextureHandle>,
}
pub const SMALL: [usize; 2] = [320, 180];
impl Preview {
    pub fn new(cam: &str, ctx: &egui::Context) -> Option<Self> {
        let [w, h] = SMALL;
        // The last way takes whatever the camera offers.
        let (input, _) = cam_ways(cam).pop()?;
        let mut p = Command::new(crate::work::ffmpeg());
        p.args(["-hide_banner", "-nostdin", "-v", "error"]).args(input);
        p.args([
            "-vf",
            &format!("fps=12,scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1,format=rgba"),
            "-f",
            "rawvideo",
            "-",
        ]);
        p.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        quiet(&mut p);
        let mut child = p.spawn().ok()?;
        let mut out = child.stdout.take()?;
        let now = Arc::new(Mutex::new(None));
        let (n, ctx) = (now.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut b = vec![0; w * h * 4];
            while out.read_exact(&mut b).is_ok() {
                *n.lock().unwrap() = Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &b));
                ctx.request_repaint();
            }
        });
        Some(Preview { cam: cam.into(), child, now, texture: None })
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        let Some(i) = self.now.lock().unwrap().take() else { return };
        match &mut self.texture {
            Some(t) => t.set(i, egui::TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("webcam", i, egui::TextureOptions::LINEAR)),
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        // The camera must be free again before a recording starts.
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

// ---- Windows ------------------------------------------------------------------------------
#[cfg(windows)]
mod system {
    use super::Source;
    use eframe::egui;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Dwm::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub fn local_time() -> (u16, u16, u16, u16, u16, u16) {
        // SAFETY: fills in a plain struct.
        unsafe {
            let mut t: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut t);
            (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
        }
    }
    /// Ctrl+Shift+F9 stops the recording from everywhere, also from a game.
    pub struct Key(u32);
    impl Key {
        pub fn new(stop: Arc<AtomicBool>, ctx: egui::Context) -> Option<Self> {
            let (tx, rx) = crossbeam_channel::bounded(1);
            std::thread::spawn(move || {
                // SAFETY: the shortcut belongs to this thread, which waits for its messages and takes it back at the end.
                unsafe {
                    let ok = RegisterHotKey(std::ptr::null_mut(), 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_F9 as u32) != 0;
                    _ = tx.send(ok.then(|| GetCurrentThreadId()));
                    let mut m: MSG = std::mem::zeroed();
                    while ok && GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                        if m.message == WM_HOTKEY {
                            stop.store(true, Relaxed);
                            restore(&ctx);
                        }
                    }
                    if ok {
                        UnregisterHotKey(std::ptr::null_mut(), 1);
                    }
                }
            });
            rx.recv().ok()?.map(Key)
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: asks the thread to end. Nothing happens if it is gone.
            unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
        }
    }
    unsafe extern "system" fn bring_back(w: HWND, _: LPARAM) -> i32 {
        // SAFETY: called with the windows that exist.
        unsafe {
            let mut id = 0;
            GetWindowThreadProcessId(w, &mut id);
            if id == GetCurrentProcessId() && IsIconic(w) != 0 {
                ShowWindow(w, SW_RESTORE);
                SetForegroundWindow(w);
            }
        }
        1
    }
    /// Shows the app's window again. A minimized window does not draw, so it can't do that itself.
    pub fn restore(ctx: &egui::Context) {
        // SAFETY: the function is called for each window before this one returns.
        unsafe { EnumWindows(Some(bring_back), 0) };
        ctx.request_repaint();
    }
    const W: i32 = 320;
    const H: i32 = 180;
    /// A small picture of a screen or window.
    unsafe fn picture(draw: impl Fn(HDC) -> bool, w: i32, h: i32) -> Option<egui::ColorImage> {
        if w < 1 || h < 1 {
            return None;
        }
        // SAFETY: everything that is made here is given back here.
        unsafe {
            let desk = GetDC(std::ptr::null_mut());
            let (big, small) = (CreateCompatibleDC(desk), CreateCompatibleDC(desk));
            let k = (W as f64 / w as f64).min(H as f64 / h as f64);
            let (tw, th) = (((w as f64 * k) as i32).max(1), ((h as f64 * k) as i32).max(1));
            let (b1, b2) = (CreateCompatibleBitmap(desk, w, h), CreateCompatibleBitmap(desk, tw, th));
            let (o1, o2) = (SelectObject(big, b1), SelectObject(small, b2));
            let mut px = vec![0u8; (tw * th * 4) as usize];
            let mut ok = draw(big);
            if ok {
                SetStretchBltMode(small, HALFTONE);
                StretchBlt(small, 0, 0, tw, th, big, 0, 0, w, h, SRCCOPY);
                let mut i: BITMAPINFO = std::mem::zeroed();
                i.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                (i.bmiHeader.biWidth, i.bmiHeader.biHeight, i.bmiHeader.biPlanes, i.bmiHeader.biBitCount) = (tw, -th, 1, 32);
                SelectObject(small, o2);
                ok = GetDIBits(small, b2, 0, th as u32, px.as_mut_ptr().cast(), &mut i, DIB_RGB_COLORS) != 0;
            }
            SelectObject(big, o1);
            SelectObject(small, o2);
            DeleteObject(b1);
            DeleteObject(b2);
            DeleteDC(big);
            DeleteDC(small);
            ReleaseDC(std::ptr::null_mut(), desk);
            ok.then(|| {
                for p in px.chunks_exact_mut(4) {
                    p.swap(0, 2);
                    p[3] = 255;
                }
                egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &px)
            })
        }
    }
    unsafe extern "system" fn screen(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 {
        // SAFETY: `l` is the list that `sources` waits for.
        unsafe {
            let l = &mut *(l as *mut Vec<Source>);
            let mut i: MONITORINFOEXW = std::mem::zeroed();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, (&raw mut i).cast()) == 0 {
                return 1;
            }
            let r = i.monitorInfo.rcMonitor;
            let main = i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
            l.push(Source {
                name: String::new(),
                window: false,
                handle: m as isize,
                at: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                index: if main { 0 } else { l.len().max(1) },
                picture: None,
            });
        }
        1
    }
    unsafe extern "system" fn window(w: HWND, l: LPARAM) -> i32 {
        // SAFETY: `l` is the list that `sources` waits for, and the structs say how big they are.
        unsafe {
            let l = &mut *(l as *mut Vec<Source>);
            let (mut id, mut cloaked) = (0u32, 0u32);
            GetWindowThreadProcessId(w, &mut id);
            DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            let style = GetWindowLongW(w, GWL_EXSTYLE) as u32;
            if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || cloaked != 0 || style & WS_EX_TOOLWINDOW != 0 || id == GetCurrentProcessId() {
                return 1;
            }
            let mut b = [0u16; 256];
            let n = GetWindowTextW(w, b.as_mut_ptr(), 256);
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(w, &mut r);
            let name = String::from_utf16_lossy(&b[..n.max(0) as usize]);
            if !name.is_empty() && name != "Program Manager" && r.right - r.left > 60 && r.bottom - r.top > 60 {
                l.push(Source {
                    name,
                    window: true,
                    handle: w as isize,
                    at: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                    index: 0,
                    picture: None,
                });
            }
        }
        1
    }
    pub fn sources() -> Vec<Source> {
        // SAFETY: both lists outlive the calls that fill them.
        unsafe {
            let (mut l, mut w): (Vec<Source>, Vec<Source>) = (vec![], vec![]);
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(screen), (&raw mut l) as LPARAM);
            l.sort_by_key(|s| s.index);
            for (i, s) in l.iter_mut().enumerate() {
                s.name = format!("Screen {}, {} × {}", i + 1, s.at[2], s.at[3]);
                let [x, y, w, h] = s.at;
                s.picture = picture(
                    |dc| {
                        let desk = GetDC(std::ptr::null_mut());
                        let ok = BitBlt(dc, 0, 0, w, h, desk, x, y, SRCCOPY) != 0;
                        ReleaseDC(std::ptr::null_mut(), desk);
                        ok
                    },
                    w,
                    h,
                );
            }
            EnumWindows(Some(window), (&raw mut w) as LPARAM);
            w.truncate(40);
            // The last number also asks for what the graphics chip drew.
            w.iter_mut().for_each(|s| s.picture = picture(|dc| PrintWindow(s.handle as HWND, dc, 2) != 0, s.at[2], s.at[3]));
            l.extend(w);
            l
        }
    }
}
/// For development. The app itself is for Windows.
#[cfg(not(windows))]
mod system {
    use super::Source;
    use eframe::egui;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    pub fn local_time() -> (u16, u16, u16, u16, u16, u16) {
        let o = std::process::Command::new("date")
            .arg("+%Y %m %d %H %M %S")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let v: Vec<u16> = o.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let g = |i: usize| v.get(i).copied().unwrap_or(0);
        (g(0), g(1), g(2), g(3), g(4), g(5))
    }
    pub struct Key;
    impl Key {
        pub fn new(_: Arc<AtomicBool>, _: egui::Context) -> Option<Self> {
            Some(Key)
        }
    }
    pub fn restore(ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
        ctx.request_repaint();
    }
    pub fn sources() -> Vec<Source> {
        let s = |i: usize, w: i32, window| Source {
            name: if window { "A window".into() } else { format!("Screen {}, {w} × 720", i + 1) },
            window,
            handle: i as isize + 1,
            at: [0, 0, w, 720],
            index: i,
            picture: Some(egui::ColorImage::filled([320, 180], egui::Color32::from_rgb(40, 60 + 50 * i as u8, 90))),
        };
        vec![s(0, 1280, false), s(1, 1000, false), s(2, 640, true)]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webcams_from_ffmpeg() {
        let t = "[dshow @ 0001] \"HD \"Pro\" Webcam C920\" (video)\n[dshow @ 0001]   Alternative name \"@device_pnp_\\\\?\\usb#vid_046d#{65e8}\\global\"\n[dshow @ 0001] \"Microphone (HD)\" (audio)\n[dshow @ 0001]   Alternative name \"@device_cm_{33D9}\\wave\"\n[dshow @ 0001] \"OBS Virtual Camera\" (none)\n";
        assert_eq!(
            parse_webcams(t),
            [("@device_pnp_\\\\?\\usb#vid_046d#{65e8}\\global".to_string(), "HD \"Pro\" Webcam C920".to_string())]
        );
    }
    #[test]
    fn sound_file_can_be_read_at_any_time() {
        let f = std::env::temp_dir().join(format!("mpp-{}.wav", uid()));
        let mut w = Wav::new(&f, 2, 1000).unwrap();
        w.silence(500).unwrap();
        w.write(&[0.5, -0.5].repeat(2500), 2).unwrap();
        w.f.flush().unwrap();
        // The program could have crashed here.
        let m = crate::media::probe(&f.to_string_lossy()).unwrap();
        assert_eq!((m.duration, m.channels), (3.0, 2.0));
        // Six channels become two.
        w.write(&[0.1, 0.2, 0.1, 0.0, 0.1, 0.0], 6).unwrap();
        drop(w);
        let b = std::fs::read(&f).unwrap();
        let at = |i: usize| i32::from_le_bytes([0, b[i], b[i + 1], b[i + 2]]) as f64 / 2147483648.0;
        assert!((at(44 + 500 * 6) - 0.5).abs() < 1e-5 && (at(44 + 500 * 6 + 3) + 0.5).abs() < 1e-5);
        assert!((at(b.len() - 6) - 0.2414).abs() < 1e-4 && (at(b.len() - 3) - 0.2707).abs() < 1e-4);
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn sources_go_on_their_own_tracks() {
        let mut p = Project::new("T");
        let m = |id: &str, w: f64, h: f64, k| {
            Arc::new(Media {
                width: w,
                height: h,
                fps: Fps { num: 60, den: 1 },
                has_audio: k != MediaKind::Video || id == "s",
                ..(*crate::ops::tests::media(id, 10.0, k)).clone()
            })
        };
        for x in [m("s", 1920.0, 1201.0, MediaKind::Video), m("c", 1280.0, 720.0, MediaKind::Video), m("m", 0.0, 0.0, MediaKind::Audio)] {
            p.media.insert(x.id.clone(), x);
        }
        let t = |kind, id: &str, late| (Take { kind, file: String::new(), late, fps: None }, Id::from(id));
        let (ids, at) = place(&mut p, &[t(Kind::Microphone, "m", 0.1), t(Kind::Webcam, "c", 2.0), t(Kind::Screen, "s", 0.5)], None, true);
        let s = p.seq();
        assert_eq!((ids.len(), at, s.width, s.height, s.fps.num), (4, 0, 1920, 1200, 60));
        assert!(s.clips().all(|c| c.src_in == 2.0 && c.dur == 480 && c.start == 0));
        let on: Vec<_> =
            s.tracks.iter().filter(|t| !t.clips.is_empty()).map(|t| (&t.name[..], &**t.clips[0].media_id.as_ref().unwrap())).collect();
        assert_eq!(on, [("V1", "s"), ("V2", "c"), ("A1", "s"), ("A2", "m")]);
        let links: std::collections::HashSet<_> = s.clips().map(|c| c.link_id.clone()).collect();
        assert_eq!(links.len(), 1);
    }
}
