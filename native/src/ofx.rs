//! OpenFX, the standard for video plug-ins, from the side of the app that uses them. Written after the headers of the
//! OpenFX project (BSD 3-Clause, see THIRD-PARTY.md). Runs only in processes of its own, see `filmhost.rs`.
//!
//! Plug-ins count pixels from the bottom left, at the full size of the sequence. The project keeps places and sizes in
//! percent of the picture, from the top left, so they fit every size.
use crate::media::Res;
use crate::model::{Key, Param, Value};
use half::slice::HalfFloatSliceExt;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::ffi::{CStr, CString, VaList, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

pub type Params = indexmap::IndexMap<String, Value>;
type St = c_int;
const OK: St = 0;
const FAILED: St = 1;
const UNKNOWN: St = 3;
const MISSING: St = 4;
const UNSUPPORTED: St = 5;
const EXISTS: St = 6;
const MEMORY: St = 8;
const BAD_HANDLE: St = 9;
const BAD_INDEX: St = 10;
const NO: St = 13;
const DEFAULT: St = 14;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

// ---- properties -------------------------------------------------------------------------
#[derive(Clone)]
enum It {
    I(c_int),
    D(f64),
    S(CString),
    P(usize),
}
/// Named lists of values. Everything that a plug-in and the app tell each other goes through these.
#[derive(Default)]
pub struct Props(Mutex<HashMap<String, Vec<It>>>);
impl Clone for Props {
    fn clone(&self) -> Self {
        Props(Mutex::new(lock(&self.0).clone()))
    }
}
impl Props {
    fn put(&self, k: &str, l: Vec<It>) -> &Self {
        lock(&self.0).insert(k.into(), l);
        self
    }
    fn ints(&self, k: &str, l: &[c_int]) -> &Self {
        self.put(k, l.iter().map(|v| It::I(*v)).collect())
    }
    fn nums(&self, k: &str, l: &[f64]) -> &Self {
        self.put(k, l.iter().map(|v| It::D(*v)).collect())
    }
    fn texts(&self, k: &str, l: &[&str]) -> &Self {
        self.put(k, l.iter().map(|v| It::S(c(v))).collect())
    }
    fn ptr(&self, k: &str, p: *const c_void) -> &Self {
        self.put(k, vec![It::P(p as usize)])
    }
    fn num(&self, k: &str, i: usize) -> Option<f64> {
        match lock(&self.0).get(k)?.get(i)? {
            It::I(v) => Some(*v as f64),
            It::D(v) => Some(*v),
            _ => None,
        }
    }
    fn on(&self, k: &str) -> bool {
        self.num(k, 0).is_some_and(|v| v != 0.0)
    }
    fn list(&self, k: &str) -> Vec<String> {
        let l = lock(&self.0);
        let words = |i: &It| if let It::S(s) = i { Some(s.to_string_lossy().into_owned()) } else { None };
        l.get(k).map_or(vec![], |l| l.iter().filter_map(words).collect())
    }
    fn str(&self, k: &str) -> String {
        self.list(k).into_iter().next().unwrap_or_default()
    }
}
/// For finding out why a plug-in doesn't work: `MPP_LOUD=1`.
fn missed(what: &str, name: &str) -> St {
    if std::env::var_os("MPP_LOUD").is_some() {
        eprintln!("asked for the {what} {name}");
    }
    UNKNOWN
}
type PropsH = *const Props;
unsafe fn set_it(p: PropsH, k: *const c_char, i: c_int, v: It) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    let mut m = lock(&p.0);
    let l = m.entry(unsafe { text(k) }).or_default();
    let i = i.max(0) as usize;
    if i > 4096 {
        return BAD_INDEX;
    }
    while l.len() <= i {
        l.push(v.clone());
    }
    l[i] = v;
    OK
}
unsafe fn get_it<T>(p: PropsH, k: *const c_char, i: c_int, to: *mut T, f: impl Fn(&It) -> Option<T>) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    let m = lock(&p.0);
    let k = unsafe { text(k) };
    let Some(l) = m.get(&k) else {
        return missed("property", &k);
    };
    match l.get(i.max(0) as usize).map(f) {
        Some(Some(v)) if !to.is_null() => {
            unsafe { *to = v };
            OK
        }
        Some(_) => UNKNOWN,
        None => BAD_INDEX,
    }
}
fn as_int(i: &It) -> Option<c_int> {
    match i {
        It::I(v) => Some(*v),
        It::D(v) => Some(*v as c_int),
        _ => None,
    }
}
fn as_num(i: &It) -> Option<f64> {
    match i {
        It::I(v) => Some(*v as f64),
        It::D(v) => Some(*v),
        _ => None,
    }
}
/// The text stays where it is until the property is set again.
fn as_text(i: &It) -> Option<*mut c_char> {
    if let It::S(s) = i { Some(s.as_ptr() as *mut c_char) } else { None }
}
fn as_ptr(i: &It) -> Option<*mut c_void> {
    match i {
        It::P(p) => Some(*p as *mut c_void),
        It::I(0) => Some(null_mut()),
        _ => None,
    }
}
macro_rules! props {
    ($($set:ident $set_n:ident $get:ident $get_n:ident $in:ty, $out:ty, $make:expr, $read:expr;)*) => { $(
        unsafe extern "C" fn $set(p: PropsH, k: *const c_char, i: c_int, v: $in) -> St {
            unsafe { set_it(p, k, i, $make(v)) }
        }
        unsafe extern "C" fn $set_n(p: PropsH, k: *const c_char, n: c_int, v: *const $in) -> St {
            unsafe {
                let Some(p) = p.as_ref() else { return BAD_HANDLE };
                p.put(&text(k), (0..n.max(0) as usize).map(|i| $make(*v.add(i))).collect());
            }
            OK
        }
        unsafe extern "C" fn $get(p: PropsH, k: *const c_char, i: c_int, v: *mut $out) -> St {
            unsafe { get_it(p, k, i, v, $read) }
        }
        unsafe extern "C" fn $get_n(p: PropsH, k: *const c_char, n: c_int, v: *mut $out) -> St {
            (0..n).map(|i| unsafe { get_it(p, k, i, v.add(i as usize), $read) }).find(|s| *s != OK).unwrap_or(OK)
        }
    )* };
}
props! {
    set_ptr set_ptr_n get_ptr get_ptr_n *mut c_void, *mut c_void, |v| It::P(v as usize), as_ptr;
    set_text set_text_n get_text get_text_n *const c_char, *mut c_char, |v: *const c_char| It::S(if v.is_null() { CString::default() } else { CStr::from_ptr(v).to_owned() }), as_text;
    set_num set_num_n get_num get_num_n f64, f64, It::D, as_num;
    set_int set_int_n get_int get_int_n c_int, c_int, It::I, as_int;
}
unsafe extern "C" fn prop_reset(p: PropsH, k: *const c_char) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    lock(&p.0).remove(&unsafe { text(k) });
    OK
}
unsafe extern "C" fn prop_len(p: PropsH, k: *const c_char, n: *mut c_int) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    let l = lock(&p.0).get(&unsafe { text(k) }).map(|l| l.len() as c_int);
    unsafe { *n = l.unwrap_or(0) };
    if l.is_some() { OK } else { UNKNOWN }
}

