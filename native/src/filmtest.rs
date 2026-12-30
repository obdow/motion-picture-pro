//! The part of `--plugin-test` for video plug-ins: tries each one, and checks ours (`testfilm`) closely.
use crate::compose::Programs;
use crate::films::{self, Event, Site};
use crate::frames;
use crate::looks::{self, EffectDef, PLUG};
use crate::media::Res;
use crate::model::*;
use crate::plugs;
use crate::plugtest::say;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

const W: u32 = 640;
const H: u32 = 360;
struct Bench {
    progs: Arc<Programs>,
    p: Project,
}
impl Bench {
    /// One picture with a different color everywhere.
    fn new() -> Res<Bench> {
        let progs = Programs::new(crate::gpu::Gpu::headless()?);
        let file = std::env::temp_dir().join(format!("mpp-film-{}.png", std::process::id()));
        let px = (0..W * H).flat_map(|i| [(i % W * 255 / W) as u8, (i / W * 255 / H) as u8, 120, 255]).collect::<Vec<u8>>();
        frames::png(&file.to_string_lossy(), W, H, &px)?;
        let m = crate::media::probe(&file.to_string_lossy())?;
        let mut p = Project::new("t");
        let mut c = Clip::new(ClipKind::Media, 0, 60);
        c.media_id = Some(m.id.clone());
        p.media.insert(m.id.clone(), Arc::new(m));
        let s = p.seq_mut();
        (s.width, s.height) = (W, H);
        let i = s.tracks.iter().position(|t| t.kind == TrackKind::Video).ok_or("No track")?;
        Arc::make_mut(&mut s.tracks[i]).clips.push(Arc::new(c));
        Ok(Bench { progs, p })
    }
    fn with(&self, f: impl FnOnce(&mut Clip)) -> Project {
        let mut p = self.p.clone();
        let t = p.seq_mut().tracks.iter_mut().find(|t| !t.clips.is_empty()).unwrap();
        f(Arc::make_mut(&mut Arc::make_mut(t).clips[0]));
        p
    }
    fn draw(&self, p: &Project, f: i64, w: u32) -> Res<Shot> {
        let h = w * H / W;
        Ok(Shot { w, px: frames::several(self.progs.clone(), p, p.seq(), &[f], w, h)?.remove(0) })
    }
    fn fx(&self, l: &[&Effect], f: i64) -> Res<Shot> {
        self.draw(&self.with(|c| c.effects = l.iter().map(|e| (*e).clone()).collect()), f, W)
    }
}
struct Shot {
    w: u32,
    px: Vec<u8>,
}
impl Shot {
    fn at(&self, x: u32, y: u32) -> [f64; 3] {
        let i = ((y * self.w + x) * 4) as usize;
        [0, 1, 2].map(|k| self.px[i + k] as f64)
    }
    /// The largest difference to another picture that is `k` times as bright.
    fn off(&self, o: &Shot, k: f64) -> f64 {
        let all = self.px.chunks_exact(4).zip(o.px.chunks_exact(4));
        all.flat_map(|(a, b)| (0..3).map(move |i| (a[i] as f64 - b[i] as f64 * k).abs())).fold(0.0, f64::max)
    }
    /// The place of everything that is white: left, top, right, bottom.
    fn white(&self) -> [i32; 4] {
        let mut b = [i32::MAX, i32::MAX, 0, 0];
        for (i, _) in self.px.chunks_exact(4).enumerate().filter(|(_, p)| p[..3].iter().all(|v| *v > 250)) {
            let (x, y) = ((i as u32 % self.w) as i32, (i as u32 / self.w) as i32);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
        b
    }
}
fn near(a: [i32; 4], b: [i32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1)
}
fn set(e: &Effect, l: &[(&str, Value)]) -> Effect {
    let mut e = e.clone();
    l.iter().for_each(|(k, v)| _ = e.params.insert(k.to_string(), v.clone()));
    e
}
fn num(v: f64) -> Value {
    Value::P(v.into())
}
/// Waits for the panel's side of a plug-in.
fn until<T>(mut f: impl FnMut() -> Option<T>) -> Res<T> {
    let t = Instant::now();
    while t.elapsed().as_secs() < 20 {
        if let Some(v) = f() {
            return Ok(v);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("The plug-in did not answer the panel".into())
}
fn ours(b: &Bench) -> Res<()> {
    let new = |n: &str| looks::new_effect(&format!("{PLUG}org.motionpicturepro.test.{n}"));
    let (gain, square, earlier) = (new("gain"), new("square"), new("earlier"));
    let bare = b.fx(&[], 0)?;
    say(b.fx(&[&gain], 0)?.off(&bare, 1.0) <= 1.0, "A plug-in that changes nothing leaves the picture as it is")?;
    let d = b.fx(&[&set(&gain, &[("gain", num(0.5))])], 0)?.off(&bare, 0.5);
    say(d <= 1.0, &format!("Half as bright, at most {d} of 255 off"))?;
    let k = |t, v| Key { t, v, e: Ease::Linear, s: None };
    let rising = set(&gain, &[("gain", Value::P(Param::Keys(Arc::new(vec![k(0.0, 0.0), k(30.0, 1.0)]))))]);
    let d = [6, 15, 24].iter().map(|f| Ok(b.fx(&[&rising], *f)?.off(&bare, *f as f64 / 30.0))).collect::<Res<Vec<f64>>>()?;
    say(d.iter().all(|d| *d <= 1.0), "Keyframes arrive at the plug-in")?;
    let red = set(&gain, &[("tinted", Value::Bool(true)), ("tint", Value::Text("#ff0000".into()))]);
    let (p, q) = (b.fx(&[&red], 0)?.at(400, 200), bare.at(400, 200));
    say((p[0] - q[0]).abs() <= 1.0 && p[1] < 1.0 && p[2] < 1.0, "Colors and switches arrive")?;
    // Places: from the top left in the project, from the bottom left in the plug-in.
    let w = b.fx(&[&square], 0)?.white();
    say(near(w, [300, 70, 340, 110]), &format!("Its usual place is above the middle: {w:?}"))?;
    let moved = set(&square, &[("at.0", num(25.0)), ("at.1", num(80.0))]);
    let w = b.fx(&[&moved], 0)?.white();
    say(near(w, [140, 268, 180, 308]), &format!("Another place: {w:?}"))?;
    let p = b.with(|c| c.effects = vec![moved.clone()]);
    let w = b.draw(&p, 0, W / 2)?.white();
    say(near(w, [70, 134, 90, 154]), &format!("The same place in a smaller preview: {w:?}"))?;
    let p = b.with(|c| {
        c.effects = vec![moved.clone(), looks::new_effect("shadow")];
        c.tf.scale = 50.0.into();
    });
    let w = b.draw(&p, 0, W)?.white();
    say(near(w, [230, 224, 250, 244]), &format!("The same place in a smaller clip with room for a shadow: {w:?}"))?;
    // Another moment, with what comes before it in the list.
    let d = b.fx(&[&rising, &earlier], 25)?.off(&bare, 0.5);
    say(d <= 1.0, &format!("An earlier moment, at most {d} off"))?;
    let mut p = b.p.clone();
    let s = p.seq_mut();
    let i = s.tracks.iter().position(|t| t.kind == TrackKind::Video && t.clips.is_empty()).ok_or("No second track")?;
    let mut c = Clip::new(ClipKind::Adjustment, 0, 60);
    c.effects = vec![rising.clone(), earlier.clone()];
    Arc::make_mut(&mut s.tracks[i]).clips.push(Arc::new(c));
    let d = b.draw(&p, 25, W)?.off(&bare, 0.5);
    say(d <= 1.0, &format!("The same on an adjustment layer, at most {d} off"))?;

    // The panel.
    films::events();
    let site = Site { t: 0.0, dur: 60.0, fps: 30.0, size: [W as f64, H as f64] };
    let label = "Change".to_string();
    let f = until(|| films::face(&gain, site, false, Some(&label)))?;
    say(f.hide == ["tint"], "The plug-in hides a setting")?;
    films::press(&set(&gain, &[("gain", num(0.8))]), "half", site);
    let edits = until(|| films::events().into_iter().find_map(|e| if let Event::Edits { edits, .. } = e { Some(edits) } else { None }))?;
    let want = [("gain".to_string(), num(0.4)), ("told".to_string(), Value::Text("Halve".into()))];
    say(edits == want, &format!("Its button changes settings: {edits:?}"))?;
    let on = set(&gain, &[("tinted", Value::Bool(true))]);
    films::face(&on, site, false, Some(&label));
    until(|| films::face(&on, site, false, Some(&label)).filter(|f| f.hide.is_empty()))?;
    say(true, "And shows it when it is needed")?;

    // What goes wrong.
    films::events();
    let fails = set(&gain, &[("fault", num(3.0)), ("gain", num(0.5))]);
    let same = b.fx(&[&fails], 0)?.off(&bare, 1.0) <= 1.0;
    let t = films::trouble(&fails).unwrap_or_default();
    say(same && t == "Frame 7 of this is 2.5", &format!("An error leaves the picture as it was: {t}"))?;
    b.fx(&[&gain], 0)?;
    say(films::trouble(&gain).is_none(), "And is over when it works again")?;
    let crash = set(&gain, &[("fault", num(1.0))]);
    let w = b.fx(&[&square, &crash], 0)?.white();
    say(
        near(w, [300, 70, 340, 110]) && films::failed(&crash).is_some(),
        &format!("A crash only takes itself out: {:?}", films::failed(&crash)),
    )?;
    say(films::events().iter().any(|e| matches!(e, Event::Stopped(_))), "And is told")?;
    let w = b.fx(&[&square, &crash], 0)?.white();
    say(near(w, [300, 70, 340, 110]), "Others of the same file go on")?;
    films::again(&crash);
    say(b.fx(&[&set(&gain, &[("gain", num(0.5))])], 0)?.off(&bare, 0.5) <= 1.0, "It can be started again")?;
    films::PATIENCE.store(2, Relaxed);
    let hang = set(&gain, &[("fault", num(2.0))]);
    let same = b.fx(&[&hang], 0)?.off(&bare, 1.0) <= 1.0;
    films::PATIENCE.store(30, Relaxed);
    say(same && films::failed(&hang).is_some(), &format!("One that hangs is stopped: {:?}", films::failed(&hang)))?;
    films::again(&hang);
    // An export must not leave an effect out without a word.
    let (p, progs) = (b.with(|c| c.effects = vec![crash.clone()]), b.progs.clone());
    let to = std::env::temp_dir().join("mpp-film-out.png");
    let r = std::thread::spawn(move || {
        films::for_export();
        frames::still(progs, &p, p.seq(), 0, &to.to_string_lossy())
    });
    let r = r.join().map_err(|_| "The export crashed too")?;
    say(r.as_ref().is_err_and(|e| e.contains("Test brightness")), &format!("An export stops with a crash: {r:?}"))
}
/// Draws a few frames with an effect the way it comes.
fn other(b: &Bench, d: &'static EffectDef) -> Res<String> {
    let e = looks::new_effect(&d.kind);
    let bare = b.fx(&[], 0)?;
    let t = Instant::now();
    let s = b.fx(&[&e], 10)?;
    let first = t.elapsed().as_millis();
    let t = Instant::now();
    for f in 11..16 {
        b.fx(&[&e], f)?;
    }
    let ms = t.elapsed().as_millis() / 5;
    if let Some(t) = films::failed(&e).or(films::trouble(&e)) {
        return Err(t);
    }
    if let Some(f) = std::env::var_os("MPP_PICTURES") {
        let n = d.kind.replace([':', '.', '/'], "-");
        frames::png(&std::path::Path::new(&f).join(n + ".png").to_string_lossy(), W, H, &s.px)?;
    }
    let site = Site { t: 0.0, dur: 60.0, fps: 30.0, size: [W as f64, H as f64] };
    until(|| films::face(&e, site, false, None))?;
    let says: Vec<String> = films::events().into_iter().filter_map(|e| if let Event::Says(_, t, _) = e { Some(t) } else { None }).collect();
    let shown = d.params.iter().filter(|p| p.kind != looks::PKind::None).count();
    let said = if says.is_empty() { String::new() } else { format!(", says {:?}", says[0]) };
    Ok(format!("first picture in {first} ms, then {ms} ms, changes it by up to {}, {shown} settings{said}", s.off(&bare, 1.0)))
}
/// How many there are, and how many of them did not work.
pub fn run() -> Res<(usize, usize)> {
    let l = plugs::films();
    println!("{} video effects found", l.len());
    if l.is_empty() {
        return Ok((0, 0));
    }
    let b = Bench::new()?;
    let mut bad = 0;
    if l.iter().any(|d| d.name == "Test brightness") {
        ours(&b)?;
    }
    for d in l.iter().filter(|d| !d.kind.contains("motionpicturepro.test")) {
        match other(&b, d) {
            Ok(t) => println!("ok   {} ({}): {t}", d.name, d.cat),
            Err(e) => {
                bad += 1;
                println!("BAD  {} ({}): {e}", d.name, d.cat);
            }
        }
    }
    Ok((l.len(), bad))
}
