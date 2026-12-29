import type { Clip, ID, Media, Param, Project, Sequence, Track, Transition } from './types';
import { clamp, fpsVal, isAnim, shiftParam, sourceSpan, speedIntegral, uid } from './time';
import { defAudio, mediaDuration, newClip, newTrack, seqDuration } from './factory';

export const allClips = (s: Sequence) => s.tracks.flatMap((t) => t.clips);
export function find(s: Sequence, id: ID | undefined): { track: Track; clip: Clip; ti: number } | null {
  if (!id) return null;
  for (let ti = 0; ti < s.tracks.length; ti++) {
    const clip = s.tracks[ti].clips.find((c) => c.id === id);
    if (clip) return { track: s.tracks[ti], clip, ti };
  }
  return null;
}
export const end = (c: Clip) => c.start + c.dur;
export const sortTrack = (t: Track) => {
  t.clips.sort((a, b) => a.start - b.start);
};
export const clipAt = (t: Track, f: number) => t.clips.find((c) => f >= c.start && f < c.start + c.dur);
export function linked(s: Sequence, ids: Iterable<ID>): Set<ID> {
  const out = new Set(ids),
    links = new Set<ID>();
  const all = allClips(s);
  for (const c of all) if (out.has(c.id) && c.linkId) links.add(c.linkId);
  for (const c of all) if (c.linkId && links.has(c.linkId)) out.add(c.id);
  return out;
}
const deep = <T>(x: T): T => JSON.parse(JSON.stringify(x));
export const cloneClip = (c: Clip): Clip => ({ ...deep(c), id: uid() });

/** Move every keyframe on a clip by d frames. */
export function shiftKeys(c: Clip, d: number) {
  if (!d) return;
  const walk = (o: any) => {
    for (const k in o) {
      if (isAnim(o[k])) o[k] = shiftParam(o[k], d);
    }
  };
  walk(c.tf);
  walk(c.audio);
  if (c.grade) walk(c.grade.primary);
  c.effects.forEach((e) => walk(e.params));
  c.masks.forEach(walk);
  for (const m of c.masks) if (m.shapes) m.shapes = m.shapes.map((x) => ({ ...x, t: x.t + d }));
  if (isAnim(c.speed)) c.speed = shiftParam(c.speed, d);
}
export function scaleKeys(c: Clip, r: number) {
  const sc = (p: Param): Param => (isAnim(p) ? { k: p.k.map((x) => ({ ...x, t: Math.round(x.t * r) })) } : p);
  const walk = (o: any) => {
    for (const k in o) if (isAnim(o[k])) o[k] = sc(o[k]);
  };
  walk(c.tf);
  walk(c.audio);
  if (c.grade) walk(c.grade.primary);
  c.effects.forEach((e) => walk(e.params));
  c.masks.forEach(walk);
  for (const m of c.masks) if (m.shapes) m.shapes = m.shapes.map((x) => ({ ...x, t: Math.round(x.t * r) }));
}
const shiftWords = (c: Clip, sec: number) => {
  if (c.words) c.words = c.words.map((w) => ({ ...w, t0: w.t0 + sec, t1: w.t1 + sec }));
};