// ---- settings ----------------------------------------------------------------------------
/// What a number means, and so how it is written in the project.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Plain,
    /// A place or size along one side of the picture. The project has percent, a place from the top left.
    Side {
        up: bool,
        flip: bool,
    },
    /// The same, but the plug-in counts from 0 to 1. Only old ones do.
    Part {
        flip: bool,
    },
    /// The project has percent, the plug-in 0 to 1.
    Percent,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort {
    Num(usize),
    Int(usize),
    Bool,
    Choice,
    /// With or without opacity.
    Color(bool),
    Text,
    Button,
    Group,
    Curves,
    Other,
}
fn sort_of(t: &str) -> Sort {
    match t.strip_prefix("OfxParamType").unwrap_or(t) {
        "Integer" => Sort::Int(1),
        "Integer2D" => Sort::Int(2),
        "Integer3D" => Sort::Int(3),
        "Double" => Sort::Num(1),
        "Double2D" => Sort::Num(2),
        "Double3D" => Sort::Num(3),
        "Boolean" => Sort::Bool,
        "Choice" | "StrChoice" => Sort::Choice,
        "RGB" => Sort::Color(false),
        "RGBA" => Sort::Color(true),
        "String" | "Custom" => Sort::Text,
        "PushButton" => Sort::Button,
        "Group" => Sort::Group,
        "Parametric" => Sort::Curves,
        _ => Sort::Other,
    }
}
#[derive(Clone, PartialEq, Debug)]
enum Val {
    Nums(Vec<Param>),
    Text(String),
    Curves(Curves),
}
/// The points of each line.
type Curves = Vec<Vec<[f64; 2]>>;
pub struct Par {
    props: Props,
    name: String,
    sort: Sort,
    of: *const Effect,
    val: Mutex<Val>,
    /// The curves as the plug-in describes them.
    start: Mutex<Curves>,
    /// Texts that the plug-in was given. They must stay for a while.
    held: Mutex<Vec<CString>>,
}
const STRIP: [&str; 2] = ["\r", "\0"];
impl Par {
    fn dims(&self) -> usize {
        match self.sort {
            Sort::Num(n) | Sort::Int(n) => n,
            Sort::Bool | Sort::Choice => 1,
            Sort::Color(a) => 3 + a as usize,
            _ => 0,
        }
    }
    fn how(&self, i: usize) -> How {
        if let Sort::Color(_) = self.sort {
            return if i == 3 { How::Percent } else { How::Plain };
        }
        let t = self.props.str("OfxParamPropDoubleType");
        let t = t.strip_prefix("OfxParamDoubleType").unwrap_or(&t);
        let (t, part) = t.strip_prefix("Normalised").map_or((t, false), |t| (t, true));
        let (side, place) = t.strip_suffix("Absolute").map_or((t, false), |t| (t, true));
        let up = match side {
            "X" => false,
            "Y" => true,
            "XY" => i == 1,
            // Two numbers that say nothing about themselves are still a place most of the time.
            _ if self.props.on("kOfxParamPropUseHostOverlayHandle") => i == 1,
            _ => return How::Plain,
        };
        let flip = up && place;
        if part { How::Part { flip } } else { How::Side { up, flip } }
    }
    /// The names of the settings in the project.
    fn key(&self, i: usize) -> String {
        match self.sort {
            Sort::Color(_) if i == 3 => format!("{}.a", self.name),
            Sort::Color(_) => self.name.clone(),
            _ if self.dims() > 1 => format!("{}.{i}", self.name),
            _ => self.name.clone(),
        }
    }
    fn first(&self) -> Val {
        let d = |i| self.props.num("OfxParamPropDefault", i).unwrap_or(0.0);
        if self.sort == Sort::Text {
            return Val::Text(self.props.str("OfxParamPropDefault"));
        }
        if self.sort == Sort::Curves {
            return Val::Curves(lock(&self.start).clone());
        }
        let part = self.props.str("OfxParamPropDefaultCoordinateSystem") == "OfxParamCoordinatesNormalised";
        Val::Nums(
            (0..self.dims())
                .map(|i| match self.how(i) {
                    How::Side { flip, .. } if part => out_of(How::Part { flip }, d(i), 1.0),
                    // The size that plug-ins expect when nobody has told them another one.
                    h @ How::Side { up, .. } => out_of(h, d(i), if up { 1080.0 } else { 1920.0 }),
                    h => out_of(h, d(i), 1.0),
                })
                .map(Param::Num)
                .collect(),
        )
    }
    fn side(&self, i: usize) -> f64 {
        let s = unsafe { &*self.of }.size();
        if matches!(self.how(i), How::Side { up: true, .. }) { s[1] } else { s[0] }
    }
    fn at(&self, i: usize, t: f64) -> f64 {
        let v = if let Val::Nums(l) = &*lock(&self.val) { l.get(i).map_or(0.0, |p| p.at(t)) } else { 0.0 };
        let v = into(self.how(i), v, self.side(i));
        if matches!(self.sort, Sort::Num(_) | Sort::Color(_)) { v } else { v.round() }
    }
    fn put(&self, i: usize, t: Option<f64>, v: f64) {
        let v = out_of(self.how(i), v, self.side(i));
        if let Val::Nums(l) = &mut *lock(&self.val)
            && let Some(p) = l.get_mut(i)
        {
            match t {
                Some(t) if self.props.on("OfxParamPropAnimates") => {
                    if !p.animated() {
                        p.toggle_key(t);
                    }
                    p.put(t, v)
                }
                _ => p.put(t.unwrap_or(0.0), v),
            }
        }
    }
    /// Takes the value over from the project.
    fn take(&self, l: &Params) {
        let first = self.first();
        let new = match first {
            Val::Text(t) => Val::Text(if let Some(Value::Text(n)) = l.get(&self.name) { n.clone() } else { t }),
            Val::Curves(c) => {
                let own = if let Some(Value::Text(t)) = l.get(&self.name) { serde_json::from_str(t).ok() } else { None };
                Val::Curves(own.filter(|o: &Curves| o.len() == c.len()).unwrap_or(c))
            }
            Val::Nums(mut n) => {
                if let (Sort::Color(_), Some(Value::Text(t))) = (self.sort, l.get(&self.name)) {
                    let h = u32::from_str_radix(t.trim_start_matches('#').get(..6).unwrap_or("0"), 16).unwrap_or(0);
                    (0..3).for_each(|i| n[i] = Param::Num((h >> (16 - i * 8) & 255) as f64 / 255.0));
                }
                let from = if let Sort::Color(_) = self.sort { 3 } else { 0 };
                for (i, n) in n.iter_mut().enumerate().skip(from) {
                    match l.get(&self.key(i)) {
                        Some(Value::P(p)) => *n = p.clone(),
                        Some(Value::Bool(b)) => *n = Param::Num(*b as u8 as f64),
                        _ => {}
                    }
                }
                Val::Nums(n)
            }
        };
        *lock(&self.val) = new;
    }
    /// The value as the project writes it.
    fn give(&self) -> Vec<(String, Value)> {
        let v = lock(&self.val).clone();
        match (v, self.sort) {
            (_, Sort::Button | Sort::Group | Sort::Other) => vec![],
            (Val::Text(t), _) => vec![(self.name.clone(), Value::Text(t))],
            (Val::Curves(c), _) => vec![(self.name.clone(), Value::Text(json!(c).to_string()))],
            (Val::Nums(n), Sort::Bool) => vec![(self.name.clone(), Value::Bool(n[0].at(0.0) != 0.0))],
            (Val::Nums(n), Sort::Color(_)) => {
                let b = |i: usize| (n[i].at(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
                let mut l = vec![(self.name.clone(), Value::Text(format!("#{:02x}{:02x}{:02x}", b(0), b(1), b(2))))];
                l.extend(n.get(3).map(|a| (self.key(3), Value::P(a.clone()))));
                l
            }
            (Val::Nums(n), _) => n.into_iter().enumerate().map(|(i, p)| (self.key(i), Value::P(p))).collect(),
        }
    }
    fn keys(&self) -> Vec<f64> {
        let Val::Nums(l) = &*lock(&self.val) else { return vec![] };
        let all = l.iter().filter_map(|p| if let Param::Keys(k) = p { Some(k) } else { None });
        let mut t: Vec<f64> = all.flat_map(|k| k.iter().map(|k| k.t)).collect();
        t.sort_by(|a, b| a.total_cmp(b));
        t.dedup();
        t
    }
    fn change_keys(&self, f: impl Fn(&mut Vec<Key>)) {
        let Val::Nums(l) = &mut *lock(&self.val) else { return };
        for p in l {
            let Param::Keys(k) = p else { continue };
            let last = k.last().map_or(0.0, |k| k.v);
            f(Arc::make_mut(k));
            if k.is_empty() {
                *p = Param::Num(last);
            }
        }
    }
    fn label(&self) -> String {
        let l = self.props.str("OfxPropLabel");
        STRIP.iter().fold(if l.trim().is_empty() { self.name.clone() } else { l }, |l, s| l.replace(s, "")).trim().to_string()
    }
}
/// From the project to the plug-in. `side` is the size of the picture that way.
fn into(h: How, v: f64, side: f64) -> f64 {
    let part = |flip: bool| if flip { 1.0 - v / 100.0 } else { v / 100.0 };
    match h {
        How::Plain => v,
        How::Percent => v / 100.0,
        How::Part { flip } => part(flip),
        How::Side { flip, .. } => part(flip) * side,
    }
}
fn out_of(h: How, v: f64, side: f64) -> f64 {
    let part = |v: f64, flip: bool| if flip { 100.0 - v * 100.0 } else { v * 100.0 };
    match h {
        How::Plain => v,
        How::Percent => v * 100.0,
        How::Part { flip } => part(v, flip),
        How::Side { flip, .. } => part(v / side.max(1.0), flip),
    }
}

// ---- effects, their clips and pictures ------------------------------------------------------
pub struct Effect {
    props: Props,
    set: Props,
    pars: Mutex<Vec<Box<Par>>>,
    clips: Mutex<Vec<Box<Clip>>>,
    now: Mutex<Now>,
    says: Mutex<Vec<(bool, String)>>,
    /// Something that the plug-in wants to be read all the time.
    pinned: Mutex<Option<String>>,
}
struct Clip {
    props: Props,
    name: String,
    of: *const Effect,
}
/// A picture for the plug-in.
#[repr(C)]
struct Image {
    props: Props,
    data: Arc<Pixels>,
}
/// Rows from the bottom to the top, in the format that the plug-in wants.
struct Pixels(Vec<u64>);
#[derive(Clone, Copy, PartialEq, Debug)]
struct Format {
    depth: Depth,
    /// 4 with color and opacity, 3 without opacity, 1 with only that.
    parts: usize,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Depth {
    Float,
    Half,
    Short,
    Byte,
}
/// What is being drawn.
pub struct Now {
    pub t: f64,
    pub dur: f64,
    pub fps: f64,
    /// The size of the clip in pixels of the sequence.
    pub size: [f64; 2],
    /// How much smaller the picture is than that.
    pub scale: f64,
    /// The picture, and how much of it lies outside of the clip, on the left and at the bottom.
    pub w: usize,
    pub h: usize,
    pub off: [i32; 2],
    /// Moments of the clip, with where their pictures lie. The first one is the moment that is drawn.
    pub pics: Vec<(f64, *const u16)>,
    made: HashMap<(usize, usize), Arc<Pixels>>,
    out: Option<Arc<Pixels>>,
    source: Format,
    output: Format,
    straight: bool,
    draft: bool,
}
unsafe impl Send for Now {}
const FORMAT: Format = Format { depth: Depth::Float, parts: 4 };
impl Default for Now {
    fn default() -> Self {
        Now {
            t: 0.0,
            dur: 1.0,
            fps: 30.0,
            size: [1920.0, 1080.0],
            scale: 1.0,
            w: 1920,
            h: 1080,
            off: [0, 0],
            pics: vec![],
            made: HashMap::new(),
            out: None,
            source: FORMAT,
            output: FORMAT,
            straight: false,
            draft: false,
        }
    }
}
impl Depth {
    const ALL: [(Depth, &str, usize); 4] = [
        (Depth::Float, "OfxBitDepthFloat", 4),
        (Depth::Half, "OfxBitDepthHalf", 2),
        (Depth::Short, "OfxBitDepthShort", 2),
        (Depth::Byte, "OfxBitDepthByte", 1),
    ];
    fn row(self) -> &'static (Depth, &'static str, usize) {
        Self::ALL.iter().find(|d| d.0 == self).unwrap()
    }
}
const PARTS: [(usize, &str); 3] = [(4, "OfxImageComponentRGBA"), (3, "OfxImageComponentRGB"), (1, "OfxImageComponentAlpha")];
fn parts_name(n: usize) -> &'static str {
    PARTS.iter().find(|p| p.0 == n).unwrap().1
}
impl Format {
    fn row(self, w: usize) -> usize {
        (w * self.parts * self.depth.row().2).next_multiple_of(16)
    }
}
impl Effect {
    fn new(props: Props) -> Box<Effect> {
        Box::new(Effect {
            props,
            set: Props::default(),
            pars: Mutex::default(),
            clips: Mutex::default(),
            now: Mutex::default(),
            says: Mutex::default(),
            pinned: Mutex::default(),
        })
    }
    fn size(&self) -> [f64; 2] {
        lock(&self.now).size
    }
    fn par(&self, name: &str) -> Option<*const Par> {
        lock(&self.pars).iter().find(|p| p.name == name).map(|p| &**p as *const Par)
    }
    fn all(&self) -> Vec<&Par> {
        // They stay in place for as long as the effect exists.
        lock(&self.pars).iter().map(|p| unsafe { &*(&**p as *const Par) }).collect()
    }
    fn clip(&self, name: &str) -> Option<&Clip> {
        lock(&self.clips).iter().find(|p| p.name == name).map(|p| unsafe { &*(&**p as *const Clip) })
    }
    /// The clip that gets the picture.
    fn input(&self) -> Option<&Clip> {
        let l = lock(&self.clips);
        let l = l.iter().map(|p| unsafe { &*(&**p as *const Clip) });
        let l: Vec<&Clip> = l.filter(|c| c.name != "Output" && !c.props.on("OfxImageClipPropIsMask")).collect();
        l.iter().find(|c| c.name == "Source").or_else(|| l.iter().find(|c| !c.props.on("OfxImageClipPropOptional"))).or(l.first()).copied()
    }
    /// Settings that are hidden now, with those inside of hidden groups.
    fn hidden(&self, p: &Par) -> bool {
        let mut at = Some(p as *const Par);
        for _ in 0..8 {
            let Some(p) = at.map(|p| unsafe { &*p }) else { break };
            if p.props.on("OfxParamPropSecret") {
                return true;
            }
            at = self.par(&p.props.str("OfxParamPropParent"));
        }
        false
    }
}

type EffectH = *const Effect;
unsafe extern "C" fn fx_props(e: EffectH, to: *mut PropsH) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    unsafe { *to = &e.props };
    OK
}
unsafe extern "C" fn fx_pars(e: EffectH, to: *mut EffectH) -> St {
    if e.is_null() {
        return BAD_HANDLE;
    }
    unsafe { *to = e };
    OK
}
unsafe extern "C" fn clip_define(e: EffectH, name: *const c_char, to: *mut PropsH) -> St {
    let Some(x) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    let name = unsafe { text(name) };
    let p = Props::default();
    p.texts("OfxPropType", &["OfxTypeClip"]).texts("OfxPropName", &[&name]).texts("OfxPropLabel", &[&name]);
    p.texts("OfxPropShortLabel", &[&name]).texts("OfxPropLongLabel", &[&name]).texts("OfxImageEffectPropSupportedComponents", &[]);
    p.ints("OfxImageEffectPropTemporalClipAccess", &[0]).ints("OfxImageClipPropOptional", &[0]).ints("OfxImageClipPropIsMask", &[0]);
    p.texts("OfxImageClipPropFieldExtraction", &["OfxFieldDoubled"]).ints("OfxImageEffectPropSupportsTiles", &[1]);
    let clip = Box::new(Clip { props: p, name, of: e });
    if !to.is_null() {
        unsafe { *to = &clip.props };
    }
    lock(&x.clips).push(clip);
    OK
}
unsafe extern "C" fn clip_handle(e: EffectH, name: *const c_char, to: *mut *const Clip, props: *mut PropsH) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    let name = unsafe { text(name) };
    let Some(c) = e.clip(&name) else { return missed("clip", &name) };
    unsafe {
        if !to.is_null() {
            *to = c;
        }
        if !props.is_null() {
            *props = &c.props;
        }
    }
    OK
}
unsafe extern "C" fn clip_props(c: *const Clip, to: *mut PropsH) -> St {
    let Some(c) = (unsafe { c.as_ref() }) else { return BAD_HANDLE };
    unsafe { *to = &c.props };
    OK
}
unsafe extern "C" fn clip_image(c: *const Clip, t: f64, _region: *const [f64; 4], to: *mut *const Image) -> St {
    let Some(c) = (unsafe { c.as_ref() }) else { return BAD_HANDLE };
    if !c.props.on("OfxImageClipPropConnected") || to.is_null() {
        return FAILED;
    }
    let e = unsafe { &*c.of };
    let mut n = lock(&e.now);
    let (data, f, id) = if c.name == "Output" {
        let Some(o) = &n.out else { return FAILED };
        (o.clone(), n.output, format!("out {}", n.t))
    } else {
        // Moments that nobody has announced show the nearest one that there is.
        let near = |i: &usize| (n.pics[*i].0 - t).abs();
        let Some(i) = (0..n.pics.len()).min_by(|a, b| near(a).total_cmp(&near(b))) else { return FAILED };
        let (f, src, w, h) = (n.source, n.pics[i].1, n.w, n.h);
        let d = n.made.entry((i, 0)).or_insert_with(|| Arc::new(unsafe { read(src, w, h, f) }));
        (d.clone(), f, format!("{} {}", c.name, n.pics[i].0))
    };
    let p = Props::default();
    let b = [-n.off[0], -n.off[1], n.w as i32 - n.off[0], n.h as i32 - n.off[1]];
    p.texts("OfxPropType", &["OfxTypeImage"]).texts("OfxImageEffectPropPixelDepth", &[f.depth.row().1]);
    p.texts("OfxImageEffectPropComponents", &[parts_name(f.parts)]).texts("OfxImageEffectPropPreMultiplication", &[mult(f)]);
    p.nums("OfxImageEffectPropRenderScale", &[n.scale; 2]).nums("OfxImagePropPixelAspectRatio", &[1.0]);
    p.ptr("OfxImagePropData", data.0.as_ptr() as *const c_void).ints("OfxImagePropBounds", &b);
    p.ints("OfxImagePropRegionOfDefinition", &b).ints("OfxImagePropRowBytes", &[f.row(n.w) as i32]);
    p.texts("OfxImagePropField", &["OfxFieldNone"]).texts("OfxImagePropUniqueIdentifier", &[&id]);
    unsafe { *to = Box::into_raw(Box::new(Image { props: p, data })) };
    OK
}
fn mult(f: Format) -> &'static str {
    if f.parts == 3 { "OfxImageOpaque" } else { "OfxImageAlphaPremultiplied" }
}
unsafe extern "C" fn image_done(i: *mut Image) -> St {
    if i.is_null() {
        return BAD_HANDLE;
    }
    let i = unsafe { Box::from_raw(i) };
    _ = &i.data;
    OK
}
unsafe extern "C" fn clip_area(c: *const Clip, _t: f64, to: *mut [f64; 4]) -> St {
    let Some(c) = (unsafe { c.as_ref() }) else { return BAD_HANDLE };
    if !c.props.on("OfxImageClipPropConnected") {
        return FAILED;
    }
    unsafe { *to = lock(&(*c.of).now).area() };
    OK
}
impl Now {
    /// The whole picture, in pixels of the sequence.
    fn area(&self) -> [f64; 4] {
        let (x, y) = (self.off[0] as f64 / self.scale, self.off[1] as f64 / self.scale);
        [-x, -y, self.w as f64 / self.scale - x, self.h as f64 / self.scale - y]
    }
}
unsafe extern "C" fn stop(_e: EffectH) -> c_int {
    0
}
unsafe extern "C" {
    fn malloc(n: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}
unsafe extern "C" fn room(_e: EffectH, n: usize, to: *mut *mut c_void) -> St {
    unsafe { memory(null_mut(), n, to) }
}
unsafe extern "C" fn room_done(p: *mut c_void) -> St {
    unsafe { free(p) };
    OK
}
unsafe extern "C" fn room_lock(p: *mut c_void, to: *mut *mut c_void) -> St {
    unsafe { *to = p };
    OK
}
unsafe extern "C" fn room_unlock(_p: *mut c_void) -> St {
    OK
}
unsafe extern "C" fn memory(_h: *mut c_void, n: usize, to: *mut *mut c_void) -> St {
    unsafe {
        *to = malloc(n.max(1));
        if (*to).is_null() { MEMORY } else { OK }
    }
}

// ---- pictures --------------------------------------------------------------------------------
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}
/// Does something for all rows, on all processor cores.
fn rows(h: usize, f: impl Fn(usize) + Sync) {
    let n = threads().min(h / 32 + 1);
    std::thread::scope(|s| {
        for k in 0..n {
            let f = &f;
            s.spawn(move || (h * k / n..h * (k + 1) / n).for_each(f));
        }
    });
}
#[derive(Clone, Copy)]
struct At<T>(*mut T);
unsafe impl<T> Sync for At<T> {}
unsafe impl<T> Send for At<T> {}
impl<T> At<T> {
    unsafe fn row(&self, at: usize, n: usize) -> &'static mut [T] {
        unsafe { std::slice::from_raw_parts_mut(self.0.add(at), n) }
    }
}
/// Makes a picture for the plug-in from one of ours, which has half floats and its first row at the top.
unsafe fn read(src: *const u16, w: usize, h: usize, f: Format) -> Pixels {
    let row = f.row(w);
    let mut p = Pixels(vec![0; row * h / 8]);
    let (from, to) = (At(src as *mut half::f16), At(p.0.as_mut_ptr() as *mut u8));
    rows(h, |y| unsafe {
        let mut a = vec![0f32; w * 4];
        from.row(y * w * 4, w * 4).convert_to_f32_slice(&mut a);
        write_row(&a, to.row((h - 1 - y) * row, row), f);
    });
    p
}
unsafe fn write_row(a: &[f32], to: &mut [u8], f: Format) {
    let of = |i: usize| match f.parts {
        1 => a[i * 4 + 3],
        3 => a[i / 3 * 4 + i % 3],
        _ => a[i],
    };
    let n = a.len() / 4 * f.parts;
    match f.depth {
        Depth::Float if f.parts == 4 => to[..n * 4].copy_from_slice(bytemuck::cast_slice(a)),
        Depth::Float => bytemuck::cast_slice_mut::<u8, f32>(&mut to[..n * 4]).iter_mut().enumerate().for_each(|(i, v)| *v = of(i)),
        Depth::Half => bytemuck::cast_slice_mut::<u8, u16>(&mut to[..n * 2])
            .iter_mut()
            .enumerate()
            .for_each(|(i, v)| *v = half::f16::from_f32(of(i)).to_bits()),
        Depth::Short => {
            let v = bytemuck::cast_slice_mut::<u8, u16>(&mut to[..n * 2]);
            v.iter_mut().enumerate().for_each(|(i, v)| *v = (of(i).clamp(0.0, 1.0) * 65535.0 + 0.5) as u16)
        }
        Depth::Byte => to[..n].iter_mut().enumerate().for_each(|(i, v)| *v = (of(i).clamp(0.0, 1.0) * 255.0 + 0.5) as u8),
    }
}
/// The other way. `src` has the opacity when the plug-in leaves it out.
unsafe fn write(p: &Pixels, src: *const u16, to: *mut u16, w: usize, h: usize, f: Format, straight: bool) {
    let row = f.row(w);
    let bare = src.is_null();
    let (from, old, to) = (At(p.0.as_ptr() as *mut u8), At(src as *mut half::f16), At(to as *mut half::f16));
    rows(h, |y| unsafe {
        let b = from.row((h - 1 - y) * row, row);
        let n = w * f.parts;
        let mut a = vec![0f32; w * 4];
        let get = |i: usize| match f.depth {
            Depth::Float => bytemuck::cast_slice::<u8, f32>(&b[..n * 4])[i],
            Depth::Half => half::f16::from_bits(bytemuck::cast_slice::<u8, u16>(&b[..n * 2])[i]).to_f32(),
            Depth::Short => bytemuck::cast_slice::<u8, u16>(&b[..n * 2])[i] as f32 / 65535.0,
            Depth::Byte => b[i] as f32 / 255.0,
        };
        match f.parts {
            4 if f.depth == Depth::Float => a.copy_from_slice(bytemuck::cast_slice(&b[..n * 4])),
            4 => a.iter_mut().enumerate().for_each(|(i, v)| *v = get(i)),
            _ if bare => a.chunks_exact_mut(4).enumerate().for_each(|(i, v)| {
                (0..3).for_each(|k| v[k] = get(i * f.parts + k % f.parts));
                v[3] = if f.parts == 1 { v[0] } else { 1.0 };
            }),
            _ => {
                old.row(y * w * 4, w * 4).convert_to_f32_slice(&mut a);
                for (i, v) in a.chunks_exact_mut(4).enumerate() {
                    if f.parts == 3 {
                        (0..3).for_each(|k| v[k] = get(i * 3 + k));
                    } else {
                        // Only the opacity was made: it cuts the picture.
                        let (k, was) = (get(i), v[3]);
                        let by = if was > 0.0 { k / was } else { 0.0 };
                        v[..3].iter_mut().for_each(|v| *v *= by);
                        v[3] = k;
                    }
                }
            }
        }
        if straight && f.parts == 4 {
            a.chunks_exact_mut(4).for_each(|v| (0..3).for_each(|k| v[k] *= v[3]));
        }
        // A single wrong number would spread through every blur that follows.
        a.iter_mut().filter(|v| !v.is_finite()).for_each(|v| *v = 0.0);
        to.row(y * w * 4, w * 4).convert_from_f32_slice(&a);
    });
}

