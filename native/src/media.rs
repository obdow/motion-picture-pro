//! Reading media with FFmpeg's libraries, inside this process.
//! Video is decoded by the graphics chip where possible, and by the processor where not.
use crate::model::{ColorInfo, Fps, Media, MediaKind, uid};
use rusty_ffmpeg::ffi::*;
use std::ffi::{CStr, CString};
use std::ptr::{null, null_mut};
use std::sync::Arc;

pub type Res<T> = Result<T, String>;
pub const RATE: i32 = 48000;
pub const RGBA: AVPixelFormat = AV_PIX_FMT_RGBA;
pub const YUV444: AVPixelFormat = AV_PIX_FMT_YUV444P;
pub const EAGAIN_: i32 = -(EAGAIN as i32);
const NOPTS: i64 = i64::MIN;

pub fn err(code: i32) -> String {
    let mut b = [0 as std::ffi::c_char; 256];
    unsafe {
        av_strerror(code, b.as_mut_ptr(), b.len());
        CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned()
    }
}
pub fn check(code: i32, what: &str) -> Res<i32> {
    if code < 0 { Err(format!("{what}: {}", err(code))) } else { Ok(code) }
}
pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
fn text(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() } }
}
pub fn q(r: AVRational) -> f64 {
    if r.den == 0 { 0.0 } else { r.num as f64 / r.den as f64 }
}
pub fn quiet() {
    unsafe { av_log_set_level(if std::env::var_os("MPP_LOG").is_some() { 40 } else { 8 }) }
}

/// A decoded picture or piece of sound. Holds a reference to FFmpeg's buffers, so nothing is copied.
pub struct Frame(pub *mut AVFrame);
unsafe impl Send for Frame {}
unsafe impl Sync for Frame {} // only read after it has been made
impl Frame {
    pub fn new() -> Self {
        Self(unsafe { av_frame_alloc() })
    }
    pub fn get(&self) -> &AVFrame {
        unsafe { &*self.0 }
    }
    pub fn width(&self) -> u32 {
        self.get().width as u32
    }
    pub fn height(&self) -> u32 {
        self.get().height as u32
    }
    fn rotation(&self) -> u32 {
        unsafe {
            let d = av_frame_get_side_data(self.0, AV_FRAME_DATA_DISPLAYMATRIX);
            if d.is_null() { 0 } else { turned((*d).data) }
        }
    }
    /// The bytes of one plane, with the distance between rows.
    pub fn plane(&self, i: usize, rows: u32) -> Option<(&[u8], u32)> {
        let (d, l) = (self.get().data[i], self.get().linesize[i]);
        if d.is_null() || l <= 0 {
            return None;
        }
        Some((unsafe { std::slice::from_raw_parts(d, l as usize * rows as usize) }, l as u32))
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { av_frame_free(&mut self.0) }
    }
}
struct Packet(*mut AVPacket);
impl Drop for Packet {
    fn drop(&mut self) {
        unsafe { av_packet_free(&mut self.0) }
    }
}
struct Input(*mut AVFormatContext);
unsafe impl Send for Input {}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe { avformat_close_input(&mut self.0) }
    }
}
impl Input {
    /// Reads the whole file to find its length. For recordings that were cut off.
    fn count_seconds(&self) -> f64 {
        let p = Packet(unsafe { av_packet_alloc() });
        let mut end = 0f64;
        unsafe {
            while av_read_frame(self.0, p.0) >= 0 {
                let s = &**(*self.0).streams.add((*p.0).stream_index as usize);
                if (*p.0).pts != NOPTS {
                    let first = if s.start_time == NOPTS { 0 } else { s.start_time };
                    end = end.max(((*p.0).pts - first + (*p.0).duration.max(0)) as f64 * q(s.time_base));
                }
                av_packet_unref(p.0);
            }
        }
        end
    }
    fn open(path: &str) -> Res<Self> {
        let mut p = null_mut();
        unsafe {
            check(avformat_open_input(&mut p, cstr(path).as_ptr(), null(), null_mut()), "Could not open the file")?;
            let me = Self(p);
            check(avformat_find_stream_info(p, null_mut()), "Could not read the file")?;
            Ok(me)
        }
    }
    fn best(&self, kind: AVMediaType) -> Option<(usize, &AVStream)> {
        let i = unsafe { av_find_best_stream(self.0, kind, -1, -1, null_mut(), 0) };
        if i < 0 {
            return None;
        }
        let s = unsafe { &**(*self.0).streams.add(i as usize) };
        (s.disposition & AV_DISPOSITION_ATTACHED_PIC as i32 == 0).then_some((i as usize, s))
    }
    /// The sound tracks of the file, in order.
    fn sounds(&self) -> impl Iterator<Item = (usize, &AVStream)> {
        let n = unsafe { (*self.0).nb_streams as usize };
        (0..n)
            .map(|i| (i, unsafe { &**(*self.0).streams.add(i) }))
            .filter(|(_, s)| unsafe { (*s.codecpar).codec_type == AVMEDIA_TYPE_AUDIO })
    }
    /// Only hand out packets of one stream, so that the others are not read into memory.
    fn only(&self, keep: usize) {
        unsafe {
            for i in 0..(*self.0).nb_streams as usize {
                if i != keep {
                    (**(*self.0).streams.add(i)).discard = AVDISCARD_ALL;
                }
            }
        }
    }
}
struct Codec(*mut AVCodecContext);
unsafe impl Send for Codec {}
impl Drop for Codec {
    fn drop(&mut self) {
        unsafe { avcodec_free_context(&mut self.0) }
    }
}

