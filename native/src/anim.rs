//! Keyframes: which settings have them, how they are chosen, moved, copied and eased, curved paths, and ready-made movements.
use crate::looks;
use crate::model::*;
use std::sync::Arc;

// ---- settings that can move ----------------------------------------------------------
/// One setting of a clip that can have keyframes.
#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Spot {
    /// Number of a setting in `TF`.
    Tf(u8),
    Gain,
    Pan,
    Speed,
    /// A node of the grade, and the number of a setting in `GRADE`.
    Grade(Id, u8),
    Effect(Id, String),
    /// A mask, and the number of a setting in `MASK`.
    Mask(Id, u8),
    /// A sound effect and its setting.
    Sound(Id, String),
    /// A shape of a shape layer and its setting.
    Part(String, String),
}
/// Name, unit, and the smallest and largest value.
type About = (&'static str, &'static str, f64, f64);
const FAR: f64 = 1e6;
pub const TF: [About; 16] = [
    ("Position X", "px", -FAR, FAR),
    ("Position Y", "px", -FAR, FAR),
    ("Scale", "%", 0.0, FAR),
    ("Width", "%", 0.0, FAR),
    ("Height", "%", 0.0, FAR),
    ("Rotation", "°", -FAR, FAR),
    ("Tilt X", "°", -FAR, FAR),
    ("Tilt Y", "°", -FAR, FAR),
    ("Pivot X", "px", -FAR, FAR),
    ("Pivot Y", "px", -FAR, FAR),
    ("Opacity", "%", 0.0, 100.0),
    ("Crop left", "%", 0.0, 100.0),
    ("Crop top", "%", 0.0, 100.0),
    ("Crop right", "%", 0.0, 100.0),
    ("Crop bottom", "%", 0.0, 100.0),
    ("Round corners", "", 0.0, FAR),
];
pub const X: u8 = 0;
pub const Y: u8 = 1;
pub const SCALE: u8 = 2;
pub const ROTATION: u8 = 5;
pub const TILT_Y: u8 = 7;
pub const OPACITY: u8 = 10;
const GRADE: [About; 13] = [
    ("Exposure", "", -FAR, FAR),
    ("Contrast", "", -FAR, FAR),
    ("Pivot", "", 0.0, 1.0),
    ("Temperature", "", -FAR, FAR),
    ("Tint", "", -FAR, FAR),
    ("Saturation", "", 0.0, FAR),
    ("Vibrance", "", -FAR, FAR),
    ("Highlights", "", -FAR, FAR),
    ("Shadows", "", -FAR, FAR),
    ("Whites", "", -FAR, FAR),
    ("Blacks", "", -FAR, FAR),
    ("Hue", "°", -FAR, FAR),
    ("Strength", "%", 0.0, 100.0),
];
const MASK: [About; 9] = [
    ("Center X", "%", -FAR, FAR),
    ("Center Y", "%", -FAR, FAR),
    ("Width", "%", 0.0, FAR),
    ("Height", "%", 0.0, FAR),
    ("Rotation", "°", -FAR, FAR),
    ("Feather", "", 0.0, FAR),
    ("Opacity", "%", 0.0, 100.0),
    ("Expand", "", -FAR, FAR),
    ("Round corners", "%", 0.0, 100.0),
];
pub fn tf_mut(t: &mut Transform, i: u8) -> Option<&mut Param> {
    Some(match i {
        0 => &mut t.x,
        1 => &mut t.y,
        2 => &mut t.scale,
        3 => &mut t.scale_x,
        4 => &mut t.scale_y,
        5 => &mut t.rotation,
        6 => &mut t.tilt_x,
        7 => &mut t.tilt_y,
        8 => &mut t.anchor_x,
        9 => &mut t.anchor_y,
        10 => &mut t.opacity,
        11 => &mut t.crop_l,
        12 => &mut t.crop_t,
        13 => &mut t.crop_r,
        14 => &mut t.crop_b,
        15 => &mut t.radius,
        _ => return None,
    })
}
impl Spot {
    pub fn get<'a>(&self, c: &'a Clip) -> Option<&'a Param> {
        let t = &c.tf;
        Some(match self {
            Spot::Tf(15) => &t.radius,
            Spot::Tf(i) => c.tf_params().get(*i as usize).copied()?,
            Spot::Gain => &c.audio.gain,
            Spot::Pan => &c.audio.pan,
            Spot::Speed => &c.speed,
            Spot::Grade(n, i) => c.grade.as_ref()?.node(n)?.params().get(*i as usize).copied()?,
            Spot::Effect(id, k) => match c.effects.iter().find(|e| e.id == *id)?.params.get(k)? {
                Value::P(p) => p,
                _ => return None,
            },
            Spot::Sound(id, k) => c.audio.fx.iter().find(|f| f.id == *id)?.params.get(k)?,
            Spot::Part(id, k) => c.vector.as_ref()?.part(id)?.get(k)?,
            Spot::Mask(id, i) => {
                let m = c.masks.iter().find(|m| m.id == *id)?;
                match i {
                    7 => m.expand.as_ref()?,
                    8 => m.radius.as_ref()?,
                    _ => *[&m.x, &m.y, &m.w, &m.h, &m.rotation, &m.feather, &m.opacity].get(*i as usize)?,
                }
            }
        })
    }
    pub fn get_mut<'a>(&self, c: &'a mut Clip) -> Option<&'a mut Param> {
        Some(match self {
            Spot::Tf(i) => tf_mut(&mut c.tf, *i)?,
            Spot::Gain => &mut c.audio.gain,
            Spot::Pan => &mut c.audio.pan,
            Spot::Speed => &mut c.speed,
            Spot::Grade(n, i) => Arc::make_mut(c.grade.as_mut()?).node_mut(n)?.params_mut().into_iter().nth(*i as usize)?,
            Spot::Effect(id, k) => match c.effects.iter_mut().find(|e| e.id == *id)?.params.get_mut(k)? {
                Value::P(p) => p,
                _ => return None,
            },
            Spot::Sound(id, k) => c.audio.fx.iter_mut().find(|f| f.id == *id)?.params.get_mut(k)?,
            Spot::Part(id, k) => Arc::make_mut(c.vector.as_mut()?).part_mut(id)?.get_mut(k)?,
            Spot::Mask(id, i) => {
                let m = c.masks.iter_mut().find(|m| m.id == *id)?;
                match i {
                    7 => m.expand.as_mut()?,
                    8 => m.radius.as_mut()?,
                    _ => [&mut m.x, &mut m.y, &mut m.w, &mut m.h, &mut m.rotation, &mut m.feather, &mut m.opacity]
                        .into_iter()
                        .nth(*i as usize)?,
                }
            }
        })
    }
    fn about(&self, c: &Clip) -> (String, String, f64, f64) {
        let of = |w: &str, a: About| (format!("{w}{}", a.0), a.1.to_string(), a.2, a.3);
        match self {
            Spot::Tf(i) => of("", TF[*i as usize]),
            Spot::Gain => ("Volume".into(), "dB".into(), -96.0, 12.0),
            Spot::Pan => ("Pan".into(), String::new(), -100.0, 100.0),
            Spot::Speed => ("Speed".into(), "×".into(), 0.05, 20.0),
            Spot::Grade(n, i) => {
                // With several nodes, their names tell the settings apart.
                let name = c.grade.as_ref().filter(|g| g.nodes.len() > 1).and_then(|g| Some(g.title(g.node(n)?)));
                of(&format!("{}: ", name.as_deref().unwrap_or("Grade")), GRADE[*i as usize])
            }
            Spot::Sound(id, k) => {
                let Some(f) = c.audio.fx.iter().find(|f| f.id == *id) else { return (k.clone(), String::new(), -FAR, FAR) };
                if let Some(p) = &f.plug {
                    return (format!("{}: {}", p.name, p.names.get(k).unwrap_or(k)), String::new(), 0.0, 1.0);
                }
                match looks::audio_fx(&f.kind).and_then(|d| Some((d, d.params.iter().find(|p| p.k == *k)?))) {
                    Some((d, p)) => (format!("{}: {}", d.name, p.label), p.unit.clone(), p.min, p.max),
                    None => (k.clone(), String::new(), -FAR, FAR),
                }
            }
            Spot::Mask(_, i) => of("Mask: ", MASK[*i as usize]),
            Spot::Part(id, k) => {
                let Some(s) = crate::vector::setting(k) else { return (k.clone(), String::new(), -FAR, FAR) };
                // With several shapes, their names tell the settings apart.
                let v = c.vector.as_ref().filter(|v| v.parts.len() > 1).and_then(|v| v.part(id));
                (v.map_or(s.label.into(), |p| format!("{}: {}", p.name, s.label)), s.unit.into(), s.min, s.max)
            }
            Spot::Effect(id, k) => {
                let e = c.effects.iter().find(|e| e.id == *id).and_then(|e| looks::effect(&e.kind));
                match e.and_then(|e| Some((e, e.param(k)?))) {
                    Some((e, p)) => {
                        (format!("{}: {}", e.name, p.label), p.unit.clone(), p.min.min(p.min * 10.0), (p.max * 10.0).max(p.max))
                    }
                    None => (k.clone(), String::new(), -FAR, FAR),
                }
            }
        }
    }
    pub fn name(&self, c: &Clip) -> String {
        self.about(c).0
    }
    pub fn unit(&self, c: &Clip) -> String {
        self.about(c).1
    }
    /// The smallest and the largest value.
    pub fn limits(&self, c: &Clip) -> (f64, f64) {
        let a = self.about(c);
        (a.2, a.3)
    }
    /// The value at a frame. The two positions depend on each other when their path is curved.
    pub fn value(&self, c: &Clip, f: f64) -> f64 {
        match self {
            Spot::Tf(i @ (X | Y)) => c.tf.pos(f)[*i as usize],
            _ => self.get(c).map_or(0.0, |p| p.at(f)),
        }
    }
    /// Finds the setting that a function of the interface points to.
    pub fn of(c: &Clip, f: &dyn Fn(&mut Clip) -> Option<&mut Param>) -> Option<Spot> {
        let mut c = c.clone();
        let p: *const Param = f(&mut c)?;
        every(&c).into_iter().find(|s| s.get(&c).is_some_and(|q| std::ptr::eq(q, p)))
    }
}
/// Every setting of a clip that could have keyframes.
pub fn all(c: &Clip) -> Vec<Spot> {
    let mut l: Vec<Spot> = (0..TF.len() as u8).map(Spot::Tf).collect();
    for p in c.vector.iter().flat_map(|v| &v.parts) {
        l.extend(crate::vector::SETTINGS.iter().filter(|s| p.uses(s.k)).map(|s| Spot::Part(p.id.clone(), s.k.into())));
    }
    for e in &c.effects {
        l.extend(e.params.iter().filter(|p| matches!(p.1, Value::P(_))).map(|p| Spot::Effect(e.id.clone(), p.0.clone())));
    }
    for m in &c.masks {
        l.extend((0..MASK.len() as u8).map(|i| Spot::Mask(m.id.clone(), i)));
    }
    for n in c.grade.iter().flat_map(|g| &g.nodes).filter(|n| !n.kind.joins()) {
        l.extend((0..GRADE.len() as u8).map(|i| Spot::Grade(n.id.clone(), i)));
    }
    l.extend([Spot::Gain, Spot::Pan, Spot::Speed]);
    for f in &c.audio.fx {
        l.extend(f.params.keys().map(|k| Spot::Sound(f.id.clone(), k.clone())));
    }
    l
}
/// The same with the settings of shapes that are of no use at the moment.
fn every(c: &Clip) -> Vec<Spot> {
    let parts = c.vector.iter().flat_map(|v| &v.parts);
    all(c).into_iter().chain(parts.flat_map(|p| p.set.keys().map(|k| Spot::Part(p.id.clone(), k.clone())))).collect()
}
/// The settings that have keyframes, in the order of the panels.
pub fn moving(c: &Clip) -> Vec<Spot> {
    all(c).into_iter().filter(|s| s.get(c).is_some_and(|p| p.animated())).collect()
}

