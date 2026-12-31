//! The editor's side of the AI tools: what goes to the helpers, and what their answers change in the project.
use crate::ai::{Helper, need};
use crate::app::{App, Overlay};
use crate::looks::new_effect;
use crate::masks::{MaskTool, MaskView, mask_name};
use crate::model::*;
use crate::ops::{Ids, Limits, linked};
use crate::paint;
use crate::prefs::cache_key;
use crate::time::speed_integral;
use crate::work::{Lane, Task};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
impl Clip {
    /// The frame of the timeline at which the clip shows this second of its file.
    pub fn frame_of(&self, t: f64, fps: f64) -> f64 {
        let mut x = (t - self.src_in) * fps;
        if self.reverse {
            x = speed_integral(&self.speed, self.dur as f64) - x;
        }
        let at = match self.speed.num() {
            Some(v) => x / if v == 0.0 { 1.0 } else { v },
            None => {
                let (mut lo, mut hi) = (0.0, self.dur as f64);
                for _ in 0..24 {
                    let m = (lo + hi) / 2.0;
                    if speed_integral(&self.speed, m) < x { lo = m } else { hi = m }
                }
                lo
            }
        };
        self.start as f64 + at
    }
}
/// A name for a result that depends on more than the file.
fn mark(v: &Json) -> String {
    let h = v.to_string().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}
#[derive(Deserialize, Clone, Debug)]
pub struct Focus {
    pub t: f64,
    /// Faces: center, size and certainty.
    pub f: Vec<[f64; 5]>,
    /// Movement: center and strength.
    pub m: [f64; 3],
    pub cut: bool,
}

