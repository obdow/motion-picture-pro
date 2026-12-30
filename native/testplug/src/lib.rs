//! A plug-in for tests, made from the example of the `vst3` crate (MIT or Apache-2.0). It changes the volume and delays the
//! sound by 100 samples. Its second setting makes it crash or hang. Its window turns the volume to a quarter by itself.
#![allow(non_upper_case_globals)]
#![allow(non_camel_case_types)]
#![allow(non_snake_case, unsafe_op_in_unsafe_fn, clippy::all)]

use std::cell::Cell;
use std::ffi::{CString, c_char, c_void};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{ptr, slice};

use vst3::{Class, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

fn copy_cstring(src: &str, dst: &mut [c_char]) {
    let c_string = CString::new(src).unwrap_or_else(|_| CString::default());
    let bytes = c_string.as_bytes_with_nul();

    for (src, dst) in bytes.iter().zip(dst.iter_mut()) {
        *dst = *src as c_char;
    }

    if bytes.len() > dst.len() {
        if let Some(last) = dst.last_mut() {
            *last = 0;
        }
    }
}

fn copy_wstring(src: &str, dst: &mut [TChar]) {
    let mut len = 0;
    for (src, dst) in src.encode_utf16().zip(dst.iter_mut()) {
        *dst = src as TChar;
        len += 1;
    }

    if len < dst.len() {
        dst[len] = 0;
    } else if let Some(last) = dst.last_mut() {
        *last = 0;
    }
}

unsafe fn len_wstring(string: *const TChar) -> usize {
    let mut len = 0;

    while *string.offset(len) != 0 {
        len += 1;
    }

    len as usize
}

const PLUGIN_NAME: &str = "Test plug-in";
const LATE: usize = 100;

struct GainProcessor {
    gain: AtomicU64,
    line: std::cell::RefCell<[std::collections::VecDeque<f32>; 2]>,
}
fn empty() -> [std::collections::VecDeque<f32>; 2] {
    [vec![0.0; LATE].into(), vec![0.0; LATE].into()]
}

impl Class for GainProcessor {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements);
}

impl GainProcessor {
    const CID: TUID = uid(0x6E332252, 0x54224A00, 0xAA69301A, 0xF318797D);

    fn new() -> GainProcessor {
        GainProcessor { gain: AtomicU64::new(1.0f64.to_bits()), line: empty().into() }
    }
}

impl IPluginBaseTrait for GainProcessor {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

unsafe fn load(s: *mut IBStream) -> Option<f64> {
    let mut b = [0u8; 8];
    let mut n = 0;
    ComRef::from_raw(s)?.read(b.as_mut_ptr() as *mut c_void, 8, &mut n);
    (n == 8).then(|| f64::from_le_bytes(b))
}

impl IComponentTrait for GainProcessor {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        *class_id = GainController::CID;
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, mediaType: MediaType, dir: BusDirection) -> i32 {
        match mediaType as BusDirections {
            MediaTypes_::kAudio => match dir as BusDirections {
                BusDirections_::kInput => 1,
                BusDirections_::kOutput => 1,
                _ => 0,
            },
            MediaTypes_::kEvent => 0,
            _ => 0,
        }
    }

    unsafe fn getBusInfo(&self, mediaType: MediaType, dir: BusDirection, index: i32, bus: *mut BusInfo) -> tresult {
        match mediaType as MediaTypes {
            MediaTypes_::kAudio => match dir as BusDirections {
                BusDirections_::kInput => match index {
                    0 => {
                        let bus = &mut *bus;

                        bus.mediaType = MediaTypes_::kAudio as MediaType;
                        bus.direction = BusDirections_::kInput as BusDirection;
                        bus.channelCount = 2;
                        copy_wstring("Input", &mut bus.name);
                        bus.busType = BusTypes_::kMain as BusType;
                        bus.flags = BusInfo_::BusFlags_::kDefaultActive as u32;

                        kResultOk
                    }
                    _ => kInvalidArgument,
                },
                BusDirections_::kOutput => match index {
                    0 => {
                        let bus = &mut *bus;

                        bus.mediaType = MediaTypes_::kAudio as MediaType;
                        bus.direction = BusDirections_::kOutput as BusDirection;
                        bus.channelCount = 2;
                        copy_wstring("Output", &mut bus.name);
                        bus.busType = BusTypes_::kMain as BusType;
                        bus.flags = BusInfo_::BusFlags_::kDefaultActive as u32 as uint32;

                        kResultOk
                    }
                    _ => kInvalidArgument,
                },
                _ => kInvalidArgument,
            },
            MediaTypes_::kEvent => kInvalidArgument,
            _ => kInvalidArgument,
        }
    }

