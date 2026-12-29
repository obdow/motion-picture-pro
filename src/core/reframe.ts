import type { Clip, ID, Keyframe, Media, Project, Sequence } from './types';
import * as O from './ops';
import { edit, proj, seq, setSel, toast, useStore } from './store';
import { clamp, ev, fpsVal, sourceSpan, sourceTime, uid } from './time';
import { contentSize } from '../render/compositor';
import { call, jobDrop, jobSet, runJob } from '../media/library';
export interface FocusSample {
  t: number;
  f: [number, number, number, number, number][];
  m: [number, number, number];
  cut: number;
}
export type Follow = 'auto' | 'faces' | 'action';
export type Pace = 'calm' | 'normal' | 'quick';
/** Drop points that a straight line already explains. */
export function simplify(p: [number, number][], eps: number): [number, number][] {
  if (p.length < 3) return p;
  const [a, b] = [p[0], p[p.length - 1]];
  let m = 0,
    k = 0;
  for (let i = 1; i < p.length - 1; i++) {
    const u = (p[i][0] - a[0]) / (b[0] - a[0] || 1),
      d = Math.abs(p[i][1] - (a[1] + (b[1] - a[1]) * u));
    if (d > m) {
      m = d;
      k = i;
    }
  }
  return m <= eps ? [a, b] : [...simplify(p.slice(0, k + 1), eps).slice(0, -1), ...simplify(p.slice(k), eps)];
}
/** Camera center over time, one smooth path per shot. win = crop size as a fraction of the picture, per axis. */
export function cameraPath(
  s: FocusSample[],
  cuts: number[],
  win: [number, number],
  follow: Follow,
  pace: Pace,
): { t0: number; t1: number; at: (t: number) => [number, number] }[] {
  if (!s.length) return [];
  const ends = [s[0].t, ...cuts.filter((c) => c > s[0].t + 0.05 && c < s[s.length - 1].t + 0.2), Infinity],
    out = [];
  for (let k = 0; k < ends.length - 1; k++) {
    const g = s.filter((q) => q.t >= ends[k] - 0.02 && q.t < ends[k + 1] - 0.02);
    if (!g.length) {
      continue;
    }
    let last: [number, number] | null = null;
    const raw = g.map((q) => {
      let p: [number, number] | null = null;
      const fs = follow === 'action' ? [] : q.f.filter((f) => f[2] > 0.025);
      if (fs.length) {
        const x0 = Math.min(...fs.map((f) => f[0] - f[2])),
          x1 = Math.max(...fs.map((f) => f[0] + f[2])),
          big = Math.max(...fs.map((f) => f[2]));
        if (fs.length > 1 && x1 - x0 < win[0] * 0.94 && fs.every((f) => f[2] > big * 0.4))
          p = [(x0 + x1) / 2, fs.reduce((a, f) => a + f[1], 0) / fs.length];
        else {
          const b = fs.reduce((a, f) => {
            const w = (z: typeof f) => z[2] * z[3] * z[4] * (last ? 1 + 3 * Math.exp(-(((z[0] - last[0]) / 0.12) ** 2)) : 1);
            return w(f) > w(a) ? f : a;
          });
          p = [b[0], b[1] + b[3] * 0.6];
        }
      } else if (follow !== 'faces' && q.m[2] > 0.25)
        p = last ? [last[0] * 0.6 + q.m[0] * 0.4, last[1] * 0.6 + q.m[1] * 0.4] : [q.m[0], q.m[1]];
      if (p) last = p;
      return p;
    });
    const first = raw.find(Boolean) || [0.5, 0.5];
    let cur = first as [number, number];
    const fill = raw.map((p) => (cur = p || cur));
    const med = fill.map(
      (_, i) =>
        [0, 1].map((a) => {
          const w = fill
            .slice(Math.max(0, i - 2), i + 3)
            .map((q) => q[a])
            .sort((x, y) => x - y);
          return w[w.length >> 1];
        }) as [number, number],
    );
    const sg = { calm: 1.3, normal: 0.65, quick: 0.25 }[pace],
      hold = { calm: 0.3, normal: 0.16, quick: 0.07 }[pace];
    const axis = (a: 0 | 1) => {
      const v = med.map((q) => q[a]),
        L = [...v].sort((x, y) => x - y),
        spread = L[Math.floor(L.length * 0.95)] - L[Math.floor(L.length * 0.05)],
        mid = L[L.length >> 1],
        lo = win[a] / 2,
        hi = 1 - win[a] / 2,
        c = (x: number) => (lo >= hi ? 0.5 : clamp(x, lo, hi));
      if (spread < hold * win[a]) return () => c(mid);
      return (t: number) => {
        let s0 = 0,
          w0 = 0;
        for (let i = 0; i < g.length; i++) {
          const z = (g[i].t - t) / sg;
          if (Math.abs(z) > 4) continue;
          const w = Math.exp(-0.5 * z * z);
          s0 += w * v[i];
          w0 += w;
        }
        return c(w0 ? s0 / w0 : v[v.length - 1]);
      };
    };
    const X = axis(0),
      Y = axis(1);
    out.push({ t0: k ? ends[k] : -Infinity, t1: ends[k + 1], at: (t: number): [number, number] => [X(t), Y(t)] });
  }
  return out;
}
/** Position keyframes that keep the subject inside a cropped clip. */
export function followKeys(
  c: Clip,
  size: [number, number],
  sw: number,
  sh: number,
  fps: number,
  s: FocusSample[],
  cuts: number[],
  follow: Follow,
  pace: Pace,
): { x: Clip['tf']['x']; y: Clip['tf']['y'] } {
  const z = ev(c.tf.scale, 0) / 100,
    W = size[0] * z,
    H = size[1] * z,
    path = cameraPath(s, cuts, [Math.min(1, sw / W), Math.min(1, sh / H)], follow, pace);
  if (!path.length) return { x: 0, y: 0 };
  const seg = (t: number) => path.find((p) => t >= p.t0 - 1e-6 && t < p.t1 - 1e-6) || path[path.length - 1];
  const step = Math.max(1, Math.round(fps / 6)),
    runs: { seg: any; p: number[] }[] = [];
  for (let f = 0; f <= c.dur; f++) {
    const g = seg(sourceTime(c, Math.min(f, c.dur - 0.01), fps));
    let r = runs[runs.length - 1];
    if (!r || r.seg !== g) runs.push((r = { seg: g, p: [] }));
    r.p.push(f);
  }
  const mk = (a: 0 | 1, S: number) => {
    const k: Keyframe[] = [];
    runs.forEach((r, i) => {
      const fr = r.p.filter((f, j) => j % step === 0 || j === r.p.length - 1),
        pts = simplify(
          fr.map((f) => [f, (0.5 - r.seg.at(sourceTime(c, f, fps))[a]) * S] as [number, number]),
          S * 0.004,
        );
      pts.forEach(([t, v], j) =>
        k.push({ t, v: Math.round(v * 10) / 10, e: j === pts.length - 1 && i < runs.length - 1 ? 'hold' : 'linear' }),
      );
    });
    return k.every((q) => Math.abs(q.v - k[0].v) < 0.5) ? k[0].v : { k };
  };
  return { x: mk(0, W), y: mk(1, H) };
}
async function analyze(m: Media, a: number, dur: number): Promise<{ s: FocusSample[]; cuts: number[] }> {
  const id = uid();
  jobSet({ id, kind: 'vision', label: `Finding the subject in ${m.name}`, state: 'run', progress: 0, mediaId: m.id });
  try {
    const s = await call('vision:focus', {
      id,
      file: m.path,
      w: m.width,
      h: m.height,
      a: Math.round(a * 1000) / 1000,
      dur: Math.round(dur * 1000) / 1000,
    });
    const sc = await sceneScores(m);
    return { s, cuts: sc.filter((q) => q[1] >= 9).map((q) => q[0]) };
  } finally {
    jobDrop(id);
  }
}
export async function sceneScores(m: Media): Promise<[number, number][]> {
  const r = await runJob('scenes', `Finding shots in ${m.name}`, m);
  return JSON.parse(await call('fs:read', r.file));
}
/** Make a copy of the sequence in another shape, following the subject of every clip. */
export async function autoReframe(o: { w: number; h: number; follow: Follow; pace: Pace; tag: string; only?: ID[] }) {
  const p0 = proj(),
    src = seq(),
    here = !!o.only;
  const n: Sequence = here ? src : O.reframe(p0, src, o.w, o.h, `${src.name} ${o.tag}`),
    fps = fpsVal(n.fps),
    todo: { id: ID; c: Clip; m: Media }[] = [];
  const pick = (p: Project, c: Clip) => {
    const m = c.mediaId ? p.media[c.mediaId] : null;
    return m && m.kind === 'video' && m.path && !useStore.getState().status[m.id]?.offline ? m : null;
  };
  for (const t of n.tracks)
    if (t.kind === 'video')
      for (const c of t.clips) {
        const m = pick(p0, c);
        if (m && (!here || o.only!.includes(c.id)) && ev(c.tf.scale, 0) >= 60) todo.push({ id: c.id, c, m });
      }
  if (!todo.length) return toast('There are no video clips to follow', 'error');
  const res = new Map<ID, { x: any; y: any }>();
  let miss = 0;
  for (const q of todo) {
    const a = Math.max(0, q.c.srcIn - 0.4),
      d = sourceSpan(q.c, fps) + 0.8;
    try {
      const r = await analyze(q.m, a, d),
        fc: Clip = { ...q.c, fit: 'fill' };
      res.set(
        q.id,
        followKeys(fc, contentSize(fc, q.m, p0, n.width, n.height), n.width, n.height, fps, r.s, r.cuts, o.follow, o.pace),
      );
    } catch (e: any) {
      if (/Cancelled/.test(e.message)) return;
      miss++;
    }
  }
  edit(here ? 'Follow the subject' : 'Auto reframe', (p) => {
    let s: Sequence;
    if (here) s = p.sequences[src.id];
    else {
      p.sequences[n.id] = n;
      p.seqOrder.push(n.id);
      p.active = n.id;
      s = p.sequences[n.id];
    }
    for (const [id, k] of res) {
      const f = O.find(s, id);
      if (f) {
        f.clip.fit = 'fill';
        f.clip.tf.x = k.x;
        f.clip.tf.y = k.y;
      }
    }
  });
  if (!here) setSel([]);
  toast(
    miss
      ? `Done, but ${miss} clip${miss > 1 ? 's' : ''} could not be analyzed`
      : `Followed the subject in ${res.size} clip${res.size === 1 ? '' : 's'}`,
    miss ? 'error' : 'ok',
  );
}
