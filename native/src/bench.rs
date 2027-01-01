//! Measurements for comparing PCs and versions, and a self-test that needs no window.
use crate::compose::{Compositor, Opts, Pictures, Programs};
use crate::export::{self, Job, Order};
use crate::feed::{FeedOpts, Feeder};
use crate::gpu::{Gpu, SCREEN};
use crate::media::{self, AudioReader, RATE, Res, VideoReader};
use crate::model::*;
use crate::ops::Place;
use crate::plan::Which;
use crate::settings::*;
use crate::time::sample_of;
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

/// A project with one file on the timeline.
pub fn project(m: Media) -> Project {
    let mut p = Project::new("Test");
    {
        let s = p.seq_mut();
        if m.kind != MediaKind::Audio {
            (s.width, s.height, s.fps) = (m.width as u32, m.height as u32, m.fps);
        }
    }
    let pair = p.clips_from(&m, 0, None);
    p.media.insert(m.id.clone(), Arc::new(m));
    p.seq_mut().place(pair, Place::Overwrite, None, None);
    p
}
fn with_blur(p: &Project, amount: f64) -> Project {
    let mut p = p.clone();
    for t in &mut p.seq_mut().tracks {
        if t.kind == TrackKind::Video {
            for c in &mut Arc::make_mut(t).clips {
                let mut e = crate::looks::new_effect("blur");
                e.params.insert("radius".into(), Value::P(amount.into()));
                Arc::make_mut(c).effects.push(e);
            }
        }
    }
    p
}
fn order(p: &Arc<Project>, s: Settings, out: &str, to: i64) -> Order {
    Order { project: p.clone(), seq: p.active.clone(), from: 0, to, s, out: out.into(), hw: true, clean: Default::default() }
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
fn draw(progs: &Arc<Programs>, p: &Project) -> Res<f64> {
    let s = p.seq().clone();
    let mut feed = Feeder::new(4);
    let got: Vec<Pictures> = (0..4).map(|i| feed.get(&p.needs(&s, i, Which::All), &FeedOpts { hw: true, ..Default::default() })).collect();
    let mut d = Compositor::new(progs.clone());
    let to = progs.gpu.target(1280, 720, SCREEN);
    let wait = || _ = progs.gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely());
    let mut one = |i: usize| {
        let pic = d.frame(p, &s, i as i64 % 4, 1280, 720, &got[i % 4], &Opts::default(), Which::All);
        d.finish(&pic, &to, &s.bg, s.hdr, false);
        d.submit();
        d.trouble.take().map_or(Ok(()), Err)
    };
    one(0)?;
    wait();
    let (t, mut n) = (Instant::now(), 0);
    while t.elapsed().as_secs_f64() < 2.0 {
        one(n)?;
        n += 1;
        if n % 3 == 0 {
            wait();
        }
    }
    wait();
    Ok(n as f64 / t.elapsed().as_secs_f64())
}

