//! Export. Decoding, drawing and encoding run at the same time in three threads.
//! The encoder on the graphics chip is used when it works, and the processor when it does not.
use crate::compose::{Compositor, Opts, Programs, sdr_to_hlg};
use crate::dsp::{Limiter, Loudness, Proc, db, to_db};
use crate::feed::{FeedOpts, Feeder};
use crate::media::{EAGAIN_, Frame, RATE, ReadStats, Res, check, cstr};
use crate::mixer::{BLOCK, Ctx, Mixer};
use crate::model::*;
use crate::pack::{Packed, Packer, Planes, Shape, Tone, WRONG};
use crate::plan::Which;
use crate::settings::*;
use crate::time::sample_of;
use crossbeam_channel::bounded;
use rusty_ffmpeg::ffi::*;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub encoder: String,
    pub frames: i64,
    pub seconds: f64,
    pub size: u64,
    pub lufs: f64,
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
    /// While something plays, exports wait so that they don't make it stutter.
    pub hold: AtomicBool,
    pub note: Mutex<String>,
    pub result: Mutex<Option<Res<Report>>>,
}
pub const CANCELED: &str = "Canceled";
/// What to export.
#[derive(Clone)]
pub struct Order {
    pub project: Arc<Project>,
    pub seq: Id,
    pub from: i64,
    pub to: i64,
    pub s: Settings,
    pub out: String,
    pub hw: bool,
    /// Recordings with cleaned voices, by media.
    pub clean: HashMap<Id, String>,
}
/// Exports in the background.
pub fn start(progs: Arc<Programs>, o: Order) -> Arc<Job> {
    let job = Arc::new(Job::default());
    let j = job.clone();
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&progs, &o, &j)));
            *j.result.lock().unwrap() = Some(r.unwrap_or_else(|_| Err("The export stopped because of a mistake in the app".into())));
        })
        .expect("Windows could not start a thread");
    job
}
fn friendly(e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("no space left") {
        "The disk is full. Free up space or choose another drive.".into()
    } else if l.contains("permission denied") {
        format!(
            "Windows would not let {} write there. Choose another folder, or close the file if it is open elsewhere.",
            crate::suite::name()
        )
    } else {
        e
    }
}
/// Which encoders of the graphics chip really work here. The first call takes a moment.
pub fn working_encoders() -> &'static Vec<String> {
    static L: OnceLock<Vec<String>> = OnceLock::new();
    L.get_or_init(|| {
        let mut l = vec![];
        for (vc, base) in [(Vc::H264, "h264"), (Vc::Hevc, "hevc"), (Vc::Av1, "av1")] {
            for x in ["nvenc", "amf", "qsv"] {
                let (n, s) = (format!("{base}_{x}"), Settings { vc, ..Default::default() });
                let q = Sequence { width: 640, height: 360, ..Default::default() };
                if Coder::open(&q, &s, &n, q.fps, false).is_ok() {
                    l.push(n);
                }
            }
        }
        l
    })
}

pub fn run(progs: &Arc<Programs>, o: &Order, job: &Job) -> Res<Report> {
    let q = o.project.sequences.get(&o.seq).ok_or("The sequence is no longer there")?.clone();
    if o.to <= o.from {
        return Err("There is nothing on the timeline to export".into());
    }
    let s = o.s.for_sequence(q.hdr);
    let started = Instant::now();
    let sound = Sound::new(o, &q, &s, job)?;
    let part = format!("{}.part", o.out);
    let mut refused = vec![];
    let names = s.encoders();
    for (i, name) in names.iter().enumerate() {
        job.done.store(0, Relaxed);
        *job.note.lock().unwrap() = if s.vc == Vc::None { "Writing file".into() } else { format!("Encoding with {}", plain_name(name)) };
        let mut r = attempt(progs, o, &q, &s, &part, job, name, sound.again());
        if let Err(Fail::Packing) = r {
            refused.push(format!("graphics chip for preparing pictures: {WRONG}"));
            ON_PROCESSOR.store(true, Relaxed);
            job.done.store(0, Relaxed);
            r = attempt(progs, o, &q, &s, &part, job, name, sound.again());
        }
        match r {
            Ok(mut r) => {
                if !s.images() {
                    std::fs::rename(&part, &o.out).map_err(|e| friendly(format!("The finished file could not be saved: {e}")))?;
                    r.size = std::fs::metadata(&o.out).map_or(0, |m| m.len());
                }
                if s.srt {
                    let t = crate::captions::to_srt(&q, false, o.from);
                    if !t.is_empty() {
                        std::fs::write(std::path::Path::new(&o.out).with_extension("srt"), t).map_err(|e| friendly(e.to_string()))?;
                    }
                }
                (r.refused, r.seconds) = (refused, started.elapsed().as_secs_f64());
                return Ok(r);
            }
            Err(e) => {
                _ = std::fs::remove_file(&part);
                // Only the encoder is worth a second try with another one.
                match e {
                    Fail::Encoder(e) if i + 1 < names.len() => refused.push(format!("{name}: {e}")),
                    Fail::Encoder(e) | Fail::Other(e) => return Err(friendly(e)),
                    Fail::Packing => return Err(WRONG.into()),
                }
            }
        }
    }
    Err("The encoder stopped".into())
}

