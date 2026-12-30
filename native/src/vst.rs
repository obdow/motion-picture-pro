//! VST3 plug-ins, seen from inside the process that runs them. The editor never loads one itself: see `plugs.rs`.
//! `File` is a plug-in file, `Unit` one plug-in at work. Everything but `Sound` belongs to the main thread.
use crate::media::Res;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

/// The longest piece of sound that is asked for at once.
pub const MOST: usize = 1024;
pub const RATE: f64 = 48000.0;

fn text(s: &[c_char]) -> String {
    let b: Vec<u8> = s.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&b).trim().to_string()
}
fn wide(s: &[TChar]) -> String {
    let b: Vec<u16> = s.iter().take_while(|c| **c != 0).map(|c| *c as u16).collect();
    String::from_utf16_lossy(&b).trim().to_string()
}
fn to_wide(s: &str, to: &mut [TChar]) {
    let n = to.len() - 1;
    to.fill(0);
    s.encode_utf16().take(n).zip(to).for_each(|(c, t)| *t = c as TChar);
}
fn ok(r: tresult) -> bool {
    r == kResultOk
}

// ---- files -----------------------------------------------------------------------------
/// What a file offers.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct About {
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// What it is for, as its maker says: "Fx|EQ".
    pub sort: String,
}
type Factory = unsafe extern "system" fn() -> *mut IPluginFactory;
pub struct File {
    factory: ComPtr<IPluginFactory>,
    host: ComWrapper<Host>,
}
/// The program inside a plug-in's folder. Older ones are a single file.
pub fn program(p: &Path) -> PathBuf {
    if !p.is_dir() {
        return p.into();
    }
    let (folder, end) = if cfg!(windows) { ("x86_64-win", "vst3") } else { ("x86_64-linux", "so") };
    let d = p.join("Contents").join(folder);
    let f = d.join(p.file_name().unwrap_or_default()).with_extension(end);
    if f.exists() {
        return f;
    }
    // Some were renamed by hand.
    let l = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|f| f.path());
    l.into_iter().find(|f| f.extension().is_some_and(|e| e == end)).unwrap_or(f)
}
/// Loads a program library for good.
pub fn library(f: &Path) -> Res<&'static libloading::Library> {
    let no = |e: libloading::Error| {
        let why = std::error::Error::source(&e).map_or_else(|| e.to_string(), |s| s.to_string());
        #[cfg(windows)]
        match std::io::Error::last_os_error().raw_os_error() {
            Some(126) => return "It can't be loaded, because another file that it needs is missing. Try installing it again".to_string(),
            Some(193) => return "It isn't made for 64-bit Windows".to_string(),
            _ => {}
        }
        format!("It can't be loaded: {why}")
    };
    #[cfg(windows)]
    let lib: libloading::Library = unsafe {
        use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
        Library::load_with_flags(f, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(no)?.into()
    };
    #[cfg(not(windows))]
    let lib = unsafe { libloading::Library::new(f) }.map_err(no)?;
    Ok(Box::leak(Box::new(lib)))
}
impl File {
    /// Loads the file for good: many plug-ins don't survive being unloaded, and the process ends soon enough.
    pub fn open(path: &Path) -> Res<File> {
        let f = program(path);
        if !f.exists() {
            return Err("It has no version for 64-bit Windows".into());
        }
        let lib = library(&f)?;
        unsafe {
            #[cfg(windows)]
            if let Ok(init) = lib.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0")
                && !init()
            {
                return Err("It refused to start".into());
            }
            #[cfg(not(windows))]
            if let Ok(init) = lib.get::<unsafe extern "system" fn(*mut c_void) -> bool>(b"ModuleEntry\0") {
                use libloading::os::unix::{Library, RTLD_LAZY};
                let raw = Library::open(Some(&f), RTLD_LAZY).map_err(|e| e.to_string())?.into_raw();
                if !init(raw) {
                    return Err("It refused to start".into());
                }
            }
            let get = lib.get::<Factory>(b"GetPluginFactory\0").map_err(|_| "It is not a VST3 plug-in")?;
            let factory = ComPtr::from_raw(get()).ok_or("It refused to start")?;
            let host = ComWrapper::new(Host);
            if let Some(f3) = factory.cast::<IPluginFactory3>() {
                f3.setHostContext(host.as_com_ref::<IHostApplication>().unwrap().as_ptr() as *mut FUnknown);
            }
            Ok(File { factory, host })
        }
    }
    pub fn list(&self) -> Vec<About> {
        let mut l = vec![];
        unsafe {
            let mut maker: PFactoryInfo = std::mem::zeroed();
            self.factory.getFactoryInfo(&mut maker);
            let f2 = self.factory.cast::<IPluginFactory2>();
            for i in 0..self.factory.countClasses() {
                let mut a = About::default();
                let mut c2: PClassInfo2 = std::mem::zeroed();
                let mut c: PClassInfo = std::mem::zeroed();
                let (sort, id) = if f2.as_ref().is_some_and(|f| ok(f.getClassInfo2(i, &mut c2))) {
                    (a.name, a.vendor) = (text(&c2.name), text(&c2.vendor));
                    (a.version, a.sort) = (text(&c2.version), text(&c2.subCategories));
                    (text(&c2.category), c2.cid)
                } else if ok(self.factory.getClassInfo(i, &mut c)) {
                    a.name = text(&c.name);
                    (text(&c.category), c.cid)
                } else {
                    continue;
                };
                if sort != "Audio Module Class" {
                    continue;
                }
                if a.vendor.is_empty() {
                    a.vendor = text(&maker.vendor);
                }
                a.uid = id.iter().map(|b| format!("{:02X}", *b as u8)).collect();
                l.push(a);
            }
        }
        l
    }
}