// ---- magic select ----------------------------------------------------------------------
impl App {
    /// A clip with a file that the picture tools can work on.
    fn picture_of(&self, id: &str) -> Option<(Arc<Clip>, Arc<Media>)> {
        let c = self.seq().clip(id)?.clone();
        let m = self.doc.p.media_of(&c)?.clone();
        let ok = !m.path.is_empty() && m.sequence_id.is_none() && matches!(m.kind, MediaKind::Video | MediaKind::Image);
        ok.then_some((c, m))
    }
    /// The exact frame of the file under the playhead, in seconds.
    fn file_frame(&self, c: &Clip, m: &Media) -> f64 {
        if m.kind == MediaKind::Image {
            return 0.0;
        }
        let f = m.fps.val();
        let at = (self.playhead() - c.start).clamp(0, (c.dur - 1).max(0)) as f64;
        let t = c.source_time(at, self.fps()).clamp(0.0, (m.duration - 0.5 / f).max(0.0));
        (t * f + 0.01).floor() / f
    }
    /// The part of the file that the clip uses, with a little room for trimming later.
    pub fn reach(&self, c: &Clip, m: &Media) -> (f64, f64) {
        if m.kind == MediaKind::Image {
            return (0.0, 0.0);
        }
        let (f, fps) = (m.fps.val(), self.fps());
        let (lo, hi) = if c.reverse {
            let t = [0.0, (c.dur - 1) as f64].map(|x| c.source_time(x, fps));
            (t[0].min(t[1]), t[0].max(t[1]))
        } else {
            (c.src_in, c.src_in + c.source_span(fps))
        };
        ((((lo - 0.25) * f).floor() / f).max(0.0), (((hi + 0.25) * f).ceil() / f).min(m.duration))
    }
    /// Does the selection follow its object through the whole clip?
    pub fn covers(&self, m: &Mask, c: &Clip, md: &Media) -> bool {
        let Some(s) = m.sel.as_ref().filter(|s| s.path.is_some()) else { return false };
        if md.kind == MediaKind::Image {
            return true;
        }
        let f = 1.5 / md.fps.val();
        !s.still && s.a <= c.src_in + f && s.b >= md.duration.min(c.src_in + c.source_span(self.fps())) - f
    }
    pub fn prompt_here<'a>(&self, c: &Clip, md: &Media, m: &'a Mask) -> Option<&'a Prompt> {
        let (t, e) = (self.file_frame(c, md), 0.6 / md.fps.val());
        m.sel.as_ref()?.prompts.iter().find(|p| (p.t - t).abs() < e)
    }
    fn ask(&mut self, clip: &Id, mask: &Id, make: impl FnOnce(&mut App, Option<&Prompt>) -> Option<Prompt>) {
        let found =
            self.picture_of(clip).and_then(|(c, m)| Some((c.masks.iter().find(|k| k.id == *mask && k.sel.is_some())?.clone(), c, m)));
        let Some((k, c, m)) = found else { return self.say("Magic select needs a video or image clip") };
        let dir = match need("select") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let (t, eps) = (self.file_frame(&c, &m), 0.6 / m.fps.val());
        let old = self.prompt_here(&c, &m, &k).cloned();
        let Some(p) = make(self, old.as_ref()) else { return };
        let mut p = Prompt { t, ..p };
        let still = m.kind == MediaKind::Image;
        let mut j = json!({ "file": m.path, "still": still, "w": m.width, "h": m.height, "fps": m.fps, "t": t, "pts": p.pts, "level": p.level,
            "base": p.base, "dir": dir });
        let out = self.prefs.cache().join(format!("{}_{}_sl.mp4", cache_key(&m.path, ""), mark(&j))).to_string_lossy().into_owned();
        j["out"] = out.clone().into();
        // Only the answer to the newest click counts.
        self.ui.asking += 1;
        let n = self.ui.asking;
        let (ai, clip, mask) = (self.ai.clone(), clip.clone(), mask.clone());
        self.work.task_or(
            Task::new("select", "Finding the edges", Some(m.id.clone())),
            Lane::Fast,
            move |t| ai.call::<Json>(Helper::Click, "segment", j, t, |_| ()),
            move |a, _, r| {
                if n != a.ui.asking {
                    return;
                }
                let r = match r {
                    Ok(r) => r,
                    Err(e) => return a.failed("Magic select", &e),
                };
                if r["area"].as_f64().unwrap_or(0.0) < 1e-5 {
                    a.say("Nothing was found there. Try clicking the middle of the object.");
                }
                a.patch("Magic select", &[clip], false, |c| {
                    let Some(s) = c.masks.iter_mut().find(|m| m.id == mask).and_then(|m| m.sel.as_mut()) else { return };
                    p.m = r["bits"].as_str().map(String::from);
                    p.level = p.level.or(r["level"].as_f64().filter(|l| *l >= 0.0));
                    s.prompts.retain(|x| (x.t - t).abs() >= eps);
                    s.prompts.push(p.clone());
                    s.prompts.sort_by(|a, b| a.t.total_cmp(&b.t));
                    if s.path.is_none() || s.still || still {
                        (s.path, s.a, s.b, s.still) = (Some(out.clone()), t, t, !still);
                    } else {
                        s.stale = true;
                    }
                });
            },
        );
    }
    /// A click into the picture, from 0 to 1. `add` is false to take a part away.
    pub fn magic_click(&mut self, clip: &Id, mask: &Id, x: f64, y: f64, add: bool) {
        self.ask(clip, mask, |a, p| {
            if p.is_none() && !add {
                a.say("Click the object first, then take parts away");
                return None;
            }
            let mut pts = p.map_or(vec![], |p| p.pts.clone());
            pts.push(PromptPoint { x, y, l: add as u8 });
            Some(Prompt { pts, base: p.and_then(|p| p.m.clone()), ..Default::default() })
        });
    }
    pub fn magic_box(&mut self, clip: &Id, mask: &Id, a: [f64; 2], b: [f64; 2]) {
        let p = |f: fn(f64, f64) -> f64, l| PromptPoint { x: f(a[0], b[0]), y: f(a[1], b[1]), l };
        self.ask(clip, mask, |_, _| Some(Prompt { pts: vec![p(f64::min, 2), p(f64::max, 3)], ..Default::default() }));
    }
    /// Part, object or everything: the same click, understood smaller or larger.
    pub fn magic_level(&mut self, clip: &Id, mask: &Id, level: f64) {
        self.ask(clip, mask, |_, p| {
            let p = p.filter(|p| p.pts.len() == 1 && p.pts[0].l == 1)?;
            Some(Prompt { pts: p.pts.clone(), level: Some(level), ..Default::default() })
        });
    }
    pub fn magic_clear(&mut self, clip: &Id, mask: &Id) {
        let Some((c, m)) = self.picture_of(clip) else { return };
        let t = c.masks.iter().find(|k| k.id == *mask).and_then(|k| self.prompt_here(&c, &m, k)).map(|p| p.t);
        self.patch("Clear clicks", std::slice::from_ref(clip), false, |c| {
            let Some(s) = c.masks.iter_mut().find(|m| m.id == *mask).and_then(|m| m.sel.as_mut()) else { return };
            s.prompts.retain(|p| Some(p.t) != t);
            s.stale = !s.prompts.is_empty();
            if s.prompts.is_empty() {
                (s.path, s.still) = (None, false);
            }
        });
    }
    /// Follows the selected object through the clip.
    pub fn follow_mask(&mut self, clip: &Id, mask: &Id, best: bool) {
        let found = self.picture_of(clip).and_then(|(c, m)| Some((c.masks.iter().find(|k| k.id == *mask)?.clone(), c, m)));
        let Some((k, c, m)) = found.filter(|f| f.0.sel.as_ref().is_some_and(|s| s.prompts.iter().any(|p| p.m.is_some()))) else {
            return self.say("Click the object first");
        };
        let dir = match need("select") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let (a, b) = self.reach(&c, &m);
        let inside = |p: &&Prompt| p.m.is_some() && p.t >= a - 0.02 && p.t <= b + 0.02;
        let prompts: Vec<Json> = k.sel.iter().flat_map(|s| &s.prompts).filter(inside).map(|p| json!({ "t": p.t, "m": p.m })).collect();
        if prompts.is_empty() {
            return self.error("The clicks are outside the part of the clip in use. Click the object again.");
        }
        let quality = if best { "best" } else { "fast" };
        let mut j = json!({ "file": m.path, "w": m.width, "h": m.height, "fps": m.fps, "a": a, "b": b, "quality": quality, "prompts": prompts, "dir": dir });
        let out = self.prefs.cache().join(format!("{}_{}_sf.mp4", cache_key(&m.path, ""), mark(&j))).to_string_lossy().into_owned();
        j["out"] = out.clone().into();
        let (ai, mask) = (self.ai.clone(), mask.clone());
        let t = Task::new("follow", &format!("Following {} in {}", mask_name(&c, &k), m.name), Some(m.id.clone()));
        let name = t.label.clone();
        let there = out.clone();
        self.work.task_or(
            t,
            Lane::Heavy,
            move |t| {
                if std::path::Path::new(&there).exists() {
                    return Ok(json!({ "frames": 1, "lost": 0 }));
                }
                ai.call::<Json>(Helper::Vision, "follow", j, t, |_| ())
            },
            move |app, _, r| {
                let r = match r {
                    Ok(r) => r,
                    Err(e) => return app.failed(&name, &e),
                };
                app.doc.edit("Follow selection", false, |p| {
                    // The clip may have been split meanwhile, so every part gets the result.
                    let has = |c: &Clip| c.masks.iter().any(|m| m.id == mask);
                    for s in p.sequences.values_mut().filter(|s| s.clips().any(|c| has(c))) {
                        for t in &mut Arc::make_mut(s).tracks {
                            if !t.clips.iter().any(|c| has(c)) {
                                continue;
                            }
                            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| has(c)) {
                                for s in Arc::make_mut(c).masks.iter_mut().filter(|m| m.id == mask).filter_map(|m| m.sel.as_mut()) {
                                    (s.path, s.a, s.b, s.quality) = (Some(out.clone()), a, b, quality.into());
                                    (s.still, s.stale) = (false, false);
                                }
                            }
                        }
                    }
                });
                let (lost, all) = (r["lost"].as_f64().unwrap_or(0.0), r["frames"].as_f64().unwrap_or(1.0));
                if lost > all * 0.1 {
                    app.say(format!(
                        "Followed. The object was out of sight for {lost} of {all} frames. If that is wrong, click it there and follow again."
                    ));
                } else {
                    app.done("The selection now follows the object");
                }
            },
        );
    }

    // ---- faces ---------------------------------------------------------------------------
    /// Order for finding faces and movement. The answers are kept, because they never change.
    fn focus_job(
        &self,
        m: &Media,
        a: f64,
        b: f64,
        rate: f64,
    ) -> Result<impl FnOnce(&Task) -> Result<Vec<Focus>, String> + Send + 'static, String> {
        let j = json!({ "file": m.path, "w": m.width, "h": m.height, "fps": m.fps, "a": a, "b": b, "rate": rate, "dir": need("faces")? });
        let to = self.prefs.cache().join(format!("{}_{}_fc.json", cache_key(&m.path, ""), mark(&j)));
        let ai = self.ai.clone();
        Ok(move |t: &Task| {
            if let Some(l) = std::fs::read_to_string(&to).ok().and_then(|s| serde_json::from_str(&s).ok()) {
                return Ok(l);
            }
            let r = ai.call::<Json>(Helper::Vision, "focus", j, t, |_| ())?;
            _ = crate::prefs::write_safely(&to, r.to_string().as_bytes());
            serde_json::from_value(r).map_err(|e| e.to_string())
        })
    }
    /// `how` is the effect that hides the faces, or none for masks only.
    pub fn hide_faces(&mut self, clip: Id, how: Option<&'static str>) {
        let Some((c, m)) = self.picture_of(&clip).filter(|x| x.1.kind == MediaKind::Video) else {
            return self.say("Choose a video clip first");
        };
        let (a, b) = self.reach(&c, &m);
        let job = match self.focus_job(&m, a, b, 10.0) {
            Ok(j) => j,
            Err(e) => return self.error(e),
        };
        let t = Task::new("faces", &format!("Finding faces in {}", m.name), Some(m.id.clone()));
        self.work.task(t, Lane::Heavy, job, move |a, l| {
            let l = walks(&l);
            if l.is_empty() {
                return a.say("No faces were found in this clip");
            }
            let (fps, ids) = (a.fps(), std::cell::RefCell::new(vec![]));
            a.patch("Find faces", &[clip], false, |c| {
                let add: Vec<Mask> = l.iter().enumerate().map(|(n, w)| w.mask(n + 1, c, fps)).collect();
                *ids.borrow_mut() = add.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
                c.masks.retain(|m| !m.name.as_ref().is_some_and(|n| n.strip_prefix("Face ").is_some_and(|n| n.parse::<u32>().is_ok())));
                c.effects.retain(|e| !e.params.contains_key("faces"));
                let others = c.masks.iter().any(|m| !m.cuts());
                c.masks.extend(add.iter().cloned());
                let Some(kind) = how else { return };
                let to: Vec<Id> = if others { add.iter().map(|m| m.id.clone()).collect() } else { vec!["all".into()] };
                for mask in to {
                    let mut e = new_effect(kind);
                    e.mask = Some(mask);
                    let (k, v) = if kind == "blur" { ("r", 70.0) } else { ("s", 44.0) };
                    e.params.insert(k.into(), Value::P(v.into()));
                    e.params.insert("faces".into(), Value::Bool(true));
                    c.effects.push(e);
                }
            });
            (a.ui.sel_mask, a.ui.mask_tool, a.ui.overlay) = (ids.borrow().first().cloned(), MaskTool::Edit, Overlay::Mask);
            a.done(format!("Found {}. Play the clip through and check every moment before you share it.", plural(l.len(), "face")));
        });
    }

    // ---- erasing ---------------------------------------------------------------------------
    pub fn erase_object(&mut self, clip: Id, masks: Vec<Id>, best: bool, grow: f64) {
        let Some((c, m)) = self.picture_of(&clip).filter(|x| x.1.kind == MediaKind::Video) else {
            return self.say("Erase needs a video clip");
        };
        let l: Vec<Mask> = c.masks.iter().filter(|x| masks.contains(&x.id)).cloned().collect();
        if l.iter().any(|x| matches!(x.kind, MaskKind::Color | MaskKind::Luma)) {
            return self.error("Erase works with shapes, brushes and magic select, not with color ranges");
        }
        if let Some(x) = l.iter().find(|x| x.kind == MaskKind::Magic && !self.covers(x, &c, &m)) {
            return self.error(format!("Follow {} through the clip first, then erase", mask_name(&c, x)));
        }
        if l.is_empty() {
            return;
        }
        let dir = match need("fill") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let (a, b) = self.reach(&c, &m);
        let quality = if best { "best" } else { "fast" };
        let films: Vec<Json> = l
            .iter()
            .filter(|x| x.kind == MaskKind::Magic)
            .filter_map(|x| x.sel.as_ref())
            .map(|s| json!({ "path": s.path, "a": s.a }))
            .collect();
        let shapes: Vec<Mask> = l
            .iter()
            .filter(|x| paint::drawable(x))
            .map(|x| Mask { mode: MaskMode::Add, enabled: true, name: None, id: "".into(), ..x.clone() })
            .collect();
        let mut j = json!({ "file": m.path, "w": m.width, "h": m.height, "fps": m.fps, "a": a, "b": b, "masks": films, "grow": grow,
            "quality": quality, "dir": dir });
        let clip_part = json!([c.src_in, c.dur, c.speed, c.reverse, self.fps(), serde_json::to_value(&shapes).unwrap_or_default()]);
        let base = format!("{}_{}{}", cache_key(&m.path, ""), &mark(&j)[..8], &mark(&clip_part)[..8]);
        let to = |e: &str| self.prefs.cache().join(format!("{base}_{e}")).to_string_lossy().into_owned();
        let (out, hole, raw, info) = (to("ef.mp4"), to("eh.mp4"), to("em.raw"), to("er.json"));
        (j["out"], j["hole"]) = (out.clone().into(), hole.clone().into());
        let (ai, fps, f) = (self.ai.clone(), self.fps(), m.fps.val());
        let t = Task::new("erase", &format!("Erasing from {}", m.name), Some(m.id.clone()));
        let name = t.label.clone();
        let (o2, h2) = (out.clone(), hole.clone());
        self.work.task_or(
            t,
            Lane::Heavy,
            move |t| {
                let there = |p: &String| std::path::Path::new(p).exists();
                if let (true, true, Some(r)) =
                    (there(&o2), there(&h2), std::fs::read_to_string(&info).ok().and_then(|s| serde_json::from_str::<Json>(&s).ok()))
                {
                    return Ok(r);
                }
                if !shapes.is_empty() {
                    // Drawn shapes go to the helper as plain pictures, one for each frame of the file.
                    use std::io::Write;
                    let (w, h) = (480u32, ((480.0 * m.height / m.width).round() as u32).max(2));
                    let n = (((b - a) * f).round() as usize).max(1);
                    let bad = |e: std::io::Error| format!("The disk could not be written: {e}");
                    let mut to = std::io::BufWriter::new(std::fs::File::create(&raw).map_err(bad)?);
                    let l: Vec<&Mask> = shapes.iter().collect();
                    for i in 0..n {
                        t.check()?;
                        let at = (c.frame_of(a + i as f64 / f, fps) - c.start as f64).clamp(0.0, (c.dur - 1) as f64);
                        to.write_all(&paint::masks(&l, at, w, h)).map_err(bad)?;
                    }
                    to.flush().map_err(bad)?;
                    j["masks"].as_array_mut().unwrap().push(json!({ "raw": raw, "w": w, "h": h, "n": n }));
                }
                let r = ai.call::<Json>(Helper::Vision, "erase", j, t, |_| ());
                _ = std::fs::remove_file(&raw);
                let r = r?;
                _ = crate::prefs::write_safely(std::path::Path::new(&info), r.to_string().as_bytes());
                Ok(r)
            },
            move |app, _, r| {
                let r = match r {
                    Ok(r) => r,
                    Err(e) => return app.failed(&name, &e),
                };
                app.patch("Erase object", &[clip], false, |c| {
                    c.erase = Some(Erase { on: true, a, b, path: out.clone(), hole: hole.clone(), from: Some(masks.clone()) });
                    c.masks.iter_mut().filter(|m| masks.contains(&m.id)).for_each(|m| m.usage = Some("limit".into()));
                });
                (app.ui.mask_view, app.ui.mask_tool) = (MaskView::Off, MaskTool::Edit);
                app.done(if r["real"].as_f64().is_some_and(|v| v < 0.35) {
                    "Erased. Most of the area was never visible in this clip, so it was painted in. Check it closely."
                } else {
                    "Erased"
                });
            },
        );
    }

    // ---- cutting out people ------------------------------------------------------------------
    pub fn make_matte(&mut self, clip: Id, fine: bool) {
        let Some((c, m)) = self.picture_of(&clip).filter(|x| x.1.kind == MediaKind::Video) else {
            return self.say("Choose a video clip first");
        };
        let dir = match need("matte") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let a = (((c.src_in - 0.5) * 10.0).floor() / 10.0).max(0.0);
        let b = m.duration.min(a + ((c.src_in + c.source_span(self.fps()) + 0.5 - a) * 10.0).ceil() / 10.0);
        let (height, inner) = if fine { (1080, 640) } else { (540, 448) };
        let mut j = json!({ "file": m.path, "w": m.width, "h": m.height, "fps": m.fps, "a": a, "b": b, "height": height, "inner": inner, "dir": dir });
        let out = self.prefs.cache().join(format!("{}_{}_mt.mp4", cache_key(&m.path, ""), mark(&j))).to_string_lossy().into_owned();
        j["out"] = out.clone().into();
        let (ai, there) = (self.ai.clone(), out.clone());
        let t = Task::new("matte", &format!("Cutting out the person in {}", m.name), Some(m.id.clone()));
        let name = t.label.clone();
        self.work.task_or(
            t,
            Lane::Heavy,
            move |t| {
                if std::path::Path::new(&there).exists() { Ok(json!({})) } else { ai.call::<Json>(Helper::Vision, "matte", j, t, |_| ()) }
            },
            move |app, _, r| {
                if let Err(e) = r {
                    return app.failed(&name, &e);
                }
                app.doc.edit("Cut out person", false, |p| {
                    if let Some(q) = p.media.get_mut(&m.id).map(Arc::make_mut) {
                        let l = q.mattes.get_or_insert_default();
                        l.retain(|x| x.path != out && !(x.a >= a - 0.01 && x.b <= b + 0.01));
                        l.insert(0, MatteFile { a, b, path: out });
                    }
                    if let Some(c) = p.seq_mut().clip_mut(&clip) {
                        match &mut c.matte {
                            Some(k) => k.on = true,
                            None => c.matte = Some(Matte { on: true, mode: MatteMode::Remove, blur: 40.0, edge: 0.0, feather: 60.0 }),
                        }
                    }
                });
                app.done("Background removed");
            },
        );
    }

    // ---- shots -------------------------------------------------------------------------------
    /// Watches a file for cuts. The result is in `scenes` when it is there.
    pub fn watch(&mut self, m: &Arc<Media>) {
        if self.scenes.contains_key(&m.id) || self.work.list.iter().any(|t| t.kind == "scenes" && t.media.as_ref() == Some(&m.id)) {
            return;
        }
        let to = self.prefs.cache().join(format!("{}_sc.json", cache_key(&m.path, "")));
        let (q, id) = (m.clone(), m.id.clone());
        let t = Task::new("scenes", &format!("Finding shots in {}", m.name), Some(id.clone()));
        self.work.task_or(
            t,
            Lane::Fast,
            move |t| crate::derive::scenes(&q, &to, t),
            move |a, _, r| _ = a.scenes.insert(id, r.map(Arc::new)),
        );
    }
    pub fn apply_shots(&mut self, id: &Id, cuts: &[i64], split: bool) {
        if self.seq().clip(id).is_none() || cuts.is_empty() {
            return;
        }
        self.edit_seq(if split { "Split into shots" } else { "Mark shots" }, |s| {
            if split {
                let ids = linked(s, &[id.clone()].into());
                for f in cuts.iter().rev() {
                    s.split(*f, Some(&ids));
                }
                return;
            }
            for f in cuts {
                if !s.markers.iter().any(|m| m.t == *f) {
                    s.markers.push(Marker { id: uid(), t: *f, dur: 0, name: String::new(), color: "#5a8fd6".into(), note: "shot".into() });
                }
            }
            s.markers.sort_by_key(|m| m.t);
        });
        self.done(if split { format!("Split into {} shots", cuts.len() + 1) } else { format!("Added {}", plural(cuts.len(), "marker")) });
    }

    // ---- beats -------------------------------------------------------------------------------
    pub fn find_beats(&mut self, id: &Id) {
        let Some(m) = self.doc.p.media.get(id).filter(|m| m.has_audio && !m.path.is_empty()).cloned() else {
            return self.say("This clip has no sound of its own");
        };
        let (id, name) = (id.clone(), m.name.clone());
        let t = Task::new("beats", &format!("Finding the beat in {name}"), Some(id.clone()));
        self.work.task(
            t,
            Lane::Fast,
            move |t| crate::hear::beats_of(&m.path, m.audio_stream as usize, m.duration, t),
            move |a, (t, bpm)| {
                if t.len() < 4 {
                    return a.say("No steady beat was found in this sound");
                }
                let n = t.len();
                let b = Beats { t: t.iter().map(|t| (t * 1e3).round() / 1e3).collect(), bpm: (bpm * 10.0).round() / 10.0 };
                a.doc.fact(&id, |m| m.beats = Some(Arc::new(b)));
                a.doc.dirty = true;
                a.done(format!("Found {n} beats at {} BPM. Edits now snap to them.", bpm.round()));
            },
        );
    }
    /// For music where the beat and the off-beat are easy to confuse.
    pub fn shift_beats(&mut self, id: &Id) {
        self.doc.edit("Shift beats", false, |p| {
            let Some(b) = p.media.get_mut(id).map(Arc::make_mut).and_then(|m| m.beats.as_mut()) else { return };
            let b = Arc::make_mut(b);
            let (h, r) = (30.0 / b.bpm.max(1.0), |t: f64| (t * 1e3).round() / 1e3);
            b.t.iter_mut().for_each(|t| *t = r(*t + h));
            if let Some(f) = b.t.first().map(|f| f - 2.0 * h).filter(|f| *f >= 0.0) {
                b.t.insert(0, r(f));
            }
        });
    }
    /// Places the selected clips end to end, so that every cut lands on a beat.
    pub fn cut_to_beat(&mut self, every: usize) {
        let s0 = self.seq().clone();
        let beats = crate::ui::timeline::beats(&self.doc.p, &s0);
        let mut sel: Vec<Arc<Clip>> = s0
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video && !t.locked)
            .flat_map(|t| t.clips.iter().filter(|c| self.ui.sel.contains(&c.id)).cloned())
            .collect();
        sel.sort_by_key(|c| c.start);
        if beats.is_empty() {
            return self.error("Find the beat of a music clip first");
        }
        if sel.len() < 2 {
            return self.say("Select the video clips to arrange first");
        }
        let (lim, fps) = (Limits::of(&self.doc.p), self.fps());
        let (n, out) = self.edit_seq("Cut to the beat", |s| arrange(s, &lim, &sel, &beats, every, fps));
        self.set_sel(out);
        self.done(format!("Lined up {n} cuts with the beat"));
    }

    // ---- speakers ----------------------------------------------------------------------------
    pub fn find_speakers(&mut self, id: &Id, count: usize) {
        let Some(m) = self.doc.p.media.get(id).filter(|m| m.has_audio && !m.path.is_empty()).cloned() else {
            return self.say("This clip has no sound of its own");
        };
        let dir = match need("speakers") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let j = json!({ "file": m.path, "stream": m.audio_stream as u64, "to": m.duration, "count": count, "dir": dir });
        let (ai, id) = (self.ai.clone(), id.clone());
        let t = Task::new("asr", &format!("Telling voices apart in {}", m.name), Some(id.clone()));
        #[derive(Deserialize)]
        struct Found {
            segs: Vec<(f64, f64, f64)>,
            count: usize,
        }
        self.work.task(
            t,
            Lane::Heavy,
            move |t| ai.call::<Found>(Helper::Speech, "speakers", j, t, |_| ()),
            move |a, r| {
                let old = a.doc.p.media.get(&id).and_then(|m| m.speakers.clone());
                let name = |i: usize| old.as_ref().and_then(|o| o.names.get(i).cloned()).unwrap_or_else(|| format!("Speaker {}", i + 1));
                let s = Speakers { segs: r.segs, names: (0..r.count).map(name).collect() };
                a.doc.fact(&id, |m| m.speakers = Some(Arc::new(s)));
                a.doc.dirty = true;
                if r.count == 0 {
                    a.say(format!("No speech was found in {}", m.name));
                } else {
                    a.done(format!("Found {} in {}", plural(r.count, "speaker"), m.name));
                }
            },
        );
    }
    /// The multicam clip under the playhead, or a selected one.
    pub fn multicam(&self) -> Option<Cameras> {
        let (s, f) = (self.seq(), self.playhead());
        let of = |c: &Clip| self.doc.p.media_of(c).filter(|m| m.kind == MediaKind::Multicam).cloned();
        let l: Vec<&Arc<Clip>> = s
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video && !t.locked)
            .flat_map(|t| &t.clips)
            .filter(|c| of(c).is_some())
            .collect();
        // A cut leaves the part before it selected, so what is under the playhead comes first.
        let (sel, here) = (|c: &&&Arc<Clip>| self.ui.sel.contains(&c.id), |c: &&&Arc<Clip>| f >= c.start && f < c.end());
        let c = l.iter().find(|c| sel(c) && here(c)).or(l.iter().find(here)).or(l.iter().find(sel))?;
        let m = of(c)?;
        let seq = self.doc.p.sequences.get(m.sequence_id.as_ref()?)?.clone();
        let all = l.iter().filter(|x| x.media_id == c.media_id).map(|c| c.id.clone()).collect();
        Some(Cameras { clip: (*c).clone(), seq, names: m.angles.clone().unwrap_or_default(), all })
    }
    /// Cuts a multicam clip so that the picture shows whoever speaks. `map` says which angle belongs to which speaker.
    pub fn switch_by_speaker(&mut self, map: &[usize], listen: usize, shortest: f64) {
        let Some(x) = self.multicam() else { return };
        let Some((a, sp)) = x.sound(listen).and_then(|a| Some((a.clone(), self.doc.p.media_of(&a)?.speakers.clone()?))) else {
            return self.error("Find the speakers first");
        };
        let off = a.start as f64 / x.seq.fps.val() - a.src_in;
        let plan = shots_of(&sp, map, off, shortest, 0.15);
        let fps = self.fps();
        let n = self.edit_seq("Switch angles by speaker", |s| {
            let at = |t: f64| plan.iter().rev().find(|q| q.0 <= t + 1e-6).or(plan.first()).map(|q| q.1);
            let mut n = 0;
            for t in s.tracks.iter_mut().filter(|t| !t.locked && t.kind == TrackKind::Video) {
                let t = Arc::make_mut(t);
                let ids: Vec<Id> = t.clips.iter().filter(|c| x.all.contains(&c.id)).map(|c| c.id.clone()).collect();
                for id in ids {
                    let c0 = t.get(&id).unwrap().clone();
                    // The first angle also shows before its first word, so nothing is cut there.
                    let mut cuts: Vec<i64> = plan
                        .iter()
                        .skip(1)
                        .map(|q| c0.frame_of(q.0, fps).round() as i64)
                        .filter(|f| *f > c0.start && *f < c0.end())
                        .collect();
                    cuts.sort();
                    cuts.dedup();
                    let mut cur = id;
                    let set = |t: &mut Track, id: &Id, plus: f64, first: bool| {
                        let c = Arc::make_mut(t.clips.iter_mut().find(|c| c.id == *id).unwrap());
                        c.angle = at(c.source_time(0.0, fps) + plus);
                        if !first {
                            c.link_id = None;
                        }
                    };
                    set(t, &cur, 0.0, true);
                    for f in cuts {
                        if let Some(r) = t.split(f, fps, Some(&[cur.clone()].into())) {
                            set(t, &r, 0.02, false);
                            cur = r;
                            n += 1;
                        }
                    }
                }
            }
            n
        });
        self.done(if n > 0 { format!("Made {n} angle cuts") } else { "One angle fits the whole clip".into() });
    }
    /// Lines up several recordings by their sound and makes one clip with all angles.
    pub fn make_multicam(&mut self, ids: &[Id], name: &str) {
        let ms: Vec<Arc<Media>> = ids.iter().filter_map(|i| self.doc.p.media.get(i).cloned()).collect();
        if ms.len() < 2 || ms.iter().any(|m| !m.has_audio || m.path.is_empty()) {
            return self.error("Every angle needs its own sound");
        }
        let Some(first) = ms.iter().find(|m| m.kind == MediaKind::Video).cloned() else {
            return self.error("At least one angle needs a picture");
        };
        let (l, name) = (ms.clone(), name.to_string());
        let t = Task::new("sync", "Matching angles by sound", None);
        self.work.task(
            t,
            Lane::Fast,
            move |t| {
                let of = |m: &Media| (m.path.clone(), m.audio_stream as usize, m.duration);
                let mut out = vec![(0.0, 99.0)];
                for (i, m) in l.iter().enumerate().skip(1) {
                    out.push(crate::hear::align(&of(&l[0]), &of(m), t)?);
                    t.set(i as f64 / (l.len() - 1) as f64);
                }
                Ok(out)
            },
            move |a, off| {
                let min = off.iter().map(|o| o.0).fold(f64::MAX, f64::min);
                let mut s = Sequence::new(&name, first.width as u32, first.height as u32, first.fps.snap(), ms.len(), ms.len());
                s.multicam = true;
                let fps = s.fps.val();
                let mut q = (*a.doc.p).clone();
                q.active = s.id.clone();
                q.sequences.insert(s.id.clone(), Arc::new(s.clone()));
                for (i, m) in ms.iter().enumerate() {
                    let at = (off[i].0 - min) * fps;
                    let start = at.round();
                    let rest = (start - at) / fps;
                    let pair = q.clips_from(m, 0, Some((0.0, m.duration)));
                    for (kind, c) in [(TrackKind::Video, pair.v), (TrackKind::Audio, pair.a)] {
                        let Some(mut c) = c else { continue };
                        c.start = start as i64;
                        if rest > 0.0 {
                            (c.src_in, c.dur) = (rest, (c.dur - 1).max(1));
                        }
                        let t = Arc::make_mut(s.tracks.iter_mut().filter(|t| t.kind == kind).nth(i).unwrap());
                        t.name = m.name.rsplit_once('.').map_or(m.name.as_str(), |n| n.0).into();
                        t.clips.push(Arc::new(c));
                    }
                }
                let m = Media::of_sequence(&s, true);
                let id = m.id.clone();
                a.doc.edit("Create multicam clip", false, |p| {
                    p.sequences.insert(s.id.clone(), Arc::new(s));
                    p.media.insert(m.id.clone(), Arc::new(m));
                });
                a.ui.sel_media = HashSet::from([id]);
                let weak: Vec<&str> = ms.iter().zip(&off).filter(|(_, o)| o.1 < 6.0).map(|(m, _)| m.name.as_str()).collect();
                if weak.is_empty() {
                    a.done(format!("{name} is ready in the media panel"));
                } else {
                    a.error(format!("Created, but check the sync of {}: the sound match was weak", weak.join(", ")));
                }
            },
        );
    }

    // ---- matching colors ---------------------------------------------------------------------
    /// Gives the selected clips the colors of `match_ref`.
    pub fn match_shots(&mut self, strength: f64) {
        let s = self.seq().clone();
        let r = self.ui.match_ref.clone().and_then(|r| s.clip(&r).cloned()).filter(|c| c.kind == ClipKind::Media && c.media_id.is_some());
        let Some(r) = r else { return self.error("Choose a video clip as the reference") };
        let open = s.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.locked).flat_map(|t| &t.clips);
        let l: Vec<Arc<Clip>> =
            open.filter(|c| self.ui.sel.contains(&c.id) && c.id != r.id && c.kind == ClipKind::Media).cloned().collect();
        if l.is_empty() {
            return self.say("Select the clips to change, not the reference itself");
        }
        let (progs, p, name) = (self.progs.clone(), self.doc.p.clone(), r.name.clone());
        let t = Task::new("match", "Matching color", None);
        self.work.task(
            t,
            Lane::Fast,
            move |t| {
                let look = |c: &Clip, graded: bool| {
                    let mut q = Sequence { hdr: s.hdr, ..Sequence::new("m", 256, 144, s.fps, 1, 0) };
                    let k = Clip {
                        media_id: c.media_id.clone(),
                        src_in: c.src_in,
                        speed: c.speed.clone(),
                        reverse: c.reverse,
                        fit: Fit::Stretch,
                        grade: c.grade.clone().filter(|_| graded),
                        angle: c.angle,
                        ..Clip::new(ClipKind::Media, 0, c.dur)
                    };
                    Arc::make_mut(&mut q.tracks[0]).clips.push(Arc::new(k));
                    let at = [0.15, 0.5, 0.85].map(|u| (c.dur as f64 * u) as i64);
                    crate::frames::several(progs.clone(), &p, &q, &at, 256, 144).map(|l| l.concat())
                };
                let want = look(&r, true)?;
                let mut out = vec![];
                for (i, c) in l.iter().enumerate() {
                    t.check()?;
                    out.push((c.id.clone(), match_curves(&look(c, false)?, &want, strength)));
                    t.set((i + 1) as f64 / l.len() as f64);
                }
                Ok(out)
            },
            move |a, l| {
                let n = l.len();
                a.edit_seq("Match color", |s| {
                    for (id, [r, g, b]) in l {
                        if let Some(c) = s.clip_mut(&id) {
                            c.grade =
                                Some(Arc::new(Grade::one(Node { curves: Curves { r, g, b, ..Default::default() }, ..Default::default() })));
                        }
                    }
                });
                a.done(format!("Matched {} to {name}", plural(n, "clip")));
            },
        );
    }

    // ---- voices --------------------------------------------------------------------------------
    pub fn clean_file(&self, m: &Media) -> std::path::PathBuf {
        self.prefs.cache().join(format!("{}_c{}.wav", cache_key(&m.path, ""), m.audio_stream as usize))
    }
    /// Makes a copy of the sound with only the voice in it.
    pub fn isolate_voice(&mut self, id: Id) {
        let busy = self.work.list.iter().any(|t| t.kind == "clean" && t.media.as_ref() == Some(&id));
        let Some(m) = self.doc.p.media.get(&id).filter(|m| m.has_audio && !m.path.is_empty() && !busy).cloned() else { return };
        let dir = match need("denoise") {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };
        let to = self.clean_file(&m);
        let out = to.to_string_lossy().into_owned();
        let j = json!({ "file": m.path, "stream": m.audio_stream as u64, "to": m.duration, "dir": dir, "out": out });
        let ai = self.ai.clone();
        let t = Task::new("clean", &format!("Isolating the voice in {}", m.name), Some(id.clone()));
        self.work.task(
            t,
            Lane::Heavy,
            move |t| if to.exists() { Ok(true) } else { ai.call::<bool>(Helper::Speech, "clean", j, t, |_| ()) },
            move |a, _| {
                a.status.entry(id).or_default().clean = Some(out);
                a.update_proxies();
            },
        );
    }

    // ---- reframing -------------------------------------------------------------------------------
    /// Follows the subject of clips. Without `only`, in a copy of the sequence that has another shape.
    pub fn auto_reframe(&mut self, shape: (u32, u32, &str), follow: Follow, pace: Pace, only: Option<Id>) {
        let src = self.seq().clone();
        let here = only.is_some();
        let n = if here { (*src).clone() } else { crate::ops::reframe(&src, shape.0, shape.1, &format!("{} {}", src.name, shape.2)) };
        let (fps, sw, sh) = (n.fps.val(), n.width as f64, n.height as f64);
        let mut todo = vec![];
        for c in n.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips) {
            let Some(m) =
                self.doc.p.media_of(c).filter(|m| m.kind == MediaKind::Video && !m.path.is_empty() && !self.offline(&m.id)).cloned()
            else {
                continue;
            };
            if only.as_ref().is_some_and(|o| *o != c.id) || c.tf.scale.at(0.0) < 60.0 {
                continue;
            }
            let (a, r) = ((c.src_in - 0.4).max(0.0), |v: f64| (v * 1e3).round() / 1e3);
            let job = match self.focus_job(&m, r(a), r(a + c.source_span(fps) + 0.8).min(m.duration), 5.0) {
                Ok(j) => j,
                Err(e) => return self.error(e),
            };
            let c = Clip { fit: Fit::Fill, ..(**c).clone() };
            let size = crate::compose::content_size(&c, Some(&m), &self.doc.p, sw, sh);
            let to = self.prefs.cache().join(format!("{}_sc.json", cache_key(&m.path, "")));
            todo.push((c, m, job, size, to));
        }
        if todo.is_empty() {
            return self.error("There are no video clips to follow");
        }
        let t = Task::new("reframe", if here { "Following the subject" } else { "Reframing the sequence" }, None);
        self.work.task(
            t,
            Lane::Heavy,
            move |t| {
                let (mut out, mut miss) = (HashMap::new(), 0);
                for (c, m, job, size, to) in todo {
                    let r = job(t).and_then(|l| Ok((l, crate::derive::scenes(&m, &to, t)?)));
                    t.check()?;
                    match r {
                        Ok((l, sc)) => {
                            let cuts: Vec<f64> = sc.iter().filter(|q| q.1 >= 9.0).map(|q| q.0).collect();
                            out.insert(c.id.clone(), follow_keys(&c, size, (sw, sh), fps, &l, &cuts, follow, pace));
                        }
                        Err(_) => miss += 1,
                    }
                }
                Ok((out, miss))
            },
            move |a, (out, miss)| {
                let done = out.len();
                a.doc.edit(if here { "Follow the subject" } else { "Auto reframe" }, false, |p| {
                    if !here {
                        crate::cmd::add_seq(p, n);
                    }
                    let s = if here { p.sequences.get_mut(&src.id) } else { p.sequences.last_mut().map(|s| s.1) };
                    let Some(s) = s.map(Arc::make_mut) else { return };
                    for (id, (x, y)) in out {
                        if let Some(c) = s.clip_mut(&id) {
                            (c.fit, c.tf.x, c.tf.y) = (Fit::Fill, x, y);
                        }
                    }
                });
                if !here {
                    a.set_sel([]);
                }
                if miss > 0 {
                    a.error(format!("Done, but {} could not be analyzed", plural(miss, "clip")));
                } else {
                    a.done(format!("Followed the subject in {}", plural(done, "clip")));
                }
            },
        );
    }
}
/// A multicam clip and what belongs to it.
pub struct Cameras {
    pub clip: Arc<Clip>,
    pub seq: Arc<Sequence>,
    pub names: Vec<String>,
    /// All parts of it on the timeline.
    pub all: Vec<Id>,
}
impl Cameras {
    /// The sound of one angle.
    pub fn sound(&self, n: usize) -> Option<&Arc<Clip>> {
        self.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).nth(n)?.clips.first()
    }
}
/// Frames of the timeline at which the clip has a cut. Of several close ones only the strongest counts.
pub fn shot_cuts(c: &Clip, l: &[(f64, f64)], limit: f64, shortest: f64, fps: f64) -> Vec<i64> {
    let (a, b) = (c.src_in + 0.02, c.src_in + c.source_span(fps) - 0.02);
    let mut out: Vec<(f64, f64)> = vec![];
    for q in l.iter().filter(|q| q.1 >= limit && q.0 > a && q.0 < b) {
        match out.last_mut() {
            Some(p) if q.0 - p.0 < shortest => {
                if q.1 > p.1 {
                    *p = *q;
                }
            }
            _ => out.push(*q),
        }
    }
    let mut out: Vec<i64> = out.iter().map(|q| c.frame_of(q.0, fps).round() as i64).filter(|f| *f > c.start && *f < c.end()).collect();
    out.sort();
    out.dedup();
    out
}
fn arrange(s: &mut Sequence, lim: &Limits, sel: &[Arc<Clip>], beats: &[i64], every: usize, fps: f64) -> (usize, Vec<Id>) {
    let from: Vec<i64> = beats.iter().copied().filter(|b| *b >= sel[0].start - 2).collect();
    let track = s.track_of(&sel[0].id).unwrap().id.clone();
    let mut moved = vec![];
    for c in sel {
        let link: Vec<Arc<Clip>> = {
            let l = linked(s, &[c.id.clone()].into());
            let open = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.locked).flat_map(|t| &t.clips);
            open.filter(|x| x.id != c.id && l.contains(&x.id)).cloned().collect()
        };
        let gone: Ids = link.iter().chain([c]).map(|c| c.id.clone()).collect();
        for t in s.tracks.iter_mut().filter(|t| t.clips.iter().any(|c| gone.contains(&c.id))) {
            Arc::make_mut(t).clips.retain(|c| !gone.contains(&c.id));
        }
        moved.push((c.clone(), link));
    }
    let (mut at, mut i, mut n, mut out) = (from.first().copied().unwrap_or(sel[0].start), 0, 0, vec![]);
    let put = |t: &mut Arc<Track>, c: Clip| {
        let t = Arc::make_mut(t);
        t.carve(c.start, c.end(), fps, None);
        t.clips.push(Arc::new(c));
        t.sort();
    };
    for (v, sound) in moved {
        let next = from.get(i + every).copied();
        let want = next.map_or(v.dur, |b| b - at);
        let len = want.min(lim.max_dur(&v, fps)).max(1);
        let start = at;
        let fit = |c: &Arc<Clip>| {
            let mut c = (**c).clone();
            c.start = start;
            c.trim_tail(c.dur - len, fps);
            c
        };
        n += (next.is_some() && len == want) as usize;
        let v = fit(&v);
        at = v.end();
        i = if next.is_none() { from.len() } else { (i..from.len()).find(|k| from[*k] >= at).unwrap_or(from.len()) };
        out.push(v.id.clone());
        put(s.tracks.iter_mut().find(|t| t.id == track).unwrap(), v);
        for (z, c) in sound.iter().enumerate() {
            let c = fit(c);
            let open: Vec<usize> = (0..s.tracks.len()).filter(|i| s.tracks[*i].kind == TrackKind::Audio && !s.tracks[*i].locked).collect();
            if let Some(q) = open.iter().find(|q| s.tracks[**q].free(c.start, c.end())).or(open.get(z)) {
                put(&mut s.tracks[*q], c);
            }
        }
    }
    s.heal_links();
    s.tidy();
    (n, out)
}
/// The number of whoever talks most in a part of a file, or else of the nearest voice.
pub fn speaker_at(m: &Media, a: f64, b: f64) -> Option<usize> {
    let s = m.speakers.as_ref()?;
    let mut w: HashMap<usize, f64> = HashMap::new();
    let (mut near, mut dist) = (None, 1.5);
    for (x, y, k) in &s.segs {
        let o = b.min(*y) - a.max(*x);
        if o > 0.0 {
            *w.entry(*k as usize).or_default() += o;
        } else if -o < dist {
            (dist, near) = (-o, Some(*k as usize));
        }
    }
    w.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|w| w.0).or(near)
}
/// When to show which angle: seconds and angle.
fn shots_of(sp: &Speakers, map: &[usize], off: f64, shortest: f64, lead: f64) -> Vec<(f64, usize)> {
    let mut l: Vec<(f64, f64, usize)> = sp.segs.iter().filter_map(|(a, b, k)| Some((a + off, b + off, *map.get(*k as usize)?))).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut plan: Vec<(f64, usize)> = vec![];
    for (a, b, g) in l {
        let t = (a - lead).max(0.0);
        let Some(last) = plan.last().copied() else {
            plan.push((t, g));
            continue;
        };
        if last.1 == g || b - a < 0.6 {
            continue;
        }
        if t - last.0 < shortest {
            if b - a < shortest {
                continue;
            }
            if plan.len() > 1 && plan[plan.len() - 2].1 == g {
                plan.pop();
            } else {
                plan.last_mut().unwrap().1 = g;
            }
            continue;
        }
        plan.push((t, g));
    }
    plan
}
/// Curves that give one picture the brightness and colors of another.
fn match_curves(src: &[u8], want: &[u8], strength: f64) -> [CurvePts; 3] {
    let sums = |d: &[u8], ch: usize| {
        let mut h = [0f64; 256];
        d.iter().skip(ch).step_by(4).for_each(|v| h[*v as usize] += 1.0);
        let (n, mut s) = (d.len() as f64 / 4.0, 0.0);
        h.iter_mut().for_each(|v| {
            s += *v / n;
            *v = s;
        });
        h
    };
    let at = |h: &[f64; 256], u: f64| {
        let i = h.iter().position(|v| *v >= u).unwrap_or(255);
        let a = if i > 0 { h[i - 1] } else { 0.0 };
        ((i as f64 - 0.5 + (u - a) / (h[i] - a).max(1e-6)) / 255.0).clamp(0.0, 1.0)
    };
    std::array::from_fn(|ch| {
        let (a, b) = (sums(src, ch), sums(want, ch));
        let mut p: Vec<[f64; 2]> = vec![];
        for u in [0.02, 0.12, 0.3, 0.5, 0.7, 0.88, 0.98] {
            let x = at(&a, u);
            let y = x + (at(&b, u) - x).clamp(-0.35, 0.35) * strength;
            match p.last().copied() {
                Some(l) if x - l[0] < 0.045 => {}
                Some(l) => p.push([x, y.max(l[1] + 0.002)]),
                None => p.push([x, y]),
            }
        }
        let (f, e) = (p[0], p[p.len() - 1]);
        if f[0] > 0.02 {
            p.insert(0, [0.0, (f[1] - f[0]).max(0.0)]);
        }
        if e[0] < 0.98 {
            p.push([1.0, (e[1] + 1.0 - e[0]).min(1.0).max(e[1])]);
        }
        let r = |v: f64| (v * 1e4).round() / 1e4;
        p.into_iter().map(|q| [r(q[0]), r(q[1].clamp(0.0, 1.0))].into()).collect()
    })
}