// ---- keyframes -----------------------------------------------------------------------
/// One chosen keyframe.
#[derive(Clone, PartialEq, Debug)]
pub struct Dot {
    pub clip: Id,
    pub spot: Spot,
    pub t: f64,
}
pub fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}
impl Param {
    /// Adds a keyframe, or removes the one that is there. The last one leaves its value.
    pub fn toggle_key(&mut self, t: f64) {
        match self {
            Param::Num(v) => *self = Param::Keys(Arc::new(vec![Key { t, v: *v, e: Ease::Ease, s: None }])),
            Param::Keys(k) => match k.iter().position(|k| same(k.t, t)) {
                Some(i) if k.len() == 1 => *self = Param::Num(k[i].v),
                Some(i) => _ = Arc::make_mut(k).remove(i),
                None => {
                    let v = self.at(t);
                    self.set_key(t, v, Ease::Ease);
                }
            },
        }
    }
    /// Writes a list of keyframes. An empty one leaves the number `or`.
    pub fn set_keys(&mut self, mut l: Vec<Key>, or: f64) {
        l.sort_by(|a, b| a.t.total_cmp(&b.t));
        l.dedup_by(|a, b| same(a.t, b.t));
        *self = if l.is_empty() { Param::Num(or) } else { Param::Keys(Arc::new(l)) };
    }
    /// Moves the chosen keyframes, or copies of them. Others that are in the way disappear.
    pub fn move_keys(&mut self, chosen: &[f64], dt: f64, change: impl Fn(f64) -> f64, copy: bool) {
        let k = self.keys().to_vec();
        let (hit, rest): (Vec<Key>, Vec<Key>) = k.iter().partition(|k| chosen.iter().any(|t| same(*t, k.t)));
        if hit.is_empty() {
            return;
        }
        let new: Vec<Key> = hit.iter().map(|k| Key { t: k.t + dt, v: change(k.v), ..*k }).collect();
        let mut l: Vec<Key> = if copy { k.clone() } else { rest };
        l.retain(|k| !new.iter().any(|n| same(n.t, k.t)));
        l.extend(new);
        self.set_keys(l, 0.0);
    }
    /// Adds a keyframe that changes nothing: the curve it lies on is divided.
    pub fn split_key(&mut self, t: f64) {
        let mut k = self.keys().to_vec();
        if k.iter().any(|k| same(k.t, t)) {
            return;
        }
        let v = self.at(t);
        let i = k.partition_point(|k| k.t < t);
        let mut new = Key { t, v, e: Ease::Ease, s: None };
        if i > 0 && i < k.len() {
            let (l, r) = divide(k[i - 1].e, (t - k[i - 1].t) / (k[i].t - k[i - 1].t));
            (k[i - 1].e, new.e) = (l, r);
        }
        k.insert(i, new);
        self.set_keys(k, v);
    }
    pub fn remove_keys(&mut self, chosen: &[f64]) {
        let Some(first) = self.keys().first().copied() else { return };
        let l = self.keys().iter().filter(|k| !chosen.iter().any(|t| same(*t, k.t))).copied().collect();
        // The value that was last seen stays.
        let v = self.keys().iter().rfind(|k| chosen.iter().any(|t| same(*t, k.t))).unwrap_or(&first).v;
        self.set_keys(l, v);
    }
}