// ---- what plug-ins may ask the app for ---------------------------------------------------
struct Host;
impl Class for Host {
    type Interfaces = (IHostApplication,);
}
#[allow(non_snake_case)]
impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if name.is_null() {
            return kInvalidArgument;
        }
        to_wide("Motion Picture Pro", unsafe { &mut *name });
        kResultOk
    }
    unsafe fn createInstance(&self, cid: *mut TUID, _iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        unsafe {
            if cid.is_null() || obj.is_null() {
                return kInvalidArgument;
            }
            let id = (*cid).map(|b| b as u8);
            *obj = null_mut();
            if id == IMessage::IID {
                let m = ComWrapper::new(Message { id: RefCell::default(), list: ComWrapper::new(List::default()) });
                *obj = m.to_com_ptr::<IMessage>().unwrap().into_raw() as *mut c_void;
                return kResultOk;
            }
            if id == IAttributeList::IID {
                *obj = ComWrapper::new(List::default()).to_com_ptr::<IAttributeList>().unwrap().into_raw() as *mut c_void;
                return kResultOk;
            }
            kNoInterface
        }
    }
}
/// The two halves of a plug-in talk to each other in messages, which the host provides.
struct Message {
    id: RefCell<Vec<c_char>>,
    list: ComWrapper<List>,
}
impl Class for Message {
    type Interfaces = (IMessage,);
}
#[allow(non_snake_case)]
impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        let m = self.id.borrow();
        if m.is_empty() { c"".as_ptr() } else { m.as_ptr() }
    }
    unsafe fn setMessageID(&self, id: FIDString) {
        let s = if id.is_null() { c"" } else { unsafe { CStr::from_ptr(id) } };
        *self.id.borrow_mut() = s.to_bytes_with_nul().iter().map(|b| *b as c_char).collect();
    }
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.list.as_com_ref::<IAttributeList>().unwrap().as_ptr()
    }
}
enum Item {
    Int(i64),
    Float(f64),
    Text(Vec<TChar>),
    Bytes(Vec<u8>),
}
#[derive(Default)]
struct List(RefCell<HashMap<Vec<u8>, Item>>);
impl Class for List {
    type Interfaces = (IAttributeList,);
}
impl List {
    unsafe fn put(&self, k: *const c_char, v: Item) -> tresult {
        if k.is_null() {
            return kInvalidArgument;
        }
        self.0.borrow_mut().insert(unsafe { CStr::from_ptr(k) }.to_bytes().to_vec(), v);
        kResultOk
    }
    unsafe fn get(&self, k: *const c_char, f: impl FnOnce(&Item) -> bool) -> tresult {
        if k.is_null() {
            return kInvalidArgument;
        }
        let l = self.0.borrow();
        if l.get(unsafe { CStr::from_ptr(k) }.to_bytes()).is_some_and(f) { kResultOk } else { kResultFalse }
    }
}
#[allow(non_snake_case)]
impl IAttributeListTrait for List {
    unsafe fn setInt(&self, id: *const c_char, v: i64) -> tresult {
        unsafe { self.put(id, Item::Int(v)) }
    }
    unsafe fn getInt(&self, id: *const c_char, v: *mut i64) -> tresult {
        unsafe {
            self.get(id, |i| if let Item::Int(n) = i { *v = *n } == () && matches!(i, Item::Int(_)))
        }
    }
    unsafe fn setFloat(&self, id: *const c_char, v: f64) -> tresult {
        unsafe { self.put(id, Item::Float(v)) }
    }
    unsafe fn getFloat(&self, id: *const c_char, v: *mut f64) -> tresult {
        unsafe {
            self.get(id, |i| if let Item::Float(n) = i { *v = *n } == () && matches!(i, Item::Float(_)))
        }
    }
    unsafe fn setString(&self, id: *const c_char, s: *const TChar) -> tresult {
        if s.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            let n = (0..).take_while(|i| *s.add(*i) != 0).count();
            self.put(id, Item::Text(std::slice::from_raw_parts(s, n + 1).to_vec()))
        }
    }
    unsafe fn getString(&self, id: *const c_char, s: *mut TChar, bytes: u32) -> tresult {
        unsafe {
            self.get(id, |i| {
                let Item::Text(t) = i else { return false };
                let n = t.len().min(bytes as usize / size_of::<TChar>());
                if n > 0 {
                    std::ptr::copy_nonoverlapping(t.as_ptr(), s, n);
                    *s.add(n - 1) = 0;
                }
                true
            })
        }
    }
    unsafe fn setBinary(&self, id: *const c_char, d: *const c_void, n: u32) -> tresult {
        let b = if n == 0 || d.is_null() { vec![] } else { unsafe { std::slice::from_raw_parts(d as *const u8, n as usize) }.to_vec() };
        unsafe { self.put(id, Item::Bytes(b)) }
    }
    unsafe fn getBinary(&self, id: *const c_char, d: *mut *const c_void, n: *mut u32) -> tresult {
        unsafe {
            self.get(id, |i| {
                let Item::Bytes(b) = i else { return false };
                (*d, *n) = (b.as_ptr() as *const c_void, b.len() as u32);
                true
            })
        }
    }
}
/// A piece of memory that is read and written like a file.
#[derive(Default)]
struct Memory {
    d: RefCell<Vec<u8>>,
    at: Cell<usize>,
}
impl Class for Memory {
    type Interfaces = (IBStream,);
}
#[allow(non_snake_case)]
impl IBStreamTrait for Memory {
    unsafe fn read(&self, to: *mut c_void, n: i32, done: *mut i32) -> tresult {
        let d = self.d.borrow();
        let at = self.at.get().min(d.len());
        let k = (n.max(0) as usize).min(d.len() - at);
        unsafe {
            std::ptr::copy_nonoverlapping(d.as_ptr().add(at), to as *mut u8, k);
            if !done.is_null() {
                *done = k as i32;
            }
        }
        self.at.set(at + k);
        kResultOk
    }
    unsafe fn write(&self, from: *mut c_void, n: i32, done: *mut i32) -> tresult {
        let (mut d, at, n) = (self.d.borrow_mut(), self.at.get(), n.max(0) as usize);
        if d.len() < at + n {
            d.resize(at + n, 0);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(from as *const u8, d.as_mut_ptr().add(at), n);
            if !done.is_null() {
                *done = n as i32;
            }
        }
        self.at.set(at + n);
        kResultOk
    }
    unsafe fn seek(&self, pos: i64, mode: i32, result: *mut i64) -> tresult {
        let from = match mode {
            1 => self.at.get() as i64,
            2 => self.d.borrow().len() as i64,
            _ => 0,
        };
        let to = (from + pos).max(0);
        self.at.set(to as usize);
        if !result.is_null() {
            unsafe { *result = to };
        }
        kResultOk
    }
    unsafe fn tell(&self, pos: *mut i64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        unsafe { *pos = self.at.get() as i64 };
        kResultOk
    }
}

