import { BLOCK, FilePcm, MixCtx, Mixer } from './mixer';
import { FFT, Loudness, SR } from './dsp';
import { fpsVal } from '../core/time';
import type { Project, Sequence } from '../core/types';
const ctx = new MixCtx(),
  live = new Mixer(ctx);
let out: MessagePort | null = null,
  epoch = 0,
  playing = false,
  t = 0,
  end = 0,
  sent = 0,
  used = 0,
  rate = 1,
  seqId = '',
  grain = 0,
  override: Sequence | null = null;
const loud = new Loudness();
const seq = () => override || ctx.p?.sequences[seqId || ctx.p.active];
const AHEAD = SR * 0.3;
let looping = false;
async function loop() {
  if (looping) return;
  looping = true;
  const e = epoch;
  const L = new Float32Array(BLOCK),
    R = new Float32Array(BLOCK);
  try {
    while (playing && e === epoch) {
      if (sent - used > AHEAD) {
        await new Promise((r) => setTimeout(r, 12));
        continue;
      }
      const s = seq();
      if (!s) break;
      const n = BLOCK,
        a = new Float32Array(n),
        b = new Float32Array(n);
      const at = t;
      if (rate === 1) await live.render(s, t, a, b, n);
      else if (rate > 1 && rate <= 4) {
        for (let k = 0; k < rate; k++) {
          await live.render(s, t + k * n, L, R, n);
          for (let i = 0; i < n; i += rate) {
            const o = (k * n + i) / rate;
            a[o] = L[i];
            b[o] = R[i];
          }
        }
      }
      if (e !== epoch) break;
      loud.push(a, b, n);
      t += n * rate;
      sent += n;
      if (grain && sent >= grain) {
        for (let i = 0; i < n; i++) {
          const g = 1 - i / n;
          a[i] *= g;
          b[i] *= g;
        }
        playing = false;
      }
      if (sent === n && grain)
        for (let i = 0; i < 128; i++) {
          a[i] *= i / 128;
          b[i] *= i / 128;
        }
      postMessage({
        type: 'meter',
        epoch: e,
        at: sent - n,
        m: { ...live.meters },
        out: [...live.out],
        lufs: [loud.momentary(), loud.short(), loud.integrated()],
      });
      out?.postMessage({ epoch: e, L: a, R: b, at }, [a.buffer, b.buffer]);
    }
  } catch (x) {
    postMessage({ type: 'error', error: String(x) });
  }
  looping = false;
  if (playing) void loop();
  void end;
}
/** Loudness envelope of a whole recording, one value per 10 ms, in dB. */
async function envelope(path: string, dur: number, id?: string): Promise<Float32Array> {
  const p = new FilePcm(path),
    H = 480,
    n = Math.floor((dur * SR) / H),
    o = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    if (i % 100 === 0) {
      const w = p.ensure(i * H, i * H + SR);
      if (w) await w;
      if (id && i % 5000 === 0) postMessage({ type: 'progress', id, p: i / n });
    }
    let e = 0;
    for (let j = 0; j < H; j += 2) {
      const v = (p.at(i * H + j, 0) + p.at(i * H + j, 1)) / 2;
      e += v * v;
    }
    o[i] = 10 * Math.log10(e / (H / 2) + 1e-10);
  }
  return o;
}
/** Offset (seconds) of b relative to a, from their sound. */
async function align(a: string, da: number, b: string, db: number): Promise<{ off: number; score: number }> {
  const on = (e: Float32Array) => {
    const o = new Float32Array(e.length);
    for (let i = 1; i < e.length; i++) o[i] = Math.max(0, Math.max(-60, e[i]) - Math.max(-60, e[i - 1]));
    let m = 0;
    for (const x of o) m += x;
    m /= o.length;
    for (let i = 0; i < o.length; i++) o[i] -= m;
    return o;
  };
  const A = on(await envelope(a, da)),
    B = on(await envelope(b, db));
  let N = 1;
  while (N < A.length + B.length) N <<= 1;
  const f = new FFT(N),
    ar = new Float64Array(N),
    ai = new Float64Array(N),
    br = new Float64Array(N),
    bi = new Float64Array(N);
  ar.set(A);
  br.set(B);
  f.run(ar, ai);
  f.run(br, bi);
  for (let i = 0; i < N; i++) {
    const x = ar[i] * br[i] + ai[i] * bi[i],
      y = ai[i] * br[i] - ar[i] * bi[i];
    ar[i] = x;
    ai[i] = y;
  }
  f.run(ar, ai, true);
  let best = -1,
    bi2 = 0,
    e = 0;
  for (let i = 0; i < N; i++) {
    e += ar[i] * ar[i];
    if (ar[i] > best) {
      best = ar[i];
      bi2 = i;
    }
  }
  const lag = bi2 > N / 2 ? bi2 - N : bi2;
  // refine to about 0.2 ms around the coarse match, using the loudest shared second
  const pa = new FilePcm(a),
    pb = new FilePcm(b),
    lo = Math.max(0, lag * 480),
    hi = Math.min(da, db + lag / 100) * SR;
  let bestE = -1,
    st = lo;
  for (let i = Math.ceil(lo / 480); i < Math.floor(hi / 480) - 200; i += 50) {
    let s = 0;
    for (let j = 0; j < 200; j += 4) s += Math.max(0, A[i + j] || 0);
    if (s > bestE) {
      bestE = s;
      st = i * 480;
    }
  }
  const n = Math.min(SR * 2, Math.max(0, hi - st));
  if (n < SR / 4) return { off: lag / 100, score: best / Math.sqrt(e / N + 1e-9) };
  await pa.ensure(st, st + n);
  await pb.ensure(st - lag * 480 - 2000, st - lag * 480 + n + 2000);
  let bc = -1e18,
    bo = 0;
  const cor = (o: number, step: number) => {
    let s = 0,
      q = 1e-9;
    for (let i = 0; i < n; i += step) {
      const u = pa.at(st + i, 0) + pa.at(st + i, 1),
        v = pb.at(st - lag * 480 + i + o, 0) + pb.at(st - lag * 480 + i + o, 1);
      s += u * v;
      q += v * v;
    }
    return s / Math.sqrt(q);
  };
  for (let o = -1440; o <= 1440; o += 6) {
    const c = cor(o, 7);
    if (c > bc) {
      bc = c;
      bo = o;
    }
  }
  const c0 = bo;
  for (let o = c0 - 6; o <= c0 + 6; o++) {
    const c = cor(o, 5);
    if (c > bc) {
      bc = c;
      bo = o;
    }
  }
  return { off: (lag * 480 - bo) / SR, score: best / Math.sqrt(e / N + 1e-9) };
}
const norm = (a: Float32Array) => {
  let m = 0,
    q = 0;
  const n = a.length || 1;
  for (const v of a) m += v;
  m /= n;
  for (const v of a) q += (v - m) ** 2;
  const d = Math.sqrt(q / n) || 1;
  return a.map((v) => (v - m) / d);
};
/** Tempo from spectral change, position from hit power too: hats and bass lines change the sound as much as a kick or snare, but have far less power.
 *  Autocorrelation with a preference near 120 BPM finds the period, dynamic programming the beats, and a last check settles beat against off-beat. */