/// Measures one file and describes the result. `say` gets each line as it is known.
pub fn measure(gpu: &Gpu, path: &str, dir: &std::path::Path, say: &mut dyn FnMut(String)) -> Res<()> {
    let m = media::probe(path)?;
    let i = &gpu.info;
    say(format!("{} {}", crate::suite::name(), env!("CARGO_PKG_VERSION")));
    say(format!("Graphics: {} ({:?}, {:?}) {} {}", i.name, i.backend, i.device_type, i.driver, i.driver_info));
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    say(format!("Processor: {}", crate::perf::cpu_name()));
    say(format!("Processor threads: {cores}. Memory: {:.0} GB", memory().2 / 1024.0));
    if m.kind != MediaKind::Video {
        return Err("Choose a video".into());
    }
    say(format!("Clip: {} {} {}x{} at {:.2} fps", m.codec, m.pix_fmt, m.width, m.height, m.fps.val()));
    for (hw, name) in [(true, "Decoding, best way"), (false, "Decoding, processor only")] {
        match decode(&m, hw) {
            Ok((f, how, copy)) => {
                let c = if how == "graphics chip" { format!(", {copy:.1} ms per picture to copy") } else { String::new() };
                say(format!("{name}: {f:.0} fps with the {how}{c}"));
            }
            Err(e) => say(format!("{name}: {e}")),
        }
    }
    let progs = Programs::new(gpu.clone());
    let t = Instant::now();
    progs.warm_all();
    say(format!("Preparing all effects: {:.1} s, once at every start, in the background", t.elapsed().as_secs_f64()));
    let p = project(m);
    let blurred = with_blur(&p, 40.0);
    let (plain, heavy) = (draw(&progs, &p)?, draw(&progs, &blurred)?);
    say(format!("Drawing the preview: {plain:.0} fps, with blur {heavy:.0} fps"));
    let p = Arc::new(with_blur(&p, 10.0));
    // Slow machines export less, so that this ends within a minute or two.
    let n = p.seq().duration().min((p.seq().fps.val() * 8.0) as i64).min((heavy * 4.0) as i64 + 4);
    let out = dir.join("motion-picture-pro-speed-test.mp4").to_string_lossy().into_owned();
    let mut hw_worked = false;
    for (encoder, vc) in [(Encoder::Auto, Vc::H264), (Encoder::Auto, Vc::Hevc), (Encoder::Cpu, Vc::H264)] {
        if encoder == Encoder::Cpu && !hw_worked {
            continue; // the first run already used the processor
        }
        let s = Settings { vc, encoder, ..Default::default() };
        match export::run(&progs, &order(&p, s, &out, n), &Job::default()) {
            Ok(r) => {
                hw_worked |= is_hw(&r.encoder);
                say(format!(
                    "Export {} with {} ({}): {:.0} fps, {:.1} MB. Per picture: decode {:.1}, copy {:.1}, draw {:.1}, encode {:.1} ms",
                    vc.name(),
                    plain_name(&r.encoder),
                    r.encoder,
                    r.fps(),
                    r.size as f64 / 1048576.0,
                    r.decode,
                    r.copy,
                    r.draw,
                    r.encode
                ));
                for x in r.refused {
                    say(format!("  not used: {x}"));
                }
            }
            Err(e) => say(format!("Export {}: {e}", vc.name())),
        }
    }
    _ = std::fs::remove_file(&out);
    let (now, peak, _) = memory();
    say(format!("Memory: {now:.0} MB now, {peak:.0} MB at most"));
    Ok(())
}

