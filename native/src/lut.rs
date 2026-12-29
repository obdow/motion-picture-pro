//! Color tables (.cube files) and curves.
use crate::model::{CurvePts, Curves, Lut, uid};
use std::f64::consts::PI;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn to_base64(b: &[u8]) -> String {
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { LETTERS[(n >> (18 - i * 6)) as usize & 63] as char } else { '=' });
        }
    }
    o
}
pub fn from_base64(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut n, mut bits) = (Vec::with_capacity(s.len() / 4 * 3), 0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        n = n << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((n >> bits) as u8);
        }
    }
    Some(o)
}

impl Lut {
    /// Reads a .cube file.
    pub fn parse(text: &str, name: &str) -> Result<Lut, String> {
        const WRONG: &str = "This is not a valid .cube LUT";
        let (mut size, mut one) = (0usize, 0usize);
        let (mut min, mut max) = ([0f64; 3], [1f64; 3]);
        let mut v: Vec<f64> = vec![];
        for l in text.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split_whitespace().collect();
            let n = |i: usize| p.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(f64::NAN);
            match p[0] {
                "LUT_3D_SIZE" => size = n(1) as usize,
                "LUT_1D_SIZE" => one = n(1) as usize,
                "DOMAIN_MIN" => min = [n(1), n(2), n(3)],
                "DOMAIN_MAX" => max = [n(1), n(2), n(3)],
                "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => (min, max) = ([n(1); 3], [n(2); 3]),
                _ if l.starts_with(|c: char| "-+.".contains(c) || c.is_ascii_digit()) => v.extend([n(0), n(1), n(2)]),
                _ => {}
            }
            if v.len() > 129 * 129 * 129 * 3 {
                return Err(WRONG.into());
            }
        }
        if one > 1 && size == 0 {
            if v.len() < one * 3 {
                return Err(WRONG.into());
            }
            size = 33;
            let g = |c: usize, x: usize| {
                let q = x as f64 / 32.0 * (one - 1) as f64;
                let i = (q as usize).min(one - 2);
                let f = q - i as f64;
                v[i * 3 + c] * (1.0 - f) + v[(i + 1) * 3 + c] * f
            };
            let all = (0..33usize.pow(3)).flat_map(|i| [g(0, i % 33), g(1, i / 33 % 33), g(2, i / 1089)]).collect();
            v = all;
        }
        let ok = (2..=129).contains(&size) && v.len() >= size.pow(3) * 3 && v.iter().chain(&min).chain(&max).all(|x| x.is_finite());
        if !ok {
            return Err(WRONG.into());
        }
        // Stored in 16 bits, from -0.5 to 1.5.
        let raw = v[..size.pow(3) * 3]
            .iter()
            .flat_map(|x| (((x + 0.5) / 2.0).clamp(0.0, 1.0) * 65535.0).round().to_bits_16())
            .collect::<Vec<u8>>();
        let lower = name.to_lowercase();
        let name = if lower.ends_with(".cube") { &name[..name.len() - 5] } else { name };
        Ok(Lut { id: uid(), name: name.into(), size: size as u32, data: to_base64(&raw).into(), domain_min: min, domain_max: max })
    }
    pub fn values(&self) -> Option<Vec<[f32; 3]>> {
        let b = from_base64(&self.data)?;
        let v: Vec<f32> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0 * 2.0 - 0.5).collect();
        let v: Vec<[f32; 3]> = v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        (v.len() == (self.size as usize).pow(3)).then_some(v)
    }
}
trait Bits {
    fn to_bits_16(self) -> [u8; 2];
}
impl Bits for f64 {
    fn to_bits_16(self) -> [u8; 2] {
        (self as u16).to_le_bytes()
    }
}

