// Magic select: click to select, follow through a clip, and erase. Runs inside the vision process.
import fs from 'node:fs';
import path from 'node:path';
export interface Env {
  T: any;
  session: (file: string, cpu?: boolean) => Promise<{ s: any; ep: string }>;
  ff: (a: string[], stdin?: boolean) => any;
  frames: (a: string[], bytes: number) => AsyncGenerator<Buffer>;
  stopped: Set<string>;
  post: (m: any) => void;
  hold: () => Promise<void>;
}
export interface Pt {
  x: number;
  y: number;
  l: 0 | 1 | 2 | 3;
}
export interface Prompt {
  t: number;
  pts: Pt[];
  level?: number;
  /** 256 x 256, one bit each, base64 */ m?: string;
}
type Feats = { f0: any; f1: any; f2: any };
interface Pic {
  d: Buffer;
  w: number;
  h: number;
}
const sig = (x: number) => (x > 12 ? 1 : x < -12 ? 0 : 1 / (1 + Math.exp(-x)));
export const packBits = (a: ArrayLike<number>, th = 0) => {
  const b = Buffer.alloc(Math.ceil(a.length / 8));
  for (let i = 0; i < a.length; i++) if (a[i] > th) b[i >> 3] |= 1 << (i & 7);
  return b.toString('base64');
};
export const unpackBits = (s: string, n: number) => {
  const b = Buffer.from(s, 'base64'),
    o = new Uint8Array(n);
  for (let i = 0; i < n; i++) o[i] = (b[i >> 3] >> (i & 7)) & 1;
  return o;
};
/** Bilinear resize of a single plane. */
export function plane(
  a: ArrayLike<number>,
  w: number,
  h: number,
  W: number,
  H: number,
  out = new Float32Array(W * H),
  x0 = 0,
  y0 = 0,
  sw = w,
  sh = h,
) {
  const X = new Int32Array(W),
    F = new Float32Array(W);
  for (let x = 0; x < W; x++) {
    const u = Math.min(w - 1.001, Math.max(0, x0 + ((x + 0.5) * sw) / W - 0.5));
    X[x] = u | 0;
    F[x] = u - X[x];
  }
  for (let y = 0; y < H; y++) {
    const v = Math.min(h - 1.001, Math.max(0, y0 + ((y + 0.5) * sh) / H - 0.5)),
      i = v | 0,
      g = v - i,
      p = i * w,
      q = Math.min(h - 1, i + 1) * w;
    for (let x = 0; x < W; x++) {
      const j = X[x],
        k = Math.min(w - 1, j + 1),
        f = F[x];
      out[y * W + x] = (a[p + j] * (1 - f) + a[p + k] * f) * (1 - g) + (a[q + j] * (1 - f) + a[q + k] * f) * g;
    }
  }
  return out;
}
/** Part of a picture to the square the model wants, averaging when it shrinks. */
export function toInput(p: Pic, N: number, x0 = 0, y0 = 0, sw = p.w, sh = p.h, out = new Float32Array(3 * N * N)) {
  const kx = sw / N,
    ky = sh / N,
    nx = Math.max(1, Math.min(4, Math.round(kx))),
    ny = Math.max(1, Math.min(4, Math.round(ky))),
    P = N * N;
  for (let y = 0; y < N; y++)
    for (let x = 0; x < N; x++) {
      let r = 0,
        g = 0,
        b = 0;
      for (let j = 0; j < ny; j++)
        for (let i = 0; i < nx; i++) {
          if (nx > 1 || ny > 1) {
            const u = Math.min(p.w - 1, Math.max(0, (x0 + (x + (i + 0.5) / nx) * kx) | 0)),
              v = Math.min(p.h - 1, Math.max(0, (y0 + (y + (j + 0.5) / ny) * ky) | 0)),
              q = (v * p.w + u) * 3;
            r += p.d[q];
            g += p.d[q + 1];
            b += p.d[q + 2];
          } else {
            const u = Math.min(p.w - 1.001, Math.max(0, x0 + (x + 0.5) * kx - 0.5)),
              v = Math.min(p.h - 1.001, Math.max(0, y0 + (y + 0.5) * ky - 0.5)),
              iu = u | 0,
              iv = v | 0,
              f = u - iu,
              e = v - iv,
              q = (iv * p.w + iu) * 3,
              z = q + p.w * 3,
              A = (1 - f) * (1 - e),
              B = f * (1 - e),
              C = (1 - f) * e,
              D = f * e;
            r += p.d[q] * A + p.d[q + 3] * B + p.d[z] * C + p.d[z + 3] * D;
            g += p.d[q + 1] * A + p.d[q + 4] * B + p.d[z + 1] * C + p.d[z + 4] * D;
            b += p.d[q + 2] * A + p.d[q + 5] * B + p.d[z + 2] * C + p.d[z + 5] * D;
          }
        }
      const n = 255 * nx * ny,
        o = y * N + x;
      out[o] = r / n;
      out[o + P] = g / n;
      out[o + 2 * P] = b / n;
    }
  return out;
}