// ---- the plug-in reads and changes its settings ------------------------------------------------
type ParH = *const Par;
unsafe extern "C" fn par_define(e: EffectH, kind: *const c_char, name: *const c_char, to: *mut PropsH) -> St {
    let Some(x) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    let (kind, name) = unsafe { (text(kind), text(name)) };
    if x.par(&name).is_some() {
        return EXISTS;
    }
    let sort = sort_of(&kind);
    if sort == Sort::Other && kind != "OfxParamTypePage" {
        return UNSUPPORTED;
    }
    let p = Props::default();
    p.texts("OfxPropType", &["OfxTypeParameter"]).texts("OfxParamPropType", &[&kind]).texts("OfxPropName", &[&name]);
    for k in ["OfxPropLabel", "OfxPropShortLabel", "OfxPropLongLabel", "OfxParamPropScriptName"] {
        p.texts(k, &[&name]);
    }
    p.texts("OfxParamPropHint", &[""]).texts("OfxParamPropParent", &[""]).ints("OfxParamPropEnabled", &[1]);
    p.ints("OfxParamPropSecret", &[0]).ptr("OfxParamPropDataPtr", null()).texts("OfxPropIcon", &["", ""]);
    let par =
        Box::new(Par { props: p, name, sort, of: e, val: Mutex::new(Val::Nums(vec![])), start: Mutex::default(), held: Mutex::default() });
    let p = &par.props;
    let n = par.dims();
    let moves = matches!(sort, Sort::Num(_) | Sort::Int(_));
    if n > 0 || sort == Sort::Text {
        p.ints("OfxParamPropAnimates", &[moves as i32]).ints("OfxParamPropIsAnimating", &[0]).ints("OfxParamPropIsAutoKeying", &[0]);
        p.ints("OfxParamPropPersistant", &[1]).ints("OfxParamPropEvaluateOnChange", &[1]).ints("OfxParamPropPluginMayWrite", &[0]);
        p.texts("OfxParamPropCacheInvalidation", &["OfxParamInvalidateValueChange"]).ints("OfxParamPropCanUndo", &[1]);
    }
    if sort == Sort::Text {
        p.texts("OfxParamPropDefault", &[""]).texts("OfxParamPropStringMode", &["OfxParamStringIsSingleLine"]);
        p.ints("OfxParamPropStringFilePathExists", &[1]).ptr("OfxParamPropCustomCallbackV1", null());
    }
    let names = if let Sort::Color(_) = sort { ["r", "g", "b", "a"] } else { ["x", "y", "z", "w"] };
    match sort {
        Sort::Int(_) => {
            p.ints("OfxParamPropDefault", &vec![0; n]).texts("OfxParamPropDimensionLabel", &names[..n]);
            for (k, v) in [("Min", i32::MIN), ("Max", i32::MAX), ("DisplayMin", i32::MIN), ("DisplayMax", i32::MAX)] {
                p.ints(&format!("OfxParamProp{k}"), &vec![v; n]);
            }
        }
        Sort::Num(_) | Sort::Color(_) => {
            p.nums("OfxParamPropDefault", &vec![0.0; n]).texts("OfxParamPropDimensionLabel", &names[..n]);
            let (lo, hi) = if let Sort::Color(_) = sort { (0.0, 1.0) } else { (f64::MIN, f64::MAX) };
            for (k, v) in [("Min", lo), ("Max", hi), ("DisplayMin", lo), ("DisplayMax", hi)] {
                p.nums(&format!("OfxParamProp{k}"), &vec![v; n]);
            }
            p.nums("OfxParamPropIncrement", &vec![1.0; n]).ints("OfxParamPropDigits", &vec![2; n]);
            p.texts("OfxParamPropDoubleType", &["OfxParamDoubleTypePlain"]).ints("OfxParamPropShowTimeMarker", &[0]);
            p.texts("OfxParamPropDefaultCoordinateSystem", &["OfxParamCoordinatesCanonical"]);
            p.ints("OfxParamPropHasHostOverlayHandle", &[(n == 2) as i32]).ints("kOfxParamPropUseHostOverlayHandle", &[0]);
        }
        Sort::Bool | Sort::Choice => {
            p.ints("OfxParamPropDefault", &[0]).texts("OfxParamPropChoiceOption", &[]);
        }
        Sort::Group => _ = p.ints("OfxParamPropGroupOpen", &[1]),
        Sort::Other => _ = p.texts("OfxParamPropPageChild", &[]),
        Sort::Curves => {
            p.ints("OfxParamPropParametricDimension", &[1]).nums("OfxParamPropParametricUIColour", &[]);
            p.nums("OfxParamPropParametricRange", &[0.0, 1.0]).ptr("OfxParamPropParametricInteractBackground", null());
            p.ints("OfxParamPropAnimates", &[0]).ints("OfxParamPropIsAnimating", &[0]).ints("OfxParamPropIsAutoKeying", &[0]);
        }
        _ => {}
    }
    if !to.is_null() {
        unsafe { *to = p };
    }
    lock(&x.pars).push(par);
    OK
}
unsafe extern "C" fn par_handle(e: EffectH, name: *const c_char, to: *mut ParH, props: *mut PropsH) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    let name = unsafe { text(name) };
    let Some(p) = e.par(&name) else { return missed("setting", &name) };
    unsafe {
        if !to.is_null() {
            *to = p;
        }
        if !props.is_null() {
            *props = &(*p).props;
        }
    }
    OK
}
unsafe extern "C" fn set_props(e: EffectH, to: *mut PropsH) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    unsafe { *to = &e.set };
    OK
}
unsafe extern "C" fn par_props(p: ParH, to: *mut PropsH) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    unsafe { *to = &p.props };
    OK
}
/// Writes numbers to the places that the plug-in named.
unsafe fn tell(p: ParH, a: &mut VaList, f: impl Fn(&Par, usize) -> f64) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    unsafe {
        if p.sort == Sort::Text {
            let t = if let Val::Text(t) = &*lock(&p.val) { c(t) } else { CString::default() };
            let to: *mut *const c_char = a.next_arg();
            let mut h = lock(&p.held);
            *to = t.as_ptr();
            h.push(t);
            if h.len() > 64 {
                h.remove(0);
            }
            return OK;
        }
        let whole = !matches!(p.sort, Sort::Num(_) | Sort::Color(_));
        for i in 0..p.dims() {
            let v = f(p, i);
            if whole {
                let to: *mut c_int = a.next_arg();
                *to = v as c_int;
            } else {
                let to: *mut f64 = a.next_arg();
                *to = v;
            }
        }
    }
    if p.dims() > 0 { OK } else { UNSUPPORTED }
}
unsafe extern "C" fn par_get(p: ParH, mut a: ...) -> St {
    if p.is_null() {
        return BAD_HANDLE;
    }
    let t = lock(&unsafe { &*(*p).of }.now).t;
    unsafe { tell(p, &mut a, |p, i| p.at(i, t)) }
}
unsafe extern "C" fn par_get_at(p: ParH, t: f64, mut a: ...) -> St {
    unsafe { tell(p, &mut a, |p, i| p.at(i, t)) }
}
unsafe extern "C" fn par_slope(p: ParH, t: f64, mut a: ...) -> St {
    unsafe { tell(p, &mut a, |p, i| (p.at(i, t + 0.01) - p.at(i, t - 0.01)) / 0.02) }
}
unsafe extern "C" fn par_sum(p: ParH, from: f64, to: f64, mut a: ...) -> St {
    unsafe {
        tell(p, &mut a, |p, i| {
            let n = ((to - from).abs() * 4.0).ceil().clamp(1.0, 20000.0);
            let d = (to - from) / n;
            (0..n as usize).map(|k| p.at(i, from + (k as f64 + 0.5) * d) * d).sum()
        })
    }
}
unsafe fn put(p: ParH, t: Option<f64>, a: &mut VaList) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    unsafe {
        if p.sort == Sort::Text {
            *lock(&p.val) = Val::Text(text(a.next_arg()));
            return OK;
        }
        let whole = !matches!(p.sort, Sort::Num(_) | Sort::Color(_));
        for i in 0..p.dims() {
            let v = if whole { a.next_arg::<c_int>() as f64 } else { a.next_arg::<f64>() };
            p.put(i, t, v);
        }
    }
    if p.dims() > 0 { OK } else { UNSUPPORTED }
}
unsafe extern "C" fn par_set(p: ParH, mut a: ...) -> St {
    unsafe { put(p, None, &mut a) }
}
unsafe extern "C" fn par_set_at(p: ParH, t: f64, mut a: ...) -> St {
    unsafe { put(p, Some(t), &mut a) }
}
unsafe extern "C" fn key_count(p: ParH, n: *mut u32) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    unsafe { *n = p.keys().len() as u32 };
    OK
}
unsafe extern "C" fn key_time(p: ParH, i: u32, t: *mut f64) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    let Some(k) = p.keys().get(i as usize).copied() else { return BAD_INDEX };
    unsafe { *t = k };
    OK
}
unsafe extern "C" fn key_index(p: ParH, t: f64, way: c_int, i: *mut c_int) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    let k = p.keys();
    let hit = match way.signum() {
        0 => k.iter().position(|k| (k - t).abs() < 1e-6),
        1 => k.iter().position(|k| *k > t + 1e-6),
        _ => k.iter().rposition(|k| *k < t - 1e-6),
    };
    let Some(hit) = hit else { return FAILED };
    unsafe { *i = hit as c_int };
    OK
}
unsafe extern "C" fn key_delete(p: ParH, t: f64) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    p.change_keys(|k| k.retain(|k| (k.t - t).abs() > 1e-6));
    OK
}
unsafe extern "C" fn keys_delete(p: ParH) -> St {
    let Some(p) = (unsafe { p.as_ref() }) else { return BAD_HANDLE };
    p.change_keys(|k| k.clear());
    OK
}
unsafe extern "C" fn par_copy(to: ParH, from: ParH, by: f64, range: *const [f64; 2]) -> St {
    let (Some(to), Some(from)) = (unsafe { (to.as_ref(), from.as_ref()) }) else { return BAD_HANDLE };
    if to.sort != from.sort {
        return FAILED;
    }
    let v = lock(&from.val).clone();
    *lock(&to.val) = v;
    let r = unsafe { range.as_ref() }.copied().unwrap_or([f64::MIN, f64::MAX]);
    to.change_keys(|k| {
        k.retain(|k| k.t >= r[0] && k.t <= r[1]);
        k.iter_mut().for_each(|k| k.t += by);
    });
    OK
}
unsafe extern "C" fn edit_begin(_e: EffectH, _name: *const c_char) -> St {
    OK
}
unsafe extern "C" fn edit_end(_e: EffectH) -> St {
    OK
}

