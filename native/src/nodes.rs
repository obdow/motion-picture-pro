//! The nodes of a color grade: how they are joined, and how the picture runs through them.
//! A grade always has at least one node. Every line leads to a node that exists, and none leads in a circle.
use crate::model::*;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

names!(NodeKind { Color = "color", Together = "together", Layers = "layers" });
impl NodeKind {
    /// Joins the results of several nodes.
    pub fn joins(self) -> bool {
        self != NodeKind::Color
    }
}
/// Where a node gets a picture from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    /// A node, or nothing for the picture of the clip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<Id>,
    /// How a layer is laid over those below, and how strong it is.
    pub blend: Blend,
    pub mix: f64,
}
impl Default for Input {
    fn default() -> Self {
        Input { node: None, blend: Blend::Normal, mix: 100.0 }
    }
}
impl Input {
    pub fn of(node: Option<Id>) -> Self {
        Input { node, ..Default::default() }
    }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Node {
    pub id: Id,
    pub name: String,
    pub kind: NodeKind,
    pub enabled: bool,
    /// One for a color node. For the others, the first is the lowest layer.
    pub from: Vec<Input>,
    /// Where it was put by hand, in steps: along the flow, and across.
    pub at: [f64; 2],
    pub primary: Primary,
    pub curves: Curves,
    pub secondaries: Vec<Secondary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<Id>,
    pub lut_mix: f64,
    /// Limits the node to a part of the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<Id>,
    pub mask_invert: bool,
    /// How much of the change is used, in percent.
    pub strength: Param,
}
impl Default for Node {
    fn default() -> Self {
        Node {
            id: "n1".into(),
            name: String::new(),
            kind: NodeKind::Color,
            enabled: true,
            from: vec![Input::default()],
            at: [0.0; 2],
            primary: Primary::default(),
            curves: Curves::default(),
            secondaries: vec![],
            lut: None,
            lut_mix: 100.0,
            mask: None,
            mask_invert: false,
            strength: 100.0.into(),
        }
    }
}
/// Numeric settings of a node: those of `Primary`, then the strength.
impl Node {
    pub fn params(&self) -> Vec<&Param> {
        self.primary.params().into_iter().chain([&self.strength]).collect()
    }
    pub fn params_mut(&mut self) -> Vec<&mut Param> {
        self.primary.params_mut().into_iter().chain([&mut self.strength]).collect()
    }
    /// It changes nothing, so it can be left out.
    pub fn idle(&self) -> bool {
        !self.enabled || !self.kind.joins() && !self.selects() && self.even()
    }
    fn selects(&self) -> bool {
        self.secondaries.iter().any(|s| s.enabled)
    }
    /// Nothing changes apart from the color selections.
    fn even(&self) -> bool {
        let n = Node::default();
        self.lut.is_none() && self.primary == n.primary && self.curves == n.curves
    }
    /// It changes only the colors that are selected.
    pub fn only_selected(&self) -> bool {
        self.enabled && self.selects() && self.even()
    }
    /// The same node with everything back to normal.
    pub fn bare(&self) -> Node {
        let n =
            Node { id: self.id.clone(), name: self.name.clone(), kind: self.kind, from: self.from.clone(), at: self.at, ..Node::default() };
        // A mask, and how strong a LUT is, do nothing alone.
        Node { mask: self.mask.clone(), mask_invert: self.mask_invert, lut_mix: self.lut_mix, ..n }
    }
    /// Its place and its lines stay, and everything else is as if it were new.
    pub fn fresh(&self) -> Node {
        Node { mask: None, mask_invert: false, lut_mix: 100.0, ..self.bare() }
    }
    /// Takes over the colors of another node, but not its place.
    pub fn take(&mut self, o: &Node) {
        *self = Node { id: self.id.clone(), name: self.name.clone(), from: std::mem::take(&mut self.from), at: self.at, ..o.clone() };
    }
}

#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grade {
    pub enabled: bool,
    pub nodes: Vec<Node>,
    /// The node whose picture leaves the grade.
    pub out: Id,
    /// The color selection that is shown instead of the result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<Id>,
    /// The nodes stay where they were put, instead of being arranged by the app.
    pub placed: bool,
}
impl Default for Grade {
    fn default() -> Self {
        Grade::one(Node::default())
    }
}
/// Ready-made looks, and grades from before there were nodes, hold the settings of a single one.
impl<'de> Deserialize<'de> for Grade {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(default)]
        struct Raw {
            enabled: bool,
            nodes: Vec<Node>,
            out: Id,
            show: Option<Id>,
            placed: bool,
        }
        impl Default for Raw {
            fn default() -> Self {
                Raw { enabled: true, nodes: vec![], out: "".into(), show: None, placed: false }
            }
        }
        let v = serde_json::Value::deserialize(d)?;
        let e = serde::de::Error::custom::<serde_json::Error>;
        let r = Raw::deserialize(&v).map_err(e)?;
        let mut g = if v.get("nodes").is_some() {
            Grade { enabled: r.enabled, nodes: r.nodes, out: r.out, show: r.show, placed: r.placed }
        } else {
            Grade { enabled: r.enabled, ..Grade::one(Node { enabled: true, ..Node::deserialize(&v).map_err(e)? }) }
        };
        g.repair();
        Ok(g)
    }
}
/// What a drawing of the nodes needs to know: how far along each lies, and how far across.
pub type Places = HashMap<Id, [f64; 2]>;