// ---- changes of settings while sound runs --------------------------------------------------
/// Setting, position in the piece of sound, value from 0 to 1.
pub type Point = (u32, i32, f64);
struct Queue {
    id: u32,
    points: RefCell<Vec<(i32, f64)>>,
}
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
#[allow(non_snake_case)]
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }
    unsafe fn getPointCount(&self) -> i32 {
        self.points.borrow().len() as i32
    }
    unsafe fn getPoint(&self, i: i32, at: *mut i32, v: *mut ParamValue) -> tresult {
        let l = self.points.borrow();
        let Some(p) = usize::try_from(i).ok().and_then(|i| l.get(i)) else { return kInvalidArgument };
        unsafe { (*at, *v) = *p };
        kResultOk
    }
    unsafe fn addPoint(&self, at: i32, v: ParamValue, i: *mut i32) -> tresult {
        let mut l = self.points.borrow_mut();
        l.push((at, v));
        if !i.is_null() {
            unsafe { *i = l.len() as i32 - 1 };
        }
        kResultOk
    }
}
#[derive(Default)]
struct Changes(RefCell<Vec<ComWrapper<Queue>>>);
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl Changes {
    fn new(l: &[Point]) -> Self {
        let c = Changes::default();
        for (id, at, v) in l {
            c.queue(*id).points.borrow_mut().push((*at, *v));
        }
        c
    }
    fn queue(&self, id: u32) -> ComWrapper<Queue> {
        let mut l = self.0.borrow_mut();
        if let Some(q) = l.iter().find(|q| q.id == id) {
            return q.clone();
        }
        l.push(ComWrapper::new(Queue { id, points: RefCell::default() }));
        l.last().unwrap().clone()
    }
    fn last(&self) -> Vec<(u32, f64)> {
        self.0.borrow().iter().filter_map(|q| Some((q.id, q.points.borrow().last()?.1))).collect()
    }
}
#[allow(non_snake_case)]
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        self.0.borrow().len() as i32
    }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue {
        let l = self.0.borrow();
        let q = usize::try_from(i).ok().and_then(|i| l.get(i));
        q.map_or(null_mut(), |q| q.as_com_ref::<IParamValueQueue>().unwrap().as_ptr())
    }
    unsafe fn addParameterData(&self, id: *const ParamID, i: *mut i32) -> *mut IParamValueQueue {
        if id.is_null() {
            return null_mut();
        }
        let q = self.queue(unsafe { *id });
        if !i.is_null() {
            let n = self.0.borrow().iter().position(|x| x.id == q.id).unwrap_or(0);
            unsafe { *i = n as i32 };
        }
        // The list keeps it alive.
        q.as_com_ref::<IParamValueQueue>().unwrap().as_ptr()
    }
}

