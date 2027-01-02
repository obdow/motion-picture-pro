//! Everything that the programs of the suite share. Each program is a few lines that start it: `main.rs` and `graphics.rs`.
mod ai;
mod anim;
mod app;
mod bench;
mod captions;
mod cmd;
mod compose;
mod derive;
mod doc;
mod dsp;
mod erase;
mod export;
mod feed;
mod filmhost;
mod films;
mod filmtest;
mod fonts;
mod frames;
mod glsl;
mod gpu;
mod graphic;
mod hear;
mod levels;
mod library;
mod link;
mod looks;
mod lut;
mod masks;
mod media;
mod mixer;
mod model;
mod models;
mod motion;
mod nodes;
mod ofx;
mod ops;
mod pack;
mod paint;
mod perf;
mod plan;
mod player;
mod plughost;
mod plugs;
mod plugtest;
mod prefs;
mod previews;
mod record;
mod rich;
mod settings;
mod share;
mod sherpa;
mod smart;
mod speech;
mod stretch;
pub mod suite;
mod svg;
mod time;
mod ui;
mod update;
mod vector;
mod vision;
mod vst;
mod work;
mod xmeml;

/// A mistake in the app is written down and shown, so that it can be reported.
fn note_mistakes() {
    static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let silent = std::env::args_os().nth(1).is_some_and(|a| a.to_string_lossy().starts_with("--"));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        before(i);
        let f = std::env::temp_dir().join(format!("{}-error.txt", suite::me().file()));
        let t = std::thread::current().name().unwrap_or("?").to_string();
        let text =
            format!("{} {}\nThread: {t}\n{i}\n\n{}", suite::name(), env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        _ = std::fs::write(&f, text);
        if !silent && !SHOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(suite::name())
                .set_description(format!("Something went wrong. Save your project under another name, then start the app again.\n\nThe details are in this file. Please send it along when you report this:\n{}", f.display()))
                .show();
        }
    }));
}

/// A helper that crashes has to be gone at once, because the editor waits for it. Windows would first keep it for a report,
/// or show a message about a missing file.
fn crash_at_once() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::{Diagnostics::Debug::*, Threading::*};
        unsafe extern "system" fn gone(_: *const EXCEPTION_POINTERS) -> i32 {
            unsafe { TerminateProcess(GetCurrentProcess(), 3) };
            0
        }
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        SetUnhandledExceptionFilter(Some(gone));
    }
}
/// Starts one of the programs of the suite.
pub fn start(program: suite::Program) {
    suite::begin(program);
    let started = std::time::Instant::now();
    note_mistakes();
    media::quiet();
    // The AV1 encoder writes about itself otherwise.
    unsafe { std::env::set_var("SVT_LOG", "1") };
    // Microsoft's AI engine reports to Microsoft unless this is set before it starts. The app sends nothing.
    unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") };
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().is_some_and(|a| ["--helper", "--plugins", "--video-plugins", "--plugin-scan"].contains(&a.as_str())) {
        crash_at_once();
    }
    if args.first().is_some_and(|a| a == "--helper") {
        return ai::helper();
    }
    // The process that runs plug-ins, and the one that looks what a file offers.
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("--plugins"), Some(f)) => return plughost::host(f),
        (Some("--video-plugins"), Some(f)) => return filmhost::host(f),
        (Some("--plugin-scan"), Some(f)) => return plughost::scan(f),
        _ => {}
    }
    let tmp = std::env::temp_dir();
    let r = match args.first().map(String::as_str) {
        Some("--selftest") if suite::graphics() => gpu::Gpu::headless().and_then(|g| bench::graphics(&g, &tmp)),
        Some("--selftest") => gpu::Gpu::headless().and_then(|g| bench::selftest(&g, &args[1], &tmp, None)),
        Some("--formats") => gpu::Gpu::headless().and_then(|g| bench::selftest(&g, &args[1], &tmp, Some(args.get(2).map_or("all", |a| a)))),
        Some("--measure") => gpu::Gpu::headless().and_then(|g| bench::measure(&g, &args[1], &tmp, &mut |l| println!("{l}"))),
        // --ai film voice: runs every AI tool once.
        Some("--ai") => bench::ai(&args[1], &args[2], &tmp),
        // --motion test: the self-test for these alone.
        Some("--motion") if args[1] == "test" => motion::test(&tmp).map(|r| println!("{r:?}")),
        // --motion file result steady|60: steadies a file, or gives it more frames.
        Some("--motion") => media::probe(&args[1]).and_then(|m| {
            let t = work::Task::new("motion", "", None);
            match args[3].parse::<f64>() {
                Ok(fps) => motion::smooth(&m, &args[2], 0.0, m.duration, fps, &t),
                Err(_) => motion::stabilize(&m, &args[2], 18, true, &t),
            }
        }),
        // --plugin-test folder: tries the plug-ins of a folder.
        Some("--plugin-test") => plugtest::run(&args[1]),
        // --record folder: records two seconds of the screen in every way there is.
        Some("--record") => record::test(args[1].as_ref()),
        // --frames project.mppro folder step: saves every step-th frame as a picture, to compare with other versions.
        Some("--frames") => gpu::Gpu::headless().and_then(|g| frames::run(&g, &args[1], &args[2], args[3].parse().unwrap_or(30))),
        // --guide: opens the guide like the button does, and waits until Windows has answered.
        Some("--guide") => {
            let r = if app::show_guide("") { Ok(()) } else { Err("The guide is missing".into()) };
            std::thread::sleep(std::time::Duration::from_secs(5));
            r
        }
        // --update: looks for a newer version. With MPP_UPDATES it also fetches and installs it.
        Some("--update") => update::test(),
        // --probe result.txt files: plays them in the real window and writes down how it went.
        Some("--probe") => {
            let p = app::Probe { out: args[1].clone(), since: None, step: 0, lines: vec![], busy: 0.0, window: 0.0, drawn: 0 };
            app::run(args[2..].to_vec(), started, Some(p))
        }
        _ => {
            // The folder that the app was started from may change.
            let full = |a: &String| std::path::absolute(a).map_or(a.clone(), |p| p.to_string_lossy().into_owned());
            app::run(args.iter().map(full).collect(), started, None)
        }
    };
    if let Err(e) = r {
        if args.first().is_none_or(|a| !a.starts_with("--")) {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(suite::name())
                .set_description(format!("The app could not start: {e}\n\nA newer graphics driver may help."))
                .show();
        }
        println!("{e}");
        std::process::exit(1);
    }
}
