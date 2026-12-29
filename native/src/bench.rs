//! Measurements for comparing PCs and versions, and a self-test that needs no window.
use crate::export::{self, Codec, Encoder, Job, Settings, plain_name};
use crate::gpu::{Gpu, Picture, Renderer, SCREEN};
use crate::media::{self, AudioReader, Frame, RATE, Res, VideoReader};
use crate::player::sample_of;
use crate::timeline::{Media, Project};
use std::sync::Arc;
use std::time::Instant;

/// Memory in MB: what the app uses now, the most it has used, and what the PC has.
pub fn memory() -> (f64, f64, f64) {
    const MB: f64 = 1048576.0;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::{ProcessStatus::*, SystemInformation::*, Threading::GetCurrentProcess};
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let mut s: MEMORYSTATUSEX = std::mem::zeroed();
        s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        GlobalMemoryStatusEx(&mut s);
        (c.WorkingSetSize as f64 / MB, c.PeakWorkingSetSize as f64 / MB, s.ullTotalPhys as f64 / MB)
    }
    #[cfg(not(windows))]
    {
        let read = |f: &str, k: &str| {
            std::fs::read_to_string(f)
                .ok()
                .and_then(|t| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok()))
                .unwrap_or(0.0)
                * 1024.0
                / MB
        };
        (read("/proc/self/status", "VmRSS"), read("/proc/self/status", "VmHWM"), read("/proc/meminfo", "MemTotal"))
    }
}

fn project(m: Media) -> Project {
    let mut p = Project::default();
    let id = p.add_media(m);
    p.place(id, 0);
    p
}
/// How fast a file decodes. Stops after a few seconds.
fn decode(m: &Media, hw: bool) -> Res<(f64, &'static str, f64)> {
    let mut r = VideoReader::open(&m.path, hw)?;
    let (f, t) = (m.fps.val(), Instant::now());
    let mut n = 0;
    while t.elapsed().as_secs_f64() < 3.0 && (n as f64) < m.duration * f - 1.0 {
        r.at(n as f64 / f)?;
        n += 1;
    }
    Ok((n as f64 / t.elapsed().as_secs_f64(), r.how(), r.stats.copy * 1e3 / n.max(1) as f64))
}
/// How many finished preview pictures per second the graphics chip can draw.
fn draw(gpu: &Gpu, m: &Media, blur: f32) -> Res<f64> {
    let mut r = VideoReader::open(&m.path, true)?;
    let frames: Vec<Arc<Frame>> = (0..4).map(|i| r.at(i as f64 / m.fps.val())).collect::<Res<_>>()?;
    let mut d = Renderer::new(gpu.clone());
    let to = gpu.target(1280, 720, SCREEN);
    let t = Instant::now();
    let mut n = 0;
    while t.elapsed().as_secs_f64() < 2.0 {
        let p = Picture { frame: &frames[n % frames.len()], rotation: r.rotation, color: r.color, blur };
        d.draw(Some(&p), (m.width, m.height), &to)?;
        n += 1;
        if n % 3 == 0 {
            _ = gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely());
        }
    }
    _ = gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely());
    Ok(n as f64 / t.elapsed().as_secs_f64())
}