/// Goes through chosen keyframes, setting by setting. Picture and sound that belong together share their speed.
pub fn each_spot(s: &mut Sequence, dots: &[Dot], mut f: impl FnMut(&mut Clip, &Spot, &[f64])) {
    let mut l: Vec<(Id, Spot, Vec<f64>)> = vec![];
    for d in dots {
        match l.iter_mut().find(|x| x.0 == d.clip && x.1 == d.spot) {
            Some(x) => x.2.push(d.t),
            None => l.push((d.clip.clone(), d.spot.clone(), vec![d.t])),
        }
    }
    for (id, spot, times) in l {
        let ids = if spot == Spot::Speed { crate::ops::linked(s, &[id].into()) } else { [id].into() };
        for id in ids {
            if s.find(&id).is_some_and(|x| !s.tracks[x.0].locked)
                && let Some(c) = s.clip_mut(&id)
            {
                f(c, &spot, &times);
            }
        }
    }
}
/// Sets how the movement passes the chosen keyframes.
pub fn ease_keys(c: &mut Clip, s: &Spot, times: &[f64], w: Way) {
    let Some(p) = s.get_mut(c).filter(|p| p.animated()) else { return };
    let mut l = p.keys().to_vec();
    for i in 0..l.len() {
        if times.iter().any(|t| same(*t, l[i].t)) {
            set_way(&mut l, i, w);
        }
    }
    p.set_keys(l, 0.0);
    share_ease(c, s);
}
/// On a curved path both positions move along together, so they also share the way they start and stop.
pub fn share_ease(c: &mut Clip, s: &Spot) {
    let (from, to) = match s {
        Spot::Tf(X) => (c.tf.x.keys().to_vec(), &mut c.tf.y),
        Spot::Tf(Y) => (c.tf.y.keys().to_vec(), &mut c.tf.x),
        _ => return,
    };
    to.map_keys(|k| {
        if let Some(i) = from.iter().position(|q| same(q.t, k.t))
            && (from[i].s.is_some_and(|s| s[1] != 0.0)
                || k.s.is_some_and(|s| s[1] != 0.0)
                || from.get(i + 1).is_some_and(|n| n.s.is_some_and(|s| s[0] != 0.0)))
        {
            k.e = from[i].e;
        }
    });
}

// ---- how a movement starts and ends ----------------------------------------------------
/// What happens at a keyframe, on both of its sides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Linear,
    /// Slows down into the keyframe and starts slowly from it.
    Ease,
    In,
    Out,
    /// Stays until the next keyframe, then jumps.
    Hold,
}
const THIRD: f64 = 1.0 / 3.0;
/// The curve between two keyframes. The handles of a straight line are put where they can be seen.
pub fn bezier(e: Ease) -> [f64; 4] {
    match e {
        Ease::Linear | Ease::Hold => [THIRD, THIRD, 2.0 * THIRD, 2.0 * THIRD],
        Ease::Ease => [0.42, 0.0, 0.58, 1.0],
        Ease::In => [0.42, 0.0, 1.0, 1.0],
        Ease::Out => [0.0, 0.0, 0.58, 1.0],
        Ease::Curve(b) => b,
    }
}
fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-3)
}
pub fn ease_of(b: [f64; 4]) -> Ease {
    if near(b, bezier(Ease::Linear)) {
        Ease::Linear
    } else if near(b, bezier(Ease::Ease)) {
        Ease::Ease
    } else {
        Ease::Curve(b)
    }
}
/// The two halves of a movement that is divided at the share u of its time.
fn divide(e: Ease, u: f64) -> (Ease, Ease) {
    if matches!(e, Ease::Linear | Ease::Hold) || u <= 0.0 || u >= 1.0 {
        return (e, e);
    }
    let [x1, y1, x2, y2] = bezier(e);
    let p = [[0.0, 0.0], [x1, y1], [x2, y2], [1.0, 1.0]];
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let t = (lo + hi) / 2.0;
        if on_curve(&p, t)[0] < u { lo = t } else { hi = t }
    }
    let [a, b] = halves(&p, lo);
    let part = |p: [P2; 4]| {
        let (o, d) = (p[0], sub(p[3], p[0]));
        if d[0].abs() < 1e-6 || d[1].abs() < 1e-6 {
            return Ease::Linear;
        }
        let q = |i: usize| [(p[i][0] - o[0]) / d[0], (p[i][1] - o[1]) / d[1]];
        ease_of([q(1)[0].clamp(0.0, 1.0), q(1)[1], q(2)[0].clamp(0.0, 1.0), q(2)[1]])
    };
    (part(a), part(b))
}
/// A curve divided at t.
fn halves(p: &[P2; 4], t: f64) -> [[P2; 4]; 2] {
    let mix = |a: P2, b: P2| add(a, mul(sub(b, a), t));
    let (a, b, c) = (mix(p[0], p[1]), mix(p[1], p[2]), mix(p[2], p[3]));
    let (d, e) = (mix(a, b), mix(b, c));
    let m = mix(d, e);
    [[p[0], a, d, m], [m, e, c, p[3]]]
}
/// The same movement backwards.
fn back(e: Ease) -> Ease {
    match e {
        Ease::Linear | Ease::Hold | Ease::Ease => e,
        Ease::In => Ease::Out,
        Ease::Out => Ease::In,
        Ease::Curve([a, b, c, d]) => Ease::Curve([1.0 - c, 1.0 - d, 1.0 - a, 1.0 - b]),
    }
}
/// Sets how the movement passes keyframe i.
pub fn set_way(k: &mut [Key], i: usize, w: Way) {
    if i >= k.len() {
        return;
    }
    if w == Way::Hold {
        k[i].e = Ease::Hold;
        return;
    }
    if w != Way::In {
        let mut b = bezier(k[i].e);
        (b[0], b[1]) = if w == Way::Linear { (THIRD, THIRD) } else { (0.42, 0.0) };
        k[i].e = ease_of(b);
    }
    if w != Way::Out && i > 0 && k[i - 1].e != Ease::Hold {
        let mut b = bezier(k[i - 1].e);
        (b[2], b[3]) = if w == Way::Linear { (2.0 * THIRD, 2.0 * THIRD) } else { (0.58, 1.0) };
        k[i - 1].e = ease_of(b);
    }
}
/// How the movement passes keyframe i. Nothing when its handles were moved by hand.
pub fn way(k: &[Key], i: usize) -> Option<Way> {
    let at = k.get(i)?;
    if at.e == Ease::Hold && i + 1 < k.len() {
        return Some(Way::Hold);
    }
    let side = |x: f64, y: f64| {
        if y.abs() < 1e-3 && (x < 1e-3 || (x - 0.42).abs() < 0.02) {
            // A curve that begins in its corner has no slow part.
            Some(x > 1e-3)
        } else if (x - y).abs() < 1e-3 {
            Some(false)
        } else {
            None
        }
    };
    let out = (i + 1 < k.len()).then(|| bezier(at.e)).map(|b| side(b[0], b[1]));
    let into = i.checked_sub(1).map(|j| k[j].e).filter(|e| *e != Ease::Hold).map(bezier).map(|b| side(1.0 - b[2], 1.0 - b[3]));
    Some(match (into, out) {
        (None, None) => Way::Linear,
        (Some(a), None) => {
            if a? {
                Way::Ease
            } else {
                Way::Linear
            }
        }
        (None, Some(b)) => {
            if b? {
                Way::Ease
            } else {
                Way::Linear
            }
        }
        (Some(a), Some(b)) => match (a?, b?) {
            (true, true) => Way::Ease,
            (true, false) => Way::In,
            (false, true) => Way::Out,
            _ => Way::Linear,
        },
    })
}

