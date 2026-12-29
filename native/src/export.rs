//! Export. Decoding, drawing and encoding run at the same time in three threads.
//! The encoder on the graphics chip is used when it works, and the processor when it does not.
use crate::gpu::{Gpu, Packed, Packer, Picture, Renderer, Shape, WORK};
use crate::media::{EAGAIN_, Frame, RATE, ReadStats, Res, check, cstr};
use crate::player::{Mixer, Readers, sample_of};
use crate::timeline::Project;
use crossbeam_channel::bounded;
use rusty_ffmpeg::ffi::*;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Codec {
    H264,
    H265,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encoder {
    /// The graphics chip if possible.
    Auto,
    Cpu,
}
#[derive(Clone, Debug)]
pub struct Settings {
    pub codec: Codec,
    pub ten_bit: bool,
    pub encoder: Encoder,
    pub quality: f64,
    /// Length of the short side. 0 keeps the size of the project.
    pub height: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self { codec: Codec::H264, ten_bit: false, encoder: Encoder::Auto, quality: 88.0, height: 0 }
    }
}
impl Settings {
    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let k = if self.height > 0 { self.height as f64 / w.min(h) as f64 } else { 1.0 };
        let f = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(2);
        (f(w), f(h))
    }
    /// The same numbers as in the current app, so files can be compared.
    fn crf(&self, lo: f64, hi: f64) -> i64 {
        let reach = (self.quality - 80.0).max(0.0) * 0.3;
        ((hi - (hi - lo) * self.quality / 100.0 - reach).round() as i64).max(1)
    }
    fn names(&self) -> Vec<&'static str> {
        let (hw, cpu): (&[&str], _) = match self.codec {
            Codec::H264 => (&["h264_nvenc", "h264_amf", "h264_qsv"], "libx264"),
            Codec::H265 => (&["hevc_nvenc", "hevc_amf", "hevc_qsv"], "libx265"),
        };
        let mut l = if self.encoder == Encoder::Cpu { vec![] } else { hw.to_vec() };
        l.push(cpu);
        l
    }
}
pub fn plain_name(e: &str) -> &'static str {
    match e.rsplit('_').next() {
        Some("nvenc") => "NVIDIA graphics",
        Some("amf") => "AMD graphics",
        Some("qsv") => "Intel graphics",
        _ => "processor",
    }
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub encoder: String,
    pub frames: i64,
    pub seconds: f64,
    /// Milliseconds per picture that each step was busy.
    pub decode: f64,
    pub copy: f64,
    pub draw: f64,
    pub encode: f64,
    /// Hardware encoders that were tried and refused, with the reason.
    pub refused: Vec<String>,
}
impl Report {
    pub fn fps(&self) -> f64 {
        self.frames as f64 / self.seconds.max(1e-6)
    }
}
#[derive(Default)]
pub struct Job {
    pub done: AtomicI64,
    pub total: AtomicI64,
    pub cancel: AtomicBool,
    pub result: Mutex<Option<Res<Report>>>,
}
pub const CANCELED: &str = "Export canceled";

/// Exports in the background.
pub fn start(gpu: Gpu, p: Arc<Project>, s: Settings, out: String) -> Arc<Job> {
    let job = Arc::new(Job::default());
    let j = job.clone();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&gpu, &p, &s, &out, 0..p.len(), &j)));
        *j.result.lock().unwrap() = Some(r.unwrap_or_else(|_| Err("The export stopped because of a mistake in the app".into())));
    });
    job
}

pub fn run(gpu: &Gpu, p: &Arc<Project>, s: &Settings, out: &str, range: std::ops::Range<i64>, job: &Job) -> Res<Report> {
    if range.is_empty() {
        return Err("There is nothing on the timeline to export".into());
    }
    let part = format!("{out}.part");
    let mut refused = vec![];
    let names = s.names();
    for (i, name) in names.iter().enumerate() {
        job.done.store(0, Relaxed);
        let r = attempt(gpu, p, s, &part, range.clone(), job, name);
        match r {
            Ok(mut r) => {
                std::fs::rename(&part, out).map_err(|e| format!("The finished file could not be saved: {e}"))?;
                r.refused = refused;
                return Ok(r);
            }
            Err(e) => {
                _ = std::fs::remove_file(&part);
                // Only the encoder is worth a second try with another one.
                match e {
                    Fail::Encoder(e) if i + 1 < names.len() => refused.push(format!("{name}: {e}")),
                    Fail::Encoder(e) | Fail::Other(e) => return Err(e),
                }
            }
        }
    }
    unreachable!()
}

