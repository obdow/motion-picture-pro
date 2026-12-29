//! Frames, seconds, timecode, keyframes and speed.
use crate::model::{Clip, Ease, Fps, Key, Param};
use std::cell::RefCell;
use std::sync::Arc;

/// More frames than any project has. Stands for "no limit".
pub const FOREVER: i64 = i64::MAX / 4;

impl Fps {
    pub fn val(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    pub fn drop_frame(self) -> bool {
        self.den == 1001 && (self.num == 30000 || self.num == 60000)
    }
    /// The usual rate that is closest.
    pub fn snap(self) -> Fps {
        let v = self.val();
        COMMON_FPS.iter().map(|c| c.1).min_by(|a, b| (a.val() - v).abs().total_cmp(&(b.val() - v).abs())).unwrap()
    }
    pub fn label(self) -> String {
        COMMON_FPS.iter().find(|c| c.1 == self).map_or_else(
            || {
                let s = format!("{:.3}", self.val());
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            },
            |c| c.0.to_string(),
        )
    }
}
const fn fps(num: u32, den: u32) -> Fps {
    Fps { num, den }
}
pub const COMMON_FPS: [(&str, Fps); 9] = [
    ("23.976", fps(24000, 1001)),
    ("24", fps(24, 1)),
    ("25", fps(25, 1)),
    ("29.97", fps(30000, 1001)),
    ("30", fps(30, 1)),
    ("50", fps(50, 1)),
    ("59.94", fps(60000, 1001)),
    ("60", fps(60, 1)),
    ("120", fps(120, 1)),
];

/// The first sample of sound that belongs to a frame.
pub fn sample_of(frame: i64, f: Fps) -> i64 {
    (frame as i128 * crate::media::RATE as i128 * f.den as i128 / f.num.max(1) as i128) as i64
}
pub fn timecode(frame: i64, f: Fps) -> String {
    let neg = if frame < 0 { "-" } else { "" };
    let mut n = frame.abs();
    let base = (f.val().round() as i64).max(1);
    let drop = f.drop_frame();
    if drop {
        let d = if base == 60 { 4 } else { 2 };
        let (per10, per_min) = (base * 600 - d * 9, base * 60 - d);
        let (tens, rem) = (n / per10, n % per10);
        n += d * 9 * tens + if rem > d { d * ((rem - d) / per_min) } else { 0 };
    }
    let (ff, s) = (n % base, n / base);
    format!("{neg}{:02}:{:02}:{:02}{}{ff:02}", s / 3600, s / 60 % 60, s % 60, if drop { ';' } else { ':' })
}
/// Understands 1:02:10, 1215, +15, -24, 2s and 00:00:10;02.
pub fn parse_timecode(s: &str, f: Fps, cur: i64) -> Option<i64> {
    let s = s.trim();
    let (rel, s) = match s.chars().next()? {
        '+' => (1, &s[1..]),
        '-' => (-1, &s[1..]),
        _ => (0, s),
    };
    let base = f.val().round() as i64;
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    let out = if let Some(sec) = s.strip_suffix('s') {
        if !sec.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        (sec.parse::<f64>().ok()? * f.val()).round() as i64
    } else {
        let parts: Vec<i64> = if digits(s) {
            if s.len() > 15 {
                return None;
            }
            let n: i64 = s.parse().ok()?;
            if rel != 0 { vec![0, 0, 0, n] } else { vec![n / 1_000_000, n / 10_000 % 100, n / 100 % 100, n % 100] }
        } else {
            let mut v: Vec<i64> =
                s.split([':', ';', '.']).map(|x| if x.is_empty() { Some(0) } else { x.parse().ok() }).collect::<Option<_>>()?;
            if v.len() > 4 || v.iter().any(|x| !(0..1_000_000_000).contains(x)) {
                return None;
            }
            while v.len() < 4 {
                v.insert(0, 0);
            }
            v
        };
        let (h, m, sec, fr) = (parts[0], parts[1], parts[2], parts[3]);
        let mut out = ((h * 60 + m) * 60 + sec) * base + fr;
        if f.drop_frame() && rel == 0 {
            let tm = h * 60 + m;
            out -= if base == 60 { 4 } else { 2 } * (tm - tm / 10);
        }
        out
    };
    Some(if rel != 0 { cur + rel * out } else { out })
}
/// 1:05 or 1:02:05, for lists.
pub fn length(s: f64) -> String {
    if !s.is_finite() {
        return String::new();
    }
    let s = s.max(0.0) as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

// ---- keyframes ---------------------------------------------------------------------
pub fn ease_at(e: Ease, u: f64) -> f64 {
    let [x1, y1, x2, y2] = match e {
        Ease::Linear => return u,
        Ease::Hold => return 0.0,
        Ease::Ease => [0.42, 0.0, 0.58, 1.0],
        Ease::In => [0.42, 0.0, 1.0, 1.0],
        Ease::Out => [0.0, 0.0, 0.58, 1.0],
        Ease::Curve(c) => c,
    };
    let b = |t: f64, a: f64, c: f64| {
        let m = 1.0 - t;
        3.0 * m * m * t * a + 3.0 * m * t * t * c + t * t * t
    };
    let (mut lo, mut hi, mut t) = (0.0, 1.0, u);
    for _ in 0..22 {
        let x = b(t, x1, x2);
        if (x - u).abs() < 1e-6 {
            break;
        }
        if x < u {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    b(t, y1, y2)
}
impl Param {
    pub fn animated(&self) -> bool {
        matches!(self, Param::Keys(_))
    }
    pub fn keys(&self) -> &[Key] {
        match self {
            Param::Num(_) => &[],
            Param::Keys(k) => k,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Param::Num(v) => Some(*v),
            Param::Keys(_) => None,
        }
    }
    pub fn is(&self, v: f64) -> bool {
        self.num() == Some(v)
    }
    /// The value at frame t of the clip.
    pub fn at(&self, t: f64) -> f64 {
        let k = match self {
            Param::Num(v) => return *v,
            Param::Keys(k) => k,
        };
        let (Some(first), Some(last)) = (k.first(), k.last()) else { return 0.0 };
        if t <= first.t {
            return first.v;
        }
        if t >= last.t {
            return last.v;
        }
        let i = k.partition_point(|x| x.t <= t) - 1;
        let (a, b) = (&k[i], &k[i + 1]);
        a.v + (b.v - a.v) * ease_at(a.e, (t - a.t) / (b.t - a.t))
    }
    /// Puts a keyframe at t, or changes the one that is there.
    pub fn set_key(&mut self, t: f64, v: f64, e: Ease) {
        let mut k = self.keys().to_vec();
        match k.iter_mut().find(|x| (x.t - t).abs() < 0.5) {
            Some(x) => x.v = v,
            None => {
                k.push(Key { t, v, e });
                k.sort_by(|a, b| a.t.total_cmp(&b.t));
            }
        }
        *self = Param::Keys(Arc::new(k));
    }
    /// Changes the value: a keyframe when it is animated, otherwise the number.
    pub fn put(&mut self, t: f64, v: f64) {
        if self.animated() { self.set_key(t, v, Ease::Ease) } else { *self = Param::Num(v) }
    }
    pub fn map_keys(&mut self, f: impl Fn(&mut Key)) {
        if let Param::Keys(k) = self {
            Arc::make_mut(k).iter_mut().for_each(f);
        }
    }
}

// ---- speed -------------------------------------------------------------------------
type Sums = Vec<(Arc<Vec<Key>>, Vec<f64>)>;
thread_local! {
    /// Added-up speeds, by keyframe list. Holding the list keeps its address from being used for another one.
    static SUMS: RefCell<Sums> = const { RefCell::new(vec![]) };
}
/// How many frames of the file pass in the first t frames of the clip.
pub fn speed_integral(speed: &Param, t: f64) -> f64 {
    let k = match speed {
        Param::Num(v) => return v * t,
        Param::Keys(k) => k,
    };
    if t <= 0.0 {
        let (mut s, mut x) = (0.0, 0.0);
        while x > t {
            let d = (t - x).max(-1.0);
            s += speed.at(x + d / 2.0) * d;
            x -= 1.0;
        }
        return s;
    }
    let need = t.ceil() as usize + 2;
    SUMS.with_borrow_mut(|l| {
        let i = match l.iter().position(|x| Arc::ptr_eq(&x.0, k)) {
            Some(i) => i,
            None => {
                if l.len() >= 24 {
                    l.remove(0);
                }
                l.push((k.clone(), vec![0.0]));
                l.len() - 1
            }
        };
        let c = &mut l[i].1;
        if c.len() < need {
            let n = need.max(1024).max(c.len() * 2);
            for i in c.len()..n {
                let s: f64 = (0..4).map(|j| speed.at(i as f64 - 1.0 + (j as f64 + 0.5) / 4.0)).sum();
                c.push(c[i - 1] + s / 4.0);
            }
        }
        let i = t as usize;
        c[i] + (c[i + 1] - c[i]) * (t - i as f64)
    })
}
impl Clip {
    /// The second of the file that is shown at frame t of the clip.
    pub fn source_time(&self, t: f64, fps: f64) -> f64 {
        let s = speed_integral(&self.speed, t);
        self.src_in + if self.reverse { speed_integral(&self.speed, self.dur as f64) - s } else { s } / fps
    }
    /// How many seconds of the file the clip uses.
    pub fn source_span(&self, fps: f64) -> f64 {
        speed_integral(&self.speed, self.dur as f64) / fps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timecode_goes_both_ways() {
        let f = fps(30000, 1001);
        for n in [0, 1799, 1800, 17981, 17982, 107892, 215784] {
            assert_eq!(parse_timecode(&timecode(n, f), f, 0), Some(n));
        }
        assert_eq!(timecode(1800, f), "00:01:00;02");
        assert_eq!(timecode(107892, f), "01:00:00;00");
        let f = fps(30, 1);
        for (s, cur, n) in [("+24", 100, 124), ("-10", 100, 90), ("1:10:00", 0, 2100), ("215", 0, 75), ("2.5s", 0, 75), ("-1", 0, -1)] {
            assert_eq!(parse_timecode(s, f, cur), Some(n), "{s}");
        }
        for s in ["", "abc", "1:x", "s", "99999999999999999999"] {
            assert_eq!(parse_timecode(s, f, 0), None, "{s}");
        }
    }
    #[test]
    fn speed_ramps_add_up() {
        let k = |t, v| Key { t, v, e: Ease::Linear };
        let s = Param::Keys(Arc::new(vec![k(0.0, 1.0), k(100.0, 3.0)]));
        assert!((speed_integral(&s, 100.0) - 200.0).abs() < 0.05);
        assert!((speed_integral(&s, -10.0) + 10.0).abs() < 1e-9);
    }
}