/// How fast a value changes at time t, per frame. At a keyframe, `after` tells which side is meant.
pub fn rate(k: &[Key], t: f64, after: bool) -> f64 {
    let i = if after { k.partition_point(|x| x.t <= t) } else { k.partition_point(|x| x.t < t) };
    let Some((a, b)) = i.checked_sub(1).and_then(|j| Some((&k[j], k.get(i)?))) else { return 0.0 };
    if a.e == Ease::Hold {
        return 0.0;
    }
    let n = b.t - a.t;
    let (u0, u1) = (((t - a.t) / n - 0.002).max(0.0), ((t - a.t) / n + 0.002).min(1.0));
    (b.v - a.v) * (crate::time::ease_at(a.e, u1) - crate::time::ease_at(a.e, u0)) / ((u1 - u0) * n)
}
/// Changes how fast the value is at keyframe i on one side. Its handle keeps its length in time.
pub fn set_rate(k: &mut [Key], i: usize, after: bool, x: Option<f64>, rate: f64) {
    let Some(j) = (if after { Some(i) } else { i.checked_sub(1) }).filter(|j| j + 1 < k.len() && k[*j].e != Ease::Hold) else { return };
    let (n, d) = (k[j + 1].t - k[j].t, k[j + 1].v - k[j].v);
    let mut b = bezier(k[j].e);
    let s = if d == 0.0 { 0.0 } else { rate * n / d };
    if after {
        b[0] = x.unwrap_or(b[0]).clamp(0.02, 1.0);
        b[1] = (s * b[0]).clamp(-3.0, 4.0);
    } else {
        b[2] = x.unwrap_or(b[2]).clamp(0.0, 0.98);
        b[3] = 1.0 - (s * (1.0 - b[2])).clamp(-3.0, 4.0);
    }
    k[j].e = ease_of(b);
}

// ---- copying ---------------------------------------------------------------------------
/// Keyframes of one setting. Their times count from the first one that was copied.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Copied {
    spot: Spot,
    /// The effect or mask that it belongs to, to find a similar one in another clip.
    kind: String,
    keys: Vec<Key>,
}
fn kind_of(s: &Spot, c: &Clip) -> String {
    match s {
        Spot::Effect(id, _) => c.effects.iter().find(|e| e.id == *id).map_or(String::new(), |e| e.kind.clone()),
        _ => String::new(),
    }
}
/// Copies keyframes of one clip. The speed is not copied, because it changes the length.
pub fn copy_keys(c: &Clip, dots: &[Dot]) -> Vec<Copied> {
    let own: Vec<&Dot> = dots.iter().filter(|d| d.clip == c.id && d.spot != Spot::Speed).collect();
    let Some(first) = own.iter().map(|d| d.t).reduce(f64::min) else { return vec![] };
    let mut out: Vec<Copied> = vec![];
    for s in moving(c) {
        let of = |k: &&Key| own.iter().any(|d| d.spot == s && same(d.t, k.t));
        let keys: Vec<Key> = s.get(c).into_iter().flat_map(|p| p.keys()).filter(of).map(|k| Key { t: k.t - first, ..*k }).collect();
        if !keys.is_empty() {
            out.push(Copied { kind: kind_of(&s, c), spot: s, keys });
        }
    }
    out
}
/// Puts copied keyframes at frame `at` of a clip, into the same settings.
pub fn paste_keys(c: &mut Clip, l: &[Copied], at: f64) -> Vec<Dot> {
    let mut out = vec![];
    for q in l {
        let s = match &q.spot {
            Spot::Effect(id, k) => {
                let e = c.effects.iter().find(|e| e.id == *id).or_else(|| c.effects.iter().find(|e| e.kind == q.kind));
                e.map(|e| Spot::Effect(e.id.clone(), k.clone()))
            }
            Spot::Mask(id, i) => c.masks.iter().find(|m| m.id == *id).or(c.masks.first()).map(|m| Spot::Mask(m.id.clone(), *i)),
            s => Some(s.clone()),
        };
        let Some(s) = s else { continue };
        let id = c.id.clone();
        let Some(p) = s.get_mut(c) else { continue };
        let new: Vec<Key> = q.keys.iter().map(|k| Key { t: (k.t + at).round(), ..*k }).collect();
        let mut keys = p.keys().to_vec();
        keys.retain(|k| !new.iter().any(|n| same(n.t, k.t)));
        out.extend(new.iter().map(|k| Dot { clip: id.clone(), spot: s.clone(), t: k.t }));
        keys.extend(new);
        p.set_keys(keys, 0.0);
    }
    out
}