/// Reads the frame number that the test footage carries as a bar code along its top edge.
pub fn number(rgba: &[u8], w: usize, h: usize) -> Option<i64> {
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

/// Reads the bar codes of a file's frames, drawn small.
struct Reading {
    p: Project,
    s: Sequence,
    feed: Feeder,
    draw: Compositor,
    to: eframe::wgpu::Texture,
}
impl Reading {
    const W: u32 = 640;
    fn new(progs: &Arc<Programs>, path: &str, fps: Option<Fps>) -> Res<Self> {
        let mut m = media::probe(path)?;
        m.fps = fps.unwrap_or(m.fps);
        let p = project(m);
        let s = (**p.seq()).clone();
        let h = Self::W * s.height / s.width;
        Ok(Reading { p, s, feed: Feeder::new(4), draw: Compositor::new(progs.clone()), to: progs.gpu.target(Self::W, h, SCREEN) })
    }
    fn at(&mut self, f: i64) -> Option<i64> {
        let got = self.feed.get(&self.p.needs(&self.s, f, Which::All), &FeedOpts { hw: true, ..Default::default() });
        let (w, h) = (self.to.width(), self.to.height());
        let pic = self.draw.frame(&self.p, &self.s, f, w, h, &got, &Opts::default(), Which::All);
        self.draw.finish(&pic, &self.to, "#000000", false, false);
        self.draw.submit();
        number(&self.draw.gpu.read(&self.to), w as usize, h as usize)
    }
}
/// Edits, exports and reads back test footage, and checks every frame and the sound.
/// Motion Graphics Pro: draws a graphic, uses it in a film, exports it without a background, and reads a drawing.
pub fn graphics(gpu: &Gpu, dir: &std::path::Path) -> Res<()> {
    let dir = &dir.join(format!("motion-graphics-pro-test-{}", std::process::id()));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut bad = 0;
    let mut check = |name: &str, ok: bool, more: String| {
        println!("{} {name}{}{more}", if ok { "ok  " } else { "FAIL" }, if more.is_empty() { "" } else { ": " });
        bad += !ok as i32;
    };
    println!("Graphics: {} ({:?}) {}", gpu.info.name, gpu.info.backend, gpu.info.driver_info);
    let progs = Programs::new(gpu.clone());
    let at = |px: &[u8], x: usize, y: usize| <[u8; 3]>::try_from(&px[(y * 640 + x) * 4..][..3]).unwrap();
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 6);
    let g = crate::link::sample(255.0);
    let (red, blue, white, black) = ([255, 0, 0], [0, 0, 255], [255, 255, 255], [0, 0, 0]);
    // The square is on the right, and a quarter of a turn later at the bottom.
    let px = crate::frames::pixels(progs.clone(), &g, g.seq(), 0, 640, 360)?;
    let l = [(420, 180, red), (320, 300, blue), (200, 300, black), (320, 80, black)].map(|(x, y, c)| (at(&px, x, y), c));
    check("Shapes, and a layer that shows through another one", l.iter().all(|x| near(x.0, x.1)), format!("{l:?}"));
    let px = crate::frames::pixels(progs.clone(), &g, g.seq(), 30, 640, 360)?;
    check("A layer follows a null that turns", near(at(&px, 320, 250), red) && near(at(&px, 420, 180), black), String::new());
    // In a film, above something white.
    let f = dir.join("Sample.mgpro").to_string_lossy().into_owned();
    std::fs::write(&f, g.to_json()).map_err(|e| e.to_string())?;
    let mut p = Project::with("Film", Sequence::new("S", 640, 360, Fps { num: 30, den: 1 }, 2, 1));
    let c = Clip { color: Some("#ffffff".into()), ..Clip::new(ClipKind::Solid, 0, 60) };
    Arc::make_mut(&mut p.seq_mut().tracks[0]).clips.push(Arc::new(c));
    let (m, t) = crate::link::open(&f, "")?.0.remove(0);
    let m = Arc::new(m);
    p.media.insert(m.id.clone(), m.clone());
    p.take_graphic(&m.id, t);
    let pair = p.clips_from(&p.media[&m.id].clone(), 0, None);
    p.seq_mut().place(pair, crate::ops::Place::Top, None, None);
    let px = crate::frames::pixels(progs.clone(), &p, p.seq(), 0, 640, 360)?;
    let l = [(420, 180, red), (320, 300, blue), (200, 300, white), (320, 80, white)].map(|(x, y, c)| (at(&px, x, y), c));
    check("A graphic in a film", l.iter().all(|x| near(x.0, x.1)), format!("{l:?}"));
    // Exported without a background.
    let (g, out) = (Arc::new(g), dir.join("graphic.mov").to_string_lossy().into_owned());
    let s = presets().into_iter().find(|p| p.id == "prores4").ok_or("No such preset")?.s;
    let r = export::run(&progs, &order(&g, s, &out, 60), &Job::default());
    let a = r.and_then(|_| media::probe(&out));
    check("Exports without a background", a.as_ref().is_ok_and(|m| m.has_alpha), a.map_or_else(|e| e, |m| m.pix_fmt));
    // A drawing.
    let f = dir.join("Logo.svg").to_string_lossy().into_owned();
    std::fs::write(&f, include_str!("../assets/graphics.svg")).map_err(|e| e.to_string())?;
    let (q, less) = crate::svg::project(&f, "Logo")?;
    let px = crate::frames::pixels(progs.clone(), &q, q.seq(), 0, 640, 640)?;
    let l = [(380, 240, [242, 183, 5]), (260, 240, [244, 241, 234]), (260, 380, [201, 143, 0]), (440, 340, [23, 24, 27])];
    let l = l.map(|(x, y, c)| (at(&px, x, y), c));
    check("A drawing becomes shapes", !less && l.iter().all(|x| near(x.0, x.1)), format!("{l:?}"));
    _ = std::fs::remove_dir_all(dir);
    if bad > 0 { Err(format!("{bad} checks failed")) } else { Ok(()) }
}
pub fn selftest(gpu: &Gpu, footage: &str, dir: &std::path::Path, only: Option<&str>) -> Res<()> {
    let quick = only.is_none();
    // Several of these may run at the same time.
    let dir = &dir.join(format!("motion-picture-pro-test-{}", std::process::id()));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut bad = 0;
    let mut check = |name: &str, ok: bool, more: String| {
        println!("{} {name}{}{more}", if ok { "ok  " } else { "FAIL" }, if more.is_empty() { "" } else { ": " });
        bad += !ok as i32;
    };
    println!("Graphics: {} ({:?}) {}", gpu.info.name, gpu.info.backend, gpu.info.driver_info);
    if quick {
        crate::pack::check(gpu, &mut |n, ok, more| check(&n, ok, more));
    }
    let progs = Programs::new(gpu.clone());
    let m = media::probe(footage)?;
    println!("Decoding with the {}", VideoReader::open(footage, true)?.how());

    // Jumping around has to find the exact frame, in every order.
    let mut r = Reading::new(&progs, footage, None)?;
    let wrong: Vec<_> = [0, 1, 2, 59, 60, 61, 300, 299, 30, 119, 120, 599, 598, 0]
        .into_iter()
        .filter_map(|n| r.at(n).filter(|g| *g == n).is_none().then(|| n.to_string()))
        .collect();
    check("Jumping finds the exact frame", wrong.is_empty(), wrong.join(", "));

    // A timeline with cuts, a gap and a moved clip.
    let mut p = project(m);
    {
        let s = p.seq_mut();
        s.split(40, None);
        s.split(100, None);
        s.split(130, None);
        s.lift(100, 130);
        s.extract(40, 100);
        s.extract(180, s.duration());
    }
    let p = Arc::new(p);
    let s0 = p.seq().clone();
    let (f, len) = (s0.fps.val(), s0.duration());
    let show = |t: &Track| t.clips.iter().map(|c| (c.start, c.dur, c.src_in)).collect::<Vec<_>>();
    println!("Timeline: {:?}", s0.tracks.iter().filter(|t| !t.clips.is_empty()).map(|t| show(t)).collect::<Vec<_>>());
    let pictures = s0.tracks.iter().find(|t| t.kind == TrackKind::Video && !t.clips.is_empty()).ok_or("no clips")?.clone();
    let sounds = s0.tracks.iter().find(|t| t.kind == TrackKind::Audio && !t.clips.is_empty()).ok_or("no sound")?.clone();
    // Tells whether a graphics chip did the encoding.
    let mut test = |id: &str, s: Settings| -> Res<bool> {
        let out = dir.join(format!("selftest.{}", s.ext)).to_string_lossy().into_owned();
        let r = match export::run(&progs, &order(&p, s.clone(), &out, len), &Job::default()) {
            Ok(r) => r,
            Err(e) => {
                check(&format!("{id}: exports"), false, e);
                return Ok(false);
            }
        };
        let name = format!("{id} with {}", r.encoder);
        r.refused.iter().for_each(|x| println!("     not used: {x}"));
        if s.images() {
            let at = |n: i64| dir.join(format!("selftest_{n:06}.png"));
            let o = media::probe(&at(7).to_string_lossy())?;
            check(&format!("{name}: pictures"), at(len - 1).exists() && !at(len).exists() && o.kind == MediaKind::Image, o.pix_fmt);
            (0..len).for_each(|n| _ = std::fs::remove_file(at(n)));
            return Ok(false);
        }
        let mut o = media::probe(&out)?;
        let fps = s.fps.unwrap_or(s0.fps);
        // GIF counts in hundredths of a second, and FFmpeg guesses the rate from the first pictures: 16.7 for 15.
        // The next check looks at every picture.
        if s.vc == Vc::Gif && (o.fps.val() - fps.val()).abs() < 2.0 {
            o.fps = fps;
        }
        let shape = s.size(s0.width, s0.height);
        let sized = s.vc == Vc::None
            || (o.width as u32, o.height as u32, (o.fps.val() * 10.0).round()) == (shape.0, shape.1, (fps.val() * 10.0).round());
        check(
            &format!("{name}: size and length"),
            sized && (o.duration - len as f64 / f).abs() < 0.08,
            format!(
                "{} {} {}x{} {:.3} s, {:.0} fps, {:.1} MB, {:.1} LUFS",
                o.codec,
                o.pix_fmt,
                o.width,
                o.height,
                o.duration,
                r.fps(),
                r.size as f64 / 1e6,
                r.lufs
            ),
        );
        if s.vc != Vc::None {
            let mut v = Reading::new(&progs, &out, Some(fps))?;
            let mut wrong = vec![];
            let total = (len as f64 / f * fps.val()).round() as i64;
            for n in (0..total).step_by(if quick { 1 } else { 5 }) {
                let got = v.at(n);
                let at = ((n as f64 * f / fps.val() + 1e-6) as i64).min(len - 1);
                // A gap is black, which reads as 0.
                let want = pictures.clip_at(at).map_or(0, |c| (c.src_in * f).round() as i64 + at - c.start);
                // Its pictures start up to half a hundredth of a second late.
                let late = s.vc == Vc::Gif && got == Some(want - 2);
                if got != Some(want) && !late {
                    wrong.push(format!("{n} showed {got:?}, not {want}"));
                }
            }
            check(&format!("{name}: the right frames"), wrong.is_empty(), wrong.into_iter().take(6).collect::<Vec<_>>().join(", "));
        }
        if s.ac != Ac::None {
            // The sound has to sit where the edit put it. Compare with the source at each clip.
            let (mut a, mut b) = (AudioReader::open(footage)?, AudioReader::open(&out)?);
            let mut worst = (0i64, 1f64);
            for c in &sounds.clips {
                const N: usize = 9600;
                let at = sample_of(c.start, s0.fps) + 4800;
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
        }
        _ = std::fs::remove_file(&out);
        Ok(is_hw(&r.encoder))
    };
    // Without a graphics chip everything is drawn by the processor, so the pictures are smaller.
    let height = if gpu.info.device_type == eframe::wgpu::DeviceType::Cpu { 270 } else { 540 };
    let d = || Settings { height, ..Default::default() };
    let wanted = |id: &str| only.is_none_or(|l| l == "all" || l.split(',').any(|x| x == id));
    if quick {
        // Without a graphics encoder the first export already used the processor.
        if test("H.264", d())? {
            test("H.264", Settings { encoder: Encoder::Cpu, ..d() })?;
        }
        test("H.265 10-bit", Settings { vc: Vc::Hevc, ten_bit: true, ..d() })?;
    } else {
        for x in presets().into_iter().filter(|x| wanted(x.id)) {
            test(x.id, Settings { effort: Effort::Fast, height: if x.s.height == 0 { 360 } else { x.s.height.min(480) }, ..x.s })?;
        }
        for c in [Chroma::C422, Chroma::C444].into_iter().filter(|c| wanted(c.name())) {
            test(&format!("H.264 {}", c.name()), Settings { chroma: c, height: 360, effort: Effort::Fast, ..d() })?;
            test(&format!("H.265 {}", c.name()), Settings { chroma: c, height: 360, vc: Vc::Hevc, effort: Effort::Fast, ..d() })?;
        }
    }
    if quick {
        let (n, wrong) = speeds(&progs, footage, dir)?;
        check("Changed speeds show the right frames", wrong.is_empty(), if wrong.is_empty() { format!("{n} frames") } else { wrong });
    }
    if quick {
        let r = crate::motion::test(dir)?;
        check("Steadies 10-bit footage and adds frames", r.0, r.1);
    }
    // Canceling leaves nothing behind.
    let j = Job::default();
    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let out = dir.join("canceled.mp4").to_string_lossy().into_owned();
    let r = export::run(&progs, &order(&p, Settings { encoder: Encoder::Cpu, ..d() }, &out, len), &j);
    let left = std::path::Path::new(&out).exists() || std::path::Path::new(&format!("{out}.part")).exists();
    check("Canceling leaves no file", matches!(&r, Err(e) if e == export::CANCELED) && !left, String::new());
    _ = std::fs::remove_dir(dir);
    println!("Memory at most: {:.0} MB", memory().1);
    if bad > 0 { Err(format!("{bad} checks failed")) } else { Ok(()) }
}

/// Exports clips that are slower, faster, backward and with a ramp. Returns how many frames there were, and the wrong ones.
fn speeds(progs: &Arc<Programs>, footage: &str, dir: &std::path::Path) -> Res<(i64, String)> {
    let mut p = project(media::probe(footage)?);
    let s = p.seq_mut();
    let f = s.fps.val();
    // The effect that holds pictures shows a new one only so often.
    const HOLD: i64 = 6;
    // Name, speed, backward
    let kinds = [
        ("half", 0.5, false),
        ("odd", 0.37, false),
        ("double", 2.0, false),
        ("back", 1.0, true),
        ("back fast", 1.5, true),
        ("ramp", 0.0, false),
        ("stop motion", 1.0, false),
    ];
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        let Some(first) = t.clips.first().cloned() else { continue };
        t.clips = kinds
            .iter()
            .enumerate()
            .map(|(i, (name, speed, back))| {
                let mut c = Clip { start: i as i64 * 40, dur: 40, src_in: (30 + i * 60) as f64 / f, reverse: *back, ..first.copy() };
                if *speed > 0.0 {
                    c.speed = Param::Num(*speed)
                } else {
                    c.ramp("hero")
                }
                if *name == "stop motion" {
                    let mut e = crate::looks::new_effect("hold");
                    e.params.insert("rate".into(), Value::P((f / HOLD as f64).into()));
                    c.effects.push(e);
                }
                Arc::new(c)
            })
            .collect();
    }
    let p = Arc::new(p);
    let (s, out) = (p.seq().clone(), dir.join("speeds.mp4").to_string_lossy().into_owned());
    export::run(progs, &order(&p, Settings { height: 270, ..Default::default() }, &out, s.duration()), &Job::default())?;
    let mut v = Reading::new(progs, &out, Some(s.fps))?;
    let clips = &s.tracks.iter().find(|t| t.kind == TrackKind::Video && !t.clips.is_empty()).ok_or("no clips")?.clips;
    let mut wrong = vec![];
    for n in 0..s.duration() {
        let (c, got) = (&clips[n as usize / 40], v.at(n));
        // Files round their times, so at the border between two frames of the film either one is right.
        let at = if c.effects.is_empty() { n - c.start } else { (n - c.start) / HOLD * HOLD };
        let t = c.source_time(at as f64, f) * f;
        if got != Some((t - 0.05).floor() as i64) && got != Some((t + 0.05).floor() as i64) {
            wrong.push(format!("{} {}: {got:?}, not {t:.2}", kinds[n as usize / 40].0, n % 40));
        }
    }
    _ = std::fs::remove_file(&out);
    Ok((
        s.duration(),
        format!(
            "{}{}",
            wrong.iter().take(8).cloned().collect::<Vec<_>>().join(", "),
            if wrong.len() > 8 { format!(" and {} more", wrong.len() - 8) } else { String::new() }
        ),
    ))
}