// ---- curves. A plug-in can use and change them, the interface can't.
fn curve<T>(p: ParH, i: c_int, f: impl FnOnce(&mut Vec<[f64; 2]>) -> Option<T>) -> Result<T, St> {
    let p = unsafe { p.as_ref() }.filter(|p| p.sort == Sort::Curves).ok_or(BAD_HANDLE)?;
    let n = p.props.num("OfxParamPropParametricDimension", 0).unwrap_or(1.0).clamp(1.0, 64.0) as usize;
    let grow = |l: &mut Curves| l.resize(n, vec![]);
    let mut v = lock(&p.val);
    if !matches!(*v, Val::Curves(_)) {
        *v = Val::Curves(vec![]);
    }
    let Val::Curves(l) = &mut *v else { return Err(FAILED) };
    grow(l);
    let r = f(l.get_mut(i.max(0) as usize).ok_or(BAD_INDEX)?).ok_or(BAD_INDEX)?;
    // While it describes itself, the changes are the usual values.
    if p.props.str("OfxPropType") == "OfxTypeParameter" {
        *lock(&p.start) = l.clone();
    }
    Ok(r)
}
fn done<T>(r: Result<T, St>) -> St {
    r.map_or_else(|e| e, |_| OK)
}
/// A smooth line through the points that never swings past them.
fn along(l: &[[f64; 2]], x: f64) -> f64 {
    let Some(i) = l.iter().position(|p| p[0] > x) else { return l.last().map_or(x, |p| p[1]) };
    if i == 0 {
        return l[0][1];
    }
    let slope = |a: usize| (l[a + 1][1] - l[a][1]) / (l[a + 1][0] - l[a][0]).max(1e-9);
    let at = |k: usize| match k {
        0 => slope(0),
        k if k == l.len() - 1 => slope(k - 1),
        k if slope(k - 1) * slope(k) <= 0.0 => 0.0,
        k => 2.0 / (1.0 / slope(k - 1) + 1.0 / slope(k)),
    };
    let (a, b) = (l[i - 1], l[i]);
    let w = (b[0] - a[0]).max(1e-9);
    let t = (x - a[0]) / w;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * a[1] + (t3 - 2.0 * t2 + t) * w * at(i - 1) + (3.0 * t2 - 2.0 * t3) * b[1] + (t3 - t2) * w * at(i)
}
unsafe extern "C" fn curve_at(p: ParH, i: c_int, _t: f64, x: f64, to: *mut f64) -> St {
    done(curve(p, i, |l| Some(along(l, x))).map(|v| unsafe { *to = v }))
}
unsafe extern "C" fn points(p: ParH, i: c_int, _t: f64, n: *mut c_int) -> St {
    done(curve(p, i, |l| Some(l.len())).map(|v| unsafe { *n = v as c_int }))
}
unsafe extern "C" fn point(p: ParH, i: c_int, _t: f64, n: c_int, x: *mut f64, y: *mut f64) -> St {
    done(curve(p, i, |l| l.get(n as usize).copied()).map(|v| unsafe { (*x, *y) = (v[0], v[1]) }))
}
unsafe extern "C" fn point_set(p: ParH, i: c_int, _t: f64, n: c_int, x: f64, y: f64, _key: bool) -> St {
    done(curve(p, i, |l| {
        *l.get_mut(n as usize)? = [x, y];
        l.sort_by(|a, b| a[0].total_cmp(&b[0]));
        Some(())
    }))
}
unsafe extern "C" fn point_add(p: ParH, i: c_int, _t: f64, x: f64, y: f64, _key: bool) -> St {
    done(curve(p, i, |l| {
        l.retain(|p| p[0] != x);
        l.push([x, y]);
        l.sort_by(|a, b| a[0].total_cmp(&b[0]));
        Some(())
    }))
}
unsafe extern "C" fn point_drop(p: ParH, i: c_int, n: c_int) -> St {
    done(curve(p, i, |l| ((n as usize) < l.len()).then(|| l.remove(n as usize))))
}
unsafe extern "C" fn points_drop(p: ParH, i: c_int) -> St {
    done(curve(p, i, |l| Some(l.clear())))
}

