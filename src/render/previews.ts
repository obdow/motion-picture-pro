import type { Clip, Media, Project, Sequence } from '../core/types';
import { create } from 'zustand';
import { proj, seq, setUI, toast, ui, usePlay, useStore } from '../core/store';
import { fpsVal, isAnim, uid } from '../core/time';
import { seqDuration } from '../core/factory';
import { call, jobDrop, jobSet } from '../media/library';
import { needsRaw, WebReader, isHdr } from '../media/readers';
import { transRange } from './plan';
import { EFFECT } from './effects';
/** 53-bit string hash; two seeds make accidental matches practically impossible. */
function h53(s: string, seed: number): string {
  let a = 0xdeadbeef ^ seed,
    b = 0x41c6ce57 ^ seed;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    a = Math.imul(a ^ c, 2654435761);
    b = Math.imul(b ^ c, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
}
const memoA = new WeakMap<object, string>(),
  memoB = new WeakMap<object, string>();
const js = (o: object, f?: (o: any) => any): string => {
  const memo = f ? memoB : memoA;
  let s = memo.get(o);
  if (!s) {
    s = JSON.stringify(f ? f(o) : o);
    memo.set(o, s);
  }
  return s;
};
const mkey = (p: Project, m: Media, d: number): string =>
  m.sequenceId
    ? seqKey(p, p.sequences[m.sequenceId], d + 1)
    : `${m.path}|${m.mtime}|${m.inputTransform}|${m.inputLut}|${m.mattes?.map((x) => x.path).join() || ''}`;
const seqKey = (p: Project, s: Sequence | undefined, d: number): string => {
  if (!s || d > 8) return '';
  let k = `${s.width}x${s.height}@${s.fps.num}/${s.fps.den}`;
  for (const t of s.tracks)
    if (t.kind !== 'audio' && !t.muted) {
      for (const c of t.clips) k += js(c) + (c.mediaId ? mkey(p, p.media[c.mediaId], d) : '');
      k += js(t.transitions) + (t.caption ? js(t.caption) : '');
    }
  return h53(k, d);
};
export interface Chunk {
  a: number;
  b: number;
  key: string;
  heavy: boolean;
  empty: boolean;
}
export const HEIGHT = 720;
const chunkLen = (s: Sequence) => Math.max(24, Math.round(fpsVal(s.fps) * 4));
function weight(p: Project, c: Clip, d = 0): number {
  if (!c.enabled) return 0;
  let w = c.type === 'adjustment' ? 0.6 : c.type === 'media' ? 1 : 0.4;
  const m = c.mediaId ? p.media[c.mediaId] : null;
  if (m) {
    if (m.sequenceId) {
      const s = p.sequences[m.sequenceId];
      if (s && d < 5)
        w += s.tracks
          .filter((t) => t.kind === 'video' && !t.muted)
          .reduce((a, t) => a + Math.max(0, ...t.clips.map((x) => weight(p, x, d + 1))), 0);
    } else if (m.kind === 'video') {
      const st = useStore.getState().status[m.id];
      if (!(st?.proxy && ui().useProxies)) {
        if (needsRaw(m)) w += 3;
        else if (m.width * m.height > 5e6) w += 1.5;
        if (m.fps.num / m.fps.den > 50) w += 0.5;
      }
    }
  }
  for (const e of c.effects) if (e.enabled) w += 0.35 * (EFFECT[e.type]?.passes.length || 2);
  if (c.grade?.enabled) w += 0.4;
  if (c.masks.some((x) => x.enabled)) w += 0.5;
  if (c.matte?.on) w += c.matte.mode === 'blur' ? 2.2 : 1.2;
  if (c.tf.motionBlur) w += 0.6;
  if (c.reverse) w += 1.5;
  if (isAnim(c.speed) || Number(c.speed) > 1.5) w += 0.8;
  return w;
}
/** Split the timeline into fixed sections, each named by everything that affects its picture. */
export function chunks(p: Project, s: Sequence): Chunk[] {
  const N = chunkLen(s),
    end = seqDuration(s),
    out: Chunk[] = [];
  for (let a = 0; a < end; a += N) {
    const b = Math.min(end, a + N);
    let k = `${s.width}x${s.height}|${s.fps.num}/${s.fps.den}|${s.bg}|${!!s.hdr}|${b - a}|3`,
      w = 0,
      any = false;
    for (const t of s.tracks) {
      if (t.kind === 'audio' || t.muted) continue;
      let mx = 0;
      const near = new Set<string>(),
        xs = t.transitions.filter((x) => {
          const r = transRange(t, x);
          if (!r || r[0] >= b || r[1] <= a) return false;
          if (x.left) near.add(x.left);
          if (x.right) near.add(x.right);
          return true;
        });
      k += '#';
      for (const c of t.clips) {
        if (!near.has(c.id) && (c.start >= b || c.start + c.dur <= a)) continue;
        any = true;
        const m = c.mediaId ? p.media[c.mediaId] : null;
        k += `${c.start - a}${js(c, ({ start, linkId, label, name, audio, ...r }) => r)}${m ? mkey(p, m, 0) : ''}${c.grade?.lut || ''}`;
        if (t.kind === 'video') mx = Math.max(mx, weight(p, c));
        else mx = 0.4;
      }
      for (const x of xs) {
        k += js(x);
        mx = mx * 2 + 0.5;
      }
      if (t.caption) k += js(t.caption);
      w += mx;
    }
    out.push({ a, b, key: h53(k, 1) + h53(k, 2), heavy: w >= 3.2, empty: !any });
  }
  return out;
}
export const usePv = create<{ dir: string; have: Set<string>; list: Chunk[]; seqId: string; job: string | null; auto: boolean }>(
  () => ({ dir: '', have: new Set(), list: [], seqId: '', job: null, auto: false }),
);
const file = (k: string) => {
  const d = usePv.getState().dir;
  return `${d}${d.includes('\\') ? '\\' : '/'}pv_${k}.mp4`;
};
let t: any = 0;
const recompute = () => {
  if (useStore.getState().base) return;
  const s = seq();
  if (s) usePv.setState({ list: chunks(proj(), s), seqId: s.id });
};
const queue = () => {
  clearTimeout(t);
  t = setTimeout(recompute, 250);
};
let idle: any = 0;
export async function initPreviews(auto: boolean) {
  const r = await call('pv:list');
  usePv.setState({ dir: r.dir, have: new Set(r.list), auto });
  let p: any = null,
    st: any = null;
  useStore.subscribe((s) => {
    if (s.project !== p || s.status !== st) {
      p = s.project;
      st = s.status;
      queue();
      bump();
    }
  });
  usePlay.subscribe((a, b) => {
    if (a.playing !== b.playing || a.srcPlaying !== b.srcPlaying) {
      const j = usePv.getState().job;
      if (j) void call('export:msg', j, { hold: a.playing || a.srcPlaying });
    }
    if (a.frame !== b.frame) bump();
  });
  queue();
  bump();
  window.rw.on('export', (d) => {
    const j = usePv.getState().job;
    if (d.id !== j) return;
    if (d.chunk) {
      const k = /pv_(\w+)\.mp4/.exec(d.chunk)![1];
      usePv.setState((s) => ({ have: new Set(s.have).add(k) }));
    }
    if (d.state === 'run') jobSet({ id: j!, progress: d.progress, state: 'run' });
    if (d.state === 'done' || d.state === 'error') {
      usePv.setState({ job: null });
      jobDrop(j!);
      if (d.state === 'error' && d.error !== 'Cancelled') toast(`Preview rendering stopped: ${d.error}`, 'error');
      else if (d.state === 'done' && !quiet) toast('Previews are ready. Green sections now play from files.', 'ok');
      bump();
    }
  });
}
/** After a few quiet seconds, prepare heavy sections on its own when that option is on. */
const bump = () => {
  clearTimeout(idle);
  if (usePv.getState().auto)
    idle = setTimeout(() => {
      const s = useStore.getState();
      if (
        !usePlay.getState().playing &&
        !usePlay.getState().srcPlaying &&
        !usePv.getState().job &&
        !s.jobs.some((j) => j.state === 'run') &&
        !s.base
      )
        void renderPreviews('heavy', true);
    }, 6000);
};
export const setAuto = (v: boolean) => {
  usePv.setState({ auto: v });
  void call('settings:set', { autoPreviews: v });
  bump();
};
let quiet = false;
export async function renderPreviews(what: 'heavy' | 'all' | 'range', silent = false) {
  recompute();
  const { list, have, job } = usePv.getState(),
    s = seq();
  if (job) {
    if (!silent) toast('Previews are already rendering');
    return;
  }
  const st = useStore.getState();
  const w = list.filter(
    (c) =>
      !c.empty &&
      !have.has(c.key) &&
      (what === 'all' || (what === 'range' ? c.b > (s.markIn ?? 0) && c.a < (s.markOut ?? 1e9) : c.heavy)),
  );
  if (!w.length) {
    if (!silent)
      toast(
        what === 'heavy'
          ? 'Nothing here needs rendering. Use Render whole timeline to do it anyway.'
          : 'These sections are already rendered',
        'ok',
      );
    return;
  }
  const f = usePlay.getState().frame;
  w.sort((a, b) => Math.abs(a.a - f) - Math.abs(b.a - f));
  const id = uid();
  quiet = silent;
  usePv.setState({ job: id });
  jobSet({
    id,
    kind: 'preview',
    label: `Rendering previews (${w.length} section${w.length > 1 ? 's' : ''})`,
    state: 'run',
    progress: 0,
  });
  const seen = new Set<string>();
  try {
    await call('export:start', id, {
      kind: 'preview',
      project: st.project,
      seqId: s.id,
      status: st.status,
      height: HEIGHT,
      proxies: ui().useProxies,
      chunks: w.filter((c) => !seen.has(c.key) && seen.add(c.key)).map((c) => ({ a: c.a, b: c.b, file: file(c.key) })),
    });
  } catch (e: any) {
    usePv.setState({ job: null });
    jobDrop(id);
    toast(e.message, 'error');
  }
}
export async function clearPreviews() {
  readers.forEach((r) => r.dispose());
  readers.clear();
  usePv.setState({ have: new Set() });
  await call('pv:clear');
  toast('Rendered previews deleted', 'ok');
}
const readers = new Map<string, WebReader>();
let lastUse: string[] = [];
/** Rendered frame for playback, or null when this section must be drawn live. */
export function pvFrame(s: Sequence, f: number): { frame: any; ready: boolean } | null {
  const { list, have, seqId } = usePv.getState();
  if (seqId !== s.id || !list.length || useStore.getState().base) return null;
  const N = chunkLen(s),
    i = Math.floor(f / N),
    c = list[i];
  if (!c || !have.has(c.key)) return null;
  const F = fpsVal(s.fps),
    get = (q: Chunk) => {
      let r = readers.get(q.key);
      if (!r) readers.set(q.key, (r = new WebReader(file(q.key), 0, 1 / F, 5)));
      return r;
    },
    r = get(c),
    t0 = (f - c.a) / F;
  r.want(t0);
  const n = list[i + 1];
  if (n && have.has(n.key) && n.a - f < F * 1.2) get(n).want(0);
  lastUse = [c.key, n?.key];
  for (const [k, q] of readers)
    if (!lastUse.includes(k)) {
      q.dispose();
      readers.delete(k);
    }
  if (r.error) {
    usePv.setState((z) => {
      const h = new Set(z.have);
      h.delete(c.key);
      return { have: h };
    });
    return null;
  }
  const fr = r.take(t0);
  return { frame: fr, ready: !!fr && r.settled(t0) };
}
void isHdr;
void setUI;
