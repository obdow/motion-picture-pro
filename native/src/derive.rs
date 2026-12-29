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
/// A path inside a filter needs its special signs marked.
fn in_filter(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'")
}
const X264: [&str; 8] = ["-c:v", "libx264", "-preset", "medium", "-crf", "9", "-pix_fmt", "yuv420p"];
const MP4: [&str; 4] = ["-movflags", "+faststart", "-f", "mp4"];

pub fn stabilize(m: &Media, to: &Path, smoothing: i64, zoom: bool, t: &Task) -> Res<String> {
    if to.exists() {
        return Ok(to.to_string_lossy().into_owned());
    }
    let trf = to.with_extension("trf");
    let look = format!("vidstabdetect=shakiness=7:accuracy=13:result='{}'", in_filter(&trf));
    t.ffmpeg(&["-i", &m.path, "-map", "0:v:0", "-vf", &look, "-f", "null", "-"], m.duration, (0.0, 0.4), |_| ())?;
    let fix = format!(
        "vidstabtransform=input='{}':smoothing={smoothing}:optzoom={}:interpol=bicubic,unsharp=5:5:0.4:3:3:0.2",
        in_filter(&trf),
        zoom as u8
    );
    let p = part(to);
    let mut a = vec!["-i", &m.path, "-map", "0:v:0", "-map", "0:a?", "-vf", &fix];
    a.extend(X264);
    a.extend(["-c:a", "aac", "-b:a", "384k"]);
    a.extend(MP4);
    a.push(&p);
    let r = t.ffmpeg(&a, m.duration, (0.4, 1.0), |_| ());
    _ = std::fs::remove_file(&trf);
    finish(&p, to, r)
}
/// Makes the pictures in between for slow motion.
pub fn smooth(m: &Media, to: &Path, start: f64, len: f64, fps: f64, t: &Task) -> Res<String> {
    if to.exists() {
        return Ok(to.to_string_lossy().into_owned());
    }
    let (ss, d, p) = (format!("{start:.4}"), format!("{len:.4}"), part(to));
    let f = format!("minterpolate=fps={fps}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:vsbmc=1");
    let mut a = vec!["-ss", &ss, "-t", &d, "-i", &m.path, "-map", "0:v:0", "-an", "-vf", &f];
    a.extend(X264);
    a.extend(MP4);
    a.push(&p);
    let r = t.ffmpeg(&a, len, (0.0, 1.0), |_| ());
    finish(&p, to, r)
}
/// A copy in a format that is quick to edit, at full quality.
pub fn optimize(m: &Media, to: &Path, t: &Task) -> Res<String> {
    if to.exists() {
        return Ok(to.to_string_lossy().into_owned());
    }
    let p = part(to);
    let a = ["-i", &m.path, "-map", "0:v:0", "-map", "0:a?", "-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0"];
    let b = ["-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le", "-f", "mov", &p];
    let r = t.ffmpeg(&[&a[..], &b[..]].concat(), m.duration, (0.0, 1.0), |_| ());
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