// ---- threads -----------------------------------------------------------------------------------
type Work = unsafe extern "C" fn(u32, u32, *mut c_void);
thread_local! { static WHICH: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
unsafe extern "C" fn many(f: Work, n: u32, arg: *mut c_void) -> St {
    if WHICH.get().is_some() {
        return EXISTS;
    }
    let n = if n == 0 { threads() as u32 } else { n.min(threads() as u32) };
    let arg = At(arg as *mut u8);
    std::thread::scope(|s| {
        for i in 0..n {
            let arg = &arg;
            s.spawn(move || {
                WHICH.set(Some(i));
                unsafe { f(i, n, arg.0 as *mut c_void) }
            });
        }
    });
    OK
}
unsafe extern "C" fn cores(n: *mut u32) -> St {
    unsafe { *n = if WHICH.get().is_some() { 1 } else { threads() as u32 } };
    OK
}
unsafe extern "C" fn which(n: *mut u32) -> St {
    unsafe { *n = WHICH.get().unwrap_or(0) };
    OK
}
unsafe extern "C" fn is_spawned() -> c_int {
    WHICH.get().is_some() as c_int
}
#[derive(Default)]
struct Gate {
    by: Mutex<(Option<std::thread::ThreadId>, u32)>,
    free: Condvar,
}
unsafe extern "C" fn gate_new(to: *mut *const Gate, n: c_int) -> St {
    let g = Gate::default();
    if n > 0 {
        *lock(&g.by) = (Some(std::thread::current().id()), n as u32);
    }
    unsafe { *to = Box::into_raw(Box::new(g)) };
    OK
}
unsafe extern "C" fn gate_drop(g: *mut Gate) -> St {
    if !g.is_null() {
        drop(unsafe { Box::from_raw(g) });
    }
    OK
}
unsafe fn gate_take(g: *const Gate, wait: bool) -> St {
    let Some(g) = (unsafe { g.as_ref() }) else { return BAD_HANDLE };
    let me = Some(std::thread::current().id());
    let mut b = lock(&g.by);
    while b.1 > 0 && b.0 != me {
        if !wait {
            return FAILED;
        }
        b = g.free.wait(b).unwrap_or_else(|e| e.into_inner());
    }
    *b = (me, b.1 + 1);
    OK
}
unsafe extern "C" fn gate_lock(g: *const Gate) -> St {
    unsafe { gate_take(g, true) }
}
unsafe extern "C" fn gate_try(g: *const Gate) -> St {
    unsafe { gate_take(g, false) }
}
unsafe extern "C" fn gate_open(g: *const Gate) -> St {
    let Some(g) = (unsafe { g.as_ref() }) else { return BAD_HANDLE };
    let mut b = lock(&g.by);
    b.1 = b.1.saturating_sub(1);
    if b.1 == 0 {
        g.free.notify_one();
    }
    OK
}

// ---- messages, progress and time -------------------------------------------------------------------
/// Fills in the values of a text the way that C does.
unsafe fn filled(f: *const c_char, a: &mut VaList) -> String {
    let f = unsafe { text(f) };
    let mut out = String::new();
    let mut it = f.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let (mut wide, mut digits) = (0, None);
        loop {
            let Some(k) = it.next() else { return out };
            unsafe {
                match k {
                    '%' => out.push('%'),
                    '0'..='9' if digits.is_some() => {
                        digits = digits.map(|d: usize| (d * 10 + k as usize - '0' as usize).min(30));
                        continue;
                    }
                    '.' => {
                        digits = Some(0);
                        continue;
                    }
                    '*' => {
                        a.next_arg::<c_int>();
                        continue;
                    }
                    '0'..='9' | '-' | '+' | ' ' | '#' | 'h' => continue,
                    // "long" has 4 bytes on Windows and 8 on Linux.
                    'l' => {
                        wide += 1;
                        continue;
                    }
                    'z' | 'j' | 't' | 'q' => {
                        wide = 2;
                        continue;
                    }
                    'd' | 'i' | 'u' | 'x' | 'X' | 'c' => {
                        let long = wide > 1 || wide == 1 && !cfg!(windows);
                        let v = if long { a.next_arg::<i64>() } else { a.next_arg::<c_int>() as i64 };
                        match k {
                            'c' => out.push(v as u8 as char),
                            'x' | 'X' => out += &format!("{v:x}"),
                            'u' if !long => out += &(v as u32).to_string(),
                            _ => out += &v.to_string(),
                        }
                    }
                    'f' | 'F' | 'e' | 'E' | 'g' | 'G' => {
                        let v = a.next_arg::<f64>();
                        out += &if matches!(k, 'g' | 'G') { v.to_string() } else { format!("{v:.*}", digits.unwrap_or(6)) };
                    }
                    's' => {
                        let t = text(a.next_arg());
                        out += &t.chars().take(digits.unwrap_or(4000)).collect::<String>();
                    }
                    'p' => _ = a.next_arg::<*const c_void>(),
                    // Nobody knows how large an unknown value is, so the rest can't be read.
                    _ => return out,
                }
            }
            break;
        }
    }
    out
}
/// Messages that come while a plug-in is loaded or described belong to no effect.
static LOOSE: Mutex<Vec<String>> = Mutex::new(vec![]);
unsafe fn heard(e: *const c_void, kind: &str, t: String) -> St {
    let t = t.trim().to_string();
    if t.is_empty() || kind == "OfxMessageLog" {
        return OK;
    }
    match unsafe { (e as EffectH).as_ref() } {
        Some(e) => lock(&e.says).push((kind == "OfxMessageError" || kind == "OfxMessageFatal", t)),
        None => lock(&LOOSE).push(t),
    }
    // Nobody can answer here, so a question gets the careful answer.
    if kind == "OfxMessageQuestion" { NO } else { OK }
}
unsafe extern "C" fn message(e: *const c_void, kind: *const c_char, _id: *const c_char, f: *const c_char, mut a: ...) -> St {
    unsafe { heard(e, &text(kind), filled(f, &mut a)) }
}
unsafe extern "C" fn pin(e: *const c_void, _kind: *const c_char, _id: *const c_char, f: *const c_char, mut a: ...) -> St {
    let t = unsafe { filled(f, &mut a) };
    let Some(e) = (unsafe { (e as EffectH).as_ref() }) else { return BAD_HANDLE };
    *lock(&e.pinned) = Some(t).filter(|t| !t.trim().is_empty());
    OK
}
unsafe extern "C" fn unpin(e: *const c_void) -> St {
    let Some(e) = (unsafe { (e as EffectH).as_ref() }) else { return BAD_HANDLE };
    *lock(&e.pinned) = None;
    OK
}
unsafe extern "C" fn progress_start(_e: *const c_void, _t: *const c_char) -> St {
    OK
}
unsafe extern "C" fn progress_start2(_e: *const c_void, _t: *const c_char, _id: *const c_char) -> St {
    OK
}
unsafe extern "C" fn progress(_e: *const c_void, _v: f64) -> St {
    // The editor waits for as long as something moves.
    crate::filmhost::alive();
    OK
}
unsafe extern "C" fn progress_end(_e: *const c_void) -> St {
    OK
}
unsafe extern "C" fn time_get(e: EffectH, t: *mut f64) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    unsafe { *t = lock(&e.now).t };
    OK
}
unsafe extern "C" fn time_go(_e: EffectH, _t: f64) -> St {
    FAILED
}
unsafe extern "C" fn time_range(e: EffectH, a: *mut f64, b: *mut f64) -> St {
    let Some(e) = (unsafe { e.as_ref() }) else { return BAD_HANDLE };
    unsafe { (*a, *b) = (0.0, (lock(&e.now).dur - 1.0).max(0.0)) };
    OK
}

// ---- what the app offers -----------------------------------------------------------------------------
/// The lists of functions, each in the order of its header.
struct Table(&'static [*const ()]);
unsafe impl Sync for Table {}
macro_rules! table { ($($f:expr),* $(,)?) => { Table(&[$($f as *const ()),*]) }; }
static PROPERTIES: Table = table![
    set_ptr, set_text, set_num, set_int, set_ptr_n, set_text_n, set_num_n, set_int_n, get_ptr, get_text, get_num, get_int, get_ptr_n,
    get_text_n, get_num_n, get_int_n, prop_reset, prop_len
];
static IMAGES: Table = table![
    fx_props,
    fx_pars,
    clip_define,
    clip_handle,
    clip_props,
    clip_image,
    image_done,
    clip_area,
    stop,
    room,
    room_done,
    room_lock,
    room_unlock
];
static SETTINGS: Table = table![
    par_define,
    par_handle,
    set_props,
    par_props,
    par_get,
    par_get_at,
    par_slope,
    par_sum,
    par_set,
    par_set_at,
    key_count,
    key_time,
    key_index,
    key_delete,
    keys_delete,
    par_copy,
    edit_begin,
    edit_end
];
static CURVES: Table = table![curve_at, points, point, point_set, point_add, point_drop, points_drop];
static MEMORIES: Table = table![memory, room_done];
static THREADS: Table = table![many, cores, which, is_spawned, gate_new, gate_drop, gate_lock, gate_open, gate_try];
static MESSAGES: Table = table![message, pin, unpin];
static PROGRESS: Table = table![progress_start, progress, progress_end];
static PROGRESS2: Table = table![progress_start2, progress, progress_end];
static TIMES: Table = table![time_get, time_go, time_range];
unsafe extern "C" fn suite(_h: PropsH, name: *const c_char, v: c_int) -> *const c_void {
    let name = unsafe { text(name) };
    let t = match (name.as_str(), v) {
        ("OfxPropertySuite", 1) => &PROPERTIES,
        ("OfxImageEffectSuite", 1) => &IMAGES,
        ("OfxParameterSuite", 1) => &SETTINGS,
        ("OfxParametricParameterSuite", 1) => &CURVES,
        ("OfxMemorySuite", 1) => &MEMORIES,
        ("OfxMultiThreadSuite", 1) => &THREADS,
        ("OfxMessageSuite", 1 | 2) => &MESSAGES,
        ("OfxProgressSuite", 1) => &PROGRESS,
        ("OfxProgressSuite", 2) => &PROGRESS2,
        ("OfxTimeLineSuite", 1) => &TIMES,
        _ => return null(),
    };
    t.0.as_ptr() as *const c_void
}
#[repr(C)]
struct Host {
    props: PropsH,
    suite: unsafe extern "C" fn(PropsH, *const c_char, c_int) -> *const c_void,
}
unsafe impl Sync for Host {}
unsafe impl Send for Host {}
const CONTEXTS: [&str; 3] = ["OfxImageEffectContextFilter", "OfxImageEffectContextGeneral", "OfxImageEffectContextGenerator"];
const NOT_ON_CHIPS: [&str; 4] = ["Cuda", "Metal", "OpenCL", "OpenGL"];
fn host() -> &'static Host {
    static H: OnceLock<Host> = OnceLock::new();
    H.get_or_init(|| {
        let p: &'static Props = Box::leak(Box::default());
        let v: Vec<i32> = env!("CARGO_PKG_VERSION").split(['.', '-']).filter_map(|v| v.parse().ok()).take(3).collect();
        p.texts("OfxPropType", &["OfxTypeImageEffectHost"]).texts("OfxPropName", &["org.motionpicturepro.MotionPicturePro"]);
        p.texts("OfxPropLabel", &["Motion Picture Pro"]).ints("OfxPropAPIVersion", &[1, 4]).ints("OfxPropVersion", &v);
        p.texts("OfxPropVersionLabel", &[env!("CARGO_PKG_VERSION")]).texts("OfxImageEffectPropSupportedContexts", &CONTEXTS);
        p.texts("OfxImageEffectPropSupportedComponents", &PARTS.map(|p| p.1));
        p.texts("OfxImageEffectPropSupportedPixelDepths", &Depth::ALL.map(|d| d.1));
        p.texts("OfxImageEffectHostPropNativeOrigin", &["kOfxImageEffectHostPropNativeOriginBottomLeft"]);
        for (k, v) in [
            ("OfxImageEffectHostPropIsBackground", 0),
            ("OfxImageEffectPropSupportsOverlays", 0),
            ("OfxImageEffectPropSupportsMultiResolution", 1),
            ("OfxImageEffectPropSupportsTiles", 0),
            ("OfxImageEffectPropTemporalClipAccess", 1),
            ("OfxImageEffectPropMultipleClipDepths", 0),
            ("OfxImageEffectPropSupportsMultipleClipPARs", 0),
            ("OfxImageEffectPropSetableFrameRate", 0),
            ("OfxImageEffectPropSetableFielding", 0),
            ("OfxImageEffectInstancePropSequentialRender", 2),
            ("OfxImageEffectPropRenderQualityDraft", 1),
            ("OfxParamHostPropSupportsStringAnimation", 0),
            ("OfxParamHostPropSupportsCustomInteract", 0),
            ("OfxParamHostPropSupportsChoiceAnimation", 0),
            ("OfxParamHostPropSupportsBooleanAnimation", 0),
            ("OfxParamHostPropSupportsCustomAnimation", 0),
            ("OfxParamHostPropSupportsParametricAnimation", 0),
            ("OfxParamHostPropSupportsStrChoice", 0),
            ("OfxParamHostPropSupportsStrChoiceAnimation", 0),
            ("OfxParamHostPropMaxParameters", -1),
            ("OfxParamHostPropMaxPages", 0),
        ] {
            p.ints(k, &[v]);
        }
        p.ints("OfxParamHostPropPageRowColumnCount", &[0, 0]).ptr("OfxPropHostOSHandle", null());
        for k in NOT_ON_CHIPS {
            p.texts(&format!("OfxImageEffectProp{k}RenderSupported"), &["false"]);
        }
        Host { props: p, suite }
    })
}