/// Measures one file and describes the result. `say` gets each line as it is known.
pub fn measure(gpu: &Gpu, path: &str, dir: &std::path::Path, say: &mut dyn FnMut(String)) -> Res<()> {
    let m = media::probe(path)?;
    let i = &gpu.info;
    say(format!("Motion Picture Pro {}", env!("CARGO_PKG_VERSION")));
    say(format!("Graphics: {} ({:?}, {:?}) {} {}", i.name, i.backend, i.device_type, i.driver, i.driver_info));
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    say(format!("Processor threads: {cores}. Memory: {:.0} GB", memory().2 / 1024.0));
    if !m.has_video {
        return Err("Choose a file with a picture".into());
    }
    say(format!("Clip: {} {} {}x{} at {:.2} fps", m.codec, m.pix, m.width, m.height, m.fps.val()));
    for (hw, name) in [(true, "Decoding, best way"), (false, "Decoding, processor only")] {
        match decode(&m, hw) {
            Ok((f, how, copy)) => {
                let c = if how == "graphics chip" { format!(", {copy:.1} ms per picture to copy") } else { String::new() };
                say(format!("{name}: {f:.0} fps with the {how}{c}"));
            }
            Err(e) => say(format!("{name}: {e}")),
        }
    }
    say(format!("Drawing the preview: {:.0} fps, with blur {:.0} fps", draw(gpu, &m, 0.0)?, draw(gpu, &m, 40.0)?));
    let mut p = project(m);
    let id = p.clips[0].id;
    p.set_blur(id, 10.0);
    let p = Arc::new(p);
    let n = p.len().min((p.fps.val() * 8.0) as i64);
    let out = dir.join("motion-picture-pro-speed-test.mp4").to_string_lossy().into_owned();
    let mut hw_worked = false;
    for (enc, codec) in [(Encoder::Auto, Codec::H264), (Encoder::Auto, Codec::H265), (Encoder::Cpu, Codec::H264)] {
        if enc == Encoder::Cpu && !hw_worked {
            continue; // the first run already used the processor
        }
        let s = Settings { codec, encoder: enc, ..Default::default() };
        match export::run(gpu, &p, &s, &out, 0..n, &Job::default()) {
            Ok(r) => {
                hw_worked |= !r.encoder.starts_with("lib");
                let size = std::fs::metadata(&out).map_or(0, |m| m.len()) as f64 / 1048576.0;
                say(format!(
                    "Export {codec:?} with the {} ({}): {:.0} fps, {size:.1} MB. Per picture: decode {:.1}, copy {:.1}, draw {:.1}, encode {:.1} ms",
                    plain_name(&r.encoder),
                    r.encoder,
                    r.fps(),
                    r.decode,
                    r.copy,
                    r.draw,
                    r.encode
                ));
                for x in r.refused {
                    say(format!("  not used: {x}"));
                }
            }
            Err(e) => say(format!("Export {codec:?}: {e}")),
        }
    }
    _ = std::fs::remove_file(&out);
    let (now, peak, _) = memory();
    say(format!("Memory: {now:.0} MB now, {peak:.0} MB at most"));
    Ok(())
}

/// Reads the frame number that the test footage carries as a bar code along its top edge.
fn number(rgba: &[u8], w: usize, h: usize) -> Option<i64> {
    let b = w / 32;
    let mut n = 0;
    for k in 0..16 {
        let x = k * b + b / 2;
        let v = rgba[(b.min(h) / 2 * w + x) * 4 + 1];
        if (90..165).contains(&v) {
            return None;
        }
        n |= ((v >= 165) as i64) << k;
    }
    Some(n)
}

