//! Three OpenFX effects for tests: one that changes the brightness and can fail in every way, one that draws a square at
//! a place, and one that shows an earlier moment. `src/plugtest.rs` knows what must come out.
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};

type P = *mut c_void;
type S = *const c_char;
#[repr(C)]
struct Host {
    props: P,
    suite: extern "C" fn(P, S, c_int) -> *const c_void,
}
#[repr(C)]
struct Props {
    set_ptr: P,
    set_text: extern "C" fn(P, S, c_int, S) -> c_int,
    set_num: extern "C" fn(P, S, c_int, f64) -> c_int,
    set_int: extern "C" fn(P, S, c_int, c_int) -> c_int,
    many: [P; 4],
    get_ptr: extern "C" fn(P, S, c_int, *mut P) -> c_int,
    get_text: extern "C" fn(P, S, c_int, *mut S) -> c_int,
    get_num: extern "C" fn(P, S, c_int, *mut f64) -> c_int,
    get_int: extern "C" fn(P, S, c_int, *mut c_int) -> c_int,
}
#[repr(C)]
struct Fx {
    props: extern "C" fn(P, *mut P) -> c_int,
    pars: extern "C" fn(P, *mut P) -> c_int,
    clip_define: extern "C" fn(P, S, *mut P) -> c_int,
    clip: extern "C" fn(P, S, *mut P, *mut P) -> c_int,
    clip_props: P,
    image: extern "C" fn(P, f64, *const f64, *mut P) -> c_int,
    done: extern "C" fn(P) -> c_int,
}
#[repr(C)]
struct Pars {
    define: extern "C" fn(P, S, S, *mut P) -> c_int,
    handle: extern "C" fn(P, S, *mut P, *mut P) -> c_int,
    set_props: P,
    props: extern "C" fn(P, *mut P) -> c_int,
    get: unsafe extern "C" fn(P, ...) -> c_int,
    get_at: unsafe extern "C" fn(P, f64, ...) -> c_int,
    slope: P,
    sum: P,
    set: unsafe extern "C" fn(P, ...) -> c_int,
}
#[repr(C)]
struct Says {
    say: unsafe extern "C" fn(P, S, S, S, ...) -> c_int,
}
#[repr(C)]
pub struct Plug {
    api: S,
    api_version: c_int,
    id: S,
    major: u32,
    minor: u32,
    set_host: extern "C" fn(*mut Host),
    entry: extern "C" fn(S, P, P, P) -> c_int,
}
unsafe impl Sync for Plug {}
static HOST: AtomicPtr<Host> = AtomicPtr::new(null_mut());
extern "C" fn set_host(h: *mut Host) {
    HOST.store(h, Relaxed);
}
fn suite<T>(name: &CStr) -> &'static T {
    unsafe {
        let h = &*HOST.load(Relaxed);
        &*((h.suite)(h.props, name.as_ptr(), 1) as *const T)
    }
}
fn props() -> &'static Props {
    suite(c"OfxPropertySuite")
}
fn fx() -> &'static Fx {
    suite(c"OfxImageEffectSuite")
}
fn pars() -> &'static Pars {
    suite(c"OfxParameterSuite")
}
fn word(p: P, k: &CStr, i: c_int, v: &str) {
    let v = CString::new(v).unwrap();
    (props().set_text)(p, k.as_ptr(), i, v.as_ptr());
}
fn num(p: P, k: &CStr, i: c_int) -> f64 {
    let mut v = 0.0;
    (props().get_num)(p, k.as_ptr(), i, &mut v);
    v
}
fn int(p: P, k: &CStr, i: c_int) -> i32 {
    let mut v = 0;
    (props().get_int)(p, k.as_ptr(), i, &mut v);
    v
}
fn par(e: P, k: &CStr) -> P {
    let (mut s, mut p) = (null_mut(), null_mut());
    (fx().pars)(e, &mut s);
    (pars().handle)(s, k.as_ptr(), &mut p, null_mut());
    p
}
struct Pic {
    h: P,
    data: *mut u8,
    b: [i32; 4],
    row: isize,
}
impl Pic {
    fn of(e: P, name: &CStr, t: f64) -> Option<Pic> {
        let (mut c, mut h, mut data) = (null_mut(), null_mut(), null_mut());
        (fx().clip)(e, name.as_ptr(), &mut c, null_mut());
        if (fx().image)(c, t, null(), &mut h) != 0 {
            return None;
        }
        (props().get_ptr)(h, c"OfxImagePropData".as_ptr(), 0, &mut data);
        let b = [0, 1, 2, 3].map(|i| int(h, c"OfxImagePropBounds", i));
        Some(Pic { h, data: data as *mut u8, b, row: int(h, c"OfxImagePropRowBytes", 0) as isize })
    }
    fn at(&self, x: i32, y: i32) -> &mut [f32; 4] {
        unsafe { &mut *(self.data.offset((y - self.b[1]) as isize * self.row) as *mut [f32; 4]).add((x - self.b[0]) as usize) }
    }
}
impl Drop for Pic {
    fn drop(&mut self) {
        (fx().done)(self.h);
    }
}
fn define(d: P, kind: &CStr, name: &CStr, label: &str, f: impl Fn(P)) {
    let (mut s, mut p) = (null_mut(), null_mut());
    (fx().pars)(d, &mut s);
    (pars().define)(s, kind.as_ptr(), name.as_ptr(), &mut p);
    word(p, c"OfxPropLabel", 0, label);
    f(p);
}
fn describe(which: usize, e: P) -> c_int {
    let mut p = null_mut();
    (fx().props)(e, &mut p);
    word(p, c"OfxPropLabel", 0, ["Test brightness", "Test square", "Test earlier"][which]);
    word(p, c"OfxImageEffectPluginPropGrouping", 0, "Tests/Motion Picture Pro");
    word(p, c"OfxImageEffectPropSupportedContexts", 0, "OfxImageEffectContextFilter");
    word(p, c"OfxImageEffectPropSupportedPixelDepths", 0, "OfxBitDepthFloat");
    (props().set_int)(p, c"OfxImageEffectPropTemporalClipAccess".as_ptr(), 0, (which == 2) as i32);
    0
}
fn context(which: usize, e: P) -> c_int {
    for c in [c"Source", c"Output"] {
        let mut p = null_mut();
        (fx().clip_define)(e, c.as_ptr(), &mut p);
        word(p, c"OfxImageEffectPropSupportedComponents", 0, "OfxImageComponentRGBA");
        (props().set_int)(p, c"OfxImageEffectPropTemporalClipAccess".as_ptr(), 0, (which == 2) as i32);
    }
    let def = |p: P, i: i32, v: f64| _ = (props().set_num)(p, c"OfxParamPropDefault".as_ptr(), i, v);
    match which {
        0 => {
            define(e, c"OfxParamTypeDouble", c"gain", "Brightness", |p| {
                def(p, 0, 1.0);
                (props().set_num)(p, c"OfxParamPropDisplayMin".as_ptr(), 0, 0.0);
                (props().set_num)(p, c"OfxParamPropDisplayMax".as_ptr(), 0, 2.0);
            });
            define(e, c"OfxParamTypeGroup", c"more", "More", |_| ());
            define(e, c"OfxParamTypeChoice", c"fault", "What goes wrong", |p| {
                word(p, c"OfxParamPropParent", 0, "more");
                for (i, t) in ["Nothing", "Crash", "Hang", "Error"].iter().enumerate() {
                    word(p, c"OfxParamPropChoiceOption", i as i32, t);
                }
            });
            define(e, c"OfxParamTypePushButton", c"half", "Halve", |p| word(p, c"OfxParamPropParent", 0, "more"));
            define(e, c"OfxParamTypeBoolean", c"tinted", "Tint", |_| ());
            define(e, c"OfxParamTypeRGB", c"tint", "Tint color", |p| (0..3).for_each(|i| def(p, i, 1.0)));
            define(e, c"OfxParamTypeString", c"told", "Last button", |_| ());
        }
        1 => {
            define(e, c"OfxParamTypeDouble2D", c"at", "Position", |p| {
                word(p, c"OfxParamPropDoubleType", 0, "OfxParamDoubleTypeXYAbsolute");
                word(p, c"OfxParamPropDefaultCoordinateSystem", 0, "OfxParamCoordinatesNormalised");
                def(p, 0, 0.5);
                def(p, 1, 0.75);
            });
            define(e, c"OfxParamTypeDouble", c"size", "Size in pixels", |p| def(p, 0, 40.0));
        }
        _ => define(e, c"OfxParamTypeInteger", c"back", "Frames", |p| {
            (props().set_int)(p, c"OfxParamPropDefault".as_ptr(), 0, 10);
        }),
    }
    0
}
fn show(e: P) {
    let mut on = 0i32;
    let mut p = null_mut();
    unsafe { (pars().get)(par(e, c"tinted"), &mut on as *mut i32) };
    (pars().props)(par(e, c"tint"), &mut p);
    (props().set_int)(p, c"OfxParamPropSecret".as_ptr(), 0, (on == 0) as i32);
}
/// Some plug-ins print while they work. That must not get between the editor and the process that runs them.
fn chat() {
    unsafe extern "C" {
        fn puts(s: *const std::ffi::c_char) -> i32;
        fn fflush(f: *mut std::ffi::c_void) -> i32;
    }
    unsafe {
        puts(c"The test plug-in is at work".as_ptr());
        fflush(std::ptr::null_mut());
    }
}
fn render(which: usize, e: P, give: P) -> c_int {
    chat();
    let t = num(give, c"OfxPropTime", 0);
    let k = num(give, c"OfxImageEffectPropRenderScale", 0);
    let w = [0, 1, 2, 3].map(|i| int(give, c"OfxImageEffectPropRenderWindow", i));
    let mut back = 0i32;
    if which == 2 {
        unsafe { (pars().get_at)(par(e, c"back"), t, &mut back as *mut i32) };
    }
    let (Some(from), Some(to)) = (Pic::of(e, c"Source", t - back as f64), Pic::of(e, c"Output", t)) else { return 1 };
    let (mut gain, mut fault, mut size) = (1.0f64, 0i32, 0.0f64);
    let (mut tint, mut on, mut at) = ([1.0f64; 3], 0i32, [0.0f64; 2]);
    unsafe {
        match which {
            0 => {
                (pars().get_at)(par(e, c"gain"), t, &mut gain as *mut f64);
                (pars().get_at)(par(e, c"fault"), t, &mut fault as *mut i32);
                (pars().get_at)(par(e, c"tinted"), t, &mut on as *mut i32);
                let [r, g, b] = &mut tint;
                (pars().get_at)(par(e, c"tint"), t, r as *mut f64, g as *mut f64, b as *mut f64);
            }
            1 => {
                (pars().get_at)(par(e, c"at"), t, &raw mut at[0], &raw mut at[1]);
                (pars().get_at)(par(e, c"size"), t, &mut size as *mut f64);
            }
            _ => {}
        }
        match fault {
            1 => *std::hint::black_box(null_mut::<i32>()) = 1,
            2 => std::thread::sleep(std::time::Duration::from_secs(3600)),
            3 => {
                let m: &Says = suite(c"OfxMessageSuite");
                (m.say)(e, c"OfxMessageError".as_ptr(), null(), c"Frame %d of %s is %.1f".as_ptr(), 7 as c_int, c"this".as_ptr(), 2.5f64);
                return 1;
            }
            _ => {}
        }
    }
    let tint = if on != 0 { tint } else { [1.0; 3] };
    for y in w[1]..w[3] {
        for x in w[0]..w[2] {
            let (p, o) = (from.at(x, y), to.at(x, y));
            *o = [0, 1, 2, 3].map(|i| if i < 3 { p[i] * (gain * tint[i]) as f32 } else { p[i] });
            let far = |v: i32, m: f64| ((v as f64 + 0.5) / k - m).abs() < size / 2.0;
            if which == 1 && far(x, at[0]) && far(y, at[1]) {
                *o = [1.0; 4];
            }
        }
    }
    0
}
fn main(which: usize, what: S, e: P, give: P, take: P) -> c_int {
    match unsafe { CStr::from_ptr(what) }.to_str().unwrap_or("") {
        "OfxActionDescribe" => describe(which, e),
        "OfxImageEffectActionDescribeInContext" => context(which, e),
        "OfxActionCreateInstance" if which == 0 => {
            show(e);
            0
        }
        "OfxActionInstanceChanged" if which == 0 => {
            let mut n = null();
            (props().get_text)(give, c"OfxPropName".as_ptr(), 0, &mut n);
            if unsafe { CStr::from_ptr(n) } == c"half" {
                let mut v = 0.0f64;
                unsafe {
                    (pars().get)(par(e, c"gain"), &mut v as *mut f64);
                    (pars().set)(par(e, c"gain"), v / 2.0);
                    (pars().set)(par(e, c"told"), c"Halve".as_ptr());
                }
            }
            show(e);
            0
        }
        "OfxImageEffectActionGetFramesNeeded" if which == 2 => {
            let (t, mut back) = (num(give, c"OfxPropTime", 0), 0i32);
            unsafe { (pars().get_at)(par(e, c"back"), t, &mut back as *mut i32) };
            for i in 0..2 {
                (props().set_num)(take, c"OfxImageClipPropFrameRange_Source".as_ptr(), i, t - back as f64);
            }
            0
        }
        "OfxImageEffectActionRender" => render(which, e, give),
        "OfxActionLoad" | "OfxActionUnload" | "OfxActionCreateInstance" | "OfxActionDestroyInstance" => 0,
        _ => 14,
    }
}
macro_rules! plug {
    ($f:ident, $i:expr, $id:expr) => {{
        extern "C" fn $f(a: S, e: P, i: P, o: P) -> c_int {
            main($i, a, e, i, o)
        }
        Plug { api: c"OfxImageEffectPluginAPI".as_ptr(), api_version: 1, id: $id.as_ptr(), major: 1, minor: 2, set_host, entry: $f }
    }};
}
static PLUGS: [Plug; 3] = [
    plug!(a, 0, c"org.motionpicturepro.test.gain"),
    plug!(b, 1, c"org.motionpicturepro.test.square"),
    plug!(c, 2, c"org.motionpicturepro.test.earlier"),
];
#[unsafe(no_mangle)]
pub extern "C" fn OfxGetNumberOfPlugins() -> c_int {
    PLUGS.len() as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn OfxGetPlugin(i: c_int) -> *const Plug {
    PLUGS.get(i as usize).map_or(null(), |p| p as *const Plug)
}
