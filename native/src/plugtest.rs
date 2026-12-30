//! `--plugin-test folder`: tries every plug-in of a folder, and checks ours (`testplug`) closely when it is there.
use crate::dsp::{Chain, Place, SR};
use crate::media::Res;
use crate::mixer::{BLOCK, Ctx, Mixer};
use crate::model::*;
use crate::plugs::{self, Event, Known};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn say(ok: bool, t: &str) -> Res<()> {
    println!("{} {t}", if ok { "ok  " } else { "BAD " });
    if ok { Ok(()) } else { Err(t.into()) }
}
fn tone(i: i64) -> f32 {
    (i as f64 * 440.0 / SR * std::f64::consts::TAU).sin() as f32 * 0.5
}
/// Sends a tone through one effect, and returns the left side and how late it is.
fn through(f: &AudioFx, owner: &str, blocks: usize, patient: bool) -> (Vec<f32>, usize) {
    let mut c = Chain::default();
    let mut o = vec![];
    for k in 0..blocks {
        let at = (k * BLOCK) as i64;
        let place = Place { owner, frame: at as f64 / SR * 30.0, per: 30.0 / SR, len: BLOCK, patient };
        c.sync(std::slice::from_ref(f), place);
        let mut l: Vec<f32> = (0..BLOCK as i64).map(|i| tone(at + i)).collect();
        let mut r = l.clone();
        c.run(&mut l, &mut r, at);
        o.extend(l);
    }
    (o, c.lat)
}
fn ours(k: &Known) -> Res<()> {
    let f = plugs::new_fx(k);
    let with = |l: &[(&str, Param)]| AudioFx { params: l.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), ..f.clone() };
    let far = |o: &[f32], g: &dyn Fn(i64) -> f32| {
        o.iter().enumerate().skip(200).map(|(i, v)| (v - tone(i as i64 - 100) * g(i as i64 - 100)).abs()).fold(0.0, f32::max)
    };
    let (o, lat) = through(&with(&[("0", 0.5.into())]), "a", 20, true);
    say(lat == 100 && far(&o, &|_| 0.5) < 1e-5, "Half the volume, 100 samples late")?;
    let keys = |a: f64, b: f64| {
        let k = |t, v| Key { t, v, e: Ease::Linear, s: None };
        Param::Keys(Arc::new(vec![k(0.0, a), k(30.0, b)]))
    };
    // The chain asks for the value of the moment when the sound arrives there: 100 samples later than it is heard.
    let (o, _) = through(&with(&[("0", keys(0.0, 1.0))]), "b", 40, true);
    let d = far(&o, &|i| ((i + 100) as f32 / SR as f32).min(1.0));
    say(d < 0.002, &format!("Keyframes become a smooth line, at most {d:.4} off"))?;
    // In a project, the delay is made up for: with full volume nothing changes.
    let file = std::env::temp_dir().join(format!("mpp-plug-{}.wav", std::process::id()));
    let data: Vec<u8> = (0..96000).flat_map(|i| ((tone(i) * 32000.0) as i16).to_le_bytes()).collect();
    let mut w = b"RIFF".to_vec();
    w.extend((data.len() as u32 + 36).to_le_bytes());
    w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    w.extend(48000u32.to_le_bytes());
    w.extend(96000u32.to_le_bytes());
    w.extend(b"\x02\0\x10\0data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(&file, w).map_err(|e| e.to_string())?;
    let mix = |where_: usize| -> Res<Vec<f32>> {
        let mut p = Project::new("t");
        let m = crate::media::probe(&file.to_string_lossy())?;
        let mut c = Clip::new(ClipKind::Media, 0, 50);
        c.media_id = Some(m.id.clone());
        p.media.insert(m.id.clone(), Arc::new(m));
        let s = p.seq_mut();
        s.master_fx.clear();
        let i = s.tracks.iter().position(|t| t.kind == TrackKind::Audio).unwrap();
        let t = Arc::make_mut(&mut s.tracks[i]);
        match where_ {
            1 => c.audio.fx.push(f.clone()),
            2 => t.fx.push(f.clone()),
            3 => s.master_fx.push(f.clone()),
            _ => {}
        }
        t.clips.push(Arc::new(c));
        let s = p.seq_mut().clone();
        let ctx = Ctx::new(Arc::new(p), true);
        let mut o = vec![0f32; BLOCK * 2 * 60];
        let mut m = Mixer::default();
        o.chunks_mut(BLOCK * 2).enumerate().for_each(|(i, o)| m.mix(&ctx, &s, (i * BLOCK) as i64, o));
        Ok(o)
    };
    let plain = mix(0)?;
    for (i, n) in [(1, "clip"), (2, "track"), (3, "whole mix")] {
        let o = mix(i)?;
        let d = o.iter().zip(&plain).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        say(d < 1e-4 && plain.iter().any(|v| v.abs() > 0.3), &format!("On a {n} the sound stays in time, {d:.6} off"))?;
    }
    _ = std::fs::remove_file(&file);
    // What it remembers comes back.
    let mut g = f.clone();
    let mut state = 4u32.to_le_bytes().to_vec();
    state[0] = 8;
    state.extend(0.25f64.to_le_bytes());
    Arc::make_mut(g.plug.as_mut().unwrap()).state = crate::lut::to_base64(&state).into();
    let (o, _) = through(&g, "c", 10, true);
    say(far(&o, &|_| 0.25) < 1e-5, "What it remembers comes back")?;
    let (o, _) = through(&f, "c", 10, true);
    say(far(&o, &|_| 1.0) < 1e-5, "Undo to the state before")?;
    // Its own window.
    let p = f.plug.clone().unwrap();
    let key = plugs::key("a", &f.id);
    let until = |what: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !what() && t.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(30));
        }
        what()
    };
    say(until(&|| plugs::face(&key, &p).stage == plugs::Stage::Ready), "It starts for the preview")?;
    plugs::events();
    if plugs::face(&key, &p).window {
        plugs::open(&key, &p, "Test".into());
        let (mut edits, mut state) = (vec![], None);
        let t = Instant::now();
        while state.is_none() && t.elapsed() < Duration::from_secs(15) {
            for e in plugs::events() {
                match e {
                    Event::Edit { v, name, .. } => edits.push((name, v)),
                    Event::State { values, state: s, .. } => state = Some((values[&0], s.len())),
                    e => println!("     {e:?}"),
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        say(edits == [("Gain".to_string(), 0.5), ("Gain".to_string(), 0.25)], "A knob in its window reaches the project")?;
        say(state.is_some_and(|s| s.0 == 0.25 && s.1 > 0), "And what it remembers")?;
        say(plugs::face(&key, &p).open, "Its window is open")?;
        plugs::close(&key);
        say(until(&|| !plugs::face(&key, &p).open), "Its window closes")?;
    }
    // Undo, and moving the playhead, while nothing plays.
    std::thread::sleep(Duration::from_millis(700));
    plugs::events();
    let gain = || plugs::face(&key, &p).values.get(&0).copied().unwrap_or(-1.0);
    let turned = with(&[("0", 0.6.into())]);
    plugs::show([(key.as_str(), &turned, 0.0)].into_iter());
    say(until(&|| (gain() - 0.6).abs() < 1e-9), "Settings of the project reach a plug-in that rests")?;
    plugs::show([(key.as_str(), &g, 0.0)].into_iter());
    say(until(&|| (gain() - 0.25).abs() < 1e-9), "So does what it should remember")?;
    std::thread::sleep(Duration::from_millis(500));
    say(plugs::events().is_empty(), "Neither comes back as a change")?;
    say(until(&|| plugs::words(&key, &p, 0, 0.7).as_deref() == Some("70 %")), "Values in its own words")?;
    say(plugs::number(&key, &p, 0, "30 %") == Some(0.3), "Typed values")?;
    // Trouble.
    let same = |o: &[f32]| o.iter().enumerate().skip(2048).all(|(i, v)| (v - tone(i as i64)).abs() < 1e-6);
    let (o, _) = through(&with(&[("1", 0.5.into())]), "a", 10, false);
    say(same(&o), "After a crash the sound goes on without it")?;
    say(until(&|| plugs::trouble(&p).is_some()), &format!("The crash is known: {:?}", plugs::trouble(&p)))?;
    say(plugs::events().iter().any(|e| matches!(e, Event::Stopped { .. })), "And is told")?;
    plugs::again(&p.uid);
    let (o, _) = through(&with(&[("0", 0.5.into())]), "d", 10, true);
    say(far(&o, &|_| 0.5) < 1e-5, "It can be started again")?;
    let ready = with(&[]);
    through(&ready, "a", 1, false);
    say(until(&|| plugs::face(&key, &p).stage == plugs::Stage::Ready), "Also for the preview")?;
    let t = Instant::now();
    let (o, _) = through(&with(&[("1", 1.0.into())]), "a", 10, false);
    say(same(&o) && t.elapsed() < Duration::from_secs(8), &format!("One that hangs is ended after {:.1} s", t.elapsed().as_secs_f64()))?;
    plugs::again(&p.uid);
    plugs::lost();
    through(&with(&[("1", 0.5.into())]), "e", 4, true);
    say(plugs::lost().is_some(), "An export hears about a crash")?;
    plugs::again(&p.uid);
    Ok(())
}
/// Loads one, sends two seconds of sound through it, and sees whether it gets the same settings back.
fn other(k: &Known) -> Res<String> {
    let f = plugs::new_fx(k);
    let p = f.plug.clone().unwrap();
    let t = Instant::now();
    let key = plugs::key("x", &f.id);
    while plugs::face(&key, &p).stage == plugs::Stage::Starting {
        std::thread::sleep(Duration::from_millis(5));
    }
    let face = plugs::face(&key, &p);
    if let plugs::Stage::Failed(e) = &face.stage {
        return Err(e.clone());
    }
    let start = t.elapsed().as_millis();
    let t = Instant::now();
    let (o, lat) = through(&f, "x", 94, false);
    let ms = t.elapsed().as_secs_f64() / (94.0 * BLOCK as f64 / SR) * 100.0;
    let peak = o.iter().fold(0f32, |m, v| m.max(v.abs()));
    if let Some(e) = plugs::trouble(&p) {
        return Err(e);
    }
    let words = face.knobs.first().map(|k| {
        let t = Instant::now();
        while plugs::words(&key, &p, k.id, 0.5).is_none() && t.elapsed().as_millis() < 1000 {
            std::thread::sleep(Duration::from_millis(5));
        }
        format!("{} = {}", k.name, plugs::words(&key, &p, k.id, 0.5).unwrap_or_default())
    });
    let mut window = "";
    if face.window {
        plugs::open(&key, &p, k.about.name.clone());
        let t = Instant::now();
        while !plugs::face(&key, &p).open && t.elapsed().as_secs() < 8 {
            if let Some(e) = plugs::events().into_iter().find(|e| matches!(e, Event::Error(_) | Event::Stopped { .. })) {
                return Err(format!("Window: {e:?}"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        window = if plugs::face(&key, &p).open { ", window opens" } else { ", WINDOW DOES NOT OPEN" };
        std::thread::sleep(Duration::from_millis(std::env::var("MPP_LOOK").ok().and_then(|v| v.parse().ok()).unwrap_or(300)));
        plugs::close(&key);
        std::thread::sleep(Duration::from_millis(200));
        if let Some(e) = plugs::trouble(&p) {
            return Err(format!("Window: {e}"));
        }
    }
    let changed: Vec<Event> = plugs::events();
    Ok(format!(
        "starts in {start} ms, uses {ms:.1} % of real time, {lat} samples late, loudest {peak:.2}, {} settings, {}{window}{}",
        face.knobs.len(),
        words.unwrap_or_default(),
        if changed.is_empty() { String::new() } else { format!(", {} changes by itself", changed.len()) }
    ))
}
pub fn run(dir: &str) -> Res<()> {
    // Windows loads libraries only from whole paths.
    let dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
    unsafe { std::env::set_var("MPP_VST3", dir) };
    plugs::look(true);
    std::thread::sleep(Duration::from_millis(100));
    while plugs::looking().is_some() {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(100));
    let l = plugs::list();
    println!("{} sound effects found", l.len());
    plugs::troubles().iter().for_each(|(p, e)| println!("     {p}: {e}"));
    let mut bad = 0;
    for k in &l {
        if k.about.name == "Test plug-in" {
            ours(k)?;
            continue;
        }
        match other(k) {
            Ok(t) => println!("ok   {} ({}): {t}", k.about.name, k.about.sort),
            Err(e) => {
                bad += 1;
                println!("BAD  {} ({}): {e}", k.about.name, k.about.sort);
            }
        }
        plugs::want(&[]);
        plugs::tidy();
    }
    let (films, worse) = crate::filmtest::run()?;
    bad += worse;
    if bad > 0 {
        Err(format!("{bad} plug-ins did not work"))
    } else if l.len() + films == 0 {
        Err("No plug-in found".into())
    } else {
        Ok(())
    }
}
