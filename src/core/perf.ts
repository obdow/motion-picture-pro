// Watches playback and the computer, explains slowdowns, and steps in when playback can't keep up.
import { create } from 'zustand';
import type { Clip, ID, Project, Sequence } from './types';
import * as O from './ops';
import { patchClips, playhead, proj, seq, setUI, toast, ui, usePlay, useStore } from './store';
import { fpsVal } from './time';
import { call, makeProxy } from '../media/library';
import { needsRaw } from '../media/readers';
import { painted, views } from '../render/engine';
import { Compositor } from '../render/compositor';
import { Feeder } from '../render/feeder';
import { EFFECT } from '../render/effects';
import { renderPreviews } from '../render/previews';
import { needs, visTracks, viewAt } from '../render/plan';
export interface PerfSet {
  readout: boolean;
  auto: boolean;
  min: number;
  hold: boolean;
  hints: boolean;
  proxies: boolean;
  memory: boolean;
}
export const DEF: PerfSet = { readout: true, auto: true, min: 0.25, hold: true, hints: true, proxies: false, memory: true };
export interface Sample {
  t: number;
  cpu: number;
  app: number;
  mem: number;
  memApp: number;
  memTotal: number;
  gpu: number | null;
  gpuApp: number | null;
  dec: number | null;
  enc: number | null;
  vram: number | null;
  disk: number | null;
  diskRate: number | null;
  free: number | null;
  fps: number | null;
  want: number | null;
  exp: number | null;
}
/** What the picture is really drawn with, as the graphics driver reports it. */
export async function computer() {
  const hw = await call('perf:info'),
    gl = views.program?.comp.gl,
    x = gl?.getExtension('WEBGL_debug_renderer_info'),
    n = gl && x ? String(gl.getParameter(x.UNMASKED_RENDERER_WEBGL)) : '';
  return { ...hw, gpu: n || hw.gpu, software: n ? /swiftshader|llvmpipe|basic render/i.test(n) : hw.software };
}
export interface Finding {
  title: string;
  detail: string;
  ms?: number;
  fix?: { label: string; run: () => void };
  bad?: boolean;
}
interface P {
  set: PerfSet;
  hist: Sample[];
  mul: number;
  slow: boolean;
  finding: Finding[] | null;
  busy: boolean;
  at: number;
}
export const usePerf = create<P>(() => ({ set: DEF, hist: [], mul: 1, slow: false, finding: null, busy: false, at: -1 }));
export const stat = {
  get drawn() {
    return painted.n;
  },
};
let exportFps: number | null = null,
  shown = 0,
  on = false;
/** Preview size used right now: the chosen quality, or less while playback catches up. */
export const liveScale = () =>
  usePlay.getState().playing
    ? Math.max(Math.min(ui().previewScale, usePerf.getState().set.min), ui().previewScale * usePerf.getState().mul)
    : ui().previewScale;
