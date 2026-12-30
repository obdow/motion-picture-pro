//! Saves frames as PNG pictures.
use crate::compose::{Compositor, Opts, Programs};
use crate::feed::{FeedOpts, Feeder};
use crate::gpu::{Gpu, SCREEN};
use crate::media::Res;
use crate::model::{Project, Sequence};
use crate::plan::Which;
use std::sync::Arc;

pub fn png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    png_deep(path, w, h, rgba, false)
}
/// `deep` means 16 bits per color, high byte first.
pub fn png_deep(path: &str, w: u32, h: u32, rgba: &[u8], deep: bool) -> Res<()> {
    let f = std::fs::File::create(path).map_err(|e| format!("The picture could not be saved: {e}"))?;
    write_png(std::io::BufWriter::new(f), w, h, rgba, deep)
}
pub fn png_to(to: &mut Vec<u8>, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    write_png(to, w, h, rgba, false)
}
fn write_png(to: impl std::io::Write, w: u32, h: u32, rgba: &[u8], deep: bool) -> Res<()> {
    let mut e = png::Encoder::new(to, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(if deep { png::BitDepth::Sixteen } else { png::BitDepth::Eight });
    e.set_compression(png::Compression::Fast);
    e.write_header().and_then(|mut e| e.write_image_data(rgba)).map_err(|e| e.to_string())
}
pub fn run(gpu: &Gpu, project: &str, out: &str, step: i64) -> Res<()> {
    let text = std::fs::read_to_string(project).map_err(|e| e.to_string())?;
    let p = Project::from_json(&text)?;
    let s = p.seq().clone();
    let mut c = Compositor::new(Programs::new(gpu.clone()));
    let mut feed = Feeder::new(22);
    let (o, opt) = (FeedOpts::default(), Opts { hq: true, ..Default::default() });
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    for (i, f) in (0..s.duration()).step_by(step as usize).enumerate() {
        let get = feed.get(&p.needs(&s, f, Which::All), &o);
        for (m, e) in feed.errors.drain() {
            println!("{f} {m}: {e}");
        }
        let pic = c.frame(&p, &s, f, s.width, s.height, &get, &opt, Which::All);
        let to = gpu.target(s.width, s.height, SCREEN);
        if s.hdr {
            c.finish(&pic, &to, &s.bg, true, false);
        } else {
            c.finish_alpha(&pic, &to, true);
        }
        c.submit();
        if let Some(e) = c.trouble.take() {
            println!("{f}: {e}");
        }
        png(&format!("{out}/{i:06}.png"), s.width, s.height, &gpu.read(&to))?;
    }
    Ok(())
}
/// One frame in full quality.
pub fn still(progs: Arc<Programs>, p: &Project, s: &Sequence, f: i64, to: &str) -> Res<()> {
    let gpu = progs.gpu.clone();
    let mut c = Compositor::new(progs);
    let mut feed = Feeder::new(8);
    let get = feed.get(&p.needs(s, f, Which::All), &FeedOpts::default());
    let pic = c.frame(p, s, f, s.width, s.height, &get, &Opts { hq: true, ..Default::default() }, Which::All);
    let t = gpu.target(s.width, s.height, SCREEN);
    c.finish(&pic, &t, &s.bg, s.hdr, false);
    c.submit();
    if let Some(e) = c.trouble.take() {
        return Err(e);
    }
    png(to, s.width, s.height, &gpu.read(&t))
}
/// Red, green, blue and one spare byte per pixel, in the colors that the color tools work with.
pub fn pixels(progs: Arc<Programs>, p: &Project, s: &Sequence, f: i64, w: u32, h: u32) -> Res<Vec<u8>> {
    Ok(several(progs, p, s, &[f], w, h)?.remove(0))
}
/// The same moment of several versions of a sequence. The footage is read once.
pub fn versions(progs: Arc<Programs>, p: &Project, l: &[Sequence], f: i64, w: u32, h: u32) -> Res<Vec<Vec<u8>>> {
    let gpu = progs.gpu.clone();
    let mut c = Compositor::new(progs);
    let mut feed = Feeder::new(8);
    let t = gpu.target(w, h, SCREEN);
    let mut out = vec![];
    for s in l {
        let get = feed.get(&p.needs(s, f, Which::All), &FeedOpts::default());
        let pic = c.frame(p, s, f, w, h, &get, &Opts::default(), Which::All);
        c.finish(&pic, &t, "#000000", s.hdr, false);
        c.submit();
        out.push(gpu.read(&t));
    }
    Ok(out)
}
pub fn several(progs: Arc<Programs>, p: &Project, s: &Sequence, l: &[i64], w: u32, h: u32) -> Res<Vec<Vec<u8>>> {
    let gpu = progs.gpu.clone();
    let mut c = Compositor::new(progs);
    let mut feed = Feeder::new(8);
    let t = gpu.target(w, h, SCREEN);
    let mut out = vec![];
    for f in l {
        let get = feed.get(&p.needs(s, *f, Which::All), &FeedOpts::default());
        if let Some(e) = feed.errors.values().next() {
            return Err(e.clone());
        }
        let pic = c.frame(p, s, *f, w, h, &get, &Opts::default(), Which::All);
        c.finish(&pic, &t, "#000000", false, false);
        c.submit();
        out.push(gpu.read(&t));
    }
    Ok(out)
}
