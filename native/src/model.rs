//! The project: everything that is saved in a .mppro file. The file format is the one of version 1, in both directions.
//! Parts are shared (`Arc`) between the project and its undo history, so a step back costs almost no memory.
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;

pub use crate::nodes::{Grade, Node, NodeKind};

pub type Id = Arc<str>;

/// A short name that is not used anywhere else.
pub fn uid() -> Id {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static N: AtomicU64 = AtomicU64::new(0);
    if N.load(Relaxed) == 0 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        _ = N.compare_exchange(0, t | 1, Relaxed, Relaxed);
    }
    // Mixed so that names made one after the other look different.
    let mut x = N.fetch_add(1, Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^= x >> 32;
    x = x.wrapping_mul(0xd6e8_feb8_6659_fd93);
    x ^= x >> 32;
    let mut s = String::with_capacity(12);
    for _ in 0..12 {
        s.push(char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[(x % 36) as usize]));
        x /= 36;
    }
    s.into()
}

// ---- reading files that other versions wrote ---------------------------------------
/// Whole frames. Tolerates "12.0", and the empty value that broken numbers were saved as.
fn frames<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0).round() as i64)
}
fn some_frames<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map(|v| v.round() as i64))
}
fn num<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0))
}
/// A missing value and an empty one both mean the usual value.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}
pub fn no(b: &bool) -> bool {
    !*b
}

/// Lists of names, written as in the file. An unknown name reads as the first one.
macro_rules! names {
    ($(#[$m:meta])* $t:ident { $first:ident = $fs:literal, $($v:ident = $s:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
        pub enum $t { #[default] $first, $($v),* }
        impl $t {
            pub const ALL: &'static [$t] = &[$t::$first, $($t::$v),*];
            pub fn name(self) -> &'static str { match self { $t::$first => $fs, $($t::$v => $s),* } }
            pub fn of(s: &str) -> Self { Self::ALL.iter().copied().find(|x| x.name() == s).unwrap_or_default() }
        }
        impl Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.name()) }
        }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(Option::<String>::deserialize(d)?.map_or_else(Self::default, |s| Self::of(&s)))
            }
        }
    };
}

pub(crate) use names;