/** Remove d frames from the head (negative extends). No bounds checks. */
export function trimHead(c: Clip, d: number, fps: number) {
  if (!d) return;
  if (!c.reverse) c.srcIn += speedIntegral(c.speed, d) / fps;
  if (c.words) {
    shiftWords(c, -d / fps);
  }
  shiftKeys(c, -d);
  c.start += d;
  c.dur -= d;
  c.audio.fadeIn = Math.min(c.audio.fadeIn, c.dur);
}
export function trimTail(c: Clip, d: number, fps: number) {
  if (!d) return;
  if (c.reverse) c.srcIn += (speedIntegral(c.speed, c.dur) - speedIntegral(c.speed, c.dur - d)) / fps;
  c.dur -= d;
  c.audio.fadeOut = Math.min(c.audio.fadeOut, c.dur);
}
/** Cut a clip at timeline frame f, returning the right-hand part. */
export function cutClip(c: Clip, f: number, fps: number): Clip | null {
  if (f <= c.start || f >= end(c)) return null;
  const r = cloneClip(c);
  trimHead(r, f - c.start, fps);
  r.audio.fadeIn = 0;
  trimTail(c, end(c) - f, fps);
  c.audio.fadeOut = 0;
  if (c.words) {
    const cut = c.dur / fps;
    c.words = c.words.filter((w) => (w.t0 + w.t1) / 2 < cut);
    r.words = r.words!.filter((w) => (w.t0 + w.t1) / 2 >= 0);
    syncCaption(c);
    syncCaption(r);
  }
  return r;
}
export function syncCaption(c: Clip) {
  if (c.type === 'caption' && c.text && c.words?.length) c.text.text = c.words.map((w) => w.w).join(' ');
}
export function splitTrack(t: Track, f: number, fps: number, only?: Set<ID>): Clip | null {
  const c = clipAt(t, f);
  if (!c || (only && !only.has(c.id))) return null;
  const r = cutClip(c, f, fps);
  if (!r) return null;
  for (const x of t.transitions) if (x.left === c.id) x.left = r.id;
  t.clips.push(r);
  sortTrack(t);
  return r;
}
/** Split at f across unlocked tracks; right halves of linked clips are relinked together. */
export function split(s: Sequence, f: number, only?: Set<ID>): ID[] {
  const map = new Map<ID, ID>(),
    out: ID[] = [];
  for (const t of s.tracks) {
    if (t.locked) continue;
    const r = splitTrack(t, f, fpsVal(s.fps), only);
    if (r) {
      out.push(r.id);
      if (r.linkId) {
        if (!map.has(r.linkId)) map.set(r.linkId, uid());
        r.linkId = map.get(r.linkId);
      }
    }
  }
  return out;
}
/** Clear [a,b) on a track, trimming or splitting whatever is there. */
export function carve(t: Track, a: number, b: number, fps: number, keep?: Set<ID>) {
  if (b <= a) return;
  const out: Clip[] = [];
  for (const c of t.clips) {
    if (keep?.has(c.id) || end(c) <= a || c.start >= b) {
      out.push(c);
      continue;
    }
    if (c.start < a && end(c) > b) {
      const r = cutClip(c, b, fps)!;
      for (const x of t.transitions) if (x.left === c.id) x.left = r.id;
      trimTail(c, end(c) - a, fps);
      r.linkId = r.linkId && r.linkId + '~';
      out.push(c, r);
    } else if (c.start < a) {
      trimTail(c, end(c) - a, fps);
      out.push(c);
    } else if (end(c) > b) {
      trimHead(c, b - c.start, fps);
      out.push(c);
    }
  }
  t.clips = out;
  sortTrack(t);
}
/** Drop transitions whose clips are gone or no longer touch, and clamp lengths. */
export function tidy(s: Sequence) {
  for (const t of s.tracks) {
    if (!t.transitions.length) continue;
    t.transitions = t.transitions.filter((x) => {
      const l = x.left && t.clips.find((c) => c.id === x.left),
        r = x.right && t.clips.find((c) => c.id === x.right);
      if ((x.left && !l) || (x.right && !r)) return false;
      if (l && r && end(l) !== r.start) return false;
      if (!l && !r) return false;
      const cap = l && r ? 2 * Math.min(l.dur, r.dur) : ((l || r) as Clip).dur;
      if (x.dur > cap) x.dur = cap;
      return x.dur >= 2;
    });
  }
}
export function insertGap(s: Sequence, at: number, len: number) {
  for (const t of s.tracks)
    if (!t.locked) {
      splitTrack(t, at, fpsVal(s.fps));
      for (const c of t.clips) if (c.start >= at) c.start += len;
    }
  for (const m of s.markers) if (m.t >= at) m.t += len;
  tidy(s);
}
/** Shorten a title, shape, adjustment layer or caption around a removed range instead of cutting it in two. */
function squeeze(c: Clip, a: number, b: number, fps: number) {
  const la = a - c.start,
    lb = b - c.start,
    d = b - a,
    fix = (o: any) => {
      for (const k in o)
        if (isAnim(o[k])) {
          const q = o[k].k.filter((x: any) => x.t <= la || x.t >= lb).map((x: any) => (x.t >= lb ? { ...x, t: x.t - d } : x));
          o[k] = q.length ? { k: q } : o[k].k[0].v;
        }
    };
  fix(c.tf);
  c.effects.forEach((e) => fix(e.params));
  c.masks.forEach(fix);
  for (const m of c.masks)
    if (m.shapes) {
      const q = m.shapes.filter((x) => x.t <= la || x.t >= lb).map((x) => (x.t >= lb ? { ...x, t: x.t - d } : x));
      m.shapes = q.length ? q : m.shapes.slice(0, 1);
    }
  if (c.grade) fix(c.grade.primary);
  c.dur -= d;
  if (c.words) {
    c.words = c.words
      .filter((w) => {
        const m = ((w.t0 + w.t1) / 2) * fps;
        return m < la || m >= lb;
      })
      .map((w) => (((w.t0 + w.t1) / 2) * fps >= lb ? { ...w, t0: w.t0 - d / fps, t1: w.t1 - d / fps } : w));
    syncCaption(c);
  }
}
/** Remove a time range on every unlocked track and close the gap. */
export function extract(s: Sequence, a: number, b: number) {
  if (b <= a) return;
  const fps = fpsVal(s.fps);
  for (const t of s.tracks) {
    if (t.locked) continue;
    const held = t.clips.find((c) => c.type !== 'media' && c.start < a && end(c) > b);
    if (held) squeeze(held, a, b, fps);
    else carve(t, a, b, fps);
    for (const c of t.clips) if (c.start >= b) c.start -= b - a;
  }
  s.markers = s.markers.filter((m) => m.t < a || m.t >= b);
  for (const m of s.markers) if (m.t >= b) m.t -= b - a;
  healLinks(s);
  tidy(s);
}
export function extractMany(s: Sequence, ranges: [number, number][]) {
  for (const [a, b] of [...ranges].sort((x, y) => y[0] - x[0])) extract(s, a, b);
}
/** After carving, the right-hand pieces carry a temporary link suffix; give each group a fresh id. */
export function healLinks(s: Sequence) {
  const m = new Map<ID, ID>();
  for (const c of allClips(s))
    if (c.linkId?.endsWith('~')) {
      if (!m.has(c.linkId)) m.set(c.linkId, uid());
      c.linkId = m.get(c.linkId);
    }
}
export function lift(s: Sequence, a: number, b: number) {
  for (const t of s.tracks) if (!t.locked) carve(t, a, b, fpsVal(s.fps));
  healLinks(s);
  tidy(s);
}