// ---- news from the plug-in's own window ------------------------------------------------------
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Someone holds a knob, or lets go.
    Hold(u32, bool),
    Edit(u32, f64),
    /// Something was changed that is not a setting of its own.
    Dirty,
    Restart(i32),
}
#[derive(Default)]
struct Ear(Arc<Mutex<Vec<News>>>);
impl Class for Ear {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}
impl Ear {
    fn hear(&self, n: News) -> tresult {
        self.0.lock().unwrap().push(n);
        kResultOk
    }
}
#[allow(non_snake_case)]
impl IComponentHandlerTrait for Ear {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.hear(News::Hold(id, true))
    }
    unsafe fn performEdit(&self, id: ParamID, v: ParamValue) -> tresult {
        self.hear(News::Edit(id, v))
    }
    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.hear(News::Hold(id, false))
    }
    unsafe fn restartComponent(&self, flags: i32) -> tresult {
        self.hear(News::Restart(flags))
    }
}
#[allow(non_snake_case)]
impl IComponentHandler2Trait for Ear {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if state != 0 { self.hear(News::Dirty) } else { kResultOk }
    }
    unsafe fn requestOpenEditor(&self, _name: FIDString) -> tresult {
        kNotImplemented
    }
    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }
    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

// ---- one plug-in at work -----------------------------------------------------------------------
/// A setting, as the plug-in describes it. Values go from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Knob {
    pub id: u32,
    pub name: String,
    pub unit: String,
    /// How many steps it has besides the first. 0 means that it moves freely.
    pub steps: i32,
    pub def: f64,
}
struct Bus {
    inputs: Vec<usize>,
    outputs: Vec<usize>,
}
/// The part that makes the sound. It runs on a thread of its own.
pub struct Sound {
    proc: ComPtr<IAudioProcessor>,
    bus: Bus,
    offline: bool,
    time: i64,
    space: Vec<Vec<f32>>,
}
// The plug-in expects sound and window on different threads.
unsafe impl Send for Sound {}
pub struct Unit {
    comp: ComPtr<IComponent>,
    ctrl: Option<ComPtr<IEditController>>,
    ear: ComWrapper<Ear>,
    news: Arc<Mutex<Vec<News>>>,
    pub sound: Arc<Mutex<Sound>>,
    /// The two halves are separate objects.
    two: bool,
}
fn make<I: Interface>(f: &ComPtr<IPluginFactory>, id: &TUID) -> Option<ComPtr<I>> {
    let mut p: *mut c_void = null_mut();
    unsafe {
        let r = f.createInstance(id.as_ptr(), I::IID.as_ptr() as *const c_char, &mut p);
        if ok(r) { ComPtr::from_raw(p as *mut I) } else { None }
    }
}
fn tuid(s: &str) -> Option<TUID> {
    let mut t: TUID = [0; 16];
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    for (i, t) in t.iter_mut().enumerate() {
        *t = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()? as _;
    }
    Some(t)
}
impl Unit {
    pub fn new(f: &File, uid: &str, offline: bool) -> Res<Unit> {
        let id = tuid(uid).ok_or("This is not the name of a plug-in")?;
        let comp: ComPtr<IComponent> = make(&f.factory, &id).ok_or("It is no longer in its file")?;
        let host = f.host.as_com_ref::<IHostApplication>().unwrap().as_ptr() as *mut FUnknown;
        unsafe {
            if !ok(comp.initialize(host)) {
                return Err("It refused to start. It may need a license or its own setup first".into());
            }
            let mut ctrl = comp.cast::<IEditController>();
            let mut two = false;
            if ctrl.is_none() {
                let mut c: TUID = [0; 16];
                if ok(comp.getControllerClassId(&mut c)) {
                    ctrl = make::<IEditController>(&f.factory, &c).filter(|c| ok(c.initialize(host)));
                    two = ctrl.is_some();
                }
            }
            let news: Arc<Mutex<Vec<News>>> = Arc::default();
            let ear = ComWrapper::new(Ear(news.clone()));
            if let Some(c) = &ctrl {
                c.setComponentHandler(ear.as_com_ref::<IComponentHandler>().unwrap().as_ptr());
                if two && let (Some(a), Some(b)) = (comp.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>()) {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                }
            }
            let proc = comp.cast::<IAudioProcessor>().ok_or("It makes no sound")?;
            let count = |d: BusDirections| comp.getBusCount(MediaTypes_::kAudio as i32, d as i32).max(0);
            let (i, o) = (BusDirections_::kInput, BusDirections_::kOutput);
            if count(i) == 0 || count(o) == 0 {
                return Err("It is an instrument, not an effect".into());
            }
            // Stereo in and out if it can, else whatever it has. Everything after the first is for special uses.
            let have = |d: BusDirections| -> Vec<SpeakerArrangement> {
                (0..count(d))
                    .map(|n| {
                        let mut a = 0;
                        proc.getBusArrangement(d as i32, n, &mut a);
                        a
                    })
                    .collect()
            };
            let (mut a, mut b) = (have(i), have(o));
            (a[0], b[0]) = (SpeakerArr::kStereo, SpeakerArr::kStereo);
            proc.setBusArrangements(a.as_mut_ptr(), a.len() as i32, b.as_mut_ptr(), b.len() as i32);
            let wide = |d: BusDirections| -> Vec<usize> { have(d).iter().map(|a| a.count_ones() as usize).collect() };
            let bus = Bus { inputs: wide(i), outputs: wide(o) };
            if bus.inputs[0] == 0 || bus.outputs[0] == 0 {
                return Err("It has no main input or output".into());
            }
            for (d, l) in [(i, &bus.inputs), (o, &bus.outputs)] {
                for n in 0..l.len() {
                    comp.activateBus(MediaTypes_::kAudio as i32, d as i32, n as i32, (n == 0) as TBool);
                }
            }
            let mut s = ProcessSetup {
                processMode: if offline { ProcessModes_::kOffline } else { ProcessModes_::kRealtime } as i32,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                maxSamplesPerBlock: MOST as i32,
                sampleRate: RATE,
            };
            proc.setupProcessing(&mut s);
            let n = bus.inputs.iter().chain(&bus.outputs).sum::<usize>();
            let sound = Sound { proc, bus, offline, time: 0, space: vec![vec![0.0; MOST]; n] };
            let u = Unit { comp, ctrl, ear, news, sound: Arc::new(Mutex::new(sound)), two };
            u.tell_controller();
            u.activate(true);
            Ok(u)
        }
    }
    /// Gives the settings of the half that sounds to the half with the window.
    fn tell_controller(&self) {
        let (Some(c), true) = (&self.ctrl, self.two) else { return };
        let m = ComWrapper::new(Memory::default());
        let s = m.as_com_ref::<IBStream>().unwrap().as_ptr();
        unsafe {
            if ok(self.comp.getState(s)) {
                m.at.set(0);
                c.setComponentState(s);
            }
        }
    }
    fn activate(&self, on: bool) {
        let s = self.sound.lock().unwrap();
        unsafe {
            if on {
                self.comp.setActive(1);
                s.proc.setProcessing(1);
            } else {
                s.proc.setProcessing(0);
                self.comp.setActive(0);
            }
        }
    }
    /// Forgets all sound, such as the end of an echo.
    pub fn reset(&self) {
        self.activate(false);
        self.activate(true);
    }
    pub fn latency(&self) -> usize {
        (unsafe { self.sound.lock().unwrap().proc.getLatencySamples() } as usize).min(RATE as usize * 4)
    }
    pub fn news(&self) -> Vec<News> {
        std::mem::take(&mut self.news.lock().unwrap())
    }
    pub fn knobs(&self) -> Vec<Knob> {
        let Some(c) = &self.ctrl else { return vec![] };
        let mut l = vec![];
        for i in 0..unsafe { c.getParameterCount() } {
            let mut p: ParameterInfo = unsafe { std::mem::zeroed() };
            if !ok(unsafe { c.getParameterInfo(i, &mut p) }) {
                continue;
            }
            use ParameterInfo_::ParameterFlags_::*;
            let is = |f| p.flags & f as i32 != 0;
            let name = wide(&p.title);
            // JUCE adds 2048 of these for keyboards.
            if is(kIsReadOnly) || is(kIsHidden) || !is(kCanAutomate) || name.is_empty() || name.starts_with("MIDI CC ") {
                continue;
            }
            l.push(Knob { id: p.id, name, unit: wide(&p.units), steps: p.stepCount.max(0), def: p.defaultNormalizedValue });
        }
        l
    }
    pub fn value(&self, id: u32) -> f64 {
        self.ctrl.as_ref().map_or(0.0, |c| unsafe { c.getParamNormalized(id) })
    }
    /// Moves a knob in the window. The sound gets its values with `run`.
    pub fn show(&self, id: u32, v: f64) {
        if let Some(c) = &self.ctrl {
            unsafe { c.setParamNormalized(id, v) };
        }
    }
    /// A value in the plug-in's own words, such as "-3.0 dB".
    pub fn words(&self, id: u32, v: f64) -> String {
        let mut s: String128 = [0; 128];
        match &self.ctrl {
            Some(c) if ok(unsafe { c.getParamStringByValue(id, v, &mut s) }) => wide(&s),
            _ => String::new(),
        }
    }
    pub fn number(&self, id: u32, t: &str) -> Option<f64> {
        let mut s: String128 = [0; 128];
        to_wide(t, &mut s);
        let mut v = 0.0;
        let r = unsafe { self.ctrl.as_ref()?.getParamValueByString(id, s.as_mut_ptr(), &mut v) };
        (ok(r) && v.is_finite()).then_some(v.clamp(0.0, 1.0))
    }
    /// Everything that the plug-in wants to remember, of both halves.
    pub fn state(&self) -> Vec<u8> {
        let get = |f: &dyn Fn(*mut IBStream) -> tresult| {
            let m = ComWrapper::new(Memory::default());
            let r = f(m.as_com_ref::<IBStream>().unwrap().as_ptr());
            if ok(r) { m.d.take() } else { vec![] }
        };
        let a = get(&|s| unsafe { self.comp.getState(s) });
        let b = match &self.ctrl {
            Some(c) if self.two => get(&|s| unsafe { c.getState(s) }),
            _ => vec![],
        };
        let mut o = (a.len() as u32).to_le_bytes().to_vec();
        o.extend(a);
        o.extend(b);
        o
    }
    pub fn set_state(&self, d: &[u8]) -> Option<()> {
        let n = u32::from_le_bytes(d.get(..4)?.try_into().ok()?) as usize;
        let (a, b) = (d.get(4..4 + n)?, &d[4 + n..]);
        let give = |d: &[u8], f: &dyn Fn(*mut IBStream) -> tresult| {
            if !d.is_empty() {
                let m = ComWrapper::new(Memory { d: RefCell::new(d.to_vec()), at: Cell::new(0) });
                f(m.as_com_ref::<IBStream>().unwrap().as_ptr());
            }
        };
        // No sound is made meanwhile: not every plug-in expects that.
        let hold = self.sound.lock().unwrap();
        give(a, &|s| unsafe { self.comp.setState(s) });
        drop(hold);
        if let (Some(c), true) = (&self.ctrl, self.two) {
            give(a, &|s| unsafe { c.setComponentState(s) });
            give(b, &|s| unsafe { c.setState(s) });
        }
        Some(())
    }
    /// The plug-in's own window, if it has one that works here.
    pub fn view(&self) -> Option<ComPtr<IPlugView>> {
        let v = unsafe { ComPtr::from_raw(self.ctrl.as_ref()?.createView(c"editor".as_ptr())) }?;
        #[cfg(windows)]
        let kind = kPlatformTypeHWND;
        #[cfg(not(windows))]
        let kind = c"X11EmbedWindowID".as_ptr();
        ok(unsafe { v.isPlatformTypeSupported(kind) }).then_some(v)
    }
}
impl Drop for Unit {
    fn drop(&mut self) {
        self.activate(false);
        unsafe {
            if let Some(c) = &self.ctrl {
                if self.two
                    && let (Some(a), Some(b)) = (self.comp.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>())
                {
                    a.disconnect(b.as_ptr());
                    b.disconnect(a.as_ptr());
                }
                c.setComponentHandler(null_mut());
                if self.two {
                    c.terminate();
                }
            }
            self.comp.terminate();
        }
        _ = &self.ear;
    }
}
impl Sound {
    /// Changes a piece of sound. `at` is where it lies in the sequence. Returns what the plug-in shows, such as its meters.
    pub fn run(&mut self, l: &mut [f32], r: &mut [f32], at: i64, plays: bool, points: &[Point]) -> Vec<(u32, f64)> {
        let n = l.len();
        self.space.iter_mut().for_each(|s| s.fill(0.0));
        let (ins, outs) = self.space.split_at_mut(self.bus.inputs.iter().sum());
        if self.bus.inputs[0] == 1 {
            ins[0].iter_mut().zip(l.iter().zip(&*r)).for_each(|(o, (l, r))| *o = (l + r) / 2.0);
        } else {
            ins[0][..n].copy_from_slice(l);
            ins[1][..n].copy_from_slice(r);
        }
        let mut pi: Vec<*mut f32> = ins.iter_mut().map(|s| s.as_mut_ptr()).collect();
        let mut po: Vec<*mut f32> = outs.iter_mut().map(|s| s.as_mut_ptr()).collect();
        let buses = |p: &mut Vec<*mut f32>, l: &[usize]| -> Vec<AudioBusBuffers> {
            let mut k = 0;
            l.iter()
                .enumerate()
                .map(|(i, c)| {
                    let b = AudioBusBuffers {
                        numChannels: *c as i32,
                        silenceFlags: if i > 0 { (1u64 << (*c).min(63)) - 1 } else { 0 },
                        __field0: AudioBusBuffers__type0 { channelBuffers32: unsafe { p.as_mut_ptr().add(k) } },
                    };
                    k += c;
                    b
                })
                .collect()
        };
        let (mut bi, mut bo) = (buses(&mut pi, &self.bus.inputs), buses(&mut po, &self.bus.outputs));
        bo.iter_mut().for_each(|b| b.silenceFlags = 0);
        let (into, out) = (ComWrapper::new(Changes::new(points)), ComWrapper::new(Changes::default()));
        unsafe {
            let mut c: ProcessContext = std::mem::zeroed();
            use ProcessContext_::StatesAndFlags_::*;
            c.state = (kTempoValid | kTimeSigValid | kProjectTimeMusicValid | kContTimeValid | if plays { kPlaying } else { 0 }) as u32;
            (c.sampleRate, c.tempo) = (RATE, 120.0);
            (c.timeSigNumerator, c.timeSigDenominator) = (4, 4);
            (c.projectTimeSamples, c.continousTimeSamples) = (at, self.time);
            c.projectTimeMusic = at as f64 / RATE * 2.0;
            c.barPositionMusic = (c.projectTimeMusic / 4.0).floor() * 4.0;
            let mut d: ProcessData = std::mem::zeroed();
            d.processMode = if self.offline { ProcessModes_::kOffline } else { ProcessModes_::kRealtime } as i32;
            d.symbolicSampleSize = SymbolicSampleSizes_::kSample32 as i32;
            d.numSamples = n as i32;
            (d.numInputs, d.inputs) = (bi.len() as i32, bi.as_mut_ptr());
            (d.numOutputs, d.outputs) = (bo.len() as i32, bo.as_mut_ptr());
            d.inputParameterChanges = into.as_com_ref::<IParameterChanges>().unwrap().as_ptr();
            d.outputParameterChanges = out.as_com_ref::<IParameterChanges>().unwrap().as_ptr();
            d.processContext = &mut c;
            self.proc.process(&mut d);
        }
        self.time += n as i64;
        let quiet = bo[0].silenceFlags;
        let last = self.bus.outputs[0].min(2) - 1;
        for (to, ch) in [(l, 0), (r, last)] {
            if quiet >> ch & 1 == 1 {
                to.fill(0.0);
            } else {
                // A plug-in that fails may send numbers that are none. They would silence everything after it.
                to.iter_mut().zip(&outs[ch]).for_each(|(t, o)| *t = if o.is_finite() { o.clamp(-64.0, 64.0) } else { 0.0 });
            }
        }
        out.last()
    }
}