/// Edits, exports and reads back test footage, and checks every frame and the sound.
pub fn selftest(gpu: &Gpu, footage: &str, dir: &std::path::Path) -> Res<()> {
    let mut bad = 0;
    let mut check = |name: &str, ok: bool, more: String| {
        println!("{} {name}{}{more}", if ok { "ok  " } else { "FAIL" }, if more.is_empty() { "" } else { ": " });
        bad += !ok as i32;
    };
    println!("Graphics: {} ({:?}) {}", gpu.info.name, gpu.info.backend, gpu.info.driver_info);
    let m = media::probe(footage)?;
    let f = m.fps.val();

    // Jumping around has to find the exact frame, in every order.
    let mut r = VideoReader::open(footage, true)?;
    println!("Decoding with the {}", r.how());
    let mut d = Renderer::new(gpu.clone());
    let to = gpu.target(m.width, m.height, SCREEN);
    let mut wrong = vec![];
    for n in [0, 1, 2, 59, 60, 61, 300, 299, 30, 119, 120, 599, 598, 0] {
        let x = r.at(n as f64 / f)?;
        d.draw(Some(&Picture { frame: &x, rotation: 0, color: r.color, blur: 0.0 }), (m.width, m.height), &to)?;
        let got = number(&gpu.read(&to), m.width as usize, m.height as usize);
        if got != Some(n) {
            wrong.push(format!("{n} showed {got:?}"));
        }
    }
    check("Jumping finds the exact frame", wrong.is_empty(), wrong.join(", "));

    // A timeline with cuts, a gap and a moved clip.
    let mut p = project(m.clone());
    p.split(40);
    let b = p.split(100).ok_or("no split")?;
    p.split(130);
    p.delete(b, false); // a gap from 100 to 130
    let c = p.clips[1].id;
    p.delete(c, true); // 40 to 100 goes, and the rest moves up
    let last = p.clips.last().ok_or("no clip")?.id;
    p.trim_end(last, 110);
    let p = Arc::new(p);
    println!("Timeline: {:?}", p.clips.iter().map(|c| (c.start, c.dur, c.src_in)).collect::<Vec<_>>());
    for (codec, ten_bit, encoder) in
        [(Codec::H264, false, Encoder::Auto), (Codec::H264, false, Encoder::Cpu), (Codec::H265, true, Encoder::Auto)]
    {
        let s = Settings { codec, ten_bit, encoder, ..Default::default() };
        let out = dir.join("selftest.mp4").to_string_lossy().into_owned();
        let r = export::run(gpu, &p, &s, &out, 0..p.len(), &Job::default())?;
        let name = format!("{codec:?} export with {}", r.encoder);
        r.refused.iter().for_each(|x| println!("     not used: {x}"));
        let o = media::probe(&out)?;
        check(
            &format!("{name}: size and length"),
            (o.width, o.height, o.fps) == (p.width, p.height, p.fps) && ((o.duration * f).round() as i64) == p.len(),
            format!("{}x{} {:.3} s, {:.0} fps", o.width, o.height, o.duration, r.fps()),
        );
        let mut v = VideoReader::open(&out, true)?;
        let mut wrong = vec![];
        for n in 0..p.len() {
            let x = v.at(n as f64 / f)?;
            d.draw(Some(&Picture { frame: &x, rotation: 0, color: v.color, blur: 0.0 }), (m.width, m.height), &to)?;
            let got = number(&gpu.read(&to), m.width as usize, m.height as usize);
            let want = p.at(n).map_or(0, |c| (p.src_time(c, n) * f).round() as i64); // a gap is black, which reads as 0
            if got != Some(want) {
                wrong.push(format!("{n} showed {got:?}, not {want}"));
            }
        }
        check(&format!("{name}: every frame is the right one"), wrong.is_empty(), wrong.into_iter().take(6).collect::<Vec<_>>().join(", "));
        // The sound has to sit where the edit put it. Compare with the source at each clip.
        let (mut a, mut b) = (AudioReader::open(footage)?, AudioReader::open(&out)?);
        let mut worst = (0i64, 1f64);
        for c in &p.clips {
            const N: usize = 9600;
            let at = sample_of(c.start, p.fps) + 4800;
            let mut x = vec![0f32; N * 2];
            a.read((c.src_in * RATE as f64).round() as i64 + 4800, &mut x);
            let mut y = vec![0f32; (N + 960) * 2];
            b.read(at - 480, &mut y);
            let score = |lag: usize| {
                let (mut xy, mut xx, mut yy) = (0f64, 1e-12, 1e-12);
                for i in 0..N {
                    let (p, q) = (x[i * 2] as f64, y[(i + lag) * 2] as f64);
                    (xy, xx, yy) = (xy + p * q, xx + p * p, yy + q * q);
                }
                xy / (xx * yy).sqrt()
            };
            let best = (0..960).map(|l| (l, score(l))).fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a });
            let lag = best.0 as i64 - 480;
            if lag.abs() > worst.0.abs() || best.1 < worst.1 {
                worst = (lag, best.1);
            }
        }
        check(
            &format!("{name}: the sound is in place"),
            worst.0.abs() <= 48 && worst.1 > 0.9,
            format!("{} samples off, {:.3} alike", worst.0, worst.1),
        );
        _ = std::fs::remove_file(&out);
    }
    // Canceling leaves nothing behind.
    let j = Job::default();
    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let out = dir.join("canceled.mp4").to_string_lossy().into_owned();
    let r = export::run(gpu, &p, &Settings { encoder: Encoder::Cpu, ..Default::default() }, &out, 0..p.len(), &j);
    let left = std::path::Path::new(&out).exists() || std::path::Path::new(&format!("{out}.part")).exists();
    check("Canceling leaves no file", matches!(&r, Err(e) if e == export::CANCELED) && !left, String::new());
    println!("Memory at most: {:.0} MB", memory().1);
    if bad > 0 { Err(format!("{bad} checks failed")) } else { Ok(()) }
}