export function removeClips(s: Sequence, ids: Set<ID>, ripple: boolean) {
  const spans: [number, number][] = [];
  for (const t of s.tracks) {
    if (t.locked) continue;
    for (const c of t.clips) if (ids.has(c.id)) spans.push([c.start, end(c)]);
    t.clips = t.clips.filter((c) => !ids.has(c.id));
  }
  if (ripple) {
    // only close the parts that are now empty on every unlocked track
    const merged: [number, number][] = [];
    for (const x of spans.sort((a, b) => a[0] - b[0])) {
      const l = merged[merged.length - 1];
      if (l && x[0] <= l[1]) l[1] = Math.max(l[1], x[1]);
      else merged.push([...x]);
    }
    for (const [a, b] of merged.reverse()) {
      const blocked = s.tracks.some((t) => !t.locked && t.clips.some((c) => c.start < b && end(c) > a));
      if (blocked) {
        // ripple just the tracks that lost clips
        for (const t of s.tracks)
          if (!t.locked && !t.clips.some((c) => c.start < b && end(c) > a))
            for (const c of t.clips) if (c.start >= b) c.start -= b - a;
      } else {
        for (const t of s.tracks) if (!t.locked) for (const c of t.clips) if (c.start >= b) c.start -= b - a;
        for (const m of s.markers) if (m.t >= b) m.t -= b - a;
      }
    }
  }
  tidy(s);
}
export function closeGap(s: Sequence, trackId: ID, f: number) {
  const t = s.tracks.find((x) => x.id === trackId);
  if (!t || t.locked || clipAt(t, f)) return;
  let a = 0,
    b = Infinity;
  for (const c of t.clips) {
    if (end(c) <= f) a = Math.max(a, end(c));
    if (c.start > f) b = Math.min(b, c.start);
  }
  if (!isFinite(b) || b <= a) return;
  const clear = !s.tracks.some((x) => !x.locked && x.clips.some((c) => c.start < b && end(c) > a));
  for (const x of clear ? s.tracks : [t]) if (!x.locked) for (const c of x.clips) if (c.start >= b) c.start -= b - a;
  tidy(s);
}

