//! Files made from other files with FFmpeg: stabilized, slowed down smoothly, converted, or searched for cuts.
use crate::model::Media;
use crate::work::{Res, Task};
use std::path::Path;

fn finish(part: &str, to: &Path, r: Res<()>) -> Res<String> {
    if let Err(e) = r {
        _ = std::fs::remove_file(part);
        return Err(e);
    }
    std::fs::rename(part, to).map_err(|e| e.to_string())?;
    Ok(to.to_string_lossy().into_owned())
}
fn part(to: &Path) -> String {
    format!("{}.part", to.display())
}
/// A steady copy. `reach` is how many frames before and after are used to smooth the camera's way.
pub fn stabilize(m: &Media, to: &Path, reach: i64, zoom: bool, t: &Task) -> Res<String> {
    made(to, |p| crate::motion::stabilize(m, p, reach.max(1) as usize, zoom, t))
}
/// Makes the pictures in between for slow motion.
pub fn smooth(m: &Media, to: &Path, start: f64, len: f64, fps: f64, t: &Task) -> Res<String> {
    made(to, |p| crate::motion::smooth(m, p, start, len, fps, t))
}
/// Makes a file under another name first, so that a half finished one is never used.
fn made(to: &Path, f: impl FnOnce(&str) -> Res<()>) -> Res<String> {
    if to.exists() {
        return Ok(to.to_string_lossy().into_owned());
    }
    let p = part(to);
    let r = f(&p);
    finish(&p, to, r)
}
/// How much the picture changes from one moment to the next: seconds and a score up to 100.
pub fn scenes(m: &Media, to: &Path, t: &Task) -> Res<Vec<(f64, f64)>> {
    if let Some(l) = std::fs::read_to_string(to).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        return Ok(l);
    }
    let f = "scale=320:-2:flags=fast_bilinear,scdet=threshold=0:sc_pass=0,metadata=print:key=lavfi.scd.score:file=-";
    let (mut at, mut out) = (0.0, vec![]);
    let num = |l: &str, k: &str| -> Option<f64> {
        let r = &l[l.find(k)? + k.len()..];
        r[..r.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(r.len())].parse().ok()
    };
    t.ffmpeg(&["-i", &m.path, "-map", "0:v:0", "-an", "-vf", f, "-f", "null", "-"], m.duration, (0.0, 1.0), |l| {
        if let Some(v) = num(l, "pts_time:") {
            at = v;
            t.set(at / m.duration.max(0.01));
        }
        if let Some(v) = num(l, "scd.score=").filter(|v| *v > 2.0) {
            out.push((at, v));
        }
    })?;
    _ = crate::prefs::write_safely(to, serde_json::to_string(&out).unwrap_or_default().as_bytes());
    Ok(out)
}