/// Set when the graphics chip returned wrong pictures once. From then on the processor prepares them for the encoder.
static ON_PROCESSOR: AtomicBool = AtomicBool::new(false);
enum Fail {
    Packing,
    Encoder(String),
    Other(String),
}
fn other(e: String) -> Fail {
    Fail::Other(e)
}
pub struct CodecCtx(pub *mut AVCodecContext);
impl Drop for CodecCtx {
    fn drop(&mut self) {
        unsafe { avcodec_free_context(&mut self.0) }
    }
}
pub struct File(pub *mut AVFormatContext);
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
pub struct Dict(pub *mut AVDictionary);
impl Dict {
    pub fn set(&mut self, k: &str, v: &str) {
        unsafe { av_dict_set(&mut self.0, cstr(k).as_ptr(), cstr(v).as_ptr(), 0) };
    }
}
impl Drop for Dict {
    fn drop(&mut self) {
        unsafe { av_dict_free(&mut self.0) }
    }
}

// ---- sound -------------------------------------------------------------------------
/// The mixed sound of the export, evened out if that was asked for.
struct Sound {
    ctx: Arc<Ctx>,
    seq: Arc<Sequence>,
    base: i64,
    len: i64,
    gain: Option<f64>,
    limit: Option<Limiter>,
    mixer: Mixer,
    heard: Loudness,
}
const AHEAD: usize = 240;
impl Sound {
    fn new(o: &Order, q: &Arc<Sequence>, s: &Settings, job: &Job) -> Res<Self> {
        crate::plugs::lost();
        let ctx = Arc::new(Ctx::new(o.project.clone(), true));
        *ctx.clean.write().unwrap() = o.clean.clone();
        let base = sample_of(o.from, q.fps);
        let len = sample_of(o.to, q.fps) - base;
        let mut a = Sound { ctx, seq: q.clone(), base, len, gain: None, limit: None, mixer: Mixer::default(), heard: Loudness::default() };
        let (Some(want), true) = (s.lufs, s.ac != Ac::None) else { return Ok(a) };
        // How loud it is as a whole is only known after hearing all of it.
        *job.note.lock().unwrap() = "Mixing sound".into();
        job.total.store(len, Relaxed);
        let mut b = vec![0f32; BLOCK * 2];
        let mut pos = 0;
        while pos < len {
            if job.cancel.load(Relaxed) {
                return Err(CANCELED.into());
            }
            a.take(pos, &mut b);
            if let Some(e) = crate::plugs::lost() {
                return Err(e);
            }
            pos += BLOCK as i64;
            job.done.store(pos.min(len), Relaxed);
        }
        let l = a.heard.integrated();
        if l > -65.0 {
            a.gain = Some(want - l);
        }
        Ok(a.again())
    }
    /// From the start, for another attempt.
    fn again(&self) -> Self {
        Sound {
            ctx: self.ctx.clone(),
            seq: self.seq.clone(),
            base: self.base,
            len: self.len,
            gain: self.gain,
            limit: None,
            mixer: Mixer::default(),
            heard: Loudness::default(),
        }
    }
    fn take(&mut self, pos: i64, out: &mut [f32]) {
        let from = self.base + pos;
        if let Some(g) = self.gain {
            let k = db(g) as f32;
            let push = |m: &mut Mixer, lim: &mut Limiter, from: i64, b: &mut [f32]| {
                m.mix(&self.ctx, &self.seq, from, b);
                let mut l: Vec<f32> = b.iter().step_by(2).map(|v| v * k).collect();
                let mut r: Vec<f32> = b.iter().skip(1).step_by(2).map(|v| v * k).collect();
                lim.run(&mut l, &mut r);
                b.chunks_exact_mut(2).zip(l.iter().zip(&r)).for_each(|(o, (l, r))| (o[0], o[1]) = (*l, *r));
            };
            // The limiter looks ahead, so it gets the sound a little earlier.
            if self.limit.is_none() {
                let mut lim = Limiter::new(to_db(0.891), 60.0, 0.0);
                push(&mut self.mixer, &mut lim, from, &mut [0.0; AHEAD * 2]);
                self.limit = Some(lim);
            }
            push(&mut self.mixer, self.limit.as_mut().unwrap(), from + AHEAD as i64, out);
        } else {
            self.mixer.mix(&self.ctx, &self.seq, from, out);
        }
        let l: Vec<f32> = out.iter().step_by(2).copied().collect();
        let r: Vec<f32> = out.iter().skip(1).step_by(2).copied().collect();
        self.heard.push(&l, &r);
    }
}

