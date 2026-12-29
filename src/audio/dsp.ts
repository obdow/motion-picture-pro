import type { AudioFx } from '../core/types';
import { clamp } from '../core/time';
export const SR = 48000;
export const db = (v: number) => 10 ** (v / 20);
export const toDb = (v: number) => 20 * Math.log10(Math.max(1e-9, v));
export interface Proc {
  lat: number;
  set(p: Record<string, number>): void;
  run(L: Float32Array, R: Float32Array, n: number): void;
}
class Biquad {
  b0 = 1;
  b1 = 0;
  b2 = 0;
  a1 = 0;
  a2 = 0;
  private z = new Float64Array(4);
  on = false;
  set(type: 'hp' | 'lp' | 'ls' | 'hs' | 'pk', f: number, g: number, q: number) {
    f = clamp(f, 5, SR * 0.49);
    const A = 10 ** (g / 40),
      w = (2 * Math.PI * f) / SR,
      c = Math.cos(w),
      s = Math.sin(w),
      al = s / (2 * q),
      r = 2 * Math.sqrt(A) * al;
    let b0, b1, b2, a0, a1, a2;
    if (type === 'hp') {
      b0 = (1 + c) / 2;
      b1 = -(1 + c);
      b2 = b0;
      a0 = 1 + al;
      a1 = -2 * c;
      a2 = 1 - al;
    } else if (type === 'lp') {
      b0 = (1 - c) / 2;
      b1 = 1 - c;
      b2 = b0;
      a0 = 1 + al;
      a1 = -2 * c;
      a2 = 1 - al;
    } else if (type === 'pk') {
      b0 = 1 + al * A;
      b1 = -2 * c;
      b2 = 1 - al * A;
      a0 = 1 + al / A;
      a1 = -2 * c;
      a2 = 1 - al / A;
    } else if (type === 'ls') {
      b0 = A * (A + 1 - (A - 1) * c + r);
      b1 = 2 * A * (A - 1 - (A + 1) * c);
      b2 = A * (A + 1 - (A - 1) * c - r);
      a0 = A + 1 + (A - 1) * c + r;
      a1 = -2 * (A - 1 + (A + 1) * c);
      a2 = A + 1 + (A - 1) * c - r;
    } else {
      b0 = A * (A + 1 + (A - 1) * c + r);
      b1 = -2 * A * (A - 1 + (A + 1) * c);
      b2 = A * (A + 1 + (A - 1) * c - r);
      a0 = A + 1 - (A - 1) * c + r;
      a1 = 2 * (A - 1 - (A + 1) * c);
      a2 = A + 1 - (A - 1) * c - r;
    }
    this.b0 = b0 / a0;
    this.b1 = b1 / a0;
    this.b2 = b2 / a0;
    this.a1 = a1 / a0;
    this.a2 = a2 / a0;
    this.on = true;
  }
  run(x: Float32Array, n: number, ch: 0 | 1) {
    if (!this.on) return;
    const { b0, b1, b2, a1, a2, z } = this,
      k = ch * 2;
    let p = z[k],
      q = z[k + 1];
    for (let i = 0; i < n; i++) {
      const v = x[i],
        y = b0 * v + p;
      p = b1 * v - a1 * y + q;
      q = b2 * v - a2 * y;
      x[i] = y;
    }
    z[k] = Math.abs(p) < 1e-18 ? 0 : p;
    z[k + 1] = Math.abs(q) < 1e-18 ? 0 : q;
  }
  mag(f: number) {
    const w = (2 * Math.PI * f) / SR,
      c = Math.cos(w),
      s = Math.sin(w),
      c2 = Math.cos(2 * w),
      s2 = Math.sin(2 * w),
      nr = this.b0 + this.b1 * c + this.b2 * c2,
      ni = this.b1 * s + this.b2 * s2,
      dr = 1 + this.a1 * c + this.a2 * c2,
      di = this.a1 * s + this.a2 * s2;
    return this.on ? Math.sqrt((nr * nr + ni * ni) / (dr * dr + di * di)) : 1;
  }
}
export class Eq implements Proc {
  lat = 0;
  private b = Array.from({ length: 6 }, () => new Biquad());
  set(p: Record<string, number>) {
    const [a, b, c, d, e, f] = this.b;
    a.on = c.on = b.on = d.on = e.on = f.on = false;
    if (p.hp > 12) a.set('hp', p.hp, 0, 0.707);
    if (p.lsg) b.set('ls', p.lsf, p.lsg, 0.707);
    if (p.p1g) c.set('pk', p.p1f, p.p1g, p.p1q);
    if (p.p2g) d.set('pk', p.p2f, p.p2g, p.p2q);
    if (p.hsg) e.set('hs', p.hsf, p.hsg, 0.707);
    if (p.lp < 21500) f.set('lp', p.lp, 0, 0.707);
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    for (const q of this.b) {
      q.run(L, n, 0);
      q.run(R, n, 1);
    }
  }
  response(f: number) {
    return this.b.reduce((m, q) => m * q.mag(f), 1);
  }
}
const co = (ms: number) => Math.exp(-1 / (Math.max(0.05, ms) * 0.001 * SR));
class Comp implements Proc {
  lat = 0;
  private e = 0;
  private p: any = {};
  reduction = 0;
  set(p: any) {
    this.p = p;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const { threshold: T, ratio, knee, makeup } = this.p,
      a = co(this.p.attack),
      r = co(this.p.release),
      k = 1 - 1 / ratio,
      m = db(makeup);
    let e = this.e,
      w = 0;
    for (let i = 0; i < n; i++) {
      const x = toDb(Math.max(Math.abs(L[i]), Math.abs(R[i]))),
        o = x - T;
      const g = knee > 0 && Math.abs(o) < knee / 2 ? (k * (o + knee / 2) ** 2) / (2 * knee) : o > 0 ? k * o : 0;
      e = g > e ? a * e + (1 - a) * g : r * e + (1 - r) * g;
      const v = 10 ** (-e / 20) * m;
      L[i] *= v;
      R[i] *= v;
      if (e > w) w = e;
    }
    this.e = e;
    this.reduction = w;
  }
}
class Gate implements Proc {
  lat = 0;
  private g = 1;
  private env = 0;
  private hold = 0;
  private p: any = {};
  set(p: any) {
    this.p = p;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const T = db(this.p.threshold),
      F = db(-this.p.range),
      a = co(this.p.attack),
      r = co(this.p.release),
      er = co(12);
    for (let i = 0; i < n; i++) {
      const x = Math.max(Math.abs(L[i]), Math.abs(R[i]));
      this.env = Math.max(x, this.env * er);
      if (this.env > T) this.hold = SR * 0.06;
      else if (this.hold > 0) this.hold--;
      const t = this.hold > 0 ? 1 : F;
      this.g = t > this.g ? a * this.g + (1 - a) * t : r * this.g + (1 - r) * t;
      L[i] *= this.g;
      R[i] *= this.g;
    }
  }
}
class DeEss implements Proc {
  lat = 0;
  private h = new Biquad();
  private e = 0;
  private p: any = {};
  private A = new Float32Array(0);
  private B = new Float32Array(0);
  set(p: any) {
    this.p = p;
    this.h.set('hp', p.freq, 0, 0.707);
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    if (this.A.length < n) {
      this.A = new Float32Array(n);
      this.B = new Float32Array(n);
    }
    const { A, B } = this;
    A.set(L.subarray(0, n));
    B.set(R.subarray(0, n));
    this.h.run(A, n, 0);
    this.h.run(B, n, 1);
    const a = co(1),
      r = co(60);
    for (let i = 0; i < n; i++) {
      const g = clamp(toDb(Math.max(Math.abs(A[i]), Math.abs(B[i]))) - this.p.threshold, 0, this.p.amount);
      this.e = g > this.e ? a * this.e + (1 - a) * g : r * this.e + (1 - r) * g;
      const c = 1 - 10 ** (-this.e / 20);
      L[i] -= A[i] * c;
      R[i] -= B[i] * c;
    }
  }
}
export class Limiter implements Proc {
  lat = 240;
  private bl = new Float32Array(240);
  private br = new Float32Array(240);
  private pk = new Float32Array(240);
  private i = 0;
  private g = 1;
  private p: any = { ceiling: -1, release: 80, drive: 0 };
  set(p: any) {
    this.p = p;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const c = db(this.p.ceiling),
      d = db(this.p.drive || 0),
      r = co(this.p.release),
      N = 240;
    let need = 0;
    for (let i = 0; i < N; i++) need = Math.max(need, this.pk[i]);
    let recount = 0;
    for (let i = 0; i < n; i++) {
      const l = L[i] * d,
        q = R[i] * d,
        k = this.i,
        a = Math.max(Math.abs(l), Math.abs(q)),
        old = this.pk[k],
        ol = this.bl[k],
        or = this.br[k];
      this.bl[k] = l;
      this.br[k] = q;
      this.pk[k] = a;
      if (a >= need) need = a;
      else if (old >= need) {
        need = 0;
        for (let j = 0; j < N; j++) if (this.pk[j] > need) need = this.pk[j];
        recount++;
      }
      this.i = (k + 1) % N;
      const t = need > c ? c / need : 1;
      if (t < this.g) this.g = Math.max(t, this.g - ((1 - t) / 200) * 1.6);
      else this.g = r * this.g + (1 - r) * t;
      const v = Math.max(Math.abs(ol), Math.abs(or)),
        f = v * this.g > c ? c / v : this.g;
      L[i] = ol * f;
      R[i] = or * f;
    }
    void recount;
  }
}
class Reverb implements Proc {
  lat = 0;
  private c: { b: Float32Array; i: number; s: number }[][];
  private a: { b: Float32Array; i: number }[][];
  private p: any = {};
  constructor() {
    const C = [1557, 1617, 1491, 1422, 1277, 1356, 1188, 1116],
      A = [225, 556, 441, 341],
      k = SR / 44100;
    this.c = [0, 23].map((o) => C.map((x) => ({ b: new Float32Array(Math.round((x + o) * k)), i: 0, s: 0 })));
    this.a = [0, 23].map((o) => A.map((x) => ({ b: new Float32Array(Math.round((x + o) * k)), i: 0 })));
  }
  set(p: any) {
    this.p = p;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const fb = 0.7 + (this.p.size / 100) * 0.28,
      d = (this.p.damp / 100) * 0.6,
      m = this.p.mix / 100;
    for (let i = 0; i < n; i++) {
      const x = (L[i] + R[i]) * 0.015,
        o = [0, 0];
      for (let ch = 0; ch < 2; ch++) {
        let y = 0;
        for (const c of this.c[ch]) {
          const v = c.b[c.i];
          y += v;
          c.s = v * (1 - d) + c.s * d;
          c.b[c.i] = x + c.s * fb + 1e-20;
          if (++c.i >= c.b.length) c.i = 0;
        }
        for (const a of this.a[ch]) {
          const v = a.b[a.i],
            u = -y + v;
          a.b[a.i] = y + v * 0.5;
          y = u;
          if (++a.i >= a.b.length) a.i = 0;
        }
        o[ch] = y;
      }
      L[i] = L[i] * (1 - m * 0.6) + o[0] * m * 3;
      R[i] = R[i] * (1 - m * 0.6) + o[1] * m * 3;
    }
  }
}
class Delay implements Proc {
  lat = 0;
  private l = new Float32Array(SR * 2);
  private r = new Float32Array(SR * 2);
  private i = 0;
  private p: any = {};
  set(p: any) {
    this.p = p;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const N = this.l.length,
      d = Math.round((this.p.time / 1000) * SR),
      f = this.p.feedback / 100,
      m = this.p.mix / 100;
    for (let i = 0; i < n; i++) {
      const j = (this.i - d + N) % N,
        a = this.l[j],
        b = this.r[j];
      this.l[this.i] = L[i] + a * f;
      this.r[this.i] = R[i] + b * f;
      L[i] += a * m;
      R[i] += b * m;
      if (++this.i >= N) this.i = 0;
    }
  }
}
/** Two-tap crossfading pitch shifter */
class Pitch implements Proc {
  lat = 1024;
  private W = 2048;
  private l = new Float32Array(8192);
  private r = new Float32Array(8192);
  private i = 0;
  private ph = 0;
  private k = 1;
  set(p: any) {
    this.k = 2 ** ((p.semi || 0) / 12);
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const { W, l, r } = this,
      inc = (1 - this.k) / W;
    const rd = (b: Float32Array, d: number) => {
      const x = this.i - d + 16384,
        j = Math.floor(x),
        f = x - j;
      return b[j & 8191] * (1 - f) + b[(j + 1) & 8191] * f;
    };
    for (let i = 0; i < n; i++) {
      l[this.i] = L[i];
      r[this.i] = R[i];
      const a = this.ph,
        b = (a + 0.5) % 1,
        ga = Math.sin(Math.PI * a) ** 2,
        gb = 1 - ga;
      if (Math.abs(this.k - 1) < 1e-4) {
        L[i] = l[(this.i - 1024 + 8192) & 8191];
        R[i] = r[(this.i - 1024 + 8192) & 8191];
      } else {
        L[i] = rd(l, a * W + 1) * ga + rd(l, b * W + 1) * gb;
        R[i] = rd(r, a * W + 1) * ga + rd(r, b * W + 1) * gb;
      }
      this.ph = (a + inc + 1) % 1;
      this.i = (this.i + 1) & 8191;
    }
  }
}
export class FFT {
  private c: Float64Array;
  private s: Float64Array;
  private rv: Uint32Array;
  constructor(public n: number) {
    this.c = new Float64Array(n / 2);
    this.s = new Float64Array(n / 2);
    for (let i = 0; i < n / 2; i++) {
      this.c[i] = Math.cos((2 * Math.PI * i) / n);
      this.s[i] = Math.sin((2 * Math.PI * i) / n);
    }
    const b = Math.log2(n);
    this.rv = new Uint32Array(n);
    for (let i = 0; i < n; i++) {
      let r = 0;
      for (let j = 0; j < b; j++) if (i & (1 << j)) r |= 1 << (b - 1 - j);
      this.rv[i] = r;
    }
  }
  run(re: Float64Array, im: Float64Array, inv = false) {
    const { n, rv, c, s } = this;
    for (let i = 0; i < n; i++) {
      const j = rv[i];
      if (j > i) {
        let t = re[i];
        re[i] = re[j];
        re[j] = t;
        t = im[i];
        im[i] = im[j];
        im[j] = t;
      }
    }
    for (let sz = 2; sz <= n; sz <<= 1) {
      const h = sz >> 1,
        st = n / sz;
      for (let i = 0; i < n; i += sz)
        for (let j = 0, k = 0; j < h; j++, k += st) {
          const w = c[k],
            v = inv ? s[k] : -s[k],
            a = i + j,
            b = a + h,
            xr = re[b] * w - im[b] * v,
            xi = re[b] * v + im[b] * w;
          re[b] = re[a] - xr;
          im[b] = im[a] - xi;
          re[a] += xr;
          im[a] += xi;
        }
    }
    if (inv)
      for (let i = 0; i < n; i++) {
        re[i] /= n;
        im[i] /= n;
      }
  }
}
const N = 2048,
  HOP = 512,
  fft = new FFT(N),
  WIN = Float64Array.from({ length: N }, (_, i) => Math.sqrt(0.5 - 0.5 * Math.cos((2 * Math.PI * i) / N)));
