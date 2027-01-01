//! How the panels are arranged. Every window of every workspace has a tree: rows and columns, and at its ends panels
//! that share a place. Nothing here draws, so all of it can be tested. `dock.rs` shows it.
//!
//! A tree is written as text, for example `h(media+effects:300 v(program -nodes:.4) *inspector)`: `h` puts things side by
//! side, `v` below each other. The number is a size in points, or a share when it is not above 1. Without one, a part takes
//! what the others leave. `-` stands before a panel that is closed and remembers its place, `*` before the one in front.
use super::pre::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! panels {
    ($($p:ident $key:literal $name:literal [$w:literal $h:literal] [$ww:literal $wh:literal] $bare:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Panel { $($p),* }
        impl Panel {
            pub const ALL: &[Panel] = &[$(Panel::$p),*];
            /// Its name in files.
            pub fn key(self) -> &'static str { match self { $(Panel::$p => $key),* } }
            pub fn name(self) -> &'static str { match self { $(Panel::$p => $name),* } }
            /// Below this size it is of no use.
            fn least(self) -> Vec2 { match self { $(Panel::$p => vec2($w, $h)),* } }
            /// The size that it asks for in a new place.
            pub fn want(self) -> Vec2 { match self { $(Panel::$p => vec2($ww, $wh)),* } }
            /// It has a bar of its own on top, so alone it needs no title.
            fn bare(self) -> bool { match self { $(Panel::$p => $bare),* } }
        }
    };
}
panels! {
    Media "media" "Media" [190.0 110.0] [300.0 300.0] false;
    Effects "effects" "Effects" [190.0 110.0] [300.0 300.0] false;
    Transitions "transitions" "Transitions" [190.0 110.0] [300.0 300.0] false;
    Titles "titles" "Titles" [190.0 110.0] [300.0 300.0] false;
    Templates "templates" "Templates" [190.0 110.0] [300.0 300.0] false;
    Inspector "inspector" "Inspector" [240.0 110.0] [330.0 380.0] false;
    Source "source" "Source monitor" [240.0 140.0] [480.0 340.0] false;
    Program "program" "Program monitor" [250.0 140.0] [640.0 420.0] false;
    Angles "angles" "Multicam angles" [240.0 140.0] [480.0 340.0] false;
    Timeline "timeline" "Timeline" [330.0 100.0] [900.0 365.0] true;
    Graph "graph" "Keyframe graph" [280.0 120.0] [560.0 260.0] true;
    Meter "meter" "Sound level" [26.0 60.0] [33.0 200.0] true;
    Mixer "mixer" "Mixer" [210.0 150.0] [420.0 219.0] true;
    Levels "levels" "Loudness meters" [190.0 130.0] [420.0 219.0] true;
    Sound "sound" "Sound settings" [240.0 100.0] [330.0 380.0] false;
    Color "color" "Color controls" [240.0 120.0] [330.0 281.0] true;
    Looks "looks" "Looks" [150.0 90.0] [300.0 300.0] false;
    Scopes "scopes" "Scopes" [150.0 110.0] [330.0 380.0] false;
    Nodes "nodes" "Nodes" [180.0 90.0] [440.0 280.0] false;
    Captions "captions" "Captions" [240.0 140.0] [300.0 400.0] true;
    Style "style" "Caption style" [230.0 110.0] [330.0 380.0] false;
    Export "export" "Export settings" [240.0 140.0] [300.0 400.0] false;
    Queue "queue" "Export queue" [190.0 80.0] [330.0 240.0] false;
}
impl Panel {
    /// Is it of any use in the program that is running?
    pub fn fits(self) -> bool {
        !suite::graphics()
            || !matches!(
                self,
                Panel::Transitions | Panel::Source | Panel::Angles | Panel::Captions | Panel::Style | Panel::Mixer | Panel::Sound
            )
    }
    fn read(s: &str) -> Option<Panel> {
        Panel::ALL.iter().find(|p| p.key() == s).copied()
    }
    /// Where it goes when it was never open here: beside the first of these that is there.
    fn home(self) -> &'static [(Panel, Option<Side>)] {
        use Panel::*;
        use Side::*;
        match self {
            Media | Effects | Transitions | Titles | Templates => &[
                (Media, None),
                (Effects, None),
                (Transitions, None),
                (Titles, None),
                (Templates, None),
                (Looks, None),
                (Program, Some(Left)),
            ],
            Looks | Captions | Export => &[(Media, None), (Looks, None), (Captions, None), (Export, None), (Program, Some(Left))],
            Inspector | Sound | Scopes | Style | Queue => {
                &[(Inspector, None), (Sound, None), (Scopes, None), (Style, None), (Queue, None), (Program, Some(Right))]
            }
            Source | Angles => &[(Source, None), (Angles, None), (Program, Some(Left))],
            Program => &[(Source, Some(Right)), (Timeline, Some(Top))],
            Nodes => &[(Program, Some(Right)), (Color, Some(Top))],
            Graph | Meter => &[(Timeline, Some(Right))],
            Color => &[(Timeline, Some(Top)), (Program, Some(Bottom))],
            Mixer => &[(Levels, Some(Left)), (Timeline, Some(Bottom)), (Program, Some(Bottom))],
            Levels => &[(Mixer, Some(Right)), (Timeline, Some(Bottom)), (Program, Some(Bottom))],
            Timeline => &[(Program, Some(Bottom))],
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
impl Side {
    pub fn row(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    fn before(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
    pub fn along(self, v: Vec2) -> f32 {
        if self.row() { v.x } else { v.y }
    }
}
/// Room between two parts, where they can be dragged.
pub const GAP: f32 = 4.0;
const DEEPEST: usize = 14;

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    size: f32,
    node: Node,
}
/// Panels that share a place. The second value says whether it is open.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Group {
    tabs: Vec<(Panel, bool)>,
    on: Option<Panel>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Split(bool, Vec<Cell>),
    Group(Group),
}
impl Default for Node {
    fn default() -> Self {
        Node::Group(Group::default())
    }
}
type Here<'a> = &'a dyn Fn(Panel) -> bool;

/// A place with panels, and which one is in front.
#[derive(Clone, Debug)]
pub struct Spot {
    pub r: Rect,
    pub tabs: Vec<Panel>,
    pub on: Panel,
}
impl Spot {
    /// Alone, some panels have only a thin line to take hold of.
    pub fn bare(&self) -> bool {
        self.tabs.len() == 1 && self.on.bare()
    }
    pub fn head(&self) -> f32 {
        if self.bare() { 9.0 } else { 28.0 }
    }
}
/// Between two parts: which split it belongs to, and the sizes in it right now, with the smallest ones.
#[derive(Clone, Debug)]
pub struct Bar {
    path: Vec<usize>,
    pair: (usize, usize),
    pub r: Rect,
    pub row: bool,
    sizes: Vec<(usize, f32, f32)>,
}
#[derive(Default, Debug)]
pub struct Plan {
    pub spots: Vec<Spot>,
    pub bars: Vec<Bar>,
}
/// Where something is let go of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    /// Together with this panel, before the one at this position.
    With(Panel, Option<usize>),
    /// Beside this panel, which has so much room now.
    Beside(Panel, Side, f32),
    /// Along the whole edge of the window, which is so large.
    Edge(Side, f32),
}

/// As exact as it is saved.
fn round(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}
/// Fits sizes into the room that there is.
fn squeeze(room: f32, l: &[(f32, f32)]) -> Vec<f32> {
    let (want, least): (f32, f32) = l.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
    if want <= room {
        l.iter().map(|x| x.0 * room / want.max(1.0)).collect()
    } else if least >= room {
        l.iter().map(|x| x.1 * room / least.max(1.0)).collect()
    } else {
        let k = (room - least) / (want - least).max(0.001);
        l.iter().map(|x| x.1 + (x.0 - x.1) * k).collect()
    }
}
impl Group {
    fn open(&self, here: Here) -> Vec<Panel> {
        self.tabs.iter().filter(|t| t.1 && here(t.0)).map(|t| t.0).collect()
    }
    fn front(&self, here: Here) -> Option<Panel> {
        let l = self.open(here);
        self.on.filter(|p| l.contains(p)).or(l.first().copied())
    }
}
impl Node {
    // ---- as text -------------------------------------------------------------------
    pub fn read(s: &str) -> Node {
        let mut n = Reader { s: s.as_bytes(), i: 0, seen: vec![] }.node(0);
        n.tidy();
        n
    }
    fn write(&self, o: &mut String) {
        match self {
            Node::Group(g) => {
                for (i, (p, open)) in g.tabs.iter().enumerate() {
                    let front = g.on == Some(*p) && g.tabs.len() > 1;
                    *o += &format!(
                        "{}{}{}{}",
                        if i > 0 { "+" } else { "" },
                        if *open { "" } else { "-" },
                        if front { "*" } else { "" },
                        p.key()
                    );
                }
            }
            Node::Split(row, l) => {
                *o += if *row { "h(" } else { "v(" };
                for (i, c) in l.iter().enumerate() {
                    if i > 0 {
                        o.push(' ');
                    }
                    c.node.write(o);
                    if c.size > 0.0 {
                        *o += &format!(":{}", round(c.size));
                    }
                }
                o.push(')');
            }
        }
    }
    // ---- looking ---------------------------------------------------------------------
    fn groups(&self) -> Vec<&Group> {
        match self {
            Node::Group(g) => vec![g],
            Node::Split(_, l) => l.iter().flat_map(|c| c.node.groups()).collect(),
        }
    }
    fn of(&self, p: Panel) -> Option<&Group> {
        self.groups().into_iter().find(|g| g.tabs.iter().any(|t| t.0 == p))
    }
    /// Whether it has a place here, open or not.
    pub fn knows(&self, p: Panel) -> bool {
        self.of(p).is_some()
    }
    fn open(&self, p: Panel) -> bool {
        self.of(p).is_some_and(|g| g.tabs.contains(&(p, true)))
    }
    pub fn panels(&self, here: Here) -> Vec<Panel> {
        self.groups().into_iter().flat_map(|g| g.open(here)).collect()
    }
    /// The panels in front, which is what somebody sees.
    pub fn fronts(&self, here: Here) -> Vec<Panel> {
        self.groups().into_iter().filter_map(|g| g.front(here)).collect()
    }
    fn any(&self, here: Here) -> bool {
        self.groups().into_iter().any(|g| g.front(here).is_some())
    }
    pub fn least(&self, here: Here) -> Vec2 {
        match self {
            Node::Group(g) => {
                let Some(on) = g.front(here) else { return Vec2::ZERO };
                let s = Spot { r: Rect::ZERO, tabs: g.open(here), on };
                s.tabs.iter().fold(Vec2::ZERO, |v, p| v.max(p.least())) + vec2(0.0, s.head())
            }
            Node::Split(row, l) => {
                let l: Vec<Vec2> = l.iter().filter(|c| c.node.any(here)).map(|c| c.node.least(here)).collect();
                let gaps = GAP * l.len().saturating_sub(1) as f32;
                let (sum, most) = l.iter().fold((Vec2::ZERO, Vec2::ZERO), |(s, m), v| (s + *v, m.max(*v)));
                if *row { vec2(sum.x + gaps, most.y) } else { vec2(most.x, sum.y + gaps) }
            }
        }
    }
    pub fn plan(&self, r: Rect, here: Here) -> Plan {
        let mut o = Plan::default();
        if self.any(here) {
            self.lay(r, here, &mut vec![], &mut o);
        }
        o
    }
    fn lay(&self, r: Rect, here: Here, path: &mut Vec<usize>, o: &mut Plan) {
        let (row, l) = match self {
            Node::Group(g) => {
                if let Some(on) = g.front(here) {
                    o.spots.push(Spot { r, tabs: g.open(here), on });
                }
                return;
            }
            Node::Split(row, l) => (*row, l),
        };
        let l: Vec<(usize, &Cell)> = l.iter().enumerate().filter(|(_, c)| c.node.any(here)).collect();
        let along = |v: Vec2| if row { v.x } else { v.y };
        let room = along(r.size()) - GAP * (l.len() as f32 - 1.0);
        let least: Vec<f32> = l.iter().map(|(_, c)| along(c.node.least(here))).collect();
        // The part that takes the rest: one without a size, or else the picture, or else the timeline.
        let holds = |p: Panel| l.iter().position(|(_, c)| c.node.open(p) && here(p));
        let mut free: Vec<bool> = l.iter().map(|(_, c)| c.size <= 0.0).collect();
        if !free.contains(&true)
            && let Some(i) = holds(Panel::Program).or_else(|| holds(Panel::Timeline))
        {
            free[i] = true;
        }
        let want = |i: usize| (if l[i].1.size <= 1.0 { l[i].1.size * room } else { l[i].1.size }).max(least[i]);
        let fixed: Vec<usize> = (0..l.len()).filter(|i| !free[*i]).collect();
        let n = (l.len() - fixed.len()) as f32;
        let rest = room - fixed.iter().map(|i| want(*i)).sum::<f32>();
        let need: f32 = (0..l.len()).filter(|i| free[*i]).map(|i| least[i]).sum();
        let mut size = vec![0.0; l.len()];
        if n > 0.0 && rest >= need {
            fixed.iter().for_each(|i| size[*i] = want(*i));
            let open: Vec<usize> = (0..l.len()).filter(|i| free[*i]).collect();
            // Equal shares, but nobody gets less than it needs.
            let short: f32 = open.iter().map(|i| (least[*i] - rest / n).max(0.0)).sum();
            let over: f32 = open.iter().map(|i| (rest / n - least[*i]).max(0.0)).sum();
            for i in open {
                size[i] = if rest / n < least[i] { least[i] } else { rest / n - (rest / n - least[i]) * short / over.max(0.001) };
            }
        } else {
            let all: Vec<(f32, f32)> = (0..l.len()).map(|i| (if free[i] { least[i] } else { want(i) }, least[i])).collect();
            size = squeeze(room, &all);
        }
        let start = if row { r.left() } else { r.top() };
        let (mut at, mut before) = (start, start);
        for (k, (i, c)) in l.iter().enumerate() {
            let end = if k + 1 == l.len() { if row { r.right() } else { r.bottom() } } else { (at + size[k]).round() };
            let cut = |a: f32, b: f32| if row { r.with_min_x(a).with_max_x(b) } else { r.with_min_y(a).with_max_y(b) };
            path.push(*i);
            c.node.lay(cut(before, end), here, path, o);
            path.pop();
            if k + 1 < l.len() {
                let sizes = l.iter().zip(&size).zip(&least).map(|((x, s), m)| (x.0, *s, *m)).collect();
                o.bars.push(Bar { path: path.clone(), pair: (*i, l[k + 1].0), r: cut(end, end + GAP), row, sizes });
            }
            at += size[k] + GAP;
            before = end + GAP;
        }
    }
    // ---- changing ----------------------------------------------------------------------
    fn at(&mut self, path: &[usize]) -> Option<&mut Node> {
        match (path, self) {
            ([], n) => Some(n),
            ([i, rest @ ..], Node::Split(_, l)) => l.get_mut(*i)?.node.at(rest),
            _ => None,
        }
    }
    fn path_of(&self, p: Panel) -> Option<Vec<usize>> {
        match self {
            Node::Group(g) => g.tabs.iter().any(|t| t.0 == p).then(Vec::new),
            Node::Split(_, l) => l.iter().enumerate().find_map(|(i, c)| {
                let mut v = c.node.path_of(p)?;
                v.insert(0, i);
                Some(v)
            }),
        }
    }
    fn group_mut(&mut self, p: Panel) -> Option<&mut Group> {
        let v = self.path_of(p)?;
        match self.at(&v)? {
            Node::Group(g) => Some(g),
            Node::Split(..) => None,
        }
    }
    /// Moves a bar.
    pub fn pull(&mut self, b: &Bar, d: f32) {
        let Some(Node::Split(_, l)) = self.at(&b.path) else { return };
        let of = |i: usize| b.sizes.iter().find(|s| s.0 == i).copied();
        let (Some((_, s1, m1)), Some((_, s2, m2))) = (of(b.pair.0), of(b.pair.1)) else { return };
        if m1 - s1 > s2 - m2 {
            return;
        }
        let d = d.clamp((m1 - s1).min(0.0), (s2 - m2).max(0.0));
        let room: f32 = b.sizes.iter().map(|s| s.1).sum();
        let both = [b.pair.0, b.pair.1].iter().all(|i| l.get(*i).is_some_and(|c| c.size <= 0.0));
        for (i, s, _) in &b.sizes {
            let Some(c) = l.get_mut(*i) else { continue };
            let new = (s + if *i == b.pair.0 {
                d
            } else if *i == b.pair.1 {
                -d
            } else {
                0.0
            })
            .max(2.0);
            if both && *i == b.pair.0 {
                c.size = round((new / room).clamp(0.01, 1.0));
            } else if c.size > 1.0 {
                c.size = round(new);
            } else if c.size > 0.0 {
                c.size = round((new / room).clamp(0.01, 1.0));
            }
        }
    }
    /// Takes panels away, and gives them back in their order. With `mark` their place is remembered.
    fn take(&mut self, l: &[Panel], mark: bool) -> Vec<(Panel, bool)> {
        let mut o = vec![];
        for p in l {
            let Some(g) = self.group_mut(*p) else { continue };
            let Some(i) = g.tabs.iter().position(|t| t.0 == *p) else { continue };
            o.push(g.tabs[i]);
            if mark {
                g.tabs[i].1 = false;
            } else {
                g.tabs.remove(i);
            }
        }
        o
    }
    fn put(&mut self, g: Group, t: Target) {
        let Some(first) = g.tabs.first().map(|t| t.0) else { return };
        if self.groups().iter().all(|g| g.tabs.is_empty()) {
            *self = Node::Group(g);
            return;
        }
        match t {
            Target::With(near, i) => {
                let Some(o) = self.group_mut(near) else { return self.put(g, Target::Edge(Side::Right, 1000.0)) };
                // The position counts only open ones.
                let open: Vec<usize> = o.tabs.iter().enumerate().filter(|(_, t)| t.1).map(|(i, _)| i).collect();
                let i = i.and_then(|i| open.get(i).copied()).unwrap_or(o.tabs.len());
                o.on = g.on.or(Some(first));
                o.tabs.splice(i..i, g.tabs);
            }
            Target::Beside(near, side, have) => {
                let Some(v) = self.path_of(near) else { return self.put(g, Target::Edge(side, 1000.0)) };
                let size = side.along(g.want()).min((have - GAP) / 2.0).max(20.0).round();
                let new = Cell { size, node: Node::Group(g) };
                let (last, up) = v.split_last().map_or((0, None), |(l, up)| (*l, Some(up)));
                if let Some(Node::Split(row, l)) = up.and_then(|u| self.at(u))
                    && *row == side.row()
                {
                    if l[last].size > 0.0 {
                        l[last].size = (have - size - GAP).max(20.0);
                    }
                    l.insert(last + !side.before() as usize, new);
                } else if let Some(n) = self.at(&v) {
                    n.wrap(side, new);
                }
            }
            Target::Edge(side, have) => {
                let size = side.along(g.want()).min(have * 0.4).max(20.0).round();
                let new = Cell { size, node: Node::Group(g) };
                match self {
                    Node::Split(row, l) if *row == side.row() => {
                        let i = if side.before() { 0 } else { l.len() };
                        l.insert(i, new);
                    }
                    n => n.wrap(side, new),
                }
            }
        }
    }
    fn wrap(&mut self, side: Side, new: Cell) {
        let mut l = vec![Cell { size: 0.0, node: std::mem::take(self) }];
        l.insert(!side.before() as usize, new);
        *self = Node::Split(side.row(), l);
    }
    /// Removes what is empty, and splits with only one part.
    fn tidy(&mut self) {
        let l = match self {
            Node::Group(g) => {
                g.on = g.on.filter(|p| g.tabs.len() > 1 && g.tabs.iter().any(|t| t.0 == *p));
                return;
            }
            Node::Split(_, l) => l,
        };
        l.iter_mut().for_each(|c| c.node.tidy());
        l.retain(|c| !matches!(&c.node, Node::Group(g) if g.tabs.is_empty()));
        if l.len() < 2 {
            *self = l.pop().map_or_else(Node::default, |c| c.node);
        }
    }
}
impl Group {
    fn want(&self) -> Vec2 {
        let l = self.tabs.iter().filter(|t| t.1).map(|t| t.0);
        l.fold(Vec2::ZERO, |v, p| v.max(p.want()))
    }
}
/// Reads a tree, whatever nonsense is in it.
struct Reader<'a> {
    s: &'a [u8],
    i: usize,
    seen: Vec<Panel>,
}
impl Reader<'_> {
    fn now(&self) -> u8 {
        self.s.get(self.i).copied().unwrap_or(0)
    }
    fn node(&mut self, deep: usize) -> Node {
        while self.now() == b' ' {
            self.i += 1;
        }
        let row = self.now() == b'h';
        if (row || self.now() == b'v') && self.s.get(self.i + 1) == Some(&b'(') {
            self.i += 2;
            let mut l = vec![];
            while self.i < self.s.len() && self.now() != b')' {
                let from = self.i;
                let node = self.node(deep + 1);
                let mut size = 0.0;
                if self.now() == b':' {
                    let a = self.i + 1;
                    self.i = a;
                    while matches!(self.now(), b'0'..=b'9' | b'.') {
                        self.i += 1;
                    }
                    let t = std::str::from_utf8(&self.s[a..self.i]).unwrap_or("");
                    size = t.parse::<f32>().ok().filter(|v| v.is_finite()).map_or(0.0, |v| v.min(20000.0));
                }
                // Whoever nests them without end gets only the first ones.
                if deep < DEEPEST {
                    l.push(Cell { size, node });
                }
                if self.i == from {
                    self.i += 1;
                }
            }
            self.i += 1;
            return Node::Split(row, l);
        }
        let mut g = Group::default();
        loop {
            let (mut open, mut front) = (true, false);
            while matches!(self.now(), b'-' | b'*') {
                open &= self.now() != b'-';
                front |= self.now() == b'*';
                self.i += 1;
            }
            let a = self.i;
            while self.now().is_ascii_alphabetic() {
                self.i += 1;
            }
            let p = std::str::from_utf8(&self.s[a..self.i]).ok().and_then(Panel::read);
            if let Some(p) = p.filter(|p| !self.seen.contains(p)) {
                self.seen.push(p);
                g.tabs.push((p, open));
                if front {
                    g.on = Some(p);
                }
            }
            if self.now() != b'+' {
                break;
            }
            self.i += 1;
        }
        Node::Group(g)
    }
}
impl Serialize for Node {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut o = String::new();
        self.write(&mut o);
        s.serialize_str(&o)
    }
}
impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Node::read(&String::deserialize(d)?))
    }
}

