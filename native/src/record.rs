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
    /// The loudspeakers to listen to. "-" for the usual ones.
    pub speakers: String,
    /// PC sound gets a file and a track of its own.
    pub apart: bool,
    pub cam: String,
    /// The height that the webcam is asked for, or 0 for the best, and its pictures a second.
    pub cam_height: u32,
    pub cam_fps: u32,
    /// The name of the microphone. Empty for none, "-" for the usual one.
    pub mic: String,
    pub fps: u32,
    pub hide: bool,
    pub count: u32,
    /// Whether the further options are shown.
    pub more: bool,
    pub pointer: bool,
    /// Only a part of the screen: left, top, width and height, counted from its corner.
    pub part: Option<[i32; 4]>,
    /// The height of the finished video. 0 leaves it as it is on screen.
    pub height: u32,
    pub format: Format,
    pub quality: Quality,
    /// Megabits a second, for a quality of one's own.
    pub mbit: f64,
    pub processor: bool,
    /// Ends by itself after so many minutes. 0 for never.
    pub minutes: f64,
}
impl Default for Choice {
    fn default() -> Self {
        Choice {
            screen: true,
            sound: true,
            speakers: "-".into(),
            apart: false,
            cam: String::new(),
            cam_height: 0,
            cam_fps: 30,
            mic: "-".into(),
            fps: 60,
            hide: true,
            count: 3,
            more: false,
            pointer: true,
            part: None,
            height: 0,
            format: Format::H264,
            quality: Quality::Good,
            mbit: 40.0,
            processor: false,
            minutes: 0.0,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Format {
    H264,
    H265,
    Av1,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Quality {
    Small,
    Good,
    High,
    Best,
    Own,
}
/// How the pictures are written.
#[derive(Clone, Copy)]
struct Style {
    format: Format,
    quality: Quality,
    mbit: f64,
    processor: bool,
    /// The height to scale to, or 0.
    height: u32,
    part: Option<[i32; 4]>,
}
impl Style {
    fn of(c: &Choice) -> Self {
        Style { format: c.format, quality: c.quality, mbit: c.mbit, processor: c.processor, height: c.height, part: c.part }
    }
    /// The coders to try, the best first.
    fn coders(&self) -> Vec<String> {
        let (chip, soft) = match self.format {
            Format::H264 => ("h264_", "libx264"),
            Format::H265 => ("hevc_", "libx265"),
            Format::Av1 => ("av1_", "libsvtav1"),
        };
        let mut l = vec![];
        if !self.processor {
            l.extend(crate::export::working_encoders().iter().filter(|e| e.starts_with(chip)).cloned());
        }
        l.push(soft.into());
        l
    }
    /// Bits a second for a picture of this size. There is no upper limit, because a fast screen needs what it needs.
    fn rate(&self, w: f64, h: f64, fps: u32) -> u64 {
        let bits = match self.quality {
            Quality::Small => 0.055,
            Quality::Good => 0.11,
            Quality::High => 0.2,
            Quality::Best => 0.4,
            Quality::Own => return (self.mbit.max(0.1) * 1e6) as u64,
        };
        let less = match self.format {
            Format::H264 => 1.0,
            Format::H265 => 0.7,
            Format::Av1 => 0.6,
        };
        // Pictures that follow each other quickly differ less.
        let fps = if fps > 60 { 60.0 * (fps as f64 / 60.0).powf(0.7) } else { fps as f64 };
        (w * h * fps * bits * less).max(if self.quality == Quality::Small { 2e6 } else { 5e6 }) as u64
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
    /// Pictures a second that the screen shows, or 0 when nobody knows.
    pub hz: u32,
    pub picture: Option<egui::ColorImage>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Screen,
    Webcam,
    Microphone,
    PcSound,
    VoiceOver,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Screen => "Screen",
            Kind::Webcam => "Webcam",
            Kind::Microphone => "Microphone",
            Kind::PcSound => "PC sound",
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

// ---- what happened ---------------------------------------------------------------------
/// The last recording in words. Whoever reports a problem can send it along.
pub fn log_file() -> PathBuf {
    crate::prefs::data().join("last-recording.txt")
}
fn log(new: bool, t: &str) {
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    let mut since = SINCE.lock().unwrap();
    if new {
        *since = Some(Instant::now());
    }
    let f = std::fs::OpenOptions::new().create(true).write(true).append(!new).truncate(new).open(log_file());
    if let Ok(mut f) = f {
        _ = writeln!(f, "{:8.2} s  {}", since.map_or(0.0, |s| s.elapsed().as_secs_f64()), t.trim());
    }
}
/// Ways that stopped soon after they had begun. They are left out until the app starts again.
static UNSTEADY: Mutex<Vec<String>> = Mutex::new(vec![]);
fn unsteady(how: &String) -> bool {
    UNSTEADY.lock().unwrap().contains(how)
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
    /// The coder and the way that work here.
    how: String,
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
fn screen_ways(s: &Source, fps: u32, pointer: bool) -> Vec<From> {
    let (down, mouse) = ("hwdownload,format=bgra", pointer as u8);
    let what = if s.window { format!("hwnd={}", s.handle as usize) } else { format!("hmonitor={}", s.handle as usize) };
    let mut l = vec![(vec![], format!("gfxcapture={what}:max_framerate={fps}:capture_cursor={mouse}:resize_mode=scale_aspect,{down}"))];
    if s.window {
        l.push((words(&format!("-f gdigrab -draw_mouse {mouse} -framerate {fps} -i hwnd={}", s.handle as usize)), "[0:v]null".into()));
    } else {
        let [x, y, w, h] = s.at;
        l.push((vec![], format!("ddagrab=output_idx={}:framerate={fps}:draw_mouse={mouse},{down}", s.index)));
        l.push((
            words(&format!("-f gdigrab -draw_mouse {mouse} -framerate {fps} -offset_x {x} -offset_y {y} -video_size {w}x{h} -i desktop")),
            "[0:v]null".into(),
        ));
    }
    l
}
#[cfg(not(windows))]
fn screen_ways(s: &Source, fps: u32, pointer: bool) -> Vec<From> {
    let [x, y, w, h] = s.at;
    let d = std::env::var("DISPLAY").unwrap_or_default();
    vec![
        (vec!["-f".into(), "no such thing".into(), "-i".into(), "x".into()], "[0:v]null".into()),
        (
            words(&format!("-f x11grab -draw_mouse {} -framerate {fps} -video_size {w}x{h} -i {d}+{x},{y}", pointer as u8)),
            "[0:v]null".into(),
        ),
    ]
}
#[cfg(windows)]
fn cam_ways(id: &str, height: u32, fps: u32) -> Vec<From> {
    let of = |o: &str| {
        let mut l = words("-f dshow -rtbufsize 256M");
        l.extend(words(o).into_iter().filter(|x| !x.is_empty()));
        l.extend(["-i".into(), format!("video={id}")]);
        (l, "[0:v]null".to_string())
    };
    // Webcams reach full resolution only with compressed pictures. What they can't do is refused, so the next one is tried.
    let mut l = vec![];
    for h in [2160, 1440, 1080, 720, 480].into_iter().filter(|h| if height == 0 { *h <= 1080 && *h >= 720 } else { *h <= height }) {
        let w = if h == 480 { 640 } else { h * 16 / 9 };
        for f in if fps > 30 { vec![fps, 30] } else { vec![fps] } {
            l.push(format!("-vcodec mjpeg -video_size {w}x{h} -framerate {f}"));
            l.push(format!("-video_size {w}x{h} -framerate {f}"));
        }
    }
    l.push(String::new());
    l.iter().map(|o| of(o)).collect()
}
#[cfg(not(windows))]
fn cam_ways(_: &str, height: u32, fps: u32) -> Vec<From> {
    let h = if height == 0 { 720 } else { height };
    vec![(words(&format!("-re -f lavfi -i testsrc2=s={}x{h}:r={fps}", h * 16 / 9 / 2 * 2)), "[0:v]null".into())]
}
fn coder(name: &str, rate: u64, q: Quality) -> Vec<String> {
    let soft = |crf: [u32; 4]| match q {
        Quality::Small => format!("-crf {}", crf[0]),
        Quality::Good => format!("-crf {}", crf[1]),
        Quality::High => format!("-crf {}", crf[2]),
        Quality::Best => format!("-crf {}", crf[3]),
        Quality::Own => format!("-b:v {rate}"),
    };
    // A quality of one's own is what it says. The others may take more for a moment.
    let most = format!("-maxrate {} -bufsize {}", rate * 3 / 2, rate * 2);
    let extra = match name.rsplit('_').next() {
        Some("nvenc") => "-preset p4 -rc vbr",
        Some("amf") => "-quality balanced -rc vbr_peak",
        Some("qsv") => "-preset veryfast",
        _ => {
            return words(&match name {
                "libx265" => format!(
                    "-c:v libx265 -preset ultrafast {} {most} -x265-params log-level=error:repeat-headers=1",
                    soft([26, 22, 18, 14])
                ),
                "libsvtav1" => format!("-c:v libsvtav1 -preset 11 {}", soft([40, 32, 25, 18])),
                _ => format!("-c:v libx264 -preset superfast {} {most}", soft([23, 18, 14, 10])),
            });
        }
    };
    words(&format!("-c:v {name} {extra} -b:v {rate} {most}"))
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
    #[allow(clippy::too_many_arguments)]
    fn start(kind: Kind, ways: Vec<From>, fps: u32, st: &Style, rate: u64, base: &Path, zero: Zero, quit: &AtomicBool) -> Res<Self> {
        let mut last = String::new();
        // First the ways that kept going so far. One that gave up early is still better than none.
        for again in [false, true] {
            for (c, w) in st.coders().iter().flat_map(|c| ways.iter().map(move |w| (c, w))) {
                if quit.load(Relaxed) {
                    return Err(crate::work::CANCELED.into());
                }
                // Without what differs each time, such as the numbers of windows.
                let how = format!("{} with {c}, {}{}", kind.name(), w.0.join(" "), w.1);
                if unsteady(&how) != again {
                    continue;
                }
                log(false, &format!("Trying {how}"));
                match Self::attempt(kind, w, c, &how, fps, st, rate, base, zero, quit) {
                    Ok(x) => {
                        log(false, "It works");
                        return Ok(x);
                    }
                    Err(e) => {
                        log(false, &format!("It does not: {e}"));
                        last = e;
                    }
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
    fn attempt(
        kind: Kind,
        (input, first): &From,
        c: &str,
        how: &str,
        fps: u32,
        st: &Style,
        rate: u64,
        base: &Path,
        zero: Zero,
        quit: &AtomicBool,
    ) -> Res<Self> {
        // The file can be read even when the PC goes off in the middle.
        let raw = with_ending(base, ".recording.nut");
        // The part is cut out first, so that it stays as sharp as it was.
        let cut =
            st.part.map_or(String::new(), |[x, y, w, h]| format!(",crop='min({w},iw)':'min({h},ih)':'min({x},iw-ow)':'min({y},ih-oh)'"));
        let size = match st.height {
            0 => "trunc(iw/2)*2:trunc(ih/2)*2".to_string(),
            h => format!("-2:{}", h.max(16) / 2 * 2),
        };
        let filter = format!(
            "{first}{cut},settb=AVTB,setpts='if(eq(N,0),st(0,RTCTIME-{}-PTS)+PTS,PTS+ld(0))',fps=fps={fps}:start_time=0,scale={size}:flags=bilinear:out_color_matrix=bt709:out_range=tv,format=nv12[v]",
            zero.wall
        );
        let mut p = Command::new(crate::work::ffmpeg());
        p.args(["-hide_banner", "-y", "-v", "error", "-progress", "pipe:1", "-stats_period", "0.1"]).args(input);
        p.args(["-filter_complex", &filter, "-map", "[v]"]).args(coder(c, rate, st.quality));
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
            how: how.into(),
            ended,
            errors,
        };
        loop {
            if me.late == 0.0 && rx.recv_timeout(Duration::from_millis(50)).is_ok() {
                me.late = zero.at.elapsed().as_secs_f64();
            }
            if me.late > 0.0 {
                // Some ways deliver one picture and end then.
                if zero.at.elapsed().as_secs_f64() > me.late + 0.6 && !me.ended.load(Relaxed) {
                    return Ok(me);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let slow = me.late == 0.0 && since.elapsed().as_secs() >= 8;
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
    /// The file can't be written any more.
    ended: Arc<AtomicBool>,
    /// The device does not answer at the moment.
    away: Arc<AtomicBool>,
    out: PathBuf,
    late: f64,
    /// The loudest sample lately, as the bits of a number.
    level: Arc<AtomicU32>,
    thread: Mutex<Option<std::thread::JoinHandle<Res<f64>>>>,
}
/// Windows reports small gaps and changes in the same way as a device that is gone. After these, the sound simply goes on.
pub fn harmless(e: &cpal::Error) -> bool {
    use cpal::ErrorKind::*;
    matches!(e.kind(), Xrun | RealtimeDenied | DeviceChanged)
}
/// Where sound comes from.
#[derive(Clone, PartialEq, Debug)]
pub enum Ear {
    /// A microphone, or "-" for the usual one.
    Mic(String),
    /// What loudspeakers play, or "-" for the usual ones.
    Pc(String),
}
type Heard = (Option<Instant>, Vec<f32>);
impl Ear {
    /// `any` takes the usual device when the chosen one is not there.
    fn find(&self, any: bool) -> Res<cpal::Device> {
        let host = cpal::default_host();
        let blocked = "No microphone was found, or Windows is blocking access. Check Settings, Privacy, Microphone.";
        let find = |l: Vec<cpal::Device>, n: &str| l.into_iter().find(|d| name_of(d) == n);
        match self {
            Ear::Mic(n) => {
                let usual = || host.default_input_device();
                (if n == "-" { usual() } else { find(input_devices(), n).or_else(|| usual().filter(|_| any)) }).ok_or(blocked.into())
            }
            // Windows hands out what a loudspeaker plays when it is opened as an input.
            Ear::Pc(n) if cfg!(windows) => {
                let usual = || host.default_output_device();
                (if n == "-" { usual() } else { find(output_devices(), n).or_else(|| usual().filter(|_| any)) })
                    .ok_or("No sound device was found".into())
            }
            Ear::Pc(_) => host.default_input_device().ok_or("No sound device was found".into()),
        }
    }
    /// Channels and samples a second.
    fn shape(&self, d: &cpal::Device) -> Res<(usize, u32)> {
        let c = if matches!(self, Ear::Pc(_)) && cfg!(windows) { d.default_output_config() } else { d.default_input_config() };
        c.map(|c| (c.channels().max(1) as usize, c.sample_rate())).map_err(|e| self.bad(&e.to_string()))
    }
    fn open(
        &self,
        d: &cpal::Device,
        (ch, rate): (usize, u32),
        tx: crossbeam_channel::Sender<Heard>,
        gone: Arc<AtomicBool>,
    ) -> Res<cpal::Stream> {
        let conf = cpal::StreamConfig { channels: ch as _, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let who = format!("{self:?}");
        let mut told = vec![];
        d.build_input_stream(
            conf,
            move |v: &[f32], i: &cpal::InputCallbackInfo| {
                // The driver knows best when the first of these samples was recorded.
                let (t, len) = (i.timestamp(), Duration::from_secs_f64((v.len() / ch) as f64 / rate as f64));
                let ago = t.callback.checked_duration_since(t.capture).filter(|d| *d < Duration::from_secs(3)).unwrap_or(len);
                _ = tx.send((Instant::now().checked_sub(ago), v.to_vec()));
            },
            move |e| {
                // Some drivers say the same thing a thousand times a second.
                if !told.contains(&e.kind()) {
                    log(false, &format!("{who} reports: {e} ({:?})", e.kind()));
                    told.push(e.kind());
                }
                if !harmless(&e) {
                    gone.store(true, Relaxed);
                }
            },
            None,
        )
        .and_then(|s| s.play().map(|_| s))
        .map_err(|e| e.to_string())
    }
    fn bad(&self, e: &str) -> String {
        log(false, &format!("{self:?} does not start: {e}"));
        match self {
            Ear::Mic(_) => "The microphone could not be started. It may be in use by another app. Choose another one, or None.",
            Ear::Pc(_) => "The PC sound could not be recorded. Turn it off, or choose other speakers at Listen to, under More options.",
        }
        .into()
    }
}
/// Closing a device that is gone can hang, and nobody should wait for that.
fn let_go(s: cpal::Stream) {
    std::thread::spawn(move || drop(s));
}
/// Shows how loud a device is before the recording starts.
pub struct Listen {
    pub ear: Ear,
    level: Arc<AtomicU32>,
    quit: Arc<AtomicBool>,
}
impl Listen {
    pub fn new(ear: Ear, ctx: &egui::Context) -> Self {
        let (level, quit) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let (e, l, q, ctx) = (ear.clone(), level.clone(), quit.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (tx, rx) = crossbeam_channel::unbounded::<Heard>();
            let gone = Arc::new(AtomicBool::new(false));
            let Ok(s) = e.find(true).and_then(|d| e.open(&d, e.shape(&d)?, tx, gone.clone())) else { return };
            while !q.load(Relaxed) && !gone.load(Relaxed) {
                let v = rx.recv_timeout(Duration::from_millis(100)).map_or(vec![], |x| x.1);
                let v: Vec<f32> = v.into_iter().chain(rx.try_iter().flat_map(|x| x.1)).collect();
                l.store(v.iter().fold(0f32, |a, x| a.max(x.abs())).to_bits(), Relaxed);
                ctx.request_repaint();
                std::thread::sleep(Duration::from_millis(30));
            }
            l.store(0, Relaxed);
            let_go(s);
        });
        Listen { ear, level, quit }
    }
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
}
impl Drop for Listen {
    fn drop(&mut self) {
        self.quit.store(true, Relaxed);
    }
}
fn input_devices() -> Vec<cpal::Device> {
    cpal::default_host().input_devices().map_or(vec![], |l| l.collect())
}
fn output_devices() -> Vec<cpal::Device> {
    cpal::default_host().output_devices().map_or(vec![], |l| l.collect())
}
pub fn speakers() -> Vec<String> {
    let mut l: Vec<String> = output_devices().iter().map(name_of).filter(|n| !n.is_empty()).collect();
    l.dedup();
    l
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
    fn start(kind: Kind, ear: Ear, out: PathBuf, zero: Zero) -> Res<Self> {
        let name = if matches!(ear, Ear::Pc(_)) { Kind::PcSound } else { kind }.name();
        let dev = ear.find(true)?;
        let (ch, rate) = ear.shape(&dev)?;
        log(false, &format!("{name} from {}: {ch} channels, {rate} Hz", name_of(&dev)));
        let mut wav = Wav::new(&out, ch.min(2), rate)?;
        let flag = || Arc::new(AtomicBool::new(false));
        let (quit, ended, away, level) = (flag(), flag(), flag(), Arc::new(AtomicU32::new(0)));
        let (ready, first) = crossbeam_channel::bounded::<Res<f64>>(1);
        let (q, e2, w2, lv, ear2) = (quit.clone(), ended.clone(), away.clone(), level.clone(), ear.clone());
        // The stream has to stay on the thread that opened it. The thread returns how many seconds are missing.
        let thread = std::thread::spawn(move || -> Res<f64> {
            let ear = ear2;
            let (tx, rx) = crossbeam_channel::unbounded::<Heard>();
            let mut gone = Arc::new(AtomicBool::new(false));
            let mut st = match ear.open(&dev, (ch, rate), tx.clone(), gone.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    _ = ready.send(Err(e));
                    return Ok(0.0);
                }
            };
            if matches!(ear, Ear::Pc(_)) {
                // Nothing arrives while the PC is silent.
                _ = ready.send(Ok(0.0));
            }
            let lost = |e: std::io::Error| format!("The recording could not be saved: {e}");
            let (mut heard, mut missing, mut since) = (false, 0.0, Instant::now());
            while !q.load(Relaxed) {
                // Headphones were unplugged, or another device was chosen. What is missing becomes silence.
                if gone.load(Relaxed)
                    && let Some(s) = st.take()
                {
                    let_go(s);
                    log(false, &format!("{name} is away"));
                    w2.store(true, Relaxed);
                    since = Instant::now();
                }
                if st.is_none() {
                    std::thread::sleep(Duration::from_millis(300));
                    gone = Arc::new(AtomicBool::new(false));
                    st = ear.find(false).and_then(|d| ear.open(&d, (ch, rate), tx.clone(), gone.clone())).ok();
                    if st.is_some() {
                        missing += since.elapsed().as_secs_f64();
                        w2.store(false, Relaxed);
                        log(false, &format!("{name} is back"));
                    }
                }
                let Ok((t, v)) = rx.recv_timeout(Duration::from_millis(100)) else {
                    lv.store(0, Relaxed);
                    continue;
                };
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
            if st.is_none() {
                missing += since.elapsed().as_secs_f64();
            }
            // Everything ends at the same moment, too.
            let all = (zero.at.elapsed().as_secs_f64() * rate as f64) as u64;
            wav.silence(all.saturating_sub(wav.frames)).map_err(lost)?;
            wav.header().and_then(|_| wav.f.flush()).map_err(lost)?;
            Ok(missing)
        });
        let r = first.recv_timeout(Duration::from_secs(6)).unwrap_or(Err("no sound arrived".into()));
        match r {
            Ok(late) => Ok(Mic { kind, quit, ended, away, out, late, level, thread: Mutex::new(Some(thread)) }),
            Err(e) => {
                quit.store(true, Relaxed);
                _ = std::fs::remove_file(&out);
                Err(ear.bad(&e))
            }
        }
    }
    /// Returns how many seconds are silent because the device was gone.
    fn stop(&self) -> Res<f64> {
        self.quit.store(true, Relaxed);
        self.thread.lock().unwrap().take().map_or(Ok(0.0), |t| t.join().unwrap_or(Err("The recording stopped early".into())))
    }
}

// ---- a recording ----------------------------------------------------------------------------
pub struct Rec {
    zero: Zero,
    cams: Vec<Camera>,
    mics: Vec<Mic>,
    /// What the computer plays, which becomes part of the screen's file.
    pc: Option<Mic>,
    /// Ends by itself after so many seconds, or when this window is closed.
    limit: f64,
    window: Option<isize>,
    alive: Arc<()>,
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
        let plain = Style::of(c);
        // Only a screen has parts. A window may move and change its size.
        let of_screen = Style { part: c.part.filter(|_| c.more && screen.as_ref().is_some_and(|s| !s.window)), ..plain };
        let of_cam = Style { part: None, height: 0, ..plain };
        let fps = c.fps.clamp(1, 1000);
        // Side by side, because a webcam alone can take two seconds.
        let (pics, sounds) = std::thread::scope(|s| {
            let mut pics = vec![];
            let mut sounds = vec![];
            if let Some(x) = &screen {
                let (w, h) = of_screen.part.map_or((x.at[2], x.at[3]), |p| (p[2].min(x.at[2]), p[3].min(x.at[3])));
                let k = if c.height > 0 { c.height as f64 / h.max(1) as f64 } else { 1.0 };
                let rate = of_screen.rate(w as f64 * k, h as f64 * k, fps);
                let (st, base) = (&of_screen, base(Kind::Screen));
                pics.push(s.spawn(move || Camera::start(Kind::Screen, screen_ways(x, fps, c.pointer), fps, st, rate, &base, zero, quit)));
            }
            if c.sound {
                let inside = screen.is_some() && !c.apart;
                let (k, f) = if inside {
                    (Kind::Screen, with_ending(&base(Kind::Screen), ".recording.wav"))
                } else {
                    (Kind::PcSound, with_ending(&base(Kind::PcSound), ".wav"))
                };
                let ear = Ear::Pc(c.speakers.clone());
                sounds.push((inside, s.spawn(move || Mic::start(k, ear, f, zero))));
            }
            if !c.cam.is_empty() {
                let (fps, h) = (c.cam_fps.clamp(1, 1000), if c.cam_height == 0 { 1080 } else { c.cam_height } as f64);
                let (st, rate, base) = (&of_cam, of_cam.rate(h * 16.0 / 9.0, h, fps), base(Kind::Webcam));
                pics.push(
                    s.spawn(move || Camera::start(Kind::Webcam, cam_ways(&c.cam, c.cam_height, fps), fps, st, rate, &base, zero, quit)),
                );
            }
            if !c.mic.is_empty() {
                let (f, ear) = (with_ending(&base(Kind::Microphone), ".wav"), Ear::Mic(c.mic.clone()));
                sounds.push((false, s.spawn(move || Mic::start(Kind::Microphone, ear, f, zero))));
            }
            let lost = || "The recording could not be started".to_string();
            let pics: Vec<Res<Camera>> = pics.into_iter().map(|t| t.join().unwrap_or(Err(lost()))).collect();
            let sounds: Vec<(bool, Res<Mic>)> = sounds.into_iter().map(|(p, t)| (p, t.join().unwrap_or(Err(lost())))).collect();
            (pics, sounds)
        });
        let window = screen.filter(|s| s.window).map(|s| s.handle);
        let mut r = Rec {
            zero,
            cams: vec![],
            mics: vec![],
            pc: None,
            limit: c.minutes * 60.0,
            window,
            alive: Default::default(),
            began: Instant::now(),
            key: None,
        };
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
            log(false, &format!("Not started: {e}"));
            r.discard();
            return Err(e);
        }
        if r.cams.is_empty() && r.mics.is_empty() {
            return Err("Choose at least one thing to record".into());
        }
        // The microphone comes first, because its level is the one to watch.
        r.mics.sort_by_key(|m| m.kind == Kind::PcSound);
        r.began = Instant::now();
        log(false, "Everything runs");
        Ok(r)
    }
    pub fn voice(mic: &str, dir: &Path) -> Res<Self> {
        std::fs::create_dir_all(dir).map_err(|e| format!("The folder for recordings could not be made: {e}"))?;
        let zero = Zero { wall: now_us(), at: Instant::now() };
        log(true, "Voice-over");
        let m = Mic::start(Kind::VoiceOver, Ear::Mic(mic.into()), dir.join(format!("{} {}.wav", Kind::VoiceOver.name(), stamp())), zero)?;
        Ok(Rec { mics: vec![m], ..Rec::empty(zero) })
    }
    fn empty(zero: Zero) -> Self {
        Rec {
            zero,
            cams: vec![],
            mics: vec![],
            pc: None,
            limit: 0.0,
            window: None,
            alive: Default::default(),
            began: Instant::now(),
            key: None,
        }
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
    /// Whether nothing more can come, and why in words for people.
    fn end(&self) -> Option<End> {
        if self.limit > 0.0 && self.began.elapsed().as_secs_f64() >= self.limit {
            return Some(End::Time);
        }
        if self.mics.iter().chain(&self.pc).any(|m| m.ended.load(Relaxed)) {
            return Some(End::Broken("The disk is full, or the folder can't be written to any more".into()));
        }
        // A webcam that was unplugged does not end the recording of the screen.
        let c = self.cams.iter().find(|c| c.ended.load(Relaxed) && (c.kind == Kind::Screen || self.cams.len() == 1 || self.young()))?;
        if self.window.is_some_and(|w| c.kind == Kind::Screen && !system::exists(w)) {
            return Some(End::Closed);
        }
        let e = c.errors.lock().unwrap().trim().to_string();
        if e.to_lowercase().contains("no space") {
            return Some(End::Broken("The disk is full".into()));
        }
        Some(End::Stopped(c.how.clone(), e))
    }
    /// A minimized window does not draw and would not notice the end, so a thread brings it back.
    fn wake(&self, ctx: egui::Context) {
        let flag = |c: &Camera| (c.kind == Kind::Screen || self.cams.len() == 1, c.ended.clone());
        let mut l: Vec<_> = self.cams.iter().map(flag).collect();
        l.extend(self.mics.iter().chain(&self.pc).map(|m| (true, m.ended.clone())));
        let (began, limit) = (self.began, self.limit);
        let alive = Arc::downgrade(&self.alive);
        std::thread::spawn(move || {
            while alive.strong_count() > 0 {
                let t = began.elapsed().as_secs_f64();
                if limit > 0.0 && t >= limit || l.iter().any(|(always, f)| (*always || t < 12.0) && f.load(Relaxed)) {
                    return system::restore(&ctx);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    /// So short that starting over is better than keeping it.
    fn young(&self) -> bool {
        self.began.elapsed() < Duration::from_secs(12)
    }
    /// What each device hears now, and what is wrong with it.
    pub fn levels(&self) -> Vec<(&'static str, f32, bool)> {
        let one = |m: &Mic, n| (n, f32::from_bits(m.level.load(Relaxed)), m.away.load(Relaxed));
        self.mics.iter().map(|m| one(m, m.kind.name())).chain(self.pc.iter().map(|m| one(m, Kind::PcSound.name()))).collect()
    }
    pub fn webcam_lost(&self) -> bool {
        self.cams.iter().any(|c| c.kind == Kind::Webcam && c.ended.load(Relaxed))
    }
    /// How much was written so far.
    pub fn size(&self) -> u64 {
        let of = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        self.cams.iter().map(|c| of(&c.raw)).sum::<u64>() + self.mics.iter().chain(&self.pc).map(|m| of(&m.out)).sum::<u64>()
    }
    /// Closes the files. Returns what was recorded and what went wrong.
    fn finish(self) -> (Vec<Take>, Vec<String>) {
        let mut bad = vec![];
        let length = self.zero.at.elapsed().as_secs_f64();
        let webcam_lost = self.cams.len() > 1 && self.webcam_lost();
        std::thread::scope(|s| {
            self.cams.iter().for_each(|c| _ = s.spawn(|| c.stop()));
        });
        for m in self.mics.iter().chain(&self.pc) {
            let name = if m.kind == Kind::Screen { "PC sound" } else { m.kind.name() };
            match m.stop() {
                Err(e) => bad.push(e),
                Ok(s) if s > 1.0 => {
                    bad.push(format!("{name} was away for {s:.0} seconds, which are silent now. Check its cable or battery."))
                }
                _ => {}
            }
        }
        if webcam_lost {
            bad.push("The webcam stopped early, so its last picture stays until the end".into());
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

enum End {
    /// The chosen length is reached.
    Time,
    /// The recorded window was closed.
    Closed,
    Broken(String),
    /// The way of recording that gave up, and what FFmpeg said.
    Stopped(String, String),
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
        Rec { cams: vec![c], ..Rec::empty(zero) }.finish()
    };
    let mut any = false;
    for (i, w) in screen_ways(screen, 30, true).into_iter().enumerate() {
        let name = w.1.split(['=', ',']).next().unwrap_or("").to_string() + w.0.get(1).map_or("", |s| s);
        let zero = Zero { wall: now_us(), at: Instant::now() };
        let c =
            Camera::start(Kind::Screen, vec![w], 30, &Style::of(&Choice::default()), 8_000_000, &dir.join(format!("way {i}")), zero, &quit);
        any |= look(&name, c.map(|c| run(c, zero)));
    }
    let c = Choice { sound: false, mic: String::new(), ..Default::default() };
    let r = Rec::start(&c, Some(screen.clone()), dir, &quit).map(|r| {
        std::thread::sleep(Duration::from_secs(2));
        r.finish()
    });
    let mut fine = look("As the app does it", r) && any;
    // What is behind "More options", each on its own.
    let plain = Choice { sound: false, mic: String::new(), more: true, ..Default::default() };
    let [_, _, w, h] = screen.at;
    let own = Choice { quality: Quality::Own, mbit: 12.0, processor: true, ..plain.clone() };
    let more = [
        ("144 fps", Choice { fps: 144, ..plain.clone() }, None),
        ("7 fps, without the pointer", Choice { fps: 7, pointer: false, ..plain.clone() }, None),
        ("A part of the screen", Choice { part: Some([w / 4, h / 4, 320, 200]), ..plain.clone() }, Some((320.0, 200.0))),
        ("Scaled to 480 lines", Choice { height: 480, ..plain.clone() }, Some(((w as f64 * 480.0 / h as f64 / 2.0).round() * 2.0, 480.0))),
        ("H.265 with an own bit rate", Choice { format: Format::H265, ..own.clone() }, None),
        ("AV1", Choice { format: Format::Av1, processor: true, fps: 30, ..plain.clone() }, None),
        ("Best quality", Choice { quality: Quality::Best, ..plain }, None),
    ];
    for (name, c, size) in more {
        let r = Rec::start(&c, Some(screen.clone()), dir, &quit).and_then(|r| {
            std::thread::sleep(Duration::from_secs(2));
            let (l, bad) = r.finish();
            let m = crate::media::probe(&l.first().ok_or("Nothing was recorded")?.file)?;
            // On a slow processor these two leave pictures out, as they should. The others have to keep up.
            let slow = c.processor && c.format != Format::H264;
            let least = if slow { c.fps as f64 * 0.3 } else { c.fps as f64 - 0.5 };
            if !(least..c.fps as f64 + 0.5).contains(&m.fps.val()) {
                return Err(format!("{} fps instead of {}", m.fps.val(), c.fps));
            }
            match size {
                Some(s) if (s.0 - m.width).abs() > 2.0 || s.1 != m.height => Err(format!("{}x{} instead of {s:?}", m.width, m.height)),
                _ => Ok((l, bad)),
            }
        });
        fine &= look(name, r);
    }
    if !fine {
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
    pub speakers: Vec<String>,
    pub error: String,
    pub preview: Option<Preview>,
    /// How loud the microphone and the PC are while the dialog is open.
    pub ears: Vec<Listen>,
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
            || (webcams(), microphones(), speakers()),
            |a, (cams, mics, out)| {
                let c = &mut a.prefs.record;
                if !out.contains(&c.speakers) {
                    c.speakers = "-".into();
                }
                if !cams.iter().any(|x| x.0 == c.cam) {
                    c.cam.clear();
                }
                if mics.is_empty() {
                    c.mic.clear();
                } else if !c.mic.is_empty() && !mics.contains(&c.mic) {
                    c.mic = "-".into();
                }
                (a.recorder.cams, a.recorder.mics, a.recorder.speakers) = (cams, mics, out);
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
        if !screen && !c.sound && c.cam.is_empty() && c.mic.is_empty() {
            self.recorder.error = "Choose at least one thing to record".into();
            return;
        }
        self.prefs.save();
        (self.recorder.preview, self.recorder.error) = (None, String::new());
        self.recorder.ears.clear();
        self.recorder.stage = Stage::Count(Instant::now());
    }
    pub fn cancel_recording(&mut self) {
        self.recorder.quit.store(true, Relaxed);
        self.recorder.preview = None;
        self.recorder.ears.clear();
        if matches!(self.recorder.stage, Stage::Count(_)) {
            self.recorder.stage = Stage::Set;
        }
    }
    /// `old` gave up after a moment, so its files are thrown away and the next way is tried.
    fn start_recording(&mut self, old: Option<Rec>) {
        let c = self.prefs.record.clone();
        let screen = self.recorder.sources.iter().find(|s| Some(s.handle) == self.recorder.picked).cloned();
        let (dir, quit, stop) = (self.record_folder(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        (self.recorder.stage, self.recorder.quit, self.recorder.stop) = (Stage::Starting, quit.clone(), stop.clone());
        if c.hide {
            self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(true));
        }
        if old.is_none() {
            log(true, &format!("{} {}, {c:?}", crate::suite::name(), env!("CARGO_PKG_VERSION")));
            if let Some(s) = &screen {
                log(false, &format!("{} {:?}, {} Hz", if s.window { "Window" } else { "Screen" }, s.at, s.hz));
            }
        }
        let ctx = self.ctx.clone();
        self.work.aside(
            move || {
                if let Some(r) = old {
                    r.discard();
                }
                if c.hide {
                    // Until the window is out of the picture.
                    std::thread::sleep(Duration::from_millis(350));
                }
                let mut r = Rec::start(&c, screen, &dir, &quit)?;
                r.wake(ctx.clone());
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
        self.end_recording("Stopped by hand", None);
    }
    /// `why` goes into the log. `said` is shown when the recording ended by itself.
    fn end_recording(&mut self, why: &str, said: Option<String>) {
        if !matches!(self.recorder.stage, Stage::Running(_)) {
            return;
        }
        let Stage::Running(r) = std::mem::replace(&mut self.recorder.stage, Stage::Saving) else { return };
        log(false, &format!("{why}, after {:.1} s", r.began.elapsed().as_secs_f64()));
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
                bad.iter().for_each(|e| log(false, e));
                let ok = bad.is_empty() && said.is_none();
                if let Some(e) = said.or_else(|| bad.first().cloned()) {
                    a.error(e);
                }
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
        if (self.recorder.preview.is_some() || !self.recorder.ears.is_empty())
            && !(matches!(self.ui.dialog, Some(Dialog::Record)) && matches!(self.recorder.stage, Stage::Set))
        {
            self.recorder.preview = None;
            self.recorder.ears.clear();
        }
        match &self.recorder.stage {
            Stage::Count(t) => {
                let left = self.prefs.record.count as f32 - t.elapsed().as_secs_f32();
                if left <= 0.0 {
                    self.start_recording(None);
                }
                self.ctx.request_repaint_after_secs(left.clamp(0.02, 0.1));
            }
            Stage::Running(r) => {
                if self.recorder.stop.load(Relaxed) {
                    self.end_recording("Stopped with the shortcut", None);
                } else if let Some(e) = r.end() {
                    let young = r.young();
                    match e {
                        End::Time => self.end_recording("The chosen length is reached", None),
                        End::Closed => self.end_recording(
                            "The window was closed",
                            Some("The recorded window was closed, so the recording ended there. It's on the timeline.".into()),
                        ),
                        End::Broken(e) => {
                            let t = format!("{e}, so the recording ended. What was recorded until then is on the timeline.");
                            self.end_recording(&e, Some(t));
                        }
                        End::Stopped(how, e) if young && !unsteady(&how) => {
                            log(false, &format!("{how} gave up, so the next way is tried: {e}"));
                            UNSTEADY.lock().unwrap().push(how);
                            let Stage::Running(r) = std::mem::take(&mut self.recorder.stage) else { return };
                            self.start_recording(Some(r));
                        }
                        End::Stopped(how, e) => self.end_recording(
                            &format!("{how} gave up: {e}"),
                            Some("Windows stopped the recording. What was recorded until then is on the timeline.".into()),
                        ),
                    }
                }
                self.ctx.request_repaint_after_secs(0.05);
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
        s.fps = m.fps;
    }
    let at = voice.unwrap_or_else(|| p.seq().duration());
    // Every file begins at the same moment. What lies before the last source began is cut off.
    let late = l.iter().map(|x| x.0.late).fold(0.0, f64::max);
    let short = l.iter().map(|x| p.length(&p.media[&x.1])).fold(f64::MAX, f64::min);
    let (link, mut out, mut row) = (uid(), vec![], [0usize; 2]);
    for (t, id) in [Kind::Screen, Kind::Webcam, Kind::Microphone, Kind::PcSound, Kind::VoiceOver].iter().filter_map(|k| find(*k)) {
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
        let (input, _) = cam_ways(cam, 0, 30).pop()?;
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
    pub fn exists(w: isize) -> bool {
        // SAFETY: any number may be asked about.
        unsafe { IsWindow(w as HWND) != 0 }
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
            let mut d: DEVMODEW = std::mem::zeroed();
            d.dmSize = size_of::<DEVMODEW>() as u16;
            let known = EnumDisplaySettingsW(i.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut d) != 0;
            let main = i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
            l.push(Source {
                name: String::new(),
                window: false,
                handle: m as isize,
                at: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                index: if main { 0 } else { l.len().max(1) },
                // 0 and 1 mean "the usual".
                hz: if known && d.dmDisplayFrequency > 1 { d.dmDisplayFrequency } else { 0 },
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
                    hz: 0,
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
    pub fn exists(_: isize) -> bool {
        true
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
            hz: 60,
            picture: Some(egui::ColorImage::filled([320, 180], egui::Color32::from_rgb(40, 60 + 50 * i as u8, 90))),
        };
        vec![s(0, 1280, false), s(1, 1000, false), s(2, 640, true)]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_sound_errors_do_not_end_a_recording() {
        use cpal::ErrorKind::*;
        for (k, small) in
            [(Xrun, true), (RealtimeDenied, true), (DeviceChanged, true), (DeviceNotAvailable, false), (StreamInvalidated, false)]
        {
            assert_eq!(harmless(&k.into()), small, "{k:?}");
        }
    }
    #[test]
    fn more_quality_needs_more_room() {
        let s = |quality, format| Style { format, quality, mbit: 25.0, processor: false, height: 0, part: None };
        let r = |q, fps| s(q, Format::H264).rate(1920.0, 1080.0, fps);
        assert!(r(Quality::Small, 60) < r(Quality::Good, 60) && r(Quality::High, 60) < r(Quality::Best, 60));
        assert!(r(Quality::Good, 60) < r(Quality::Good, 240) && r(Quality::Own, 60) == 25_000_000);
        assert!(s(Quality::Good, Format::Av1).rate(1920.0, 1080.0, 60) < r(Quality::Good, 60));
    }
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
