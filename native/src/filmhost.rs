//! The process that runs one file with video plug-ins, and the memory that it shares with the editor.
//!
//! The editor asks, this process answers, one thing after the other. Pictures lie in shared memory, everything else
//! goes through the pipes as JSON, in the packets of `plughost.rs`.
use crate::media::Res;
use crate::ofx::{File, Params, Unit};
use crate::plughost::{TALK, end, init, pipes, receive, send, win};
use crossbeam_channel::{Receiver, unbounded};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ---- shared memory ------------------------------------------------------------------------
/// A piece of memory with a name, which both processes see.
pub struct Shared {
    pub name: String,
    pub len: usize,
    at: *mut u8,
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    map: memmap2::MmapMut,
    #[cfg(not(windows))]
    own: bool,
}
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    pub fn new(len: usize) -> Res<Shared> {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static N: AtomicU32 = AtomicU32::new(0);
        Self::make(format!("mpp-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)), len, true)
    }
    pub fn open(name: &str, len: usize) -> Res<Shared> {
        Self::make(name.into(), len, false)
    }
    #[cfg(windows)]
    fn make(name: String, len: usize, new: bool) -> Res<Shared> {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::*;
        let wide: Vec<u16> = format!("Local\\{name}\0").encode_utf16().collect();
        unsafe {
            let handle = if new {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    (len as u64 >> 32) as u32,
                    len as u32,
                    wide.as_ptr(),
                )
            } else {
                OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, wide.as_ptr())
            };
            let no = || format!("There is not enough memory for the plug-in: {}", std::io::Error::last_os_error());
            if handle.is_null() {
                return Err(no());
            }
            let at = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, len).Value as *mut u8;
            if at.is_null() {
                let e = no();
                CloseHandle(handle);
                return Err(e);
            }
            Ok(Shared { name, len, at, handle })
        }
    }
    #[cfg(not(windows))]
    fn make(name: String, len: usize, own: bool) -> Res<Shared> {
        let no = |e: std::io::Error| format!("There is not enough memory for the plug-in: {e}");
        let f = std::fs::OpenOptions::new().read(true).write(true).create(own).open(Path::new("/dev/shm").join(&name)).map_err(no)?;
        if own {
            f.set_len(len as u64).map_err(no)?;
        }
        let mut map = unsafe { memmap2::MmapMut::map_mut(&f) }.map_err(no)?;
        Ok(Shared { name, len, at: map.as_mut_ptr(), map, own })
    }
    pub fn write(&self, at: usize, b: &[u8]) {
        assert!(at + b.len() <= self.len);
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), self.at.add(at), b.len()) }
    }
    /// Only while the other side does not write.
    pub fn read(&self, at: usize, n: usize) -> &[u8] {
        assert!(at + n <= self.len);
        unsafe { std::slice::from_raw_parts(self.at.add(at), n) }
    }
    /// Half floats from a place that is counted in bytes.
    pub fn at(&self, from: usize) -> *mut u16 {
        assert!(from < self.len);
        unsafe { self.at.add(from) as *mut u16 }
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Memory::{MEMORY_MAPPED_VIEW_ADDRESS, UnmapViewOfFile};
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at as *mut _ });
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
        #[cfg(not(windows))]
        if self.own {
            _ = &self.map;
            _ = std::fs::remove_file(Path::new("/dev/shm").join(&self.name));
        }
    }
}

// ---- the process ------------------------------------------------------------------------------
struct Shop {
    file: Res<File>,
    orders: Receiver<(u32, Json)>,
    units: HashMap<u32, Unit>,
    area: Option<Shared>,
}
thread_local! { static SHOP: RefCell<Option<Shop>> = const { RefCell::new(None) }; }
static OUT: Mutex<Option<(std::fs::File, Instant)>> = Mutex::new(None);

