//! Folders, settings that stay between sessions, and autosaves.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}
/// Where Windows keeps the settings of programs.
fn roaming() -> PathBuf {
    env("APPDATA").or_else(|| env("XDG_CONFIG_HOME")).or_else(|| Some(env("HOME")?.join(".config"))).unwrap_or_else(std::env::temp_dir)
}
/// Where version 1 keeps its settings. Electron names the folder after one of two names of the app.
pub fn version1() -> PathBuf {
    let [a, b] = ["Motion Picture Pro", "motion-picture-pro"].map(|n| roaming().join(n));
    if !a.join("settings.json").exists() && b.join("settings.json").exists() { b } else { a }
}
/// The app's own folder. Version 1 has another one, so both can be used side by side.
pub fn data() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = env("MPP_DATA").unwrap_or_else(|| roaming().join("Motion Picture Pro 2"));
        _ = std::fs::create_dir_all(&d);
        d
    })
}
/// Each program of the suite has settings of its own.
fn settings() -> &'static str {
    if crate::suite::graphics() { "graphics.json" } else { "settings.json" }
}
pub fn home(folder: &str) -> PathBuf {
    env("USERPROFILE").or_else(|| env("HOME")).unwrap_or_else(std::env::temp_dir).join(folder)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub recent: Vec<String>,
    /// Shortcuts that were changed, by command.
    pub keys: HashMap<String, Vec<String>>,
    pub cache_dir: Option<String>,
    pub record_dir: Option<String>,
    pub use_proxies: bool,
    pub auto_previews: bool,
    /// The processor decodes, even when the graphics chip could.
    pub no_hw: bool,
    /// The version whose news were shown.
    pub seen: String,
    /// Whether the app asks for newer versions by itself, when it did last, what it found, and the one that was skipped.
    pub updates: bool,
    pub update_asked: u64,
    pub update: Option<crate::update::Offer>,
    pub skipped: String,
    /// How the panels are arranged now, and the layout that this began with.
    #[serde(deserialize_with = "crate::ui::desk::read")]
    pub desk: crate::ui::desk::Desk,
    pub layout: String,
    /// Layouts that were saved, and the arrangement before the last one was chosen.
    #[serde(deserialize_with = "crate::ui::desk::read")]
    pub layouts: Vec<crate::ui::desk::Named>,
    #[serde(deserialize_with = "crate::ui::desk::read")]
    pub layout_before: Option<crate::ui::desk::Named>,
    /// Where panels had their own windows, by their names in files.
    pub places: HashMap<String, [i32; 4]>,
    pub closed: Vec<String>,
    /// Width of the list of layers.
    pub layers: f32,
    pub preview: f32,
    pub volume: f32,
    pub perf: crate::perf::Rules,
    pub record: crate::record::Choice,
    pub scopes: [u8; 2],
    /// The loudness to aim at.
    pub target: f64,
    /// The last export settings.
    pub export: Option<serde_json::Value>,
    pub export_dir: Option<String>,
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    /// The screen that shows only the picture, by Windows' name for it.
    pub video: Option<String>,
    pub video_on: bool,
    pub models: HashMap<String, String>,
    pub effect_presets: Vec<OwnPreset>,
}
/// Settings of an effect that were saved under a name.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OwnPreset {
    pub kind: String,
    pub name: String,
    pub params: indexmap::IndexMap<String, crate::model::Value>,
}
impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            recent: vec![],
            keys: HashMap::new(),
            cache_dir: None,
            record_dir: None,
            use_proxies: true,
            auto_previews: false,
            no_hw: false,
            seen: String::new(),
            updates: true,
            update_asked: 0,
            update: None,
            skipped: String::new(),
            desk: Default::default(),
            layout: "Standard".into(),
            layouts: vec![],
            layout_before: None,
            places: HashMap::new(),
            closed: vec![],
            layers: 560.0,
            preview: if crate::suite::graphics() { 1.0 } else { 0.5 },
            volume: 1.0,
            perf: Default::default(),
            record: Default::default(),
            scopes: [1, 2],
            target: -14.0,
            export: None,
            export_dir: None,
            window: None,
            maximized: false,
            video: None,
            video_on: false,
            models: HashMap::new(),
            effect_presets: vec![],
        }
    }
}
impl Prefs {
    pub fn load() -> Self {
        let read = |f: PathBuf| serde_json::from_str::<Prefs>(&std::fs::read_to_string(f).ok()?).ok();
        let now = read(data().join(settings())).map(|mut p| {
            p.desk.check();
            p.desk.close_source();
            p
        });
        now.unwrap_or_else(|| {
            // The first start takes over what was set in version 1.
            let old = if env("MPP_DATA").is_some() || crate::suite::graphics() { None } else { read(version1().join("settings.json")) };
            let old = old.unwrap_or_default();
            Prefs {
                recent: old.recent,
                keys: old.keys,
                record_dir: old.record_dir,
                use_proxies: old.use_proxies,
                perf: old.perf,
                ..Default::default()
            }
        })
    }
    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            _ = write_safely(&data().join(settings()), s.as_bytes());
        }
    }
    /// The folder for files that can be made again.
    pub fn cache(&self) -> PathBuf {
        let d = self.cache_dir.as_ref().map_or_else(|| data().join("media-cache"), PathBuf::from);
        _ = std::fs::create_dir_all(&d);
        d
    }
    pub fn remember(&mut self, file: &str) {
        self.recent.retain(|f| f != file);
        self.recent.insert(0, file.into());
        self.recent.truncate(12);
        self.save();
    }
}
/// A crash or a full disk while saving must not destroy the old file.
pub fn write_safely(to: &Path, data: &[u8]) -> Result<(), String> {
    let mut t = to.as_os_str().to_owned();
    t.push(".saving");
    let t = PathBuf::from(t);
    let r = (|| {
        use std::io::Write;
        let mut f = std::fs::File::create(&t)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&t, to)
    })();
    r.map_err(|e| {
        _ = std::fs::remove_file(&t);
        match e.kind() {
            std::io::ErrorKind::StorageFull => "The disk is full".into(),
            std::io::ErrorKind::PermissionDenied => "Windows would not let the app write there".into(),
            _ => e.to_string(),
        }
    })
}
/// A name for a file made from another one. Changes when the original changes.
pub fn cache_key(path: &str, extra: &str) -> String {
    let m = std::fs::metadata(path).ok();
    let time = m.as_ref().and_then(|m| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let text = format!("{path}|{}|{time}|{extra}", m.map_or(0, |m| m.len()));
    let hash = |seed: u64| text.bytes().fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{:016x}{:016x}", hash(0xcbf2_9ce4_8422_2325), hash(0x9e37_79b9_7f4a_7c15))
}

// ---- autosave ----------------------------------------------------------------------
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Saved {
    pub file: String,
    pub name: String,
    pub id: String,
    /// Milliseconds since 1970.
    pub at: u64,
}
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn auto_dir() -> PathBuf {
    let d = data().join(if crate::suite::graphics() { "graphics-autosave" } else { "autosave" });
    _ = std::fs::create_dir_all(&d);
    d
}
pub fn autosaves() -> Vec<Saved> {
    let Ok(l) = std::fs::read_dir(auto_dir()) else { return vec![] };
    let mut l: Vec<Saved> = l
        .flatten()
        .filter_map(|e| {
            let f = e.file_name().into_string().ok()?;
            let (id, t) = f.strip_suffix(crate::suite::me().ext())?.strip_suffix('.')?.split_once("__")?;
            Some(Saved { file: e.path().to_string_lossy().into(), name: String::new(), id: id.into(), at: t.parse().ok()? })
        })
        .collect();
    l.sort_by_key(|s| std::cmp::Reverse(s.at));
    l
}
/// Keeps the last 20 versions of each project.
pub fn autosave(id: &str, name: &str, json: &str) -> Result<(), String> {
    let at = now_ms();
    let f = auto_dir().join(format!("{id}__{at}.{}", crate::suite::me().ext()));
    write_safely(&f, json.as_bytes())?;
    for old in autosaves().iter().filter(|s| s.id == id).skip(20) {
        _ = std::fs::remove_file(&old.file);
    }
    let s = Saved { file: f.to_string_lossy().into(), name: name.into(), id: id.into(), at };
    write_safely(&auto_dir().join("open.json"), serde_json::to_string(&s).unwrap_or_default().as_bytes())
}
/// The work was saved or given up, so there is nothing to recover.
pub fn autosave_done() {
    _ = std::fs::remove_file(auto_dir().join("open.json"));
}
/// What was open when the app last stopped without closing properly.
pub fn crashed() -> Option<Saved> {
    let s: Saved = serde_json::from_str(&std::fs::read_to_string(auto_dir().join("open.json")).ok()?).ok()?;
    Path::new(&s.file).exists().then_some(s)
}
/// Day and time of a moment, in the user's time zone.
pub fn date(ms: u64) -> String {
    let (y, m, d, h, min) = local(ms);
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y}, {h}:{min:02}", M[(m as usize - 1).min(11)])
}
#[cfg(windows)]
pub fn local(ms: u64) -> (i64, u32, u32, u32, u32) {
    use windows_sys::Win32::{Foundation::*, System::Time::*};
    unsafe {
        let t = (ms + 11_644_473_600_000) * 10_000;
        let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut a, mut b): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        FileTimeToSystemTime(&f, &mut a);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &a, &mut b);
        (b.wYear as i64, b.wMonth as u32, b.wDay as u32, b.wHour as u32, b.wMinute as u32)
    }
}
#[cfg(not(windows))]
pub fn local(ms: u64) -> (i64, u32, u32, u32, u32) {
    let s = ms as i64 / 1000;
    let z = s.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let t = s.rem_euclid(86400);
    (yoe + era * 400 + (m <= 2) as i64, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32, (t / 3600) as u32, (t / 60 % 60) as u32)
}