// ---- people in a picture -------------------------------------------------------------------
/// One face through time.
struct Walk {
    t: Vec<f64>,
    b: Vec<[f64; 5]>,
}
/// Joins faces from single pictures into people.
fn walks(l: &[Focus]) -> Vec<Walk> {
    let (mut done, mut live): (Vec<Walk>, Vec<Walk>) = (vec![], vec![]);
    for r in l {
        if r.cut {
            done.append(&mut live);
        }
        let mut free = r.f.clone();
        live.sort_by_key(|w| std::cmp::Reverse(w.t.len()));
        for w in &mut live {
            let l = *w.b.last().unwrap();
            let far = |q: &[f64; 5]| {
                ((q[0] - l[0]) / l[2].max(q[2])).hypot((q[1] - l[1]) / l[3].max(q[3])) * 0.7 + (q[2] / l[2]).ln().abs() * 0.3
            };
            let best = free.iter().map(far).enumerate().filter(|d| d.1 < 1.0).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = best {
                w.t.push(r.t);
                w.b.push(free.remove(i));
            }
        }
        let (stay, gone): (Vec<_>, Vec<_>) = live.into_iter().partition(|w| r.t - w.t.last().unwrap() <= 0.8);
        done.extend(gone);
        live = stay;
        live.extend(free.into_iter().map(|q| Walk { t: vec![r.t], b: vec![q] }));
    }
    done.extend(live);
    done.retain(|w| w.t.len() >= 3 || w.b.iter().all(|b| b[4] > 0.85));
    done
}
impl Walk {
    fn mask(&self, n: usize, c: &Clip, fps: f64) -> Mask {
        let len = self.t.len();
        let calm = |i: usize, z: usize| {
            let (mut s, mut k) = (0.0, 0.0);
            for e in i.saturating_sub(1)..=(i + 1).min(len - 1) {
                let u = if e == i { 2.0 } else { 1.0 };
                s += self.b[e][z] * u;
                k += u;
            }
            s / k
        };
        let key = |g: &dyn Fn(usize) -> f64| -> Vec<Key> {
            let mut o: Vec<Key> = vec![];
            for (i, x) in self.t.iter().enumerate() {
                let t = c.frame_of(*x, fps).round() - c.start as f64;
                if o.last().is_none_or(|l| t > l.t) {
                    o.push(Key { t, v: (g(i) * 100.0).round() / 100.0, e: Ease::Linear, s: None });
                }
            }
            // A clip that plays backward meets them in the opposite order.
            if o.len() == 1 && len > 1 {
                o = self
                    .t
                    .iter()
                    .enumerate()
                    .map(|(i, x)| Key { t: c.frame_of(*x, fps).round() - c.start as f64, v: g(i), e: Ease::Linear, s: None })
                    .collect();
                o.sort_by(|a, b| a.t.total_cmp(&b.t));
                o.dedup_by(|a, b| a.t == b.t);
            }
            o
        };
        let keys = |g: &dyn Fn(usize) -> f64| Param::Keys(Arc::new(key(g)));
        let vis = key(&|_| 100.0);
        let (first, last, pad, end) = (vis[0].t, vis[vis.len() - 1].t, (fps * 0.15).round(), (c.dur - 1) as f64);
        let mut show = vec![];
        if first > pad {
            show.push(Key { t: 0.0, v: 0.0, e: Ease::Hold, s: None });
        }
        show.push(Key { t: (first - pad).max(0.0), v: 100.0, e: Ease::Hold, s: None });
        if last < end - pad {
            show.push(Key { t: last + pad, v: 0.0, e: Ease::Hold, s: None });
        }
        Mask {
            name: Some(format!("Face {n}")),
            usage: Some("limit".into()),
            feather: 12.0.into(),
            x: keys(&|i| calm(i, 0) * 100.0),
            y: keys(&|i| (calm(i, 1) - calm(i, 3) * 0.06) * 100.0),
            w: keys(&|i| calm(i, 2) * 145.0),
            h: keys(&|i| calm(i, 3) * 150.0),
            opacity: if show.len() == 1 { 100.0.into() } else { Param::Keys(Arc::new(show)) },
            ..Mask::new(MaskKind::Ellipse)
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Follow {
    Auto,
    Faces,
    Action,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pace {
    Calm,
    Normal,
    Quick,
}
/// Where the camera looks during one shot.
struct Path {
    t0: f64,
    t1: f64,
    /// For each direction: one place, or values that are smoothed over time.
    axis: [Axis; 2],
}
enum Axis {
    Still(f64),
    Moving { t: Vec<f64>, v: Vec<f64>, sg: f64, lo: f64, hi: f64 },
}
impl Axis {
    fn at(&self, t: f64) -> f64 {
        match self {
            Axis::Still(v) => *v,
            Axis::Moving { t: l, v, sg, lo, hi } => {
                let (mut s, mut w) = (0.0, 0.0);
                for (x, v) in l.iter().zip(v) {
                    let z = (x - t) / sg;
                    if z.abs() <= 4.0 {
                        let k = (-0.5 * z * z).exp();
                        s += k * v;
                        w += k;
                    }
                }
                within(if w > 0.0 { s / w } else { v[v.len() - 1] }, *lo, *hi)
            }
        }
    }
}
fn within(v: f64, lo: f64, hi: f64) -> f64 {
    if lo >= hi { 0.5 } else { v.clamp(lo, hi) }
}
/// `win` is the size of the visible part, compared to the picture.
fn camera(s: &[Focus], cuts: &[f64], win: [f64; 2], follow: Follow, pace: Pace) -> Vec<Path> {
    let (Some(first), Some(last)) = (s.first(), s.last()) else { return vec![] };
    let mut ends = vec![first.t];
    ends.extend(cuts.iter().filter(|c| **c > first.t + 0.05 && **c < last.t + 0.2));
    ends.push(f64::INFINITY);
    let mut out = vec![];
    for (k, e) in ends.windows(2).enumerate() {
        let g: Vec<&Focus> = s.iter().filter(|q| q.t >= e[0] - 0.02 && q.t < e[1] - 0.02).collect();
        if g.is_empty() {
            continue;
        }
        let mut last: Option<[f64; 2]> = None;
        let raw: Vec<Option<[f64; 2]>> = g
            .iter()
            .map(|q| {
                let f: Vec<&[f64; 5]> = if follow == Follow::Action { vec![] } else { q.f.iter().filter(|f| f[2] > 0.025).collect() };
                let mut p = None;
                if !f.is_empty() {
                    let x0 = f.iter().map(|f| f[0] - f[2]).fold(f64::MAX, f64::min);
                    let x1 = f.iter().map(|f| f[0] + f[2]).fold(f64::MIN, f64::max);
                    let big = f.iter().map(|f| f[2]).fold(0.0, f64::max);
                    if f.len() > 1 && x1 - x0 < win[0] * 0.94 && f.iter().all(|f| f[2] > big * 0.4) {
                        p = Some([(x0 + x1) / 2.0, f.iter().map(|f| f[1]).sum::<f64>() / f.len() as f64]);
                    } else {
                        // The largest face, but preferably the one from before.
                        let w =
                            |z: &[f64; 5]| z[2] * z[3] * z[4] * last.map_or(1.0, |l| 1.0 + 3.0 * (-((z[0] - l[0]) / 0.12).powi(2)).exp());
                        let b = f.iter().copied().reduce(|a, f| if w(f) > w(a) { f } else { a }).unwrap();
                        p = Some([b[0], b[1] + b[3] * 0.6]);
                    }
                } else if follow != Follow::Faces && q.m[2] > 0.25 {
                    p = Some(last.map_or([q.m[0], q.m[1]], |l| [l[0] * 0.6 + q.m[0] * 0.4, l[1] * 0.6 + q.m[1] * 0.4]));
                }
                last = p.or(last);
                p
            })
            .collect();
        let mut cur = raw.iter().flatten().next().copied().unwrap_or([0.5, 0.5]);
        let full: Vec<[f64; 2]> = raw
            .iter()
            .map(|p| {
                cur = p.unwrap_or(cur);
                cur
            })
            .collect();
        let (sg, hold) = match pace {
            Pace::Calm => (1.3, 0.3),
            Pace::Normal => (0.65, 0.16),
            Pace::Quick => (0.25, 0.07),
        };
        let axis = [0, 1].map(|a| {
            let mid = |l: &[[f64; 2]]| {
                let mut w: Vec<f64> = l.iter().map(|q| q[a]).collect();
                w.sort_by(f64::total_cmp);
                w[w.len() / 2]
            };
            let v: Vec<f64> = (0..full.len()).map(|i| mid(&full[i.saturating_sub(2)..(i + 3).min(full.len())])).collect();
            let mut l = v.clone();
            l.sort_by(f64::total_cmp);
            let at = |k: f64| l[((l.len() as f64 * k) as usize).min(l.len() - 1)];
            let (lo, hi) = (win[a] / 2.0, 1.0 - win[a] / 2.0);
            // Small movements are not worth moving the camera.
            if at(0.95) - at(0.05) < hold * win[a] {
                Axis::Still(within(l[l.len() / 2], lo, hi))
            } else {
                Axis::Moving { t: g.iter().map(|q| q.t).collect(), v, sg, lo, hi }
            }
        });
        out.push(Path { t0: if k > 0 { e[0] } else { f64::NEG_INFINITY }, t1: e[1], axis });
    }
    out
}
/// Drops points that a straight line already explains.
fn thin(p: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let (a, b) = (p[0], p[p.len() - 1]);
    let d = |q: &(f64, f64)| (q.1 - (a.1 + (b.1 - a.1) * (q.0 - a.0) / (b.0 - a.0).max(1e-9))).abs();
    let (k, m) = p[1..p.len() - 1].iter().map(d).enumerate().fold((0, 0.0), |m, (i, d)| if d > m.1 { (i + 1, d) } else { m });
    if m <= eps {
        return vec![a, b];
    }
    let mut o = thin(&p[..=k], eps);
    o.pop();
    o.extend(thin(&p[k..], eps));
    o
}
/// Keyframes for the position that keep the subject in the picture.
#[allow(clippy::too_many_arguments)]
fn follow_keys(
    c: &Clip,
    size: (f64, f64),
    to: (f64, f64),
    fps: f64,
    s: &[Focus],
    cuts: &[f64],
    follow: Follow,
    pace: Pace,
) -> (Param, Param) {
    let z = c.tf.scale.at(0.0) / 100.0;
    let (w, h) = (size.0 * z, size.1 * z);
    let path = camera(s, cuts, [(to.0 / w).min(1.0), (to.1 / h).min(1.0)], follow, pace);
    if path.is_empty() {
        return (0.0.into(), 0.0.into());
    }
    let step = ((fps / 6.0).round() as usize).max(1);
    let mut runs: Vec<(usize, Vec<i64>)> = vec![];
    for f in 0..=c.dur {
        let t = c.source_time((f as f64).min(c.dur as f64 - 0.01), fps);
        let g = path.iter().position(|p| t >= p.t0 - 1e-6 && t < p.t1 - 1e-6).unwrap_or(path.len() - 1);
        match runs.last_mut() {
            Some(r) if r.0 == g => r.1.push(f),
            _ => runs.push((g, vec![f])),
        }
    }
    let make = |a: usize, size: f64| {
        let mut k: Vec<Key> = vec![];
        for (i, (g, r)) in runs.iter().enumerate() {
            let l: Vec<(f64, f64)> = r
                .iter()
                .enumerate()
                .filter(|(j, _)| j % step == 0 || *j == r.len() - 1)
                .map(|(_, f)| (*f as f64, (0.5 - path[*g].axis[a].at(c.source_time(*f as f64, fps))) * size))
                .collect();
            let l = thin(&l, size * 0.004);
            let n = l.len();
            k.extend(l.into_iter().enumerate().map(|(j, (t, v))| {
                let e = if j == n - 1 && i < runs.len() - 1 { Ease::Hold } else { Ease::Linear };
                Key { t, v: (v * 10.0).round() / 10.0, e, s: None }
            }));
        }
        if k.iter().all(|q| (q.v - k[0].v).abs() < 0.5) { k[0].v.into() } else { Param::Keys(Arc::new(k)) }
    };
    (make(0, w), make(1, h))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn clip(dur: i64) -> Clip {
        Clip { src_in: 2.0, ..Clip::new(ClipKind::Media, 100, dur) }
    }
    #[test]
    fn frames_and_seconds_agree() {
        let mut c = clip(300);
        for f in [0, 17, 299] {
            assert!((c.frame_of(c.source_time(f as f64, 30.0), 30.0) - 100.0 - f as f64).abs() < 1e-3);
        }
        (c.speed, c.reverse) = (2.0.into(), true);
        assert!((c.frame_of(c.source_time(40.0, 30.0), 30.0) - 140.0).abs() < 1e-3);
    }
    #[test]
    fn close_cuts_count_once() {
        let c = clip(300);
        let l = shot_cuts(&c, &[(3.0, 20.0), (3.1, 40.0), (6.0, 30.0), (7.0, 5.0), (50.0, 90.0)], 10.0, 0.4, 30.0);
        assert_eq!(l, [133, 220]);
    }
    #[test]
    fn clips_land_on_beats() {
        let mut s = Sequence::new("s", 100, 100, Fps::default(), 1, 1);
        for i in 0..3 {
            let c = Clip { start: i * 200, ..clip(200) };
            Arc::make_mut(&mut s.tracks[0]).clips.push(Arc::new(c));
        }
        let sel = s.tracks[0].clips.clone();
        let beats: Vec<i64> = (0..40).map(|i| 3 + i * 15).collect();
        let (n, out) = arrange(&mut s, &Limits::of(&Project::default()), &sel, &beats, 4, 30.0);
        assert_eq!((n, out.len()), (3, 3));
        assert_eq!(s.tracks[0].clips.iter().map(|c| (c.start, c.dur)).collect::<Vec<_>>(), [(3, 60), (63, 60), (123, 60)]);
    }
    #[test]
    fn the_speaker_is_shown() {
        let sp = Speakers { segs: vec![(0.0, 3.0, 0.0), (3.2, 3.5, 1.0), (4.0, 9.0, 1.0), (9.5, 12.0, 0.0)], names: vec![] };
        let l = shots_of(&sp, &[1, 0], 1.0, 1.5, 0.15);
        assert_eq!(l.iter().map(|q| q.1).collect::<Vec<_>>(), [1, 0, 1]);
        assert!((l[1].0 - 4.85).abs() < 1e-9);
    }
    #[test]
    fn the_same_colors_need_no_change() {
        let p: Vec<u8> = (0..4000u32).flat_map(|i| [(i % 256) as u8, (i % 200) as u8, (i % 97 * 2) as u8, 255]).collect();
        for c in match_curves(&p, &p, 1.0) {
            assert!(c.iter().all(|q| (q.0 - q.1).abs() < 0.01), "{c:?}");
        }
    }
    #[test]
    fn a_face_keeps_its_mask() {
        let f = |t: f64, x: f64| Focus { t, f: vec![[x, 0.4, 0.1, 0.12, 0.9], [0.8, 0.5, 0.1, 0.12, 0.9]], m: [0.0; 3], cut: false };
        let l: Vec<Focus> = (0..30).map(|i| f(2.0 + i as f64 / 10.0, 0.2 + i as f64 * 0.005)).collect();
        let w = walks(&l);
        assert_eq!(w.len(), 2);
        let m = w[0].mask(1, &clip(300), 30.0);
        assert!((m.x.at(30.0) - 25.0).abs() < 0.3 && m.opacity.at(299.0) == 0.0);
    }
}