/** Average quiet-moment spectrum of a recording, used as its noise print. */
export function noisePrint(frames: Float32Array[]): Float32Array {
  const h = N / 2 + 1,
    all: Float32Array[] = [];
  const re = new Float64Array(N),
    im = new Float64Array(N);
  for (const f of frames) {
    let e = 0;
    for (let i = 0; i < N; i++) {
      re[i] = f[i] * WIN[i];
      im[i] = 0;
      e += Math.abs(f[i]);
    }
    if (e < 1e-4) continue;
    fft.run(re, im);
    const p = new Float32Array(h + 1);
    let sum = 0;
    for (let i = 0; i < h; i++) {
      p[i] = re[i] * re[i] + im[i] * im[i];
      sum += p[i];
    }
    p[h] = sum;
    all.push(p);
  }
  const o = new Float32Array(h);
  if (!all.length) return o;
  all.sort((a, b) => a[h] - b[h]);
  const q = all.slice(0, Math.max(1, Math.ceil(all.length * 0.12)));
  for (const p of q) for (let i = 0; i < h; i++) o[i] += p[i] / q.length;
  return o;
}
export class Denoise implements Proc {
  lat = N;
  private inL = new Float64Array(N);
  private inR = new Float64Array(N);
  private oL = new Float64Array(N);
  private oR = new Float64Array(N);
  private k = 0;
  private g = new Float64Array(N / 2 + 1).fill(1);
  private mn = new Float64Array(N / 2 + 1).fill(1e9);
  private sm = new Float64Array(N / 2 + 1);
  private p: any = {};
  private re = new Float64Array(N);
  private im = new Float64Array(N);
  private first = true;
  constructor(public print?: Float32Array) {}
  set(p: any) {
    this.p = p;
  }
  private frame() {
    const { inL, inR, re, im, g, sm, mn, oL, oR } = this,
      H = N / 2,
      fl = db(-this.p.amount),
      S = this.p.sens;
    for (let i = 0; i < N; i++) {
      re[i] = inL[i] * WIN[i];
      im[i] = inR[i] * WIN[i];
    }
    fft.run(re, im);
    let pk = 0;
    for (let i = 0; i <= H; i++) {
      const j = (N - i) % N,
        pw = (re[i] * re[i] + im[i] * im[i] + re[j] * re[j] + im[j] * im[j]) / 4;
      sm[i] = this.first ? pw : sm[i] * 0.6 + pw * 0.4;
      let nz = this.print ? this.print[i] : 0;
      if (!this.print) {
        mn[i] = Math.min(mn[i] * 1.006, sm[i]);
        nz = mn[i] * 2.2;
      }
      const t = Math.max(fl, 1 - S * Math.sqrt(nz / (sm[i] + 1e-12)));
      g[i] = t > g[i] ? g[i] * 0.35 + t * 0.65 : g[i] * 0.82 + t * 0.18;
      pk = Math.max(pk, g[i]);
    }
    this.first = false;
    let a = g[0];
    for (let i = 0; i <= H; i++) {
      const b = g[i],
        c = i < H ? g[i + 1] : b,
        v = (a + 2 * b + c) / 4;
      a = b;
      re[i] *= v;
      im[i] *= v;
      if (i > 0 && i < H) {
        re[N - i] *= v;
        im[N - i] *= v;
      }
    }
    fft.run(re, im, true);
    for (let i = 0; i < N; i++) {
      oL[i] += (re[i] * WIN[i]) / 2;
      oR[i] += (im[i] * WIN[i]) / 2;
    }
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    const { inL, inR, oL, oR } = this;
    for (let i = 0; i < n; i++) {
      const p = N - HOP + this.k;
      inL[p] = L[i];
      inR[p] = R[i];
      L[i] = oL[this.k];
      R[i] = oR[this.k];
      if (++this.k === HOP) {
        this.k = 0;
        oL.copyWithin(0, HOP);
        oL.fill(0, N - HOP);
        oR.copyWithin(0, HOP);
        oR.fill(0, N - HOP);
        this.frame();
        inL.copyWithin(0, HOP);
        inR.copyWithin(0, HOP);
      }
    }
  }
}
const MAKE: Record<string, (print?: Float32Array) => Proc> = {
  denoise: (p) => new Denoise(p),
  gate: () => new Gate(),
  eq: () => new Eq(),
  deess: () => new DeEss(),
  comp: () => new Comp(),
  reverb: () => new Reverb(),
  delay: () => new Delay(),
  pitch: () => new Pitch(),
  limiter: () => new Limiter(),
};
export class Chain {
  private sig = '';
  procs: Proc[] = [];
  lat = 0;
  private src: AudioFx[] | null = null;
  constructor(private print?: Float32Array) {}
  /** Returns true when the set of processors changed and state was reset. */
  sync(fx: AudioFx[]): boolean {
    if (fx === this.src) return false;
    this.src = fx;
    const on = fx.filter((f) => f.enabled && MAKE[f.type]),
      sig = on.map((f) => f.type).join();
    let ch = false;
    if (sig !== this.sig || on.length !== this.procs.length) {
      this.procs = on.map((f) => MAKE[f.type](this.print));
      this.sig = sig;
      ch = true;
    }
    on.forEach((f, i) => this.procs[i].set(f.params));
    this.lat = this.procs.reduce((a, p) => a + p.lat, 0);
    return ch;
  }
  run(L: Float32Array, R: Float32Array, n: number) {
    for (const p of this.procs) p.run(L, R, n);
  }
}
export const chainLat = (fx: AudioFx[]) =>
  fx.reduce(
    (a, f) => a + (f.enabled ? (f.type === 'denoise' ? N : f.type === 'limiter' ? 240 : f.type === 'pitch' ? 1024 : 0) : 0),
    0,
  );
