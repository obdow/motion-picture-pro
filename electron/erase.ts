// Erase an object: show what is really behind it, taken from other moments of the clip. Only what the camera never saw is painted in by the model.
import fs from 'node:fs';
import path from 'node:path';
import { Env, plane, trusted, writer } from './select';
type H9 = Float64Array;
const I = (): H9 => Float64Array.of(1, 0, 0, 0, 1, 0, 0, 0, 1);
export const mulH = (a: H9, b: H9): H9 => {
  const o = new Float64Array(9);
  for (let i = 0; i < 3; i++)
    for (let j = 0; j < 3; j++) o[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
  for (let i = 0; i < 9; i++) o[i] /= o[8] || 1;
  const s = o[8] || 1;
  if (s !== 1) for (let i = 0; i < 9; i++) o[i] /= s;
  return o;
};
export const invH = (m: H9): H9 => {
  const [a, b, c, d, e, f, g, h, i] = m,
    A = e * i - f * h,
    B = f * g - d * i,
    C = d * h - e * g,
    D = a * A + b * B + c * C || 1e-12,
    o = Float64Array.of(A, c * h - b * i, b * f - c * e, B, a * i - c * g, c * d - a * f, C, b * g - a * h, a * e - b * d);
  for (let k = 0; k < 9; k++) o[k] /= D;
  const s = o[8] || 1;
  for (let k = 0; k < 9; k++) o[k] /= s;
  return o;
};
function solve(A: Float64Array, b: Float64Array, n: number): Float64Array | null {
  const M = Float64Array.from(A),
    x = Float64Array.from(b);
  for (let c = 0; c < n; c++) {
    let p = c;
    for (let r = c + 1; r < n; r++) if (Math.abs(M[r * n + c]) > Math.abs(M[p * n + c])) p = r;
    if (Math.abs(M[p * n + c]) < 1e-9) return null;
    if (p !== c) {
      for (let k = 0; k < n; k++) {
        const t = M[c * n + k];
        M[c * n + k] = M[p * n + k];
        M[p * n + k] = t;
      }
      const t = x[c];
      x[c] = x[p];
      x[p] = t;
    }
    for (let r = c + 1; r < n; r++) {
      const f = M[r * n + c] / M[c * n + c];
      if (!f) continue;
      for (let k = c; k < n; k++) M[r * n + k] -= f * M[c * n + k];
      x[r] -= f * x[c];
    }
  }
  for (let c = n - 1; c >= 0; c--) {
    for (let k = c + 1; k < n; k++) x[c] -= M[c * n + k] * x[k];
    x[c] /= M[c * n + c];
  }
  return x;
}
interface Lv {
  w: number;
  h: number;
  g: Float32Array;
  /** 1 where the background shows */ v: Float32Array;
}
const half = (a: Lv): Lv => {
  const w = a.w >> 1,
    h = a.h >> 1,
    g = new Float32Array(w * h),
    v = new Float32Array(w * h);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const p = y * 2 * a.w + x * 2;
      g[y * w + x] = (a.g[p] + a.g[p + 1] + a.g[p + a.w] + a.g[p + a.w + 1]) / 4;
      v[y * w + x] = Math.min(a.v[p], a.v[p + 1], a.v[p + a.w], a.v[p + a.w + 1]);
    }
  return { w, h, g, v };
};
const blur3 = (a: Float32Array, w: number, h: number) => {
  const t = new Float32Array(a.length),
    o = new Float32Array(a.length);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const p = y * w + x;
      t[p] = (a[p - (x ? 1 : 0)] + 2 * a[p] + a[p + (x < w - 1 ? 1 : 0)]) / 4;
    }
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const p = y * w + x;
      o[p] = (t[p - (y ? w : 0)] + 2 * t[p] + t[p + (y < h - 1 ? w : 0)]) / 4;
    }
  return o;
};
export const pyramid = (g: Float32Array, v: Float32Array, w: number, h: number): Lv[] => {
  const l: Lv[] = [{ w, h, g: blur3(g, w, h), v }];
  while (l.length < 4 && l[l.length - 1].w > 60) l.push(half(l[l.length - 1]));
  return l;
};
/** How the background moved: maps points of A (0..1) to points of B. weight favors the area around the object. */
export function align(A: Lv[], B: Lv[], H0: H9, weight?: Float32Array, iters = 12): { H: H9; err: number } {
  let H = Float64Array.from(H0),
    err = 1e9;
  for (let L = Math.min(A.length, B.length) - 1; L >= 0; L--) {
    const a = A[L],
      b = B[L],
      w = a.w,
      h = a.h,
      np = 8,
      st = L === 0 && w > 200 ? 2 : 1,
      W = weight ? plane(weight, A[0].w, A[0].h, w, h) : null;
    let lam = 1e-3;
    for (let it = 0; it < iters; it++) {
      const M = new Float64Array(64),
        r = new Float64Array(8);
      let e = 0,
        n = 0,
        c = 0,
        got = 0;
      const J = new Float64Array(8);
      let sig = Math.max(2, Math.min(20, err * 1.5));
      if (it === 0 && L === A.length - 1) sig = 20;
      for (let y = 1; y < h - 1; y += st)
        for (let x = 1; x < w - 1; x += st) {
          const p = y * w + x;
          if (a.v[p] < 0.99) continue;
          const X = (x + 0.5) / w,
            Y = (y + 0.5) / h,
            z = H[6] * X + H[7] * Y + H[8],
            U = (H[0] * X + H[1] * Y + H[2]) / z,
            V = (H[3] * X + H[4] * Y + H[5]) / z,
            u = U * b.w - 0.5,
            v = V * b.h - 0.5;
          if (u < 1 || v < 1 || u >= b.w - 2 || v >= b.h - 2) continue;
          const iu = u | 0,
            iv = v | 0,
            q = iv * b.w + iu;
          if (b.v[q] < 0.99 || b.v[q + b.w + 1] < 0.99) continue;
          const f = u - iu,
            k = v - iv,
            g = b.g,
            s = (o: number) =>
              (g[q + o] * (1 - f) + g[q + o + 1] * f) * (1 - k) + (g[q + o + b.w] * (1 - f) + g[q + o + b.w + 1] * f) * k,
            d = s(0) - a.g[p],
            gx = ((s(1) - s(-1)) / 2) * b.w,
            gy = ((s(b.w) - s(-b.w)) / 2) * b.h,
            t = (d / sig) ** 2;
          if (t > 9) {
            c++;
            continue;
          }
          const wt = (W ? W[p] : 1) / (1 + t) ** 2,
            iz = 1 / z;
          J[0] = gx * X * iz;
          J[1] = gx * Y * iz;
          J[2] = gx * iz;
          J[3] = gy * X * iz;
          J[4] = gy * Y * iz;
          J[5] = gy * iz;
          const m = -(gx * U + gy * V) * iz;
          J[6] = m * X;
          J[7] = m * Y;
          for (let i = 0; i < np; i++) {
            const ji = J[i] * wt;
            r[i] -= ji * d;
            for (let j = i; j < np; j++) M[i * 8 + j] += ji * J[j];
          }
          e += Math.abs(d) * wt;
          n += wt;
          got++;
        }
      void c;
      if (got < 60 || n <= 0) return { H, err: 1e9 };
      for (let i = 0; i < 8; i++) for (let j = 0; j < i; j++) M[i * 8 + j] = M[j * 8 + i];
      for (let i = 0; i < 8; i++) M[i * 9] *= 1 + lam;
      for (const i of [6, 7]) M[i * 9] += n * 40;
      err = e / n;
      const x = solve(M, r, 8);
      if (!x) break;
      for (let i = 0; i < 8; i++) H[i] += x[i];
      let mv = 0;
      for (const [X, Y] of [
        [0, 0],
        [1, 0],
        [0, 1],
        [1, 1],
      ])
        mv = Math.max(mv, Math.abs(x[0] * X + x[1] * Y + x[2]) * w, Math.abs(x[3] * X + x[4] * Y + x[5]) * h);
      if (mv < 0.01) break;
    }
  }
  return { H, err };
}
/** Grow a mask by r pixels (separable, square-ish with rounded falloff). */
export function dilate(a: Uint8Array | Buffer, w: number, h: number, r: number): Uint8Array {
  const t = new Uint8Array(w * h),
    o = new Uint8Array(w * h);
  const run = (s: ArrayLike<number>, d: Uint8Array, n: number, m: number, sx: number, sy: number) => {
    for (let j = 0; j < m; j++) {
      let last = -1e9;
      for (let i = 0; i < n; i++) {
        const p = j * sy + i * sx;
        if (s[p] > 100) last = i;
        if (i - last <= r) d[p] = 255;
      }
      last = 1e9;
      for (let i = n - 1; i >= 0; i--) {
        const p = j * sy + i * sx;
        if (s[p] > 100) last = i;
        if (last - i <= r) d[p] = 255;
      }
    }
  };
  run(a, t, w, h, 1, w);
  run(t, o, h, w, w, 1);
  return o;
}
/** Spread values from where they are known into where they are not, smoothly (push-pull). */
export function spread(v: Float32Array, k: Float32Array, w: number, h: number, ch: number): Float32Array {
  if (w <= 2 || h <= 2) {
    let s = 0;
    const c = new Float32Array(ch);
    for (let i = 0; i < w * h; i++) {
      s += k[i];
      for (let q = 0; q < ch; q++) c[q] += v[i * ch + q] * k[i];
    }
    const o = new Float32Array(w * h * ch);
    if (s > 0) for (let i = 0; i < w * h; i++) for (let q = 0; q < ch; q++) o[i * ch + q] = c[q] / s;
    return o;
  }
  const W = (w + 1) >> 1,
    H = (h + 1) >> 1,
    V = new Float32Array(W * H * ch),
    K = new Float32Array(W * H);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const p = y * w + x,
        q = (y >> 1) * W + (x >> 1),
        z = k[p];
      if (!z) continue;
      K[q] += z;
      for (let c = 0; c < ch; c++) V[q * ch + c] += v[p * ch + c] * z;
    }
  for (let q = 0; q < W * H; q++)
    if (K[q] > 0) {
      for (let c = 0; c < ch; c++) V[q * ch + c] /= K[q];
      K[q] = Math.min(1, K[q]);
    }
  const U = spread(V, K, W, H, ch),
    o = new Float32Array(w * h * ch);
  for (let y = 0; y < h; y++) {
    const vy = Math.max(0, Math.min(H - 1.001, (y + 0.5) / 2 - 0.5)),
      iy = vy | 0,
      fy = vy - iy,
      jy = Math.min(H - 1, iy + 1);
    for (let x = 0; x < w; x++) {
      const vx = Math.max(0, Math.min(W - 1.001, (x + 0.5) / 2 - 0.5)),
        ix = vx | 0,
        fx = vx - ix,
        jx = Math.min(W - 1, ix + 1),
        p = y * w + x,
        z = Math.min(1, k[p]);
      for (let c = 0; c < ch; c++) {
        const up =
          (U[(iy * W + ix) * ch + c] * (1 - fx) + U[(iy * W + jx) * ch + c] * fx) * (1 - fy) +
          (U[(jy * W + ix) * ch + c] * (1 - fx) + U[(jy * W + jx) * ch + c] * fx) * fy;
        o[p * ch + c] = v[p * ch + c] * z + up * (1 - z);
      }
    }
  }
  return o;
}
interface Anchor {
  i: number;
  d: Buffer;
  hole: Uint8Array;
  /** 1 where the pixel was painted in */ made: Uint8Array;
  py: Lv[];
  to0: H9;
}
/** Mask that comes with the clip: a selection video, or raw gray frames drawn from shapes. */
async function* maskFrame(env: Env, m: any, k: any, W: number, H: number, n: number): AsyncGenerator<Buffer> {
  const F = m.fps.num / m.fps.den;
  if (k.raw) {
    const fd = fs.openSync(k.raw, 'r'),
      b = Buffer.alloc(k.w * k.h);
    try {
      for (let i = 0; i < n; i++) {
        fs.readSync(fd, b, 0, b.length, Math.min(i, k.n - 1) * b.length);
        yield Buffer.from(plane(b, k.w, k.h, W, H));
      }
    } finally {
      fs.closeSync(fd);
    }
    return;
  }
  const off = Math.max(0, m.a - k.a);
  let last: Buffer | null = null,
    i = 0;
  for await (const b of env.frames(
    [
      ...(off > 0.5 / F ? ['-ss', (off - 0.25 / F).toFixed(6)] : []),
      '-i',
      k.path,
      '-an',
      '-vf',
      `scale=${W}:${H}:flags=bilinear:in_range=tv:out_range=pc`,
      '-frames:v',
      String(n),
      '-f',
      'rawvideo',
      '-pix_fmt',
      'gray',
      '-',
    ],
    W * H,
  )) {
    last = b;
    i++;
    yield b;
  }
  while (last && i++ < n) yield last;
}
/** Several selections count as one. */
async function* maskFrames(env: Env, m: any, W: number, H: number, n: number): AsyncGenerator<Buffer> {
  const g = (m.masks as any[]).map((k) => maskFrame(env, m, k, W, H, n));
  try {
    for (;;) {
      const r = await Promise.all(g.map((x) => x.next()));
      if (r.some((x) => x.done)) return;
      const a = r[0].value as Buffer;
      for (const x of r.slice(1)) {
        const b = x.value as Buffer;
        for (let i = 0; i < a.length; i++) if (b[i] > a[i]) a[i] = b[i];
      }
      yield a;
    }
  } finally {
    for (const x of g) void x.return(undefined as any);
  }
}
const lockstep = async function* <A, B>(a: AsyncGenerator<A>, b: AsyncGenerator<B>): AsyncGenerator<[A, B]> {
  try {
    for (;;) {
      const [x, y] = await Promise.all([a.next(), b.next()]);
      if (x.done || y.done) return;
      yield [x.value, y.value];
    }
  } finally {
    void a.return(undefined as any);
    void b.return(undefined as any);
  }
};
export async function erase(env: Env, m: any) {
  const F = m.fps.num / m.fps.den,
    N = Math.max(1, Math.round((m.b - m.a) * F)),
    big = m.quality === 'best' ? 1920 : 1280,
    k = Math.min(1, big / Math.max(m.w, m.h)),
    W = Math.max(2, Math.round((m.w * k) / 2) * 2),
    H = Math.max(2, Math.round((m.h * k) / 2) * 2),
    px = W * H,
    SW = Math.round(Math.min(320, W) / 8) * 8,
    SH = Math.max(8, Math.round((SW * H) / W / 8) * 8),
    grow = Math.max(2, Math.round(((m.grow ?? 8) * H) / 1080)),
    step = Math.max(m.quality === 'best' ? 4 : 6, Math.ceil((N * px * 3) / 1.1e9), Math.ceil(N / 90)),
    t0 = Date.now();
  const src = () =>
      env.frames(
        [
          ...(m.a > 0 ? ['-ss', Math.max(0, m.a - 0.25 / F).toFixed(6)] : []),
          '-i',
          m.file,
          '-map',
          '0:v:0',
          '-an',
          '-vf',
          `fps=${m.fps.num}/${m.fps.den}:start_time=0,scale=${W}:${H}:flags=area:out_color_matrix=bt709:out_range=pc`,
          '-frames:v',
          String(N),
          '-f',
          'rawvideo',
          '-pix_fmt',
          'rgb24',
          '-',
        ],
        px * 3,
      ),
    check = async () => {
      if (env.stopped.has(m.id)) throw new Error('Cancelled');
      await env.hold();
    };
  const say = (p: number, note: string) => env.post({ id: m.id, progress: p, note });
  const small = (d: Buffer, hole: Uint8Array) => {
    const g = new Float32Array(SW * SH),
      v = new Float32Array(SW * SH);
    for (let y = 0; y < SH; y++)
      for (let x = 0; x < SW; x++) {
        const x0 = Math.floor((x * W) / SW),
          x1 = Math.max(x0 + 1, Math.floor(((x + 1) * W) / SW)),
          y0 = Math.floor((y * H) / SH),
          y1 = Math.max(y0 + 1, Math.floor(((y + 1) * H) / SH));
        let s = 0,
          n = 0,
          h = 0;
        for (let j = y0; j < y1; j += 2)
          for (let i = x0; i < x1; i += 2) {
            const p = j * W + i;
            s += d[p * 3] * 0.21 + d[p * 3 + 1] * 0.72 + d[p * 3 + 2] * 0.07;
            h |= hole[p];
            n++;
          }
        g[y * SW + x] = s / n;
        v[y * SW + x] = h ? 0 : 1;
      }
    return pyramid(g, v, SW, SH);
  };
  // 1. Go through the clip once: how the background moves, and a set of moments to borrow from.
  const A: Anchor[] = [],
    hs: H9[] = [];
  let prev: Lv[] | null = null,
    cur = I(),
    n = 0,
    worst = 0;
  for await (const [d, mk] of lockstep(src(), maskFrames(env, m, W, H, N))) {
    await check();
    const hole = dilate(mk, W, H, grow),
      py = small(d, hole);
    if (prev) {
      const r = align(py, prev, I());
      if (r.err > 40) worst++;
      cur = mulH(cur, r.H);
    }
    hs.push(cur);
    if (n % step === 0 || n === N - 1) A.push({ i: n, d, hole, made: new Uint8Array(px), py, to0: cur });
    prev = py;
    if (++n % 5 === 0) say((0.3 * n) / N, 'Watching how the background moves');
  }
  if (!n) throw new Error('This clip could not be read');
  const ring = (h: Uint8Array) => {
    const s = new Float32Array(SW * SH);
    for (let y = 0; y < SH; y++)
      for (let x = 0; x < SW; x++)
        s[y * SW + x] = h[Math.floor(((y + 0.5) * H) / SH) * W + Math.floor(((x + 0.5) * W) / SW)] ? 1 : 0;
    let q = s;
    for (let i = 0; i < 24; i++) q = blur3(q, SW, SH);
    return q.map((v) => 0.08 + Math.min(1, v * 4));
  };
  const boxOf = (h: Uint8Array) => {
    let x0 = W,
      y0 = H,
      x1 = -1,
      y1 = -1,
      c = 0;
    for (let y = 0; y < H; y++)
      for (let x = 0; x < W; x++)
        if (h[y * W + x]) {
          c++;
          if (x < x0) x0 = x;
          if (x > x1) x1 = x;
          if (y < y0) y0 = y;
          if (y > y1) y1 = y;
        }
    return { x0, y0, x1, y1, c };
  };
  const near = new Map<string, H9>();
  /** Fill the hole of frame i from the anchors. need marks what is still missing afterwards. */
  const borrow = (
    i: number,
    d: Buffer,
    hole: Uint8Array,
    py: Lv[],
    toH: H9,
    made: boolean,
    need: Uint8Array,
  ): { left: number } => {
    const b = boxOf(hole);
    if (b.x1 < 0) return { left: 0 };
    const pad = Math.max(6, grow),
      X0 = Math.max(0, b.x0 - pad),
      Y0 = Math.max(0, b.y0 - pad),
      w = Math.min(W, b.x1 + pad + 1) - X0,
      h = Math.min(H, b.y1 + pad + 1) - Y0,
      n = w * h,
      R = ring(hole),
      cnt = new Uint8Array(n),
      at = (p: number) => (Y0 + ((p / w) | 0)) * W + X0 + (p % w);
    let left = 0,
      open = b.c;
    // up to MAX looks at every pixel. The nearest moments come first, then ones spread across the clip, so something passing by can be outvoted.
    const MAX = 7,
      val = new Uint8ClampedArray(n * MAX * 3),
      far = new Uint16Array(n * MAX),
      art = new Uint8Array(n * MAX),
      byT = [...A].filter((a) => a.i !== i || made).sort((p, q) => Math.abs(p.i - i) - Math.abs(q.i - i)),
      order = byT.slice(0, 4),
      rest = byT.slice(4),
      hop = Math.max(1, Math.floor(rest.length / 10));
    for (let o = 0; o < hop; o++) for (let q = o; q < rest.length; q += hop) order.push(rest[q]);
    let used = 0;
    for (const a of order) {
      if (open <= 0 || used >= 24) break;
      const key = i + '>' + a.i;
      let Q = near.get(key);
      if (!Q) {
        const s = mulH(invH(a.to0), toH),
          r = align(py, a.py, s, R, 8);
        if (r.err > 28) continue;
        Q = r.H;
        near.set(key, Q);
      }
      let hit = 0;
      const seam = new Float32Array(n * 3),
        sk = new Float32Array(n),
        tmp = new Float32Array(n * 3),
        ok = new Uint8Array(n);
      for (let y = 0; y < h; y++)
        for (let x = 0; x < w; x++) {
          const p = y * w + x,
            P = (y + Y0) * W + x + X0,
            inside = hole[P];
          if (inside && cnt[p] >= MAX) continue;
          const X = (x + X0 + 0.5) / W,
            Y = (y + Y0 + 0.5) / H,
            z = Q[6] * X + Q[7] * Y + Q[8],
            u = ((Q[0] * X + Q[1] * Y + Q[2]) / z) * W - 0.5,
            v = ((Q[3] * X + Q[4] * Y + Q[5]) / z) * H - 0.5;
          if (u < -0.5 || v < -0.5 || u > W - 0.5 || v > H - 0.5) continue;
          const cu = Math.min(W - 1.001, Math.max(0, u)),
            cv = Math.min(H - 1.001, Math.max(0, v)),
            iu = cu | 0,
            iv = cv | 0,
            q = iv * W + iu;
          if (!made) {
            if (a.hole[q] || a.hole[q + 1] || a.hole[q + W] || a.hole[q + W + 1]) continue;
          } else if ((a.hole[q] && !a.made[q]) || (a.hole[q + W + 1] && !a.made[q + W + 1])) continue;
          const f = cu - iu,
            g = cv - iv,
            D = a.d;
          for (let c = 0; c < 3; c++) {
            const s = q * 3 + c;
            tmp[p * 3 + c] = (D[s] * (1 - f) + D[s + 3] * f) * (1 - g) + (D[s + W * 3] * (1 - f) + D[s + W * 3 + 3] * f) * g;
          }
          ok[p] = made && a.made[q] ? 2 : 1;
          if (inside) hit++;
          else {
            let e = 0;
            for (let c = 0; c < 3; c++) {
              const v2 = d[P * 3 + c] - tmp[p * 3 + c];
              seam[p * 3 + c] = v2;
              e += Math.abs(v2);
            }
            if (e < 75) sk[p] = 1;
          }
        }
      if (hit < 12) continue;
      used++;
      const sm = spread(seam, sk, w, h, 3),
        dt = Math.min(60000, Math.abs(a.i - i));
      for (let p = 0; p < n; p++)
        if (ok[p] && cnt[p] < MAX && hole[at(p)]) {
          const o = p * MAX + cnt[p];
          for (let c = 0; c < 3; c++) val[o * 3 + c] = tmp[p * 3 + c] + Math.max(-30, Math.min(30, sm[p * 3 + c]));
          far[o] = dt;
          art[o] = ok[p] - 1;
          if (++cnt[p] === MAX) open--;
        }
    }
    for (let p = 0; p < n; p++) {
      const P = at(p);
      need[P] = 0;
      if (!hole[P]) continue;
      const k = cnt[p],
        o = p * MAX * 3;
      let best = -1,
        bs = 0;
      for (let a = 0; a < k; a++) {
        let s = 0;
        for (let e = 0; e < k; e++)
          if (
            Math.abs(val[o + a * 3] - val[o + e * 3]) +
              Math.abs(val[o + a * 3 + 1] - val[o + e * 3 + 1]) +
              Math.abs(val[o + a * 3 + 2] - val[o + e * 3 + 2]) <
            60
          )
            s += art[p * MAX + e] ? 0.6 : 1;
        s += 0.3 / (1 + far[p * MAX + a]);
        if (s > bs) {
          bs = s;
          best = a;
        }
      }
      // seen only once, or nobody agrees: probably something passing in front, not the background
      if (best < 0 || (bs < 1.9 && !art[p * MAX + best])) {
        need[P] = 1;
        left++;
        continue;
      }
      let r = 0,
        g = 0,
        l = 0,
        t = 0;
      for (let e = 0; e < k; e++)
        if (
          Math.abs(val[o + best * 3] - val[o + e * 3]) +
            Math.abs(val[o + best * 3 + 1] - val[o + e * 3 + 1]) +
            Math.abs(val[o + best * 3 + 2] - val[o + e * 3 + 2]) <
          60
        ) {
          const z = 1 / (1 + far[p * MAX + e]) ** 2;
          r += val[o + e * 3] * z;
          g += val[o + e * 3 + 1] * z;
          l += val[o + e * 3 + 2] * z;
          t += z;
        }
      d[P * 3] = r / t + 0.5;
      d[P * 3 + 1] = g / t + 0.5;
      d[P * 3 + 2] = l / t + 0.5;
    }
    return { left };
  };
  const paint = async (d: Buffer, need: Uint8Array) => {
    const b = boxOf(need),
      s = Math.min(Math.max(W, H), Math.round(Math.max(b.x1 - b.x0, b.y1 - b.y0) * 1.8 + 48)),
      sw = Math.min(W, s),
      sh = Math.min(H, s),
      X = Math.max(0, Math.min(W - sw, Math.round((b.x0 + b.x1 - sw) / 2))),
      Y = Math.max(0, Math.min(H - sh, Math.round((b.y0 + b.y1 - sh) / 2))),
      n = 512,
      S = n * n,
      im = new Float32Array(3 * S),
      mk = new Float32Array(S);
    const ch = [0, 1, 2].map((c) => {
        const o = new Float32Array(sw * sh);
        for (let y = 0; y < sh; y++) for (let x = 0; x < sw; x++) o[y * sw + x] = d[((y + Y) * W + x + X) * 3 + c] / 255;
        return o;
      }),
      kk = new Float32Array(sw * sh);
    for (let y = 0; y < sh; y++) for (let x = 0; x < sw; x++) kk[y * sw + x] = need[(y + Y) * W + x + X] ? 1 : 0;
    const kx = sw / n,
      ky = sh / n,
      box = (a: Float32Array, o: Float32Array, off: number) => {
        for (let y = 0; y < n; y++)
          for (let x = 0; x < n; x++) {
            const x0 = Math.floor(x * kx),
              x1 = Math.max(x0 + 1, Math.floor((x + 1) * kx)),
              y0 = Math.floor(y * ky),
              y1 = Math.max(y0 + 1, Math.floor((y + 1) * ky));
            let v = 0,
              c = 0;
            for (let j = y0; j < y1 && j < sh; j++)
              for (let i = x0; i < x1 && i < sw; i++) {
                v += a[j * sw + i];
                c++;
              }
            o[off + y * n + x] = v / Math.max(1, c);
          }
      };
    ch.forEach((a, c) => box(a, im, c * S));
    box(kk, mk, 0);
    for (let i = 0; i < S; i++) mk[i] = mk[i] > 0 ? 1 : 0;
    const r = (
      await trusted(env, path.join(m.fill, 'lama.onnx'), {
        image: new env.T('float32', im, [1, 3, n, n]),
        mask: new env.T('float32', mk, [1, 1, n, n]),
      })
    ).fill.data as Float32Array;
    for (let c = 0; c < 3; c++) {
      const q = plane(r.subarray(c * S, (c + 1) * S), n, n, sw, sh);
      for (let y = 0; y < sh; y++)
        for (let x = 0; x < sw; x++) {
          const P = (y + Y) * W + x + X;
          if (need[P]) d[P * 3 + c] = Math.max(0, Math.min(255, q[y * sw + x] * 255 + 0.5));
        }
    }
  };
  let painted = 0,
    seen = 0,
    whole = 0;
  /** A few stray pixels are left: blend them from their surroundings. */
  const patch = (d: Buffer, nd: Uint8Array) => {
    const b = boxOf(nd);
    if (b.x1 < 0) return;
    const X = Math.max(0, b.x0 - 8),
      Y = Math.max(0, b.y0 - 8),
      w = Math.min(W, b.x1 + 9) - X,
      h = Math.min(H, b.y1 + 9) - Y,
      v = new Float32Array(w * h * 3),
      k = new Float32Array(w * h);
    for (let p = 0; p < w * h; p++) {
      const P = (Y + ((p / w) | 0)) * W + X + (p % w);
      k[p] = nd[P] ? 0 : 1;
      for (let c = 0; c < 3; c++) v[p * 3 + c] = d[P * 3 + c];
    }
    const o = spread(v, k, w, h, 3);
    for (let p = 0; p < w * h; p++)
      if (!k[p]) {
        const P = (Y + ((p / w) | 0)) * W + X + (p % w);
        for (let c = 0; c < 3; c++) d[P * 3 + c] = o[p * 3 + c] + 0.5;
      }
  };
  // 2. Complete the borrowed moments. Painted areas are passed along, so the same invented detail stays put for the whole clip.
  const mid = A.length >> 1,
    seq = A.map((a, j) => [a, Math.abs(j - mid)] as const)
      .sort((p, q) => p[1] - q[1])
      .map((p) => p[0]),
    need = new Uint8Array(px);
  let z = 0;
  for (const a of seq) {
    await check();
    const D = Buffer.from(a.d);
    need.fill(0);
    const h0 = boxOf(a.hole).c;
    let r = borrow(a.i, D, a.hole, a.py, a.to0, false, need);
    whole += h0;
    seen += h0 - r.left;
    if (r.left > 0) {
      const still = need.slice(),
        n2 = new Uint8Array(px);
      r = z ? borrow(a.i, D, still, a.py, a.to0, true, n2) : { left: r.left };
      const last = z ? n2 : still;
      if (r.left > 24) {
        await paint(D, last);
        painted++;
      } else for (let p = 0; p < px; p++) if (last[p]) need[p] = 0;
      for (let p = 0; p < px; p++) if (still[p]) a.made[p] = 1;
    }
    (a as any).full = D;
    for (let p = 0; p < px; p++)
      if (a.made[p]) {
        a.d[p * 3] = D[p * 3];
        a.d[p * 3 + 1] = D[p * 3 + 1];
        a.d[p * 3 + 2] = D[p * 3 + 2];
      }
    say(0.3 + (0.2 * ++z) / A.length, painted ? 'Painting in what the camera never saw' : 'Collecting the background');
  }
  // 3. Go through again and fill every frame.
  const w = writer(env, m.out, 'rgb24', W, H, `${m.fps.num}/${m.fps.den}`, 12),
    q = writer(env, m.outMask, 'gray', W, H, `${m.fps.num}/${m.fps.den}`, 14);
  let j = 0;
  try {
    for await (const [d, mk] of lockstep(src(), maskFrames(env, m, W, H, N))) {
      await check();
      const hole = dilate(mk, W, H, grow),
        py = small(d, hole);
      const g = borrow(j, d, hole, py, hs[Math.min(j, hs.length - 1)], true, need);
      if (g.left > 0) patch(d, need);
      for (const k2 of near.keys()) if (k2.startsWith(j + '>')) near.delete(k2);
      await w.put(d);
      await q.put(Buffer.from(hole));
      if (++j % 3 === 0) say(0.5 + (0.49 * j) / N, 'Filling every frame');
    }
    await w.end();
    await q.end();
  } catch (e) {
    w.kill();
    q.kill();
    throw e;
  }
  return { frames: j, real: whole ? seen / whole : 1, painted, shaky: worst / Math.max(1, n), secs: (Date.now() - t0) / 1000 };
}