export async function setPerf(p: Partial<PerfSet>) {
  const set = { ...usePerf.getState().set, ...p };
  usePerf.setState({ set, ...(p.auto === false ? { mul: 1 } : {}) });
  await call('settings:set', { perf: set });
  listen();
}
/** Numbers are collected only while the readout or the panel is showing. */
export function listen() {
  const want = usePerf.getState().set.readout || shown > 0 || usePerf.getState().set.memory;
  if (want === on) return;
  on = want;
  void call(want ? 'perf:start' : 'perf:stop');
}
export const panel = (open: boolean) => {
  shown += open ? 1 : -1;
  listen();
};
export function initPerf(saved: Partial<PerfSet> | undefined, test: boolean) {
  usePerf.setState({ set: { ...DEF, ...saved } });
  if (!test || saved) listen();
  let d0 = 0,
    t0 = performance.now(),
    warned = 0;
  window.rw.on('perf', (p: any) => {
    const now = performance.now(),
      P = usePlay.getState(),
      playing = P.playing || P.srcPlaying,
      fps = playing ? (stat.drawn - d0) / ((now - t0) / 1000) : null;
    d0 = stat.drawn;
    t0 = now;
    const s: Sample = { ...p, t: Date.now(), fps, want: playing ? Math.min(60, fpsVal(seq().fps)) : null, exp: exportFps };
    usePerf.setState((q) => ({ hist: [...q.hist.slice(-119), s] }));
    if (usePerf.getState().set.memory && p.mem / p.memTotal > 0.93 && now - warned > 120000) {
      warned = now;
      views.source?.feed.release();
      views.multi?.feed.release();
      if (!playing) views.program?.feed.release();
      toast('Memory is almost full. Saved pictures were cleared to make room. Closing other apps would help.');
    }
  });
  window.rw.on('export', (d: any) => {
    if (d.fps != null) exportFps = d.fps;
    if (d.state === 'done' || d.state === 'error') exportFps = null;
  });
  let was = false,
    t1 = 0,
    n1 = 0,
    low = 0,
    since = 0,
    tried = false;
  usePlay.subscribe((p) => {
    if (p.playing === was) return;
    was = p.playing;
    const { set } = usePerf.getState();
    if (was) {
      since = t1 = performance.now();
      n1 = stat.drawn;
      low = 0;
      tried = false;
      usePerf.setState({ slow: false });
      if (set.hold && useStore.getState().jobs.some((j) => j.kind === 'vision')) void call('vision:hold', true);
    } else {
      void call('vision:hold', false);
      if (usePerf.getState().mul < 1) requestAnimationFrame(() => views.program?.refresh());
    }
  });
  setInterval(() => {
    const P = usePlay.getState(),
      q = usePerf.getState(),
      now = performance.now();
    if (!P.playing || P.rate !== 1) {
      t1 = now;
      n1 = stat.drawn;
      return;
    }
    if (now - since < 1200) {
      t1 = now;
      n1 = stat.drawn;
      return;
    }
    const got = (stat.drawn - n1) / ((now - t1) / 1000),
      want = Math.min(60, fpsVal(seq().fps));
    t1 = now;
    n1 = stat.drawn;
    if (got >= want * 0.87) {
      low = 0;
      return;
    }
    if (++low < 2) return;
    low = 0;
    if (q.set.auto && ui().previewScale * q.mul > q.set.min + 1e-3) {
      usePerf.setState({ mul: q.mul / 2 });
      return;
    }
    if (!q.slow) usePerf.setState({ slow: true });
    if (q.set.proxies && !tried) {
      tried = true;
      for (const m of heavy(proj(), seq(), playhead())) void makeProxy(m, true);
    }
  }, 700);
}
/** Clips under the playhead that are hard to decode and have no stand-in. */
export function heavy(p: Project, s: Sequence, f: number) {
  const st = useStore.getState().status,
    seen = new Set<ID>();
  return needs(p, s, f)
    .filter(
      (d) =>
        !d.file &&
        d.media.kind === 'video' &&
        d.media.path &&
        !(st[d.media.id]?.proxy && ui().useProxies) &&
        (needsRaw(d.media) || d.media.width * d.media.height > 2.3e6 || fpsVal(d.media.fps) > 50) &&
        !seen.has(d.media.id) &&
        !!seen.add(d.media.id),
    )
    .map((d) => d.media);
}
const med = (a: number[]) => [...a].sort((x, y) => x - y)[a.length >> 1] || 0;
/** Draw the current frame with and without each part, and time how fast each clip can be read. */
export async function analyze(): Promise<Finding[]> {
  const v = views.program,
    p = proj(),
    s = seq(),
    f = playhead(),
    F = fpsVal(s.fps),
    budget = 1000 / Math.min(60, F),
    out: Finding[] = [];
  if (!v || usePerf.getState().busy) return [];
  usePerf.setState({ busy: true, finding: null });
  try {
    const hw = await computer(),
      W = Math.max(2, Math.round(s.width * ui().previewScale)),
      H = Math.max(2, Math.round(s.height * ui().previewScale));
    if (hw.software)
      out.push({
        title: 'The graphics chip is not being used',
        detail: `Pictures are being drawn by the processor (${hw.gpu || 'software drawing'}). Installing the latest graphics driver from AMD, Intel or NVIDIA usually fixes this.`,
        bad: true,
      });
    const get = await v.feed.exact(p, s, f, v.opts()),
      px = new Float32Array(4),
      gl = v.comp.gl,
      time = (q: Sequence) => {
        const l: number[] = [];
        for (let i = 0; i < 5; i++) {
          const t = performance.now(),
            r = v.comp.sequence(p, q, f, W, H, get);
          gl.bindFramebuffer(gl.FRAMEBUFFER, r.fbo);
          gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, px);
          l.push(performance.now() - t);
          v.comp.release(r);
        }
        return med(l.slice(1));
      },
      full = time(s),
      without = (id: ID, ch: (c: Clip) => Clip | null) => ({
        ...s,
        tracks: s.tracks.map((t) => ({
          ...t,
          clips: t.clips.flatMap((c) => {
            if (c.id !== id) return [c];
            const z = ch(c);
            return z ? [z] : [];
          }),
        })),
      });
    const cl: Clip[] = visTracks(s).flatMap((t) => {
      const q = viewAt(t, f);
      return !q ? [] : q.kind === 'clip' ? [q.l.clip] : ([q.a?.clip, q.b?.clip].filter(Boolean) as Clip[]);
    });
    for (const c of cl) {
      const name = c.text?.text.split('\n')[0].slice(0, 40) || c.name;
      for (const e of c.effects)
        if (e.enabled && EFFECT[e.type]) {
          const d = full - time(without(c.id, (x) => ({ ...x, effects: x.effects.filter((y) => y.id !== e.id) })));
          if (d > budget * 0.12)
            out.push({
              title: `${EFFECT[e.type].name} on ${name}`,
              ms: d,
              detail: 'This effect takes a large share of the time for each frame.',
              fix: {
                label: 'Turn the effect off',
                run: () =>
                  patchClips(
                    'Turn off effect',
                    [c.id],
                    (q) => {
                      const z = q.effects.find((y) => y.id === e.id);
                      if (z) z.enabled = false;
                    },
                    false,
                  ),
              },
            });
        }
      if (c.grade?.enabled) {
        const d = full - time(without(c.id, (x) => ({ ...x, grade: null })));
        if (d > budget * 0.15)
          out.push({
            title: `Color grade on ${name}`,
            ms: d,
            detail: 'Color selections and LUTs add to the work for each frame.',
          });
      }
      if (c.masks.some((m) => m.enabled)) {
        const d = full - time(without(c.id, (x) => ({ ...x, masks: [] })));
        if (d > budget * 0.15)
          out.push({ title: `Masks on ${name}`, ms: d, detail: 'Masks that move are drawn again for every frame.' });
      }
    }
    const st = useStore.getState().status,
      seen = new Set<ID>();
    let slowRead = 0;
    for (const c of cl) {
      const m = c.mediaId ? p.media[c.mediaId] : null;
      if (!m || m.kind !== 'video' || m.sequenceId || seen.has(m.id) || st[m.id]?.offline) continue;
      seen.add(m.id);
      const only: Sequence = {
          ...s,
          tracks: s.tracks.map((t) => ({
            ...t,
            transitions: [],
            clips: t.clips
              .filter((x) => x.id === c.id)
              .map((x) => ({ ...x, masks: [], effects: [], matte: undefined, erase: undefined })),
          })),
        },
        fd = new Feeder(4);
      try {
        const end = Math.min(O.end(c) - 1, f + 24);
        await fd.exact(p, only, Math.min(f, end), v.opts());
        const t = performance.now(),
          n = Math.max(1, end - f);
        for (let i = 1; i <= n; i++) await fd.exact(p, only, f + i, v.opts());
        const ms = (performance.now() - t) / n;
        if (ms > budget * 0.8) {
          slowRead = Math.max(slowRead, ms);
          const why = needsRaw(m)
            ? m.bitDepth > 8
              ? '10-bit footage has to be decoded by the processor.'
              : 'This format has to be decoded by the processor.'
            : m.width * m.height > 2.3e6
              ? `It is ${m.width} × ${m.height}, which is a lot to decode.`
              : 'It takes longer to decode than there is time for.';
          out.push({
            title: `Reading ${m.name}`,
            ms,
            detail: st[m.id]?.proxy
              ? `${why} It has a proxy, but proxies are turned off.`
              : `${why} A proxy is a smaller stand-in for editing. Exports still use the original.`,
            bad: true,
            fix: st[m.id]?.proxy
              ? {
                  label: 'Turn on proxies',
                  run: () => {
                    setUI({ useProxies: true });
                    void call('settings:set', { useProxies: true });
                  },
                }
              : {
                  label: 'Make a proxy',
                  run: () => {
                    void makeProxy(m);
                    toast('Making a proxy. Playback switches to it when it is ready.');
                  },
                },
          });
        }
      } finally {
        fd.release();
      }
    }
    out.sort((a, b) => (b.ms || 1e9) - (a.ms || 1e9));
    if (full > budget * 0.8)
      out.push({
        title: 'Drawing the picture',
        ms: full,
        detail: `All the layers together take ${full.toFixed(0)} ms for each frame. At ${+F.toFixed(2)} fps there are ${budget.toFixed(0)} ms.`,
        bad: true,
        fix: { label: 'Render this section', run: () => void renderPreviews('heavy') },
      });
    const jobs = useStore.getState().jobs.filter((j) => j.state === 'run');
    if (jobs.length)
      out.push({
        title: 'Background work is running',
        detail: `${jobs[0].label}${jobs.length > 1 ? ` and ${jobs.length - 1} more` : ''}. Playback is smoother when it finishes.`,
      });
    const h = usePerf.getState().hist.at(-1);
    if (h && h.mem / h.memTotal > 0.9)
      out.push({
        title: 'Memory is almost full',
        detail: 'Closing other apps, especially browsers, gives the editor more room.',
        bad: true,
      });
    if (h?.free != null && h.free < 5e9)
      out.push({
        title: 'The cache drive is almost full',
        detail: `${(h.free / 1e9).toFixed(1)} GB is left. Clear the media cache in Preferences or move it to another drive.`,
        bad: true,
      });
    if (!out.length)
      out.push({
        title: 'Nothing is slowing this frame down',
        detail: `It takes ${full.toFixed(0)} ms to draw, and there are ${budget.toFixed(0)} ms for each frame.`,
      });
    usePerf.setState({ finding: out, at: f });
    return out;
  } finally {
    usePerf.setState({ busy: false });
    v.refresh();
  }
}
void Compositor;