fn rotation(s: &AVStream) -> u32 {
    unsafe {
        let p = &*s.codecpar;
        let d = av_packet_side_data_get(p.coded_side_data, p.nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
        if d.is_null() { 0 } else { turned((*d).data) }
    }
}
/// Degrees clockwise.
unsafe fn turned(matrix: *const u8) -> u32 {
    let r = unsafe { av_display_rotation_get(matrix as *const i32) };
    if r.is_nan() { 0 } else { ((-r / 90.0).round() as i64 * 90).rem_euclid(360) as u32 }
}

const PICTURES: [AVCodecID; 14] = [
    AV_CODEC_ID_PNG,
    AV_CODEC_ID_MJPEG,
    AV_CODEC_ID_WEBP,
    AV_CODEC_ID_BMP,
    AV_CODEC_ID_TIFF,
    AV_CODEC_ID_GIF,
    AV_CODEC_ID_HEVC,
    AV_CODEC_ID_AV1,
    AV_CODEC_ID_PSD,
    AV_CODEC_ID_EXR,
    AV_CODEC_ID_DPX,
    AV_CODEC_ID_TARGA,
    AV_CODEC_ID_RADIANCE_HDR,
    AV_CODEC_ID_JPEG2000,
];
/// Everything the app wants to know about a file.
pub fn probe(path: &str) -> Res<Media> {
    let f = Input::open(path)?;
    let v = f.best(AVMEDIA_TYPE_VIDEO);
    let a = f.sounds().next();
    if v.is_none() && a.is_none() {
        return Err("There is no picture or sound in this file".into());
    }
    let word = |p: *const std::ffi::c_char| if p.is_null() { String::new() } else { text(p) };
    let known = |s: String, d: &str| if s.is_empty() || s == "unknown" || s == "reserved" { d.to_string() } else { s };
    let c = unsafe { &*f.0 };
    let second = AV_TIME_BASE as f64;
    let stat = std::fs::metadata(path).ok();
    let mut m = Media {
        id: uid(),
        path: path.into(),
        name: std::path::Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy().into_owned()),
        kind: if v.is_some() { MediaKind::Video } else { MediaKind::Audio },
        duration: c.duration.max(0) as f64 / second,
        container: word(unsafe { (*c.iformat).name }),
        start_time: if c.start_time == NOPTS { 0.0 } else { (c.start_time as f64 / second).max(0.0) },
        size: stat.as_ref().map_or(0.0, |s| s.len() as f64),
        mtime: stat.and_then(|s| s.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64),
        has_audio: a.is_some(),
        audio_streams: f.sounds().count() as f64,
        ..Default::default()
    };
    if let Some((_, s)) = a {
        let p = unsafe { &*s.codecpar };
        m.audio_codec = word(unsafe { avcodec_get_name(p.codec_id) });
        m.channels = p.ch_layout.nb_channels as f64;
    }
    if let Some((_, s)) = v {
        let p = unsafe { &*s.codecpar };
        let sar = if s.sample_aspect_ratio.num > 0 { s.sample_aspect_ratio } else { p.sample_aspect_ratio };
        let sar = if sar.num > 0 && sar.den > 0 { q(sar) } else { 1.0 };
        (m.width, m.height) = ((p.width as f64 * sar).round(), p.height as f64);
        let rot = rotation(s);
        m.rotation = rot as f64;
        if rot % 180 == 90 {
            std::mem::swap(&mut m.width, &mut m.height);
        }
        let real = s.r_frame_rate;
        let r = if s.avg_frame_rate.num > 0 { s.avg_frame_rate } else { real };
        if r.num > 0 && r.den > 0 {
            m.fps = tidy(r);
            m.vfr = real.num > 0 && (q(r) - q(real)).abs() / q(real) > 0.02;
        }
        m.codec = word(unsafe { avcodec_get_name(p.codec_id) });
        m.pix_fmt = word(unsafe { av_get_pix_fmt_name(p.format as _) });
        let d = unsafe { av_pix_fmt_desc_get(p.format as _) };
        let flag = |b: u32| !d.is_null() && unsafe { (*d).flags } & b as u64 != 0;
        m.bit_depth = if d.is_null() { 8.0 } else { unsafe { (*d).comp[0].depth as f64 } };
        let tagged = unsafe { !av_dict_get(s.metadata, c"alpha_mode".as_ptr(), null(), 0).is_null() };
        m.has_alpha = flag(AV_PIX_FMT_FLAG_ALPHA) || flag(AV_PIX_FMT_FLAG_PAL) || tagged;
        let rgb = flag(AV_PIX_FMT_FLAG_RGB) || flag(AV_PIX_FMT_FLAG_PAL);
        let hd = m.height >= 720.0 || m.width >= 1280.0;
        m.color = ColorInfo {
            trc: known(word(unsafe { av_color_transfer_name(p.color_trc) }), "bt709"),
            prim: known(word(unsafe { av_color_primaries_name(p.color_primaries) }), "bt709"),
            matrix: if rgb {
                "bt709".into()
            } else {
                known(word(unsafe { av_color_space_name(p.color_space) }), if hd { "bt709" } else { "smpte170m" })
            },
            range: if p.color_range == AVCOL_RANGE_JPEG && !rgb { "pc" } else { "tv" }.into(),
        };
        let still = m.container.contains("_pipe") || m.container.contains("image2");
        let single = a.is_none() && (still || (PICTURES.contains(&p.codec_id) && s.nb_frames <= 1 && m.duration < 0.2));
        if single && !(p.codec_id == AV_CODEC_ID_GIF && m.duration > 0.1) {
            m.kind = MediaKind::Image;
            m.duration = 0.0;
            // Photos keep their rotation inside the picture.
            if let Ok(mut r) = VideoReader::open(path, false)
                && let Ok(g) = r.got(0.0, false)
                && g.rotation % 180 == 90
                && rot % 180 == 0
            {
                std::mem::swap(&mut m.width, &mut m.height);
                m.rotation = g.rotation as f64;
            }
            return Ok(m);
        }
    }
    if m.duration <= 0.0 {
        m.duration = f.count_seconds();
    }
    if m.duration <= 0.0 {
        return Err("The length of this file is unknown".into());
    }
    Ok(m)
}
/// Phones and screen recorders report rates such as 29.97003 or 59.94. Snap to the standard rate that is meant.
fn tidy(r: AVRational) -> Fps {
    let v = q(r);
    for (num, den) in
        [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (48, 1), (50, 1), (60000, 1001), (60, 1), (100, 1), (120, 1)]
    {
        if (v - num as f64 / den as f64).abs() < 0.004 {
            return Fps { num, den };
        }
    }
    if v > 240.0 || v < 1.0 {
        return Fps { num: 30, den: 1 };
    }
    Fps { num: (v * 1000.0).round() as u32, den: 1000 }
}