// ---- the path of a clip ------------------------------------------------------------------
type P2 = [f64; 2];
fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P2) -> P2 {
    let l = len(a);
    if l > 1e-9 { mul(a, 1.0 / l) } else { [0.0, 0.0] }
}
fn on_curve(p: &[P2; 4], t: f64) -> P2 {
    let m = 1.0 - t;
    let k = [m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t];
    (0..4).fold([0.0, 0.0], |s, i| add(s, mul(p[i], k[i])))
}
/// The point after a share of the way, so that the clip moves evenly however the handles are.
fn along(p: &[P2; 4], share: f64) -> P2 {
    const N: usize = 40;
    let l: Vec<P2> = (0..=N).map(|i| on_curve(p, i as f64 / N as f64)).collect();
    let whole: f64 = l.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
    // Movements that go too far leave in a straight line.
    if share < 0.0 {
        return add(l[0], mul(unit(sub(l[1], l[0])), whole * share));
    }
    if share > 1.0 {
        return add(l[N], mul(unit(sub(l[N], l[N - 1])), whole * (share - 1.0)));
    }
    let mut left = whole * share;
    for w in l.windows(2) {
        let d = len(sub(w[1], w[0]));
        if left <= d && d > 0.0 {
            return add(w[0], mul(sub(w[1], w[0]), left / d));
        }
        left -= d;
    }
    l[N]
}
impl Transform {
    /// Where the clip is. Follows a curve between two keyframes that both positions share, when it has handles.
    pub fn pos(&self, f: f64) -> P2 {
        let (kx, ky) = (self.x.keys(), self.y.keys());
        let i = kx.partition_point(|k| k.t <= f);
        let j = ky.partition_point(|k| k.t <= f);
        if i > 0 && j > 0 && i < kx.len() && j < ky.len() {
            let (a, b, c, d) = (&kx[i - 1], &kx[i], &ky[j - 1], &ky[j]);
            let h = |k: &Key, side: usize| k.s.map_or(0.0, |s| s[side]);
            let (o, n) = ([h(a, 1), h(c, 1)], [h(b, 0), h(d, 0)]);
            if (o != [0.0, 0.0] || n != [0.0, 0.0]) && a.t == c.t && b.t == d.t {
                let (p, q) = ([a.v, c.v], [b.v, d.v]);
                let p = [p, add(p, o), add(q, n), q];
                let u = (f - a.t) / (b.t - a.t);
                let (ux, uy) = (crate::time::ease_at(a.e, u), crate::time::ease_at(c.e, u));
                let at = along(&p, ux);
                return if a.e == c.e { at } else { [at[0], along(&p, uy)[1]] };
            }
        }
        [self.x.at(f), self.y.at(f)]
    }
    /// The times of all points of the path.
    pub fn stops(&self) -> Vec<f64> {
        let mut l: Vec<f64> = self.x.keys().iter().chain(self.y.keys()).map(|k| k.t).collect();
        l.sort_by(f64::total_cmp);
        l.dedup_by(|a, b| same(*a, *b));
        l
    }
    /// Gives both positions keyframes at the same times, which a curved path needs.
    pub fn pair(&mut self) {
        let l = self.stops();
        let at: Vec<P2> = l.iter().map(|t| self.pos(*t)).collect();
        for (i, p) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            let old = p.clone();
            for (t, v) in l.iter().zip(&at) {
                match old.keys().iter().find(|k| same(k.t, *t)) {
                    Some(_) => {}
                    None => p.set_key(*t, v[i], old.keys().iter().rfind(|k| k.t < *t).map_or(Ease::Ease, |k| k.e)),
                }
            }
            p.map_keys(|k| k.t = l.iter().copied().find(|t| same(*t, k.t)).unwrap_or(k.t));
        }
    }
    /// The handles of the point at t: before and after, from the point.
    pub fn handles(&self, t: f64) -> [P2; 2] {
        let of = |p: &Param, i: usize| p.keys().iter().find(|k| same(k.t, t)).and_then(|k| k.s).map_or(0.0, |s| s[i]);
        [[of(&self.x, 0), of(&self.y, 0)], [of(&self.x, 1), of(&self.y, 1)]]
    }
    pub fn set_handles(&mut self, t: f64, h: Option<[P2; 2]>) {
        if h.is_some() {
            self.pair();
        }
        for (i, p) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            p.map_keys(|k| {
                if same(k.t, t) {
                    k.s = h.map(|h| [h[0][i], h[1][i]]);
                }
            });
        }
    }
    /// Adds a point to the path without changing it.
    pub fn add_stop(&mut self, t: f64) {
        self.pair();
        let l = self.stops();
        let i = l.partition_point(|x| *x < t);
        if l.iter().any(|x| same(*x, t)) || i == 0 || i == l.len() {
            let p = self.pos(t);
            (0..2).for_each(|i| [&mut self.x, &mut self.y][i].put(t, p[i]));
            return;
        }
        let (a, b) = (l[i - 1], l[i]);
        let v = |s: &Self, t: f64| [s.x.at(t), s.y.at(t)];
        let (p, q, ha, hb) = (v(self, a), v(self, b), self.handles(a), self.handles(b));
        let c = [p, add(p, ha[1]), add(q, hb[0]), q];
        let at = self.pos(t);
        let bent = ha[1] != [0.0; 2] || hb[0] != [0.0; 2];
        self.x.split_key(t);
        self.y.split_key(t);
        if !bent {
            return;
        }
        let far = |u: f64| len(sub(on_curve(&c, u), at));
        let u = (1..200).map(|i| i as f64 / 200.0).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
        let [l, r] = halves(&c, u);
        for (i, p) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            p.map_keys(|k| {
                let s = k.s.unwrap_or_default();
                if same(k.t, a) {
                    k.s = Some([s[0], l[1][i] - l[0][i]]);
                } else if same(k.t, b) {
                    k.s = Some([r[2][i] - r[3][i], s[1]]);
                } else if same(k.t, t) {
                    (k.v, k.s) = (at[i], Some([l[2][i] - l[3][i], r[1][i] - r[0][i]]));
                }
            });
        }
    }
    /// Moves the point at t. Its handles come along.
    pub fn move_stop(&mut self, t: f64, to: P2) {
        self.pair();
        for (i, p) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            p.map_keys(|k| k.v = if same(k.t, t) { to[i] } else { k.v });
        }
    }
    /// Bends the path softly through the point at t.
    pub fn smooth(&mut self, t: f64) {
        let l = self.stops();
        let Some(i) = l.iter().position(|x| same(*x, t)) else { return };
        let p: Vec<P2> = l.iter().map(|t| [self.x.at(*t), self.y.at(*t)]).collect();
        let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(p.len() - 1)]);
        let d = unit(sub(b, a));
        let (l0, l1) = (len(sub(p[i], a)) * THIRD, len(sub(b, p[i])) * THIRD);
        self.set_handles(t, Some([mul(d, -l0), mul(d, l1)]));
    }
    /// Lets the clip move along a line that was drawn by hand, evenly from frame t0 to t1.
    pub fn draw_path(&mut self, line: &[P2], t0: f64, t1: f64, error: f64) {
        let l = fit(line, error);
        if l.is_empty() || t1 - t0 < 1.0 {
            return;
        }
        let long = |p: &[P2; 4]| (0..24).map(|i| len(sub(on_curve(p, (i + 1) as f64 / 24.0), on_curve(p, i as f64 / 24.0)))).sum::<f64>();
        let whole: f64 = l.iter().map(long).sum::<f64>().max(1e-9);
        // Position, handle before and handle after, by frame.
        let mut stops: Vec<(f64, P2, P2, P2)> = vec![(t0, l[0][0], [0.0; 2], sub(l[0][1], l[0][0]))];
        let mut gone = 0.0;
        for (i, p) in l.iter().enumerate() {
            gone += long(p);
            let after = l.get(i + 1).map_or([0.0; 2], |n| sub(n[1], n[0]));
            let t = if i + 1 == l.len() { t1 } else { (t0 + (t1 - t0) * gone / whole).round() };
            stops.push((t, p[3], sub(p[2], p[3]), after));
        }
        let last = stops.len() - 1;
        let mut before = f64::MIN;
        let mut i = 0;
        stops.retain(|s| {
            i += 1;
            let ok = i - 1 == last || (s.0 > before + 0.5 && s.0 < t1 - 0.5);
            before = if ok { s.0 } else { before };
            ok
        });
        for (i, p) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            let mut keys: Vec<Key> = p.keys().iter().filter(|k| k.t < t0 - 0.5 || k.t > t1 + 0.5).copied().collect();
            let round = |v: f64| (v * 10.0).round() / 10.0;
            keys.extend(stops.iter().map(|s| Key { t: s.0, v: round(s.1[i]), e: Ease::Linear, s: Some([round(s.2[i]), round(s.3[i])]) }));
            p.set_keys(keys, 0.0);
        }
    }
}
/// Curves that stay close to a drawn line (after Schneider, "An algorithm for automatically fitting digitized curves").
fn fit(line: &[P2], error: f64) -> Vec<[P2; 4]> {
    let mut l: Vec<P2> = vec![];
    for p in line {
        if l.last().is_none_or(|q| len(sub(*p, *q)) > error * 0.4) {
            l.push(*p);
        }
    }
    if let Some(p) = line.last().filter(|_| l.len() > 1) {
        *l.last_mut().unwrap() = *p;
    }
    if l.len() < 2 {
        return vec![];
    }
    // The hand shakes a little.
    let soft: Vec<P2> = (0..l.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(l.len() - 1));
            if i == 0 || i + 1 == l.len() { l[i] } else { mul(add(add(l[a], l[b]), mul(l[i], 2.0)), 0.25) }
        })
        .collect();
    let mut out = vec![];
    let n = soft.len();
    fit_part(&soft, unit(sub(soft[1.min(n - 1)], soft[0])), unit(sub(soft[n.saturating_sub(2)], soft[n - 1])), error, &mut out);
    out
}
fn fit_part(l: &[P2], t0: P2, t1: P2, error: f64, out: &mut Vec<[P2; 4]>) {
    let (a, z) = (l[0], l[l.len() - 1]);
    let far = len(sub(z, a)) * THIRD;
    if l.len() < 3 {
        return out.push([a, add(a, mul(t0, far)), add(z, mul(t1, far)), z]);
    }
    let mut u = vec![0.0];
    l.windows(2).for_each(|w| u.push(u[u.len() - 1] + len(sub(w[1], w[0]))));
    let whole = u[u.len() - 1].max(1e-9);
    u.iter_mut().for_each(|v| *v /= whole);
    let mut worst = (f64::MAX, l.len() / 2);
    let mut best = [a, a, z, z];
    for _ in 0..5 {
        // Finds the lengths of both handles that miss the points least.
        let (mut c, mut x) = ([[0.0; 2]; 2], [0.0; 2]);
        for (p, t) in l.iter().zip(&u) {
            let m = 1.0 - t;
            let (b1, b2) = (3.0 * m * m * t, 3.0 * m * t * t);
            let q = [mul(t0, b1), mul(t1, b2)];
            let ends = add(mul(a, m * m * m + b1), mul(z, t * t * t + b2));
            let d = sub(*p, ends);
            for i in 0..2 {
                x[i] += dot(q[i], d);
                for j in 0..2 {
                    c[i][j] += dot(q[i], q[j]);
                }
            }
        }
        let det = c[0][0] * c[1][1] - c[0][1] * c[1][0];
        let (mut ha, mut hb) = (far, far);
        if det.abs() > 1e-12 {
            (ha, hb) = ((x[0] * c[1][1] - x[1] * c[0][1]) / det, (c[0][0] * x[1] - c[1][0] * x[0]) / det);
        }
        if ha < far * 0.05 || hb < far * 0.05 || ha > whole * 2.0 || hb > whole * 2.0 {
            (ha, hb) = (far, far);
        }
        let p = [a, add(a, mul(t0, ha)), add(z, mul(t1, hb)), z];
        let miss = l
            .iter()
            .zip(&u)
            .enumerate()
            .map(|(i, (q, t))| (len(sub(*q, on_curve(&p, *t))), i))
            .fold((0.0, l.len() / 2), |m, x| if x.0 > m.0 { x } else { m });
        if miss.0 < worst.0 {
            (worst, best) = (miss, p);
        }
        if worst.0 < error {
            break;
        }
        // The nearest place on the curve for every point.
        for (q, t) in l.iter().zip(&mut u) {
            let d = |t: f64| len(sub(*q, on_curve(&p, t)));
            let s = 0.02;
            let (x, y, z) = (d((*t - s).max(0.0)), d(*t), d((*t + s).min(1.0)));
            *t = if x < y {
                (*t - s).max(0.0)
            } else if z < y {
                (*t + s).min(1.0)
            } else {
                *t
            };
        }
        (u[0], u[l.len() - 1]) = (0.0, 1.0);
    }
    if worst.0 < error {
        return out.push(best);
    }
    let m = worst.1.clamp(1, l.len() - 2);
    let t = unit(sub(l[m - 1], l[m + 1]));
    fit_part(&l[..=m], t0, t, error, out);
    fit_part(&l[m..], mul(t, -1.0), t1, error, out);
}