/// Runs every AI tool once on a short piece of film and sound.
pub fn ai(film: &str, voice: &str, dir: &std::path::Path) -> Res<()> {
    use crate::ai::{Ai, Helper, need};
    use serde_json::{Value as Json, json};
    let dir = dir.join(format!("motion-picture-pro-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = |n: &str| dir.join(n).to_string_lossy().into_owned();
    let (m, v) = (media::probe(film)?, media::probe(voice)?);
    let base = json!({ "file": m.path, "w": m.width, "h": m.height, "fps": m.fps, "a": 0.0, "b": 1.0 });
    let with = |more: Json| {
        let mut j = base.clone();
        j.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        j
    };
    let words = json!({ "file": v.path, "stream": v.audio_stream as u64, "from": 0.0, "to": v.duration });
    let speak = |more: Json| {
        let mut j = words.clone();
        j.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        j
    };
    let vad = format!("{}/silero_vad.onnx", need("vad")?);
    let (cut, asr) = (to("cut.mp4"), need("parakeet-en")?);
    let ai = Ai::default();
    let mut bad = 0;
    let mut go = |name: &str, h: Helper, cmd: &str, j: Json, good: &dyn Fn(&Json) -> bool| {
        let (t, task) = (Instant::now(), crate::work::Task::new("test", name, None));
        let r = ai.call::<Json>(h, cmd, j, &task, |_| ());
        let ok = r.as_ref().is_ok_and(good);
        bad += !ok as i32;
        let text: String = r.map_or_else(|e| e, |j| j.to_string()).chars().take(160).collect();
        println!("{} {name}, {:.1} s: {text}", if ok { "ok  " } else { "FAIL" }, t.elapsed().as_secs_f64());
    };
    let some = |j: &Json| !j.is_null();
    let click = json!([{ "x": 0.5, "y": 0.6, "l": 1 }]);
    go(
        "Select an object",
        Helper::Click,
        "segment",
        with(json!({ "t": 0.5, "pts": click, "out": to("sel.mp4"), "dir": need("select")? })),
        &some,
    );
    go("Find faces", Helper::Vision, "focus", with(json!({ "rate": 5, "dir": need("faces")? })), &some);
    let j = with(json!({ "height": 540, "inner": 448, "out": cut, "dir": need("matte")? }));
    go("Remove the background", Helper::Vision, "matte", j, &some);
    let film = json!([{ "path": cut, "a": 0.0 }]);
    let j =
        with(json!({ "masks": film, "grow": 8, "quality": "fast", "out": to("fill.mp4"), "hole": to("hole.mp4"), "dir": need("fill")? }));
    go("Erase an object", Helper::Vision, "erase", j, &some);
    let j = speak(json!({ "dir": asr, "model": "parakeet-en", "language": "", "vad": vad }));
    go("Write down speech", Helper::Speech, "asr", j, &|j| j.as_array().is_some_and(|l| !l.is_empty()));
    go("Tell voices apart", Helper::Speech, "speakers", speak(json!({ "count": 0, "dir": need("speakers")? })), &some);
    go("Isolate a voice", Helper::Speech, "clean", speak(json!({ "out": to("clean.wav"), "dir": need("denoise")? })), &some);
    println!("The graphics chip made a helper crash: {}", ai.careful.load(std::sync::atomic::Ordering::Relaxed));
    _ = std::fs::remove_dir_all(&dir);
    if bad == 0 { Ok(()) } else { Err(format!("{bad} of the AI tools failed")) }
}