// ---- values that can change over time ----------------------------------------------
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ease {
    Linear,
    Hold,
    Ease,
    In,
    Out,
    Curve([f64; 4]),
}
impl Serialize for Ease {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Ease::Linear => s.serialize_str("linear"),
            Ease::Hold => s.serialize_str("hold"),
            Ease::Ease => s.serialize_str("ease"),
            Ease::In => s.serialize_str("easeIn"),
            Ease::Out => s.serialize_str("easeOut"),
            Ease::Curve(c) => c.serialize(s),
        }
    }
}
impl<'de> Deserialize<'de> for Ease {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum E {
            Name(String),
            Curve([f64; 4]),
            Other(serde::de::IgnoredAny),
        }
        Ok(match E::deserialize(d)? {
            E::Name(n) => match n.as_str() {
                "linear" => Ease::Linear,
                "hold" => Ease::Hold,
                "easeIn" => Ease::In,
                "easeOut" => Ease::Out,
                _ => Ease::Ease,
            },
            E::Curve(c) => Ease::Curve(c),
            E::Other(_) => Ease::Ease,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Key {
    #[serde(deserialize_with = "num")]
    pub t: f64,
    #[serde(deserialize_with = "num")]
    pub v: f64,
    #[serde(default = "ease")]
    pub e: Ease,
    /// Only for a position: how far the curve of the path reaches before and after this point, in pixels. Nothing means a corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<[f64; 2]>,
}
fn ease() -> Ease {
    Ease::Ease
}
/// A number, or a list of keyframes. Keyframe times are frames from the start of the clip.
#[derive(Clone, PartialEq, Debug)]
pub enum Param {
    Num(f64),
    Keys(Arc<Vec<Key>>),
}
impl Default for Param {
    fn default() -> Self {
        Param::Num(0.0)
    }
}
impl From<f64> for Param {
    fn from(v: f64) -> Self {
        Param::Num(v)
    }
}
#[derive(Serialize, Deserialize)]
struct Keys {
    k: Arc<Vec<Key>>,
}
impl Serialize for Param {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Param::Num(v) => v.serialize(s),
            Param::Keys(k) => Keys { k: k.clone() }.serialize(s),
        }
    }
}
impl<'de> Deserialize<'de> for Param {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::P(p) => p,
            Value::Bool(b) => Param::Num(b as u8 as f64),
            Value::Text(t) => Param::Num(t.parse().unwrap_or(0.0)),
        })
    }
}
/// A setting of an effect: also a color, or on and off.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    P(Param),
    Bool(bool),
    Text(String),
}
impl Serialize for Value {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::P(p) => p.serialize(s),
            Value::Bool(b) => b.serialize(s),
            Value::Text(t) => t.serialize(s),
        }
    }
}
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum V {
            Num(f64),
            Bool(bool),
            Text(String),
            Keys(Keys),
            Nothing(()),
        }
        Ok(match V::deserialize(d)? {
            V::Num(v) => Value::P(Param::Num(v)),
            V::Bool(b) => Value::Bool(b),
            V::Text(t) => Value::Text(t),
            V::Keys(k) => Value::P(Param::Keys(k.k)),
            V::Nothing(()) => Value::P(Param::Num(0.0)),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}
impl Default for Fps {
    fn default() -> Self {
        Fps { num: 30, den: 1 }
    }
}

// ---- media -------------------------------------------------------------------------
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorInfo {
    pub trc: String,
    pub prim: String,
    pub matrix: String,
    pub range: String,
}
impl Default for ColorInfo {
    fn default() -> Self {
        let b = || "bt709".to_string();
        ColorInfo { trc: b(), prim: b(), matrix: b(), range: "tv".into() }
    }
}
names!(
    /// How the colors of a file were recorded.
    InputTransform {
        Auto = "auto", None = "none", Hlg = "hlg", Pq = "pq", Slog3 = "slog3", Vlog = "vlog", Logc3 = "logc3", Clog3 = "clog3",
        AppleLog = "applelog", Dlog = "dlog", Flog = "flog"
    }
);
names!(MediaKind { Video = "video", Audio = "audio", Image = "image", Sequence = "sequence", Multicam = "multicam" });
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Media {
    pub id: Id,
    pub name: String,
    pub kind: MediaKind,
    pub path: String,
    pub bin: String,
    #[serde(deserialize_with = "num")]
    pub duration: f64,
    #[serde(deserialize_with = "num")]
    pub width: f64,
    #[serde(deserialize_with = "num")]
    pub height: f64,
    pub fps: Fps,
    #[serde(deserialize_with = "num")]
    pub rotation: f64,
    pub codec: String,
    pub pix_fmt: String,
    #[serde(deserialize_with = "num")]
    pub bit_depth: f64,
    pub has_alpha: bool,
    pub color: ColorInfo,
    pub container: String,
    pub has_audio: bool,
    pub audio_codec: String,
    #[serde(deserialize_with = "num")]
    pub channels: f64,
    #[serde(deserialize_with = "num")]
    pub audio_streams: f64,
    #[serde(deserialize_with = "num")]
    pub audio_stream: f64,
    #[serde(deserialize_with = "num")]
    pub start_time: f64,
    pub vfr: bool,
    #[serde(deserialize_with = "num")]
    pub size: f64,
    #[serde(deserialize_with = "num")]
    pub mtime: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_id: Option<Id>,
    /// For a graphic from a file: which composition in that file it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comp: Option<Id>,
    /// The graphic that brought this file along.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Id>,
    pub input_transform: InputTransform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_lut: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_in: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_out: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Arc<Transcript>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offline: Option<bool>,
    /// Names of the camera angles, in the order of the tracks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beats: Option<Arc<Beats>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speakers: Option<Arc<Speakers>>,
    /// Finished cut-outs of people, by part of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mattes: Option<Vec<MatteFile>>,
}
/// Beats of a song, in seconds.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Beats {
    pub t: Vec<f64>,
    pub bpm: f64,
}
/// Who speaks when: start, end, number of the speaker.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Speakers {
    pub segs: Vec<(f64, f64, f64)>,
    pub names: Vec<String>,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MatteFile {
    pub a: f64,
    pub b: f64,
    pub path: String,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Word {
    #[serde(deserialize_with = "num")]
    pub t0: f64,
    #[serde(deserialize_with = "num")]
    pub t1: f64,
    pub w: String,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    pub model: String,
    pub words: Vec<Word>,
}

// ---- how a clip looks --------------------------------------------------------------
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Transform {
    pub x: Param,
    pub y: Param,
    pub scale: Param,
    pub scale_x: Param,
    pub scale_y: Param,
    pub rotation: Param,
    pub tilt_x: Param,
    pub tilt_y: Param,
    pub anchor_x: Param,
    pub anchor_y: Param,
    pub opacity: Param,
    pub crop_l: Param,
    pub crop_t: Param,
    pub crop_r: Param,
    pub crop_b: Param,
    pub radius: Param,
    pub flip_h: bool,
    pub flip_v: bool,
    #[serde(deserialize_with = "num")]
    pub motion_blur: f64,
}
impl Default for Transform {
    fn default() -> Self {
        let (z, h) = (Param::default, || Param::Num(100.0));
        Transform {
            x: z(),
            y: z(),
            scale: h(),
            scale_x: h(),
            scale_y: h(),
            rotation: z(),
            tilt_x: z(),
            tilt_y: z(),
            anchor_x: z(),
            anchor_y: z(),
            opacity: h(),
            crop_l: z(),
            crop_t: z(),
            crop_r: z(),
            crop_b: z(),
            radius: z(),
            flip_h: false,
            flip_v: false,
            motion_blur: 0.0,
        }
    }
}
names!(Fit { Fit = "fit", Fill = "fill", Stretch = "stretch", Native = "native" });
names!(
    /// In the order that the graphics program numbers them.
    Blend {
        Normal = "normal", Multiply = "multiply", Screen = "screen", Overlay = "overlay", Darken = "darken", Lighten = "lighten",
        Dodge = "dodge", Burn = "burn", HardLight = "hardlight", SoftLight = "softlight", Difference = "difference",
        Exclusion = "exclusion", Add = "add", Subtract = "subtract", Hue = "hue", Saturation = "saturation", Color = "color",
        Luminosity = "luminosity"
    }
);
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    /// Only change what is inside this mask, or "all" for every mask that limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Id>,
    #[serde(default, skip_serializing_if = "no", deserialize_with = "or_default")]
    pub mask_invert: bool,
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub params: IndexMap<String, Value>,
}
fn yes() -> bool {
    true
}
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MaskPoint {
    pub x: f64,
    pub y: f64,
    pub ix: f64,
    pub iy: f64,
    pub ox: f64,
    pub oy: f64,
}
names!(
    MaskKind {
        Rect = "rect", Ellipse = "ellipse", Path = "path", Linear = "linear", Brush = "brush", Magic = "magic", Color = "color",
        Luma = "luma"
    }
);
/// One brush stroke. Size and points are parts of the picture in percent, `hard` goes from 0 to 1.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    pub s: f64,
    pub hard: f64,
    #[serde(skip_serializing_if = "no")]
    pub erase: bool,
    pub p: Vec<f64>,
}
/// Clicks on one frame of the file. `m` is the shape that came out, 256 x 256 bits.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prompt {
    pub t: f64,
    pub pts: Vec<PromptPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PromptPoint {
    pub x: f64,
    pub y: f64,
    pub l: u8,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Selection {
    pub prompts: Vec<Prompt>,
    pub quality: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub a: f64,
    pub b: f64,
    /// Only one frame has been selected so far.
    #[serde(skip_serializing_if = "no")]
    pub still: bool,
    /// The clicks changed since it last followed the object.
    #[serde(skip_serializing_if = "no")]
    pub stale: bool,
    /// How closely the edge follows the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap: Option<f64>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Range {
    pub hue: f64,
    pub hue_w: f64,
    pub sat_lo: f64,
    pub sat_hi: f64,
    pub lum_lo: f64,
    pub lum_hi: f64,
    pub soft: f64,
}
names!(MaskMode { Add = "add", Subtract = "subtract", Intersect = "intersect" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// "cut" hides everything outside it, "limit" is only used by effects and color. Older projects leave this out.
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub usage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand: Option<Param>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<Param>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shapes: Option<Vec<ShapeKey>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strokes: Option<Vec<Stroke>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sel: Option<Selection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: MaskKind,
    pub invert: bool,
    pub mode: MaskMode,
    pub enabled: bool,
    pub x: Param,
    pub y: Param,
    pub w: Param,
    pub h: Param,
    pub rotation: Param,
    pub feather: Param,
    pub opacity: Param,
    pub points: Vec<MaskPoint>,
}
impl Default for Mask {
    fn default() -> Self {
        Mask {
            name: None,
            usage: None,
            expand: None,
            radius: None,
            shapes: None,
            strokes: None,
            sel: None,
            range: None,
            id: "".into(),
            kind: MaskKind::Rect,
            invert: false,
            mode: MaskMode::Add,
            enabled: true,
            x: 50.0.into(),
            y: 50.0.into(),
            w: 50.0.into(),
            h: 50.0.into(),
            rotation: 0.0.into(),
            feather: 0.0.into(),
            opacity: 100.0.into(),
            points: vec![],
        }
    }
}
/// The outline of a free shape at one moment.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeKey {
    pub t: f64,
    pub p: Vec<MaskPoint>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub x: f64,
    pub y: f64,
    pub l: f64,
}
pub type CurvePts = Vec<(f64, f64)>;
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Primary {
    pub exposure: Param,
    pub contrast: Param,
    pub pivot: Param,
    pub temp: Param,
    pub tint: Param,
    pub saturation: Param,
    pub vibrance: Param,
    pub highlights: Param,
    pub shadows: Param,
    pub whites: Param,
    pub blacks: Param,
    pub hue: Param,
    pub lift: Wheel,
    pub gamma: Wheel,
    pub gain: Wheel,
    pub offset: Wheel,
}
impl Default for Primary {
    fn default() -> Self {
        let z = Param::default;
        Primary {
            exposure: z(),
            contrast: z(),
            pivot: 0.435.into(),
            temp: z(),
            tint: z(),
            saturation: 100.0.into(),
            vibrance: z(),
            highlights: z(),
            shadows: z(),
            whites: z(),
            blacks: z(),
            hue: z(),
            lift: Wheel::default(),
            gamma: Wheel::default(),
            gain: Wheel::default(),
            offset: Wheel::default(),
        }
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Secondary {
    pub id: Id,
    pub name: String,
    pub enabled: bool,
    pub hue: f64,
    pub hue_w: f64,
    pub sat_lo: f64,
    pub sat_hi: f64,
    pub lum_lo: f64,
    pub lum_hi: f64,
    pub soft: f64,
    pub invert: bool,
    pub exposure: f64,
    pub saturation: f64,
    pub hue_shift: f64,
    pub temp: f64,
    pub contrast: f64,
    pub use_mask: bool,
    /// Which mask, or "all" for every one that limits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<Id>,
}
impl Default for Secondary {
    fn default() -> Self {
        Secondary {
            id: "".into(),
            name: String::new(),
            enabled: true,
            hue: 20.0,
            hue_w: 30.0,
            sat_lo: 15.0,
            sat_hi: 100.0,
            lum_lo: 10.0,
            lum_hi: 95.0,
            soft: 12.0,
            invert: false,
            exposure: 0.0,
            saturation: 100.0,
            hue_shift: 0.0,
            temp: 0.0,
            contrast: 0.0,
            use_mask: false,
            mask: None,
        }
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Curves {
    pub m: CurvePts,
    pub r: CurvePts,
    pub g: CurvePts,
    pub b: CurvePts,
    pub hue_sat: CurvePts,
    pub hue_hue: CurvePts,
    pub lum_sat: CurvePts,
}
impl Default for Curves {
    fn default() -> Self {
        let l = || vec![(0.0, 0.0), (1.0, 1.0)];
        Curves { m: l(), r: l(), g: l(), b: l(), hue_sat: vec![], hue_hue: vec![], lum_sat: vec![] }
    }
}
// ---- titles, shapes and captions ---------------------------------------------------
names!(
    TextAnim {
        None = "none", Fade = "fade", SlideUp = "slideUp", SlideDown = "slideDown", SlideLeft = "slideLeft", Pop = "pop",
        Typewriter = "typewriter", Blur = "blur", Rise = "rise", Spin = "spin", SlideRight = "slideRight", Bounce = "bounce", Drop = "drop", Grow = "grow", Shrink = "shrink",
        Flip = "flip", Wipe = "wipe", Spread = "spread"
    }
);
names!(TextLoop { None = "none", Wave = "wave", Pulse = "pulse", Shake = "shake", Swing = "swing", Float = "float", Blink = "blink" });
names!(Bar { None = "none", Left = "left", Right = "right", Under = "under", Over = "over" });
names!(Align { Center = "center", Left = "left", Right = "right" });
names!(VAlign { Middle = "middle", Top = "top", Bottom = "bottom" });
names!(Unit { All = "all", Line = "line", Word = "word", Char = "char" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextStyle {
    pub font: String,
    pub size: f64,
    pub weight: f64,
    pub italic: bool,
    pub underline: bool,
    pub color: String,
    pub color2: String,
    pub gradient: bool,
    pub align: Align,
    pub valign: VAlign,
    pub tracking: f64,
    pub leading: f64,
    pub upper: bool,
    pub stroke: f64,
    pub stroke_color: String,
    pub shadow: f64,
    pub shadow_color: String,
    pub shadow_x: f64,
    pub shadow_y: f64,
    #[serde(rename = "box")]
    pub boxed: bool,
    pub box_color: String,
    pub box_opacity: f64,
    pub box_pad: f64,
    pub box_radius: f64,
    pub box_full: bool,
    /// The background follows every line.
    pub box_lines: bool,
    /// A line beside the text.
    pub bar: Bar,
    pub bar_color: String,
    pub bar_size: f64,
    pub bar_gap: f64,
    pub max_width: f64,
}
impl Default for TextStyle {
    fn default() -> Self {
        let black = || "#000000".to_string();
        TextStyle {
            font: "Archivo".into(),
            size: 96.0,
            weight: 700.0,
            italic: false,
            underline: false,
            color: "#ffffff".into(),
            color2: "#ffd34d".into(),
            gradient: false,
            align: Align::Center,
            valign: VAlign::Middle,
            tracking: 0.0,
            leading: 1.15,
            upper: false,
            stroke: 0.0,
            stroke_color: black(),
            shadow: 0.0,
            shadow_color: black(),
            shadow_x: 0.0,
            shadow_y: 4.0,
            boxed: false,
            box_color: black(),
            box_opacity: 80.0,
            box_pad: 24.0,
            box_radius: 8.0,
            box_full: false,
            box_lines: false,
            bar: Bar::None,
            bar_color: "#f2c744".into(),
            bar_size: 10.0,
            bar_gap: 24.0,
            max_width: 85.0,
        }
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextProps {
    pub text: String,
    pub style: TextStyle,
    pub anim_in: TextAnim,
    pub anim_out: TextAnim,
    pub anim_unit: Unit,
    pub anim_dur: f64,
    pub stagger: f64,
    pub pos_x: f64,
    pub pos_y: f64,
    /// The text begins at the position of its layer, or ends or is centered there. Otherwise a box around the middle places it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub point: bool,
    /// A movement that repeats itself, and how many frames one round takes.
    pub anim_loop: TextLoop,
    pub loop_dur: f64,
    /// Letters that look different.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<crate::rich::Part>,
}
impl Default for TextProps {
    fn default() -> Self {
        TextProps {
            text: "Title".into(),
            style: TextStyle::default(),
            anim_in: TextAnim::None,
            anim_out: TextAnim::None,
            anim_unit: Unit::All,
            anim_dur: 12.0,
            stagger: 2.0,
            point: false,
            pos_x: 0.0,
            pos_y: 0.0,
            anim_loop: TextLoop::None,
            loop_dur: 45.0,
            parts: vec![],
        }
    }
}
names!(ShapeKind { Rect = "rect", Ellipse = "ellipse", Line = "line", Arrow = "arrow", Star = "star", Triangle = "triangle" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShapeProps {
    pub shape: ShapeKind,
    pub fill: String,
    pub stroke: String,
    pub stroke_w: f64,
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub fill_on: bool,
}
impl Default for ShapeProps {
    fn default() -> Self {
        ShapeProps {
            shape: ShapeKind::Rect,
            fill: "#d6483c".into(),
            stroke: "#ffffff".into(),
            stroke_w: 0.0,
            w: 600.0,
            h: 340.0,
            radius: 0.0,
            fill_on: true,
        }
    }
}
names!(Highlight { None = "none", Color = "color", Box = "box", Scale = "scale" });
names!(CaptionAnim { None = "none", Pop = "pop", Fade = "fade", Slide = "slide", Bounce = "bounce" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptionStyle {
    #[serde(flatten)]
    pub text: TextStyle,
    pub highlight: Highlight,
    pub highlight_color: String,
    pub anim: CaptionAnim,
    pub pos_y: f64,
    pub word_by_word: bool,
    /// Color, size and box go over from word to word, and entrances are softer. Styles from before 2.0 don't say this
    /// and keep changing at once.
    pub smooth: bool,
}
impl Default for CaptionStyle {
    fn default() -> Self {
        CaptionStyle {
            text: TextStyle { size: 64.0, weight: 800.0, stroke: 8.0, max_width: 78.0, ..Default::default() },
            highlight: Highlight::Color,
            highlight_color: "#ffd34d".into(),
            anim: CaptionAnim::None,
            pos_y: 84.0,
            word_by_word: false,
            smooth: false,
        }
    }
}

// ---- sound -------------------------------------------------------------------------
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct AudioFx {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub params: IndexMap<String, Param>,
    /// Which plug-in it is, when the type is "vst3".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plug: Option<Arc<Plug>>,
}
/// A plug-in and everything it remembers. A project keeps this even where the plug-in is missing.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plug {
    pub uid: String,
    pub name: String,
    pub vendor: String,
    /// What the plug-in wrote about itself, as base64.
    pub state: Arc<str>,
    /// Names of the settings that `params` holds.
    pub names: IndexMap<String, String>,
}
names!(Channel { Stereo = "stereo", Left = "left", Right = "right", Mono = "mono" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipAudio {
    pub gain: Param,
    pub pan: Param,
    #[serde(deserialize_with = "num")]
    pub fade_in: f64,
    #[serde(deserialize_with = "num")]
    pub fade_out: f64,
    pub fx: Vec<AudioFx>,
    pub preserve_pitch: bool,
    pub use_clean: bool,
    pub channel: Channel,
}
impl Default for ClipAudio {
    fn default() -> Self {
        ClipAudio {
            gain: Param::default(),
            pan: Param::default(),
            fade_in: 0.0,
            fade_out: 0.0,
            fx: vec![],
            preserve_pitch: true,
            use_clean: false,
            channel: Channel::Stereo,
        }
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Ducking {
    pub on: bool,
    pub source: Id,
    pub amount: f64,
    pub threshold: f64,
    pub attack: f64,
    pub release: f64,
}
impl Default for Ducking {
    fn default() -> Self {
        Ducking { on: false, source: "".into(), amount: 12.0, threshold: -36.0, attack: 80.0, release: 500.0 }
    }
}

// ---- clips and tracks --------------------------------------------------------------
names!(MatteMode { Remove = "remove", Blur = "blur", Person = "person" });
/// Settings of a person cut-out. The cut-out itself belongs to the media.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Matte {
    pub on: bool,
    pub mode: MatteMode,
    pub blur: f64,
    pub edge: f64,
    pub feather: f64,
}
impl Default for Matte {
    fn default() -> Self {
        Matte { on: true, mode: MatteMode::Remove, blur: 40.0, edge: 0.0, feather: 20.0 }
    }
}
/// An object taken out of the picture: a video of what goes in its place, and where.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Erase {
    pub on: bool,
    pub a: f64,
    pub b: f64,
    pub path: String,
    pub hole: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Vec<Id>>,
}
names!(
    ClipKind {
        Media = "media", Text = "text", Solid = "solid", Adjustment = "adjustment", Shape = "shape", Caption = "caption", Vector = "vector",
        Null = "null"
    }
);
names!(Through { Alpha = "alpha", NotAlpha = "notAlpha", Luma = "luma", NotLuma = "notLuma" });
/// A layer shows through another one: where that is opaque or bright, or where it is not.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Window {
    pub layer: Id,
    #[serde(default)]
    pub how: Through,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Clip {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erase: Option<Erase>,
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: ClipKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_id: Option<Id>,
    pub name: String,
    #[serde(deserialize_with = "frames")]
    pub start: i64,
    #[serde(deserialize_with = "frames")]
    pub dur: i64,
    #[serde(deserialize_with = "num")]
    pub src_in: f64,
    pub speed: Param,
    pub reverse: bool,
    pub frame_blend: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_id: Option<Id>,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub tf: Transform,
    pub fit: Fit,
    pub blend: Blend,
    pub effects: Vec<Effect>,
    pub grade: Option<Arc<Grade>>,
    pub masks: Vec<Mask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextProps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<ShapeProps>,
    /// Drawn shapes, which a graphic is made of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector: Option<Arc<crate::vector::Vector>>,
    /// The layer that this one follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub audio: ClipAudio,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Word>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matte: Option<Matte>,
}
impl Default for Clip {
    fn default() -> Self {
        Clip {
            erase: None,
            id: "".into(),
            kind: ClipKind::Media,
            media_id: None,
            name: String::new(),
            start: 0,
            dur: 1,
            src_in: 0.0,
            speed: 1.0.into(),
            reverse: false,
            frame_blend: false,
            link_id: None,
            enabled: true,
            label: None,
            tf: Transform::default(),
            fit: Fit::Fit,
            blend: Blend::Normal,
            effects: vec![],
            grade: None,
            masks: vec![],
            text: None,
            shape: None,
            vector: None,
            parent: None,
            window: None,
            color: None,
            audio: ClipAudio::default(),
            angle: None,
            words: None,
            matte: None,
        }
    }
}
impl Clip {
    pub fn new(kind: ClipKind, start: i64, dur: i64) -> Self {
        Clip { id: uid(), kind, name: kind.name().into(), start, dur, ..Default::default() }
    }
    pub fn end(&self) -> i64 {
        self.start + self.dur
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Transition {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(deserialize_with = "frames")]
    pub dur: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Id>,
    #[serde(default)]
    pub params: IndexMap<String, Value>,
}
names!(TrackKind { Video = "video", Audio = "audio", Caption = "caption" });
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub name: String,
    pub muted: bool,
    pub solo: bool,
    pub locked: bool,
    pub target: bool,
    pub height: f64,
    pub gain: Param,
    #[serde(deserialize_with = "num")]
    pub pan: f64,
    pub fx: Vec<AudioFx>,
    pub duck: Ducking,
    pub clips: Vec<Arc<Clip>>,
    pub transitions: Vec<Transition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionStyle>,
}
impl Default for Track {
    fn default() -> Self {
        Track::new(TrackKind::Video, "")
    }
}
impl Track {
    pub fn new(kind: TrackKind, name: &str) -> Self {
        Track {
            id: uid(),
            kind,
            name: name.into(),
            muted: false,
            solo: false,
            locked: false,
            target: true,
            height: match kind {
                TrackKind::Caption => 34.0,
                TrackKind::Video => 54.0,
                TrackKind::Audio => 48.0,
            },
            gain: Param::default(),
            pan: 0.0,
            fx: vec![],
            duck: Ducking::default(),
            clips: vec![],
            transitions: vec![],
            caption: (kind == TrackKind::Caption).then(CaptionStyle::default),
        }
    }
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Marker {
    pub id: Id,
    #[serde(deserialize_with = "frames")]
    pub t: i64,
    #[serde(deserialize_with = "frames")]
    pub dur: i64,
    pub name: String,
    pub color: String,
    pub note: String,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sequence {
    pub id: Id,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub bg: String,
    /// Video tracks from bottom to top, then sound from top to bottom, then captions.
    pub tracks: Vec<Arc<Track>>,
    pub markers: Vec<Marker>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "some_frames")]
    pub mark_in: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "some_frames")]
    pub mark_out: Option<i64>,
    #[serde(deserialize_with = "num")]
    pub master_gain: f64,
    pub master_fx: Vec<AudioFx>,
    #[serde(skip_serializing_if = "no", deserialize_with = "or_default")]
    pub multicam: bool,
    /// Works in Rec. 2020 with the HLG curve, so highlights above standard white survive.
    #[serde(skip_serializing_if = "no", deserialize_with = "or_default")]
    pub hdr: bool,
    /// A graphic: every track holds one clip, which is called a layer.
    #[serde(skip_serializing_if = "no", deserialize_with = "or_default")]
    pub graphic: bool,
    /// How long it is, when that does not depend on the clips.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "some_frames")]
    pub length: Option<i64>,
    /// The file in the media panel that brought this along. It is not shown by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Id>,
}
impl Default for Sequence {
    fn default() -> Self {
        Sequence {
            id: "".into(),
            name: String::new(),
            width: 1920,
            height: 1080,
            fps: Fps::default(),
            bg: "#000000".into(),
            tracks: vec![],
            markers: vec![],
            mark_in: None,
            mark_out: None,
            master_gain: 0.0,
            master_fx: vec![],
            multicam: false,
            hdr: false,
            graphic: false,
            length: None,
            owner: None,
        }
    }
}
impl Sequence {
    pub fn new(name: &str, width: u32, height: u32, fps: Fps, video: usize, audio: usize) -> Self {
        let t = |k, l: char, n| (1..=n).map(move |i| Arc::new(Track::new(k, &format!("{l}{i}"))));
        let limiter = AudioFx {
            id: uid(),
            kind: "limiter".into(),
            enabled: true,
            params: [("ceiling", -1.0), ("release", 80.0), ("drive", 0.0)]
                .map(|(k, v)| (k.to_string(), Param::Num(v)))
                .into_iter()
                .collect(),
            plug: None,
        };
        Sequence {
            id: uid(),
            name: name.into(),
            width,
            height,
            fps,
            tracks: t(TrackKind::Video, 'V', video).chain(t(TrackKind::Audio, 'A', audio)).collect(),
            master_fx: vec![limiter],
            ..Default::default()
        }
    }
    /// An empty graphic, `secs` seconds long.
    pub fn composition(name: &str, width: u32, height: u32, fps: Fps, secs: f64) -> Self {
        let length = Some(((secs * fps.val()).round() as i64).max(1));
        Sequence { graphic: true, length, ..Self::new(name, width, height, fps, 0, 0) }
    }
    pub fn duration(&self) -> i64 {
        if let Some(l) = self.length {
            return l.max(1);
        }
        self.tracks.iter().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0)
    }
    pub fn clips(&self) -> impl Iterator<Item = &Arc<Clip>> {
        self.tracks.iter().flat_map(|t| &t.clips)
    }
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, x)| x.clips.iter().position(|c| &*c.id == id).map(|c| (t, c)))
    }
    pub fn track_of(&self, clip: &str) -> Option<&Arc<Track>> {
        self.find(clip).map(|(t, _)| &self.tracks[t])
    }
    pub fn clip(&self, id: &str) -> Option<&Arc<Clip>> {
        self.find(id).map(|(t, c)| &self.tracks[t].clips[c])
    }
    /// Changes several clips. Those on locked tracks stay as they are.
    pub fn each_mut(&mut self, ids: &std::collections::HashSet<Id>, mut f: impl FnMut(&mut Clip)) {
        for t in self.tracks.iter_mut().filter(|t| !t.locked && t.clips.iter().any(|c| ids.contains(&c.id))) {
            Arc::make_mut(t).clips.iter_mut().filter(|c| ids.contains(&c.id)).for_each(|c| f(Arc::make_mut(c)));
        }
    }
    /// A clip that may be changed. `None` when its track is locked.
    pub fn clip_mut(&mut self, id: &str) -> Option<&mut Clip> {
        let (t, c) = self.find(id)?;
        if self.tracks[t].locked {
            return None;
        }
        Some(Arc::make_mut(&mut Arc::make_mut(&mut self.tracks[t]).clips[c]))
    }
    pub fn track(&self, id: &str) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| &*t.id == id)
    }
    pub fn track_mut(&mut self, id: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| &*t.id == id).map(Arc::make_mut)
    }
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Lut {
    pub id: Id,
    pub name: String,
    pub size: u32,
    pub data: Arc<str>,
    pub domain_min: [f64; 3],
    pub domain_max: [f64; 3],
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ColorPreset {
    pub id: Id,
    pub name: String,
    pub grade: Arc<Grade>,
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub app: String,
    pub version: u32,
    pub id: Id,
    pub name: String,
    pub media: IndexMap<Id, Arc<Media>>,
    pub bins: Vec<String>,
    pub sequences: IndexMap<Id, Arc<Sequence>>,
    pub seq_order: Vec<Id>,
    pub active: Id,
    pub luts: IndexMap<Id, Arc<Lut>>,
    pub color_presets: Vec<ColorPreset>,
}
impl Default for Project {
    fn default() -> Self {
        Project {
            app: String::new(),
            version: 1,
            id: "".into(),
            name: "Untitled".into(),
            media: IndexMap::new(),
            bins: vec![],
            sequences: IndexMap::new(),
            seq_order: vec![],
            active: "".into(),
            luts: IndexMap::new(),
            color_presets: vec![],
        }
    }
}
impl Project {
    pub fn new(name: &str) -> Self {
        if crate::suite::graphics() {
            return Self::with(name, Sequence::composition("Composition 1", 1920, 1080, Fps::default(), 10.0));
        }
        Self::with(name, Sequence::new("Sequence 1", 1920, 1080, Fps::default(), 3, 3))
    }
    /// An empty project for the program that is running.
    pub fn start(name: &str) -> Self {
        if crate::suite::graphics() {
            Self::with(name, Sequence::composition("Composition 1", 1920, 1080, Fps::default(), 10.0))
        } else {
            Self::new(name)
        }
    }
    pub fn with(name: &str, s: Sequence) -> Self {
        Project {
            app: crate::suite::me().file().into(),
            id: uid(),
            name: name.into(),
            seq_order: vec![s.id.clone()],
            active: s.id.clone(),
            sequences: [(s.id.clone(), Arc::new(s))].into_iter().collect(),
            ..Default::default()
        }
    }
    pub fn seq(&self) -> &Arc<Sequence> {
        &self.sequences[&self.active]
    }
    pub fn seq_mut(&mut self) -> &mut Sequence {
        Arc::make_mut(self.sequences.get_mut(&self.active).expect("the open sequence exists"))
    }
    /// How long a file or a nested sequence is, in seconds.
    pub fn length(&self, m: &Media) -> f64 {
        match m.sequence_id.as_ref().and_then(|s| self.sequences.get(s)) {
            Some(s) => s.duration() as f64 / s.fps.val(),
            None => m.duration,
        }
    }
    pub fn media_of(&self, c: &Clip) -> Option<&Arc<Media>> {
        self.media.get(c.media_id.as_ref()?)
    }
    /// Reads a project file of any version.
    pub fn from_json(s: &str) -> Result<Self, String> {
        let me = crate::suite::me();
        Self::read(s, me)
    }
    /// Reads a project of one of the programs.
    pub fn read(s: &str, me: crate::suite::Program) -> Result<Self, String> {
        let bad = format!("This file is not a {}, or it is damaged.", me.work());
        let mut p: Project = serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| format!("{bad} ({e})"))?;
        let old = me == crate::suite::Program::Picture && p.app == "reelwright";
        if p.app != me.file() && !old || p.sequences.is_empty() {
            return Err(bad);
        }
        if p.version > 1 {
            return Err(format!("This project was made with a newer version of {}.", me.name()));
        }
        p.app = me.file().into();
        for (id, m) in &mut p.media {
            if m.id != *id {
                Arc::make_mut(m).id = id.clone();
            }
        }
        for (id, s) in &mut p.sequences {
            let s = Arc::make_mut(s);
            s.id = id.clone();
            s.width = s.width.clamp(2, 16384);
            s.height = s.height.clamp(2, 16384);
            if s.fps.num == 0 || s.fps.den == 0 {
                s.fps = Fps::default();
            }
            for t in &mut s.tracks {
                // The rest of the program relies on clips being in order and at least one frame long.
                let good = t.clips.windows(2).all(|w| w[0].start <= w[1].start) && t.clips.iter().all(|c| c.dur > 0);
                if !good {
                    let t = Arc::make_mut(t);
                    t.clips.retain(|c| c.dur > 0);
                    t.clips.sort_by_key(|c| c.start);
                }
            }
        }
        p.seq_order.retain(|x| p.sequences.get(x).is_some_and(|s| s.owner.is_none()));
        for id in p.sequences.iter().filter(|s| s.1.owner.is_none()).map(|s| s.0) {
            if !p.seq_order.contains(id) {
                p.seq_order.push(id.clone());
            }
        }
        if p.seq_order.is_empty() {
            return Err(bad);
        }
        if !p.seq_order.contains(&p.active) {
            p.active = p.seq_order[0].clone();
        }
        Ok(p)
    }
    pub fn to_json(&self) -> String {
        #[derive(Serialize)]
        struct Out<'a> {
            #[serde(flatten)]
            p: &'a Project,
            #[serde(rename = "savedWith")]
            with: &'a str,
        }
        serde_json::to_string(&Out { p: self, with: crate::suite::name() }).expect("a project can always be written")
    }
}
