import type { Clip, ID, Media, Project, Sequence, Track, Transition } from '../core/types';
import { clamp, fpsVal, sourceTime } from '../core/time';
import { mediaDuration } from '../core/factory';
export interface LayerRef {
  clip: Clip;
  local: number;
}
export type TrackView = { kind: 'clip'; l: LayerRef } | { kind: 'trans'; x: Transition; p: number; a?: LayerRef; b?: LayerRef };
export function transRange(t: Track, x: Transition): [number, number] | null {
  const l = x.left && t.clips.find((c) => c.id === x.left),
    r = x.right && t.clips.find((c) => c.id === x.right);
  if (l && r) {
    const a = r.start - Math.floor(x.dur / 2);
    return [a, a + x.dur];
  }
  if (l) return [l.start + l.dur - x.dur, l.start + l.dur];
  if (r) return [r.start, r.start + x.dur];
  return null;
}
export function viewAt(t: Track, f: number): TrackView | null {
  for (const x of t.transitions) {
    const r = transRange(t, x);
    if (!r || f < r[0] || f >= r[1]) continue;
    const l = x.left && t.clips.find((c) => c.id === x.left && c.enabled),
      q = x.right && t.clips.find((c) => c.id === x.right && c.enabled);
    return {
      kind: 'trans',
      x,
      p: (f - r[0] + 0.5) / x.dur,
      a: l ? { clip: l, local: f - l.start } : undefined,
      b: q ? { clip: q, local: f - q.start } : undefined,
    };
  }
  const c = t.clips.find((c) => f >= c.start && f < c.start + c.dur);
  return c && c.enabled ? { kind: 'clip', l: { clip: c, local: f - c.start } } : null;
}
export interface Need {
  key: string;
  clip: Clip;
  media: Media;
  t: number;
  next: boolean;
  /** A side file to read instead of the media: the person cut-out. */ file?: { path: string; a: number };
}
/** The cut-out covering source time t, if one was made. */
export const matteAt = (c: Clip, m: Media, t: number) =>
  c.matte?.on ? m.mattes?.find((q) => t >= q.a - 0.02 && t <= q.b + 0.02) : undefined;
export function srcT(p: Project, c: Clip, m: Media, local: number, fps: number) {
  const d = mediaDuration(p, m),
    t = sourceTime(c, local, fps);
  return m.kind === 'image' ? 0 : clamp(t, 0, Math.max(0, d - 0.5 / (fpsVal(m.fps) || 30)));
}
export const visTracks = (s: Sequence, only?: number) => {
  const v = s.tracks.filter((t) => t.kind === 'video');
  return only == null ? v.filter((t) => !t.muted) : v[only] ? [v[only]] : [];
};
/** Every media frame needed to draw sequence frame f. */
export function needs(p: Project, s: Sequence, f: number, prefix = '', only?: number, out: Need[] = [], depth = 0): Need[] {
  const fps = fpsVal(s.fps);
  if (depth > 8) return out;
  for (const t of visTracks(s, only)) {
    const v = viewAt(t, f);
    if (!v) continue;
    for (const l of v.kind === 'clip' ? [v.l] : [v.a, v.b])
      if (l && l.clip.type === 'media') {
        const m = p.media[l.clip.mediaId!];
        if (!m || m.kind === 'audio') continue;
        const time = srcT(p, l.clip, m, l.local, fps);
        if (m.sequenceId) {
          const q = p.sequences[m.sequenceId];
          if (q)
            needs(
              p,
              q,
              Math.floor(time * fpsVal(q.fps) + 0.01),
              prefix + l.clip.id + '/',
              m.kind === 'multicam' ? (l.clip.angle ?? 0) : undefined,
              out,
              depth + 1,
            );
        } else out.push({ key: prefix + l.clip.id, clip: l.clip, media: m, t: time, next: l.clip.frameBlend });
        const mt = m.sequenceId ? undefined : matteAt(l.clip, m, time);
        if (mt)
          out.push({
            key: prefix + l.clip.id + '#matte',
            clip: l.clip,
            media: m,
            t: time,
            next: false,
            file: { path: mt.path, a: mt.a },
          });
        if (!m.sequenceId && time != null) {
          const side = (k: string, path: string, a: number, b: number) =>
            out.push({
              key: prefix + l.clip.id + k,
              clip: l.clip,
              media: m,
              t: Math.max(a, Math.min(time, b - 0.5 / (fpsVal(m.fps) || 30))),
              next: false,
              file: { path, a },
            });
          for (const q of l.clip.masks)
            if (q.type === 'magic' && q.enabled && q.sel?.path)
              side('#s' + q.id, q.sel.path, q.sel.a, Math.max(q.sel.a, q.sel.b));
          const e = l.clip.erase;
          if (e?.on && time >= e.a - 0.02 && time <= e.b + 0.02) {
            side('#fill', e.path, e.a, e.b);
            side('#hole', e.hole, e.a, e.b);
          }
        }
      }
  }
  return out;
}
export const activeIds = (p: Project): Set<ID> =>
  new Set(
    Object.values(p.sequences)
      .flatMap((s) => s.tracks.flatMap((t) => t.clips.map((c) => c.mediaId!)))
      .filter(Boolean),
  );
