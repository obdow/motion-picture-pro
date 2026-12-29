import type { AudioFx, Clip, Media, Project, Sequence, Track } from '../core/types';
import { clamp, ev, fpsVal, sourceTime } from '../core/time';
import { mediaDuration } from '../core/factory';
import { transRange } from '../render/plan';
import { Chain, chainLat, db, noisePrint, SR, toDb } from './dsp';
export const BLOCK = 1024;
const CH = SR;
export interface Pcm {
  len: number;
  ensure(a: number, b: number): Promise<void> | null;
  read(a: number, n: number, L: Float32Array, R: Float32Array): void;
  at(i: number, c: 0 | 1): number;
}
const url = (p: string) => `rw://file/f?p=${encodeURIComponent(p)}`;
abstract class Chunked implements Pcm {
  len = Infinity;
  protected m = new Map<number, Int16Array | Float32Array>();
  private w = new Map<number, Promise<void>>();
  protected scale = 1 / 32768;
  private lk = -1;
  private lc: Int16Array | Float32Array | null = null;
  protected abstract load(k: number): Promise<Int16Array | Float32Array>;
  ensure(a: number, b: number) {
    const o: Promise<void>[] = [];
    for (let k = Math.max(0, Math.floor(a / CH)); k <= Math.floor((b - 1) / CH); k++) {
      if (this.m.has(k)) continue;
      let p = this.w.get(k);
      if (!p) {
        p = this.load(k)
          .then((d) => {
            this.m.set(k, d);
            if (this.m.size > 40) {
              const f = this.m.keys().next().value!;
              this.m.delete(f);
              if (f === this.lk) this.lk = -1;
            }
          })
          .catch(() => {
            this.m.set(k, new Int16Array(0));
          })
          .finally(() => this.w.delete(k));
        this.w.set(k, p);
      }
      o.push(p);
    }
    return o.length ? Promise.all(o).then(() => undefined) : null;
  }
  at(i: number, c: 0 | 1) {
    if (i < 0) return 0;
    const k = Math.floor(i / CH);
    if (k !== this.lk) {
      this.lk = k;
      this.lc = this.m.get(k) || null;
    }
    return (this.lc?.[(i - k * CH) * 2 + c] || 0) * this.scale;
  }
  read(a: number, n: number, L: Float32Array, R: Float32Array) {
    for (let i = 0; i < n; i++) {
      L[i] = this.at(a + i, 0);
      R[i] = this.at(a + i, 1);
    }
  }
}
export class FilePcm extends Chunked {
  constructor(private path: string) {
    super();
  }
  protected async load(k: number) {
    const r = await fetch(url(this.path), { headers: { Range: `bytes=${k * CH * 4}-${(k + 1) * CH * 4 - 1}` } });
    if (!r.ok) return new Int16Array(0);
    const b = await r.arrayBuffer();
    return new Int16Array(b, 0, b.byteLength >> 1);
  }
}
/** A nested sequence presented as if it were a recording. */
class SeqPcm extends Chunked {
  private mx: Mixer;
  private q: Promise<any> = Promise.resolve();
  constructor(
    ctx: MixCtx,
    private s: Sequence,
    angle?: number,
  ) {
    super();
    this.scale = 1;
    this.mx = new Mixer(ctx, angle);
  }
  protected load(k: number) {
    const p = this.q.then(async () => {
      const o = new Float32Array(CH * 2),
        L = new Float32Array(BLOCK),
        R = new Float32Array(BLOCK);
      for (let i = 0; i < CH; i += BLOCK) {
        const n = Math.min(BLOCK, CH - i);
        await this.mx.render(this.s, k * CH + i, L, R, n);
        for (let j = 0; j < n; j++) {
          o[(i + j) * 2] = L[j];
          o[(i + j) * 2 + 1] = R[j];
        }
      }
      return o;
    });
    this.q = p.catch(() => 0);
    return p;
  }
}
export interface MixStatus {
  pcm?: string;
  clean?: string;
}
export class MixCtx {
  p!: Project;
  st: Record<string, MixStatus> = {};
  private files = new Map<string, FilePcm>();
  private nested = new WeakMap<Sequence, Map<string, SeqPcm>>();
  prints = new Map<string, Float32Array>();
  private pend = new Map<string, Promise<void>>();
  file(path: string) {
    let f = this.files.get(path);
    if (!f) {
      f = new FilePcm(path);
      this.files.set(path, f);
      if (this.files.size > 60) this.files.delete(this.files.keys().next().value!);
    }
    return f;
  }
  pcm(c: Clip, m: Media): Pcm | null {
    if (m.sequenceId) {
      const s = this.p.sequences[m.sequenceId];
      if (!s) return null;
      let q = this.nested.get(s);
      if (!q) this.nested.set(s, (q = new Map()));
      const k = m.kind === 'multicam' ? String(c.angle ?? 0) : '';
      let x = q.get(k);
      if (!x) q.set(k, (x = new SeqPcm(this, s, m.kind === 'multicam' ? (c.angle ?? 0) : undefined)));
      return x;
    }
    const s = this.st[m.id],
      f = c.audio.useClean && s?.clean ? s.clean : s?.pcm;
    return f ? this.file(f) : null;
  }
  /** Learn the noise print once per recording. */
  print(c: Clip, m: Media, pcm: Pcm): Promise<void> | null {
    const k = m.id + c.audio.useClean;
    if (this.prints.has(k)) return null;
    let p = this.pend.get(k);
    if (!p) {
      p = (async () => {
        const total = Math.floor(mediaDuration(this.p, m) * SR),
          fr: Float32Array[] = [],
          secs = Math.min(24, Math.floor(total / SR));
        for (let i = 0; i < secs; i++) {
          const a = Math.floor((i * (total - SR)) / Math.max(1, secs - 1));
          await pcm.ensure(a, a + SR);
          for (let o = 0; o + 2048 <= SR; o += 2400) {
            const L = new Float32Array(2048),
              R = new Float32Array(2048);
            pcm.read(a + o, 2048, L, R);
            for (let j = 0; j < 2048; j++) L[j] = (L[j] + R[j]) / 2;
            fr.push(L);
          }
        }
        this.prints.set(k, noisePrint(fr));
        this.pend.delete(k);
      })();
      this.pend.set(k, p);
    }
    return p;
  }
}
const W = 2048,
  HS = 1024,
  SK = 480,
  HANN = Float32Array.from({ length: W }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / W));