const verdict = new Map<string, string>();
export const resetTrust = () => verdict.clear();
/** Runs a model on the graphics chip only after it has proved itself: the first time, the processor does the same work and the answers must match. The faster of the two is kept. */
export async function trusted(env: Env, file: string, feed: any): Promise<any> {
  const v = verdict.get(file);
  if (v === 'cpu') return (await env.session(file, true)).s.run(feed);
  const g = await env.session(file, false).catch(() => null);
  if (!g || g.ep === 'cpu') {
    verdict.set(file, 'cpu');
    return (g || (await env.session(file, true))).s.run(feed);
  }
  if (v)
    try {
      return await g.s.run(feed);
    } catch {
      verdict.set(file, 'cpu');
      return (await env.session(file, true)).s.run(feed);
    }
  const c = await env.session(file, true);
  let t = performance.now();
  const want = await c.s.run(feed),
    slow = performance.now() - t;
  try {
    await g.s.run(feed);
    t = performance.now();
    const got = await g.s.run(feed),
      fast = performance.now() - t;
    verdict.set(file, same(got, want) && fast < slow * 1.1 ? g.ep : 'cpu');
  } catch {
    verdict.set(file, 'cpu');
  }
  return want;
}
/** Same answer, allowing for rounding: the difference must be small next to the size of the numbers. */
export function same(a: any, b: any): boolean {
  for (const k in b) {
    const x = a[k]?.data,
      y = b[k].data;
    if (!x || x.length !== y.length) return false;
    let d = 0,
      n = 0;
    const st = Math.max(1, Math.floor(y.length / 20000));
    for (let i = 0; i < y.length; i += st) {
      if (!Number.isFinite(x[i])) return false;
      d += (x[i] - y[i]) ** 2;
      n += y[i] ** 2;
    }
    if (Math.sqrt(d) > 0.02 * Math.sqrt(n) + 1e-3) return false;
  }
  return true;
}
/** The four parts of the model at one working size: 1024 (best) or 512 (fast). */
class Model {
  static nomem: Float32Array | null = null;
  G: number;
  Z: number;
  M: number;
  constructor(
    private env: Env,
    private dir: string,
    public tag: 'best' | 'fast',
  ) {
    this.G = tag === 'best' ? 64 : 32;
    this.Z = this.G * 16;
    this.M = this.G * 4;
    Model.nomem ??= new Float32Array(new Uint8Array(fs.readFileSync(path.join(dir, 'nomem.bin'))).buffer);
  }
  t(d: Float32Array, s: number[]) {
    return new this.env.T('float32', d, s);
  }
  run(n: string, feed: any): Promise<any> {
    return trusted(this.env, path.join(this.dir, `${n}-${this.tag}.onnx`), feed);
  }
  async ep() {
    return verdict.get(path.join(this.dir, `encoder-${this.tag}.onnx`)) || 'cpu';
  }
  encode(img: Float32Array): Promise<Feats> {
    return this.run('encoder', { image: this.t(img, [1, 3, this.Z, this.Z]) });
  }
  blank(f: Feats) {
    const a = f.f2.data as Float32Array,
      o = new Float32Array(a.length),
      n = this.G * this.G;
    for (let c = 0; c < 256; c++) for (let i = 0; i < n; i++) o[c * n + i] = a[c * n + i] + Model.nomem![c];
    return this.t(o, [1, 256, this.G, this.G]);
  }
  /** level: -1 picks the most confident guess, 0 to 2 pick by size from small to large. */
  async decode(feat: any, f: Feats, pts: Pt[], mask: Float32Array | null, multi: boolean, level = -1) {
    const n = Math.max(1, pts.length),
      p = new Float32Array(n * 2),
      l = new Float32Array(n).fill(-1);
    pts.forEach((q, i) => {
      p[i * 2] = q.x * this.Z;
      p[i * 2 + 1] = q.y * this.Z;
      l[i] = q.l;
    });
    const S = this.M * this.M;
    const r = await this.run('decoder', {
        feat,
        f0: f.f0,
        f1: f.f1,
        points: this.t(p, [1, n, 2]),
        labels: this.t(l, [1, n]),
        mask: this.t(mask || new Float32Array(S), [1, 1, this.M, this.M]),
        blank: this.t(new Float32Array([mask ? 0 : 1]), [1]),
      }),
      m = r.masks.data as Float32Array,
      iou = r.iou.data as Float32Array,
      seen = r.obj.data[0] > 0,
      area = (i: number, th: number) => {
        let c = 0;
        for (let k = i * S; k < (i + 1) * S; k++) if (m[k] > th) c++;
        return c;
      };
    const top = [1, 2, 3].sort((a, b) => iou[b] - iou[a])[0];
    let i = 0;
    if (multi) i = level >= 0 ? [1, 2, 3].sort((a, b) => area(a, 0) - area(b, 0))[level] : top;
    else {
      const b = area(0, -0.05);
      if (b && area(0, 0.05) / b < 0.98) i = top;
    }
    return {
      m: seen ? m.slice(i * S, (i + 1) * S) : new Float32Array(S).fill(-1024),
      ptr: (r.ptr.data as Float32Array).slice((multi ? i : 0) * 256, (multi ? i : 0) * 256 + 256),
      seen,
      iou: iou[i],
      level: multi ? [1, 2, 3].sort((a, b) => area(a, 0) - area(b, 0)).indexOf(i) : -1,
    };
  }
}
class Tracker {
  mem = new Map<number, Float32Array>();
  ptr = new Map<number, Float32Array>();
  cond = new Set<number>();
  constructor(private M: Model) {}
  async add(i: number, f: Feats, logit: Float32Array, ptr: Float32Array, hard: boolean) {
    const p = logit.map((v) => (hard ? (v > 0 ? 1 : 0) : sig(v))),
      M = this.M;
    this.mem.set(i, (await M.run('remember', { f2: f.f2, mask: M.t(p, [1, 1, M.M, M.M]) })).memory.data.slice());
    this.ptr.set(i, ptr);
    if (hard) this.cond.add(i);
  }
  async seed(i: number, f: Feats, bits: Uint8Array) {
    const M = this.M,
      s = plane(bits, 256, 256, M.M, M.M).map((v) => v * 20 - 10),
      r = await M.decode(f.f2, f, [], s, false);
    await this.add(i, f, s, r.ptr, true);
    return s;
  }
  async step(i: number, f: Feats, dir: 1 | -1) {
    const M = this.M,
      mem = new Float32Array(7 * 512 * 64),
      w = new Float32Array(49),
      bias = new Float32Array(7 * 512 + 64).fill(-1e4),
      pt = new Float32Array(16 * 256);
    for (let k = 0; k < 7; k++) w[k * 7] = 1;
    const c = [...this.cond].sort((a, b) => Math.abs(a - i) - Math.abs(b - i)),
      use: [number, number][] = c.slice(0, 2).map((q) => [0, q]);
    for (let k = 1; k < 7 && use.length < 7; k++) {
      const q = i - dir * (7 - k);
      if (this.mem.has(q) && !use.some((u) => u[1] === q)) use.push([k, q]);
    }
    use.forEach(([k, q], s) => {
      mem.set(this.mem.get(q)!, s * 512 * 64);
      w[s * 7] = 0;
      w[s * 7 + 6 - k] = 1;
      bias.fill(0, s * 512, (s + 1) * 512);
    });
    const P = [...c.slice(0, 2)];
    for (let d = 1; d < 16 && P.length < 16; d++) {
      const q = i - dir * d;
      if (this.ptr.has(q) && !P.includes(q)) P.push(q);
    }
    P.forEach((q, s) => {
      pt.set(this.ptr.get(q)!, s * 256);
      bias.fill(0, 3584 + s * 4, 3588 + s * 4);
    });
    const feat = (
        await M.run('recall', {
          f2: f.f2,
          memory: M.t(mem, [1, 7, 512, 64]),
          when: M.t(w, [7, 7]),
          pointers: M.t(pt, [1, 16, 256]),
          bias: M.t(bias, [1, 7 * 512 + 64]),
        })
      ).feat,
      r = await M.decode(feat, f, [], null, true);
    await this.add(i, f, r.m, r.ptr, false);
    for (const k of this.mem.keys()) if (!this.cond.has(k) && Math.abs(k - i) > 8) this.mem.delete(k);
    for (const k of this.ptr.keys()) if (!this.cond.has(k) && Math.abs(k - i) > 17) this.ptr.delete(k);
    return r;
  }
}
/** Look again, closer: run the model on just the area around the object so its edge gets far more detail. Returns 0..1 at the picture's size. */
async function sharpen(M: Model, p: Pic, logit: Float32Array, W: number, H: number): Promise<Float32Array> {
  const S = M.M,
    out = plane(logit, S, S, W, H);
  let x0 = S,
    x1 = -1,
    y0 = S,
    y1 = -1,
    n = 0;
  for (let y = 0; y < S; y++)
    for (let x = 0; x < S; x++)
      if (logit[y * S + x] > 0) {
        n++;
        if (x < x0) x0 = x;
        if (x > x1) x1 = x;
        if (y < y0) y0 = y;
        if (y > y1) y1 = y;
      }
  if (n >= 6) {
    const bw = ((x1 - x0 + 1) / S) * p.w,
      bh = ((y1 - y0 + 1) / S) * p.h,
      s = Math.max(bw, bh) * 1.35 + 24,
      cw = Math.min(p.w, s),
      ch = Math.min(p.h, s),
      cx = Math.min(p.w - cw, Math.max(0, ((x0 + x1 + 1) / 2 / S) * p.w - cw / 2)),
      cy = Math.min(p.h - ch, Math.max(0, ((y0 + y1 + 1) / 2 / S) * p.h - ch / 2));
    if (cw * ch < p.w * p.h * 0.6) {
      const f = await M.encode(toInput(p, M.Z, cx, cy, cw, ch)),
        pr = plane(logit, S, S, S, S, undefined, (cx / p.w) * S, (cy / p.h) * S, (cw / p.w) * S, (ch / p.h) * S).map((v) =>
          Math.max(-10, Math.min(10, v)),
        ),
        r = await M.decode(M.blank(f), f, [], pr, false);
      let a = 0,
        b = 0;
      for (let i = 0; i < pr.length; i++) {
        const u = pr[i] > 0,
          v = r.m[i] > 0;
        if (u && v) a++;
        if (u || v) b++;
      }
      if (r.seen && a / Math.max(1, b) > 0.8) {
        const X0 = Math.ceil((cx / p.w) * W),
          Y0 = Math.ceil((cy / p.h) * H),
          CW = Math.min(W - X0, Math.floor((cw / p.w) * W)),
          CH = Math.min(H - Y0, Math.floor((ch / p.h) * H)),
          q = plane(r.m, S, S, CW, CH);
        for (let y = 0; y < CH; y++) out.set(q.subarray(y * CW, (y + 1) * CW), (y + Y0) * W + X0);
      }
    }
  }
  for (let i = 0; i < out.length; i++) out[i] = sig(out[i]);
  return out;
}
/** Spread the bright parts of a mask by r pixels, so nothing thin is left behind at an edge. */
function widen(a: Float32Array, w: number, h: number, r: number) {
  const t = new Float32Array(a.length);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      let m = 0;
      for (let k = Math.max(0, x - r); k <= Math.min(w - 1, x + r); k++) {
        const v = a[y * w + k];
        if (v > m) m = v;
      }
      t[y * w + x] = m;
    }
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      let m = 0;
      for (let k = Math.max(0, y - r); k <= Math.min(h - 1, y + r); k++) {
        const v = t[k * w + x];
        if (v > m) m = v;
      }
      a[y * w + x] = m;
    }
}
const bytes = (a: Float32Array, d: Buffer) => {
  for (let i = 0; i < a.length; i++) d[i] = a[i] * 255 + 0.5;
  return d;
};
const even = (v: number) => Math.max(2, Math.round(v / 2) * 2);
const fitTo = (w: number, h: number, big: number): [number, number] => {
  const k = Math.min(1, big / Math.max(w, h));
  return [even(w * k), even(h * k)];
};
export function writer(env: Env, out: string, pix: string, W: number, H: number, fps: string, crf: number) {
  const p = env.ff(
    [
      '-y',
      '-f',
      'rawvideo',
      '-pix_fmt',
      pix,
      '-s',
      `${W}x${H}`,
      '-r',
      fps,
      '-i',
      'pipe:0',
      '-vf',
      pix === 'gray' ? 'format=yuv420p' : 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p',
      '-c:v',
      'libx264',
      '-preset',
      'veryfast',
      '-crf',
      String(crf),
      '-g',
      '12',
      '-bf',
      '0',
      '-color_range',
      'tv',
      '-colorspace',
      'bt709',
      '-color_primaries',
      'bt709',
      '-color_trc',
      'bt709',
      '-movflags',
      '+faststart',
      '-f',
      'mp4',
      out + '.part',
    ],
    true,
  );
  let err = '';
  p.stderr.on('data', (d: any) => {
    err = (err + d).slice(-600);
  });
  p.stdin.on('error', () => 0);
  const done = new Promise<number>((z) => p.on('close', (c: any) => z(c ?? -1)));
  return {
    put: async (b: Buffer) => {
      if (!p.stdin.write(b))
        await new Promise<void>((z) => {
          const q = () => {
            p.stdin.off('drain', q);
            p.off('close', q);
            z();
          };
          p.stdin.on('drain', q);
          p.on('close', q);
        });
    },
    end: async () => {
      p.stdin.end();
      if ((await done) !== 0) throw new Error(err || 'The result could not be saved');
      fs.renameSync(out + '.part', out);
    },
    kill: () => {
      p.kill('SIGKILL');
      fs.rmSync(out + '.part', { force: true });
    },
  };
}
/** ffmpeg arguments for frames i0..i0+n of the clip range that starts at source time a. */
const rd = (m: any, a: number, n: number, W: number, H: number, pix = 'rgb24', file = m.file) => {
  const F = m.fps.num / m.fps.den,
    s = Math.max(0, a - 0.25 / F);
  return [
    ...(s > 0 ? ['-ss', s.toFixed(6)] : []),
    '-i',
    file,
    '-map',
    '0:v:0',
    '-an',
    '-vf',
    m.still ? `scale=${W}:${H}:flags=area` : `fps=${m.fps.num}/${m.fps.den}:start_time=0,scale=${W}:${H}:flags=area`,
    '-frames:v',
    String(n),
    '-f',
    'rawvideo',
    '-pix_fmt',
    pix,
    '-',
  ];
};
const cache: { k: string; p: Pic; f: Feats }[] = [];
const models = new Map<string, Model>();
const model = (env: Env, dir: string, tag: 'best' | 'fast') => {
  let m = models.get(tag);
  if (!m) models.set(tag, (m = new Model(env, dir, tag)));
  return m;
};