// ---- windows and workspaces -------------------------------------------------------------
/// Another window than the main one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Win {
    #[serde(default)]
    pub id: u32,
    pub tree: Node,
    /// Its corner, and its size without the frame, in pixels of the whole desktop.
    #[serde(default)]
    pub at: Option<[i32; 4]>,
    #[serde(default)]
    pub max: bool,
}
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Space {
    pub main: Node,
    #[serde(default)]
    pub windows: Vec<Win>,
}
/// Everything about the arrangement: one for each workspace, and the windows that all of them have.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Desk {
    pub spaces: [Space; 5],
    #[serde(default)]
    pub shared: Vec<Win>,
    /// The source monitor stays, also when nothing is open in it.
    #[serde(default)]
    pub source: bool,
}
/// A window: the main one, or another by its number.
pub type Key = Option<u32>;

const LIB: &str = "*media+effects+transitions+titles+templates";
const TIME: &str = "h(h(timeline -graph:.48) meter:33)";
const LOW: &str = "h(timeline -graph:.48)";
const VIEW: &str = "h(-source+-angles:.5 program)";
/// The layouts that come with the app: a name, the workspaces in their order, and a window for another screen.
type Made = (&'static str, [&'static str; 5], &'static str);
pub const LAYOUTS: [Made; 6] = [
    (
        "Standard",
        [
            "v(h(LIB:300 VIEW inspector:330) TIME:365)",
            "v(h(looks:300 h(program -nodes:.45) scopes:330) color:281 TIME:158)",
            "v(h(LIB:300 program sound:330) LOW:194 h(mixer levels:.62):219)",
            "h(captions:300 v(h(program style:330) TIME:365))",
            "h(export:300 v(h(program queue:330) TIME:249))",
        ],
        "",
    ),
    (
        "Tall timeline",
        [
            "v(h(LIB:300 VIEW inspector:330) TIME:.62)",
            "v(h(*scopes+looks:300 h(program -nodes:.45)) color:250 TIME:.4)",
            "v(h(LIB:300 program sound:330) LOW:.46 h(mixer levels:.62):200)",
            "h(captions:320 v(h(program style:330) TIME:.62))",
            "h(export:300 v(h(program queue:330) TIME:.45))",
        ],
        "",
    ),
    (
        "Vertical video",
        [
            "h(v(h(LIB inspector:.5) TIME:.48) h(-source+-angles:.5 program):.32)",
            "h(v(h(looks scopes:.5) color:281 TIME:.26) v(program -nodes:.4):.32)",
            "h(v(h(LIB sound:.5) LOW:.27 h(mixer levels:.5):219) program:.3)",
            "h(captions:320 v(style TIME:.5) program:.32)",
            "h(export:320 v(queue TIME:.4) program:.32)",
        ],
        "",
    ),
    (
        "Large picture",
        [
            "h(v(LIB inspector:.5):310 v(VIEW TIME:245))",
            "h(v(*scopes+looks color:.62):330 v(h(program -nodes:.4) TIME:150))",
            "h(v(LIB sound:.5):310 v(program LOW:170 h(mixer levels:.6):200))",
            "h(*captions+style:330 v(program TIME:245))",
            "h(*export+queue:330 v(program TIME:240))",
        ],
        "",
    ),
    (
        "Small laptop screen",
        [
            "v(h(*media+inspector+effects+transitions+titles+templates:330 VIEW) LOW:245)",
            "v(h(h(program -nodes:.5) *scopes+looks:270) color:250 LOW:120)",
            "v(h(*media+sound+effects+transitions+titles+templates:330 program) LOW:140 h(mixer -levels:.5):200)",
            "h(*captions+style:330 v(program LOW:240))",
            "h(*export+queue:330 v(program LOW:240))",
        ],
        "",
    ),
    (
        "Two screens",
        [
            "v(h(LIB inspector:.42) TIME:.55)",
            "v(h(looks -nodes:.45 scopes:.3) color:300 TIME:.3)",
            "v(h(LIB sound:.42) LOW:.34 h(mixer levels:.62):.3)",
            "h(captions:.36 v(style TIME:.55))",
            "h(export:.4 v(queue TIME:.45))",
        ],
        "VIEW",
    ),
];
const LIB2: &str = "*media+effects+titles+templates";
const TIME2: &str = "h(timeline -graph:.42)";
/// The same for Motion Graphics Pro. Two of the workspaces are never shown there.
pub const GRAPHICS: [Made; 4] = [
    (
        "Standard",
        [
            "v(h(LIB2:290 program inspector:330) TIME2:.44)",
            "v(h(looks:290 h(program -nodes:.45) scopes:330) color:281 TIME2:158)",
            "program",
            "program",
            "h(export:300 v(h(program queue:330) TIME2:249))",
        ],
        "",
    ),
    (
        "Tall timeline",
        [
            "v(h(LIB2:290 program inspector:330) TIME2:.6)",
            "v(h(*scopes+looks:300 h(program -nodes:.45)) color:250 TIME2:.4)",
            "program",
            "program",
            "h(export:300 v(h(program queue:330) TIME2:.45))",
        ],
        "",
    ),
    (
        "Small laptop screen",
        [
            "v(h(*inspector+media+effects+titles+templates:330 program) TIME2:.44)",
            "v(h(h(program -nodes:.5) *scopes+looks:270) color:250 TIME2:120)",
            "program",
            "program",
            "h(*export+queue:330 v(program TIME2:240))",
        ],
        "",
    ),
    (
        "Two screens",
        [
            "v(h(LIB2 inspector:.42) TIME2:.55)",
            "v(h(looks -nodes:.45 scopes:.3) color:300 TIME2:.3)",
            "media",
            "media",
            "h(export:.4 v(queue TIME2:.45))",
        ],
        "program",
    ),
];
/// The layouts of the program that is running.
pub fn layouts() -> &'static [Made] {
    if suite::graphics() { &GRAPHICS } else { &LAYOUTS }
}
fn made(s: &str) -> Node {
    Node::read(
        &[("LIB2", LIB2), ("TIME2", TIME2), ("LIB", LIB), ("TIME", TIME), ("LOW", LOW), ("VIEW", VIEW)]
            .iter()
            .fold(s.to_string(), |s, (a, b)| s.replace(a, b)),
    )
}
impl Default for Desk {
    fn default() -> Self {
        Desk::made("Standard").unwrap()
    }
}
impl Desk {
    /// One of the layouts that come with the app.
    pub fn made(name: &str) -> Option<Desk> {
        layouts().iter().find(|l| l.0 == name).map(Desk::of)
    }
    fn of((_, l, other): &Made) -> Desk {
        let shared = if other.is_empty() { vec![] } else { vec![Win { id: 1, tree: made(other), at: None, max: true }] };
        Desk { spaces: l.map(|s| Space { main: made(s), windows: vec![] }), shared, source: false }
    }
    /// Makes sure that it can be used, for example when it comes from a file.
    pub fn check(&mut self) {
        let mut id = 0;
        let mut taken = vec![];
        let open = |n: &mut Node, taken: &mut Vec<Panel>| {
            for p in n.panels(&|_| true) {
                if taken.contains(&p) {
                    n.take(&[p], true);
                } else {
                    taken.push(p);
                }
            }
        };
        let mut number = |w: &mut Win| {
            id += 1;
            w.id = id;
            // Positions far out are left to the check that knows the screens. These could not even be computed with.
            w.at = w.at.filter(|a| a.iter().all(|v| v.abs() < 100_000) && a[2] > 50 && a[3] > 50);
        };
        self.shared.truncate(12);
        self.shared.iter_mut().for_each(|w| {
            number(w);
            open(&mut w.tree, &mut taken);
        });
        self.shared.retain(|w| w.tree.any(&|_| true));
        for s in &mut self.spaces {
            let mut taken = vec![];
            s.windows.truncate(12);
            for w in &mut s.windows {
                number(w);
                open(&mut w.tree, &mut taken);
            }
            open(&mut s.main, &mut taken);
            s.windows.retain(|w| w.tree.any(&|_| true));
        }
    }
    pub fn windows(&self, w: Workspace) -> impl Iterator<Item = &Win> {
        self.shared.iter().chain(&self.spaces[w as usize].windows)
    }
    pub fn window_mut(&mut self, w: Workspace, id: u32) -> Option<&mut Win> {
        self.shared.iter_mut().chain(&mut self.spaces[w as usize].windows).find(|x| x.id == id)
    }
    pub fn is_shared(&self, k: Key) -> bool {
        self.shared.iter().any(|x| Some(x.id) == k)
    }
    pub fn tree(&self, w: Workspace, k: Key) -> Option<&Node> {
        match k {
            None => Some(&self.spaces[w as usize].main),
            Some(id) => self.windows(w).find(|x| x.id == id).map(|x| &x.tree),
        }
    }
    pub fn tree_mut(&mut self, w: Workspace, k: Key) -> Option<&mut Node> {
        match k {
            None => Some(&mut self.spaces[w as usize].main),
            Some(id) => self.window_mut(w, id).map(|x| &mut x.tree),
        }
    }
    /// What a window that all workspaces have shows is not shown anywhere else.
    fn here(&self, k: Key) -> impl Fn(Panel) -> bool + '_ {
        let own = self.is_shared(k);
        move |p| own || !self.shared.iter().any(|x| x.tree.open(p))
    }
    pub fn plan(&self, w: Workspace, k: Key, r: Rect) -> Plan {
        self.tree(w, k).map_or_else(Plan::default, |t| t.plan(r, &self.here(k)))
    }
    pub fn least(&self, w: Workspace, k: Key) -> Vec2 {
        self.tree(w, k).map_or(Vec2::ZERO, |t| t.least(&self.here(k)))
    }
    pub fn panels(&self, w: Workspace, k: Key) -> Vec<Panel> {
        self.tree(w, k).map_or(vec![], |t| t.panels(&self.here(k)))
    }
    pub fn fronts(&self, w: Workspace, k: Key) -> Vec<Panel> {
        self.tree(w, k).map_or(vec![], |t| t.fronts(&self.here(k)))
    }
    fn keys(&self, w: Workspace) -> Vec<Key> {
        self.windows(w).map(|x| Some(x.id)).chain([None]).collect()
    }
    /// The window where it is open, also behind others.
    pub fn where_is(&self, w: Workspace, p: Panel) -> Option<Key> {
        self.keys(w).into_iter().find(|k| self.panels(w, *k).contains(&p))
    }
    /// Whether somebody can see it.
    pub fn seen(&self, w: Workspace, p: Panel) -> bool {
        self.keys(w).into_iter().any(|k| self.fronts(w, k).contains(&p))
    }
    /// Whether this workspace has a place for it.
    pub fn knows(&self, w: Workspace, p: Panel) -> bool {
        self.keys(w).into_iter().any(|k| self.tree(w, k).is_some_and(|t| t.knows(p)))
    }
    /// Opens a panel where it was the last time, or brings it to the front.
    pub fn show(&mut self, w: Workspace, p: Panel) -> Key {
        let open = self.where_is(w, p);
        let k = open.or_else(|| [None].into_iter().chain(self.keys(w)).find(|k| self.tree(w, *k).is_some_and(|t| t.knows(p))));
        if let Some(k) = k
            && let Some(g) = self.tree_mut(w, k).and_then(|t| t.group_mut(p))
        {
            g.tabs.iter_mut().filter(|t| t.0 == p).for_each(|t| t.1 = true);
            g.on = Some(p);
            self.tidy();
            return k;
        }
        let there = self.panels(w, None);
        let near = p.home().iter().find(|n| there.contains(&n.0));
        let t = match near {
            Some((n, None)) => Target::With(*n, None),
            // Its real size is not known here, and it only sets a limit.
            Some((n, Some(s))) => Target::Beside(*n, *s, s.along(vec2(900.0, 560.0))),
            None => Target::Edge(Side::Right, 1000.0),
        };
        self.spaces[w as usize].main.put(Group { tabs: vec![(p, true)], on: Some(p) }, t);
        self.tidy();
        None
    }
    pub fn hide(&mut self, w: Workspace, p: Panel) {
        // Below a window that all workspaces have, it can be open a second time.
        while let Some(t) = self.where_is(w, p).and_then(|k| self.tree_mut(w, k)) {
            t.take(&[p], true);
        }
        self.tidy();
    }
    fn tidy(&mut self) {
        self.shared.retain(|x| x.tree.any(&|_| true));
        for s in &mut self.spaces {
            s.main.tidy();
            s.windows.iter_mut().for_each(|x| x.tree.tidy());
            s.windows.retain(|x| x.tree.any(&|_| true));
        }
        self.shared.iter_mut().for_each(|x| x.tree.tidy());
    }
    /// Moves panels, also from one window to another.
    pub fn drop(&mut self, w: Workspace, l: &[Panel], from: Key, to: Key, t: Target) {
        if let Target::With(p, _) | Target::Beside(p, ..) = t
            && l.contains(&p)
        {
            return;
        }
        let same = from == to;
        let on = self.tree(w, from).and_then(|t| t.of(*l.first()?)?.on).filter(|p| l.contains(p));
        // The main window remembers where they were, so that they can come back.
        let Some(tree) = self.tree_mut(w, from) else { return };
        let mut tabs = tree.take(l, !same && from.is_none());
        tabs.iter_mut().for_each(|t| t.1 = true);
        if tabs.is_empty() {
            return;
        }
        for k in self.keys(w) {
            if let Some(tree) = self.tree_mut(w, k) {
                let l: Vec<Panel> = l.iter().filter(|p| tree.open(**p)).copied().collect();
                tree.take(&l, true);
            }
        }
        let Some(tree) = self.tree_mut(w, to) else { return };
        tree.take(l, false);
        tree.put(Group { on: on.or(Some(tabs[0].0)), tabs }, t);
        self.tidy();
    }
    /// Gives panels a window of their own.
    pub fn take_out(&mut self, w: Workspace, l: &[Panel], from: Key, at: Option<[i32; 4]>) -> u32 {
        let all = self.shared.iter().chain(self.spaces.iter().flat_map(|s| &s.windows));
        let id = all.map(|x| x.id).max().unwrap_or(0) + 1;
        self.spaces[w as usize].windows.push(Win { id, tree: Node::default(), at, max: false });
        let Some(first) = l.first() else { return id };
        self.drop(w, l, from, Some(id), Target::Edge(Side::Right, first.want().x));
        id
    }
    /// Closes a window, and puts its panels back into the main one.
    pub fn put_back(&mut self, w: Workspace, id: u32) {
        let l = self.panels(w, Some(id));
        let front = self.fronts(w, Some(id));
        self.shared.retain(|x| x.id != id);
        self.spaces[w as usize].windows.retain(|x| x.id != id);
        for p in l.iter().chain(&front) {
            self.show(w, *p);
        }
    }
    /// Takes a panel out of its window, and opens it in the main one.
    pub fn bring(&mut self, w: Workspace, p: Panel) {
        let k = self.where_is(w, p).filter(|k| k.is_some());
        if let Some(t) = k.and_then(|k| self.tree_mut(w, k)) {
            t.take(&[p], false);
        }
        self.tidy();
        self.show(w, p);
    }
    /// Lets a window stay in every workspace, or only in this one.
    pub fn share(&mut self, w: Workspace, id: u32) {
        let own = &mut self.spaces[w as usize].windows;
        if let Some(i) = own.iter().position(|x| x.id == id) {
            let x = own.remove(i);
            self.shared.push(x);
        } else if let Some(i) = self.shared.iter().position(|x| x.id == id) {
            let x = self.shared.remove(i);
            // Here, what it shows must not be open twice.
            let l = x.tree.panels(&|_| true);
            for y in &mut own.iter_mut().map(|y| &mut y.tree).chain([&mut self.spaces[w as usize].main]) {
                l.iter().filter(|p| y.open(**p)).copied().collect::<Vec<_>>().iter().for_each(|p| _ = y.take(&[*p], true));
            }
            self.spaces[w as usize].windows.push(x);
            self.tidy();
        }
    }
    /// The source monitor closes when nothing is in it, unless somebody opened it to stay.
    pub fn close_source(&mut self) {
        if !self.source {
            for w in SPACES {
                self.hide(w, Panel::Source);
            }
        }
    }
}
const SPACES: [Workspace; 5] = [Workspace::Edit, Workspace::Color, Workspace::Audio, Workspace::Captions, Workspace::Deliver];
/// A layout with a name.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    pub desk: Desk,
}
/// Settings that cannot be read must not take the others with them.
pub fn read<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: Here = &|_| true;
    fn text(n: &Node) -> String {
        let mut o = String::new();
        n.write(&mut o);
        o
    }
    fn body(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 34.0), vec2(w, h - 34.0))
    }
    /// Nothing overlaps, nothing is left out, and every panel is large enough when there is room.
    fn whole(d: &Desk, w: Workspace, k: Key, r: Rect) {
        let o = d.plan(w, k, r);
        let tree = text(d.tree(w, k).unwrap());
        let area = |r: &Rect| r.width() as f64 * r.height() as f64;
        let all: Vec<Rect> = o.spots.iter().map(|s| s.r).chain(o.bars.iter().map(|b| b.r)).collect();
        let sum: f64 = all.iter().map(area).sum();
        assert!(o.spots.is_empty() || (area(&r) - sum).abs() < 2.0, "{} missing in {tree} at {r:?}", area(&r) - sum);
        for (i, a) in all.iter().enumerate() {
            assert!(r.expand(0.1).contains_rect(*a) && a.width() > 0.0 && a.height() > 0.0, "{a:?} in {tree}");
            for b in &all[i + 1..] {
                let x = a.intersect(*b);
                assert!(x.width() < 0.1 || x.height() < 0.1, "{a:?} covers {b:?} in {tree}");
            }
        }
        let least = d.least(w, k);
        if least.x <= r.width() && least.y <= r.height() {
            for s in &o.spots {
                let need = s.on.least();
                assert!(s.r.width() >= need.x - 1.0 && s.r.height() >= need.y - 1.0, "{:?} has only {:?} in {tree}", s.on, s.r.size());
            }
        }
    }
    fn sound(d: &Desk) {
        for w in SPACES {
            let mut l = vec![];
            for k in d.keys(w) {
                for p in d.panels(w, k) {
                    assert!(!l.contains(&p), "{p:?} is open twice in {w:?}: {d:?}");
                    l.push(p);
                }
                let t = d.tree(w, k).unwrap();
                assert!(Node::read(&text(t)) == *t, "{} is read as {}", text(t), text(&Node::read(&text(t))));
                // What it has can be in a window of all workspaces for now, and comes back after that.
                assert!(k.is_none() || t.any(&|_| true), "an empty window stays");
            }
        }
    }
    #[test]
    fn layouts_fill_the_window() {
        for l0 in LAYOUTS.iter().chain(&GRAPHICS) {
            let (name, mut d) = (l0.0, Desk::of(l0));
            let before = d.clone();
            d.check();
            assert!(d == before, "{name} is not in order");
            sound(&d);
            for w in SPACES {
                for (x, y) in [(1440.0, 860.0), (1366.0, 728.0), (1920.0, 1040.0), (3840.0, 2100.0), (900.0, 560.0), (300.0, 200.0)] {
                    d.keys(w).iter().for_each(|k| whole(&d, w, *k, body(x, y)));
                }
                // They must fit on a small laptop.
                let l = d.least(w, None);
                assert!(l.x <= 1280.0 && l.y <= 686.0, "{name} {w:?} needs {l:?}");
                if GRAPHICS.iter().any(|g| std::ptr::eq(g, l0)) && matches!(w, Workspace::Audio | Workspace::Captions) {
                    continue;
                }
                assert!(d.where_is(w, Panel::Program).is_some() && d.where_is(w, Panel::Timeline).is_some(), "{name} {w:?}");
                for p in d.panels(w, None) {
                    d.show(w, p);
                }
            }
        }
        let o = Desk::default().plan(Workspace::Edit, None, body(1440.0, 860.0));
        let of = |p| o.spots.iter().find(|s| s.on == p).unwrap().r.size();
        assert_eq!((of(Panel::Media).x, of(Panel::Inspector).x, of(Panel::Timeline).y), (300.0, 330.0, 365.0));
        assert_eq!(of(Panel::Program), vec2(1440.0 - 300.0 - 330.0 - 8.0, 860.0 - 34.0 - 365.0 - 4.0));
    }
    #[test]
    fn a_closed_panel_comes_back_to_its_place() {
        let (mut d, w) = (Desk::default(), Workspace::Edit);
        let size = |d: &Desk, p: Panel| d.plan(w, None, body(1440.0, 860.0)).spots.iter().find(|s| s.on == p).map(|s| s.r);
        let old = size(&d, Panel::Inspector);
        d.hide(w, Panel::Inspector);
        assert!(!d.seen(w, Panel::Inspector) && size(&d, Panel::Inspector).is_none());
        assert_eq!(size(&d, Panel::Program).unwrap().right(), 1440.0);
        d.show(w, Panel::Inspector);
        assert_eq!(size(&d, Panel::Inspector), old);
        // The source monitor shares the room of the picture, and leaves again when it is empty.
        d.show(w, Panel::Source);
        let (s, p) = (size(&d, Panel::Source).unwrap(), size(&d, Panel::Program).unwrap());
        assert!((s.width() - p.width()).abs() < 5.0 && s.right() < p.left());
        d.close_source();
        assert!(!d.seen(w, Panel::Source));
        // What this workspace never had finds a place, and other workspaces don't change.
        let color = d.spaces[1].clone();
        d.show(w, Panel::Scopes);
        assert!(d.seen(w, Panel::Scopes) && !d.seen(w, Panel::Inspector) && d.where_is(w, Panel::Inspector) == Some(None));
        assert_eq!(d.spaces[1], color);
    }
    #[test]
    fn panels_move_between_windows() {
        let (mut d, w) = (Desk::default(), Workspace::Edit);
        let id = d.take_out(w, &[Panel::Timeline], None, Some([5, 6, 700, 300]));
        assert_eq!((d.where_is(w, Panel::Timeline), d.panels(w, Some(id))), (Some(Some(id)), vec![Panel::Timeline]));
        d.drop(w, &[Panel::Meter], None, Some(id), Target::Beside(Panel::Timeline, Side::Left, 700.0));
        assert_eq!(d.panels(w, Some(id)), [Panel::Meter, Panel::Timeline]);
        // In every workspace, the main window makes room for what the shared one shows.
        assert!(d.where_is(Workspace::Color, Panel::Timeline) == Some(None));
        d.share(w, id);
        assert!(d.where_is(Workspace::Color, Panel::Timeline) == Some(Some(id)));
        sound(&d);
        d.share(Workspace::Color, id);
        assert!(d.where_is(w, Panel::Timeline).is_none() && d.where_is(Workspace::Color, Panel::Meter) == Some(Some(id)));
        sound(&d);
        d.put_back(Workspace::Color, id);
        assert_eq!(d.where_is(Workspace::Color, Panel::Timeline), Some(None));
        assert_eq!(d.spaces[1], Desk::default().spaces[1], "everything is where it was");
        d.show(w, Panel::Timeline);
        d.show(w, Panel::Meter);
        assert_eq!(d, Desk::default());
        // The last panel takes its window along.
        let id = d.take_out(w, &[Panel::Program], None, None);
        d.hide(w, Panel::Program);
        assert!(d.tree(w, Some(id)).is_none() && d.where_is(w, Panel::Program).is_none());
    }
    #[test]
    fn a_bar_moves_only_its_neighbors() {
        let (mut d, w, r) = (Desk::default(), Workspace::Edit, body(1440.0, 860.0));
        let of = |d: &Desk, p: Panel| d.plan(w, None, r).spots.iter().find(|s| s.on == p).unwrap().r;
        let bar = |d: &Desk, i: usize| d.plan(w, None, r).bars[i].clone();
        let i = d.plan(w, None, r).bars.iter().position(|b| b.r.left() == 300.0).unwrap();
        let pull = |d: &mut Desk, by: f32| {
            let b = bar(d, i);
            d.tree_mut(w, None).unwrap().pull(&b, by);
        };
        pull(&mut d, 60.0);
        assert_eq!((of(&d, Panel::Media).width(), of(&d, Panel::Inspector).width()), (360.0, 330.0));
        // It stops where a panel would get too small.
        for _ in 0..3 {
            pull(&mut d, -500.0);
        }
        assert_eq!(of(&d, Panel::Media).width(), 190.0);
        pull(&mut d, 5000.0);
        assert_eq!(of(&d, Panel::Program).width(), 250.0);
        whole(&d, w, None, r);
    }
    #[test]
    fn nonsense_is_survived() {
        let deep = "h(".repeat(500) + "media" + &")".repeat(500);
        for s in ["", "h(", "v()", "media+media+nothing", "h(media:NaN program:-4 v(x))", "+++", ":::", "h(media:1e99)", "é(ü)", &deep] {
            let n = Node::read(s);
            assert!(Node::read(&text(&n)) == n, "{s}");
            n.plan(body(800.0, 600.0), ALL);
        }
        let s = r#"{"spaces":[{"main":"media"},{"main":"media","windows":[{"tree":"media+program","at":[2000000000,0,1,1]},{"tree":""}]},{"main":""},{"main":""},{"main":""}]}"#;
        let mut d: Desk = serde_json::from_str(s).unwrap();
        d.check();
        sound(&d);
        assert_eq!(d.where_is(Workspace::Color, Panel::Media), Some(Some(1)));
        let p: crate::prefs::Prefs = serde_json::from_str(r#"{"desk":{"spaces":3},"layouts":7,"volume":0.25}"#).unwrap();
        assert!(p.desk == Desk::default() && p.layouts.is_empty() && p.volume == 0.25);
        let q: crate::prefs::Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert!(p == q);
    }
    /// Whatever somebody drags wherever, no panel is lost or doubled, and the window stays full.
    #[test]
    fn panels_can_be_dragged_anywhere() {
        let mut seed = 7u64;
        let mut roll = move |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom];
        for round in 0..60 {
            let mut d = Desk::made(LAYOUTS[round % LAYOUTS.len()].0).unwrap();
            for _ in 0..150 {
                let w = SPACES[roll(5)];
                let keys = d.keys(w);
                let from = keys[roll(keys.len())];
                let there = d.panels(w, from);
                let before: Vec<Panel> = keys.iter().flat_map(|k| d.panels(w, *k)).collect();
                match (roll(12), there.is_empty()) {
                    (0, _) => {
                        let p = Panel::ALL[roll(Panel::ALL.len())];
                        d.show(w, p);
                        assert!(d.seen(w, p));
                    }
                    (_, true) => {}
                    (1, _) => {
                        let p = there[roll(there.len())];
                        d.hide(w, p);
                        assert!(d.where_is(w, p).is_none());
                    }
                    (2, _) => _ = d.take_out(w, &[there[roll(there.len())]], from, None),
                    (3, _) => {
                        if let Some(id) = from {
                            if roll(2) == 0 { d.put_back(w, id) } else { d.share(w, id) }
                        }
                    }
                    (4, _) => {
                        let bars = d.plan(w, from, body(1440.0, 860.0)).bars;
                        if !bars.is_empty() {
                            let b = &bars[roll(bars.len())];
                            d.tree_mut(w, from).unwrap().pull(b, roll(900) as f32 - 450.0);
                        }
                    }
                    _ => {
                        // One panel, or all of a place.
                        let spots = d.plan(w, from, body(1440.0, 860.0)).spots;
                        let s = &spots[roll(spots.len())];
                        let l = if roll(2) == 0 { s.tabs.clone() } else { vec![s.on] };
                        let to = keys[roll(keys.len())];
                        let near = d.panels(w, to);
                        if near.is_empty() {
                            continue;
                        }
                        let near = near[roll(near.len())];
                        let t = match roll(3) {
                            0 => Target::With(near, Some(roll(4))),
                            1 => Target::Beside(near, sides[roll(4)], 300.0),
                            _ => Target::Edge(sides[roll(4)], 900.0),
                        };
                        d.drop(w, &l, from, to, t);
                        let after: Vec<Panel> = d.keys(w).iter().flat_map(|k| d.panels(w, *k)).collect();
                        assert!(before.len() == after.len() && before.iter().all(|p| after.contains(p)), "{l:?} {t:?}\n{d:?}");
                    }
                }
                sound(&d);
                for k in d.keys(w) {
                    whole(&d, w, k, body(1440.0, 860.0));
                    whole(&d, w, k, body(700.0, 400.0));
                }
            }
        }
    }
}