// ---- encoders ----------------------------------------------------------------------
/// A picture encoder that has started.
struct Coder {
    c: CodecCtx,
    shape: Shape,
    /// Chooses the colors of a GIF.
    gif: Option<Palette>,
    frames: Vec<Frame>,
    n: i64,
}
unsafe impl Send for Coder {}
impl Coder {
    fn open(q: &Sequence, s: &Settings, name: &str, fps: Fps, global: bool) -> Res<Self> {
        let (w, h) = s.size(q.width, q.height);
        let shape = s.shape(w, h, name);
        unsafe {
            let e = avcodec_find_encoder_by_name(cstr(name).as_ptr());
            if e.is_null() {
                return Err("not included".into());
            }
            let v = CodecCtx(avcodec_alloc_context3(e));
            let c = &mut *v.0;
            (c.width, c.height) = (w as i32, h as i32);
            c.pix_fmt = pixel_format(&shape);
            c.framerate = AVRational { num: fps.num as i32, den: fps.den as i32 };
            c.time_base = AVRational { num: fps.den as i32, den: fps.num as i32 };
            c.sample_aspect_ratio = AVRational { num: 1, den: 1 };
            c.gop_size = if s.vc == Vc::Ffv1 { 1 } else { (fps.val() * 2.0).round() as i32 };
            c.color_range = AVCOL_RANGE_MPEG;
            (c.colorspace, c.color_primaries, c.color_trc) = match s.hdr {
                None => (AVCOL_SPC_BT709, AVCOL_PRI_BT709, AVCOL_TRC_BT709),
                Some(Hdr::Hlg) => (AVCOL_SPC_BT2020_NCL, AVCOL_PRI_BT2020, AVCOL_TRC_ARIB_STD_B67),
                Some(Hdr::Pq) => (AVCOL_SPC_BT2020_NCL, AVCOL_PRI_BT2020, AVCOL_TRC_SMPTE2084),
            };
            if shape.sub == [2, 2] {
                c.chroma_sample_location = AVCHROMA_LOC_LEFT;
            }
            if global {
                c.flags |= AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
            c.thread_count = 0;
            if s.vc == Vc::Hevc && s.ext != "mkv" {
                c.codec_tag = u32::from_le_bytes(*b"hvc1");
            }
            let mut gif = None;
            if s.vc == Vc::Gif {
                c.pix_fmt = AV_PIX_FMT_PAL8;
                (c.color_range, c.colorspace) = (AVCOL_RANGE_JPEG, AVCOL_SPC_RGB);
                gif = Some(Palette::new(w, h, fps)?);
            }
            let mut d = Dict(null_mut());
            for (k, v) in s.options(name) {
                d.set(k, &v);
            }
            check(avcodec_open2(v.0, e, &mut d.0), "did not start")?;
            Ok(Coder { c: v, shape, gif, frames: vec![], n: 0 })
        }
    }
    /// A picture buffer that the encoder no longer uses.
    fn blank(&mut self) -> Res<Frame> {
        unsafe {
            if let Some(i) = self.frames.iter().position(|f| av_frame_is_writable(f.0) == 1) {
                return Ok(self.frames.swap_remove(i));
            }
            let f = Frame::new();
            ((*f.0).width, (*f.0).height, (*f.0).format) = (self.shape.w as i32, self.shape.h as i32, pixel_format(&self.shape) as i32);
            check(av_frame_get_buffer(f.0, 0), "Out of memory")?;
            Ok(f)
        }
    }
    fn picture(&mut self, bytes: &[u8]) -> Res<Frame> {
        let f = self.blank()?;
        let mut from = 0;
        for (i, (rows, width, step)) in self.shape.planes().into_iter().enumerate() {
            let to = f.get().linesize[i] as usize;
            for y in 0..rows {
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
        Ok(f)
    }
}
fn pixel_format(s: &Shape) -> AVPixelFormat {
    match (s.kind, s.bits, s.sub, s.alpha) {
        (Planes::Rgba, 16, ..) => AV_PIX_FMT_RGBA64BE,
        (Planes::Rgba, ..) => AV_PIX_FMT_RGBA,
        (Planes::Paired, 8, ..) => AV_PIX_FMT_NV12,
        (Planes::Paired, ..) => AV_PIX_FMT_P010LE,
        (_, 8, ..) => AV_PIX_FMT_YUV420P,
        (_, _, [1, 1], true) => AV_PIX_FMT_YUVA444P10LE,
        (_, _, [1, 1], false) => AV_PIX_FMT_YUV444P10LE,
        (_, _, [2, 1], _) => AV_PIX_FMT_YUV422P10LE,
        _ => AV_PIX_FMT_YUV420P10LE,
    }
}
struct Palette {
    graph: *mut AVFilterGraph,
    src: *mut AVFilterContext,
    sink: *mut AVFilterContext,
}
impl Drop for Palette {
    fn drop(&mut self) {
        unsafe { avfilter_graph_free(&mut self.graph) }
    }
}
impl Palette {
    fn new(w: u32, h: u32, fps: Fps) -> Res<Self> {
        const BAD: &str = "The colors of the GIF could not be prepared";
        unsafe {
            let mut p = Palette { graph: avfilter_graph_alloc(), src: null_mut(), sink: null_mut() };
            let args = format!("video_size={w}x{h}:pix_fmt=rgba:time_base={}/{}:pixel_aspect=1/1", fps.den, fps.num);
            let f = |n: &std::ffi::CStr| avfilter_get_by_name(n.as_ptr());
            check(avfilter_graph_create_filter(&mut p.src, f(c"buffer"), c"in".as_ptr(), cstr(&args).as_ptr(), null_mut(), p.graph), BAD)?;
            check(avfilter_graph_create_filter(&mut p.sink, f(c"buffersink"), c"out".as_ptr(), null(), null_mut(), p.graph), BAD)?;
            let (mut i, mut o) = (avfilter_inout_alloc(), avfilter_inout_alloc());
            ((*o).name, (*o).filter_ctx, (*o).pad_idx, (*o).next) = (av_strdup(c"in".as_ptr()), p.src, 0, null_mut());
            ((*i).name, (*i).filter_ctx, (*i).pad_idx, (*i).next) = (av_strdup(c"out".as_ptr()), p.sink, 0, null_mut());
            let chain = c"[in]split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle[out]";
            let r = avfilter_graph_parse_ptr(p.graph, chain.as_ptr(), &mut i, &mut o, null_mut());
            avfilter_inout_free(&mut i);
            avfilter_inout_free(&mut o);
            check(r, BAD)?;
            check(avfilter_graph_config(p.graph, null_mut()), BAD)?;
            Ok(p)
        }
    }
    fn put(&self, f: *mut AVFrame) -> Res<()> {
        unsafe {
            check(av_buffersrc_add_frame_flags(self.src, f, AV_BUFFERSRC_FLAG_KEEP_REF as i32), "The GIF could not be made").map(|_| ())
        }
    }
    fn get(&self) -> Option<Frame> {
        let f = Frame::new();
        (unsafe { av_buffersink_get_frame(self.sink, f.0) } >= 0).then_some(f)
    }
}

/// A finished file on its way.
struct Writer {
    v: Option<Coder>,
    a: Option<CodecCtx>,
    f: File,
    pkt: *mut AVPacket,
    sound: Sound,
    sent: i64,
}
unsafe impl Send for Writer {}
impl Drop for Writer {
    fn drop(&mut self) {
        unsafe { av_packet_free(&mut self.pkt) }
    }
}
impl Writer {
    fn open(q: &Sequence, s: &Settings, name: &str, path: &str, fps: Fps, sound: Sound) -> Result<Self, Fail> {
        let kind = match s.ext.as_str() {
            "mkv" => "matroska",
            e => e,
        };
        unsafe {
            let mut fc = null_mut();
            check(avformat_alloc_output_context2(&mut fc, null(), cstr(kind).as_ptr(), cstr(path).as_ptr()), "Could not make the file")
                .map_err(other)?;
            let f = File(fc);
            let global = (*(*f.0).oformat).flags & AVFMT_GLOBALHEADER as i32 != 0;
            let v = if s.vc == Vc::None { None } else { Some(Coder::open(q, s, name, fps, global).map_err(Fail::Encoder)?) };
            let a = if s.ac == Ac::None { None } else { Some(sound_coder(s, global).map_err(other)?) };
            for x in v.iter().map(|v| &v.c).chain(&a) {
                let st = avformat_new_stream(f.0, null());
                check(avcodec_parameters_from_context((*st).codecpar, x.0), "Could not make the file").map_err(other)?;
                (*st).time_base = (*x.0).time_base;
                if (*x.0).framerate.num > 0 {
                    (*st).avg_frame_rate = (*x.0).framerate;
                }
            }
            check(avio_open(&mut (*f.0).pb, cstr(path).as_ptr(), AVIO_FLAG_WRITE as i32), "The file could not be made there")
                .map_err(other)?;
            let mut o = Dict(null_mut());
            if matches!(kind, "mp4" | "mov") {
                o.set("movflags", "+faststart");
            }
            check(avformat_write_header(f.0, &mut o.0), "Could not write the file").map_err(other)?;
            Ok(Self { v, a, f, pkt: av_packet_alloc(), sound, sent: 0 })
        }
    }
    fn picture(&mut self, bytes: &[u8]) -> Result<(), Fail> {
        let v = self.v.as_mut().unwrap();
        let f = v.picture(bytes).map_err(other)?;
        if let Some(g) = &v.gif {
            g.put(f.0).map_err(other)?;
        } else {
            self.send(true, f.0).map_err(Fail::Encoder)?;
        }
        self.v.as_mut().unwrap().frames.push(f);
        Ok(())
    }
    fn send(&mut self, picture: bool, f: *mut AVFrame) -> Res<()> {
        let c = if picture { self.v.as_ref().unwrap().c.0 } else { self.a.as_ref().unwrap().0 };
        let i = (!picture && self.v.is_some()) as i32;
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
    fn sound(&mut self, to: i64, last: bool) -> Res<()> {
        let Some(a) = &self.a else { return Ok(()) };
        let (fmt, size) = unsafe { ((*a.0).sample_fmt, (*a.0).frame_size) };
        // The encoder takes pieces of one size. Only the last one may be shorter.
        let n = if size > 0 { size as usize } else { 1024 };
        let mut b = vec![0f32; n * 2];
        while self.sent + n as i64 <= to || (last && self.sent < to) {
            self.sound.take(self.sent, &mut b);
            if let Some(e) = crate::plugs::lost() {
                return Err(e);
            }
            let n = ((to - self.sent) as usize).min(n);
            let f = Frame::new();
            unsafe {
                let g = &mut *f.0;
                (g.nb_samples, g.format, g.sample_rate, g.pts) = (n as i32, fmt as i32, RATE, self.sent);
                av_channel_layout_default(&mut g.ch_layout, 2);
                check(av_frame_get_buffer(f.0, 0), "Out of memory")?;
                let v = b[..n * 2].iter().map(|v| v.clamp(-1.0, 1.0));
                match fmt {
                    AV_SAMPLE_FMT_FLTP => {
                        for (i, v) in v.enumerate() {
                            *(g.data[i % 2] as *mut f32).add(i / 2) = v;
                        }
                    }
                    AV_SAMPLE_FMT_FLT => v.enumerate().for_each(|(i, v)| *(g.data[0] as *mut f32).add(i) = v),
                    // 24 bits at the upper end
                    AV_SAMPLE_FMT_S32 => {
                        v.enumerate().for_each(|(i, v)| *(g.data[0] as *mut i32).add(i) = ((v as f64 * 8388607.0).round() as i32) << 8)
                    }
                    _ => return Err("The sound encoder wants an unknown format".into()),
                }
            }
            self.send(false, f.0)?;
            self.sent += n as i64;
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<(), Fail> {
        if let Some(v) = &self.v {
            if let Some(g) = &v.gif {
                g.put(null_mut()).map_err(other)?;
                let l: Vec<Frame> = std::iter::from_fn(|| g.get()).collect();
                for f in l {
                    self.send(true, f.0).map_err(other)?;
                }
            }
            self.send(true, null_mut()).map_err(Fail::Encoder)?;
        }
        if self.a.is_some() {
            self.send(false, null_mut()).map_err(other)?;
        }
        unsafe {
            check(av_write_trailer(self.f.0), "The file could not be finished").map_err(other)?;
            check(avio_closep(&mut (*self.f.0).pb), "The file could not be finished").map_err(other)?;
        }
        Ok(())
    }
}
fn sound_coder(s: &Settings, global: bool) -> Res<CodecCtx> {
    let (name, fmt, rate) = match s.ac {
        Ac::Pcm => (c"pcm_s24le", AV_SAMPLE_FMT_S32, 0.0),
        Ac::Opus => (c"libopus", AV_SAMPLE_FMT_FLT, s.akbps.min(320.0)),
        Ac::Mp3 => (c"libmp3lame", AV_SAMPLE_FMT_FLTP, s.akbps),
        Ac::Flac => (c"flac", AV_SAMPLE_FMT_S32, 0.0),
        _ => (c"aac", AV_SAMPLE_FMT_FLTP, s.akbps),
    };
    unsafe {
        let e = avcodec_find_encoder_by_name(name.as_ptr());
        if e.is_null() {
            return Err("The sound encoder is missing".into());
        }
        let a = CodecCtx(avcodec_alloc_context3(e));
        let c = &mut *a.0;
        (c.sample_rate, c.sample_fmt, c.bit_rate) = (RATE, fmt, (rate * 1000.0) as i64);
        if fmt == AV_SAMPLE_FMT_S32 {
            c.bits_per_raw_sample = 24;
        }
        av_channel_layout_default(&mut c.ch_layout, 2);
        c.time_base = AVRational { num: 1, den: RATE };
        if global {
            c.flags |= AV_CODEC_FLAG_GLOBAL_HEADER as i32;
        }
        check(avcodec_open2(a.0, e, null_mut()), "The sound encoder did not start")?;
        Ok(a)
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt(
    progs: &Arc<Programs>,
    o: &Order,
    q: &Arc<Sequence>,
    s: &Settings,
    part: &str,
    job: &Job,
    name: &str,
    sound: Sound,
) -> Result<Report, Fail> {
    let started = Instant::now();
    let fps = s.fps.unwrap_or(q.fps);
    let (rate, into) = (q.fps.val(), fps.val());
    let total = (((o.to - o.from) as f64 / rate * into).round() as i64).max(1);
    let len = sound.len;
    let mut report = Report { encoder: name.into(), ..Default::default() };
    if s.vc == Vc::None {
        let mut w = Writer::open(q, s, name, part, fps, sound)?;
        job.total.store(len, Relaxed);
        while w.sent < len {
            if job.cancel.load(Relaxed) {
                return Err(other(CANCELED.into()));
            }
            let to = (w.sent + RATE as i64).min(len);
            w.sound(to, to == len).map_err(other)?;
            job.done.store(w.sent, Relaxed);
            if to < len && w.sent < to - 4096 {
                break;
            }
        }
        w.sound(len, true).map_err(other)?;
        w.finish()?;
        report.lufs = w.sound.heard.integrated();
        return Ok(report);
    }
    job.total.store(total, Relaxed);
    let (w, h) = s.size(q.width, q.height);
    let shape = s.shape(w, h, name);
    let mut out = if s.images() { None } else { Some(Writer::open(q, s, name, part, fps, sound)?) };
    let bg = crate::paint::rgb(&q.bg).map(|v| v as f64 / 255.0);
    let tone = Tone {
        bg: if q.hdr { sdr_to_hlg(bg) } else { bg }.map(|v| v as f32),
        map: match (q.hdr, s.hdr) {
            (false, _) => 0,
            (_, None) => 1,
            (_, Some(Hdr::Hlg)) => 2,
            (_, Some(Hdr::Pq)) => 3,
        },
    };
    let gpu = progs.gpu.clone();
    let stop = AtomicBool::new(false);
    let halt = || stop.load(Relaxed) || job.cancel.load(Relaxed);
    let (dt, dr) = bounded(3);
    let (pt, pr) = bounded::<Packed>(3);
    let (bt, br) = bounded(4);
    let back = bt.clone();
    let ms = |s: f64| s * 1e3 / total as f64;
    let frame_of = |n: i64| (o.from + (n as f64 * rate / into + 1e-6).floor() as i64).min(o.to - 1);

    std::thread::scope(|sc| {
        let halt = &halt;
        let decode = sc.spawn(move || -> Res<ReadStats> {
            crate::films::for_export();
            let mut feed = Feeder::new(24);
            let opts = FeedOpts { hw: o.hw, ..Default::default() };
            for n in 0..total {
                while job.hold.load(Relaxed) && !halt() {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                if halt() {
                    break;
                }
                let f = frame_of(n);
                let get = feed.get(&o.project.needs(q, f, Which::All), &opts);
                if let Some((m, e)) = feed.errors.iter().next() {
                    let name = o.project.media.get(m).map_or("a file", |m| &m.name);
                    return Err(format!("Could not read {name} at {}: {e}", crate::time::timecode(f, q.fps)));
                }
                if dt.send((f, get)).is_err() {
                    break;
                }
            }
            Ok(feed.stats())
        });
        let draw = sc.spawn(move || -> Res<f64> {
            crate::films::for_export();
            let mut c = Compositor::new(progs.clone());
            let mut k = Packer::new(gpu, shape, tone, !ON_PROCESSOR.load(Relaxed));
            for _ in 0..4 {
                _ = bt.send(k.buffer());
            }
            drop(bt);
            let opt = Opts { no_captions: !s.captions, hq: s.effort != Effort::Fast, ..Default::default() };
            let (mut busy, mut n) = (0.0, 0);
            while let Ok((f, get)) = dr.recv() {
                let Ok(buf) = br.recv() else { break };
                let start = Instant::now();
                let pic = c.frame(&o.project, q, f, w, h, &get, &opt, Which::All);
                c.submit();
                if let Some(e) = c.trouble.take() {
                    return Err(e);
                }
                let x = k.pack(&pic.tex, buf, n < 3 || n % 250 == 0);
                n += 1;
                busy += start.elapsed().as_secs_f64();
                if pt.send(x).is_err() {
                    break;
                }
            }
            Ok(busy)
        });
        let (mut busy, mut n) = (0.0, 0);
        let res = (|| {
            while let Ok(x) = pr.recv() {
                if job.cancel.load(Relaxed) {
                    return Err(other(CANCELED.into()));
                }
                let (r, buf) = x
                    .with(|b| {
                        let t = Instant::now();
                        let r = match &mut out {
                            Some(w) => w.picture(b),
                            None => {
                                let stem = o.out.strip_suffix(".png").unwrap_or(&o.out);
                                crate::frames::png_deep(&format!("{stem}_{n:06}.png"), w, h, b, shape.bits == 16).map_err(other)
                            }
                        };
                        busy += t.elapsed().as_secs_f64();
                        r
                    })
                    .map_err(|e| if e == WRONG { Fail::Packing } else { other(e) })?;
                r?;
                _ = back.send(buf);
                n += 1;
                if let Some(w) = &mut out {
                    let to = if n == total { len } else { ((n as f64 / into * RATE as f64) as i64).min(len) };
                    w.sound(to, n == total).map_err(other)?;
                }
                job.done.store(n, Relaxed);
            }
            Ok(())
        })();
        if res.is_err() {
            stop.store(true, Relaxed);
        }
        drop((pr, back));
        let bad = |_| other("The export stopped because of a mistake in the app".into());
        let d = decode.join().map_err(bad)?;
        let g = draw.join().map_err(bad)?;
        res?;
        let st = d.map_err(other)?;
        let g = g.map_err(other)?;
        if job.cancel.load(Relaxed) {
            return Err(other(CANCELED.into()));
        }
        if let Some(w) = &mut out {
            w.finish()?;
            report.lufs = w.sound.heard.integrated();
        }
        Ok(Report {
            frames: n,
            seconds: started.elapsed().as_secs_f64(),
            decode: ms(st.decode),
            copy: ms(st.copy),
            draw: ms(g),
            encode: ms(busy),
            ..report
        })
    })
}