/** ITU-R BS.1770 loudness */
export class Loudness {
  private a = new Biquad();
  private b = new Biquad();
  private acc = 0;
  private n = 0;
  blocks: number[] = [];
  private q: number[] = [];
  peak = 0;
  private X = new Float32Array(0);
  private Y = new Float32Array(0);
  constructor() {
    const set = (q: Biquad, c: number[]) => {
      [q.b0, q.b1, q.b2, q.a1, q.a2] = c;
      q.on = true;
    };
    set(this.a, [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585]);
    set(this.b, [1, -2, 1, -1.99004745483398, 0.99007225036621]);
  }
  push(L: Float32Array, R: Float32Array, n: number) {
    if (this.X.length < n) {
      this.X = new Float32Array(n);
      this.Y = new Float32Array(n);
    }
    const { X, Y } = this;
    X.set(L.subarray(0, n));
    Y.set(R.subarray(0, n));
    for (let i = 0; i < n; i++) this.peak = Math.max(this.peak, Math.abs(L[i]), Math.abs(R[i]));
    this.a.run(X, n, 0);
    this.a.run(Y, n, 1);
    this.b.run(X, n, 0);
    this.b.run(Y, n, 1);
    for (let i = 0; i < n; i++) {
      this.acc += X[i] * X[i] + Y[i] * Y[i];
      if (++this.n === 4800) {
        this.q.push(this.acc / 4800);
        this.acc = 0;
        this.n = 0;
        if (this.q.length >= 4) {
          const l = this.q.length;
          this.blocks.push((this.q[l - 1] + this.q[l - 2] + this.q[l - 3] + this.q[l - 4]) / 4);
          if (l > 64) this.q.splice(0, l - 32);
        }
      }
    }
  }
  static L(p: number) {
    return -0.691 + 10 * Math.log10(p + 1e-12);
  }
  momentary() {
    return this.blocks.length ? Loudness.L(this.blocks[this.blocks.length - 1]) : -70;
  }
  short() {
    const b = this.blocks.slice(-27);
    return b.length ? Loudness.L(b.reduce((a, x) => a + x, 0) / b.length) : -70;
  }
  integrated() {
    const g = this.blocks.filter((b) => Loudness.L(b) > -70);
    if (!g.length) return -70;
    const m = g.reduce((a, b) => a + b, 0) / g.length,
      h = g.filter((b) => Loudness.L(b) > Loudness.L(m) - 10);
    return h.length ? Loudness.L(h.reduce((a, b) => a + b, 0) / h.length) : -70;
  }
}
