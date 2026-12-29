import type { Clip, CurvePts, ID, Media, Sequence } from './types';
import * as O from './ops';
import { edit, editSeq, patchMedia, playhead, proj, seq, setSel, toast, ui, useStore } from './store';
import { clamp, ev, fpsVal, sourceSpan, sourceTime, speedIntegral, isAnim, uid } from './time';
import { defGrade, newClip, newSequence } from './factory';
import { call, jobDrop, jobSet } from '../media/library';
import { player } from '../render/engine';
import { Compositor } from '../render/compositor';
import { Feeder } from '../render/feeder';
import { sceneScores } from './reframe';
const F = () => fpsVal(seq().fps);
const dirty = () => useStore.setState({ dirty: true });
/** Timeline frame where a clip shows source time t (constant or ramped speed). */
export function toTimeline(c: Clip, t: number, fps: number): number {
  const x = (t - c.srcIn) * fps;
  if (c.reverse) {
    const s = speedIntegral(c.speed, c.dur);
    return c.start + inv(c, s - x);
  }
  return c.start + inv(c, x);
}
const inv = (c: Clip, x: number) => {
  if (!isAnim(c.speed)) return x / (c.speed || 1);
  let lo = 0,
    hi = c.dur;
  for (let i = 0; i < 24; i++) {
    const m = (lo + hi) / 2;
    speedIntegral(c.speed, m) < x ? (lo = m) : (hi = m);
  }
  return lo;
};
// ---- shots -----------------------------------------------------------------
export async function findShots(id: ID): Promise<{ scores: [number, number][] }> {
  const c = O.find(seq(), id)!.clip,
    m = proj().media[c.mediaId!];
  return { scores: await sceneScores(m) };
}
/** Timeline frames of the cuts inside a clip. Nearby peaks collapse to the strongest one. */
export function shotCuts(c: Clip, sc: [number, number][], th: number, minLen: number, fps: number): number[] {
  const a = c.srcIn,
    b = c.srcIn + sourceSpan(c, fps),
    l = sc.filter((q) => q[1] >= th && q[0] > a + 0.02 && q[0] < b - 0.02),
    out: [number, number][] = [];
  for (const q of l) {
    const p = out[out.length - 1];
    if (p && q[0] - p[0] < minLen) {
      if (q[1] > p[1]) out[out.length - 1] = q;
    } else out.push(q);
  }
  return [...new Set(out.map((q) => Math.round(toTimeline(c, q[0], fps))))]
    .filter((f) => f > c.start && f < O.end(c))
    .sort((x, y) => x - y);
}
export function applyShots(id: ID, cuts: number[], how: 'split' | 'markers') {
  const c = O.find(seq(), id)?.clip;
  if (!c || !cuts.length) return;
  editSeq(how === 'split' ? 'Split into shots' : 'Mark shots', (s) => {
    if (how === 'markers') {
      for (const f of cuts)
        if (!s.markers.some((m) => m.t === f))
          s.markers.push({ id: uid(), t: f, dur: 0, name: '', color: '#5a8fd6', note: 'shot' });
      s.markers.sort((a, b) => a.t - b.t);
      return;
    }
    const ids = O.linked(s, [id]);
    for (const f of [...cuts].sort((a, b) => b - a)) O.split(s, f, ids);
  });
  toast(how === 'split' ? `Split into ${cuts.length + 1} shots` : `Added ${cuts.length} markers`, 'ok');
}
// ---- beats -----------------------------------------------------------------
export async function findBeatsFor(mid: ID) {
  const m = proj().media[mid],
    pcm = useStore.getState().status[mid]?.pcm;
  if (!pcm) return toast('The sound for this clip is still being prepared');
  const j = uid();
  jobSet({ id: j, kind: 'beats', label: `Finding the beat in ${m.name}`, state: 'run', progress: 0, mediaId: mid });
  try {
    const r = await player.call('beats', { path: pcm, dur: m.duration }, { prog: (p) => jobSet({ id: j, progress: p }) });
    if (r.t.length < 4) toast('No steady beat was found in this sound');
    else {
      patchMedia(mid, { beats: { t: r.t.map((x: number) => +x.toFixed(3)), bpm: +r.bpm.toFixed(1) } });
      dirty();
      toast(`Found ${r.t.length} beats at ${Math.round(r.bpm)} BPM. Edits now snap to them.`, 'ok');
    }
  } catch (e: any) {
    toast(`Beat detection failed: ${e.message}`, 'error');
  }
  jobDrop(j);
}
/** For syncopated music, where on-beat and off-beat are easy to confuse. */
export function shiftBeats(mid: ID) {
  edit('Shift beats', (p) => {
    const b = p.media[mid].beats;
    if (b) {
      const h = 30 / b.bpm;
      b.t = b.t.map((t) => +(t + h).toFixed(3));
      if (b.t[0] - 2 * h >= 0) b.t.unshift(+(b.t[0] - 2 * h).toFixed(3));
    }
  });
}
export function beatFrames(s: Sequence): number[] {
  const fps = fpsVal(s.fps),
    o: number[] = [],
    p = proj();
  for (const t of s.tracks)
    if (t.kind === 'audio' && !t.muted)
      for (const c of t.clips) {
        const b = c.mediaId && p.media[c.mediaId]?.beats;
        if (b && c.enabled) {
          const e = c.srcIn + sourceSpan(c, fps);
          for (const x of b.t) if (x >= c.srcIn && x <= e) o.push(Math.round(toTimeline(c, x, fps)));
        }
      }
  return o.sort((a, b) => a - b);
}
/** Lay the selected clips end to end so that every cut lands on a beat. */
export function cutToBeat(every: number) {
  const s0 = seq(),
    beats = beatFrames(s0),
    sel = s0.tracks
      .filter((t) => t.kind === 'video' && !t.locked)
      .flatMap((t) => t.clips.filter((c) => ui().sel.includes(c.id)))
      .sort((a, b) => a.start - b.start);
  if (!beats.length) return toast('Find the beat of a music clip first', 'error');
  if (sel.length < 2) return toast('Select the video clips to arrange first');
  const from = beats.filter((b) => b >= sel[0].start - 2);
  let n = 0,
    out: ID[] = [];
  editSeq('Cut to the beat', (s, p) => {
    const fps = fpsVal(s.fps),
      tid = O.find(s, sel[0].id)!.track.id,
      moved: { v: Clip; a: Clip[] }[] = [];
    for (const c of sel) {
      const v = O.find(s, c.id)!,
        link = [...O.linked(s, [c.id])]
          .filter((i) => i !== c.id)
          .map((i) => O.find(s, i)!)
          .filter((x) => x.track.kind === 'audio' && !x.track.locked);
      moved.push({ v: v.clip, a: link.map((x) => x.clip) });
      for (const x of [v, ...link]) x.track.clips = x.track.clips.filter((q) => q !== x.clip && q.id !== x.clip.id);
    }
    let at = from[0] ?? sel[0].start,
      i = 0;
    for (const { v, a } of moved) {
      const b = from[i + every];
      if (b == null) {
        v.start = at;
      }
      const want = b == null ? v.dur : b - at,
        len = Math.min(want, O.maxDur(p, v, fps));
      for (const c of [v, ...a]) {
        c.start = at;
        O.trimTail(c, c.dur - len, fps);
      }
      if (len === want && b != null) n++;
      at = v.start + v.dur;
      let k = i;
      while (k < from.length && from[k] < at) k++;
      i = b == null ? from.length : k;
      const t = s.tracks.find((q) => q.id === tid)!;
      O.carve(t, v.start, O.end(v), fps);
      t.clips.push(v);
      O.sortTrack(t);
      const at0 = s.tracks.filter((q) => q.kind === 'audio' && !q.locked);
      a.forEach((c, z) => {
        const q = at0.find((w) => O.overlapFree(w, c.start, O.end(c))) || at0[z];
        if (q) {
          O.carve(q, c.start, O.end(c), fps);
          q.clips.push(c);
          O.sortTrack(q);
        }
      });
      out.push(v.id);
    }
    O.healLinks(s);
    O.tidy(s);
  });
  setSel(out);
  toast(`Lined up ${n} cuts with the beat`, 'ok');
}
// ---- speakers ----------------------------------------------------------------
export async function findSpeakers(mids: ID[], count = 0) {
  for (const mid of mids) {
    const m = proj().media[mid],
      pcm = useStore.getState().status[mid]?.pcm;
    if (!pcm) {
      toast(`The sound for ${m?.name} is still being prepared`);
      continue;
    }
    const j = uid();
    jobSet({ id: j, kind: 'asr', label: `Telling voices apart in ${m.name}`, state: 'run', progress: 0, mediaId: mid });
    try {
      const r = await call('speech:speakers', { id: j, pcm, count });
      patchMedia(mid, {
        speakers: {
          segs: r.segs.map((s: number[]) => [+s[0].toFixed(2), +s[1].toFixed(2), s[2]]) as any,
          names: Array.from({ length: r.count }, (_, i) => m.speakers?.names[i] || `Speaker ${i + 1}`),
        },
      });
      dirty();
      toast(
        r.count ? `Found ${r.count} speaker${r.count > 1 ? 's' : ''} in ${m.name}` : `No speech was found in ${m.name}`,
        'ok',
      );
    } catch (e: any) {
      toast(`Speaker detection failed: ${e.message}`, 'error');
    }
    jobDrop(j);
  }
}
/** Speaker index for a stretch of source time: whoever talks the most in it, else the nearest voice. */
export function speakerAt(m: Media | undefined, a: number, b: number): number {
  const s = m?.speakers?.segs;
  if (!s?.length) return -1;
  const w = new Map<number, number>();
  let near = -1,
    nd = 1.5;
  for (const [x, y, k] of s) {
    const o = Math.min(b, y) - Math.max(a, x);
    if (o > 0) w.set(k, (w.get(k) || 0) + o);
    else if (-o < nd) {
      nd = -o;
      near = k;
    }
  }
  let best = near,
    bv = 0;
  for (const [k, v] of w)
    if (v > bv) {
      bv = v;
      best = k;
    }
  return best;
}
/** Multicam: the clip under the playhead, its reference sound and the voices in it. */
export function multicamInfo() {
  const s = seq(),
    f = playhead(),
    p = proj(),
    sel = ui().sel;
  const hits = s.tracks
      .filter((t) => t.kind === 'video' && !t.locked)
      .flatMap((t) => t.clips.filter((c) => c.mediaId && p.media[c.mediaId]?.kind === 'multicam')),
    c = hits.find((c) => sel.includes(c.id)) || hits.find((c) => f >= c.start && f < O.end(c));
  if (!c) return null;
  const m = p.media[c.mediaId!],
    q = p.sequences[m.sequenceId!];
  const audio = q.tracks.filter((t) => t.kind === 'audio').map((t) => t.clips[0]);
  return { c, m, q, audio, angles: m.angles || [], all: hits.filter((x) => x.mediaId === c.mediaId) };
}
/** Cut a multicam clip so the picture shows whoever is speaking. */
export function switchBySpeaker(map: Record<number, number>, ref: number, minShot: number, lead = 0.15) {
  const x = multicamInfo();
  if (!x) return;
  const a = x.audio[ref],
    md = a && proj().media[a.mediaId!];
  if (!md?.speakers) return toast('Find the speakers first', 'error');
  const qf = fpsVal(x.q.fps),
    fps = F(),
    off = a.start / qf - a.srcIn;
  const segs = md.speakers.segs
      .map(([p, q, k]) => ({ a: p + off, b: q + off, g: map[k] ?? -1 }))
      .filter((q) => q.g >= 0)
      .sort((p, q) => p.a - q.a),
    plan: { t: number; g: number }[] = [];
  for (const q of segs) {
    const l = plan[plan.length - 1];
    if (l && l.g === q.g) continue;
    if (q.b - q.a < 0.6 && l) continue;
    const t = Math.max(0, q.a - lead);
    if (l && t - l.t < minShot) {
      if (q.b - q.a < minShot) continue;
      if (plan.length > 1 && plan[plan.length - 2].g === q.g) {
        plan.pop();
        continue;
      }
      l.g = q.g;
      continue;
    }
    plan.push({ t, g: q.g });
  }
  const ids = new Set(x.all.map((c) => c.id));
  let n = 0;
  editSeq('Switch angles by speaker', (s) => {
    const work = s.tracks.flatMap((t) => (t.locked || t.kind !== 'video' ? [] : t.clips.filter((c) => ids.has(c.id))));
    for (const c of work) {
      const at = (t: number) => plan.reduce((g, q) => (q.t <= t + 1e-6 ? q.g : g), plan[0]?.g ?? 0),
        c0 = { ...c },
        cuts = plan.map((q) => Math.round(toTimeline(c0, q.t, fps))).filter((f) => f > c0.start && f < O.end(c0));
      c.angle = at(c0.srcIn);
      const parts: Clip[] = [c];
      for (const f of [...new Set(cuts)].sort((p, q) => p - q)) {
        const cur = parts[parts.length - 1],
          tk = O.find(s, cur.id)!.track,
          r = O.splitTrack(tk, f, fps, new Set([cur.id]));
        if (r) {
          r.angle = at(sourceTime(r, 0, fps) + 0.02);
          if (r.linkId) delete r.linkId;
          parts.push(r);
          n++;
        }
      }
    }
  });
  toast(n ? `Made ${n} angle cuts` : 'One angle fits the whole clip', 'ok');
}
// ---- matching shots ------------------------------------------------------------
let mc: Compositor | null = null;
/** Pixels of a clip on its own, with or without its grade, from three points in it. */
async function samplePixels(c: Clip, graded: boolean): Promise<Uint8Array> {
  const p = proj(),
    s0 = seq(),
    m = p.media[c.mediaId!],
    s = { ...newSequence('m', 256, 144, s0.fps, 1, 0), hdr: s0.hdr },
    k: Clip = {
      ...newClip('media', 0, c.dur),
      mediaId: c.mediaId,
      srcIn: c.srcIn,
      speed: c.speed,
      reverse: c.reverse,
      fit: 'stretch',
      grade: graded ? c.grade : null,
      angle: c.angle,
    };
  s.tracks[0].clips = [k];
  mc ??= new Compositor(new OffscreenCanvas(8, 8));
  const feed = new Feeder(),
    out: Uint8Array[] = [];
  try {
    for (const u of [0.15, 0.5, 0.85]) {
      const f = Math.floor(c.dur * u),
        get = await feed.exact(p, s, f, { status: useStore.getState().status, proxies: true, full: false, maxH: 360 }),
        r = mc.sequence(p, s, f, 256, 144, get);
      out.push(mc.read(r, 256, 144));
      mc.release(r);
    }
  } finally {
    feed.release();
  }
  void m;
  const o = new Uint8Array(out.reduce((n, x) => n + x.length, 0));
  let i = 0;
  for (const x of out) {
    o.set(x, i);
    i += x.length;
  }
  return o;
}
/** Curves that give one picture the tonal and color balance of another. */
export function matchCurves(src: Uint8Array, ref: Uint8Array, strength = 1): { r: CurvePts; g: CurvePts; b: CurvePts } {
  const cdf = (d: Uint8Array, ch: number) => {
      const h = new Float64Array(256);
      for (let i = ch; i < d.length; i += 4) h[d[i]]++;
      let s = 0;
      const n = d.length / 4;
      for (let i = 0; i < 256; i++) h[i] = s += h[i] / n;
      return h;
    },
    q = (h: Float64Array, u: number) => {
      let i = 0;
      while (i < 255 && h[i] < u) i++;
      const a = i ? h[i - 1] : 0;
      return (i - 0.5 + (u - a) / Math.max(1e-6, h[i] - a)) / 255;
    };
  const one = (ch: number): CurvePts => {
    const a = cdf(src, ch),
      b = cdf(ref, ch),
      P: CurvePts = [];
    for (const u of [0.02, 0.12, 0.3, 0.5, 0.7, 0.88, 0.98]) {
      const x = clamp(q(a, u), 0, 1),
        y0 = clamp(q(b, u), 0, 1),
        y = x + clamp(y0 - x, -0.35, 0.35) * strength,
        l = P[P.length - 1];
      if (l && x - l[0] < 0.045) continue;
      P.push([x, l ? Math.max(y, l[1] + 0.002) : y]);
    }
    const f = P[0],
      e = P[P.length - 1];
    if (f[0] > 0.02) P.unshift([0, clamp(f[1] - f[0], 0, f[1])]);
    if (e[0] < 0.98) P.push([1, clamp(e[1] + (1 - e[0]), e[1], 1)]);
    return P.map(([x, y]) => [+x.toFixed(4), +clamp(y, 0, 1).toFixed(4)]);
  };
  return { r: one(0), g: one(1), b: one(2) };
}
export async function matchShots(ids: ID[], refId: ID, strength = 1) {
  const s = seq(),
    ref = O.find(s, refId)?.clip,
    l = ids
      .filter((i) => i !== refId)
      .map((i) => O.find(s, i))
      .filter((f) => f && f.track.kind === 'video' && f.clip.type === 'media' && !f.track.locked)
      .map((f) => f!.clip);
  if (!ref || ref.type !== 'media') return toast('Choose a video clip as the reference', 'error');
  if (!l.length) return toast('Select the clips to change, not the reference itself');
  const j = uid();
  jobSet({ id: j, kind: 'match', label: 'Matching color', state: 'run', progress: 0 });
  try {
    const R = await samplePixels(ref, true),
      res = new Map<ID, ReturnType<typeof matchCurves>>();
    for (const c of l) {
      res.set(c.id, matchCurves(await samplePixels(c, false), R, strength));
      jobSet({ id: j, progress: res.size / l.length });
    }
    editSeq('Match color', (q) => {
      for (const [id, k] of res) {
        const c = O.find(q, id)?.clip;
        if (c) {
          const g = defGrade();
          c.grade = { ...g, curves: { ...g.curves, ...k } };
        }
      }
    });
    toast(`Matched ${res.size} clip${res.size > 1 ? 's' : ''} to ${ref.name}`, 'ok');
  } catch (e: any) {
    toast(`Could not match: ${e.message}`, 'error');
  }
  jobDrop(j);
}
// ---- person cut-out --------------------------------------------------------------
export async function makeMatte(id: ID, quality: 'fast' | 'fine') {
  const f = O.find(seq(), id),
    m = f && proj().media[f.clip.mediaId!];
  if (!f || !m?.path || m.kind !== 'video') return toast('Choose a video clip first');
  const c = f.clip,
    span = sourceSpan(c, F()),
    a = Math.max(0, Math.floor((c.srcIn - 0.5) * 10) / 10),
    dur = Math.min(m.duration - a, Math.ceil((c.srcIn + span + 0.5 - a) * 10) / 10),
    j = uid();
  jobSet({ id: j, kind: 'vision', label: `Cutting out the person in ${m.name}`, state: 'run', progress: 0, mediaId: m.id });
  try {
    const path = await call('vision:matte', {
      id: j,
      file: m.path,
      w: m.width,
      h: m.height,
      a,
      dur,
      fps: m.fps,
      height: quality === 'fine' ? 1080 : 540,
      inner: quality === 'fine' ? 640 : 448,
    });
    edit('Cut out person', (p) => {
      const q = p.media[m.id];
      q.mattes = [
        { a, b: a + dur, path },
        ...(q.mattes || []).filter((x) => x.path !== path && !(x.a >= a - 0.01 && x.b <= a + dur + 0.01)),
      ];
      const k = O.find(p.sequences[p.active], id)?.clip;
      if (k)
        k.matte = {
          on: true,
          mode: k.matte?.mode || 'remove',
          blur: k.matte?.blur ?? 40,
          edge: k.matte?.edge ?? 0,
          feather: k.matte?.feather ?? 60,
        };
    });
    toast('Background removed', 'ok');
  } catch (e: any) {
    if (!/Cancelled/.test(e.message)) toast(`Background removal failed: ${e.message}`, 'error');
  }
  jobDrop(j);
}
void call;
void ev;
void edit;
