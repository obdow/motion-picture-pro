//! Saves frames as PNG pictures.
use crate::compose::{Compositor, Opts, Programs};
use crate::feed::{FeedOpts, Feeder};
use crate::gpu::{Gpu, SCREEN};
use crate::media::Res;
use crate::model::Project;

pub fn png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    png_deep(path, w, h, rgba, false)
}
/// `deep` means 16 bits per color, high byte first.
pub fn png_deep(path: &str, w: u32, h: u32, rgba: &[u8], deep: bool) -> Res<()> {
    let f = std::fs::File::create(path).map_err(|e| format!("The picture could not be saved: {e}"))?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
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
        let get = feed.get(&p.needs(&s, f, None), &o);
        for (m, e) in feed.errors.drain() {
            println!("{f} {m}: {e}");
        }
        let pic = c.frame(&p, &s, f, s.width, s.height, &get, &opt, None);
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