// ---- ready-made movements ------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    In,
    Out,
    /// Between the start and the end.
    While,
}
/// Movements for the start. At the end they run backwards. Name, and what they change.
pub const ENTER: [(&str, &str); 14] = [
    ("fade", "Fade"),
    ("left", "Slide from left"),
    ("right", "Slide from right"),
    ("top", "Slide from top"),
    ("bottom", "Slide from bottom"),
    ("rise", "Rise"),
    ("pop", "Pop"),
    ("bounce", "Bounce"),
    ("drop", "Drop"),
    ("grow", "Grow"),
    ("shrink", "Shrink"),
    ("spin", "Spin"),
    ("swing", "Swing"),
    ("flip", "Flip"),
];
/// The same, named for the end.
pub const LEAVE: [&str; 14] = [
    "Fade",
    "Slide to left",
    "Slide to right",
    "Slide to top",
    "Slide to bottom",
    "Sink",
    "Pop",
    "Bounce",
    "Drop",
    "Shrink",
    "Grow",
    "Spin",
    "Swing",
    "Flip",
];
pub const DURING: [(&str, &str); 9] = [
    ("zoomIn", "Slow zoom in"),
    ("zoomOut", "Slow zoom out"),
    ("panLeft", "Pan left"),
    ("panRight", "Pan right"),
    ("pulse", "Pulse"),
    ("shake", "Shake"),
    ("sway", "Sway"),
    ("float", "Float"),
    ("turn", "Full turn"),
];
/// A value next to the usual one: added, or multiplied.
#[derive(Clone, Copy)]
enum Off {
    Add(f64),
    Times(f64),
}
impl Off {
    fn to(self, v: f64) -> f64 {
        match self {
            Off::Add(d) => v + d,
            Off::Times(k) => v * k,
        }
    }
}
/// Share of the time, difference, and the way to the next one.
type Steps = Vec<(f64, Off, Ease)>;
const SOFT: Ease = Ease::Curve([0.16, 0.9, 0.3, 1.0]);
fn enter(id: &str, w: f64, h: f64) -> Vec<(u8, Steps)> {
    use Off::*;
    let from = |s: u8, o: Off, e: Ease| (s, vec![(0.0, o, e), (1.0, Times(1.0), Ease::Linear)]);
    // Both directions are written, so that another slide takes the place of this one.
    let slide = |x: f64, y: f64| vec![from(X, Add(x), SOFT), from(Y, Add(y), SOFT)];
    let list = |s: u8, l: &[(f64, f64)], o: fn(f64) -> Off| (s, l.iter().map(|(t, v)| (*t, o(*v), Ease::Ease)).collect::<Steps>());
    let fade = |share: f64| (OPACITY, vec![(0.0, Times(0.0), Ease::Linear), (share, Times(1.0), Ease::Linear)]);
    match id {
        "fade" => vec![from(OPACITY, Times(0.0), Ease::Ease)],
        "left" => slide(-w, 0.0),
        "right" => slide(w, 0.0),
        "top" => slide(0.0, -h),
        "bottom" => slide(0.0, h),
        "rise" => vec![from(X, Add(0.0), SOFT), from(Y, Add(h * 0.1), SOFT), fade(0.6)],
        "pop" => vec![list(SCALE, &[(0.0, 0.0), (0.55, 1.14), (0.8, 0.96), (1.0, 1.0)], Times)],
        "bounce" => {
            // Falls faster and faster, and is thrown up a little less high each time.
            let (fall, up) = (Ease::Curve([0.5, 0.0, 0.85, 0.7]), Ease::Curve([0.15, 0.3, 0.5, 1.0]));
            let l =
                [(0.0, -1.0, fall), (0.4, 0.0, up), (0.58, -0.16, fall), (0.74, 0.0, up), (0.86, -0.045, fall), (1.0, 0.0, Ease::Linear)];
            vec![from(X, Add(0.0), SOFT), (Y, l.map(|(t, v, e)| (t, Add(v * h), e)).to_vec())]
        }
        "drop" => vec![from(SCALE, Times(2.4), Ease::Curve([0.5, 0.0, 0.9, 0.6])), fade(0.5)],
        "grow" => vec![from(SCALE, Times(0.75), SOFT), fade(0.5)],
        "shrink" => vec![from(SCALE, Times(1.3), SOFT), fade(0.5)],
        "spin" => vec![from(ROTATION, Add(-180.0), SOFT), from(SCALE, Times(0.0), SOFT)],
        "swing" => vec![list(ROTATION, &[(0.0, -24.0), (0.3, 14.0), (0.55, -7.0), (0.78, 3.0), (1.0, 0.0)], Add), fade(0.2)],
        "flip" => vec![from(TILT_Y, Add(-90.0), SOFT), fade(0.15)],
        _ => vec![],
    }
}
/// A copy that gives the same numbers on every computer.
fn noise(i: i64, k: i64) -> f64 {
    let mut x = (i * 7919 + k * 104729 + 12345) as u64;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x % 20001) as f64 / 10000.0 - 1.0
}
impl Clip {
    /// Gives the clip a finished movement, as ordinary keyframes. Movements of different settings can be combined.
    pub fn add_move(&mut self, part: Part, id: &str, frames: f64, fps: f64, w: f64, h: f64) {
        let n = self.dur as f64;
        let d = frames.round().clamp(1.0, (n / 2.0).floor().max(1.0));
        if part == Part::While {
            return self.add_during(id, fps, w, h);
        }
        for (s, l) in enter(id, w, h) {
            let p = tf_mut(&mut self.tf, s).unwrap();
            let base = p.at(if part == Part::In { d } else { n - d });
            let mut keys: Vec<Key> =
                p.keys().iter().filter(|k| if part == Part::In { k.t > d + 0.5 } else { k.t < n - d - 0.5 }).copied().collect();
            if part == Part::In {
                keys.extend(l.iter().map(|(u, o, e)| Key { t: (u * d).round(), v: o.to(base), e: *e, s: None }));
            } else {
                // Backwards, the way to the next one belongs to the keyframe before.
                keys.extend(l.iter().enumerate().map(|(i, (u, o, _))| {
                    let e = i.checked_sub(1).map_or(Ease::Linear, |j| back(l[j].2));
                    Key { t: (n - u * d).round(), v: o.to(base), e, s: None }
                }));
            }
            p.set_keys(keys, base);
        }
    }
    fn add_during(&mut self, id: &str, fps: f64, w: f64, h: f64) {
        use Off::*;
        let n = self.dur as f64;
        let whole = |a: Off, b: Off| vec![(0.0, a, Ease::Linear), (n, b, Ease::Linear)];
        // Repeats itself and ends as it began.
        let waves = |seconds: f64, l: &[f64], o: fn(f64) -> Off| -> Steps {
            let times = (n / fps / seconds).round().max(1.0);
            let one = n / times;
            let all = (0..times as i64).flat_map(|i| l.iter().enumerate().map(move |(j, v)| (i as f64 + j as f64 / l.len() as f64, *v)));
            all.chain([(times, l[0])]).map(|(t, v)| ((t * one).round(), o(v), Ease::Ease)).collect()
        };
        let list: Vec<(u8, Steps)> = match id {
            "zoomIn" => vec![(SCALE, whole(Times(1.0), Times(1.12)))],
            "zoomOut" => vec![(SCALE, whole(Times(1.12), Times(1.0)))],
            "panLeft" => vec![(X, whole(Add(w * 0.05), Add(-w * 0.05))), (SCALE, whole(Times(1.1), Times(1.1)))],
            "panRight" => vec![(X, whole(Add(-w * 0.05), Add(w * 0.05))), (SCALE, whole(Times(1.1), Times(1.1)))],
            "pulse" => vec![(SCALE, waves(1.0, &[1.0, 1.06], Times))],
            "sway" => vec![(ROTATION, waves(2.0, &[0.0, 3.0, 0.0, -3.0], Add))],
            "float" => vec![(Y, waves(3.0, &[0.0, -h * 0.015, 0.0, h * 0.015], Add))],
            "turn" => vec![(ROTATION, whole(Add(0.0), Add(360.0)))],
            "shake" => {
                let step = (fps / 15.0).round().max(1.0);
                let m = (n / step) as i64;
                let of = |k: i64, by: f64| -> Steps {
                    (0..=m).map(|i| (i as f64 * step, Add(if i == 0 || i == m { 0.0 } else { noise(i, k) * by }), Ease::Linear)).collect()
                };
                vec![(X, of(1, h * 0.008)), (Y, of(2, h * 0.008)), (ROTATION, of(3, 0.5))]
            }
            _ => vec![],
        };
        for (s, l) in list {
            let p = tf_mut(&mut self.tf, s).unwrap();
            // Movements at the start and at the end stay.
            let a = p.keys().iter().rfind(|k| k.t <= n / 3.0 && k.t > 0.5).map_or(0.0, |k| k.t);
            let b = p.keys().iter().find(|k| k.t >= n * 2.0 / 3.0 && k.t < n - 0.5).map_or(n, |k| k.t);
            let base = p.at(if a > 0.0 {
                a
            } else if b < n {
                b
            } else {
                n / 2.0
            });
            let mut keys: Vec<Key> = p.keys().iter().filter(|k| (a > 0.0 && k.t < a - 0.5) || (b < n && k.t > b + 0.5)).copied().collect();
            // Whatever follows leaves from where this one ends.
            let e = |t: f64, e: Ease| if t >= n { p.keys().iter().find(|k| same(k.t, b)).map_or(e, |k| k.e) } else { e };
            keys.extend(l.iter().map(|(t, o, w)| Key { t: (a + t / n * (b - a)).round(), v: o.to(base), e: e(*t, *w), s: None }));
            p.set_keys(keys, base);
        }
    }
    /// Removes the keyframes of the picture at the start, at the end, or everywhere.
    pub fn clear_moves(&mut self, part: Part, frames: f64) {
        let n = self.dur as f64;
        let d = frames.round().clamp(1.0, (n / 2.0).floor().max(1.0));
        for s in [X, Y, SCALE, ROTATION, TILT_Y, OPACITY] {
            let p = tf_mut(&mut self.tf, s).unwrap();
            if !p.animated() {
                continue;
            }
            let (v, keep): (f64, fn(f64, f64, f64) -> bool) = match part {
                Part::In => (p.at(d), |t, d, _| t > d + 0.5),
                Part::Out => (p.at(n - d), |t, d, n| t < n - d - 0.5),
                Part::While => (p.at(n / 2.0), |_, _, _| false),
            };
            let mut l: Vec<Key> = p.keys().iter().filter(|k| keep(k.t, d, n)).copied().collect();
            // The value at the edge stays the same, if more keyframes follow.
            if let Some(q) = (part != Part::While && !l.is_empty())
                .then(|| p.keys().iter().find(|k| same(k.t, if part == Part::In { d } else { n - d })))
                .flatten()
            {
                l.push(*q);
            }
            p.set_keys(l, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clip() -> Clip {
        Clip::new(ClipKind::Text, 0, 120)
    }
    fn close(a: P2, b: P2, d: f64) {
        assert!(len(sub(a, b)) < d, "{a:?} instead of {b:?}");
    }
    #[test]
    fn every_setting_is_found_again() {
        let mut c = clip();
        c.effects.push(looks::new_effect("blur"));
        c.masks.push(Mask::new(MaskKind::Rect));
        c.masks[0].expand = Some(3.0.into());
        c.grade = Some(Default::default());
        for s in all(&c) {
            if s.get(&c).is_none() {
                continue;
            }
            assert!(!s.name(&c).is_empty());
            let find = s.clone();
            assert_eq!(Spot::of(&c, &move |c| find.get_mut(c)), Some(s.clone()));
            s.get_mut(&mut c).unwrap().set_key(3.0, 1.0, Ease::Ease);
        }
        assert!(moving(&c).len() > 35);
        assert!(moving(&c).iter().all(|s| s.get(&c).unwrap().keys().len() == 1));
    }
    #[test]
    fn keyframes_move_copy_and_disappear() {
        let mut p = Param::Num(0.0);
        p.set_keys((0..5).map(|i| Key { t: i as f64 * 10.0, v: i as f64, e: Ease::Linear, s: None }).collect(), 0.0);
        let mut q = p.clone();
        q.move_keys(&[10.0, 20.0], 10.0, |v| v + 0.5, false);
        assert_eq!(q.keys().iter().map(|k| (k.t, k.v)).collect::<Vec<_>>(), [(0.0, 0.0), (20.0, 1.5), (30.0, 2.5), (40.0, 4.0)]);
        let mut q = p.clone();
        q.move_keys(&[0.0], 45.0, |v| v, true);
        assert_eq!(q.keys().len(), 6);
        q.remove_keys(&[0.0, 10.0, 20.0, 30.0, 40.0, 45.0]);
        assert_eq!(q, Param::Num(0.0));
        let mut a = clip();
        a.tf.x = p.clone();
        let dots: Vec<Dot> = [20.0, 30.0].map(|t| Dot { clip: a.id.clone(), spot: Spot::Tf(X), t }).to_vec();
        let l = copy_keys(&a, &dots);
        let mut b = clip();
        assert_eq!(paste_keys(&mut b, &l, 50.0).len(), 2);
        assert_eq!(b.tf.x.keys().iter().map(|k| (k.t, k.v)).collect::<Vec<_>>(), [(50.0, 2.0), (60.0, 3.0)]);
    }
    #[test]
    fn easing_belongs_to_both_sides_of_a_keyframe() {
        let mut k: Vec<Key> = (0..3).map(|i| Key { t: i as f64, v: i as f64, e: Ease::Linear, s: None }).collect();
        for w in [Way::Ease, Way::In, Way::Out, Way::Linear, Way::Hold, Way::Linear] {
            // Easing in and out only change their own side.
            set_way(&mut k, 1, Way::Linear);
            set_way(&mut k, 1, w);
            assert_eq!(way(&k, 1), Some(w));
        }
        assert!(k.iter().all(|k| k.e == Ease::Linear));
        set_way(&mut k, 1, Way::In);
        // Fast at the start, slow at the end.
        assert!(crate::time::ease_at(k[0].e, 0.5) > 0.55 && k[1].e == Ease::Linear);
        set_way(&mut k, 0, Way::Ease);
        assert_eq!(k[0].e, Ease::Ease);
    }
    #[test]
    fn a_new_keyframe_changes_nothing() {
        for e in [Ease::Linear, Ease::Hold, Ease::Ease, Ease::Out, Ease::Curve([0.3, 0.9, 0.2, 1.3])] {
            let mut p = Param::Num(0.0);
            p.set_keys([(0.0, 0.0), (30.0, 100.0), (60.0, 20.0)].map(|(t, v)| Key { t, v, e, s: None }).to_vec(), 0.0);
            let mut q = p.clone();
            [11.0, 44.0, 70.0].iter().for_each(|t| q.split_key(*t));
            assert_eq!(q.keys().len(), 6);
            for f in 0..80 {
                let f = f as f64;
                assert!((p.at(f) - q.at(f)).abs() < 0.05, "{e:?} at {f}: {} instead of {}", q.at(f), p.at(f));
            }
        }
        let mut t = clip().tf;
        t.x.set_keys(
            vec![
                Key { t: 0.0, v: 0.0, e: Ease::Linear, s: Some([0.0, 50.0]) },
                Key { t: 40.0, v: 300.0, e: Ease::Linear, s: Some([20.0, 0.0]) },
            ],
            0.0,
        );
        t.y.set_keys(
            vec![
                Key { t: 0.0, v: 0.0, e: Ease::Linear, s: Some([0.0, 200.0]) },
                Key { t: 40.0, v: 0.0, e: Ease::Linear, s: Some([150.0, 0.0]) },
            ],
            0.0,
        );
        let mut q = t.clone();
        q.add_stop(13.0);
        assert_eq!(q.stops(), [0.0, 13.0, 40.0]);
        (0..=40).for_each(|f| close(q.pos(f as f64), t.pos(f as f64), 3.0));
    }
    #[test]
    fn speeds_can_be_read_and_written() {
        let mut k: Vec<Key> = [(0.0, 0.0), (20.0, 100.0), (50.0, 40.0)].map(|(t, v)| Key { t, v, e: Ease::Linear, s: None }).to_vec();
        assert!((rate(&k, 10.0, true) - 5.0).abs() < 1e-6 && (rate(&k, 20.0, true) + 2.0).abs() < 1e-6);
        assert!((rate(&k, 20.0, false) - 5.0).abs() < 1e-6);
        set_rate(&mut k, 1, false, Some(0.6), 0.0);
        set_rate(&mut k, 1, true, None, -6.0);
        assert!(rate(&k, 20.0, false).abs() < 0.1, "{}", rate(&k, 20.0, false));
        assert!((rate(&k, 20.0, true) + 6.0).abs() < 0.2, "{}", rate(&k, 20.0, true));
    }
    #[test]
    fn a_curved_path_is_even_and_old_projects_stay_the_same() {
        let mut t = Transform::default();
        for (f, x, y) in [(0.0, 0.0, 0.0), (40.0, 400.0, 0.0), (100.0, 400.0, 300.0)] {
            t.x.set_key(f, x, Ease::Linear);
            t.y.set_key(f, y, Ease::Linear);
        }
        assert_eq!(t.pos(20.0), [200.0, 0.0]);
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("\"s\""));
        t.set_handles(0.0, Some([[0.0, 0.0], [10.0, -250.0]]));
        t.smooth(40.0);
        let steps: Vec<f64> = (0..40).map(|f| len(sub(t.pos(f as f64 + 1.0), t.pos(f as f64)))).collect();
        let (lo, hi) = steps.iter().fold((f64::MAX, 0f64), |m, s| (m.0.min(*s), m.1.max(*s)));
        assert!(hi - lo < hi * 0.08, "{lo} {hi}");
        assert!(t.pos(12.0)[1] < -50.0);
        close(t.pos(40.0), [400.0, 0.0], 1e-6);
        let again: Transform = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(t, again);
        // A cut in the middle keeps the path.
        let mut c = Clip { tf: t.clone(), ..clip() };
        let r = c.cut(30, 30.0).unwrap();
        close(r.tf.pos(25.0), t.pos(55.0), 1e-6);
        close(c.tf.pos(25.0), t.pos(25.0), 1e-6);
    }
    #[test]
    fn positions_with_other_times_get_paired() {
        let mut t = Transform::default();
        t.x.set_key(0.0, 0.0, Ease::Linear);
        t.x.set_key(60.0, 600.0, Ease::Linear);
        t.y.set_key(30.0, 50.0, Ease::Linear);
        t.pair();
        assert_eq!(t.x.keys().len(), 3);
        assert_eq!(t.y.keys().iter().map(|k| k.t).collect::<Vec<_>>(), [0.0, 30.0, 60.0]);
        close(t.pos(30.0), [300.0, 50.0], 1e-6);
    }
    #[test]
    fn a_drawn_line_becomes_a_path() {
        let line: Vec<P2> = (0..=200)
            .map(|i| {
                let a = i as f64 / 200.0 * std::f64::consts::PI * 1.5;
                [500.0 * a.cos() + noise(i, 1) * 1.5, 300.0 * a.sin() + noise(i, 2) * 1.5]
            })
            .collect();
        let mut t = Transform::default();
        t.draw_path(&line, 10.0, 110.0, 8.0);
        assert!((3..12).contains(&t.x.keys().len()), "{}", t.x.keys().len());
        for f in 10..=110 {
            let p = t.pos(f as f64);
            let d = line.iter().map(|q| len(sub(*q, p))).fold(f64::MAX, f64::min);
            assert!(d < 14.0, "frame {f} is {d} away");
        }
        close(t.pos(10.0), line[0], 1.0);
        close(t.pos(110.0), line[200], 1.0);
        let mut t = Transform::default();
        t.draw_path(&line, 0.0, 4.0, 8.0);
        assert!(t.x.keys().windows(2).all(|k| k[1].t > k[0].t));
    }
    #[test]
    fn movements_start_and_end_at_the_usual_place() {
        for (id, _) in ENTER {
            for part in [Part::In, Part::Out] {
                for dur in [1, 2, 5, 120] {
                    let mut c = Clip { dur, ..clip() };
                    c.tf.x = 40.0.into();
                    c.tf.scale = 80.0.into();
                    c.add_move(part, id, 15.0, 30.0, 1920.0, 1080.0);
                    for p in c.tf_params() {
                        assert!(p.keys().windows(2).all(|k| k[1].t > k[0].t), "{id}");
                    }
                    if dur < 120 {
                        continue;
                    }
                    let m = 60.0;
                    assert_eq!((c.tf.pos(m), c.tf.scale.at(m), c.tf.opacity.at(m), c.tf.rotation.at(m)), ([40.0, 0.0], 80.0, 100.0, 0.0));
                    let edge = if part == Part::In { 0.0 } else { 120.0 };
                    let still = c.tf.pos(edge) == [40.0, 0.0] && c.tf.scale.at(edge) == 80.0 && c.tf.opacity.at(edge) == 100.0;
                    assert!(!still, "{id} does nothing");
                    c.clear_moves(part, 15.0);
                    assert!(moving(&c).is_empty(), "{id}: {:?}", moving(&c));
                }
            }
        }
        for (id, _) in DURING {
            let mut c = clip();
            c.add_move(Part::In, "pop", 15.0, 30.0, 1920.0, 1080.0);
            c.add_move(Part::Out, "pop", 15.0, 30.0, 1920.0, 1080.0);
            c.add_move(Part::While, id, 15.0, 30.0, 1920.0, 1080.0);
            assert!(!moving(&c).is_empty(), "{id}");
            assert_eq!((c.tf.scale.at(0.0), c.tf.scale.at(120.0)), (0.0, 0.0), "{id} lost the start or the end");
        }
    }
    #[test]
    fn slides_replace_each_other_and_a_fade_stays() {
        let mut c = clip();
        for id in ["fade", "left", "top"] {
            c.add_move(Part::In, id, 15.0, 30.0, 1920.0, 1080.0);
        }
        assert_eq!((c.tf.pos(0.0), c.tf.opacity.at(0.0)), ([0.0, -1080.0], 0.0));
    }
}
