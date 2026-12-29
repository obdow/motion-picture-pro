//! What an exported file can look like, and the presets.
use crate::model::{Fps, names};
use crate::pack::{Planes, Shape};
use serde::{Deserialize, Deserializer, Serialize};

names!(Vc {
    H264 = "h264", Hevc = "hevc", Av1 = "av1", ProRes = "prores", ProRes4444 = "prores4444", ProResXq = "proresxq", Dnxhr = "dnxhr",
    Dnxhr444 = "dnxhr444", Ffv1 = "ffv1", Vp9 = "vp9", Gif = "gif", Png = "png", Png16 = "png16", None = "none"
});
names!(Ac { Aac = "aac", Pcm = "pcm", Opus = "opus", Mp3 = "mp3", Flac = "flac", None = "none" });
names!(Mode { Quality = "quality", Bitrate = "bitrate" });
names!(Chroma { C420 = "420", C422 = "422", C444 = "444" });
names!(Effort { Balanced = "balanced", Fast = "fast", Best = "best" });
names!(Hdr { Hlg = "hlg", Pq = "pq" });
names!(Encoder { Auto = "auto", Cpu = "cpu", Nvenc = "nvenc", Amf = "amf", Qsv = "qsv" });

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub ext: String,
    pub vc: Vc,
    pub ac: Ac,
    pub encoder: Encoder,
    /// Length of the short side. 0 keeps the size of the sequence.
    pub height: u32,
    pub fps: Option<Fps>,
    pub mode: Mode,
    pub quality: f64,
    pub mbps: f64,
    pub akbps: f64,
    /// Evens the loudness out to this many LUFS.
    pub lufs: Option<f64>,
    pub captions: bool,
    pub srt: bool,
    /// Only between the in and out marks.
    pub range: bool,
    pub ten_bit: bool,
    pub chroma: Chroma,
    pub effort: Effort,
    /// Only for HDR sequences.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<Hdr>,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            ext: "mp4".into(),
            vc: Vc::H264,
            ac: Ac::Aac,
            encoder: Encoder::Auto,
            height: 0,
            fps: None,
            mode: Mode::Quality,
            quality: 88.0,
            mbps: 24.0,
            akbps: 320.0,
            lufs: None,
            captions: true,
            srt: false,
            range: false,
            ten_bit: false,
            chroma: Chroma::C420,
            effort: Effort::Balanced,
            hdr: None,
        }
    }
}
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub s: Settings,
}
pub fn presets() -> Vec<Preset> {
    let d = Settings::default;
    let p = |id, name, note, s| Preset { id, name, note, s };
    let mov = |vc| Settings { ext: "mov".into(), vc, ac: Ac::Pcm, ..d() };
    let ext = |e: &str, vc, ac| Settings { ext: e.into(), vc, ac, ..d() };
    vec![
        p("master", "High quality MP4", "H.264, plays everywhere", d()),
        p(
            "max",
            "Maximum quality MP4",
            "10-bit H.265. Slow, and very close to perfect",
            Settings { vc: Vc::Hevc, ten_bit: true, quality: 97.0, effort: Effort::Best, ..d() },
        ),
        p("yt", "YouTube", "H.264, evened to −14 LUFS", Settings { quality: 91.0, lufs: Some(-14.0), ..d() }),
        p(
            "yt4k",
            "YouTube 4K",
            "10-bit H.265 at 2160p. Good for 1080p projects too",
            Settings { vc: Vc::Hevc, height: 2160, ten_bit: true, lufs: Some(-14.0), ..d() },
        ),
        p(
            "short",
            "Shorts, Reels, TikTok",
            "H.264 1080p, burned-in captions",
            Settings { height: 1080, mode: Mode::Bitrate, mbps: 20.0, lufs: Some(-14.0), ..d() },
        ),
        p("small", "Small file", "H.265 720p for sharing", Settings { vc: Vc::Hevc, height: 720, quality: 58.0, akbps: 160.0, ..d() }),
        p("av1", "AV1", "Smallest at the same quality, 10-bit", Settings { vc: Vc::Av1, ten_bit: true, quality: 78.0, ..d() }),
        p(
            "hlg",
            "HDR (HLG)",
            "H.265 10-bit, for YouTube HDR and phones",
            Settings { vc: Vc::Hevc, quality: 90.0, ten_bit: true, hdr: Some(Hdr::Hlg), ..d() },
        ),
        p(
            "hdr10",
            "HDR10",
            "H.265 10-bit PQ, for TVs. Uses the processor.",
            Settings { vc: Vc::Hevc, quality: 90.0, ten_bit: true, hdr: Some(Hdr::Pq), encoder: Encoder::Cpu, ..d() },
        ),
        p("prores", "ProRes 422 HQ", "Editing master, 10-bit", mov(Vc::ProRes)),
        p("prores4", "ProRes 4444", "Full color, keeps transparency", mov(Vc::ProRes4444)),
        p("proresxq", "ProRes 4444 XQ", "The highest ProRes. Very large", mov(Vc::ProResXq)),
        p("dnx", "DNxHR HQX", "10-bit, for Avid and Resolve", mov(Vc::Dnxhr)),
        p("dnx444", "DNxHR 444", "Full color, 10-bit", mov(Vc::Dnxhr444)),
        p("lossless", "Lossless archive", "FFV1 in MKV. Nothing lost to compression", ext("mkv", Vc::Ffv1, Ac::Flac)),
        p("webm", "WebM", "VP9 for websites", Settings { akbps: 160.0, quality: 74.0, ..ext("webm", Vc::Vp9, Ac::Opus) }),
        p(
            "gif",
            "Animated GIF",
            "480p, no sound",
            Settings { height: 480, fps: Some(Fps { num: 15, den: 1 }), ..ext("gif", Vc::Gif, Ac::None) },
        ),
        p("png", "PNG images", "Numbered, with transparency", ext("png", Vc::Png, Ac::None)),
        p("png16", "PNG images, 16-bit", "For compositing and grading elsewhere", ext("png", Vc::Png16, Ac::None)),
        p("wav", "WAV audio", "Uncompressed 24-bit sound", ext("wav", Vc::None, Ac::Pcm)),
        p("mp3", "MP3 audio", "320 kbps", ext("mp3", Vc::None, Ac::Mp3)),
    ]
}
impl Settings {
    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let k = if self.height > 0 { self.height as f64 / w.min(h) as f64 } else { 1.0 };
        let f = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(2);
        (f(w), f(h))
    }
    /// 4:2:2 and 4:4:4 can only be chosen for H.264 and H.265.
    pub fn chroma(&self) -> Chroma {
        if matches!(self.vc, Vc::H264 | Vc::Hevc) { self.chroma } else { Chroma::C420 }
    }
    pub fn images(&self) -> bool {
        matches!(self.vc, Vc::Png | Vc::Png16)
    }
    pub fn compresses(&self) -> bool {
        matches!(self.vc, Vc::H264 | Vc::Hevc | Vc::Av1 | Vc::Vp9)
    }
    pub fn hdr_ok(&self) -> bool {
        matches!(self.vc, Vc::Hevc | Vc::Av1 | Vc::ProRes | Vc::ProRes4444 | Vc::ProResXq | Vc::Ffv1)
    }
    /// The settings that really apply to a sequence.
    pub fn for_sequence(&self, hdr: bool) -> Settings {
        let mut s = self.clone();
        s.hdr = self.hdr.filter(|_| hdr && self.hdr_ok());
        if let Some(h) = s.hdr {
            s.ten_bit = true;
            if h == Hdr::Pq {
                s.encoder = Encoder::Cpu;
            }
        }
        s
    }
    pub fn shape(&self, w: u32, h: u32, encoder: &str) -> Shape {
        use Vc::*;
        let s = |sub, bits, alpha| Shape { w, h, sub, kind: Planes::Separate, bits, alpha };
        match (self.vc, self.chroma()) {
            (Png | Gif, _) => Shape { kind: Planes::Rgba, ..s([1, 1], 8, self.vc == Png) },
            (Png16, _) => Shape { kind: Planes::Rgba, ..s([1, 1], 16, true) },
            (Dnxhr444 | Ffv1, _) | (_, Chroma::C444) => s([1, 1], 10, false),
            (ProRes | Dnxhr, _) | (_, Chroma::C422) => s([2, 1], 10, false),
            (ProRes4444 | ProResXq, _) => s([1, 1], 10, true),
            _ => {
                let hw = is_hw(encoder);
                let ten = self.ten_bit && matches!(self.vc, Hevc | Av1);
                Shape {
                    kind: if hw { Planes::Paired } else { Planes::Separate },
                    ..s(
                        [2, 2],
                        if !ten {
                            8
                        } else if hw {
                            11
                        } else {
                            10
                        },
                        false,
                    )
                }
            }
        }
    }
    /// The encoders to try, best first.
    pub fn encoders(&self) -> Vec<String> {
        let (base, cpu) = match self.vc {
            Vc::H264 => ("h264", "libx264"),
            Vc::Hevc => ("hevc", "libx265"),
            Vc::Av1 => ("av1", "libsvtav1"),
            Vc::ProRes | Vc::ProRes4444 | Vc::ProResXq => ("", "prores_ks"),
            Vc::Dnxhr | Vc::Dnxhr444 => ("", "dnxhd"),
            Vc::Ffv1 => ("", "ffv1"),
            Vc::Vp9 => ("", "libvpx-vp9"),
            Vc::Gif => ("", "gif"),
            _ => ("", "png"),
        };
        let mut l = vec![];
        let auto = self.encoder == Encoder::Auto;
        if !base.is_empty() && self.encoder != Encoder::Cpu && self.chroma() == Chroma::C420 && !(auto && self.effort == Effort::Best) {
            if !auto {
                l.push(format!("{base}_{}", self.encoder.name()));
            }
            for x in ["nvenc", "amf", "qsv"] {
                let n = format!("{base}_{x}");
                if !l.contains(&n) {
                    l.push(n);
                }
            }
        }
        l.push(cpu.into());
        l
    }
    /// Above 80 the slider reaches further, up to a picture that cannot be told from the original.
    fn crf(&self, lo: f64, hi: f64) -> i64 {
        let reach = (self.quality - 80.0).max(0.0)
            * 0.3
            * if hi > 100.0 {
                4.0
            } else if hi > 45.0 {
                1.6
            } else {
                1.0
            };
        ((hi - (hi - lo) * self.quality / 100.0 - reach).round() as i64).max(1)
    }
    /// Options for the encoder, with the names that FFmpeg uses.
    pub fn options(&self, e: &str) -> Vec<(&'static str, String)> {
        let by = |a: &str, b: &str, c: &str| match self.effort {
            Effort::Fast => a.to_string(),
            Effort::Balanced => b.to_string(),
            Effort::Best => c.to_string(),
        };
        let best = self.effort == Effort::Best;
        let t = |s: &str| s.to_string();
        let rate = self.mode == Mode::Bitrate;
        let limits = || {
            let m = |k: f64| format!("{}", (self.mbps * k * 1e6) as i64);
            vec![("b", m(1.0)), ("maxrate", m(1.5)), ("bufsize", m(2.0))]
        };
        let mut o: Vec<(&'static str, String)> = vec![];
        let q = |o: &mut Vec<_>, k: &'static str, lo, hi| if rate { o.extend(limits()) } else { o.push((k, self.crf(lo, hi).to_string())) };
        match e {
            "libx264" => {
                o.push(("preset", by("veryfast", "medium", "slower")));
                q(&mut o, "crf", 12.0, 34.0);
                let p = match self.chroma() {
                    Chroma::C420 => "high",
                    Chroma::C422 => "high422",
                    Chroma::C444 => "high444",
                };
                o.extend([("profile", t(p)), ("bf", by("2", "2", "3"))]);
                if best {
                    o.push(("aq-mode", t("3")));
                }
            }
            "libx265" => {
                o.push(("preset", by("fast", "medium", "slow")));
                q(&mut o, "crf", 14.0, 36.0);
                let mut x = by("log-level=error", "log-level=error", "log-level=error:aq-mode=3");
                match self.hdr {
                    Some(Hdr::Hlg) => x += ":colorprim=bt2020:colormatrix=bt2020nc:range=limited:transfer=arib-std-b67",
                    Some(Hdr::Pq) => {
                        x += ":colorprim=bt2020:colormatrix=bt2020nc:range=limited:transfer=smpte2084:hdr10=1:repeat-headers=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50):max-cll=1000,400"
                    }
                    None => {}
                }
                o.push(("x265-params", x));
            }
            "libsvtav1" => {
                o.push(("preset", by("9", "7", "4")));
                if rate {
                    o.push(("b", format!("{}", (self.mbps * 1e6) as i64)))
                } else {
                    o.push(("crf", self.crf(18.0, 55.0).to_string()))
                }
            }
            "libvpx-vp9" => {
                q(&mut o, "crf", 15.0, 50.0);
                if !rate {
                    o.push(("b", t("0")));
                }
                o.extend([("row-mt", t("1")), ("cpu-used", by("5", "3", "1")), ("deadline", t("good"))]);
            }
            "prores_ks" => {
                let p = match self.vc {
                    Vc::ProResXq => "5",
                    Vc::ProRes4444 => "4",
                    _ => "3",
                };
                o.extend([("profile", t(p)), ("vendor", t("apl0"))]);
                if self.vc != Vc::ProRes {
                    o.push(("alpha_bits", t("16")));
                }
            }
            "ffv1" => {
                o.extend([("level", "3"), ("slices", "16"), ("slicecrc", "1"), ("coder", "1"), ("context", "1")].map(|x| (x.0, t(x.1))))
            }
            "dnxhd" => o.push(("profile", t(if self.vc == Vc::Dnxhr444 { "dnxhr_444" } else { "dnxhr_hqx" }))),
            e if e.ends_with("_nvenc") => {
                o.extend([("preset", by("p3", "p5", "p7")), ("tune", t("hq")), ("rc", t("vbr"))]);
                if self.vc == Vc::Av1 {
                    q(&mut o, "cq", 18.0, 50.0)
                } else {
                    q(&mut o, "cq", 14.0, 38.0)
                }
                if !rate {
                    o.push(("b", t("0")));
                }
                if best {
                    o.extend([("multipass", t("fullres")), ("spatial-aq", t("1"))]);
                }
            }
            e if e.ends_with("_amf") => {
                o.extend([("usage", t("transcoding")), ("quality", by("speed", "quality", "quality"))]);
                if rate {
                    o.push(("rc", t("vbr_peak")));
                    o.extend(limits());
                } else {
                    let (i, p) = if self.vc == Vc::Av1 {
                        (self.crf(40.0, 180.0), self.crf(44.0, 188.0))
                    } else {
                        (self.crf(13.0, 36.0), self.crf(15.0, 38.0))
                    };
                    o.extend([("rc", t("cqp")), ("qp_i", i.to_string()), ("qp_p", p.to_string())]);
                    if self.vc == Vc::H264 {
                        o.push(("qp_b", (p + 2).to_string()));
                    }
                }
            }
            e if e.ends_with("_qsv") => {
                o.push(("preset", by("fast", "slow", "veryslow")));
                q(&mut o, "global_quality", 14.0, 38.0);
            }
            _ => {}
        }
        o
    }
    /// About how many bytes the file will have.
    pub fn estimate(&self, w: u32, h: u32, fps: f64, sec: f64) -> f64 {
        let reach = (self.quality - 80.0).max(0.0) * 0.3;
        let video = if self.vc == Vc::None {
            0.0
        } else if self.mode == Mode::Bitrate && self.compresses() {
            self.mbps * 1e6
        } else {
            let per = match self.vc {
                Vc::H264 => 0.028,
                Vc::Hevc => 0.018,
                Vc::Av1 => 0.014,
                Vc::Vp9 => 0.017,
                Vc::ProRes | Vc::Dnxhr => 3.55,
                Vc::ProRes4444 => 5.3,
                Vc::ProResXq => 8.0,
                Vc::Dnxhr444 => 7.0,
                Vc::Ffv1 => 11.0,
                Vc::Gif => 1.6,
                Vc::Png => 14.0,
                _ => 34.0,
            };
            let more = if self.compresses() {
                2f64.powf((self.quality + reach * 2.2 - 50.0) / 13.0) * [1.0, 1.2, 1.4][self.chroma() as usize]
            } else {
                1.0
            };
            w as f64 * h as f64 * fps * per * more
        };
        let sound = match self.ac {
            Ac::None => 0.0,
            Ac::Pcm => 2.304e6,
            Ac::Flac => 1.3e6,
            _ => self.akbps * 1e3,
        };
        (video + sound) * sec / 8.0
    }
}
pub fn is_hw(e: &str) -> bool {
    ["_nvenc", "_amf", "_qsv"].iter().any(|x| e.ends_with(x))
}
pub fn plain_name(e: &str) -> &'static str {
    match e {
        e if e.ends_with("nvenc") => "NVIDIA graphics",
        e if e.ends_with("amf") => "AMD graphics",
        e if e.ends_with("qsv") => "Intel graphics",
        "prores_ks" => "ProRes",
        "dnxhd" => "DNxHR",
        "ffv1" => "FFV1",
        "gif" => "GIF",
        "png" => "PNG",
        _ => "the processor",
    }
}