/// What the picture's numbers mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub full_range: bool,
    /// Weights of red and blue in brightness.
    pub k: [f32; 2],
    /// 0 standard, 1 HLG, 2 PQ
    pub hdr: u32,
}

/// Which decoders to try on the graphics chip, best first.
fn hw_kinds() -> &'static [AVHWDeviceType] {
    if cfg!(windows) { &[AV_HWDEVICE_TYPE_D3D11VA, AV_HWDEVICE_TYPE_D3D12VA] } else { &[AV_HWDEVICE_TYPE_VAAPI] }
}
unsafe extern "C" fn pick_hw(c: *mut AVCodecContext, l: *const AVPixelFormat) -> AVPixelFormat {
    unsafe {
        let want = (*c).opaque as usize as i64 as AVPixelFormat;
        let mut i = 0;
        while *l.add(i) != AV_PIX_FMT_NONE {
            if *l.add(i) == want {
                return want;
            }
            i += 1;
        }
        avcodec_default_get_format(c, l) // the processor takes over
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct ReadStats {
    pub decode: f64,
    /// Moving pictures from the graphics chip's memory to the app's.
    pub copy: f64,
    pub frames: u64,
}

/// Decodes one video stream and finds the frame for any moment in it.
pub struct VideoReader {
    codec: Codec,
    input: Input,
    stream: usize,
    tb: f64,
    start: i64,
    frame_time: f64,
    pub rotation: u32,
    pub color: Color,
    cur: Option<(f64, Frame)>,
    next: Option<(f64, Frame)>,
    /// The picture handed out last, so that asking again costs nothing.
    last: Option<(f64, Arc<Frame>)>,
    /// The same for the picture after it.
    ahead: Option<(f64, Arc<Frame>)>,
    pkt: Packet,
    eof: bool,
    draining: bool,
    hw: Option<AVPixelFormat>,
    pub stats: ReadStats,
}
unsafe impl Send for VideoReader {}

impl VideoReader {
    /// `hw` false always uses the processor.
    pub fn open(path: &str, hw: bool) -> Res<Self> {
        if hw {
            for k in hw_kinds() {
                if let Ok(mut r) = Self::open_with(path, Some(*k)) {
                    // Opening nearly always works. Only a decoded picture shows that the chip knows this format.
                    if r.advance().is_ok() && r.next.is_some() && r.hw_used() {
                        return Ok(r);
                    }
                }
            }
        }
        Self::open_with(path, None)
    }
    fn open_with(path: &str, kind: Option<AVHWDeviceType>) -> Res<Self> {
        let input = Input::open(path)?;
        let (stream, tb, start, frame_time, rot, codec, color, hw);
        {
            let (i, s) = input.best(AVMEDIA_TYPE_VIDEO).ok_or("There is no picture in this file")?;
            let p = unsafe { &*s.codecpar };
            let dec = unsafe { avcodec_find_decoder(p.codec_id) };
            // AV1 has a software decoder that knows nothing about graphics chips, and another that knows nothing else.
            let dec = if kind.is_some() && p.codec_id == AV_CODEC_ID_AV1 {
                unsafe { avcodec_find_decoder_by_name(c"av1".as_ptr()) }
            } else {
                dec
            };
            if dec.is_null() {
                return Err(format!("There is no decoder for {}", text(unsafe { avcodec_get_name(p.codec_id) })));
            }
            let c = Codec(unsafe { avcodec_alloc_context3(dec) });
            let mut fmt = None;
            unsafe {
                check(avcodec_parameters_to_context(c.0, s.codecpar), "Could not set up the decoder")?;
                (*c.0).pkt_timebase = s.time_base;
                if let Some(kind) = kind {
                    let mut n = 0;
                    loop {
                        let h = avcodec_get_hw_config(dec, n);
                        if h.is_null() {
                            return Err("Not supported by the graphics chip".into());
                        }
                        if (*h).device_type == kind && (*h).methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0 {
                            fmt = Some((*h).pix_fmt);
                            break;
                        }
                        n += 1;
                    }
                    let mut dev = null_mut();
                    check(av_hwdevice_ctx_create(&mut dev, kind, null(), null_mut(), 0), "No decoder on the graphics chip")?;
                    (*c.0).hw_device_ctx = dev;
                    (*c.0).opaque = fmt.unwrap() as i64 as usize as *mut _;
                    (*c.0).get_format = Some(pick_hw);
                    (*c.0).extra_hw_frames = 4;
                } else {
                    (*c.0).thread_count = 0;
                    (*c.0).thread_type = (FF_THREAD_FRAME | FF_THREAD_SLICE) as i32;
                }
                check(avcodec_open2(c.0, dec, null_mut()), "Could not start the decoder")?;
            }
            stream = i;
            tb = q(s.time_base);
            start = if s.start_time == NOPTS { 0 } else { s.start_time };
            let r = if s.avg_frame_rate.num > 0 { q(s.avg_frame_rate) } else { 30.0 };
            frame_time = 1.0 / r.clamp(1.0, 1000.0);
            rot = rotation(s);
            codec = c;
            hw = fmt;
            // Small videos without a note about their colors are usually old. Studio formats never are.
            let studio =
                matches!(p.codec_id, AV_CODEC_ID_PRORES | AV_CODEC_ID_DNXHD | AV_CODEC_ID_CFHD | AV_CODEC_ID_FFV1 | AV_CODEC_ID_QTRLE);
            color = Color {
                full_range: p.color_range == AVCOL_RANGE_JPEG,
                k: match p.color_space {
                    AVCOL_SPC_BT2020_NCL | AVCOL_SPC_BT2020_CL => [0.2627, 0.0593],
                    AVCOL_SPC_SMPTE170M | AVCOL_SPC_BT470BG => [0.299, 0.114],
                    AVCOL_SPC_UNSPECIFIED if p.height < 720 && p.width < 1280 && !studio => [0.299, 0.114],
                    _ => [0.2126, 0.0722],
                },
                hdr: match p.color_trc {
                    AVCOL_TRC_ARIB_STD_B67 => 1,
                    AVCOL_TRC_SMPTE2084 => 2,
                    _ => 0,
                },
            };
        }
        input.only(stream);
        Ok(Self {
            codec,
            input,
            stream,
            tb,
            start,
            frame_time,
            rotation: rot,
            color,
            cur: None,
            next: None,
            last: None,
            ahead: None,
            pkt: Packet(unsafe { av_packet_alloc() }),
            eof: false,
            draining: false,
            hw,
            stats: ReadStats::default(),
        })
    }
    fn hw_used(&self) -> bool {
        let f = self.next.as_ref().or(self.cur.as_ref());
        self.hw.is_some_and(|h| f.is_some_and(|f| f.1.get().format == h as i32))
    }
    /// Who decodes, in words.
    pub fn how(&self) -> &'static str {
        if self.hw_used() { "graphics chip" } else { "processor" }
    }
    /// Moves on by one decoded frame.
    fn advance(&mut self) -> Res<()> {
        let t = std::time::Instant::now();
        self.cur = self.next.take().or(self.cur.take());
        let r = self.pull();
        self.stats.decode += t.elapsed().as_secs_f64();
        self.next = r?;
        self.stats.frames += self.next.is_some() as u64;
        Ok(())
    }
    fn pull(&mut self) -> Res<Option<(f64, Frame)>> {
        let mut bad = 0;
        while !self.eof {
            unsafe {
                let f = Frame::new();
                let r = avcodec_receive_frame(self.codec.0, f.0);
                if r >= 0 {
                    let g = f.get();
                    let ts = if g.best_effort_timestamp != NOPTS { g.best_effort_timestamp } else { g.pts };
                    let t = if ts == NOPTS {
                        self.cur.as_ref().map_or(0.0, |c| c.0 + self.frame_time)
                    } else {
                        (ts - self.start) as f64 * self.tb
                    };
                    return Ok(Some((t, f)));
                }
                if r == AVERROR_EOF {
                    self.eof = true;
                    break;
                }
                if r != EAGAIN_ {
                    bad += 1;
                    if bad > 50 {
                        return Err(format!("This video could not be decoded: {}", err(r)));
                    }
                }
                if self.draining {
                    self.eof = true;
                    break;
                }
                loop {
                    av_packet_unref(self.pkt.0);
                    if av_read_frame(self.input.0, self.pkt.0) < 0 {
                        self.draining = true;
                        avcodec_send_packet(self.codec.0, null());
                        break;
                    }
                    if (*self.pkt.0).stream_index as usize == self.stream {
                        // One damaged packet is no reason to stop: the decoder continues at the next good one.
                        let r = avcodec_send_packet(self.codec.0, self.pkt.0);
                        if r < 0 && r != EAGAIN_ {
                            bad += 1;
                            if bad > 50 {
                                return Err(format!("This video could not be decoded: {}", err(r)));
                            }
                        }
                        break;
                    }
                }
            }
        }
        Ok(None)
    }
    fn seek(&mut self, t: f64) -> Res<()> {
        let ts = (t.max(0.0) / self.tb) as i64 + self.start;
        unsafe {
            if av_seek_frame(self.input.0, self.stream as i32, ts, AVSEEK_FLAG_BACKWARD as i32) < 0 {
                check(av_seek_frame(self.input.0, self.stream as i32, self.start, AVSEEK_FLAG_BACKWARD as i32), "Could not seek")?;
            }
            avcodec_flush_buffers(self.codec.0);
        }
        (self.cur, self.next, self.eof, self.draining) = (None, None, false, false);
        self.advance()
    }
    /// The nearest picture before `t` that can be shown without decoding others. Quick, for small previews.
    pub fn key(&mut self, t: f64) -> Res<Arc<Frame>> {
        self.seek(t)?;
        let (_, f) = self.next.as_ref().or(self.cur.as_ref()).ok_or("There is no picture at this position")?;
        Ok(Arc::new(usable(f, &self.color)?))
    }
    /// The picture that is on screen at `t` seconds.
    pub fn at(&mut self, t: f64) -> Res<Arc<Frame>> {
        let t = t + (self.frame_time * 0.25).min(0.0015); // files round their times, so a frame may start a little late
        let here = self.cur.as_ref().or(self.next.as_ref()).map(|c| c.0);
        // Reading on is quicker than seeking for short jumps.
        let far = here.is_none_or(|h| t < h || t > h + 1.5);
        if far && !(here.is_some_and(|h| t >= h) && self.eof) {
            self.seek(t)?;
            // Some files land after the requested moment. Then try from further back.
            for back in [2.0, 10.0, f64::MAX] {
                if self.next.as_ref().is_some_and(|n| n.0 <= t) || t < self.frame_time {
                    break;
                }
                self.seek(t - back)?;
            }
        }
        while self.next.as_ref().is_some_and(|n| n.0 <= t) || (self.cur.is_none() && self.next.is_some()) {
            self.advance()?;
        }
        let (ts, f) = self.cur.as_ref().ok_or("There is no picture at this position")?;
        if let Some((l, a)) = &self.last
            && l == ts
        {
            return Ok(a.clone());
        }
        let started = std::time::Instant::now();
        let out = match self.ahead.take() {
            Some((l, a)) if l == *ts => a,
            _ => Arc::new(usable(f, &self.color)?),
        };
        self.stats.copy += started.elapsed().as_secs_f64();
        self.last = Some((*ts, out.clone()));
        Ok(out)
    }
    /// The picture at a moment. With `next`, also the one after it and how much of that to mix in.
    pub fn got(&mut self, t: f64, next: bool) -> Res<crate::compose::Got> {
        let a = self.at(t)?;
        let b = match (&self.cur, &self.next) {
            (Some(c), Some(n)) if next => {
                let mix = ((t - c.0) / (n.0 - c.0).max(1e-6)).clamp(0.0, 1.0);
                Some((self.after()?, mix))
            }
            _ => None,
        };
        // Photos keep their rotation inside the picture.
        let rotation = if self.rotation == 0 { a.rotation() } else { self.rotation };
        Ok(crate::compose::Got { a, b, color: self.color, rotation })
    }
    fn after(&mut self) -> Res<Arc<Frame>> {
        let (ts, f) = self.next.as_ref().ok_or("There is no next picture")?;
        if let Some((l, a)) = &self.ahead
            && l == ts
        {
            return Ok(a.clone());
        }
        let out = Arc::new(usable(f, &self.color)?);
        self.ahead = Some((*ts, out.clone()));
        Ok(out)
    }
}

/// The same picture in another format or size.
pub fn convert(f: &Frame, w: u32, h: u32, to: AVPixelFormat, m: Option<&Color>) -> Res<Frame> {
    let n = Frame::new();
    unsafe {
        let g = f.get();
        ((*n.0).width, (*n.0).height, (*n.0).format) = (w as i32, h as i32, to as i32);
        check(av_frame_get_buffer(n.0, 0), "Out of memory")?;
        let s =
            sws_getContext(g.width, g.height, g.format as _, w as i32, h as i32, to, SWS_BICUBIC as i32, null_mut(), null_mut(), null());
        if s.is_null() {
            return Err("This kind of picture is not supported".into());
        }
        if let Some(m) = m {
            let k = if m.k[0] > 0.28 {
                SWS_CS_ITU601
            } else if m.k[0] > 0.24 {
                SWS_CS_BT2020
            } else {
                SWS_CS_ITU709
            };
            let k = sws_getCoefficients(k as i32);
            sws_setColorspaceDetails(s, k, m.full_range as i32, k, m.full_range as i32, 0, 1 << 16, 1 << 16);
        }
        sws_scale(s, g.data.as_ptr() as _, g.linesize.as_ptr(), 0, g.height, (*n.0).data.as_ptr(), (*n.0).linesize.as_ptr());
        sws_freeContext(s);
    }
    Ok(n)
}

/// Makes sure the picture is in normal memory and in a layout the renderer knows.
fn usable(f: &Frame, m: &Color) -> Res<Frame> {
    let mut o = Frame::new();
    unsafe {
        if !f.get().hw_frames_ctx.is_null() {
            check(av_hwframe_transfer_data(o.0, f.0, 0), "Could not fetch the picture from the graphics chip")?;
        } else {
            check(av_frame_ref(o.0, f.0), "Out of memory")?;
        }
        if Layout::of(o.get().format as _).is_none() {
            let d = &*av_pix_fmt_desc_get(o.get().format as _);
            let deep = d.comp[0].depth > 8;
            // Pictures with transparency or without separate color stay red, green and blue.
            let to = if d.flags & (AV_PIX_FMT_FLAG_ALPHA | AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_PAL) as u64 != 0 {
                if deep { AV_PIX_FMT_RGBA64LE } else { AV_PIX_FMT_RGBA }
            } else if deep {
                AV_PIX_FMT_YUV422P10LE
            } else {
                AV_PIX_FMT_YUV444P
            };
            o = convert(&o, o.width(), o.height(), to, Some(m))?;
        }
    }
    Ok(o)
}

/// How the numbers of a picture lie in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// More than 8 bits, in two bytes.
    pub wide: bool,
    /// Color in one plane with alternating values, instead of two planes.
    pub paired: bool,
    pub sub: [u32; 2],
    /// Multiply by this to get numbers from 0 to 1 that fill the range.
    pub scale: u32,
    /// Red, green, blue and transparency side by side in one plane.
    pub rgba: bool,
}
impl Layout {
    pub fn of(f: AVPixelFormat) -> Option<Self> {
        let l = |wide, paired, x, y, scale| Some(Self { wide, paired, sub: [x, y], scale, rgba: false });
        let rgba = |wide| Some(Self { wide, paired: false, sub: [1, 1], scale: 1, rgba: true });
        match f {
            AV_PIX_FMT_NV12 => l(false, true, 2, 2, 1),
            AV_PIX_FMT_P010LE => l(true, true, 2, 2, 1),
            AV_PIX_FMT_YUV420P | AV_PIX_FMT_YUVJ420P => l(false, false, 2, 2, 1),
            AV_PIX_FMT_YUV422P | AV_PIX_FMT_YUVJ422P => l(false, false, 2, 1, 1),
            AV_PIX_FMT_YUV444P | AV_PIX_FMT_YUVJ444P => l(false, false, 1, 1, 1),
            AV_PIX_FMT_YUV420P10LE => l(true, false, 2, 2, 64),
            AV_PIX_FMT_YUV422P10LE => l(true, false, 2, 1, 64),
            AV_PIX_FMT_YUV444P10LE => l(true, false, 1, 1, 64),
            AV_PIX_FMT_RGBA => rgba(false),
            AV_PIX_FMT_RGBA64LE => rgba(true),
            _ => None,
        }
    }
}