fn say(who: u32, j: &Json) {
    if let Some((o, _)) = &mut *OUT.lock().unwrap() {
        _ = send(o, TALK, who, &[j.to_string().as_bytes()]);
    }
}
/// Tells the editor that a long piece of work goes on.
pub fn alive() {
    let mut o = OUT.lock().unwrap();
    if let Some((o, last)) = &mut *o
        && last.elapsed() > Duration::from_millis(500)
    {
        *last = Instant::now();
        _ = send(o, TALK, 0, &[br#"{"alive":true}"#]);
    }
}
pub fn host(file: &str) {
    let Ok((mut inp, out)) = pipes() else { return };
    init();
    *OUT.lock().unwrap() = Some((out, Instant::now()));
    let (tx, orders) = unbounded();
    let wake = win::waker();
    std::thread::spawn(move || {
        while let Some((_, who, b)) = receive(&mut inp) {
            if let Ok(j) = serde_json::from_slice(&b) {
                _ = tx.send((who, j));
                wake();
            }
        }
        // The editor has closed.
        end();
    });
    let file = File::open(Path::new(file));
    SHOP.set(Some(Shop { file, orders, units: HashMap::new(), area: None }));
    win::run(turn);
}
/// Does what has come in. Between two orders, windows of the plug-in get their turn.
fn turn() -> Option<Duration> {
    SHOP.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return Some(Duration::from_millis(20)) };
        let s = s.as_mut()?;
        while let Ok((who, j)) = s.orders.try_recv() {
            let r = s.order(who, &j);
            let says = s.units.get(&who).map(|u| u.messages()).unwrap_or_default();
            let mut a = match r {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "err": e }),
            };
            a["n"] = j["n"].clone();
            if !says.is_empty() {
                a["says"] = json!(says);
            }
            say(who, &a);
        }
        None
    })
}
impl Shop {
    fn order(&mut self, who: u32, j: &Json) -> Res<Json> {
        let bad = |e: serde_json::Error| e.to_string();
        let num = |k: &str| j[k].as_f64().unwrap_or(0.0);
        let set: Option<Params> = if j["set"].is_null() { None } else { Some(serde_json::from_value(j["set"].clone()).map_err(bad)?) };
        let (t, dur) = (num("t"), num("dur").max(1.0));
        let size: Option<[f64; 2]> = serde_json::from_value(j["size"].clone()).ok();
        let what = j["do"].as_str().unwrap_or_default();
        if what == "new" {
            let f = self.file.as_ref().map_err(|e| e.clone())?;
            let uid = j["uid"].as_str().unwrap_or_default();
            let u = Unit::new(f, uid, &set.unwrap_or_default(), size.ok_or("No size")?, dur, num("fps"), j["export"] == true)?;
            self.units.insert(who, u);
            return Ok(true.into());
        }
        if what == "drop" {
            self.units.remove(&who);
            return Ok(true.into());
        }
        let u = self.units.get_mut(&who).ok_or("This plug-in is not running")?;
        let news = |n: crate::ofx::News| json!({ "edits": n.edits, "hide": n.hide, "off": n.off, "opts": n.opts, "note": n.note });
        Ok(match what {
            "edited" => news(u.edited(&set.unwrap_or_default(), t)),
            "press" => news(u.press(j["k"].as_str().unwrap_or_default(), &set.unwrap_or_default(), t)),
            "needs" => {
                set.iter().for_each(|l| u.take(l));
                json!(u.needs(t, size))
            }
            "draw" => {
                set.iter().for_each(|l| u.take(l));
                let (w, h) = (num("w") as usize, num("h") as usize);
                let times: Vec<f64> = serde_json::from_value(j["times"].clone()).map_err(bad)?;
                let (name, len) = (j["area"].as_str().unwrap_or_default(), num("len") as usize);
                let one = w * h * 8;
                if one == 0 || len < one * (times.len() + 1) {
                    return Err("The picture does not fit".into());
                }
                if self.area.as_ref().is_none_or(|a| a.name != name) {
                    self.area = Some(Shared::open(name, len)?);
                }
                let a = self.area.as_ref().unwrap();
                let pics = times.iter().enumerate().map(|(i, t)| (*t, a.at(i * one) as *const u16)).collect();
                let off: [i32; 2] = serde_json::from_value(j["off"].clone()).map_err(bad)?;
                let to = a.at(times.len() * one);
                u.draw(Unit::job(t, dur, size.ok_or("No size")?, num("scale"), w, h, off, pics, j["draft"] == true), to)?;
                true.into()
            }
            _ => return Err("Unknown order".into()),
        })
    }
}

#[test]
fn memory_is_shared() {
    let a = Shared::new(4096).unwrap();
    let b = Shared::open(&a.name, 4096).unwrap();
    unsafe { *a.at(4094) = 77 };
    assert_eq!(unsafe { *b.at(4094) }, 77);
    drop(a);
    assert!(Shared::open(&b.name, 4096).is_err());
}