/** One frame, a few clicks: find the object. Saves a one-frame mask and returns the prompt to keep. */
export async function segment(env: Env, m: any) {
  const M = model(env, m.dir, 'best'),
    [W, H] = fitTo(m.w, m.h, 1920),
    k = `${m.file}|${m.t.toFixed(4)}`;
  let e = cache.find((c) => c.k === k);
  if (!e) {
    let pic: Buffer | null = null;
    for await (const b of env.frames(rd(m, m.t, 1, W, H), W * H * 3)) {
      pic = b;
      break;
    }
    if (!pic) throw new Error('This frame could not be read');
    const p = { d: pic, w: W, h: H };
    e = { k, p, f: await M.encode(toInput(p, M.Z)) };
    cache.unshift(e);
    cache.length = Math.min(cache.length, 3);
  }
  const pts = m.pts as Pt[],
    last = pts[pts.length - 1],
    S = M.M * M.M,
    wide = (b: string) => plane(unpackBits(b, 65536), 256, 256, M.M, M.M).map((v) => v * 20 - 10);
  let out: Float32Array,
    level = -1,
    sure = 1;
  if (m.base && last.l < 2) {
    // A further click: find what is under it by itself, then add it to the selection or take it away. Everything already chosen stays as it was.
    const was = wide(m.base),
      blank = M.blank(e.f),
      one: Pt[] = [{ ...last, l: 1 }],
      size = (a: Float32Array) => {
        let n = 0;
        for (const v of a) if (v > 0) n++;
        return n;
      },
      W0 = size(was);
    let best: Float32Array | null = null,
      bs = -1;
    for (const lv of [0, 1, 2]) {
      const r = await M.decode(blank, e.f, one, null, true, lv);
      if (!r.seen) continue;
      const n = size(r.m);
      let both = 0;
      for (let k = 0; k < S; k++) if (r.m[k] > 0 && was[k] > 0) both++;
      const left = W0 - both,
        fits = last.l === 0 ? (left > W0 * 0.12 ? 1 : 0.15) * (n ? both / n : 0) : n > both ? 1 - (0.5 * both) / n : 0.05,
        sc = r.iou * fits;
      if (sc > bs) {
        bs = sc;
        best = r.m;
        sure = r.iou;
      }
    }
    const a = await sharpen(M, e.p, was, W, H),
      b = best ? await sharpen(M, e.p, best, W, H) : null;
    if (b && last.l === 0) widen(b, W, H, Math.round(W / 320) + 1);
    if (b) for (let k = 0; k < a.length; k++) a[k] = last.l === 0 ? Math.min(a[k], 1 - b[k]) : Math.max(a[k], b[k]);
    out = a;
  } else {
    const r = await M.decode(M.blank(e.f), e.f, pts, null, pts.length === 1, m.level ?? -1);
    level = r.level;
    sure = r.iou;
    out = await sharpen(M, e.p, r.m, W, H);
  }
  const g = bytes(out, Buffer.alloc(W * H)),
    w = writer(env, m.out, 'gray', W, H, '25', 8);
  await w.put(g);
  await w.end();
  const s = plane(out, W, H, 256, 256);
  let area = 0;
  for (const v of s) if (v > 0.5) area++;
  return { bits: packBits(s, 0.5), area: area / 65536, sure, level, ep: await M.ep() };
}
/** Follow a selection through [a, b], forward and backward from the frames that were clicked. */
export async function follow(env: Env, m: any) {
  const M = model(env, m.dir, m.quality),
    F = m.fps.num / m.fps.den,
    N = Math.max(1, Math.round((m.b - m.a) * F)),
    [W, H] = fitTo(m.w, m.h, m.quality === 'best' ? 1920 : 1280),
    px = W * H,
    T = new Tracker(M),
    seeds = new Map<number, Uint8Array>();
  for (const p of m.prompts as Prompt[])
    if (p.m) seeds.set(Math.max(0, Math.min(N - 1, Math.round((p.t - m.a) * F))), unpackBits(p.m, 65536));
  if (!seeds.size) throw new Error('Click the object first');
  const S = [...seeds.keys()].sort((a, b) => a - b),
    tmp = m.out + '.raw',
    fd = fs.openSync(tmp, 'w+');
  let done = 0,
    lost = 0,
    last = N;
  const t0 = Date.now(),
    check = async () => {
      if (env.stopped.has(m.id)) throw new Error('Cancelled');
      await env.hold();
    },
    tick = () => {
      done++;
      if (done % 2 === 0 || done === N)
        env.post({
          id: m.id,
          progress: Math.min(0.99, done / N),
          note: `${(done / ((Date.now() - t0) / 1000)).toFixed(1)} frames a second`,
        });
    };
  const save = async (i: number, p: Pic, l: Float32Array) => {
    fs.writeSync(fd, bytes(await sharpen(M, p, l, W, H), Buffer.alloc(px)), 0, px, i * px);
  };
  try {
    // clicked frames first, so every other frame can look back at them
    const feats = new Map<number, Feats>();
    for (const i of S) {
      await check();
      for await (const b of env.frames(rd(m, m.a + i / F, 1, W, H), px * 3)) {
        const p = { d: b, w: W, h: H },
          f = await M.encode(toInput(p, M.Z)),
          s = await T.seed(i, f, seeds.get(i)!);
        await save(i, p, s);
        break;
      }
      tick();
    }
    void feats;
    const one = async (i: number, b: Buffer, dir: 1 | -1) => {
      await check();
      const p = { d: b, w: W, h: H },
        f = await M.encode(toInput(p, M.Z)),
        r = await T.step(i, f, dir);
      if (!r.seen) lost++;
      await save(i, p, r.m);
      tick();
    };
    let i = S[0] + 1;
    if (i < N)
      for await (const b of env.frames(rd(m, m.a + i / F, N - i, W, H), px * 3)) {
        if (!seeds.has(i)) await one(i, b, 1);
        last = ++i;
      }
    if (S[0] + 1 >= N) last = N;
    const C = Math.max(8, Math.min(48, Math.floor(4e8 / (px * 3))));
    for (let hi = S[0]; hi > 0;) {
      const lo = Math.max(0, hi - C),
        l: Buffer[] = [];
      for await (const b of env.frames(rd(m, m.a + lo / F, hi - lo, W, H), px * 3)) {
        l.push(b);
        await check();
      }
      for (let q = l.length - 1; q >= 0; q--) {
        await one(lo + q, l[q], -1);
        (l as any)[q] = null;
      }
      hi = lo;
    }
    const w = writer(env, m.out, 'gray', W, H, `${m.fps.num}/${m.fps.den}`, 14),
      b = Buffer.alloc(px);
    try {
      for (let q = 0; q < Math.min(N, last); q++) {
        fs.readSync(fd, b, 0, px, q * px);
        await w.put(Buffer.from(b));
      }
      await w.end();
    } catch (e) {
      w.kill();
      throw e;
    }
  } finally {
    fs.closeSync(fd);
    fs.rmSync(tmp, { force: true });
  }
  return { frames: Math.min(N, last), lost, ep: await M.ep(), secs: (Date.now() - t0) / 1000 };
}