/// Decodes sound as stereo at 48 kHz, starting at an exact sample.
pub struct AudioReader {
    codec: Codec,
    input: Input,
    stream: usize,
    tb: f64,
    start: i64,
    swr: *mut SwrContext,
    pkt: Packet,
    /// Decoded but not taken yet, left and right alternating.
    buf: std::collections::VecDeque<f32>,
    /// Position of the first sample in `buf`.
    pos: i64,
    synced: bool,
    draining: bool,
    eof: bool,
}
unsafe impl Send for AudioReader {}
impl Drop for AudioReader {
    fn drop(&mut self) {
        unsafe { swr_free(&mut self.swr) }
    }
}
impl AudioReader {
    pub fn open(path: &str) -> Res<Self> {
        Self::open_stream(path, 0)
    }
    /// Some recordings have several sound tracks. `n` counts them from 0.
    pub fn open_stream(path: &str, n: usize) -> Res<Self> {
        let input = Input::open(path)?;
        let (stream, tb, start, codec);
        {
            let pick = if n == 0 { None } else { input.sounds().nth(n) };
            let (i, s) = pick.or_else(|| input.best(AVMEDIA_TYPE_AUDIO)).ok_or("There is no sound in this file")?;
            unsafe {
                let dec = avcodec_find_decoder((*s.codecpar).codec_id);
                if dec.is_null() {
                    return Err("There is no decoder for this sound".into());
                }
                codec = Codec(avcodec_alloc_context3(dec));
                check(avcodec_parameters_to_context(codec.0, s.codecpar), "Could not set up the decoder")?;
                (*codec.0).pkt_timebase = s.time_base;
                check(avcodec_open2(codec.0, dec, null_mut()), "Could not start the decoder")?;
            }
            // Sound and picture can start at different moments. Both count from the start of the picture.
            let v = input.best(AVMEDIA_TYPE_VIDEO).map(|(_, v)| (v.start_time, q(v.time_base)));
            stream = i;
            tb = q(s.time_base);
            start = match v {
                Some((t, vtb)) if t != NOPTS => (t as f64 * vtb / tb).round() as i64,
                _ if s.start_time != NOPTS => s.start_time,
                _ => 0,
            };
        }
        input.only(stream);
        Ok(Self {
            codec,
            input,
            stream,
            tb,
            start,
            swr: null_mut(),
            pkt: Packet(unsafe { av_packet_alloc() }),
            buf: Default::default(),
            pos: 0,
            synced: false,
            draining: false,
            eof: false,
        })
    }
    fn seek(&mut self, sample: i64) {
        // Start a little early: some formats need a few packets before they sound right.
        let t = (sample as f64 / RATE as f64 - 0.1).max(0.0);
        unsafe {
            av_seek_frame(self.input.0, self.stream as i32, (t / self.tb) as i64 + self.start, AVSEEK_FLAG_BACKWARD as i32);
            avcodec_flush_buffers(self.codec.0);
            swr_free(&mut self.swr);
        }
        self.buf.clear();
        (self.synced, self.draining, self.eof) = (false, false, false);
    }
    /// Fills `out` with stereo sound from this sample on. Silence where the file has none.
    pub fn read(&mut self, sample: i64, out: &mut [f32]) {
        let end = self.pos + self.buf.len() as i64 / 2;
        if !self.synced || sample < self.pos || sample > end + RATE as i64 {
            self.seek(sample);
        }
        out.fill(0.0);
        let mut want = sample;
        let mut o = 0;
        while o < out.len() {
            if self.synced && !self.buf.is_empty() {
                if self.pos < want {
                    let n = ((want - self.pos) as usize * 2).min(self.buf.len());
                    self.buf.drain(..n);
                    self.pos += n as i64 / 2;
                    continue;
                }
                if self.pos > want {
                    let n = ((self.pos - want) as usize * 2).min(out.len() - o); // starts later: stay silent
                    o += n;
                    want += n as i64 / 2;
                    continue;
                }
                let n = self.buf.len().min(out.len() - o);
                for (d, s) in out[o..o + n].iter_mut().zip(self.buf.drain(..n)) {
                    *d = s;
                }
                o += n;
                want += n as i64 / 2;
                self.pos = want;
                continue;
            }
            if self.eof || !self.more() {
                return;
            }
        }
    }
    fn more(&mut self) -> bool {
        unsafe {
            let f = Frame::new();
            loop {
                let r = avcodec_receive_frame(self.codec.0, f.0);
                if r >= 0 {
                    return self.convert(&f);
                }
                if r != EAGAIN_ || self.draining {
                    self.eof = true;
                    return false;
                }
                av_packet_unref(self.pkt.0);
                if av_read_frame(self.input.0, self.pkt.0) < 0 {
                    self.draining = true;
                    avcodec_send_packet(self.codec.0, null());
                } else if (*self.pkt.0).stream_index as usize == self.stream {
                    avcodec_send_packet(self.codec.0, self.pkt.0);
                }
            }
        }
    }
    fn convert(&mut self, f: &Frame) -> bool {
        unsafe {
            let g = f.get();
            if self.swr.is_null() {
                let mut st: AVChannelLayout = std::mem::zeroed();
                av_channel_layout_default(&mut st, 2);
                let mut from: AVChannelLayout = std::mem::zeroed();
                if g.ch_layout.order == AV_CHANNEL_ORDER_UNSPEC {
                    av_channel_layout_default(&mut from, g.ch_layout.nb_channels);
                } else {
                    av_channel_layout_copy(&mut from, &g.ch_layout);
                }
                let r =
                    swr_alloc_set_opts2(&mut self.swr, &st, AV_SAMPLE_FMT_FLT, RATE, &from, g.format as _, g.sample_rate, 0, null_mut());
                av_channel_layout_uninit(&mut from);
                if r < 0 || swr_init(self.swr) < 0 {
                    self.eof = true;
                    return false;
                }
            }
            if !self.synced {
                let ts = if g.best_effort_timestamp == NOPTS { self.start } else { g.best_effort_timestamp };
                self.pos = ((ts - self.start) as f64 * self.tb * RATE as f64).round() as i64;
                self.synced = true;
            } else if self.buf.is_empty() && g.best_effort_timestamp != NOPTS {
                // Recordings can have holes in the sound. Follow the file's own times when they jump.
                let p = ((g.best_effort_timestamp - self.start) as f64 * self.tb * RATE as f64).round() as i64;
                if (p - self.pos).abs() > RATE as i64 / 20 {
                    self.pos = p;
                }
            }
            let cap = swr_get_out_samples(self.swr, g.nb_samples).max(0) as usize;
            let mut tmp = vec![0f32; cap * 2];
            let mut p = tmp.as_mut_ptr() as *mut u8;
            let n = swr_convert(self.swr, &mut p, cap as i32, g.extended_data as _, g.nb_samples);
            if n > 0 {
                self.buf.extend(&tmp[..n as usize * 2]);
            }
            true
        }
    }
}