/// A smooth line through points that never swings past them.
pub struct Curve {
    q: Vec<(f64, f64)>,
    m: Vec<f64>,
    flat: f64,
}
impl Curve {
    /// `flat` counts when there are no points. `wrap` is for hues, where both ends meet.
    pub fn new(p: &CurvePts, flat: f64, wrap: bool) -> Curve {
        let mut q = p.clone();
        q.sort_by(|a, b| a.0.total_cmp(&b.0));
        if wrap {
            q = [-1.0, 0.0, 1.0].iter().flat_map(|o| q.iter().map(move |a| (a.0 + o, a.1))).collect();
        }
        let n = q.len();
        if n < 2 {
            return Curve { q, m: vec![], flat };
        }
        let d: Vec<f64> = q.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-6)).collect();
        let mut m: Vec<f64> = (0..n)
            .map(|i| match i {
                0 => d[0],
                i if i == n - 1 => d[n - 2],
                i if d[i - 1] * d[i] <= 0.0 => 0.0,
                i => (d[i - 1] + d[i]) / 2.0,
            })
            .collect();
        for i in 0..n - 1 {
            if d[i] == 0.0 {
                (m[i], m[i + 1]) = (0.0, 0.0);
                continue;
            }
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                (m[i], m[i + 1]) = (t * a * d[i], t * b * d[i]);
            }
        }
        Curve { q, m, flat }
    }
    pub fn at(&self, x: f64) -> f64 {
        let (q, m) = (&self.q, &self.m);
        let n = q.len();
        match n {
            0 => return self.flat,
            1 => return q[0].1,
            _ if x <= q[0].0 => return q[0].1,
            _ if x >= q[n - 1].0 => return q[n - 1].1,
            _ => {}
        }
        let mut i = 0;
        while i < n - 2 && x > q[i + 1].0 {
            i += 1;
        }
        let h = q[i + 1].0 - q[i].0;
        let t = (x - q[i].0) / h;
        let (a, b) = (t * t, t * t * t);
        (2.0 * b - 3.0 * a + 1.0) * q[i].1 + (b - 2.0 * a + t) * h * m[i] + (3.0 * a - 2.0 * b) * q[i + 1].1 + (b - a) * h * m[i + 1]
    }
}
impl Curves {
    /// Whether the brightness or color curves do anything.
    pub fn any(&self) -> bool {
        [&self.m, &self.r, &self.g, &self.b].iter().any(|p| p[..] != [(0.0, 0.0), (1.0, 1.0)])
    }
    pub fn any_hue(&self) -> bool {
        [&self.hue_sat, &self.hue_hue, &self.lum_sat].iter().any(|p| !p.is_empty())
    }
    /// 256 columns, two rows, four numbers each: the curves, then those by hue and brightness.
    pub fn bake(&self) -> Vec<f32> {
        let mut o = vec![0f32; 256 * 2 * 4];
        let c = |p: &CurvePts| Curve::new(p, 0.0, false);
        let (m, f) = (c(&self.m), [c(&self.r), c(&self.g), c(&self.b)]);
        let (hs, hh, ls) =
            (Curve::new(&self.hue_sat, 0.5, true), Curve::new(&self.hue_hue, 0.5, true), Curve::new(&self.lum_sat, 0.5, false));
        for i in 0..256 {
            let x = i as f64 / 255.0;
            for k in 0..3 {
                o[i * 4 + k] = f[k].at(m.at(x).clamp(0.0, 1.0)) as f32;
            }
            o[i * 4 + 3] = 1.0;
            let j = (256 + i) * 4;
            o[j] = hs.at(x) as f32 * 2.0;
            o[j + 1] = ((hh.at(x) - 0.5) * PI) as f32;
            o[j + 2] = ls.at(x) as f32 * 2.0;
            o[j + 3] = 1.0;
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_cube_file_survives() {
        let mut t = String::from("TITLE \"x\"\nLUT_3D_SIZE 2\n# note\n");
        for i in 0..8 {
            t += &format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2);
        }
        let l = Lut::parse(&t, "Look.CUBE").unwrap();
        assert_eq!((l.name.as_str(), l.size), ("Look", 2));
        for (i, v) in l.values().unwrap().iter().enumerate() {
            let want = [i & 1, i >> 1 & 1, i >> 2].map(|x| x as f32);
            assert!(v.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4));
        }
        assert!(Lut::parse("LUT_3D_SIZE 3\n0 0 0", "x").is_err());
        assert!(Lut::parse("hello", "x").is_err());
        assert_eq!(Lut::parse("LUT_1D_SIZE 2\n0 0 0\n1 1 1", "x").unwrap().size, 33);
        for n in 0..5 {
            let b: Vec<u8> = (0..n).map(|x| x * 77 + 5).collect();
            assert_eq!(from_base64(&to_base64(&b)).unwrap(), b);
        }
    }
    #[test]
    fn curves_stay_between_their_points() {
        let c = Curve::new(&vec![(0.0, 0.0), (0.3, 0.7), (0.5, 0.7), (1.0, 1.0)], 0.0, false);
        let mut last = -1.0;
        for i in 0..=100 {
            let v = c.at(i as f64 / 100.0);
            assert!(v >= last - 1e-9 && v <= 1.0 + 1e-9);
            last = v;
        }
        assert!((c.at(0.3) - 0.7).abs() < 1e-9 && !Curves::default().any());
    }
}