impl Grade {
    pub fn one(n: Node) -> Self {
        Grade { enabled: true, out: n.id.clone(), nodes: vec![n], show: None, placed: false }
    }
    pub fn node(&self, id: &Id) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == *id)
    }
    pub fn node_mut(&mut self, id: &Id) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == *id)
    }
    /// The node with this name in this grade, or the one that is most like it: the last that changes colors.
    pub fn near(&self, id: Option<&Id>) -> &Node {
        id.and_then(|i| self.node(i)).unwrap_or_else(|| {
            let mut n = self.node(&self.out).unwrap_or(&self.nodes[0]);
            for _ in 0..self.nodes.len() {
                match n.from.first().and_then(|i| self.node(i.node.as_ref()?)) {
                    Some(m) if n.kind.joins() => n = m,
                    _ => break,
                }
            }
            n
        })
    }
    /// What a node is called when nobody named it.
    pub fn title(&self, n: &Node) -> String {
        if !n.name.is_empty() {
            return n.name.clone();
        }
        let i = self.nodes.iter().filter(|m| m.kind == n.kind).position(|m| m.id == n.id).unwrap_or(0) + 1;
        match n.kind {
            NodeKind::Color => format!("Node {i}"),
            NodeKind::Together => "Side by side".into(),
            NodeKind::Layers => "Layers".into(),
        }
    }
    fn fresh(&self) -> Id {
        let n = self.nodes.iter().filter_map(|n| n.id.strip_prefix('n')?.parse::<u32>().ok()).max().unwrap_or(0);
        format!("n{}", n + 1).as_str().into()
    }
    /// Does the picture of `a` come from `b`, however far back?
    pub fn follows(&self, a: &Id, b: &Id) -> bool {
        let mut left = vec![a.clone()];
        let mut seen = std::collections::HashSet::new();
        while let Some(i) = left.pop() {
            if i == *b {
                return true;
            }
            if seen.insert(i.clone())
                && let Some(n) = self.node(&i)
            {
                left.extend(n.from.iter().filter_map(|x| x.node.clone()));
            }
        }
        false
    }
    /// Makes sure of everything that the rest relies on. Files can hold anything.
    fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.nodes.retain(|n| !n.id.is_empty() && seen.insert(n.id.clone()));
        if self.nodes.is_empty() {
            self.nodes.push(Node::default());
        }
        for i in 0..self.nodes.len() {
            let mut from = std::mem::take(&mut self.nodes[i].from);
            let id = self.nodes[i].id.clone();
            for f in &mut from {
                if f.node.as_ref().is_some_and(|n| self.node(n).is_none() || self.follows(n, &id)) {
                    f.node = None;
                }
            }
            if !self.nodes[i].kind.joins() {
                from.truncate(1);
            }
            if from.is_empty() {
                from.push(Input::default());
            }
            self.nodes[i].from = from;
        }
        if self.node(&self.out).is_none() {
            self.out = self.nodes.last().unwrap().id.clone();
        }
    }
    /// Everything that took its picture from `old` takes it from `new`, except one node.
    fn redirect(&mut self, old: &Id, new: Option<&Id>, but: &Id) {
        for n in self.nodes.iter_mut().filter(|n| n.id != *but) {
            n.from.iter_mut().filter(|i| i.node.as_ref() == Some(old)).for_each(|i| i.node = new.cloned());
        }
        if self.out == *old
            && let Some(n) = new
        {
            self.out = n.clone();
        }
    }
    /// Puts a new node into the grade, close to another one.
    fn put(&mut self, n: Node, by: &Id, step: [f64; 2]) -> Id {
        let id = self.fresh();
        let mut at = self.node(by).map_or([0.0; 2], |n| [n.at[0] + step[0], n.at[1] + step[1]]);
        while self.nodes.iter().any(|m| (m.at[0] - at[0]).abs() < 0.6 && (m.at[1] - at[1]).abs() < 0.6) {
            at[1] += 1.0;
        }
        self.nodes.push(Node { id: id.clone(), at, ..n });
        id
    }
    /// A node that works on the result of another.
    pub fn add_after(&mut self, id: &Id) -> Id {
        let n = self.put(Node { from: vec![Input::of(Some(id.clone()))], ..Node::default() }, id, [1.0, 0.0]);
        self.redirect(id, Some(&n), &n);
        n
    }
    /// A node that works before another.
    pub fn add_before(&mut self, id: &Id) -> Id {
        let Some(from) = self.node(id).and_then(|n| n.from.first().cloned()) else { return id.clone() };
        let n = self.put(Node { from: vec![Input::of(from.node)], ..Node::default() }, id, [-1.0, 0.0]);
        if let Some(i) = self.node_mut(id).and_then(|m| m.from.first_mut()) {
            i.node = Some(n.clone());
        }
        n
    }
    /// A node that gets the same picture as another, and a node that joins both.
    pub fn add_beside(&mut self, id: &Id, kind: NodeKind) -> Id {
        let Some(old) = self.node(id).cloned() else { return id.clone() };
        // A node that joins others gets one more. Only then the new one starts from where they all start.
        let (join, from) = if old.kind == kind {
            (Some(id.clone()), self.common(&old))
        } else {
            let user = self.nodes.iter().find(|n| n.kind == kind && n.from.iter().any(|i| i.node.as_ref() == Some(id)));
            let from = if old.kind.joins() { self.common(&old) } else { old.from.first().and_then(|i| i.node.clone()) };
            (user.map(|n| n.id.clone()), from)
        };
        let n = self.put(Node { from: vec![Input::of(from)], ..Node::default() }, id, [0.0, 1.0]);
        match join {
            Some(j) => self.node_mut(&j).unwrap().from.push(Input::of(Some(n.clone()))),
            None => {
                let from = [id, &n].map(|i| Input::of(Some(i.clone()))).to_vec();
                let j = self.put(Node { kind, from, ..Node::default() }, id, [1.0, 0.0]);
                self.redirect(id, Some(&j), &j);
            }
        }
        n
    }
    /// The last node that all inputs of a node have behind them. Nothing means the picture of the clip.
    pub fn common(&self, n: &Node) -> Option<Id> {
        let mut at = n.from.first()?.node.clone();
        // Past everything that not all of them share.
        while let Some(i) = at {
            if n.from.iter().all(|f| f.node.as_ref().is_some_and(|f| self.follows(f, &i))) && self.passes(n, &i) {
                return Some(i);
            }
            let m = self.node(&i)?;
            at = if m.kind.joins() { self.common(m) } else { m.from.first()?.node.clone() };
        }
        None
    }
    /// Is there no way from the clip to `n` around `i`?
    fn passes(&self, n: &Node, i: &Id) -> bool {
        n.from.iter().all(|f| match &f.node {
            None => false,
            Some(f) => f == i || self.node(f).is_some_and(|m| self.passes(m, i)),
        })
    }
    /// Takes a node out. What came before it goes on to where it led.
    pub fn remove(&mut self, id: &Id) {
        let Some(n) = self.node(id).cloned() else { return };
        if self.nodes.iter().filter(|m| !m.kind.joins()).count() == 1 && !n.kind.joins() {
            // The last one stays, without its settings.
            *self = Grade { enabled: self.enabled, ..Grade::one(Node::default()) };
            return;
        }
        // One of several that are joined leaves without its share. Its line would only bring the start twice.
        for m in self.nodes.iter_mut().filter(|m| m.kind.joins()) {
            if m.from.len() > 1 {
                m.from.retain(|i| i.node.as_ref() != Some(id));
            }
        }
        let before = n.from.first().and_then(|i| i.node.clone());
        self.redirect(id, before.as_ref(), id);
        self.nodes.retain(|m| m.id != *id);
        if self.out == *id {
            // It was the only one on the way out.
            let first = self.nodes.iter().find(|m| !m.kind.joins()).unwrap().id.clone();
            self.out = first;
        }
        // Joining one picture is no joining.
        if let Some(j) = self.nodes.iter().find(|m| m.kind.joins() && m.from.len() < 2).map(|m| m.id.clone()) {
            self.remove(&j);
        }
    }
    /// Draws a line from a node, or from the clip, to an input of another. `slot` past the end is a new input.
    pub fn connect(&mut self, from: Option<&Id>, to: &Id, slot: usize) -> bool {
        if from.is_some_and(|f| self.node(f).is_none() || self.follows(f, to)) {
            return false;
        }
        let Some(n) = self.node_mut(to) else { return false };
        if slot < n.from.len() {
            n.from[slot].node = from.cloned();
        } else if n.kind.joins() {
            n.from.push(Input::of(from.cloned()));
        } else {
            n.from = vec![Input::of(from.cloned())];
        }
        true
    }
    /// Puts a new node into a line.
    pub fn add_on(&mut self, to: &Id, slot: usize) -> Option<Id> {
        let from = self.node(to)?.from.get(slot)?.node.clone();
        let n = self.put(Node { from: vec![Input::of(from)], ..Node::default() }, to, [-1.0, 0.0]);
        self.node_mut(to)?.from[slot].node = Some(n.clone());
        Some(n)
    }
    /// Takes a line away. A color node then starts from the clip.
    pub fn cut(&mut self, to: &Id, slot: usize) {
        let Some(n) = self.node_mut(to) else { return };
        if n.kind.joins() && n.from.len() > 1 && slot < n.from.len() {
            n.from.remove(slot);
        } else if let Some(i) = n.from.get_mut(slot) {
            i.node = None;
        }
    }
    /// Puts the nodes of another grade behind the last one.
    pub fn append(&mut self, o: &Grade) {
        let mut new: HashMap<Id, Id> = HashMap::new();
        let end = self.out.clone();
        let base = self.nodes.iter().map(|n| n.at[0]).fold(0.0, f64::max) + 1.0;
        for n in &o.nodes {
            let id = self.fresh();
            new.insert(n.id.clone(), id.clone());
            self.nodes.push(Node { id, at: [n.at[0] + base, n.at[1]], ..n.clone() });
        }
        for n in self.nodes.iter_mut().filter(|n| new.values().any(|i| *i == n.id)) {
            for i in &mut n.from {
                i.node = Some(i.node.as_ref().and_then(|i| new.get(i)).unwrap_or(&end).clone());
            }
        }
        self.out = new[&o.out].clone();
    }
    /// The nodes that make an input of `n` different from what all its inputs begin with.
    pub fn branch(&self, n: &Node, i: &Input) -> Vec<&Node> {
        let base = self.common(n);
        let mut left: Vec<&Id> = i.node.iter().collect();
        let mut l: Vec<&Node> = vec![];
        while let Some(i) = left.pop() {
            if base.as_ref() == Some(i) || l.iter().any(|n| n.id == *i) {
                continue;
            }
            if let Some(n) = self.node(i) {
                l.push(n);
                left.extend(n.from.iter().filter_map(|f| f.node.as_ref()));
            }
        }
        l
    }
    /// Where every node lies: where it was put, or in the order of the flow with branches beside each other.
    pub fn places(&self) -> Places {
        if self.placed {
            return self.nodes.iter().map(|n| (n.id.clone(), n.at)).collect();
        }
        let mut l = Places::new();
        fn depth(g: &Grade, i: &Id, l: &mut HashMap<Id, f64>) -> f64 {
            if let Some(d) = l.get(i) {
                return *d;
            }
            let d =
                g.node(i).map_or(0.0, |n| n.from.iter().map(|f| f.node.as_ref().map_or(0.0, |f| depth(g, f, l) + 1.0)).fold(0.0, f64::max));
            l.insert(i.clone(), d);
            d
        }
        let mut deep = HashMap::new();
        for n in &self.nodes {
            depth(self, &n.id, &mut deep);
        }
        // From the end back: the first input goes straight on, the others beside it.
        fn lay(g: &Grade, i: &Id, across: f64, deep: &HashMap<Id, f64>, l: &mut Places) -> f64 {
            if l.contains_key(i) {
                return across;
            }
            let Some(n) = g.node(i) else { return across };
            l.insert(i.clone(), [deep[i], across]);
            let mut next = across;
            let mut most = across;
            for f in n.from.iter().filter_map(|f| f.node.as_ref()).filter(|f| g.node(f).is_some()) {
                if l.contains_key(f) {
                    continue;
                }
                most = lay(g, f, next, deep, l).max(most);
                next = most + 1.0;
            }
            most
        }
        let mut most = lay(self, &self.out, 0.0, &deep, &mut l);
        for n in &self.nodes {
            if !l.contains_key(&n.id) {
                most = lay(self, &n.id, most + 1.0, &deep, &mut l);
            }
        }
        l
    }
    /// Keeps the places that the nodes have now, because one of them is moved by hand.
    pub fn hold(&mut self) {
        if !self.placed {
            let l = self.places();
            self.nodes.iter_mut().for_each(|n| n.at = l[&n.id]);
            self.placed = true;
        }
    }
    /// The nodes that the result really goes through, each after those it needs.
    pub fn order(&self) -> Vec<&Node> {
        fn go<'a>(g: &'a Grade, i: &Id, l: &mut Vec<&'a Node>) {
            if l.iter().any(|n| n.id == *i) {
                return;
            }
            let Some(n) = g.node(i) else { return };
            n.from.iter().filter_map(|f| f.node.as_ref()).for_each(|f| go(g, f, l));
            l.push(n);
        }
        let mut l = vec![];
        // A selection that is shown may lie beside the way.
        let shown = self.show.as_ref().and_then(|s| self.nodes.iter().find(|n| n.secondaries.iter().any(|x| x.id == *s)));
        go(self, shown.map_or(&self.out, |n| &n.id), &mut l);
        l
    }
    pub fn luts(&self) -> impl Iterator<Item = &Id> {
        self.nodes.iter().filter_map(|n| n.lut.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(g: &Grade) {
        assert!(!g.nodes.is_empty() && g.node(&g.out).is_some());
        assert!(g.nodes.iter().any(|n| !n.kind.joins()));
        for n in &g.nodes {
            assert!(!n.from.is_empty() && (n.kind.joins() || n.from.len() == 1), "{g:?}");
            for f in n.from.iter().filter_map(|f| f.node.as_ref()) {
                assert!(g.node(f).is_some() && !g.follows(f, &n.id), "{g:?}");
            }
        }
        let p = g.places();
        assert_eq!(p.len(), g.nodes.len());
        let mut c = g.clone();
        c.repair();
        assert_eq!(c, *g);
        // Everything comes after what it needs.
        let l = g.order();
        for (i, n) in l.iter().enumerate() {
            assert!(n.from.iter().filter_map(|f| f.node.as_ref()).all(|f| l[..i].iter().any(|m| m.id == *f)));
        }
    }
    #[test]
    fn random_changes_keep_it_whole() {
        let mut r = 7u64;
        let mut dice = |n: usize| {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 33) as usize % n
        };
        for _ in 0..300 {
            let mut g = Grade::default();
            for _ in 0..40 {
                let id = g.nodes[dice(g.nodes.len())].id.clone();
                let other = g.nodes[dice(g.nodes.len())].id.clone();
                match dice(12) {
                    0 | 1 => _ = g.add_after(&id),
                    2 => _ = g.add_before(&id),
                    3 | 4 => _ = g.add_beside(&id, NodeKind::Together),
                    5 => _ = g.add_beside(&id, NodeKind::Layers),
                    6 => _ = g.connect(if dice(4) == 0 { None } else { Some(&other) }, &id, dice(4)),
                    7 => g.cut(&id, dice(3)),
                    8 => g.hold(),
                    10 => _ = g.add_on(&id, dice(3)),
                    9 if g.nodes.len() < 30 => g.append(&g.clone()),
                    _ => (0..3).for_each(|_| g.remove(&g.nodes[0].id.clone())),
                }
                sound(&g);
            }
            let s = serde_json::to_string(&g).unwrap();
            assert_eq!(serde_json::from_str::<Grade>(&s).unwrap(), g);
        }
    }
    #[test]
    fn nodes_are_joined_as_expected() {
        let mut g = Grade::default();
        let a: Id = "n1".into();
        let b = g.add_after(&a);
        let c = g.add_beside(&b, NodeKind::Together);
        let j = g.out.clone();
        assert_eq!(g.node(&c).unwrap().from[0].node, Some(a.clone()));
        assert_eq!(g.node(&j).unwrap().from.iter().map(|i| i.node.clone().unwrap()).collect::<Vec<_>>(), [b.clone(), c.clone()]);
        assert_eq!(g.common(g.node(&j).unwrap()), Some(a.clone()));
        let d = g.add_beside(&c, NodeKind::Together);
        assert_eq!((g.nodes.len(), g.node(&j).unwrap().from.len()), (5, 3));
        // Beside each other, in the same column.
        let p = g.places();
        assert_eq!([&b, &c, &d].map(|i| p[i]), [[1.0, 0.0], [1.0, 1.0], [1.0, 2.0]]);
        g.remove(&c);
        g.remove(&d);
        // One alone is not joined with anything.
        assert_eq!((g.nodes.len(), &g.out), (2, &b));
        g.remove(&b);
        g.remove(&a);
        assert_eq!(g, Grade::default());
    }
    #[test]
    fn opens_a_grade_without_nodes() {
        let g: Grade = serde_json::from_str(r#"{"enabled":false,"primary":{"exposure":1.5},"lutMix":40,"mask":"m"}"#).unwrap();
        assert!(!g.enabled && g.nodes.len() == 1 && g.nodes[0].enabled);
        assert_eq!((g.nodes[0].primary.exposure.at(0.0), g.nodes[0].lut_mix, g.nodes[0].mask.as_deref()), (1.5, 40.0, Some("m")));
        let bad = r#"{"nodes":[{"id":"a","from":[{"node":"b"}]},{"id":"b","from":[{"node":"a"},{"node":"x"}]},{"id":"a"}],"out":"gone"}"#;
        sound(&serde_json::from_str(bad).unwrap());
        sound(&serde_json::from_str(r#"{"nodes":[]}"#).unwrap());
    }
}
