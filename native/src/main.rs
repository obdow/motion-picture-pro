#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod bench;
mod export;
mod gpu;
mod media;
mod player;
mod timeline;
mod ui;

fn main() {
    let started = std::time::Instant::now();
    media::quiet();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tmp = std::env::temp_dir();
    let r = match args.first().map(String::as_str) {
        Some("--selftest") => gpu::Gpu::headless().and_then(|g| bench::selftest(&g, &args[1], &tmp)),
        Some("--measure") => gpu::Gpu::headless().and_then(|g| bench::measure(&g, &args[1], &tmp, &mut |l| println!("{l}"))),
        // --probe results.txt files...
        Some("--probe") => ui::run(args[2..].to_vec(), started, Some(ui::Probe::new(args[1].clone(), 6.0))),
        _ => ui::run(args, started, None),
    };
    if let Err(e) = r {
        eprintln!("{e}");
        println!("{e}");
        std::process::exit(1);
    }
}
