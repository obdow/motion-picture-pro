import type { Clip, ID, Mask } from '../core/types';
import * as O from '../core/ops';
import { edit, proj, seq, toast, useStore } from '../core/store';
import { ev, fpsVal, sourceTime, uid } from '../core/time';
import { Frame, makeReader } from './readers';
import { jobDrop, jobSet } from './library';
const W = 480;
let cancelled = false;
export const cancelTrack = () => {
  cancelled = true;
};
function luma(f: Frame, w: number, h: number, c: OffscreenCanvasRenderingContext2D): Float32Array {
  const o = new Float32Array(w * h);
  if (f.planes) {
    const p = f.planes,
      hi = p.pix !== 'yuv420p',
      d = p.data;
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++) {
        const i = Math.floor(((y + 0.5) * p.h) / h) * p.w + Math.floor(((x + 0.5) * p.w) / w);
        o[y * w + x] = hi ? (d[i * 2] | (d[i * 2 + 1] << 8)) / 4 : d[i];
      }
    return o;
  }
  c.save();
  c.setTransform(1, 0, 0, 1, 0, 0);
  if (f.rot) {
    c.translate(w / 2, h / 2);
    c.rotate((f.rot * Math.PI) / 180);
    const [a, b] = f.rot % 180 ? [h, w] : [w, h];
    c.drawImage(f.vf!, -a / 2, -b / 2, a, b);
  } else c.drawImage((f.vf || f.bmp)!, 0, 0, w, h);
  c.restore();
  const d = c.getImageData(0, 0, w, h).data;
  for (let i = 0; i < w * h; i++) o[i] = 0.299 * d[i * 4] + 0.587 * d[i * 4 + 1] + 0.114 * d[i * 4 + 2];
  return o;
}
const smp = (I: Float32Array, w: number, h: number, x: number, y: number) => {
  x = Math.max(0, Math.min(w - 1.001, x));
  y = Math.max(0, Math.min(h - 1.001, y));
  const i = Math.floor(x),
    j = Math.floor(y),
    a = x - i,
    b = y - j,
    k = j * w + i;
  return (I[k] * (1 - a) + I[k + 1] * a) * (1 - b) + (I[k + w] * (1 - a) + I[k + w + 1] * a) * b;
};
interface Tpl {
  v: Float32Array;
  n: number;
  m: number;
  rx: number;
  ry: number;
}
function cutT(I: Float32Array, w: number, h: number, x: number, y: number, rx: number, ry: number, s: number): Tpl {
  const n = 23,
    m = 23,
    v = new Float32Array(n * m);
  let u = 0;
  for (let j = 0; j < m; j++)
    for (let i = 0; i < n; i++)
      u += v[j * n + i] = smp(I, w, h, x + ((i / (n - 1)) * 2 - 1) * rx * s, y + ((j / (m - 1)) * 2 - 1) * ry * s);
  u /= v.length;
  let q = 0;
  for (let i = 0; i < v.length; i++) {
    v[i] -= u;
    q += v[i] * v[i];
  }
  q = Math.sqrt(q) || 1;
  for (let i = 0; i < v.length; i++) v[i] /= q;
  return { v, n, m, rx, ry };
}
const ncc = (a: Tpl, b: Tpl) => {
  let s = 0;
  for (let i = 0; i < a.v.length; i++) s += a.v[i] * b.v[i];
  return s;
};
/** Follow the area under a mask from the playhead and write its position (and size) as keyframes. */
export async function trackMask(clipId: ID, maskId: ID, from: number, dir: 1 | -1, scale: boolean) {
  const s = seq(),
    f = O.find(s, clipId);
  if (!f) return;
  const c: Clip = f.clip,
    k = c.masks.find((m) => m.id === maskId)!,
    m = proj().media[c.mediaId!];
  if (!m?.path || m.kind !== 'video') return toast('Tracking needs a video clip', 'error');
  const fps = fpsVal(s.fps),
    st = useStore.getState().status[m.id],
    r = makeReader(m, { proxy: st?.proxy, full: false, maxH: 540, reverse: dir < 0 !== c.reverse, cap: 6 });
  const w = W,
    h = Math.round((W * m.height) / m.width / 2) * 2,
    ctx = new OffscreenCanvas(w, h).getContext('2d', { willReadFrequently: true })!,
    job = uid();
  cancelled = false;
  jobSet({ id: job, kind: 'track', label: 'Tracking motion', state: 'run', progress: 0 });
  const keys: { t: number; x: number; y: number; q: number }[] = [];
  let x = (ev(k.x, from) / 100) * w,
    y = (ev(k.y, from) / 100) * h,
    z = 1,
    vx = 0,
    vy = 0;
  const rx = Math.max(8, (ev(k.w, from) / 100) * w * 0.5),
    ry = Math.max(8, (ev(k.h, from) / 100) * h * 0.5),
    W0 = ev(k.w, from),
    H0 = ev(k.h, from);
  let T0: Tpl | null = null,
    T: Tpl | null = null,
    lost = false;
  try {
    const end = dir > 0 ? c.dur : -1,
      total = Math.max(1, Math.abs(end - from));
    for (let t = from; t !== end; t += dir) {
      if (cancelled) break;
      const fr = await r.at(sourceTime(c, t, fps));
      if (!fr) break;
      const I = luma(fr, w, h, ctx);
      if (!T0) {
        T0 = T = cutT(I, w, h, x, y, rx, ry, 1);
        keys.push({ t, x, y, q: 1 });
        continue;
      }
      let best = -2,
        bx = x,
        by = y,
        bz = z;
      const px = x + vx,
        py = y + vy,
        tryAt = (a: number, b: number, q: number) => {
          const C = cutT(I, w, h, a, b, rx, ry, q),
            v = ncc(C, T!) * 0.6 + ncc(C, T0!) * 0.4;
          if (v > best) {
            best = v;
            bx = a;
            by = b;
            bz = q;
          }
        };
      const R = Math.max(18, Math.min(60, Math.hypot(vx, vy) * 2 + 14));
      for (let j = -R; j <= R; j += 4) for (let i = -R; i <= R; i += 4) tryAt(px + i, py + j, z);
      for (const sp of [2, 1, 0.5, 0.25]) {
        const a = bx,
          b = by;
        for (let j = -1; j <= 1; j++) for (let i = -1; i <= 1; i++) tryAt(a + i * sp, b + j * sp, bz);
      }
      if (scale) for (const d of [0.97, 0.985, 1.015, 1.03]) tryAt(bx, by, z * d);
      if (best < 0.55) {
        lost = true;
        break;
      }
      vx = (bx - x) * 0.7 + vx * 0.3;
      vy = (by - y) * 0.7 + vy * 0.3;
      x = bx;
      y = by;
      z = bz;
      if (best < 0.93) {
        const nT = cutT(I, w, h, x, y, rx, ry, z);
        if (best > 0.7) T = nT;
      }
      keys.push({ t, x, y, q: z });
      if (keys.length % 8 === 0) jobSet({ id: job, progress: Math.abs(t - from) / total });
    }
  } catch (e: any) {
    toast(`Tracking stopped: ${e.message}`, 'error');
  }
  r.dispose();
  jobDrop(job);
  if (keys.length < 2) return toast('The area could not be followed. Try a spot with more contrast.', 'error');
  keys.sort((a, b) => a.t - b.t);
  const a = keys[0].t,
    b = keys.at(-1)!.t;
  edit('Track motion', (p) => {
    const g = O.find(p.sequences[p.active], clipId),
      q = g?.clip.masks.find((z) => z.id === maskId) as Mask | undefined;
    if (!q) return;
    const put = (key: 'x' | 'y' | 'w' | 'h', fn: (o: (typeof keys)[0]) => number) => {
      const old = q[key],
        keep = typeof old === 'object' ? old.k.filter((o) => o.t < a || o.t > b) : [];
      q[key] = { k: [...keep, ...keys.map((o) => ({ t: o.t, v: fn(o), e: 'linear' as const }))].sort((m, n) => m.t - n.t) };
    };
    put('x', (o) => (o.x / w) * 100);
    put('y', (o) => (o.y / h) * 100);
    if (scale) {
      put('w', (o) => W0 * o.q);
      put('h', (o) => H0 * o.q);
    }
  });
  toast(
    lost
      ? `Followed for ${keys.length} frames, then lost it. Reposition the mask and track again from there.`
      : `Tracked ${keys.length} frames`,
    lost ? 'info' : 'ok',
  );
}
/** Make another clip (a title, say) move with a tracked mask. */
export function attachTo(clipId: ID, maskId: ID, target: ID) {
  edit('Follow tracked motion', (p) => {
    const s = p.sequences[p.active],
      a = O.find(s, clipId)!.clip,
      b = O.find(s, target)!.clip,
      m = a.masks.find((q) => q.id === maskId)!,
      md = p.media[a.mediaId!];
    if (typeof m.x === 'number') return;
    const [cw, ch] = (() => {
      const k =
        a.fit === 'fill'
          ? Math.max(s.width / md.width, s.height / md.height)
          : a.fit === 'native'
            ? 1
            : Math.min(s.width / md.width, s.height / md.height);
      return a.fit === 'stretch' ? [s.width, s.height] : [md.width * k, md.height * k];
    })();
    const at = (f: number) => {
      const l = f - a.start,
        z = ev(a.tf.scale, l) / 100,
        r = (ev(a.tf.rotation, l) * Math.PI) / 180,
        X = (ev(m.x, l) / 100 - 0.5) * cw * z,
        Y = (ev(m.y, l) / 100 - 0.5) * ch * z;
      return [X * Math.cos(r) - Y * Math.sin(r) + ev(a.tf.x, l), X * Math.sin(r) + Y * Math.cos(r) + ev(a.tf.y, l)];
    };
    const f0 = Math.max(a.start, b.start),
      o = at(f0),
      bx = ev(b.tf.x, f0 - b.start),
      by = ev(b.tf.y, f0 - b.start),
      kx: any[] = [],
      ky: any[] = [];
    for (let f = f0; f < Math.min(O.end(a), O.end(b)); f++) {
      const q = at(f);
      kx.push({ t: f - b.start, v: bx + q[0] - o[0], e: 'linear' });
      ky.push({ t: f - b.start, v: by + q[1] - o[1], e: 'linear' });
    }
    if (kx.length) {
      b.tf.x = { k: kx };
      b.tf.y = { k: ky };
    }
  });
}