export function findBeats(on: Float32Array, hit: Float32Array, rate: number): { t: number[]; bpm: number } {
  const n = on.length;
  if (n < rate * 3) return { t: [], bpm: 0 };
  let m = 0;
  for (const v of on) m += v;
  m /= n;
  let sd = 0;
  for (const v of on) sd += (v - m) ** 2;
  sd = Math.sqrt(sd / n) || 1;
  const x = on.map((v) => Math.max(-0.5, (v - m) / sd));
  if (sd < 1e-6) return { t: [], bpm: 0 };
  const lo = Math.floor((rate * 60) / 210),
    hi = Math.ceil((rate * 60) / 55),
    ac = new Float64Array(hi * 2 + 2);
  for (let l = lo; l < ac.length; l++) {
    let s = 0;
    for (let i = l; i < n; i++) s += x[i] * x[i - l];
    ac[l] = s / (n - l);
  }
  let best = -1e9,
    P = lo;
  for (let l = lo; l <= hi; l++) {
    const pr = Math.exp(-0.5 * (Math.log2(l / (rate * 0.5)) / 0.9) ** 2),
      v = (ac[l] + 0.5 * Math.max(ac[2 * l] || 0, ac[2 * l - 1] || 0, ac[2 * l + 1] || 0)) * pr;
    if (v > best) {
      best = v;
      P = l;
    }
  }
  let per = P;
  if (P > lo && P < hi) {
    const a = ac[P - 1],
      b = ac[P],
      c = ac[P + 1],
      d = a - 2 * b + c;
    if (d < 0) per = P + (0.5 * (a - c)) / d;
  }
  const hs = norm(hit),
    mix = x.map((v, i) => v + 1.6 * Math.max(-0.5, hs[i]));
  const sm = new Float32Array(n),
    W = Math.max(1, Math.round(per / 32));
  for (let i = 0; i < n; i++) {
    let s = 0,
      w = 0;
    for (let j = -2 * W; j <= 2 * W; j++) {
      const g = Math.exp(-0.5 * (j / W) ** 2);
      if (i + j >= 0 && i + j < n) {
        s += g * mix[i + j];
        w += g;
      }
    }
    sm[i] = s / w;
  }
  const track = (sm: Float32Array) => {
    const C = new Float64Array(n),
      B = new Int32Array(n).fill(-1),
      a0 = Math.round(per / 2),
      b0 = Math.round(per * 2);
    for (let i = 0; i < n; i++) {
      let bv = 0,
        bi = -1;
      for (let j = Math.max(0, i - b0); j <= i - a0; j++) {
        const v = C[j] - 100 * Math.log((i - j) / per) ** 2;
        if (v > bv) {
          bv = v;
          bi = j;
        }
      }
      C[i] = sm[i] + bv;
      B[i] = bi;
    }
    let e = n - 1;
    for (let i = Math.max(0, n - Math.ceil(per * 1.2)); i < n; i++) if (C[i] > C[e]) e = i;
    const t: number[] = [];
    for (let i = e; i >= 0; i = B[i]) t.push(i);
    t.reverse();
    return t;
  };
  let t = track(sm);
  {
    const h = Math.round(per / 2),
      r = Math.max(2, Math.round(rate * 0.03)),
      pk = (i: number) => {
        let v = 0;
        for (let j = Math.max(0, i - r); j <= Math.min(n - 1, i + r); j++) v = Math.max(v, hs[j]);
        return Math.min(v, 4);
      };
    let on2 = 0,
      off = 0;
    for (const i of t) {
      on2 += pk(i);
      off += pk(i + h);
    }
    if (off > on2 * 1.1) {
      const g = sm.slice();
      for (const i of t)
        for (let j = -r; j <= r; j++) {
          if (g[i + j] != null) g[i + j] = Math.min(0, g[i + j]);
          if (g[i + h + j] != null) g[i + h + j] += 1.5;
        }
      t = track(g);
    }
  }
  const loud = Math.max(...t.map((i) => sm[i])) * 0.08;
  while (t.length > 2 && sm[t[0]] < loud) t.shift();
  while (t.length > 2 && sm[t[t.length - 1]] < loud) t.pop();
  const mean = t.length > 8 ? (t[t.length - 1] - t[0]) / (t.length - 1) : per;
  return { t: t.map((i) => i / rate), bpm: (60 * rate) / (Math.abs(mean / per - 1) < 0.02 ? mean : per) };
}
async function flux(path: string, dur: number, id: string): Promise<[Float32Array, Float32Array]> {
  const p = new FilePcm(path),
    H = 480,
    N = 1024,
    n = Math.floor((dur * SR) / H),
    o = new Float32Array(n),
    lowb = new Float32Array(n),
    bass = new Float32Array(n),
    f = new FFT(N),
    re = new Float64Array(N),
    im = new Float64Array(N),
    pv = new Float64Array(N / 2),
    pe = new Float64Array(N / 2);
  for (let i = 0; i < n; i++) {
    const c = i * H - N / 2;
    if (i % 100 === 0) {
      const w = p.ensure(Math.max(0, c), c + SR + N);
      if (w) await w;
      if (i % 2000 === 0) postMessage({ type: 'progress', id, p: i / n });
    }
    for (let j = 0; j < N; j++) {
      re[j] = (p.at(c + j, 0) + p.at(c + j, 1)) * 0.5 * (0.5 - 0.5 * Math.cos((2 * Math.PI * j) / N));
      im[j] = 0;
    }
    f.run(re, im);
    let s = 0,
      b = 0,
      l = 0;
    for (let j = 1; j < N / 2; j++) {
      const e = re[j] * re[j] + im[j] * im[j],
        v = Math.log1p(20 * Math.sqrt(e)),
        d = v - pv[j];
      if (d > 0) {
        s += d;
        if (j <= 3) l += d;
      }
      if (e > pe[j]) b += e - pe[j];
      pv[j] = v;
      pe[j] = e;
    }
    o[i] = i ? s : 0;
    bass[i] = i ? l : 0;
    lowb[i] = i ? Math.sqrt(b) : 0;
  }
  const a = norm(o),
    c = norm(bass);
  return [a.map((v, i) => v + 1.6 * c[i]), lowb];
}
let stop = false;
if (typeof self !== 'undefined')
  self.onmessage = async (ev: MessageEvent) => {
    const d = ev.data;
    switch (d.type) {
      case 'port':
        out = d.port;
        out!.onmessage = (e) => {
          if (e.data.epoch === epoch) used = e.data.used;
        };
        break;
      case 'doc':
        ctx.p = d.project as Project;
        ctx.st = d.status;
        override = d.override || null;
        break;
      case 'play':
        epoch = d.epoch;
        t = Math.round(d.t * SR);
        rate = d.rate;
        sent = used = 0;
        playing = true;
        grain = d.grain || 0;
        seqId = d.seqId || '';
        if (!grain) {
          loud.blocks.length = 0;
        }
        void loop();
        break;
      case 'stop':
        playing = false;
        epoch = -1;
        break;
      case 'cancel':
        stop = true;
        break;
      case 'env':
        try {
          const r = await envelope(d.path, d.dur, d.id);
          postMessage({ type: 'reply', id: d.id, ok: r }, [r.buffer] as any);
        } catch (e) {
          postMessage({ type: 'reply', id: d.id, err: String(e) });
        }
        break;
      case 'beats':
        try {
          postMessage({ type: 'reply', id: d.id, ok: findBeats(...(await flux(d.path, d.dur, d.id)), 100) });
        } catch (e) {
          postMessage({ type: 'reply', id: d.id, err: String(e) });
        }
        break;
      case 'align':
        try {
          postMessage({ type: 'reply', id: d.id, ok: await align(d.a, d.da, d.b, d.db) });
        } catch (e) {
          postMessage({ type: 'reply', id: d.id, err: String(e) });
        }
        break;
      case 'bounce': {
        stop = false;
        try {
          ctx.p = d.project;
          ctx.st = d.status;
          const s = ctx.p.sequences[d.seqId],
            mx = new Mixer(ctx),
            L = new Float32Array(BLOCK),
            R = new Float32Array(BLOCK),
            a = Math.round((d.from / fpsVal(s.fps)) * SR),
            b = Math.round((d.to / fpsVal(s.fps)) * SR),
            ld = new Loudness();
          let buf = new Float32Array(SR * 2 * 2),
            o = 0;
          for (let x = a; x < b; x += BLOCK) {
            if (stop) throw new Error('Cancelled');
            const n = Math.min(BLOCK, b - x);
            await mx.render(s, x, L, R, n);
            ld.push(L, R, n);
            for (let i = 0; i < n; i++) {
              buf[o++] = L[i];
              buf[o++] = R[i];
              if (o === buf.length) {
                postMessage({ type: 'chunk', id: d.id, d: buf, p: (x - a) / (b - a) }, [buf.buffer] as any);
                buf = new Float32Array(SR * 2 * 2);
                o = 0;
              }
            }
          }
          if (o) {
            const r = buf.slice(0, o);
            postMessage({ type: 'chunk', id: d.id, d: r, p: 1 }, [r.buffer] as any);
          }
          postMessage({ type: 'reply', id: d.id, ok: { lufs: ld.integrated(), peak: ld.peak } });
        } catch (e: any) {
          postMessage({ type: 'reply', id: d.id, err: String(e?.message || e) });
        }
        break;
      }
    }
  };
