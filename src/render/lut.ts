import type { CurvePts, Grade, Lut } from '../core/types';
import { clamp, uid } from '../core/time';
export function parseCube(text: string, name: string): Lut {
  let size = 0,
    one = 0;
  const min: any = [0, 0, 0],
    max: any = [1, 1, 1],
    v: number[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const l = raw.trim();
    if (!l || l[0] === '#') continue;
    const p = l.split(/\s+/);
    if (p[0] === 'LUT_3D_SIZE') size = +p[1];
    else if (p[0] === 'LUT_1D_SIZE') one = +p[1];
    else if (p[0] === 'DOMAIN_MIN')
      p.slice(1, 4).forEach((x, i) => {
        min[i] = +x;
      });
    else if (p[0] === 'DOMAIN_MAX')
      p.slice(1, 4).forEach((x, i) => {
        max[i] = +x;
      });
    else if (p[0] === 'LUT_3D_INPUT_RANGE') {
      min.fill(+p[1]);
      max.fill(+p[2]);
    } else if (/^[-+.\d]/.test(l)) for (let i = 0; i < 3; i++) v.push(+p[i]);
  }
  if (one && !size) {
    size = 33;
    const g = (c: number, x: number) => {
        const q = clamp(x, 0, 1) * (one - 1),
          i = Math.min(one - 2, Math.floor(q)),
          f = q - i;
        return v[i * 3 + c] * (1 - f) + v[(i + 1) * 3 + c] * f;
      },
      o: number[] = [];
    for (let b = 0; b < 33; b++)
      for (let gg = 0; gg < 33; gg++) for (let r = 0; r < 33; r++) o.push(g(0, r / 32), g(1, gg / 32), g(2, b / 32));
    v.splice(0, v.length);
    for (const x of o) v.push(x);
  }
  if (!size || size > 129 || v.length < size ** 3 * 3 || v.some((x) => !isFinite(x)))
    throw new Error('This is not a valid .cube LUT');
  // stored as 16-bit over -0.5..1.5
  const u = new Uint16Array(size ** 3 * 3);
  for (let i = 0; i < u.length; i++) u[i] = Math.round(clamp((v[i] + 0.5) / 2, 0, 1) * 65535);
  const b = new Uint8Array(u.buffer);
  let s = '';
  for (let i = 0; i < b.length; i += 8192) s += String.fromCharCode(...b.subarray(i, i + 8192));
  return { id: uid(), name: name.replace(/\.cube$/i, ''), size, data: btoa(s), domainMin: min, domainMax: max };
}
export function lutFloats(l: Lut): Float32Array {
  const s = atob(l.data),
    b = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
  const u = new Uint16Array(b.buffer),
    n = u.length / 3,
    o = new Float32Array(n * 4);
  for (let i = 0; i < n; i++) {
    for (let c = 0; c < 3; c++) o[i * 4 + c] = (u[i * 3 + c] / 65535) * 2 - 0.5;
    o[i * 4 + 3] = 1;
  }
  return o;
}
/** Monotone cubic through control points */
export function curveFn(p: CurvePts, flat?: number, wrap = false): (x: number) => number {
  if (!p.length) return () => flat ?? 0;
  let q = [...p].sort((a, b) => a[0] - b[0]);
  if (wrap)
    q = [...q.map((a) => [a[0] - 1, a[1]] as [number, number]), ...q, ...q.map((a) => [a[0] + 1, a[1]] as [number, number])];
  const n = q.length;
  if (n === 1) return () => q[0][1];
  const d: number[] = [],
    m: number[] = [];
  for (let i = 0; i < n - 1; i++) d.push((q[i + 1][1] - q[i][1]) / Math.max(1e-6, q[i + 1][0] - q[i][0]));
  m[0] = d[0];
  m[n - 1] = d[n - 2];
  for (let i = 1; i < n - 1; i++) m[i] = d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2;
  for (let i = 0; i < n - 1; i++) {
    if (!d[i]) {
      m[i] = m[i + 1] = 0;
      continue;
    }
    const a = m[i] / d[i],
      b = m[i + 1] / d[i],
      s = a * a + b * b;
    if (s > 9) {
      const t = 3 / Math.sqrt(s);
      m[i] = t * a * d[i];
      m[i + 1] = t * b * d[i];
    }
  }
  return (x) => {
    if (x <= q[0][0]) return q[0][1];
    if (x >= q[n - 1][0]) return q[n - 1][1];
    let i = 0;
    while (i < n - 2 && x > q[i + 1][0]) i++;
    const h = q[i + 1][0] - q[i][0],
      t = (x - q[i][0]) / h,
      a = t * t,
      b = a * t;
    return (2 * b - 3 * a + 1) * q[i][1] + (b - 2 * a + t) * h * m[i] + (-2 * b + 3 * a) * q[i + 1][1] + (b - a) * h * m[i + 1];
  };
}
export const isIdentity = (p: CurvePts) => p.length === 2 && p[0][0] === 0 && p[0][1] === 0 && p[1][0] === 1 && p[1][1] === 1;
export const hasCurves = (g: Grade) => !(['m', 'r', 'g', 'b'] as const).every((k) => isIdentity(g.curves[k]));
export const hasHue = (g: Grade) => !!(g.curves.hueSat.length || g.curves.hueHue.length || g.curves.lumSat.length);
export function bakeCurves(g: Grade): Float32Array {
  const o = new Float32Array(256 * 2 * 4),
    c = g.curves,
    m = curveFn(c.m),
    f = [curveFn(c.r), curveFn(c.g), curveFn(c.b)],
    hs = curveFn(c.hueSat, 0.5, true),
    hh = curveFn(c.hueHue, 0.5, true),
    ls = curveFn(c.lumSat, 0.5);
  for (let i = 0; i < 256; i++) {
    const x = i / 255;
    for (let k = 0; k < 3; k++) o[i * 4 + k] = f[k](clamp(m(x), 0, 1));
    o[i * 4 + 3] = 1;
    const j = (256 + i) * 4;
    o[j] = hs(x) * 2;
    o[j + 1] = (hh(x) - 0.5) * Math.PI;
    o[j + 2] = ls(x) * 2;
    o[j + 3] = 1;
  }
  return o;
}