// ---- files ----------------------------------------------------------------------------------------------
type Entry = unsafe extern "C" fn(*const c_char, *const c_void, PropsH, PropsH) -> St;
#[repr(C)]
struct Raw {
    api: *const c_char,
    api_version: c_int,
    id: *const c_char,
    major: u32,
    minor: u32,
    set_host: unsafe extern "C" fn(*const Host),
    entry: Entry,
}
/// One plug-in of a file.
pub struct Plug {
    raw: &'static Raw,
    pub uid: String,
    dir: PathBuf,
    /// What it says about itself for the way it is used here, once that was asked.
    known: OnceLock<Res<(Box<Effect>, &'static str)>>,
}
unsafe impl Sync for Plug {}
unsafe impl Send for Plug {}
pub struct File {
    pub plugs: Vec<&'static Plug>,
}
/// The program inside a plug-in's folder.
pub fn program(p: &Path) -> PathBuf {
    if !p.is_dir() {
        return p.into();
    }
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    let n = n.strip_suffix(".bundle").unwrap_or(&n);
    p.join("Contents").join(if cfg!(windows) { "Win64" } else { "Linux-x86-64" }).join(n)
}
impl File {
    /// Loads the file for good, like `vst::File`.
    pub fn open(path: &Path) -> Res<File> {
        let f = program(path);
        if !f.exists() {
            return Err("It has no version for 64-bit Windows".into());
        }
        let lib = crate::vst::library(&f)?;
        unsafe {
            if let Ok(set) = lib.get::<unsafe extern "C" fn(*const Host) -> St>(b"OfxSetHost\0")
                && matches!(set(host()), FAILED)
            {
                return Err("It does not work in this app".into());
            }
            let no = |_| "It is not an OpenFX plug-in";
            let count = lib.get::<unsafe extern "C" fn() -> c_int>(b"OfxGetNumberOfPlugins\0").map_err(no)?;
            let get = lib.get::<unsafe extern "C" fn(c_int) -> *const Raw>(b"OfxGetPlugin\0").map_err(no)?;
            let mut plugs: Vec<&'static Plug> = vec![];
            for i in 0..count() {
                let Some(raw) = get(i).as_ref() else { continue };
                if text(raw.api) != "OfxImageEffectPluginAPI" || raw.api_version != 1 {
                    continue;
                }
                let new = Plug { raw, uid: text(raw.id), dir: path.into(), known: OnceLock::new() };
                // Some files also have older versions of the same effect.
                match plugs.iter_mut().find(|p| p.uid == new.uid) {
                    Some(p) if (p.raw.major, p.raw.minor) >= (raw.major, raw.minor) => {}
                    Some(p) => *p = Box::leak(Box::new(new)),
                    None => plugs.push(Box::leak(Box::new(new))),
                }
            }
            Ok(File { plugs })
        }
    }
    /// All effects, in the form that `looks.rs` reads. Those that can't be used come with the reason.
    pub fn list(&self) -> (Vec<Json>, Vec<String>) {
        let (mut l, mut bad) = (vec![], vec![]);
        for p in &self.plugs {
            match p.def() {
                Ok(j) => l.push(j),
                Err(e) => bad.push(format!("{}: {e}", p.uid)),
            }
        }
        (l, bad)
    }
}
impl Plug {
    fn call(&self, what: &str, e: *const Effect, give: Option<&Props>, take: Option<&Props>) -> St {
        let p = |p: Option<&Props>| p.map_or(null(), |p| p as PropsH);
        unsafe { (self.raw.entry)(c(what).as_ptr(), e as *const c_void, p(give), p(take)) }
    }
    fn known(&self) -> Res<(&Effect, &'static str)> {
        self.known.get_or_init(|| self.ask()).as_ref().map(|k| (&*k.0, k.1)).map_err(|e| e.clone())
    }
    fn ask(&self) -> Res<(Box<Effect>, &'static str)> {
        let good = |s: St| match s {
            OK | DEFAULT => Ok(()),
            MISSING | UNSUPPORTED => Err("It needs something that this app does not offer".to_string()),
            s => {
                let t = lock(&LOOSE).pop();
                Err(t.unwrap_or_else(|| format!("It could not start (error {s})")))
            }
        };
        unsafe { (self.raw.set_host)(host()) };
        good(self.call("OfxActionLoad", null(), None, None))?;
        let p = Props::default();
        p.texts("OfxPropType", &["OfxTypeImageEffect"]).texts("OfxPluginPropFilePath", &[&self.dir.to_string_lossy()]);
        for k in ["OfxPropLabel", "OfxPropShortLabel", "OfxPropLongLabel"] {
            p.texts(k, &[&self.uid]);
        }
        p.texts("OfxPropName", &[&self.uid]).texts("OfxPropIcon", &["", ""]).texts("OfxPropVersionLabel", &[""]);
        p.ints("OfxPropVersion", &[self.raw.major as i32, self.raw.minor as i32]).texts("OfxPropPluginDescription", &[""]);
        p.texts("OfxImageEffectPropSupportedContexts", &[]).texts("OfxImageEffectPropSupportedPixelDepths", &[]);
        p.texts("OfxImageEffectPluginPropGrouping", &[""]).texts("OfxImageEffectPropClipPreferencesSlaveParam", &[]);
        p.texts("OfxImageEffectPluginRenderThreadSafety", &["OfxImageEffectRenderInstanceSafe"]);
        for (k, v) in [
            ("OfxImageEffectPluginPropSingleInstance", 0),
            ("OfxImageEffectPluginPropHostFrameThreading", 0),
            ("OfxImageEffectPropSupportsMultiResolution", 1),
            ("OfxImageEffectPropSupportsTiles", 1),
            ("OfxImageEffectPropTemporalClipAccess", 0),
            ("OfxImageEffectPluginPropFieldRenderTwiceAlways", 1),
            ("OfxImageEffectPropMultipleClipDepths", 0),
            ("OfxImageEffectPropSupportsMultipleClipPARs", 0),
            ("OfxImageEffectInstancePropSequentialRender", 0),
        ] {
            p.ints(k, &[v]);
        }
        p.ptr("OfxImageEffectPluginPropOverlayInteractV1", null()).ptr("OfxImageEffectPluginPropOverlayInteractV2", null());
        for k in NOT_ON_CHIPS {
            p.texts(&format!("OfxImageEffectProp{k}RenderSupported"), &["false"]);
        }
        let d = Effect::new(p);
        good(self.call("OfxActionDescribe", &*d, None, None))?;
        let can = d.props.list("OfxImageEffectPropSupportedContexts");
        let way = CONTEXTS.into_iter().find(|c| can.iter().any(|x| x == c));
        let way = way.ok_or("It makes transitions or speed changes, which this app can't use as plug-ins yet")?;
        let e = Effect::new(d.props.clone());
        // Some plug-ins keep this one for as long as the program runs.
        Box::leak(d);
        good(self.call(
            "OfxImageEffectActionDescribeInContext",
            &*e,
            Some(Props::default().texts("OfxImageEffectPropContext", &[way])),
            None,
        ))?;
        // A mask is never connected. The app has masks of its own.
        let must =
            |c: &&Box<Clip>| c.name != "Output" && !["OfxImageClipPropOptional", "OfxImageClipPropIsMask"].iter().any(|k| c.props.on(k));
        if lock(&e.clips).iter().filter(must).count() > 1 {
            return Err("It needs more than one picture".into());
        }
        Ok((e, way))
    }
    fn def(&self) -> Res<Json> {
        let e = self.known()?.0;
        let mut pars: Vec<Json> = vec![];
        let mut grips: Vec<Json> = vec![];
        e.all().iter().for_each(|p| *lock(&p.val) = p.first());
        for p in e.all() {
            // Not only hidden ones are left out, but also those that the plug-in changes for itself.
            if e.hidden(p) && !matches!(p.sort, Sort::Group) {
                pars.extend(p.give().into_iter().map(|(k, v)| hidden(&k, &v)));
                continue;
            }
            let (group, open) = match e.par(&p.props.str("OfxParamPropParent")).map(|g| unsafe { &*g }) {
                Some(g) => (g.label(), g.props.on("OfxParamPropGroupOpen")),
                None => (String::new(), true),
            };
            let base = json!({ "group": group, "more": !open, "hint": p.props.str("OfxParamPropHint").trim() });
            let mut add = |j: Json| {
                let mut b = base.clone();
                b.as_object_mut().unwrap().extend(j.as_object().unwrap().clone());
                pars.push(b);
            };
            let label = p.label();
            let usual: Vec<(String, Value)> = p.give();
            match p.sort {
                Sort::Curves => add(json!({ "k": p.name, "label": label, "type": "curves", "def": usual[0].1 })),
                Sort::Button => add(json!({ "k": p.name, "label": label, "type": "button", "def": 0 })),
                Sort::Text => {
                    let kind = match p.props.str("OfxParamPropStringMode").as_str() {
                        _ if p.props.str("OfxParamPropType") == "OfxParamTypeCustom" => "none",
                        "OfxParamStringIsFilePath" => "file",
                        "OfxParamStringIsDirectoryPath" => "folder",
                        "OfxParamStringIsMultiLine" | "OfxParamStringIsRichTextFormat" => "lines",
                        "OfxParamStringIsLabel" => "note",
                        _ => "text",
                    };
                    add(json!({ "k": p.name, "label": label, "type": kind, "def": usual[0].1 }));
                }
                Sort::Bool => add(json!({ "k": p.name, "label": label, "type": "bool", "def": usual[0].1 })),
                Sort::Choice => add(json!({ "k": p.name, "label": label, "type": "select", "def": usual[0].1, "opts": options(p) })),
                Sort::Color(_) => {
                    add(json!({ "k": p.name, "label": label, "type": "color", "def": usual[0].1, "pick": true }));
                    if let Some((k, v)) = usual.get(1) {
                        add(json!({ "k": k, "label": format!("{label} opacity"), "min": 0, "max": 100, "def": v, "unit": "%" }));
                    }
                }
                Sort::Num(n) | Sort::Int(n) => {
                    let place = n == 2 && (0..2).all(|i| matches!(p.how(i), How::Side { .. } | How::Part { .. }));
                    let is_place =
                        p.props.str("OfxParamPropDoubleType").ends_with("Absolute") || p.props.on("kOfxParamPropUseHostOverlayHandle");
                    if place && is_place {
                        grips.push(json!({ "x": p.key(0), "y": p.key(1) }));
                    }
                    let names = p.props.list("OfxParamPropDimensionLabel");
                    for (i, (k, v)) in usual.iter().enumerate() {
                        let label =
                            if n == 1 { label.clone() } else { format!("{label} {}", names.get(i).map_or("", |s| s).to_uppercase()) };
                        let mut j = span(p, i, value(v));
                        j.as_object_mut().unwrap().extend([
                            ("k".into(), json!(k)),
                            ("label".into(), label.trim().into()),
                            ("def".into(), json!(v)),
                        ]);
                        add(j);
                    }
                }
                Sort::Group | Sort::Other => {}
            }
        }
        let p = &e.props;
        let group = p.str("OfxImageEffectPluginPropGrouping");
        let group = group.split(['/', '|', '\\']).map(str::trim).filter(|g| !g.is_empty()).collect::<Vec<_>>().join(", ");
        let name = [p.str("OfxPropLabel"), self.uid.clone()].into_iter().find(|n| !n.trim().is_empty()).unwrap_or_default();
        let about = p.str("OfxPropPluginDescription");
        let about = about.split(['\n', '\r']).map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let clip = e.input();
        let past = p.on("OfxImageEffectPropTemporalClipAccess") && clip.is_none_or(|c| c.props.on("OfxImageEffectPropTemporalClipAccess"));
        Ok(json!({
            "type": format!("{}{}", crate::looks::PLUG, self.uid), "name": name.trim(), "cat": group, "about": about, "params": pars,
            "grips": grips, "passes": [], "past": if past { json!("plug") } else { Json::Null },
            "plug": { "version": format!("{}.{}", self.raw.major, self.raw.minor), "makes": clip.is_none_or(|c| c.props.on("OfxImageClipPropOptional")) },
        }))
    }
}
fn value(v: &Value) -> f64 {
    if let Value::P(p) = v { p.at(0.0) } else { 0.0 }
}
fn hidden(k: &str, v: &Value) -> Json {
    json!({ "k": k, "label": "", "type": "none", "def": v })
}
fn options(p: &Par) -> Vec<String> {
    p.props.list("OfxParamPropChoiceOption")
}
/// How far the slider of a number goes.
fn span(p: &Par, i: usize, def: f64) -> Json {
    let get = |k: &str| p.props.num(&format!("OfxParamProp{k}"), i).filter(|v| v.abs() < 1e7);
    let whole = matches!(p.sort, Sort::Int(_));
    let h = p.how(i);
    if h != How::Plain {
        let place = matches!(h, How::Side { flip: true, .. }) || p.props.str("OfxParamPropDoubleType").ends_with("Absolute");
        let far = def.abs().max(100.0);
        return json!({ "min": if place || get("DisplayMin").or(get("Min")).is_some_and(|v| v >= 0.0) { 0.0 } else { -far }, "max": far, "step": 0.1, "unit": "%" });
    }
    let kind = p.props.str("OfxParamPropDoubleType");
    let (unit, usual) = match kind.strip_prefix("OfxParamDoubleType").unwrap_or("") {
        "Angle" => ("°", 180.0),
        "Scale" => ("", 4.0),
        _ => ("", if whole { 100.0 } else { 10.0 }),
    };
    let far = (def.abs() * 4.0).max(usual);
    let hi = get("DisplayMax").or(get("Max")).unwrap_or(far);
    let lo = get("DisplayMin").or(get("Min")).unwrap_or(if def < 0.0 || unit == "°" { -far } else { 0f64.min(hi - 1.0) });
    let (lo, hi) = if hi > lo { (lo.min(def), hi.max(def)) } else { (lo, lo + 1.0) };
    let wide = hi - lo;
    let step = if whole {
        1.0
    } else {
        // The step that the maker names is often the usual 1, which is far too coarse for a small range.
        let fine = 10f64.powf((wide / 1000.0).log10().ceil());
        get("Increment").filter(|s| *s > 0.0 && *s < wide / 100.0).unwrap_or(fine).min(1.0)
    };
    json!({ "min": lo, "max": hi, "step": step, "unit": unit })
}

// ---- at work -----------------------------------------------------------------------------------------------
/// One effect at work.
pub struct Unit {
    plug: &'static Plug,
    e: Box<Effect>,
    way: &'static str,
    /// The frame that a plug-in which needs every frame in its order has drawn last.
    run: Option<f64>,
}
/// What changed while the plug-in answered.
pub struct News {
    pub edits: Vec<(String, Value)>,
    pub hide: Vec<String>,
    pub off: Vec<String>,
    pub opts: Vec<(String, Vec<String>)>,
    pub note: Option<String>,
}
impl Unit {
    pub fn new(f: &File, uid: &str, l: &Params, size: [f64; 2], dur: f64, fps: f64, export: bool) -> Res<Unit> {
        let plug = f.plugs.iter().find(|p| p.uid == uid).ok_or("The file no longer has this effect")?;
        let (d, way) = plug.known()?;
        let e = Effect::new(d.props.clone());
        let me: *const Effect = &*e;
        *lock(&e.now) = Now { size, dur, fps, w: size[0] as usize, h: size[1] as usize, ..Default::default() };
        *lock(&e.pars) = d
            .all()
            .into_iter()
            .map(|p| {
                let props = p.props.clone();
                props.texts("OfxPropType", &["OfxTypeParameterInstance"]);
                let start = Mutex::new(lock(&p.start).clone());
                Box::new(Par {
                    props,
                    name: p.name.clone(),
                    sort: p.sort,
                    of: me,
                    val: Mutex::new(p.first()),
                    start,
                    held: Mutex::default(),
                })
            })
            .collect();
        *lock(&e.clips) = lock(&d.clips).iter().map(|c| Box::new(Clip { props: c.props.clone(), name: c.name.clone(), of: me })).collect();
        let p = &e.props;
        p.texts("OfxPropType", &["OfxTypeImageEffectInstance"]).texts("OfxImageEffectPropContext", &[way]);
        p.ptr("OfxPropInstanceData", null()).ptr("OfxImageEffectPropPluginHandle", plug.raw as *const Raw as *const c_void);
        p.ints("OfxPropIsInteractive", &[!export as i32]).nums("OfxImageEffectPropFrameRate", &[fps]);
        let mut u = Unit { plug, e, way, run: None };
        u.sized(size, dur);
        u.formats(d);
        u.take(l);
        match plug.call("OfxActionCreateInstance", me, None, None) {
            OK | DEFAULT => {}
            s => {
                let t = u.says().into_iter().next().map(|s| s.1);
                // It never came to life, so it must not be ended either.
                u.way = "";
                return Err(t.unwrap_or_else(|| format!("It could not start (error {s})")));
            }
        }
        u.prefer();
        Ok(u)
    }
    fn sized(&mut self, size: [f64; 2], dur: f64) {
        let p = &self.e.props;
        p.nums("OfxImageEffectPropProjectSize", &size).nums("OfxImageEffectPropProjectExtent", &size);
        p.nums("OfxImageEffectPropProjectOffset", &[0.0, 0.0]).nums("OfxImageEffectPropPixelAspectRatio", &[1.0]);
        p.nums("OfxImageEffectInstancePropEffectDuration", &[dur]);
        for c in lock(&self.e.clips).iter() {
            c.props.nums("OfxImageEffectPropFrameRange", &[0.0, dur - 1.0]).nums("OfxImageEffectPropUnmappedFrameRange", &[0.0, dur - 1.0]);
        }
    }
    /// Picks the best format that the plug-in knows, and tells its clips about it.
    fn formats(&mut self, d: &Effect) {
        let l = d.props.list("OfxImageEffectPropSupportedPixelDepths");
        let depth = Depth::ALL.iter().find(|d| l.iter().any(|x| x == d.1)).map_or(Depth::Float, |d| d.0);
        let source = self.e.input().map(|c| c.name.clone());
        let mut n = lock(&self.e.now);
        for c in lock(&self.e.clips).iter() {
            let l = c.props.list("OfxImageEffectPropSupportedComponents");
            let parts = PARTS.iter().find(|p| l.iter().any(|x| x == p.1)).map_or(4, |p| p.0);
            let f = Format { depth, parts };
            let on = c.name == "Output" || Some(&c.name) == source.as_ref();
            if c.name == "Output" {
                n.output = f;
            } else if on {
                n.source = f;
            }
            let p = &c.props;
            p.ints("OfxImageClipPropConnected", &[on as i32])
                .texts("OfxImageEffectPropPixelDepth", &[if on { depth.row().1 } else { "OfxBitDepthNone" }]);
            p.texts("OfxImageEffectPropComponents", &[if on { parts_name(parts) } else { "OfxImageComponentNone" }]);
            p.texts("OfxImageClipPropUnmappedPixelDepth", &[if on { "OfxBitDepthFloat" } else { "OfxBitDepthNone" }]);
            p.texts("OfxImageClipPropUnmappedComponents", &[if on { PARTS[0].1 } else { "OfxImageComponentNone" }]);
            p.texts("OfxImageEffectPropPreMultiplication", &[mult(f)]).nums("OfxImagePropPixelAspectRatio", &[1.0]);
            p.nums("OfxImageEffectPropFrameRate", &[n.fps]).nums("OfxImageEffectPropUnmappedFrameRate", &[n.fps]);
            p.texts("OfxImageClipPropFieldOrder", &["OfxFieldNone"]).ints("OfxImageClipPropContinuousSamples", &[0]);
        }
    }
    /// Asks the plug-in what it wants to get, and what it gives back.
    fn prefer(&mut self) {
        let p = Props::default();
        let (source, output, fps) = {
            let n = lock(&self.e.now);
            (n.source, n.output, n.fps)
        };
        for c in lock(&self.e.clips).iter() {
            let f = if c.name == "Output" { output } else { source };
            p.texts(&format!("OfxImageClipPropComponents_{}", c.name), &[parts_name(f.parts)]);
            p.texts(&format!("OfxImageClipPropDepth_{}", c.name), &[f.depth.row().1])
                .nums(&format!("OfxImageClipPropPAR_{}", c.name), &[1.0]);
        }
        p.nums("OfxImageEffectPropFrameRate", &[fps]).texts("OfxImageClipPropFieldOrder", &["OfxFieldNone"]);
        p.texts("OfxImageEffectPropPreMultiplication", &[mult(output)]).ints("OfxImageClipPropContinuousSamples", &[0]);
        p.ints("OfxImageEffectFrameVarying", &[0]);
        if self.plug.call("OfxImageEffectActionGetClipPreferences", &*self.e, None, Some(&p)) != OK {
            return;
        }
        let input = self.e.input().map(|c| c.name.clone());
        let mut n = lock(&self.e.now);
        for c in lock(&self.e.clips).iter() {
            let out = c.name == "Output";
            if !out && Some(&c.name) != input.as_ref() {
                continue;
            }
            let mut f = if out { n.output } else { n.source };
            let (parts, depth) =
                (p.str(&format!("OfxImageClipPropComponents_{}", c.name)), p.str(&format!("OfxImageClipPropDepth_{}", c.name)));
            f.parts = PARTS.iter().find(|p| p.1 == parts).map_or(f.parts, |p| p.0);
            f.depth = Depth::ALL.iter().find(|d| d.1 == depth).map_or(f.depth, |d| d.0);
            c.props.texts("OfxImageEffectPropComponents", &[parts_name(f.parts)]).texts("OfxImageEffectPropPixelDepth", &[f.depth.row().1]);
            if out {
                n.output = f;
            } else {
                n.source = f;
            }
        }
        n.straight = p.str("OfxImageEffectPropPreMultiplication") == "OfxImageAlphaUnPremultiplied";
    }
    fn says(&self) -> Vec<(bool, String)> {
        std::mem::take(&mut *lock(&self.e.says))
    }
    /// What the plug-in wants to tell since the last time. Errors are marked.
    pub fn messages(&self) -> Vec<(bool, String)> {
        self.says()
    }
    /// Takes over the settings of the project.
    pub fn take(&mut self, l: &Params) {
        for p in self.e.all() {
            p.take(l);
            let moves = matches!(&*lock(&p.val), Val::Nums(l) if l.iter().any(|p| p.animated()));
            if p.dims() > 0 {
                p.props.ints("OfxParamPropIsAnimating", &[moves as i32]);
            }
        }
    }
    fn all(&self) -> Vec<(String, Value)> {
        self.e.all().iter().flat_map(|p| p.give()).collect()
    }
    fn args(&self, t: f64) -> Props {
        let n = lock(&self.e.now);
        let p = Props::default();
        p.nums("OfxPropTime", &[t]).nums("OfxImageEffectPropRenderScale", &[n.scale; 2]);
        p
    }
    /// The user has changed settings. The plug-in may change others because of that.
    pub fn edited(&mut self, l: &Params, t: f64) -> News {
        lock(&self.e.now).t = t;
        let was: Vec<Val> = self.e.all().iter().map(|p| lock(&p.val).clone()).collect();
        self.take(l);
        let new: Vec<&Par> = self.e.all().into_iter().zip(&was).filter(|(p, w)| *lock(&p.val) != **w).map(|p| p.0).collect();
        let names: Vec<String> = new.iter().map(|p| p.name.clone()).collect();
        self.changed(&names, t)
    }
    pub fn press(&mut self, k: &str, l: &Params, t: f64) -> News {
        lock(&self.e.now).t = t;
        self.take(l);
        self.changed(&[k.to_string()], t)
    }
    fn changed(&mut self, names: &[String], t: f64) -> News {
        let before = self.all();
        let me: *const Effect = &*self.e;
        if !names.is_empty() {
            let why = Props::default();
            why.texts("OfxPropChangeReason", &["OfxChangeUserEdited"]);
            self.plug.call("OfxActionBeginInstanceChanged", me, Some(&why), None);
            for n in names {
                let a = self.args(t);
                a.texts("OfxPropType", &["OfxTypeParameter"])
                    .texts("OfxPropName", &[n])
                    .texts("OfxPropChangeReason", &["OfxChangeUserEdited"]);
                self.plug.call("OfxActionInstanceChanged", me, Some(&a), None);
            }
            self.plug.call("OfxActionEndInstanceChanged", me, Some(&why), None);
            self.prefer();
        }
        self.plug.call("OfxActionSyncPrivateData", me, None, None);
        let edits = self.all().into_iter().zip(before).filter(|(a, b)| a != b).map(|x| x.0).collect();
        let d = self.plug.known().map(|k| k.0).ok();
        let l = self.e.all();
        let keys = |p: &&Par| {
            let mut l: Vec<String> = if p.dims() == 0 { vec![p.name.clone()] } else { (0..p.dims()).map(|i| p.key(i)).collect() };
            l.dedup();
            l
        };
        let opts = l.iter().filter(|p| p.sort == Sort::Choice).map(|p| (p.name.clone(), options(p)));
        let same = |o: &(String, Vec<String>)| d.and_then(|d| d.par(&o.0)).is_some_and(|p| options(unsafe { &*p }) == o.1);
        News {
            edits,
            hide: l.iter().filter(|p| self.e.hidden(p)).flat_map(keys).collect(),
            off: l.iter().filter(|p| !p.props.on("OfxParamPropEnabled")).flat_map(keys).collect(),
            opts: opts.filter(|o| !same(o)).collect(),
            note: lock(&self.e.pinned).clone(),
        }
    }
    /// The moments of the clip that a frame needs, without the frame itself, and how far its picture reaches beyond the
    /// clip, as a part of the height.
    pub fn needs(&mut self, t: f64, size: Option<[f64; 2]>) -> (Vec<f64>, f64) {
        if let Some(s) = size.filter(|s| *s != self.e.size()) {
            let dur = {
                let mut n = lock(&self.e.now);
                n.size = s;
                n.dur
            };
            self.sized(s, dur);
        }
        let (dur, size) = {
            let mut n = lock(&self.e.now);
            (n.t, n.scale, n.off) = (t, 1.0, [0, 0]);
            (n.w, n.h) = (n.size[0].round() as usize, n.size[1].round() as usize);
            (n.dur, n.size)
        };
        let me: *const Effect = &*self.e;
        let mut times: Vec<f64> = vec![];
        if let Some(c) = self.e.input().filter(|_| self.e.props.on("OfxImageEffectPropTemporalClipAccess")) {
            let (k, out) = (format!("OfxImageClipPropFrameRange_{}", c.name), Props::default());
            for c in lock(&self.e.clips).iter().filter(|c| c.name != "Output") {
                out.nums(&format!("OfxImageClipPropFrameRange_{}", c.name), &[t, t]);
            }
            if self.plug.call("OfxImageEffectActionGetFramesNeeded", me, Some(&self.args(t)), Some(&out)) == OK {
                let mut i = 0;
                while let (Some(a), Some(b)) = (out.num(&k, i), out.num(&k, i + 1)) {
                    let mut f = a.clamp(0.0, dur - 1.0).floor();
                    while f <= b.clamp(0.0, dur - 1.0).ceil() && times.len() < MOST {
                        if f != t && !times.contains(&f) {
                            times.push(f);
                        }
                        f += 1.0;
                    }
                    i += 2;
                }
            }
        }
        times.sort_by(|a, b| b.total_cmp(a));
        let out = Props::default();
        out.nums("OfxImageEffectPropRegionOfDefinition", &[0.0, 0.0, size[0], size[1]]);
        let mut far = 0f64;
        if self.way != CONTEXTS[2] && self.plug.call("OfxImageEffectActionGetRegionOfDefinition", me, Some(&self.args(t)), Some(&out)) == OK
        {
            let r = |i| out.num("OfxImageEffectPropRegionOfDefinition", i).unwrap_or(0.0);
            far = [-r(0), -r(1), r(2) - size[0], r(3) - size[1]].into_iter().filter(|v| v.abs() < 1e5).fold(0.0, f64::max);
        }
        (times, (far / size[1].max(1.0)).min(0.5))
    }
    /// Draws one frame. `to` gets the picture, in the same form as `pics`.
    pub fn draw(&mut self, job: Now, to: *mut u16) -> Res<()> {
        let (t, w, h, off, draft) = (job.t, job.w as i32, job.h as i32, job.off, job.draft);
        let (size, dur) = (job.size, job.dur);
        let keep = {
            let mut n = lock(&self.e.now);
            let keep = (n.source, n.output, n.straight);
            let same = n.size == size && n.dur == dur;
            *n = job;
            (n.source, n.output, n.straight) = keep;
            n.out = Some(Arc::new(Pixels(vec![0; n.output.row(n.w) * n.h / 8])));
            (keep, same)
        };
        if !keep.1 {
            self.sized(size, dur);
        }
        let (_, output, straight) = keep.0;
        let me: *const Effect = &*self.e;
        let window = [-off[0], -off[1], w - off[0], h - off[1]];
        let a = self.args(t);
        a.ints("OfxImageEffectPropRenderWindow", &window).texts("OfxImageEffectPropFieldToRender", &["OfxFieldNone"]);
        let out = Props::default();
        out.texts("OfxPropName", &[""]).nums("OfxPropTime", &[t]);
        let first = |n: &Now| n.pics.first().map_or(null(), |p| p.1);
        if self.way != CONTEXTS[2] && self.plug.call("OfxImageEffectActionIsIdentity", me, Some(&a), Some(&out)) == OK {
            let (n, at) = (lock(&self.e.now), out.num("OfxPropTime", 0).unwrap_or(t));
            let near = n.pics.iter().min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs())).map_or(null(), |p| p.1);
            if !near.is_null() {
                unsafe { std::ptr::copy_nonoverlapping(near, to, n.w * n.h * 4) };
                return Ok(());
            }
        }
        // Plug-ins that count on it work out here how much of the picture they need.
        let area = lock(&self.e.now).area();
        let (roi, need) = (self.args(t), Props::default());
        roi.nums("OfxImageEffectPropRegionOfInterest", &area);
        for c in lock(&self.e.clips).iter().filter(|c| c.name != "Output") {
            need.nums(&format!("OfxImageClipPropRoI_{}", c.name), &area);
        }
        self.plug.call("OfxImageEffectActionGetRegionsOfInterest", me, Some(&roi), Some(&need));
        let order = self.e.props.num("OfxImageEffectInstancePropSequentialRender", 0) == Some(1.0);
        let goes_on = order && self.run == Some(t - 1.0);
        if !goes_on {
            self.stop();
        }
        let about = |p: &Props| {
            p.ints("OfxImageEffectPropSequentialRenderStatus", &[order as i32])
                .ints("OfxImageEffectPropInteractiveRenderStatus", &[draft as i32]);
            p.ints("OfxImageEffectPropRenderQualityDraft", &[0]);
            for k in NOT_ON_CHIPS {
                p.ints(&format!("OfxImageEffectProp{k}Enabled"), &[0]);
            }
        };
        about(&a);
        if !goes_on {
            let b = self.args(t);
            let end = if order { dur - 1.0 } else { t };
            b.nums("OfxImageEffectPropFrameRange", &[t, end]).nums("OfxImageEffectPropFrameStep", &[1.0]);
            b.ints("OfxPropIsInteractive", &[draft as i32]);
            about(&b);
            self.plug.call("OfxImageEffectActionBeginSequenceRender", me, Some(&b), None);
        }
        self.run = Some(t);
        let s = self.plug.call("OfxImageEffectActionRender", me, Some(&a), None);
        if !order {
            self.stop();
        }
        let (made, from) = {
            let mut n = lock(&self.e.now);
            n.made.clear();
            (n.out.take().unwrap(), first(&n))
        };
        match s {
            OK | DEFAULT => {
                unsafe { write(&made, from, to, w as usize, h as usize, output, straight) };
                Ok(())
            }
            s => Err(self.says().into_iter().find(|s| s.0).map_or_else(|| format!("It could not draw a picture (error {s})"), |s| s.1)),
        }
    }
    fn stop(&mut self) {
        let Some(t) = self.run.take() else { return };
        let b = self.args(t);
        b.nums("OfxImageEffectPropFrameRange", &[t, t]).nums("OfxImageEffectPropFrameStep", &[1.0]).ints("OfxPropIsInteractive", &[0]);
        b.ints("OfxImageEffectPropSequentialRenderStatus", &[0]).ints("OfxImageEffectPropInteractiveRenderStatus", &[0]);
        self.plug.call("OfxImageEffectActionEndSequenceRender", &*self.e, Some(&b), None);
    }
    pub fn job(
        t: f64,
        dur: f64,
        size: [f64; 2],
        scale: f64,
        w: usize,
        h: usize,
        off: [i32; 2],
        pics: Vec<(f64, *const u16)>,
        draft: bool,
    ) -> Now {
        Now { t, dur, size, scale, w, h, off, pics, draft, ..Default::default() }
    }
}
/// More moments than this would take longer than anyone waits.
const MOST: usize = 32;
impl Drop for Unit {
    fn drop(&mut self) {
        if !self.way.is_empty() {
            self.stop();
            self.plug.call("OfxActionDestroyInstance", &*self.e, None, None);
        }
    }
}

#[test]
fn curves_go_through_their_points() {
    let l = [[0.0, 0.0], [0.5, 0.8], [0.7, 0.8], [1.0, 1.0]];
    l.iter().for_each(|p| assert!((along(&l, p[0]) - p[1]).abs() < 1e-9));
    let all: Vec<f64> = (0..=100).map(|i| along(&l, i as f64 / 100.0)).collect();
    assert!(all.windows(2).all(|w| w[1] >= w[0] - 1e-9), "it swings");
    assert_eq!(along(&l, 2.0), 1.0);
}
#[test]
fn places_go_there_and_back() {
    for h in [How::Plain, How::Percent, How::Part { flip: true }, How::Side { up: true, flip: true }, How::Side { up: false, flip: false }]
    {
        assert!((out_of(h, into(h, 37.0, 1080.0), 1080.0) - 37.0).abs() < 1e-9, "{h:?}");
    }
    assert_eq!(into(How::Side { up: true, flip: true }, 0.0, 1080.0), 1080.0);
}