    unsafe fn getRoutingInfo(&self, _in_info: *mut RoutingInfo, _out_info: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, _media_type: MediaType, _dir: BusDirection, _index: i32, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, _state: TBool) -> tresult {
        *self.line.borrow_mut() = empty();
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        if let Some(v) = load(state) {
            self.gain.store(v.to_bits(), Ordering::Relaxed);
        }
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let mut b = self.gain.load(Ordering::Relaxed).to_le_bytes();
        ComRef::from_raw(state).unwrap().write(b.as_mut_ptr() as *mut c_void, 8, ptr::null_mut())
    }
}

impl IAudioProcessorTrait for GainProcessor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: i32,
        outputs: *mut SpeakerArrangement,
        num_outs: i32,
    ) -> tresult {
        if num_ins != 1 || num_outs != 1 {
            return kResultFalse;
        }

        if *inputs != SpeakerArr::kStereo || *outputs != SpeakerArr::kStereo {
            return kResultFalse;
        }

        kResultTrue
    }

    unsafe fn getBusArrangement(&self, dir: BusDirection, index: i32, arr: *mut SpeakerArrangement) -> tresult {
        match dir as BusDirections {
            BusDirections_::kInput => {
                if index == 0 {
                    *arr = SpeakerArr::kStereo;
                    kResultOk
                } else {
                    kInvalidArgument
                }
            }
            BusDirections_::kOutput => {
                if index == 0 {
                    *arr = SpeakerArr::kStereo;
                    kResultOk
                } else {
                    kInvalidArgument
                }
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn canProcessSampleSize(&self, symbolic_sample_size: i32) -> tresult {
        match symbolic_sample_size as SymbolicSampleSizes {
            SymbolicSampleSizes_::kSample32 => kResultOk as i32,
            SymbolicSampleSizes_::kSample64 => kNotImplemented as i32,
            _ => kInvalidArgument,
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        LATE as u32
    }

    unsafe fn setupProcessing(&self, _setup: *mut ProcessSetup) -> tresult {
        kResultOk
    }

    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        chat();
        let process_data = &*data;
        let from = f64::from_bits(self.gain.load(Ordering::Relaxed));
        // Where the volume goes within this piece, as a line from point to point.
        let mut way: Vec<(i32, f64)> = vec![];

        if let Some(param_changes) = ComRef::from_raw(process_data.inputParameterChanges) {
            let param_count = param_changes.getParameterCount();
            for param_index in 0..param_count {
                if let Some(param_queue) = ComRef::from_raw(param_changes.getParameterData(param_index)) {
                    let param_id = param_queue.getParameterId();
                    let point_count = param_queue.getPointCount();

                    match param_id {
                        0 => {
                            let mut sample_offset = 0;
                            let mut value = 0.0;
                            let result = param_queue.getPoint(point_count - 1, &mut sample_offset, &mut value);

                            for i in 0..point_count {
                                let mut p = (0, 0.0);
                                param_queue.getPoint(i, &mut p.0, &mut p.1);
                                way.push(p);
                            }
                            if result == kResultTrue {
                                self.gain.store(value.to_bits(), Ordering::Relaxed);
                            }
                        }
                        1 => {
                            let (mut o, mut v) = (0, 0.0);
                            param_queue.getPoint(point_count - 1, &mut o, &mut v);
                            if v > 0.75 {
                                std::thread::sleep(std::time::Duration::from_secs(600));
                            } else if v > 0.25 {
                                // Like a real one: it writes where nothing is.
                                std::ptr::null_mut::<u8>().write_volatile(1);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let gain = |i: usize| -> f32 {
            let (mut a, i) = ((-1, from), i as i32);
            for p in &way {
                if i <= p.0 {
                    return (a.1 + (p.1 - a.1) * (i - a.0) as f64 / (p.0 - a.0).max(1) as f64) as f32;
                }
                a = *p;
            }
            a.1 as f32
        };

        let num_samples = process_data.numSamples as usize;

        if process_data.numInputs != 1 || process_data.numOutputs != 1 {
            return kResultOk;
        }

        let input_buses = slice::from_raw_parts(process_data.inputs, process_data.numInputs as usize);
        let output_buses = slice::from_raw_parts(process_data.outputs, process_data.numOutputs as usize);

        if input_buses[0].numChannels != 2 || output_buses[0].numChannels != 2 {
            return kResultOk;
        }

        let input_channels = slice::from_raw_parts(input_buses[0].__field0.channelBuffers32, input_buses[0].numChannels as usize);
        let output_channels = slice::from_raw_parts(output_buses[0].__field0.channelBuffers32, output_buses[0].numChannels as usize);

        let input_l = slice::from_raw_parts(input_channels[0], num_samples);
        let input_r = slice::from_raw_parts(input_channels[1], num_samples);
        let output_l = slice::from_raw_parts_mut(output_channels[0], num_samples);
        let output_r = slice::from_raw_parts_mut(output_channels[1], num_samples);

        for i in 0..num_samples {
            let g = gain(i);
            let mut line = self.line.borrow_mut();
            line[0].push_back(g * input_l[i]);
            line[1].push_back(g * input_r[i]);
            output_l[i] = line[0].pop_front().unwrap();
            output_r[i] = line[1].pop_front().unwrap();
        }

        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

impl IProcessContextRequirementsTrait for GainProcessor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        0
    }
}

struct GainController {
    gain: std::rc::Rc<Cell<f64>>,
    ear: std::rc::Rc<std::cell::RefCell<Option<vst3::ComPtr<IComponentHandler>>>>,
}

impl Class for GainController {
    type Interfaces = (IEditController,);
}

impl GainController {
    const CID: TUID = uid(0x1BA8A477, 0xEE0A4A2D, 0x80F50D14, 0x13D2EAA0);

    fn new() -> GainController {
        GainController { gain: Cell::new(1.0).into(), ear: Default::default() }
    }
}

impl IPluginBaseTrait for GainController {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IEditControllerTrait for GainController {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        if let Some(v) = load(state) {
            self.gain.set(v);
        }
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> i32 {
        2
    }

    unsafe fn getParameterInfo(&self, param_index: i32, info: *mut ParameterInfo) -> tresult {
        match param_index {
            0 => {
                let info = &mut *info;

                info.id = 0;
                copy_wstring("Gain", &mut info.title);
                copy_wstring("Gain", &mut info.shortTitle);
                copy_wstring("", &mut info.units);
                info.stepCount = 0;
                info.defaultNormalizedValue = 1.0;
                info.unitId = 0;
                info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate as i32;

                kResultOk
            }
            1 => {
                let info = &mut *info;
                info.id = 1;
                copy_wstring("Trouble", &mut info.title);
                info.stepCount = 2;
                info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate as i32;
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn getParamStringByValue(&self, id: u32, value_normalized: f64, string: *mut String128) -> tresult {
        let slice = unsafe { &mut *string };

        match id {
            0 => {
                copy_wstring(&format!("{:.0} %", value_normalized * 100.0), slice);
                kResultOk
            }
            1 => {
                copy_wstring(["None", "Crash", "Hang"][(value_normalized * 2.0).round() as usize], slice);
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn getParamValueByString(&self, id: u32, string: *mut TChar, value_normalized: *mut f64) -> tresult {
        match id {
            0 => {
                let len = len_wstring(string as *const TChar);
                if let Ok(string) = String::from_utf16(slice::from_raw_parts(string as *const u16, len)) {
                    if let Ok(value) = f64::from_str(string.trim_end_matches('%').trim()) {
                        *value_normalized = value / 100.0;
                        return kResultOk;
                    }
                }
                kInvalidArgument
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn normalizedParamToPlain(&self, id: u32, value_normalized: f64) -> f64 {
        match id {
            0 => value_normalized,
            _ => 0.0,
        }
    }

    unsafe fn plainParamToNormalized(&self, id: u32, plain_value: f64) -> f64 {
        match id {
            0 => plain_value,
            _ => 0.0,
        }
    }

    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        match id {
            0 => self.gain.get(),
            _ => 0.0,
        }
    }

    unsafe fn setParamNormalized(&self, id: u32, value: f64) -> tresult {
        match id {
            0 => {
                self.gain.set(value);
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        *self.ear.borrow_mut() = ComRef::from_raw(handler).map(|h| h.to_com_ptr());
        kResultOk
    }

    unsafe fn createView(&self, _name: *const c_char) -> *mut IPlugView {
        #[cfg(windows)]
        return ComWrapper::new(window::View::new(self.ear.clone(), self.gain.clone())).to_com_ptr::<IPlugView>().unwrap().into_raw();
        #[cfg(not(windows))]
        ptr::null_mut()
    }
}

struct Factory {}

impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let info = &mut *info;

        copy_cstring("Vendor", &mut info.vendor);
        copy_cstring("https://example.com", &mut info.url);
        copy_cstring("someone@example.com", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;

        kResultOk
    }

    unsafe fn countClasses(&self) -> i32 {
        2
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        match index {
            0 => {
                let info = &mut *info;
                info.cid = GainProcessor::CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Audio Module Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);

                kResultOk
            }
            1 => {
                let info = &mut *info;
                info.cid = GainController::CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Component Controller Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);

                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        let instance = match *(cid as *const TUID) {
            GainProcessor::CID => Some(ComWrapper::new(GainProcessor::new()).to_com_ptr::<FUnknown>().unwrap()),
            GainController::CID => Some(ComWrapper::new(GainController::new()).to_com_ptr::<FUnknown>().unwrap()),
            _ => None,
        };

        if let Some(instance) = instance {
            let ptr = instance.as_ptr();
            ((*(*ptr).vtbl).queryInterface)(ptr, iid as *mut TUID, obj)
        } else {
            kInvalidArgument
        }
    }
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
extern "system" fn InitDll() -> bool {
    true
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
extern "system" fn ExitDll() -> bool {
    true
}

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "system" fn BundleEntry(_bundle_ref: *mut c_void) -> bool {
    true
}

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "system" fn BundleExit() -> bool {
    true
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleEntry(_library_handle: *mut c_void) -> bool {
    true
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleExit() -> bool {
    true
}

#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory {}).to_com_ptr::<IPluginFactory>().unwrap().into_raw()
}

/// A gray area. Half a second after it opens it turns the volume to a quarter, as if someone had dragged a knob.
#[cfg(windows)]
mod window {
    use super::*;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    type Ear = std::rc::Rc<std::cell::RefCell<Option<vst3::ComPtr<IComponentHandler>>>>;
    pub struct View {
        ear: Ear,
        gain: std::rc::Rc<Cell<f64>>,
        h: Cell<HWND>,
    }
    impl View {
        pub fn new(ear: Ear, gain: std::rc::Rc<Cell<f64>>) -> Self {
            View { ear, gain, h: Cell::new(ptr::null_mut()) }
        }
    }
    impl Class for View {
        type Interfaces = (IPlugView,);
    }
    thread_local!(static EAR: std::cell::RefCell<Option<(Ear, std::rc::Rc<Cell<f64>>)>> = const { std::cell::RefCell::new(None) });
    unsafe extern "system" fn turn(h: HWND, _m: u32, id: usize, _t: u32) {
        KillTimer(h, id);
        let ear = EAR.with(|e| e.borrow().clone());
        let Some((ear, gain)) = ear else { return };
        let ear = ear.borrow().clone();
        if let Some(e) = ear {
            gain.set(0.25);
            e.beginEdit(0);
            e.performEdit(0, 0.5);
            e.performEdit(0, 0.25);
            e.endEdit(0);
        }
    }
    impl IPlugViewTrait for View {
        unsafe fn isPlatformTypeSupported(&self, _t: FIDString) -> tresult {
            kResultTrue
        }
        unsafe fn attached(&self, parent: *mut c_void, _t: FIDString) -> tresult {
            let c: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let t: Vec<u16> = "Test plug-in\0".encode_utf16().collect();
            let h = CreateWindowExW(
                0,
                c.as_ptr(),
                t.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                320,
                200,
                parent,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            self.h.set(h);
            EAR.set(Some((self.ear.clone(), self.gain.clone())));
            SetTimer(h, 1, 500, Some(turn));
            kResultOk
        }
        unsafe fn removed(&self) -> tresult {
            DestroyWindow(self.h.get());
            kResultOk
        }
        unsafe fn onWheel(&self, _d: f32) -> tresult {
            kResultFalse
        }
        unsafe fn onKeyDown(&self, _k: char16, _c: int16, _m: int16) -> tresult {
            kResultFalse
        }
        unsafe fn onKeyUp(&self, _k: char16, _c: int16, _m: int16) -> tresult {
            kResultFalse
        }
        unsafe fn getSize(&self, r: *mut ViewRect) -> tresult {
            *r = ViewRect { left: 0, top: 0, right: 320, bottom: 200 };
            kResultOk
        }
        unsafe fn onSize(&self, _r: *mut ViewRect) -> tresult {
            kResultOk
        }
        unsafe fn onFocus(&self, _on: TBool) -> tresult {
            kResultOk
        }
        unsafe fn setFrame(&self, _f: *mut IPlugFrame) -> tresult {
            kResultOk
        }
        unsafe fn canResize(&self) -> tresult {
            kResultFalse
        }
        unsafe fn checkSizeConstraint(&self, _r: *mut ViewRect) -> tresult {
            kResultOk
        }
    }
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
