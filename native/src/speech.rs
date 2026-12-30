//! Runs in the helper: writing down what is said, telling voices apart, and taking out everything but the voice.
use crate::ai::{field, hold, library, load, progress, tell, threads};
use crate::media::{AudioReader, RATE, Res};
use crate::sherpa::*;
use serde_json::{Value as Json, json};
use std::ffi::{CStr, CString};
use std::io::Write;

const SR: i64 = 16000;
/// Sound for the models: one channel, 16000 numbers a second.
struct Ear {
    r: AudioReader,
    low: Vec<f32>,
}
const TAPS: usize = 48;
impl Ear {
    fn open(j: &Json) -> Res<Self> {
        let r = AudioReader::open_stream(j["file"].as_str().unwrap_or(""), j["stream"].as_u64().unwrap_or(0) as usize)?;
        // Everything above 7.5 kHz has to go before two of three samples are dropped.
        let fc = 0.155f64;
        let one = |i: usize| {
            let x = i as f64 - TAPS as f64;
            let pi = std::f64::consts::PI;
            let s = if x == 0.0 { 2.0 * fc } else { (2.0 * pi * fc * x).sin() / (pi * x) };
            (s * (0.54 + 0.46 * (pi * x / TAPS as f64).cos())) as f32
        };
        Ok(Ear { r, low: (0..=TAPS * 2).map(one).collect() })
    }
    fn read(&mut self, from: i64, n: usize) -> Vec<f32> {
        let start = from * 3 - TAPS as i64;
        let mut b = vec![0f32; (n * 3 + 2 * TAPS) * 2];
        // The reader starts at 0, so what is before that stays silent.
        let skip = ((-start).max(0) as usize * 2).min(b.len());
        self.r.read(start.max(0), &mut b[skip..]);
        let m: Vec<f32> = b.chunks_exact(2).map(|c| (c[0] + c[1]) * 0.5).collect();
        (0..n).map(|i| m[i * 3..].iter().zip(&self.low).map(|(a, b)| a * b).sum()).collect()
    }
}
fn c(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}
unsafe fn text(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}
#[derive(Default)]
pub struct Speech {
    lib: Option<Sherpa>,
    /// The last recognizer, because loading takes a while.
    rec: Option<(String, *const SherpaOnnxOfflineRecognizer)>,
}
impl Speech {
    fn lib(&mut self) -> Res<&Sherpa> {
        if self.lib.is_none() {
            let f = library("speech", "sherpa-onnx-c-api.dll", "libsherpa-onnx-c-api.so");
            #[cfg(windows)]
            std::mem::forget(load(&f.with_file_name("onnxruntime.dll")));
            self.lib = Some(unsafe { Sherpa::from_library(load(&f)?) }.map_err(|e| e.to_string())?);
        }
        Ok(self.lib.as_ref().unwrap())
    }
    fn recognizer(&mut self, dir: &str, model: &str, language: &str) -> Res<*const SherpaOnnxOfflineRecognizer> {
        let key = format!("{dir}|{language}");
        if let Some((k, r)) = &self.rec
            && *k == key
        {
            return Ok(*r);
        }
        let names: Vec<String> =
            std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
        // The small version of a model, if there are two.
        let find = |k: &str, e: &str| {
            let mut l: Vec<&String> = names.iter().filter(|n| n.contains(k) && n.ends_with(e)).collect();
            l.sort_by_key(|n| !n.contains("int8"));
            c(&l.first().map_or(String::new(), |n| format!("{dir}/{n}")))
        };
        let (tokens, cpu, lang, task, kind) = (find("tokens", ".txt"), c("cpu"), c(language), c("transcribe"), c("nemo_transducer"));
        let (enc, dec, join, ctc) = (find("encoder", ".onnx"), find("decoder", ".onnx"), find("joiner", ".onnx"), find("model", ".onnx"));
        let mut o = SherpaOnnxOfflineRecognizerConfig::default();
        (o.feat_config.sample_rate, o.feat_config.feature_dim) = (SR as i32, 80);
        let m = &mut o.model_config;
        (m.tokens, m.num_threads, m.provider) = (tokens.as_ptr(), threads().min(8) as i32, cpu.as_ptr());
        match model {
            "parakeet-en" => m.nemo_ctc.model = ctc.as_ptr(),
            "parakeet-v3" => {
                m.model_type = kind.as_ptr();
                (m.transducer.encoder, m.transducer.decoder, m.transducer.joiner) = (enc.as_ptr(), dec.as_ptr(), join.as_ptr());
            }
            _ => {
                (m.whisper.encoder, m.whisper.decoder) = (enc.as_ptr(), dec.as_ptr());
                (m.whisper.language, m.whisper.task, m.whisper.tail_paddings) = (lang.as_ptr(), task.as_ptr(), -1);
            }
        }
        let old = self.rec.take();
        let l = self.lib()?;
        if let Some((_, r)) = old {
            unsafe { l.SherpaOnnxDestroyOfflineRecognizer(r) };
        }
        let r = unsafe { l.SherpaOnnxCreateOfflineRecognizer(&o) };
        if r.is_null() {
            return Err("The speech model could not be loaded. Download it again in the Captions workspace".into());
        }
        self.rec = Some((key, r));
        Ok(r)
    }
    /// Writes down what is said, word by word.
    pub fn words(&mut self, j: &Json) -> Res<Json> {
        let get = |k: &str| j[k].as_str().unwrap_or("").to_string();
        let rec = self.recognizer(&get("dir"), &get("model"), &get("language"))?;
        let mut ear = Ear::open(j)?;
        let (from, to): (f64, f64) = (field(j, "from")?, field(j, "to")?);
        let (a, b) = ((from * SR as f64) as i64, (to * SR as f64) as i64);
        let l = self.lib()?;
        const W: usize = 512;
        let (vm, cpu) = (c(&get("vad")), c("cpu"));
        let mut o = SherpaOnnxVadModelConfig::default();
        let s = &mut o.silero_vad;
        (s.model, s.threshold, s.window_size) = (vm.as_ptr(), 0.4, W as i32);
        (s.min_speech_duration, s.min_silence_duration, s.max_speech_duration) = (0.2, 0.35, 20.0);
        (o.sample_rate, o.num_threads, o.provider) = (SR as i32, 1, cpu.as_ptr());
        let vad = unsafe { l.SherpaOnnxCreateVoiceActivityDetector(&o, 60.0) };
        if vad.is_null() {
            return Err("The speech detection could not be loaded".into());
        }
        let mut words: Vec<(f64, f64, String)> = vec![];
        let mut drain = |ear: &mut Ear| unsafe {
            while l.SherpaOnnxVoiceActivityDetectorEmpty(vad) == 0 {
                hold();
                let g = l.SherpaOnnxVoiceActivityDetectorFront(vad);
                let (gs, gn) = ((*g).start as i64, (*g).n as i64);
                l.SherpaOnnxDestroySpeechSegment(g);
                l.SherpaOnnxVoiceActivityDetectorPop(vad);
                // A little more on both sides, so that no word is cut off.
                let start = (a + gs - 3200).max(a);
                let n = (a + gs + gn + 3200).min(b) - start;
                let x = ear.read(start, n.max(0) as usize);
                let st = l.SherpaOnnxCreateOfflineStream(rec);
                l.SherpaOnnxAcceptWaveformOffline(st, SR as i32, x.as_ptr(), x.len() as i32);
                l.SherpaOnnxDecodeOfflineStream(rec, st);
                let r = l.SherpaOnnxGetOfflineStreamResult(st);
                if !r.is_null() {
                    let (t0, dur) = (start as f64 / SR as f64, n as f64 / SR as f64);
                    let r2 = &*r;
                    let k = r2.count.max(0) as usize;
                    let nums = |p: *const f32| if p.is_null() { vec![] } else { std::slice::from_raw_parts(p, k).to_vec() };
                    let tokens: Vec<String> =
                        if r2.tokens_arr.is_null() { vec![] } else { (0..k).map(|i| text(*r2.tokens_arr.add(i))).collect() };
                    let mut got = join(&tokens, &nums(r2.timestamps), &nums(r2.durations), &text(r2.text), t0, dur);
                    let last = words.last().map_or(-1.0, |w| w.0);
                    got.retain(|w| w.0 >= last);
                    let part: Vec<&str> = got.iter().map(|w| w.2.as_str()).collect();
                    tell(json!({ "partial": part.join(" ") }));
                    words.extend(got);
                    l.SherpaOnnxDestroyOfflineRecognizerResult(r);
                }
                l.SherpaOnnxDestroyOfflineStream(st);
                progress((start + n - a) as f64 / (b - a).max(1) as f64);
            }
        };
        let mut p = a;
        while p < b {
            let x = ear.read(p, (W * 200).min((b - p) as usize));
            for w in x.chunks_exact(W) {
                unsafe { l.SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad, w.as_ptr(), W as i32) };
            }
            drain(&mut ear);
            p += W as i64 * 200;
            progress((p - a) as f64 / (b - a).max(1) as f64);
        }
        unsafe {
            l.SherpaOnnxVoiceActivityDetectorFlush(vad);
            drain(&mut ear);
            l.SherpaOnnxDestroyVoiceActivityDetector(vad);
        }
        let r = |v: f64| (v * 1e3).round() / 1e3;
        Ok(words.into_iter().map(|w| json!({ "t0": r(w.0), "t1": r(w.1), "w": w.2 })).collect())
    }
    /// Who speaks when. Long recordings are heard in one go: voices can only be compared within a single pass.
    pub fn speakers(&mut self, j: &Json) -> Res<Json> {
        let mut ear = Ear::open(j)?;
        let len: f64 = field(j, "to")?;
        let n = (len * SR as f64) as usize;
        let mut x = Vec::with_capacity(n);
        while x.len() < n {
            let k = (SR as usize * 60).min(n - x.len());
            let part = ear.read(x.len() as i64, k);
            x.extend(part);
            progress(0.1 * x.len() as f64 / n as f64);
        }
        let dir = j["dir"].as_str().unwrap_or("");
        let l = self.lib()?;
        let (seg, emb, cpu) = (c(&format!("{dir}/segmentation.int8.onnx")), c(&format!("{dir}/embedding.onnx")), c("cpu"));
        let mut o = SherpaOnnxOfflineSpeakerDiarizationConfig::default();
        let t = threads().min(8) as i32;
        (o.segmentation.pyannote.model, o.segmentation.num_threads, o.segmentation.provider) = (seg.as_ptr(), t, cpu.as_ptr());
        (o.embedding.model, o.embedding.num_threads, o.embedding.provider) = (emb.as_ptr(), t, cpu.as_ptr());
        let count = j["count"].as_i64().filter(|c| *c > 0).unwrap_or(-1);
        (o.clustering.num_clusters, o.clustering.threshold) = (count as i32, 0.8);
        (o.min_duration_on, o.min_duration_off) = (0.25, 0.4);
        unsafe extern "C" fn step(done: i32, all: i32, _: *mut std::ffi::c_void) -> i32 {
            hold();
            progress(0.1 + 0.9 * done as f64 / all.max(1) as f64);
            0
        }
        let mut out: Vec<(f64, f64, i32)> = vec![];
        unsafe {
            let d = l.SherpaOnnxCreateOfflineSpeakerDiarization(&o);
            if d.is_null() {
                return Err("The model for voices could not be loaded".into());
            }
            let r =
                l.SherpaOnnxOfflineSpeakerDiarizationProcessWithCallback(d, x.as_ptr(), x.len() as i32, Some(step), std::ptr::null_mut());
            if !r.is_null() {
                let n = l.SherpaOnnxOfflineSpeakerDiarizationResultGetNumSegments(r).max(0) as usize;
                let s = l.SherpaOnnxOfflineSpeakerDiarizationResultSortByStartTime(r);
                if !s.is_null() {
                    out = std::slice::from_raw_parts(s, n).iter().map(|s| (s.start as f64, s.end as f64, s.speaker)).collect();
                    l.SherpaOnnxOfflineSpeakerDiarizationDestroySegment(s);
                }
                l.SherpaOnnxOfflineSpeakerDiarizationDestroyResult(r);
            }
            l.SherpaOnnxDestroyOfflineSpeakerDiarization(d);
        }
        // Numbered in the order in which they speak.
        let mut ids: Vec<i32> = vec![];
        let two = |v: f64| (v * 100.0).round() / 100.0;
        let segs: Vec<Json> = out
            .iter()
            .map(|s| {
                let k = ids.iter().position(|i| *i == s.2).unwrap_or_else(|| {
                    ids.push(s.2);
                    ids.len() - 1
                });
                json!([two(s.0), two(s.1), k])
            })
            .collect();
        Ok(json!({ "segs": segs, "count": ids.len() }))
    }
    /// Keeps only the voice, and saves the sound as a WAV file.
    pub fn clean(&mut self, j: &Json) -> Res<Json> {
        let mut r = AudioReader::open_stream(j["file"].as_str().unwrap_or(""), j["stream"].as_u64().unwrap_or(0) as usize)?;
        let (out, len): (String, f64) = (field(j, "out")?, field(j, "to")?);
        let n = (len * RATE as f64) as usize;
        let l = self.lib()?;
        let (model, cpu) = (c(&format!("{}/dpdfnet2_48khz_hr.onnx", j["dir"].as_str().unwrap_or(""))), c("cpu"));
        let mut o = SherpaOnnxOfflineSpeechDenoiserConfig::default();
        (o.model.dpdfnet.model, o.model.num_threads, o.model.provider) = (model.as_ptr(), threads().min(8) as i32, cpu.as_ptr());
        let d = unsafe { l.SherpaOnnxCreateOfflineSpeechDenoiser(&o) };
        if d.is_null() {
            return Err("The model for voices could not be loaded".into());
        }
        let run = |s: &[f32]| unsafe {
            let r = l.SherpaOnnxOfflineSpeechDenoiserRun(d, s.as_ptr(), s.len() as i32, RATE);
            let mut o = vec![0f32; s.len()];
            if !r.is_null() {
                let k = ((*r).n.max(0) as usize).min(s.len());
                o[..k].copy_from_slice(std::slice::from_raw_parts((*r).samples, k));
                l.SherpaOnnxDestroyDenoisedAudio(r);
            }
            o
        };
        let part = format!("{out}.part");
        let bad = |e: std::io::Error| format!("The sound could not be saved: {e}");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&part).map_err(bad)?);
        f.write_all(&wav(n as u64 * 4)).map_err(bad)?;
        // In pieces that overlap by half a second, so that no joint can be heard.
        let (piece, lap) = (RATE as usize * 20, RATE as usize / 2);
        let mut tail: Option<[Vec<f32>; 2]> = None;
        let mut p = 0;
        while p < n {
            hold();
            let m = (piece + lap).min(n - p);
            let mut b = vec![0f32; m * 2];
            r.read(p as i64, &mut b);
            let side = |i: usize| -> Vec<f32> { b.iter().skip(i).step_by(2).copied().collect() };
            let (left, right) = (side(0), side(1));
            let stereo = left.iter().zip(&right).any(|(a, b)| (a - b).abs() > 0.002);
            let a = run(&left);
            let c = if stereo { run(&right) } else { a.clone() };
            let last = p + piece >= n;
            for i in 0..if last { m } else { piece } {
                for (k, s) in [&a, &c].into_iter().enumerate() {
                    let mut v = s[i];
                    if let Some(t) = tail.as_ref().filter(|_| i < lap) {
                        let u = i as f32 / lap as f32;
                        v = v * u + t[k][i] * (1.0 - u);
                    }
                    f.write_all(&((v * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()).map_err(bad)?;
                }
            }
            tail = (!last).then(|| {
                [a[piece..piece + lap.min(m - piece)].to_vec(), c[piece..piece + lap.min(m - piece)].to_vec()].map(|mut t| {
                    t.resize(lap, 0.0);
                    t
                })
            });
            p += piece;
            progress(p as f64 / n as f64);
        }
        f.flush().map_err(bad)?;
        drop(f);
        unsafe { l.SherpaOnnxDestroyOfflineSpeechDenoiser(d) };
        std::fs::rename(&part, &out).map_err(bad)?;
        Ok(json!(true))
    }
}
/// The start of a WAV file with stereo sound in 16 bits.
pub fn wav(bytes: u64) -> Vec<u8> {
    let n = bytes.min(u32::MAX as u64 - 36) as u32;
    let mut h = vec![];
    h.extend(b"RIFF");
    h.extend((n + 36).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend([1u16, 2].iter().flat_map(|v| v.to_le_bytes()));
    h.extend([RATE as u32, RATE as u32 * 4].iter().flat_map(|v| v.to_le_bytes()));
    h.extend([4u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    h.extend(b"data");
    h.extend(n.to_le_bytes());
    h
}
/// Puts the pieces that a model hears together into words with their times.
fn join(tokens: &[String], ts: &[f32], ds: &[f32], all: &str, t0: f64, dur: f64) -> Vec<(f64, f64, String)> {
    let mut out: Vec<(f64, f64, String)> = vec![];
    let marks = |w: &str, more: &str| w.chars().all(|c| ".,!?;:…".contains(c) || more.contains(c));
    if !tokens.is_empty() && ts.len() == tokens.len() {
        for (i, x) in tokens.iter().enumerate() {
            let s = x.replace('\u{2581}', " ");
            let w = s.trim();
            if w.is_empty() {
                continue;
            }
            let at = t0 + ts[i] as f64;
            let end = at + ds.get(i).copied().filter(|d| *d > 0.0).unwrap_or(0.08) as f64;
            if (s.starts_with(' ') || out.is_empty()) && !marks(w, "%'’)]") {
                out.push((at, end, w.into()));
            } else if let Some(l) = out.last_mut() {
                l.2 += w;
                if !marks(w, "") {
                    l.1 = end;
                }
            }
        }
        // The times mark where words begin, not where they end, so each is stretched toward the next one.
        for i in 0..out.len() {
            let next = out.get(i + 1).map_or(t0 + dur, |w| w.0);
            let w = &mut out[i];
            w.1 = w.1.max(w.0 + (0.12 + 0.055 * w.2.chars().count() as f64).min(0.75)).min(next);
        }
        return out;
    }
    let l: Vec<&str> = all.split_whitespace().collect();
    let size = |w: &str| w.chars().count() as f64;
    let total: f64 = l.iter().map(|w| size(w) + 1.0).sum();
    let mut n = 0.0;
    for w in l {
        out.push((t0 + dur * n / total, t0 + dur * (n + size(w)) / total, w.into()));
        n += size(w) + 1.0;
    }
    out
}
#[cfg(test)]
mod tests {
    #[test]
    fn pieces_become_words() {
        let t = ["▁Hel", "lo", ",", "▁world", "."].map(String::from);
        let w = super::join(&t, &[0.1, 0.3, 0.5, 0.9, 1.2], &[], "", 10.0, 2.0);
        assert_eq!(w.iter().map(|w| w.2.as_str()).collect::<Vec<_>>(), ["Hello,", "world."]);
        assert!(w[0].1 <= w[1].0 && (w[1].0 - 10.9).abs() < 1e-6);
    }
}
