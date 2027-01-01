//! The programs of the suite. They share everything in this library, and this says which one is running.
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Program {
    Picture,
    Graphics,
}
static ME: OnceLock<Program> = OnceLock::new();
pub fn begin(p: Program) {
    _ = ME.set(p);
}
pub fn me() -> Program {
    ME.get().copied().unwrap_or(Program::Picture)
}
pub fn graphics() -> bool {
    me() == Program::Graphics
}
pub fn name() -> &'static str {
    me().name()
}
impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::Picture => "Motion Picture Pro",
            Program::Graphics => "Motion Graphics Pro",
        }
    }
    /// Its name in files, and inside of projects.
    pub fn file(self) -> &'static str {
        match self {
            Program::Picture => "motion-picture-pro",
            Program::Graphics => "motion-graphics-pro",
        }
    }
    /// What its projects end with.
    pub fn ext(self) -> &'static str {
        match self {
            Program::Picture => "mppro",
            Program::Graphics => "mgpro",
        }
    }
    /// What its files are called.
    pub fn work(self) -> &'static str {
        match self {
            Program::Picture => "Motion Picture Pro project",
            Program::Graphics => "Motion Graphics Pro project",
        }
    }
    /// The program file. Both lie in the same folder.
    pub fn exe(self) -> Option<std::path::PathBuf> {
        let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let l = if cfg!(windows) {
            [format!("{}.exe", self.name()), format!("{}.exe", self.file())]
        } else {
            [self.file().into(), self.name().into()]
        };
        l.iter().map(|n| here.join(n)).find(|f| f.exists())
    }
    /// The endings of the projects it opens.
    pub fn opens(self) -> &'static [&'static str] {
        match self {
            Program::Picture => &["mppro", "rwproj"],
            Program::Graphics => &["mgpro"],
        }
    }
}
/// What the editor calls a clip or a sequence is a layer or a composition in Motion Graphics Pro.
pub fn words(s: &str) -> String {
    if !graphics() {
        return s.into();
    }
    let mut out = String::new();
    for w in s.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let bare = w.trim_end_matches(|c: char| !c.is_alphanumeric());
        out.push_str(match bare {
            "clip" => "layer",
            "clips" => "layers",
            "Clip" => "Layer",
            "Clips" => "Layers",
            "sequence" => "composition",
            "sequences" => "compositions",
            "Sequence" => "Composition",
            _ => bare,
        });
        out.push_str(&w[bare.len()..]);
    }
    out
}
/// Is this file a project of the program that is running?
pub fn opens(file: &str) -> bool {
    me().opens().contains(&crate::library::ext(file).as_str())
}
/// The name of a project file without its ending.
pub fn bare(file: &str) -> &str {
    [Program::Picture, Program::Graphics]
        .iter()
        .flat_map(|p| p.opens())
        .find_map(|e| file.strip_suffix(e)?.strip_suffix('.'))
        .unwrap_or(file)
}
/// Starts another program of the suite with a file. Says no when it is missing.
pub fn launch(p: Program, file: &str) -> bool {
    p.exe().and_then(|e| std::process::Command::new(e).arg(file).spawn().ok()).map(|c| *LAST.lock().unwrap() = Some(c)).is_some()
}
static LAST: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
/// Ends the program that was started last. Only for tests.
pub fn stop_last() {
    if let Some(mut c) = LAST.lock().unwrap().take() {
        _ = c.kill();
        _ = c.wait();
    }
}
