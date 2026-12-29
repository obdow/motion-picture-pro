import fs from 'node:fs';
import path from 'node:path';
const port = (process as any).parentPort;
let sherpa: any;
const S = () => {
  if (sherpa) return sherpa;
  const own = path.join(process.env.RW_RES || '', 'speech/sherpa-onnx-node');
  sherpa = fs.existsSync(own) ? require(own) : require('sherpa-onnx-node');
  return sherpa;
};
let rec: { key: string; r: any } | null = null;
const cpus = Math.max(2, Math.min(8, Math.floor(require('node:os').cpus().length / 2)));
// 48 kHz -> 16 kHz with a windowed-sinc low-pass
const TAPS = 48,
  H = Float32Array.from({ length: TAPS * 2 + 1 }, (_, i) => {
    const x = i - TAPS,
      fc = 0.155;
    return (x === 0 ? 2 * fc : Math.sin(2 * Math.PI * fc * x) / (Math.PI * x)) * (0.54 + 0.46 * Math.cos((Math.PI * x) / TAPS));
  });
function read16k(fd: number, from: number, n: number, size: number): Float32Array {
  const a = (from * 3 - TAPS) * 4,
    len = (n * 3 + 2 * TAPS + 3) * 4,
    buf = Buffer.alloc(len),
    s = Math.max(0, a),
    k = Math.min(len - (s - a), size - s);
  if (k > 0) fs.readSync(fd, buf, s - a, k, s);
  const x = new Int16Array(buf.buffer, buf.byteOffset, len / 2),
    o = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    let v = 0;
    const b = i * 3;
    for (let j = 0; j <= 2 * TAPS; j++) v += H[j] * (x[(b + j) * 2] + x[(b + j) * 2 + 1]);
    o[i] = v / 65536;
  }
  return o;
}
function recognizer(dir: string, model: string, language = '') {
  const key = dir + language;
  if (rec?.key === key) return rec.r;
  const f = (re: RegExp) => {
    const n = fs
      .readdirSync(dir)
      .filter((x) => re.test(x))
      .sort((a, b) => +/int8/.test(b) - +/int8/.test(a))[0];
    return n ? path.join(dir, n) : '';
  };
  const base = { tokens: f(/tokens\.txt$/), numThreads: cpus, debug: 0, provider: 'cpu' };
  const mc =
    model === 'parakeet-en'
      ? { ...base, nemoCtc: { model: f(/model.*\.onnx$/) } }
      : model === 'parakeet-v3'
        ? {
            ...base,
            modelType: 'nemo_transducer',
            transducer: { encoder: f(/encoder.*\.onnx$/), decoder: f(/decoder.*\.onnx$/), joiner: f(/joiner.*\.onnx$/) },
          }
        : {
            ...base,
            whisper: {
              encoder: f(/encoder.*\.onnx$/),
              decoder: f(/decoder.*\.onnx$/),
              language,
              task: 'transcribe',
              tailPaddings: -1,
            },
          };
  const r = new (S().OfflineRecognizer)({ featConfig: { sampleRate: 16000, featureDim: 80 }, modelConfig: mc });
  rec = { key, r };
  return r;
}
export function toWords(r: any, t0: number, dur: number): { t0: number; t1: number; w: string }[] {
  const tk: string[] = r.tokens || [],
    ts: number[] = r.timestamps || [],
    ds: number[] = r.durations || [],
    out: { t0: number; t1: number; w: string }[] = [];
  if (tk.length && ts.length === tk.length) {
    tk.forEach((x, i) => {
      const s = x.replace(/\u2581/g, ' '),
        fresh = s.startsWith(' ') || !out.length,
        w = s.trim(),
        e = ts[i] + (ds[i] || 0.08);
      if (!w) return;
      if (fresh && !/^[.,!?;:%'’)\]…]+$/.test(w)) out.push({ t0: t0 + ts[i], t1: t0 + e, w });
      else {
        const l = out[out.length - 1];
        if (!l) return;
        l.w += w;
        if (!/^[.,!?;:…]+$/.test(w)) l.t1 = t0 + e;
      }
    });
    // stretch each word toward the next one: token stamps mark onsets, not ends
    out.forEach((w, i) => {
      const nx = i + 1 < out.length ? out[i + 1].t0 : t0 + dur;
      w.t1 = Math.min(nx, Math.max(w.t1, w.t0 + Math.min(0.12 + 0.055 * w.w.length, 0.75)));
    });
    return out;
  }
  const words = String(r.text || '')
      .trim()
      .split(/\s+/)
      .filter(Boolean),
    total = words.reduce((n, w) => n + w.length + 1, 0);
  let c = 0;
  for (const w of words) {
    out.push({ t0: t0 + (dur * c) / total, t1: t0 + (dur * (c + w.length)) / total, w });
    c += w.length + 1;
  }
  return out;
}
async function asr(m: any) {
  const size = fs.statSync(m.pcm).size,
    total = Math.floor(size / 12),
    a = Math.floor((m.from ?? 0) * 16000),
    b = Math.min(total, m.to ? Math.floor(m.to * 16000) : total),
    fd = fs.openSync(m.pcm, 'r'),
    W = 512,
    words: any[] = [];
  const r = recognizer(m.dir, m.model, m.language || ''),
    vad = new (S().Vad)(
      {
        sileroVad: {
          model: m.vad,
          threshold: 0.4,
          minSpeechDuration: 0.2,
          minSilenceDuration: 0.35,
          maxSpeechDuration: 20,
          windowSize: W,
        },
        sampleRate: 16000,
        numThreads: 1,
        debug: 0,
      },
      60,
    );
  const drain = async () => {
    while (!vad.isEmpty()) {
      const g = vad.front(false);
      vad.pop();
      const st = r.createStream(),
        pad = 3200,
        start = Math.max(a, a + g.start - pad),
        n = Math.min(b, a + g.start + g.samples.length + pad) - start;
      st.acceptWaveform({ samples: read16k(fd, start, n, size), sampleRate: 16000 });
      r.decode(st);
      const got = toWords(r.getResult(st), start / 16000, n / 16000).filter(
        (x) => !words.length || x.t0 >= words[words.length - 1].t0,
      );
      words.push(...got);
      port.postMessage({
        id: m.id,
        progress: Math.min(0.99, (start + n - a) / Math.max(1, b - a)),
        partial: got.map((x) => x.w).join(' '),
      });
      await new Promise((z) => setImmediate(z));
    }
  };
  const CH = W * 200;
  for (let p = a; p < b; p += CH) {
    const x = read16k(fd, p, Math.min(CH, b - p), size);
    for (let i = 0; i + W <= x.length; i += W) vad.acceptWaveform(x.slice(i, i + W));
    await drain();
  }
  vad.flush();
  await drain();
  fs.closeSync(fd);
  return words;
}
/** Who speaks when. Long recordings are read in one go: the voices are only comparable within a single pass. */
async function speakers(m: any) {
  const size = fs.statSync(m.pcm).size,
    a = Math.floor((m.from ?? 0) * 16000),
    b = Math.min(Math.floor(size / 12), m.to ? Math.floor(m.to * 16000) : 1e12),
    fd = fs.openSync(m.pcm, 'r'),
    x = new Float32Array(b - a),
    CH = 16000 * 60;
  for (let p = a; p < b; p += CH) {
    const n = Math.min(CH, b - p);
    x.set(read16k(fd, p, n, size), p - a);
    port.postMessage({ id: m.id, progress: (0.1 * (p - a)) / (b - a) });
    await new Promise((z) => setImmediate(z));
  }
  fs.closeSync(fd);
  const d = new (S().OfflineSpeakerDiarization)({
    segmentation: { pyannote: { model: path.join(m.dir, 'segmentation.int8.onnx') }, numThreads: cpus, debug: 0 },
    embedding: { model: path.join(m.dir, 'embedding.onnx'), numThreads: cpus, debug: 0 },
    clustering: { numClusters: m.count || -1, threshold: 0.8 },
    minDurationOn: 0.25,
    minDurationOff: 0.4,
  });
  const o = d
      .process(x)
      .map((s: any) => [s.start + a / 16000, s.end + a / 16000, s.speaker] as [number, number, number])
      .sort((p: number[], q: number[]) => p[0] - q[0]),
    ids = new Map<number, number>();
  for (const s of o) {
    if (!ids.has(s[2])) ids.set(s[2], ids.size);
    s[2] = ids.get(s[2])!;
  }
  return { segs: o, count: ids.size };
}
async function clean(m: any) {
  const d = new (S().OfflineSpeechDenoiser)({ model: { dpdfnet: { model: m.model }, numThreads: cpus, debug: 0 } }),
    sr = 48000,
    size = fs.statSync(m.pcm).size,
    N = Math.floor(size / 4),
    fd = fs.openSync(m.pcm, 'r'),
    od = fs.openSync(m.out + '.part', 'w'),
    CH = sr * 20,
    OV = sr >> 1;
  let tail: Float32Array[] | null = null;
  for (let p = 0; p < N; p += CH) {
    const n = Math.min(CH + OV, N - p),
      b = Buffer.alloc(n * 4);
    fs.readSync(fd, b, 0, n * 4, p * 4);
    const x = new Int16Array(b.buffer, b.byteOffset, n * 2),
      L = new Float32Array(n),
      R = new Float32Array(n);
    let diff = 0;
    for (let i = 0; i < n; i++) {
      L[i] = x[2 * i] / 32768;
      R[i] = x[2 * i + 1] / 32768;
      diff = Math.max(diff, Math.abs(L[i] - R[i]));
    }
    const go = (s: Float32Array) => {
      const y = d.run({ samples: s, sampleRate: sr, enableExternalBuffer: false }).samples as Float32Array;
      const o = new Float32Array(n);
      o.set(y.subarray(0, n));
      return o;
    };
    const l = go(L),
      r = diff > 0.002 ? go(R) : l,
      last = p + CH >= N,
      len = last ? n : CH,
      o = Buffer.alloc(len * 4);
    for (let i = 0; i < len; i++) {
      let a = l[i],
        c = r[i];
      if (tail && i < OV) {
        const u = i / OV;
        a = a * u + tail[0][i] * (1 - u);
        c = c * u + tail[1][i] * (1 - u);
      }
      o.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(a * 32767))), i * 4);
      o.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(c * 32767))), i * 4 + 2);
    }
    tail = last ? null : [l.slice(CH, CH + OV), r.slice(CH, CH + OV)];
    fs.writeSync(od, o);
    port.postMessage({ id: m.id, progress: Math.min(1, (p + len) / N) });
    await new Promise((z) => setImmediate(z));
  }
  fs.closeSync(fd);
  fs.closeSync(od);
  fs.renameSync(m.out + '.part', m.out);
}
if (port)
  port.on('message', async (e: any) => {
    const m = e.data;
    try {
      port.postMessage({
        id: m.id,
        ok: m.cmd === 'asr' ? await asr(m) : m.cmd === 'speakers' ? await speakers(m) : (await clean(m), true),
      });
    } catch (x: any) {
      port.postMessage({ id: m.id, err: String(x?.message || x) });
    }
  });