// ---- bounds ---------------------------------------------------------------
export function srcLimit(p: Project, c: Clip): number {
  if (c.type !== 'media') return Infinity;
  const m = p.media[c.mediaId!];
  if (!m || m.kind === 'image') return Infinity;
  return mediaDuration(p, m);
}
/** Longest the clip can be made by dragging its tail. */
export function maxDur(p: Project, c: Clip, fps: number): number {
  const L = srcLimit(p, c);
  if (!isFinite(L)) return Infinity;
  if (c.reverse) return c.dur + Math.floor((c.srcIn * fps) / Math.max(0.001, typeof c.speed === 'number' ? c.speed : 1) + 1e-6);
  if (typeof c.speed === 'number')
    return c.speed <= 0.0001 ? Infinity : Math.max(1, Math.floor(((L - c.srcIn) * fps) / c.speed + 0.01));
  let lo = 1,
    hi = 1;
  while (speedIntegral(c.speed, hi) / fps + c.srcIn < L && hi < 1e6) hi *= 2;
  while (lo < hi) {
    const m = (lo + hi + 1) >> 1;
    if (speedIntegral(c.speed, m) / fps + c.srcIn <= L + 1e-6) lo = m;
    else hi = m - 1;
  }
  return lo;
}
/** How many frames the head can be extended to the left. */
export function headRoom(p: Project, c: Clip, fps: number): number {
  const L = srcLimit(p, c);
  if (!isFinite(L)) return Infinity;
  const sp = typeof c.speed === 'number' ? c.speed : 1;
  if (sp <= 0.0001) return Infinity;
  return Math.floor(((c.reverse ? L - c.srcIn - sourceSpan(c, fps) : c.srcIn) * fps) / sp + 0.01);
}

