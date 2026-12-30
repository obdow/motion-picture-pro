//! Speech models that are not part of the installation. They come from the project that made them, on request.
use crate::app::App;
use crate::media::Res;
use crate::work::{Lane, Task};
use std::io::{BufReader, Read};
use std::path::Path;

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    /// Bytes to download. 0 for the one that is included.
    pub size: f64,
    file: &'static str,
}
const FROM: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/";
pub const MODELS: [Model; 3] = [
    Model { id: "parakeet-en", name: "English", note: "Fast. Included with the app.", size: 0.0, file: "" },
    Model {
        id: "parakeet-v3",
        name: "25 European languages",
        note: "Most accurate, detects the language by itself.",
        size: 488e6,
        file: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2",
    },
    Model {
        id: "whisper-small",
        name: "99 languages",
        note: "Widest coverage. Word timing is estimated.",
        size: 640e6,
        file: "sherpa-onnx-whisper-small.tar.bz2",
    },
];

/// Counts what passes through and stops when the task is canceled.
struct Counted<'a, R> {
    r: R,
    got: f64,
    all: f64,
    t: &'a Task,
}
impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        if self.t.stopped() {
            return Err(std::io::Error::other(crate::work::CANCELED));
        }
        let n = self.r.read(b)?;
        self.got += n as f64;
        self.t.set((self.got / self.all).min(0.99));
        Ok(n)
    }
}
/// Unpacks only the files that the app needs, without their folders.
fn unpack(r: impl Read, id: &str, to: &Path) -> std::io::Result<usize> {
    let mut n = 0;
    for f in tar::Archive::new(bzip2::read::BzDecoder::new(r)).entries()? {
        let mut f = f?;
        let Some(name) = f.path()?.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let onnx = name.ends_with(".onnx");
        // Large models keep most of their numbers in a file of their own.
        let more = [".txt", ".weights", ".data", ".bin"].iter().any(|e| name.ends_with(e));
        // The larger version of the same model is not used.
        if !f.header().entry_type().is_file()
            || !(onnx || more)
            || id == "whisper-small" && !name.contains("int8") && !name.ends_with(".txt")
        {
            continue;
        }
        std::io::copy(&mut f, &mut std::fs::File::create(to.join(name))?)?;
        n += onnx as usize;
    }
    Ok(n)
}
fn fetch(m: &Model, t: &Task) -> Res<()> {
    let net = |_| "The download failed. Check your internet connection and try again.".to_string();
    let dir = crate::prefs::data().join("models").join(m.id);
    let part = dir.with_extension("part");
    _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(tls).build().into();
    let r = agent.get(format!("{FROM}{}", m.file)).call().map_err(net)?;
    let all = r.body().content_length().map_or(m.size, |n| n as f64);
    let done = unpack(BufReader::with_capacity(1 << 18, Counted { r: r.into_body().into_reader(), got: 0.0, all, t }), m.id, &part);
    let r = match done {
        _ if t.stopped() => Err(crate::work::CANCELED.into()),
        Err(e) if e.kind() == std::io::ErrorKind::StorageFull => Err("The disk is full. Free up space and try again.".into()),
        Err(_) | Ok(0) => Err("The download was interrupted. Try again.".into()),
        Ok(_) => {
            _ = std::fs::remove_dir_all(&dir);
            std::fs::rename(&part, &dir).map_err(|e| e.to_string())
        }
    };
    if r.is_err() {
        _ = std::fs::remove_dir_all(&part);
    }
    r
}
impl App {
    pub fn get_model(&mut self, m: &'static Model) {
        let t = Task::new("model", &format!("Downloading the {} model", m.name), None);
        self.work.task(t, Lane::Fast, move |t| fetch(m, t), |a, ()| a.done("Speech model installed"));
    }
}
