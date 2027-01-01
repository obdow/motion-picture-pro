//! The open project, and undo.
use crate::model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Step {
    pub label: String,
    pub project: Arc<Project>,
}
pub struct Doc {
    pub p: Arc<Project>,
    pub path: Option<String>,
    pub dirty: bool,
    pub past: Vec<Step>,
    /// The next one to redo is at the end.
    pub future: Vec<Step>,
    /// The project before the drag that is going on.
    base: Option<(String, Arc<Project>)>,
    last: Option<Instant>,
}
const STEPS: usize = 200;
impl Doc {
    pub fn new(p: Project) -> Self {
        Doc { p: Arc::new(p), path: None, dirty: false, past: vec![], future: vec![], base: None, last: None }
    }
    fn push(&mut self, label: &str, project: Arc<Project>) {
        self.past.push(Step { label: label.into(), project });
        if self.past.len() > STEPS {
            self.past.remove(0);
        }
        self.future.clear();
        self.dirty = true;
    }
    /// One change that can be undone. With `merge`, quick changes of the same kind become one step.
    pub fn edit<R>(&mut self, label: &str, merge: bool, f: impl FnOnce(&mut Project) -> R) -> R {
        let mut next = self.p.clone();
        let r = f(Arc::make_mut(&mut next));
        Arc::make_mut(&mut next).settle();
        if same(&next, &self.p) {
            return r;
        }
        let quick = self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(900));
        let same = merge && quick && self.past.last().is_some_and(|l| l.label == label);
        let old = std::mem::replace(&mut self.p, next);
        if same {
            self.future.clear();
            self.dirty = true;
        } else {
            self.push(label, old);
        }
        self.last = Some(Instant::now());
        r
    }
    /// The name of the last step.
    pub fn step(&self) -> Option<&String> {
        self.past.last().map(|l| &l.label)
    }
    /// Adds to the last step what belongs to it but came later, and gives it a new name. Says no when that step was another one.
    pub fn amend(&mut self, label: &str, new: &str, f: impl FnOnce(&mut Project)) -> bool {
        let Some(l) = self.past.last_mut().filter(|l| l.label == label) else { return false };
        l.label = new.into();
        f(Arc::make_mut(&mut self.p));
        self.dirty = true;
        true
    }
    /// A drag: begin, change against the starting state again and again, then commit or cancel.
    pub fn begin(&mut self, label: &str) {
        self.commit();
        self.base = Some((label.into(), self.p.clone()));
    }
    pub fn dragging(&self) -> bool {
        self.base.is_some()
    }
    pub fn base(&self) -> &Arc<Project> {
        self.base.as_ref().map_or(&self.p, |b| &b.1)
    }
    pub fn live<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let mut next = self.base().clone();
        let r = f(Arc::make_mut(&mut next));
        self.p = next;
        r
    }
    pub fn commit(&mut self) {
        if let Some((label, b)) = self.base.take() {
            Arc::make_mut(&mut self.p).settle();
            if !same(&b, &self.p) {
                self.push(&label, b);
            }
            self.last = None;
        }
    }
    pub fn cancel(&mut self) {
        if let Some((_, b)) = self.base.take() {
            self.p = b;
        }
    }
    /// Facts about files that were found out in the background. Not a step that can be undone.
    pub fn fact(&mut self, id: &str, f: impl FnOnce(&mut Media)) {
        if self.p.media.contains_key(id) {
            let m = Arc::make_mut(&mut self.p).media.get_mut(id).unwrap();
            f(Arc::make_mut(m));
        }
        if let Some((_, b)) = &mut self.base
            && let (Some(m), Some(n)) = (b.media.get(id), self.p.media.get(id))
            && !Arc::ptr_eq(m, n)
        {
            let n = n.clone();
            Arc::make_mut(b).media.insert(id.into(), n);
        }
    }
    /// A graphic was changed in its own program. Not a step that can be undone either.
    pub fn graphic(&mut self, id: &Id, g: &crate::graphic::Graft) {
        Arc::make_mut(&mut self.p).take_graphic(id, g.clone());
        if let Some((_, b)) = &mut self.base
            && b.media.contains_key(id)
        {
            Arc::make_mut(b).take_graphic(id, g.clone());
        }
    }
    /// Facts about files stay as they are now when stepping through history.
    fn with_facts(to: &Arc<Project>, now: &Project) -> Arc<Project> {
        let mut to = to.clone();
        let keys: Vec<Id> = to.media.keys().cloned().collect();
        for id in keys {
            let (Some(cur), old) = (now.media.get(&id), &to.media[&id]) else { continue };
            if Arc::ptr_eq(cur, old) || cur == old {
                continue;
            }
            let m = Media {
                mark_in: old.mark_in,
                mark_out: old.mark_out,
                name: old.name.clone(),
                bin: old.bin.clone(),
                input_transform: old.input_transform,
                input_lut: old.input_lut.clone(),
                ..(**cur).clone()
            };
            let changed = cur.comp.is_some() && cur.owner.is_none() && (cur.mtime, cur.size) != (old.mtime, old.size);
            let p = Arc::make_mut(&mut to);
            p.media.insert(id.clone(), Arc::new(m));
            if changed {
                // What is in a graphic is decided in its file, not here.
                p.drop_graphic(&id);
                let own = |o: &Option<Id>| o.as_ref() == Some(&id);
                p.media.extend(now.media.iter().filter(|x| own(&x.1.owner)).map(|(k, v)| (k.clone(), v.clone())));
                p.sequences.extend(now.sequences.iter().filter(|x| own(&x.1.owner)).map(|(k, v)| (k.clone(), v.clone())));
            }
        }
        to
    }
    pub fn undo(&mut self) -> Option<String> {
        if self.base.is_some() {
            return None;
        }
        let s = self.past.pop()?;
        let to = Self::with_facts(&s.project, &self.p);
        let now = std::mem::replace(&mut self.p, to);
        self.future.push(Step { label: s.label.clone(), project: now });
        (self.dirty, self.last) = (true, None);
        Some(s.label)
    }
    pub fn redo(&mut self) -> Option<String> {
        if self.base.is_some() {
            return None;
        }
        let s = self.future.pop()?;
        let to = Self::with_facts(&s.project, &self.p);
        let now = std::mem::replace(&mut self.p, to);
        self.past.push(Step { label: s.label.clone(), project: now });
        (self.dirty, self.last) = (true, None);
        Some(s.label)
    }
}
/// Are two states of a project equal? Most parts are shared between them, so only the others are compared in full.
fn same(a: &Arc<Project>, b: &Arc<Project>) -> bool {
    fn arc<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
        Arc::ptr_eq(a, b) || **a == **b
    }
    fn track(a: &Arc<Track>, b: &Arc<Track>) -> bool {
        let bare = |t: &Track| Track { clips: vec![], ..t.clone() };
        Arc::ptr_eq(a, b) || a.clips.len() == b.clips.len() && a.clips.iter().zip(&b.clips).all(|(x, y)| arc(x, y)) && bare(a) == bare(b)
    }
    fn seq(a: &Arc<Sequence>, b: &Arc<Sequence>) -> bool {
        let bare = |s: &Sequence| Sequence { tracks: vec![], ..s.clone() };
        Arc::ptr_eq(a, b)
            || a.tracks.len() == b.tracks.len() && a.tracks.iter().zip(&b.tracks).all(|(x, y)| track(x, y)) && bare(a) == bare(b)
    }
    Arc::ptr_eq(a, b)
        || (a.name == b.name && a.bins == b.bins && a.seq_order == b.seq_order && a.active == b.active && a.id == b.id)
            && a.color_presets == b.color_presets
            && a.media.len() == b.media.len()
            && a.media.iter().zip(&b.media).all(|(x, y)| x.0 == y.0 && arc(x.1, y.1))
            && a.luts.len() == b.luts.len()
            && a.luts.iter().zip(&b.luts).all(|(x, y)| x.0 == y.0 && arc(x.1, y.1))
            && a.sequences.len() == b.sequences.len()
            && a.sequences.iter().zip(&b.sequences).all(|(x, y)| x.0 == y.0 && seq(x.1, y.1))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_keeps_what_was_found_out_about_files() {
        let mut d = Doc::new(Project::new("T"));
        let m = Media { id: "m".into(), name: "a".into(), ..Default::default() };
        d.edit("Import", false, |p| p.media.insert("m".into(), Arc::new(m)));
        d.edit("Rename", false, |p| Arc::make_mut(p.media.get_mut("m").unwrap()).name = "b".into());
        d.fact("m", |m| m.duration = 5.0);
        assert_eq!(d.undo().as_deref(), Some("Rename"));
        assert_eq!((d.p.media["m"].name.as_str(), d.p.media["m"].duration), ("a", 5.0));
        d.redo();
        assert_eq!(d.p.media["m"].name, "b");
        // A drag is one step, and a canceled one is none.
        let n = d.past.len();
        d.begin("Move");
        d.live(|p| p.seq_mut().bg = "#111111".into());
        d.live(|p| p.seq_mut().width = 640);
        assert_eq!(d.p.seq().bg, "#000000");
        d.commit();
        assert_eq!((d.past.len(), d.p.seq().width), (n + 1, 640));
        d.begin("Move");
        d.live(|p| p.seq_mut().width = 100);
        d.cancel();
        assert_eq!((d.past.len(), d.p.seq().width), (n + 1, 640));
        // Quick changes of one kind are one step. Nothing changed is no step.
        (1..5).for_each(|i| d.edit("Volume", true, |p| p.seq_mut().master_gain = i as f64));
        d.edit("Nothing", false, |_| ());
        assert_eq!(d.past.len(), n + 2);
    }
}