// ---- edits ----------------------------------------------------------------
export function trimEdge(
  p: Project,
  s: Sequence,
  id: ID,
  edge: 'in' | 'out',
  delta: number,
  mode: 'normal' | 'ripple' | 'roll',
): number {
  const f = find(s, id);
  if (!f || f.track.locked) return 0;
  const { clip: c, track: t } = f,
    fps = fpsVal(s.fps);
  const i = t.clips.indexOf(c),
    prev = t.clips[i - 1],
    next = t.clips[i + 1];
  if (edge === 'in') {
    let d = clamp(delta, -Math.min(headRoom(p, c, fps), mode === 'ripple' ? Infinity : c.start), c.dur - 1);
    if (mode === 'roll' && prev && end(prev) === c.start) {
      d = clamp(d, -(prev.dur - 1), maxDur(p, prev, fps) - prev.dur);
      trimHead(c, d, fps);
      trimTail(prev, -d, fps);
    } else if (mode === 'ripple') {
      const st = c.start;
      trimHead(c, d, fps);
      c.start = st;
      for (const x of t.clips) if (x !== c && x.start > st) x.start -= d;
    } else {
      if (prev && c.start + d < end(prev)) d = end(prev) - c.start;
      trimHead(c, d, fps);
    }
    tidy(s);
    return d;
  }
  let d = clamp(delta, -(c.dur - 1), maxDur(p, c, fps) - c.dur);
  if (mode === 'roll' && next && next.start === end(c)) {
    d = clamp(d, -headRoom(p, next, fps), next.dur - 1);
    trimTail(c, -d, fps);
    trimHead(next, d, fps);
  } else if (mode === 'ripple') {
    const e = end(c);
    trimTail(c, -d, fps);
    for (const x of t.clips) if (x !== c && x.start >= e) x.start += d;
  } else {
    if (next && end(c) + d > next.start) d = next.start - end(c);
    trimTail(c, -d, fps);
  }
  tidy(s);
  return d;
}
/** Ripple-trim a set of linked clips; everything downstream on unlocked tracks follows when it has room. */
export function rippleTrim(p: Project, s: Sequence, ids: Set<ID>, edge: 'in' | 'out', delta: number): number {
  const fps = fpsVal(s.fps),
    items = s.tracks.flatMap((t) => (t.locked ? [] : t.clips.filter((c) => ids.has(c.id)).map((c) => ({ t, c }))));
  if (!items.length) return 0;
  let d = delta;
  for (const { c } of items)
    d = edge === 'in' ? clamp(d, -headRoom(p, c, fps), c.dur - 1) : clamp(d, -(c.dur - 1), maxDur(p, c, fps) - c.dur);
  const oldEnd = Math.max(...items.map((x) => end(x.c))),
    change = edge === 'in' ? -d : d,
    own = new Set(items.map((x) => x.t));
  for (const { t, c } of items) {
    const e0 = end(c),
      st = c.start;
    if (edge === 'in') {
      trimHead(c, d, fps);
      c.start = st;
    } else trimTail(c, -d, fps);
    for (const x of t.clips) if (x !== c && x.start >= e0) x.start += change;
  }
  for (const t of s.tracks) {
    if (t.locked || own.has(t)) continue;
    const after = t.clips.filter((c) => c.start >= oldEnd);
    if (!after.length) continue;
    const lim = Math.max(0, ...t.clips.filter((c) => c.start < oldEnd).map(end));
    if (after[0].start + change >= lim) for (const c of after) c.start += change;
  }
  for (const m of s.markers) if (m.t >= oldEnd) m.t += change;
  tidy(s);
  return d;
}
export function slip(p: Project, s: Sequence, id: ID, delta: number) {
  const f = find(s, id);
  if (!f || f.clip.type !== 'media') return;
  const c = f.clip,
    fps = fpsVal(s.fps),
    L = srcLimit(p, c);
  if (!isFinite(L)) return;
  c.srcIn = clamp(c.srcIn - (delta / fps) * (typeof c.speed === 'number' ? c.speed : 1), 0, Math.max(0, L - sourceSpan(c, fps)));
}
export function slide(p: Project, s: Sequence, id: ID, delta: number) {
  const f = find(s, id);
  if (!f || f.track.locked) return;
  const { clip: c, track: t } = f,
    fps = fpsVal(s.fps),
    i = t.clips.indexOf(c),
    a = t.clips[i - 1],
    b = t.clips[i + 1];
  const ta = a && end(a) === c.start ? a : null,
    tb = b && b.start === end(c) ? b : null;
  let lo = -(ta ? ta.dur - 1 : c.start - (a ? end(a) : 0)),
    hi = ta ? maxDur(p, ta, fps) - ta.dur : Infinity;
  if (tb) {
    hi = Math.min(hi, tb.dur - 1);
    lo = Math.max(lo, -headRoom(p, tb, fps));
  } else if (b) hi = Math.min(hi, b.start - end(c));
  const d = clamp(delta, lo, hi);
  if (ta) trimTail(ta, -d, fps);
  if (tb) trimHead(tb, d, fps);
  c.start += d;
  tidy(s);
}
/** Move clips by dt frames and dv/da tracks (within their own kind), overwriting what they land on. */
export function moveClips(s: Sequence, ids: Set<ID>, dt: number, dTrack: { video: number; audio: number }, dup = false): ID[] {
  const fps = fpsVal(s.fps),
    items: { c: Clip; t: Track }[] = [];
  for (const t of s.tracks) if (!t.locked) for (const c of t.clips) if (ids.has(c.id)) items.push({ c, t });
  if (!items.length) return [];
  dt = Math.max(dt, -Math.min(...items.map((x) => x.c.start)));
  const kinds = {
    video: s.tracks.filter((t) => t.kind === 'video'),
    audio: s.tracks.filter((t) => t.kind === 'audio'),
    caption: s.tracks.filter((t) => t.kind === 'caption'),
  };
  for (const k of ['video', 'audio'] as const) {
    const idx = items.filter((x) => x.t.kind === k).map((x) => kinds[k].indexOf(x.t));
    if (idx.length) dTrack[k] = clamp(dTrack[k], -Math.min(...idx), kinds[k].length - 1 - Math.max(...idx));
  }
  const dest = items.map(({ c, t }) => {
    const L = kinds[t.kind],
      d = t.kind === 'caption' ? 0 : dTrack[t.kind];
    let to = L[L.indexOf(t) + d];
    if (to.locked) to = t;
    return { c, from: t, to };
  });
  const links = new Map<ID, ID>();
  const placed = dest.map(({ c, from, to }) => {
    if (dup) {
      const n = cloneClip(c);
      if (n.linkId) {
        if (!links.has(n.linkId)) links.set(n.linkId, uid());
        n.linkId = links.get(n.linkId);
      }
      return { c: n, to };
    }
    if (from !== to) {
      from.clips = from.clips.filter((x) => x !== c && x.id !== c.id);
      from.transitions = from.transitions.filter((x) => x.left !== c.id && x.right !== c.id);
    }
    return { c, to, stay: from === to };
  });
  const keep = new Set(placed.map((x) => x.c.id));
  for (const x of placed) {
    x.c.start += dt;
  }
  for (const x of placed) if (!(x as any).stay) x.to.clips.push(x.c);
  for (const x of placed) {
    const t = x.to;
    carve(t, x.c.start, end(x.c), fps, keep);
  }
  for (const t of s.tracks) sortTrack(t);
  healLinks(s);
  tidy(s);
  return [...keep];
}
export function overlapFree(t: Track, a: number, b: number) {
  return !t.clips.some((c) => c.start < b && end(c) > a);
}

