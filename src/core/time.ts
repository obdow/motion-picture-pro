import type { Clip, Ease, Fps, Keyframe, Param } from './types';
export const fpsVal = (f: Fps) => f.num / f.den;
export const uid = () => Math.random().toString(36).slice(2, 8) + Date.now().toString(36).slice(-4);
export const clamp = (v: number, a: number, b: number) => (v < a ? a : v > b ? b : v);
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

/** Drop-frame aware timecode */
export function timecode(frame: number, f: Fps, drop = isDrop(f)): string {
  const neg = frame < 0;
  frame = Math.abs(Math.round(frame));
  const base = Math.round(fpsVal(f));
  if (drop) {
    const d = base === 60 ? 4 : 2,
      per10 = base * 600 - d * 9,
      perMin = base * 60 - d;
    const tens = Math.floor(frame / per10),
      rem = frame % per10;
    frame += d * 9 * tens + (rem > d ? d * Math.floor((rem - d) / perMin) : 0);
  }
  const p = (n: number) => String(n).padStart(2, '0');
  const ff = frame % base,
    s = Math.floor(frame / base);
  return `${neg ? '-' : ''}${p(Math.floor(s / 3600))}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}${drop ? ';' : ':'}${p(ff)}`;
}
export const isDrop = (f: Fps) => f.den === 1001 && (f.num === 30000 || f.num === 60000);
/** Accepts 1:02:10, 1215, +15, -24, 2s, 00:00:10;02 */
export function parseTimecode(s: string, f: Fps, cur = 0): number | null {
  s = s.trim();
  if (!s) return null;
  let rel = 0;
  if (s[0] === '+') {
    rel = 1;
    s = s.slice(1);
  } else if (s[0] === '-') {
    rel = -1;
    s = s.slice(1);
  }
  const base = Math.round(fpsVal(f));
  let out: number;
  if (/^\d+(\.\d+)?s$/.test(s)) out = Math.round(parseFloat(s) * fpsVal(f));
  else {
    let parts: number[];
    if (/^\d+$/.test(s)) {
      if (rel) parts = [0, 0, 0, +s];
      else {
        const x = s.padStart(8, '0');
        parts = [+x.slice(0, -6), +x.slice(-6, -4), +x.slice(-4, -2), +x.slice(-2)];
      }
    } else {
      parts = s.split(/[:;.]/).map(Number);
      if (parts.some(isNaN)) return null;
      while (parts.length < 4) parts.unshift(0);
    }
    const [h, m, sec, fr] = parts;
    out = ((h * 60 + m) * 60 + sec) * base + fr;
    if (isDrop(f) && !rel) {
      const d = base === 60 ? 4 : 2,
        tm = h * 60 + m;
      out -= d * (tm - Math.floor(tm / 10));
    }
  }
  return rel ? cur + rel * out : out;
}
const BEZ: Record<string, [number, number, number, number]> = {
  ease: [0.42, 0, 0.58, 1],
  easeIn: [0.42, 0, 1, 1],
  easeOut: [0, 0, 0.58, 1],
};
export function easeAt(e: Ease, u: number): number {
  if (e === 'linear') return u;
  if (e === 'hold') return 0;
  const [x1, y1, x2, y2] = Array.isArray(e) ? e : BEZ[e];
  let lo = 0,
    hi = 1,
    t = u;
  for (let i = 0; i < 22; i++) {
    const m = 1 - t,
      x = 3 * m * m * t * x1 + 3 * m * t * t * x2 + t * t * t;
    if (Math.abs(x - u) < 1e-6) break;
    if (x < u) lo = t;
    else hi = t;
    t = (lo + hi) / 2;
  }
  const m = 1 - t;
  return 3 * m * m * t * y1 + 3 * m * t * t * y2 + t * t * t;
}
export const isAnim = (p: Param | undefined): p is { k: Keyframe[] } => typeof p === 'object' && p !== null && 'k' in p;
export function ev(p: Param, t: number): number {
  if (typeof p === 'number') return p;
  const k = p.k,
    n = k.length;
  if (!n) return 0;
  if (t <= k[0].t) return k[0].v;
  if (t >= k[n - 1].t) return k[n - 1].v;
  let lo = 0,
    hi = n - 1;
  while (hi - lo > 1) {
    const m = (lo + hi) >> 1;
    if (k[m].t <= t) lo = m;
    else hi = m;
  }
  const a = k[lo],
    b = k[hi];
  return a.v + (b.v - a.v) * easeAt(a.e, (t - a.t) / (b.t - a.t));
}
export function setKey(p: Param, t: number, v: number, e: Ease = 'ease'): Param {
  const k = isAnim(p) ? p.k.slice() : [];
  const i = k.findIndex((x) => Math.abs(x.t - t) < 0.5);
  if (i >= 0) k[i] = { ...k[i], v };
  else {
    k.push({ t, v, e });
    k.sort((a, b) => a.t - b.t);
  }
  return { k };
}
export const shiftParam = (p: Param, d: number): Param => (isAnim(p) ? { k: p.k.map((x) => ({ ...x, t: x.t + d })) } : p);

// ---- speed mapping -------------------------------------------------------
const cums = new WeakMap<Keyframe[], Float64Array>();
/** Integral of speed from 0 to local frame t, in frames. */
export function speedIntegral(speed: Param, t: number): number {
  if (typeof speed === 'number') return speed * t;
  if (t <= 0) {
    let s = 0;
    for (let x = 0; x > t; x--) {
      const d = Math.max(t - x, -1);
      s += ev(speed, x + d / 2) * d;
    }
    return s;
  }
  const need = Math.ceil(t) + 1;
  let c = cums.get(speed.k);
  if (!c || c.length <= need) {
    const n = Math.max(need + 1, 1024, (c?.length ?? 0) * 2);
    c = new Float64Array(n);
    for (let i = 1; i < n; i++) {
      let s = 0;
      for (let j = 0; j < 4; j++) s += ev(speed, i - 1 + (j + 0.5) / 4);
      c[i] = c[i - 1] + s / 4;
    }
    cums.set(speed.k, c);
  }
  const i = Math.floor(t);
  return c[i] + (c[i + 1] - c[i]) * (t - i);
}
/** Media time (seconds) shown at local frame t of a clip. */
export function sourceTime(c: Clip, t: number, fps: number): number {
  if (c.reverse) return c.srcIn + (speedIntegral(c.speed, c.dur) - speedIntegral(c.speed, t)) / fps;
  return c.srcIn + speedIntegral(c.speed, t) / fps;
}
export const sourceSpan = (c: Clip, fps: number) => speedIntegral(c.speed, c.dur) / fps;
export const fmtDur = (s: number) => {
  if (!isFinite(s)) return '';
  const m = Math.floor(s / 60),
    h = Math.floor(m / 60),
    x = Math.floor(s % 60);
  return h ? `${h}:${String(m % 60).padStart(2, '0')}:${String(x).padStart(2, '0')}` : `${m}:${String(x).padStart(2, '0')}`;
};