/** Time-stretch that keeps pitch, following any speed curve (WSOLA). */
class Stretch {
  private oL = new Float32Array(W);
  private oR = new Float32Array(W);
  private k = NaN;
  private prev = 0;
  private pos = 0;
  reset() {
    this.k = NaN;
  }
  run(pcm: Pcm, map: (n: number) => number, t: number, L: Float32Array, R: Float32Array, n: number) {
    for (let i = 0; i < n; i++) {
      const s = t + i,
        k = Math.floor(s / HS);
      if (k !== this.k) {
        if (k !== this.k + 1) {
          this.oL.fill(0);
          this.oR.fill(0);
          this.prev = NaN;
          this.k = k - 1;
          this.hop(pcm, map);
          this.k = k;
          this.hop(pcm, map);
        } else {
          this.k = k;
          this.hop(pcm, map);
        }
      }
      this.pos = s - k * HS;
      L[i] = this.oL[this.pos];
      R[i] = this.oR[this.pos];
    }
  }
  private hop(pcm: Pcm, map: (n: number) => number) {
    const { oL, oR } = this,
      x = this.k * HS,
      a = map(x + HS),
      dir = map(x + HS + 64) >= a ? 1 : -1;
    let base = Math.round(a) - dir * HS;
    if (!isNaN(this.prev)) {
      const nat = this.prev + dir * HS;
      let best = -1e9,
        bo = 0;
      for (let pass = 0, c = 0, st = 24, rg = SK; pass < 2; pass++, c = bo, st = 3, rg = 24)
        for (let o = c - rg; o <= c + rg; o += st) {
          let xy = 0,
            yy = 1e-6;
          for (let j = 0; j < HS; j += pass ? 6 : 12) {
            const u = pcm.at(nat + dir * j, 0) + pcm.at(nat + dir * j, 1),
              v = pcm.at(base + o + dir * j, 0) + pcm.at(base + o + dir * j, 1);
            xy += u * v;
            yy += v * v;
          }
          const q = xy / Math.sqrt(yy);
          if (q > best) {
            best = q;
            bo = o;
          }
        }
      base += bo;
    }
    this.prev = base;
    oL.copyWithin(0, HS);
    oL.fill(0, HS);
    oR.copyWithin(0, HS);
    oR.fill(0, HS);
    for (let j = 0; j < W; j++) {
      oL[j] += pcm.at(base + dir * j, 0) * HANN[j];
      oR[j] += pcm.at(base + dir * j, 1) * HANN[j];
    }
  }
}
class Voice {
  chain: Chain;
  next = NaN;
  st = new Stretch();
  src: any;
  constructor(print?: Float32Array) {
    this.chain = new Chain(print);
  }
}
interface Bus {
  chain: Chain;
  L: Float32Array;
  R: Float32Array;
  duck: number;
  env: number;
  peak: [number, number];
}
export class Mixer {
  private voices = new Map<string, Voice>();
  private buses = new Map<string, Bus>();
  private master = new Chain();
  private pos = NaN;
  private tl = new Float32Array(BLOCK);
  private tr = new Float32Array(BLOCK);
  meters: Record<string, [number, number]> = {};
  out: [number, number] = [0, 0];
  solo = false;
  constructor(
    public ctx: MixCtx,
    private only?: number,
  ) {}
  reset() {
    this.voices.clear();
    this.buses.clear();
    this.master = new Chain();
    this.pos = NaN;
  }
  /** Render n (<= BLOCK) samples starting at timeline sample t. Seeks are pre-rolled so effects are settled. */
  async render(s: Sequence, t: number, L: Float32Array, R: Float32Array, n: number) {
    if (t !== this.pos) {
      this.reset();
      const pre = 8 * BLOCK;
      for (let x = t - pre; x < t; x += BLOCK) await this.block(s, x, L, R, BLOCK);
    }
    await this.block(s, t, L, R, n);
    this.pos = t + n;
  }
  private async block(s: Sequence, t: number, L: Float32Array, R: Float32Array, n: number) {
    L.fill(0, 0, n);
    R.fill(0, 0, n);
    this.master.sync(s.masterFx);
    const lm = this.master.lat,
      tracks = s.tracks.filter((x) => x.kind === 'audio'),
      anySolo = tracks.some((x) => x.solo),
      pick = this.only == null ? tracks : tracks[this.only] ? [tracks[this.only]] : [];
    const used = new Set<string>();
    const go = async (tk: Track) => {
      let b = this.buses.get(tk.id);
      if (!b)
        this.buses.set(
          tk.id,
          (b = { chain: new Chain(), L: new Float32Array(BLOCK), R: new Float32Array(BLOCK), duck: 0, env: 0, peak: [0, 0] }),
        );
      used.add(tk.id);
      b.L.fill(0);
      b.R.fill(0);
      b.chain.sync(tk.fx);
      await this.clips(s, tk, t + lm + b.chain.lat, n, b.L, b.R);
      b.chain.run(b.L, b.R, n);
      return b;
    };
    const duckSrc = new Set(pick.filter((x) => x.duck.on && x.duck.source).map((x) => x.duck.source));
    const f0 = ((t + lm) / SR) * fpsVal(s.fps);
    const order = [...pick].sort((a, b) => +(a.duck.on && !!a.duck.source) - +(b.duck.on && !!b.duck.source));
    for (const tk of order) {
      const on = this.only != null || (anySolo ? tk.solo : !tk.muted);
      if (!on && !duckSrc.has(tk.id)) {
        this.meters[tk.id] = [0, 0];
        continue;
      }
      const b = await go(tk);
      const g0 = db(ev(tk.gain, f0)),
        g1 = db(ev(tk.gain, f0 + (n / SR) * fpsVal(s.fps))),
        pl = Math.min(1, 1 - tk.pan / 100),
        pr = Math.min(1, 1 + tk.pan / 100);
      let d0 = b.duck;
      if (tk.duck.on && tk.duck.source) {
        const q = this.buses.get(tk.duck.source);
        let e = 0;
        if (q && used.has(tk.duck.source)) for (let i = 0; i < n; i++) e += q.L[i] * q.L[i] + q.R[i] * q.R[i];
        const lv = 10 * Math.log10(e / (2 * n) + 1e-10);
        if (lv > tk.duck.threshold) b.env = 0.22 * SR;
        else b.env = Math.max(0, b.env - n);
        const tg = b.env > 0 ? tk.duck.amount : 0,
          tc = tg > b.duck ? tk.duck.attack : tk.duck.release;
        b.duck += (tg - b.duck) * (1 - Math.exp(-n / SR / (tc / 1000)));
      } else b.duck = d0 = 0;
      const k0 = g0 * db(-d0),
        k1 = g1 * db(-b.duck);
      let p0 = 0,
        p1 = 0;
      for (let i = 0; i < n; i++) {
        const g = k0 + ((k1 - k0) * i) / n,
          a = b.L[i] * g * pl,
          c = b.R[i] * g * pr;
        if (on) {
          L[i] += a;
          R[i] += c;
        }
        if (a > p0 || -a > p0) p0 = Math.abs(a);
        if (c > p1 || -c > p1) p1 = Math.abs(c);
      }
      this.meters[tk.id] = [p0, p1];
    }
    this.master.run(L, R, n);
    const mg = db(s.masterGain);
    let p0 = 0,
      p1 = 0;
    for (let i = 0; i < n; i++) {
      L[i] *= mg;
      R[i] *= mg;
      p0 = Math.max(p0, Math.abs(L[i]));
      p1 = Math.max(p1, Math.abs(R[i]));
    }
    this.out = [p0, p1];
  }
  private async clips(s: Sequence, tk: Track, t: number, n: number, L: Float32Array, R: Float32Array) {
    const fps = fpsVal(s.fps),
      spf = SR / fps,
      live = new Set<string>();
    for (const c of tk.clips) {
      let a = c.start,
        b = c.start + c.dur;
      const xs = tk.transitions.filter((x) => x.left === c.id || x.right === c.id);
      for (const x of xs) {
        const r = transRange(tk, x);
        if (r && x.left && x.right) {
          if (x.right === c.id) a = Math.min(a, r[0]);
          else b = Math.max(b, r[1]);
        }
      }
      const as = Math.round(a * spf),
        bs = Math.round(b * spf);
      if (t + n <= as || t >= bs || !c.enabled || c.type !== 'media') continue;
      const m = this.ctx.p.media[c.mediaId!];
      if (!m) continue;
      const pcm = this.ctx.pcm(c, m);
      if (!pcm) continue;
      const needsPrint = c.audio.fx.some((f) => f.enabled && f.type === 'denoise');
      if (needsPrint) await this.ctx.print(c, m, pcm);
      live.add(c.id);
      let v = this.voices.get(c.id);
      if (!v || v.src !== pcm) {
        v = new Voice(needsPrint ? this.ctx.prints.get(m.id + c.audio.useClean) : undefined);
        v.src = pcm;
        this.voices.set(c.id, v);
      }
      const changed = v.chain.sync(c.audio.fx),
        lat = v.chain.lat,
        X = this.tl,
        Y = this.tr;
      if ((changed || v.next !== t) && v.chain.procs.length) {
        const warm = Math.ceil((lat + 3 * BLOCK) / BLOCK) * BLOCK;
        for (let x = t - warm; x < t; x += BLOCK) {
          await this.source(v, c, m, pcm, x + lat - c.start * spf, fps, X, Y, BLOCK);
          v.chain.run(X, Y, BLOCK);
        }
      }
      await this.source(v, c, m, pcm, t + lat - c.start * spf, fps, X, Y, n);
      v.chain.run(X, Y, n);
      v.next = t + n;
      const f0 = t / spf - c.start,
        f1 = (t + n) / spf - c.start,
        g0 = db(ev(c.audio.gain, f0)),
        g1 = db(ev(c.audio.gain, f1)),
        pan = ev(c.audio.pan, f0) / 100,
        pl = Math.min(1, 1 - pan),
        pr = Math.min(1, 1 + pan),
        fi = c.audio.fadeIn * spf,
        fo = c.audio.fadeOut * spf,
        len = c.dur * spf,
        o0 = t - c.start * spf;
      const tr = xs.map((x) => {
        const r = transRange(tk, x)!;
        return { out: x.left === c.id, a: (r[0] - c.start) * spf, d: (r[1] - r[0]) * spf, pw: x.type !== 'xgain' };
      });
      for (let i = 0; i < n; i++) {
        const q = t + i;
        if (q < as || q >= bs) continue;
        const o = o0 + i;
        let g = g0 + ((g1 - g0) * i) / n;
        if (fi > 0 && o < fi) g *= Math.sin((clamp(o / fi, 0, 1) * Math.PI) / 2);
        if (fo > 0 && o > len - fo) g *= Math.sin((clamp((len - o) / fo, 0, 1) * Math.PI) / 2);
        for (const x of tr) {
          let u = clamp((o - x.a) / x.d, 0, 1);
          if (x.out) u = 1 - u;
          g *= x.pw ? Math.sin((u * Math.PI) / 2) : u;
        }
        const e = Math.min(1, (q - as) / 48, (bs - q) / 48);
        L[i] += X[i] * g * pl * e;
        R[i] += Y[i] * g * pr * e;
      }
    }
    for (const k of this.voices.keys()) if (!live.has(k) && tk.clips.some((c) => c.id === k)) this.voices.delete(k);
  }
  /** Raw clip audio at a local sample offset, after speed changes and channel choice. */
  private async source(
    v: Voice,
    c: Clip,
    m: Media,
    pcm: Pcm,
    o: number,
    fps: number,
    L: Float32Array,
    R: Float32Array,
    n: number,
  ) {
    const spf = SR / fps,
      sp = typeof c.speed === 'number' ? c.speed : 0,
      map = (x: number) => sourceTime(c, x / spf, fps) * SR,
      end = mediaDuration(this.ctx.p, m) * SR;
    o = Math.round(o);
    if (sp === 1 && !c.reverse) {
      const a = Math.round(c.srcIn * SR) + o;
      const w = pcm.ensure(a, a + n);
      if (w) await w;
      pcm.read(a, n, L, R);
      if (a + n > end) for (let i = Math.max(0, Math.floor(end - a)); i < n; i++) L[i] = R[i] = 0;
    } else if (sp <= 0.0001 && typeof c.speed === 'number') {
      L.fill(0, 0, n);
      R.fill(0, 0, n);
    } else {
      const a = map(o),
        b = map(o + n),
        r = Math.abs(b - a) / n,
        w = pcm.ensure(Math.min(a, b) - 8 * W * Math.max(1, r), Math.max(a, b) + 8 * W * Math.max(1, r));
      if (w) await w;
      if (c.audio.preservePitch && r > 0.2 && r < 5) v.st.run(pcm, map, o, L, R, n);
      else {
        let p = a;
        for (let i = 0; i < n; i++) {
          p = a + ((b - a) * i) / n;
          const j = Math.floor(p),
            f = p - j;
          L[i] = pcm.at(j, 0) * (1 - f) + pcm.at(j + 1, 0) * f;
          R[i] = pcm.at(j, 1) * (1 - f) + pcm.at(j + 1, 1) * f;
        }
      }
    }
    const q = c.audio.channel;
    if (q !== 'stereo')
      for (let i = 0; i < n; i++) {
        const x = q === 'left' ? L[i] : q === 'right' ? R[i] : (L[i] + R[i]) / 2;
        L[i] = R[i] = x;
      }
  }
}
export { chainLat, toDb };
export type { AudioFx };
