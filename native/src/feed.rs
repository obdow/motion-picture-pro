//! Fetches the pictures that a frame needs from their files. Every place in the plan has its own reader, so that two clips from
//! the same file don't make each other jump back and forth.
use crate::compose::{Got, Pictures};
use crate::media::{ReadStats, Res, VideoReader};
use crate::model::*;
use crate::plan::Need;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct FeedOpts {
    pub hw: bool,
    /// Smaller copies that are quicker to decode, by media id. Empty for exports.
    pub proxies: Arc<HashMap<Id, String>>,
}
struct Slot {
    sig: String,
    used: u64,
    r: Res<VideoReader>,
    /// Pictures of clips that play backwards, decoded forwards in short runs.
    runs: Vec<(i64, Vec<(f64, Got)>)>,
}
pub struct Feeder {
    slots: HashMap<String, Slot>,
    stills: HashMap<String, (u64, Got)>,
    limit: usize,
    n: u64,
    /// What could not be read, by media id.
    pub errors: HashMap<Id, String>,
}
impl Feeder {
    pub fn new(limit: usize) -> Self {
        Self { slots: HashMap::new(), stills: HashMap::new(), limit, n: 0, errors: HashMap::new() }
    }
    pub fn get(&mut self, needs: &[Need], o: &FeedOpts) -> Pictures {
        self.n += 1;
        let n = self.n;
        let mut out = Pictures::new();
        let mut work: Vec<(&Need, Slot)> = vec![];
        for d in needs {
            let still = d.media.kind == MediaKind::Image && !d.side;
            if still && let Some(s) = self.stills.get_mut(&d.path) {
                s.0 = n;
                out.insert(d.key.clone(), s.1.clone());
                continue;
            }
            let path = o.proxies.get(&d.media.id).filter(|_| !d.side && !still).unwrap_or(&d.path);
            let sig = format!("{path}|{}|{}", d.side, d.reverse);
            let s = self.slots.remove(&d.key).filter(|s| s.sig == sig);
            // Helper pictures are small, and a graphics chip can only decode a few videos at once.
            let s = s.unwrap_or_else(|| Slot { sig, used: n, r: VideoReader::open(path, o.hw && !d.side && !still), runs: vec![] });
            work.push((d, Slot { used: n, ..s }));
        }
        // Several videos are decoded at the same time.
        let got: Vec<Res<Got>> = if work.len() == 1 {
            work.iter_mut().map(|(d, s)| s.fetch(d)).collect()
        } else {
            std::thread::scope(|sc| {
                let l: Vec<_> = work.iter_mut().map(|(d, s)| sc.spawn(|| s.fetch(d))).collect();
                l.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("The decoder stopped".into()))).collect()
            })
        };
        for ((d, s), g) in work.into_iter().zip(got) {
            match g {
                Ok(g) => {
                    self.errors.remove(&d.media.id);
                    if d.media.kind == MediaKind::Image && !d.side {
                        self.stills.insert(d.path.clone(), (n, g.clone()));
                        out.insert(d.key.clone(), g);
                        continue;
                    }
                    out.insert(d.key.clone(), g);
                }
                Err(e) => _ = self.errors.insert(d.media.id.clone(), e),
            }
            self.slots.insert(d.key.clone(), s);
        }
        while self.slots.len() > self.limit {
            let Some(k) = self.slots.iter().filter(|s| s.1.used < n).min_by_key(|s| s.1.used).map(|s| s.0.clone()) else { break };
            self.slots.remove(&k);
        }
        self.stills.retain(|_, s| s.0 + 600 > n);
        out
    }
    pub fn stats(&self) -> ReadStats {
        let mut a = ReadStats::default();
        for r in self.slots.values().filter_map(|s| s.r.as_ref().ok()) {
            a.decode += r.stats.decode;
            a.copy += r.stats.copy;
            a.frames += r.stats.frames;
        }
        a
    }
    /// Who decodes, for the performance display.
    pub fn how(&self) -> Option<&'static str> {
        self.slots.values().max_by_key(|s| s.used).and_then(|s| s.r.as_ref().ok()).map(|r| r.how())
    }
    /// Closes all files, for example before one of them is replaced.
    pub fn close(&mut self) {
        self.slots.clear();
        self.stills.clear();
    }
}
impl Slot {
    fn fetch(&mut self, d: &Need) -> Res<Got> {
        let r = self.r.as_mut().map_err(|e| e.clone())?;
        if !d.reverse {
            return r.got(d.t, d.next);
        }
        let fps = if d.media.fps.val() > 0.0 { d.media.fps.val() } else { 30.0 };
        let len = (fps / 4.0).round().clamp(2.0, 14.0);
        let k = (d.t * fps / len + 1e-6).floor() as i64;
        if !self.runs.iter().any(|x| x.0 == k) {
            let mut l: Vec<(f64, Got)> = vec![];
            for i in 0..len as i64 {
                let t = (k as f64 * len + i as f64) / fps;
                match r.got(t, false) {
                    Ok(g) => l.push((t, g)),
                    Err(e) if l.is_empty() => return Err(e),
                    Err(_) => break,
                }
            }
            self.runs.retain(|x| (x.0 - k).abs() <= 1);
            self.runs.push((k, l));
        }
        let l = &self.runs.iter().find(|x| x.0 == k).unwrap().1;
        let i = l.partition_point(|x| x.0 <= d.t + 0.25 / fps).max(1) - 1;
        Ok(l[i].1.clone())
    }
}