enum Fail {
    Encoder(String),
    Other(String),
}
struct Ctx(*mut AVCodecContext);
impl Drop for Ctx {
    fn drop(&mut self) {
        unsafe { avcodec_free_context(&mut self.0) }
    }
}
struct File(*mut AVFormatContext);
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            if !(*self.0).pb.is_null() {
                avio_closep(&mut (*self.0).pb);
            }
            avformat_free_context(self.0);
        }
    }
}
struct Opts(*mut AVDictionary);
impl Opts {
    fn set(&mut self, k: &str, v: impl ToString) {
        unsafe { av_dict_set(&mut self.0, cstr(k).as_ptr(), cstr(&v.to_string()).as_ptr(), 0) };
    }
}
impl Drop for Opts {
    fn drop(&mut self) {
        unsafe { av_dict_free(&mut self.0) }
    }
}

/// A finished file on its way: one picture stream, one sound stream.
struct Writer {
    v: Ctx,
    a: Ctx,
    f: File,
    pkt: *mut AVPacket,
    shape: Shape,
    frames: Vec<Frame>,
    n: i64,
    sound: i64,
    mixer: Mixer,
}
unsafe impl Send for Writer {}
impl Drop for Writer {
    fn drop(&mut self) {
        unsafe { av_packet_free(&mut self.pkt) }
    }
}
impl Writer {
    fn open(p: &Project, s: &Settings, name: &str, path: &str) -> Result<Self, Fail> {
        let other = |e: String| Fail::Other(e);
        let (w, h) = s.size(p.width, p.height);
        let shape = Shape { w, h, wide: s.ten_bit && s.codec == Codec::H265, planar: name.starts_with("lib") };
        unsafe {
            let e = avcodec_find_encoder_by_name(cstr(name).as_ptr());
            if e.is_null() {
                return Err(Fail::Encoder("not included".into()));
            }
            let mut fc = null_mut();
            check(avformat_alloc_output_context2(&mut fc, null(), c"mp4".as_ptr(), cstr(path).as_ptr()), "Could not make the file")
                .map_err(other)?;
            let f = File(fc);
            let v = Ctx(avcodec_alloc_context3(e));
            let c = &mut *v.0;
            (c.width, c.height) = (w as i32, h as i32);
            c.pix_fmt = match (shape.wide, shape.planar) {
                (false, true) => AV_PIX_FMT_YUV420P,
                (false, false) => AV_PIX_FMT_NV12,
                (true, true) => AV_PIX_FMT_YUV420P10LE,
                (true, false) => AV_PIX_FMT_P010LE,
            };
            c.framerate = AVRational { num: p.fps.num, den: p.fps.den };
            c.time_base = AVRational { num: p.fps.den, den: p.fps.num };
            c.sample_aspect_ratio = AVRational { num: 1, den: 1 };
            c.gop_size = (p.fps.val() * 2.0).round() as i32;
            c.color_range = AVCOL_RANGE_MPEG;
            c.colorspace = AVCOL_SPC_BT709;
            c.color_primaries = AVCOL_PRI_BT709;
            c.color_trc = AVCOL_TRC_BT709;
            c.chroma_sample_location = AVCHROMA_LOC_LEFT;
            c.flags |= AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            if s.codec == Codec::H265 {
                c.codec_tag = u32::from_le_bytes(*b"hvc1");
            }
            let mut o = Opts(null_mut());
            match name {
                "libx264" => {
                    o.set("preset", "medium");
                    o.set("crf", s.crf(12.0, 34.0));
                    o.set("profile", "high");
                    c.max_b_frames = 2;
                    c.thread_count = 0;
                }
                "libx265" => {
                    o.set("preset", "medium");
                    o.set("crf", s.crf(14.0, 36.0));
                    o.set("x265-params", "log-level=error");
                }
                n if n.ends_with("_nvenc") => {
                    for (k, v) in [("preset", "p5"), ("tune", "hq"), ("rc", "vbr")] {
                        o.set(k, v);
                    }
                    o.set("cq", s.crf(14.0, 38.0));
                    c.bit_rate = 0;
                }
                n if n.ends_with("_amf") => {
                    let qp = [s.crf(13.0, 36.0), s.crf(15.0, 38.0)];
                    for (k, v) in [("usage", "transcoding"), ("quality", "quality"), ("rc", "cqp")] {
                        o.set(k, v);
                    }
                    o.set("qp_i", qp[0]);
                    o.set("qp_p", qp[1]);
                    if s.codec == Codec::H264 {
                        o.set("qp_b", qp[1] + 2);
                    }
                }
                _ => {
                    o.set("preset", "slow");
                    o.set("global_quality", s.crf(14.0, 38.0));
                }
            }
            check(avcodec_open2(v.0, e, &mut o.0), "did not start").map_err(Fail::Encoder)?;

            let e = avcodec_find_encoder(AV_CODEC_ID_AAC);
            let a = Ctx(avcodec_alloc_context3(e));
            let c = &mut *a.0;
            c.sample_rate = RATE;
            c.sample_fmt = AV_SAMPLE_FMT_FLTP;
            av_channel_layout_default(&mut c.ch_layout, 2);
            c.bit_rate = 320_000;
            c.time_base = AVRational { num: 1, den: RATE };
            c.flags |= AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            check(avcodec_open2(a.0, e, null_mut()), "The sound encoder did not start").map_err(other)?;

            for x in [&v, &a] {
                let st = avformat_new_stream(f.0, null());
                check(avcodec_parameters_from_context((*st).codecpar, x.0), "Could not make the file").map_err(other)?;
                (*st).time_base = (*x.0).time_base;
            }
            (**(*f.0).streams).avg_frame_rate = (*v.0).framerate;
            check(avio_open(&mut (*f.0).pb, cstr(path).as_ptr(), AVIO_FLAG_WRITE as i32), "The file could not be made there")
                .map_err(other)?;
            let mut o = Opts(null_mut());
            o.set("movflags", "+faststart");
            check(avformat_write_header(f.0, &mut o.0), "Could not write the file").map_err(other)?;
            let pkt = av_packet_alloc();
            Ok(Self { v, a, f, pkt, shape, frames: vec![], n: 0, sound: 0, mixer: Mixer::default() })
        }
    }
    /// A picture buffer the encoder no longer uses.
    fn blank(&mut self) -> Res<Frame> {
        unsafe {
            if let Some(i) = self.frames.iter().position(|f| av_frame_is_writable(f.0) == 1) {
                return Ok(self.frames.swap_remove(i));
            }
            let f = Frame::new();
            ((*f.0).width, (*f.0).height, (*f.0).format) = (self.shape.w as i32, self.shape.h as i32, (*self.v.0).pix_fmt as i32);
            check(av_frame_get_buffer(f.0, 0), "Out of memory")?;
            Ok(f)
        }
    }
    fn picture(&mut self, bytes: &[u8]) -> Result<(), Fail> {
        let f = self.blank().map_err(Fail::Other)?;
        let s = self.shape;
        let b = if s.wide { 2 } else { 1 };
        let row = s.stride() as usize * b;
        let mut from = 0;
        for i in 0..if s.planar { 3 } else { 2 } {
            let (rows, width, step) = match (i, s.planar) {
                (0, _) => (s.h, s.w as usize * b, row),
                (_, true) => (s.h / 2, s.w as usize / 2 * b, row / 2),
                (_, false) => (s.h / 2, s.w as usize * b, row),
            };
            let to = f.get().linesize[i] as usize;
            for y in 0..rows as usize {
                unsafe { std::ptr::copy_nonoverlapping(bytes[from..from + width].as_ptr(), f.get().data[i].add(y * to), width) };
                from += step;
            }
        }
        unsafe {
            (*f.0).pts = self.n;
            (*f.0).duration = 1;
            (*f.0).pict_type = AV_PICTURE_TYPE_NONE;
        }
        self.n += 1;
        self.send(true, f.0).map_err(Fail::Encoder)?;
        self.frames.push(f);
        Ok(())
    }
    fn send(&mut self, picture: bool, f: *mut AVFrame) -> Res<()> {
        let c = if picture { self.v.0 } else { self.a.0 };
        unsafe {
            loop {
                let r = avcodec_send_frame(c, f);
                let full = r == EAGAIN_;
                if !full {
                    check(r, "The encoder stopped")?;
                }
                loop {
                    let r = avcodec_receive_packet(c, self.pkt);
                    if r == EAGAIN_ || r == AVERROR_EOF {
                        break;
                    }
                    check(r, "The encoder stopped")?;
                    let i = !picture as i32;
                    let st = &**(*self.f.0).streams.add(i as usize);
                    (*self.pkt).stream_index = i;
                    av_packet_rescale_ts(self.pkt, (*c).time_base, st.time_base);
                    check(av_interleaved_write_frame(self.f.0, self.pkt), "The file could not be written. The disk may be full")?;
                }
                if !full {
                    return Ok(());
                }
            }
        }
    }
    /// Sound up to a sample position, counted from the start of the export.
    fn sound(&mut self, p: &Project, from: i64, to: i64, last: bool) -> Res<()> {
        const N: usize = 1024;
        let mut b = [0f32; N * 2];
        // The encoder takes pieces of 1024. Only the last one may be shorter.
        while self.sound + N as i64 <= to || (last && self.sound < to) {
            self.mixer.mix(p, from + self.sound, &mut b);
            let n = ((to - self.sound) as usize).min(N);
            let f = Frame::new();
            unsafe {
                let g = &mut *f.0;
                (g.nb_samples, g.format, g.sample_rate, g.pts) = (n as i32, AV_SAMPLE_FMT_FLTP, RATE, self.sound);
                av_channel_layout_default(&mut g.ch_layout, 2);
                check(av_frame_get_buffer(f.0, 0), "Out of memory")?;
                for c in 0..2 {
                    let d = std::slice::from_raw_parts_mut(g.data[c] as *mut f32, n);
                    d.iter_mut().enumerate().for_each(|(i, x)| *x = b[i * 2 + c].clamp(-1.0, 1.0));
                }
            }
            self.send(false, f.0)?;
            self.sound += n as i64;
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<(), Fail> {
        self.send(true, null_mut()).map_err(Fail::Encoder)?;
        self.send(false, null_mut()).map_err(Fail::Other)?;
        unsafe {
            check(av_write_trailer(self.f.0), "The file could not be finished").map_err(Fail::Other)?;
            check(avio_closep(&mut (*self.f.0).pb), "The file could not be finished").map_err(Fail::Other)?;
        }
        Ok(())
    }
}

fn attempt(
    gpu: &Gpu,
    p: &Arc<Project>,
    s: &Settings,
    part: &str,
    range: std::ops::Range<i64>,
    job: &Job,
    name: &str,
) -> Result<Report, Fail> {
    let total = range.end - range.start;
    job.total.store(total, Relaxed);
    let mut w = Writer::open(p, s, name, part)?;
    let shape = w.shape;
    let started = Instant::now();
    let stop = AtomicBool::new(false);
    let halt = || stop.load(Relaxed) || job.cancel.load(Relaxed);
    let (dt, dr) = bounded(3);
    let (pt, pr) = bounded::<Packed>(3);
    let (bt, br) = bounded(4);
    let back = bt.clone();
    let base = sample_of(range.start, p.fps);
    let ms = |s: f64| s * 1e3 / total as f64;

    std::thread::scope(|sc| {
        let (halt, range2) = (&halt, range.clone());
        let decode = sc.spawn(move || -> Res<ReadStats> {
            let mut readers = Readers::new(true, 4);
            for n in range2 {
                if halt() {
                    break;
                }
                let pic = match p.at(n) {
                    Some(c) if p.media(c.media).is_some_and(|m| m.has_video) => {
                        let r = readers.get(p, c.media)?;
                        let f = r.at(p.src_time(c, n)).map_err(|e| format!("{e} (at {})", crate::timeline::timecode(n, p.fps)))?;
                        Some((f, r.rotation, r.color, c.blur))
                    }
                    _ => None,
                };
                if dt.send(pic).is_err() {
                    break;
                }
            }
            Ok(readers.stats())
        });
        let draw = sc.spawn(move || -> Res<f64> {
            let mut r = Renderer::new(gpu.clone());
            let mut k = Packer::new(gpu.clone(), shape);
            let t = gpu.target(shape.w, shape.h, WORK);
            for _ in 0..4 {
                _ = bt.send(k.buffer());
            }
            drop(bt);
            let mut busy = 0.0;
            while let Ok(d) = dr.recv() {
                let Ok(buf) = br.recv() else { break };
                let start = Instant::now();
                let pic = d.as_ref().map(|(f, rot, col, blur)| Picture { frame: f, rotation: *rot, color: *col, blur: *blur });
                r.draw(pic.as_ref(), (p.width, p.height), &t)?;
                let x = k.pack(&t, buf);
                busy += start.elapsed().as_secs_f64();
                if pt.send(x).is_err() {
                    break;
                }
            }
            Ok(busy)
        });
        let mut busy = 0.0;
        let res = (|| {
            while let Ok(x) = pr.recv() {
                if job.cancel.load(Relaxed) {
                    return Err(Fail::Other(CANCELED.into()));
                }
                let (r, buf) = x
                    .with(|b| {
                        let t = Instant::now();
                        let r = w.picture(b);
                        busy += t.elapsed().as_secs_f64();
                        r
                    })
                    .map_err(Fail::Other)?;
                r?;
                _ = back.send(buf);
                let n = w.n;
                w.sound(p, base, sample_of(range.start + n, p.fps) - base, n == total).map_err(Fail::Other)?;
                job.done.store(n, Relaxed);
            }
            Ok(())
        })();
        if res.is_err() {
            stop.store(true, Relaxed);
        }
        drop((pr, back));
        let bad = |_| Fail::Other("The export stopped because of a mistake in the app".into());
        let d = decode.join().map_err(bad)?;
        let g = draw.join().map_err(bad)?;
        res?;
        let st = d.map_err(Fail::Other)?;
        let g = g.map_err(Fail::Other)?;
        if job.cancel.load(Relaxed) {
            return Err(Fail::Other(CANCELED.into()));
        }
        w.finish()?;
        Ok(Report {
            encoder: name.into(),
            frames: w.n,
            seconds: started.elapsed().as_secs_f64(),
            decode: ms(st.decode),
            copy: ms(st.copy),
            draw: ms(g),
            encode: ms(busy),
            refused: vec![],
        })
    })
}