export function clipsFromMedia(
  p: Project,
  s: Sequence,
  m: Media,
  at: number,
  inT = m.markIn ?? 0,
  outT = m.markOut ?? mediaDuration(p, m),
): { v?: Clip; a?: Clip } {
  const fps = fpsVal(s.fps),
    dur = m.kind === 'image' ? Math.round(5 * fps) : Math.max(1, Math.round((outT - inT) * fps)),
    linkId = uid(),
    base = { mediaId: m.id, name: m.name, srcIn: m.kind === 'image' ? 0 : inT };
  const vis = m.kind !== 'audio',
    aud = m.hasAudio || m.kind === 'sequence' || m.kind === 'multicam';
  const both = vis && aud;
  return {
    v: vis
      ? newClip('media', at, dur, { ...base, linkId: both ? linkId : undefined, ...(m.kind === 'multicam' ? { angle: 0 } : {}) })
      : undefined,
    a: aud
      ? newClip('media', at, dur, {
          ...base,
          linkId: both ? linkId : undefined,
          audio: defAudio(),
          ...(m.kind === 'multicam' ? { angle: 0 } : {}),
        })
      : undefined,
  };
}
export function placeClips(
  s: Sequence,
  clips: { v?: Clip; a?: Clip },
  mode: 'insert' | 'overwrite' | 'top',
  vTrack?: ID,
  aTrack?: ID,
): ID[] {
  const c0 = (clips.v || clips.a)!,
    at = c0.start,
    len = c0.dur,
    fps = fpsVal(s.fps);
  if (mode === 'insert') insertGap(s, at, len);
  const pick = (kind: 'video' | 'audio', id?: ID) => {
    const L = s.tracks.filter((t) => t.kind === kind && !t.locked);
    let t = L.find((x) => x.id === id) || L.find((x) => x.target) || L[0];
    if (mode === 'top') {
      const from = t ? L.indexOf(t) : 0;
      t = L.slice(from).find((x) => overlapFree(x, at, at + len))!;
    }
    if (!t) {
      t = newTrack(kind, '');
      s.tracks.push(t);
      normalizeTracks(s);
      t = s.tracks.find((x) => x.id === t.id)!;
    }
    return t;
  };
  for (const [k, c, id] of [
    ['video', clips.v, vTrack],
    ['audio', clips.a, aTrack],
  ] as const)
    if (c) {
      const t = pick(k, id);
      carve(t, at, at + len, fps);
      t.clips.push(c);
      sortTrack(t);
    }
  healLinks(s);
  tidy(s);
  return [clips.v?.id, clips.a?.id].filter(Boolean) as ID[];
}
export function normalizeTracks(s: Sequence) {
  const v = s.tracks.filter((t) => t.kind === 'video'),
    a = s.tracks.filter((t) => t.kind === 'audio'),
    c = s.tracks.filter((t) => t.kind === 'caption');
  v.forEach((t, i) => {
    if (!t.name || /^V\d+$/.test(t.name)) t.name = `V${i + 1}`;
  });
  a.forEach((t, i) => {
    if (!t.name || /^A\d+$/.test(t.name)) t.name = `A${i + 1}`;
  });
  s.tracks = [...v, ...a, ...c];
}
export function setSpeed(p: Project, s: Sequence, id: ID, speed: number, ripple: boolean) {
  const f = find(s, id);
  if (!f || f.track.locked) return;
  const { clip: c, track: t } = f,
    fps = fpsVal(s.fps);
  speed = clamp(speed, 0.05, 100);
  const span = sourceSpan(c, fps),
    oldEnd = end(c),
    nd = Math.max(1, Math.round((span * fps) / speed));
  const i = t.clips.indexOf(c),
    next = t.clips[i + 1];
  scaleKeys(c, nd / c.dur);
  c.speed = speed;
  c.dur = nd;
  if (ripple) {
    const d = end(c) - oldEnd;
    for (const x of t.clips) if (x !== c && x.start >= oldEnd) x.start += d;
  } else if (next && end(c) > next.start) c.dur = next.start - c.start;
  tidy(s);
}
/** Turn a clip's speed into an editable ramp, keeping the same source range where possible. */
export function rampPreset(c: Clip, preset: 'hero' | 'bullet' | 'montage' | 'jump' | 'flashIn' | 'flashOut') {
  const n = c.dur,
    P: Record<string, [number, number][]> = {
      hero: [
        [0, 1],
        [0.3, 1],
        [0.42, 0.35],
        [0.62, 0.35],
        [0.75, 1.6],
        [1, 1.6],
      ],
      bullet: [
        [0, 2.5],
        [0.35, 2.5],
        [0.45, 0.25],
        [0.65, 0.25],
        [0.75, 2.5],
        [1, 2.5],
      ],
      montage: [
        [0, 0.7],
        [0.25, 3],
        [0.5, 0.7],
        [0.75, 3],
        [1, 0.7],
      ],
      jump: [
        [0, 0.6],
        [0.4, 0.6],
        [0.5, 4],
        [0.6, 0.6],
        [1, 0.6],
      ],
      flashIn: [
        [0, 4],
        [0.4, 1],
        [1, 1],
      ],
      flashOut: [
        [0, 1],
        [0.6, 1],
        [1, 4],
      ],
    };
  c.speed = { k: P[preset].map(([t, v]) => ({ t: Math.round(t * n), v, e: 'ease' as const })) };
}
export function addTransition(s: Sequence, trackId: ID, type: string, dur: number, left?: ID, right?: ID): Transition | null {
  const t = s.tracks.find((x) => x.id === trackId);
  if (!t || t.locked) return null;
  t.transitions = t.transitions.filter(
    (x) =>
      !(
        (left && x.left === left && x.right === right) ||
        (right && x.right === right && x.left === left) ||
        (left && right && ((x.left === left && !x.right) || (x.right === right && !x.left)))
      ),
  );
  const x: Transition = { id: uid(), type, dur, left, right, params: {} };
  t.transitions.push(x);
  tidy(s);
  return t.transitions.find((y) => y.id === x.id) || null;
}
/** Move clips into a new sequence and leave one compound clip behind. */
export function nest(p: Project, s: Sequence, ids: Set<ID>, name: string): ID | null {
  const items = s.tracks.flatMap((t) => (t.locked ? [] : t.clips.filter((c) => ids.has(c.id)).map((c) => ({ t, c }))));
  if (!items.length) return null;
  const a = Math.min(...items.map((x) => x.c.start)),
    b = Math.max(...items.map((x) => end(x.c)));
  const inner: Sequence = {
    ...deep(s),
    id: uid(),
    name,
    markers: [],
    markIn: undefined,
    markOut: undefined,
    masterFx: [],
    masterGain: 0,
  };
  for (const t of inner.tracks) {
    t.clips = t.clips.filter((c) => ids.has(c.id));
    t.clips.forEach((c) => {
      c.start -= a;
    });
    const own = new Set(t.clips.map((c) => c.id));
    t.transitions = t.transitions.filter((x) => (!x.left || own.has(x.left)) && (!x.right || own.has(x.right)));
    t.id = uid();
    t.solo = false;
    t.duck.on = false;
  }
  inner.tracks = inner.tracks.filter((t) => t.clips.length);
  if (!inner.tracks.some((t) => t.kind === 'video')) inner.tracks.unshift(newTrack('video', 'V1'));
  normalizeTracks(inner);
  p.sequences[inner.id] = inner;
  p.seqOrder.push(inner.id);
  const m = seqMedia(inner);
  p.media[m.id] = m;
  const vt = items.filter((x) => x.t.kind === 'video').map((x) => x.t)[0],
    at = items.filter((x) => x.t.kind === 'audio').map((x) => x.t)[0];
  removeClips(s, ids, false);
  const cl = clipsFromMedia(p, s, m, a, 0, (b - a) / fpsVal(s.fps));
  if (!vt) delete cl.v;
  if (!at) delete cl.a;
  placeClips(s, cl, 'overwrite', vt?.id, at?.id);
  return inner.id;
}
export function seqMedia(q: Sequence, multicam = false): Media {
  return {
    id: uid(),
    name: q.name,
    kind: multicam ? 'multicam' : 'sequence',
    path: '',
    bin: '',
    duration: seqDuration(q) / fpsVal(q.fps),
    width: q.width,
    height: q.height,
    fps: q.fps,
    rotation: 0,
    codec: '',
    pixFmt: '',
    bitDepth: 8,
    hasAlpha: true,
    color: { trc: 'bt709', prim: 'bt709', matrix: 'bt709', range: 'tv' },
    container: '',
    hasAudio: true,
    audioCodec: '',
    channels: 2,
    audioStreams: 1,
    audioStream: 0,
    startTime: 0,
    vfr: false,
    size: 0,
    mtime: 0,
    sequenceId: q.id,
    inputTransform: 'none',
    angles: multicam ? q.tracks.filter((t) => t.kind === 'video').map((t) => t.name) : undefined,
  };
}
/** Would placing sequence `child` inside `parent` create a loop? */
export function contains(p: Project, child: ID, target: ID, depth = 0): boolean {
  if (child === target) return true;
  if (depth > 12) return true;
  const s = p.sequences[child];
  if (!s) return false;
  return allClips(s).some((c) => {
    const q = c.mediaId && p.media[c.mediaId]?.sequenceId;
    return q ? contains(p, q, target, depth + 1) : false;
  });
}
export function snapPoints(s: Sequence, skip: Set<ID>, playhead: number): number[] {
  const o = new Set<number>([0, playhead]);
  for (const t of s.tracks)
    for (const c of t.clips)
      if (!skip.has(c.id)) {
        o.add(c.start);
        o.add(end(c));
      }
  for (const m of s.markers) o.add(m.t);
  if (s.markIn != null) o.add(s.markIn);
  if (s.markOut != null) o.add(s.markOut);
  return [...o].sort((a, b) => a - b);
}
export function reframe(p: Project, s: Sequence, w: number, h: number, name: string): Sequence {
  const n: Sequence = { ...deep(s), id: uid(), name, width: w, height: h };
  const map = new Map<ID, ID>();
  const re = (x?: ID) => {
    if (!x) return x;
    if (!map.has(x)) map.set(x, uid());
    return map.get(x);
  };
  const k = Math.min(w, h) / Math.min(s.width, s.height);
  for (const t of n.tracks) {
    const old = t.id;
    t.id = re(old)!;
    for (const c of t.clips) {
      c.id = re(c.id)!;
      c.linkId = re(c.linkId);
      if (c.type === 'media' && c.fit === 'fit') c.fit = 'fill';
      if (c.text) {
        c.text.style.size = Math.round(c.text.style.size * k);
      }
      for (const key of ['x', 'y'] as const) {
        const r = key === 'x' ? w / s.width : h / s.height,
          v = c.tf[key];
        c.tf[key] = isAnim(v) ? { k: v.k.map((q) => ({ ...q, v: q.v * r })) } : v * r;
      }
    }
    for (const x of t.transitions) {
      x.id = uid();
      x.left = re(x.left);
      x.right = re(x.right);
    }
  }
  for (const t of n.tracks) if (t.duck.source) t.duck.source = re(t.duck.source)!;
  return n;
}
