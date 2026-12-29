// Everything the Masks tab does: new masks, magic select, following, face finding, erasing.
import type { Clip, Effect, ID, Mask, MaskPoint, MaskType, Media, Prompt } from './types';
import * as O from './ops';
import { edit, patchClips, playhead, proj, seq, setUI, toast, ui } from './store';
import { clamp, ev, fpsVal, isAnim, sourceSpan, sourceTime, uid } from './time';
import { call, jobDrop, jobSet } from '../media/library';
import { drawable, drawMasks, shapeAt } from '../render/text';
import { EFFECT } from '../render/effects';
import { defGrade } from './factory';
const F = () => fpsVal(seq().fps);
export const MASK_NAME: Record<MaskType, string> = {
  rect: 'Rectangle',
  ellipse: 'Ellipse',
  path: 'Free shape',
  linear: 'Gradient',
  brush: 'Brush',
  magic: 'Magic select',
  color: 'Color range',
  luma: 'Brightness range',
};
export const maskName = (c: Clip, m: Mask) =>
  m.name || `${MASK_NAME[m.type]} ${c.masks.filter((x) => x.type === m.type).indexOf(m) + 1}`;
export function newMask(type: MaskType, o: Partial<Mask> = {}): Mask {
  const S = 0.27614;
  return {
    id: uid(),
    type,
    invert: false,
    mode: 'add',
    enabled: true,
    use: 'cut',
    x: 50,
    y: 50,
    w: type === 'brush' ? 100 : type === 'path' ? 60 : 40,
    h: type === 'brush' ? 100 : type === 'path' ? 60 : type === 'linear' ? 40 : 50,
    rotation: 0,
    feather: type === 'rect' || type === 'ellipse' || type === 'path' ? 20 : 0,
    opacity: 100,
    points:
      type === 'path'
        ? [
            [-0.5, 0],
            [0, -0.5],
            [0.5, 0],
            [0, 0.5],
          ].map(([x, y]) => {
            const ox = x ? 0 : S * Math.sign(-y),
              oy = x ? S * Math.sign(x) : 0;
            return { x, y, ox, oy, ix: -ox, iy: -oy };
          })
        : [],
    ...(type === 'brush' ? { strokes: [] } : {}),
    ...(type === 'color' ? { range: { hue: 210, hueW: 30, satLo: 15, satHi: 100, lumLo: 0, lumHi: 100, soft: 12 } } : {}),
    ...(type === 'luma' ? { range: { hue: 0, hueW: 180, satLo: 0, satHi: 100, lumLo: 60, lumHi: 100, soft: 12 } } : {}),
    ...(type === 'magic' ? { sel: { prompts: [], quality: 'fast', a: 0, b: 0, snap: 50 } } : {}),
    ...o,
  };
}
export const TOOL: Record<MaskType, ReturnType<typeof ui>['maskTool']> = {
  rect: 'edit',
  ellipse: 'edit',
  path: 'edit',
  linear: 'edit',
  brush: 'brush',
  magic: 'magic',
  color: 'drop',
  luma: 'drop',
};
export function addMask(id: ID, type: MaskType, o: Partial<Mask> = {}, tool?: ReturnType<typeof ui>['maskTool']): ID {
  const m = newMask(type, o);
  patchClips(
    'Add mask',
    [id],
    (c) => {
      c.masks.push(m);
    },
    false,
  );
  setUI({
    overlay: 'mask',
    selMask: m.id,
    maskTool: tool || TOOL[type],
    ...(type === 'magic' || type === 'color' || type === 'luma' || type === 'brush' ? { maskView: 'tint' as const } : {}),
  });
  return m.id;
}
export function removeMask(id: ID, mid: ID) {
  patchClips(
    'Delete mask',
    [id],
    (c) => {
      c.masks = c.masks.filter((m) => m.id !== mid);
      for (const e of c.effects) if (e.mask === mid) e.mask = undefined;
      if (c.grade) {
        if (c.grade.mask === mid) c.grade.mask = undefined;
        for (const s of c.grade.secondaries)
          if (s.mask === mid) {
            s.mask = undefined;
            s.useMask = false;
          }
      }
      if (c.erase?.from?.includes(mid)) c.erase.from = c.erase.from.filter((x) => x !== mid);
    },
    false,
  );
  setUI({ selMask: null, maskTool: 'edit' });
}
/** Points of the shape shown at this frame. With an animated shape, changing them makes a new version here. */
export function editShape(m: Mask, f: number): MaskPoint[] {
  if (!m.shapes?.length) return m.points;
  const at = Math.round(f);
  let k = m.shapes.find((x) => x.t === at);
  if (!k) {
    k = { t: at, p: JSON.parse(JSON.stringify(shapeAt(m, at))) };
    m.shapes.push(k);
    m.shapes.sort((a, b) => a.t - b.t);
  }
  return k.p;
}
export function animateShape(id: ID, mid: ID, on: boolean) {
  const f = playhead();
  patchClips(
    on ? 'Animate shape' : 'Stop animating shape',
    [id],
    (c) => {
      const m = c.masks.find((x) => x.id === mid)!;
      if (on) m.shapes = [{ t: Math.max(0, f - c.start), p: JSON.parse(JSON.stringify(m.points)) }];
      else {
        m.points = JSON.parse(JSON.stringify(shapeAt(m, f - c.start)));
        m.shapes = undefined;
      }
    },
    false,
  );
}

// ---- magic select ------------------------------------------------------------------
const where = (id: ID) => {
  const f = O.find(seq(), id),
    m = f && f.clip.mediaId ? proj().media[f.clip.mediaId] : null;
  return f && m?.path && !m.sequenceId && (m.kind === 'video' || m.kind === 'image') ? { c: f.clip, m } : null;
};
/** The exact source frame under the playhead. */
const frameT = (c: Clip, m: Media) => {
  if (m.kind === 'image') return 0;
  const t = clamp(
      sourceTime(c, clamp(playhead() - c.start, 0, c.dur - 1), F()),
      0,
      Math.max(0, m.duration - 0.5 / fpsVal(m.fps)),
    ),
    f = fpsVal(m.fps);
  return Math.floor(t * f + 0.01) / f;
};
/** Source range the clip uses, with a little room for later trims. */
export function reach(c: Clip, m: Media): [number, number] {
  if (m.kind === 'image') return [0, 0];
  const f = fpsVal(m.fps),
    t = [0, c.dur - 1].map((x) => sourceTime(c, x, F())),
    lo = c.reverse ? Math.min(...t) : c.srcIn,
    hi = c.reverse ? Math.max(...t) : c.srcIn + sourceSpan(c, F());
  return [Math.max(0, Math.floor((lo - 0.25) * f) / f), Math.min(m.duration, Math.ceil((hi + 0.25) * f) / f)];
}
export const covers = (m: Mask, c: Clip, md: Media) => {
  if (!m.sel?.path) return false;
  if (md.kind === 'image') return true;
  if (m.sel.still) return false;
  const f = 1.5 / fpsVal(md.fps),
    hi = c.srcIn + sourceSpan(c, F());
  return m.sel.a <= c.srcIn + f && m.sel.b >= Math.min(md.duration, hi) - f;
};
let asking = 0;
const busy = new Set<ID>();
export const isBusy = (mid: ID) => busy.has(mid);
async function ask(id: ID, mid: ID, make: (p: Prompt | undefined, t: number) => Prompt | null) {
  const w = where(id),
    k = w?.c.masks.find((x) => x.id === mid);
  if (!w || !k?.sel) return toast('Magic select needs a video or image clip');
  const t = frameT(w.c, w.m),
    eps = 0.6 / (fpsVal(w.m.fps) || 30),
    old = k.sel.prompts.find((p) => Math.abs(p.t - t) < eps),
    p = make(old, t);
  if (!p) return;
  const n = ++asking,
    j = uid();
  busy.add(mid);
  jobSet({ id: j, kind: 'select', label: 'Finding the edges', state: 'run', progress: 0.5, mediaId: w.m.id });
  try {
    const r = await call('vision:segment', {
      id: j,
      file: w.m.path,
      still: w.m.kind === 'image',
      w: w.m.width,
      h: w.m.height,
      fps: w.m.fps,
      t,
      pts: p.pts,
      level: p.level,
      base: p.base,
    });
    if (n !== asking) return;
    if (r.area < 1e-5) toast('Nothing was found there. Try clicking the middle of the object.');
    edit('Magic select', (q) => {
      const c = O.find(q.sequences[q.active], id)?.clip,
        m = c?.masks.find((x) => x.id === mid);
      if (!m?.sel) return;
      const s = m.sel;
      p.m = r.bits;
      p.level ??= r.level >= 0 ? r.level : undefined;
      s.prompts = [...s.prompts.filter((x) => Math.abs(x.t - t) >= eps), p].sort((a, b) => a.t - b.t);
      if (!s.path || s.still || w.m.kind === 'image') {
        s.path = r.path;
        s.a = s.b = t;
        s.still = w.m.kind !== 'image';
      } else s.stale = true;
    });
    if (n === asking) window.dispatchEvent(new CustomEvent('rw-select', { detail: r }));
    return r;
  } catch (e: any) {
    toast(`Magic select failed: ${e.message}`, 'error');
  } finally {
    busy.delete(mid);
    jobDrop(j);
  }
}
/** l: 1 add, 0 take away. x and y are 0 to 1 in the source picture. */
export const click = (id: ID, mid: ID, x: number, y: number, l: 0 | 1) =>
  ask(id, mid, (p, t) => {
    if (!p && !l) {
      toast('Click the object first, then take parts away');
      return null;
    }
    return { t, pts: [...(p?.pts || []), { x, y, l }], base: p?.m };
  });
export const boxSelect = (id: ID, mid: ID, x0: number, y0: number, x1: number, y1: number) =>
  ask(id, mid, (_p, t) => ({
    t,
    pts: [
      { x: Math.min(x0, x1), y: Math.min(y0, y1), l: 2 },
      { x: Math.max(x0, x1), y: Math.max(y0, y1), l: 3 },
    ],
  }));
/** Part, object or everything: the same click, understood smaller or larger. */
export const setLevel = (id: ID, mid: ID, level: number) =>
  ask(id, mid, (p, t) => (p && p.pts.length === 1 && p.pts[0].l === 1 ? { t, pts: p.pts, level } : null));
export const promptHere = (c: Clip, m: Media, k: Mask) => {
  const t = frameT(c, m),
    e = 0.6 / (fpsVal(m.fps) || 30);
  return k.sel?.prompts.find((p) => Math.abs(p.t - t) < e);
};
export function clearHere(id: ID, mid: ID) {
  const w = where(id);
  if (!w) return;
  const p = promptHere(
    w.c,
    w.m,
    w.c.masks.find((x) => x.id === mid)!,
  );
  patchClips(
    'Clear clicks',
    [id],
    (c) => {
      const s = c.masks.find((x) => x.id === mid)?.sel;
      if (!s) return;
      s.prompts = s.prompts.filter((x) => x.t !== p?.t);
      if (!s.prompts.length) {
        s.path = undefined;
        s.still = undefined;
        s.stale = undefined;
      } else s.stale = true;
    },
    false,
  );
}
export async function followMask(id: ID, mid: ID, quality: 'fast' | 'best') {
  const w = where(id),
    k = w?.c.masks.find((x) => x.id === mid);
  if (!w || !k?.sel?.prompts.some((p) => p.m)) return toast('Click the object first');
  const [a, b] = reach(w.c, w.m),
    j = uid(),
    n = Math.round((b - a) * fpsVal(w.m.fps)),
    prompts = k.sel.prompts.filter((p) => p.m && p.t >= a - 0.02 && p.t <= b + 0.02);
  if (!prompts.length) return toast('The clicks are outside the part of the clip in use. Click the object again.', 'error');
  jobSet({
    id: j,
    kind: 'vision',
    label: `Following ${maskName(w.c, k)} in ${w.m.name}`,
    state: 'run',
    progress: 0,
    mediaId: w.m.id,
  });
  try {
    const r = await call('vision:follow', {
      id: j,
      file: w.m.path,
      w: w.m.width,
      h: w.m.height,
      fps: w.m.fps,
      a,
      b,
      quality,
      prompts: prompts.map((p) => ({ t: p.t, pts: p.pts, m: p.m })),
    });
    edit('Follow selection', (q) => {
      for (const s of Object.values(q.sequences))
        for (const t of s.tracks)
          for (const c of t.clips)
            for (const m of c.masks)
              if (m.id === mid && m.sel)
                Object.assign(m.sel, { path: r.path, a, b, quality, still: undefined, stale: undefined });
    });
    toast(
      r.lost > n * 0.1
        ? `Followed. The object was out of sight for ${r.lost} of ${r.frames} frames. If that is wrong, click it there and follow again.`
        : 'The selection now follows the object',
      r.lost > n * 0.1 ? 'info' : 'ok',
    );
    return true;
  } catch (e: any) {
    if (!/Cancelled/.test(e.message)) toast(`Following failed: ${e.message}`, 'error');
  } finally {
    jobDrop(j);
  }
}

// ---- using a mask --------------------------------------------------------------------
export type Use = 'cut' | 'hide' | 'blur' | 'mosaic' | 'blurOut' | 'color' | 'colorOut' | 'none';
/** One step from a mask to a result. */
export function useMaskFor(id: ID, mid: ID, use: Use) {
  patchClips(
    'Use mask',
    [id],
    (c) => {
      const m = c.masks.find((x) => x.id === mid);
      if (!m) return;
      if (use === 'cut' || use === 'hide') {
        m.use = 'cut';
        m.invert = use === 'hide';
        return;
      }
      m.use = 'limit';
      m.mode = 'add';
      if (use === 'none') return;
      if (use === 'color' || use === 'colorOut') {
        c.grade ||= defGrade();
        c.grade.enabled = true;
        c.grade.mask = mid;
        c.grade.maskInvert = use === 'colorOut';
        return;
      }
      const type = use === 'mosaic' ? 'pixel' : 'blur',
        d = EFFECT[type],
        e: Effect = {
          id: uid(),
          type,
          enabled: true,
          params: Object.fromEntries(d.params.map((p) => [p.k, p.def])),
          mask: mid,
          maskInvert: use === 'blurOut',
        };
      if (type === 'blur') e.params.r = use === 'blurOut' ? 24 : 60;
      else e.params.s = 40;
      c.effects.push(e);
    },
    false,
  );
  if (use === 'color' || use === 'colorOut') setUI({ workspace: 'color' });
  else setUI({ maskView: 'off' });
}

// ---- faces ---------------------------------------------------------------------------
type FaceF = [number, number, number, number, number];
interface Walk {
  t: number[];
  b: FaceF[];
}
/** Join face boxes from single frames into people. */
export function faceTracks(fr: { t: number; f: FaceF[]; cut: number }[]): Walk[] {
  const done: Walk[] = [];
  let live: Walk[] = [];
  for (const r of fr) {
    if (r.cut) {
      done.push(...live);
      live = [];
    }
    const free = [...r.f];
    for (const w of [...live].sort((a, b) => b.t.length - a.t.length)) {
      const l = w.b[w.b.length - 1];
      let bi = -1,
        bd = 1;
      free.forEach((q, i) => {
        const d =
          Math.hypot((q[0] - l[0]) / Math.max(l[2], q[2]), (q[1] - l[1]) / Math.max(l[3], q[3])) * 0.7 +
          Math.abs(Math.log(q[2] / l[2])) * 0.3;
        if (d < bd) {
          bd = d;
          bi = i;
        }
      });
      if (bi >= 0) {
        w.t.push(r.t);
        w.b.push(free[bi]);
        free.splice(bi, 1);
      }
    }
    live = live.filter((w) => {
      if (r.t - w.t[w.t.length - 1] > 0.8) {
        done.push(w);
        return false;
      }
      return true;
    });
    for (const q of free) live.push({ t: [r.t], b: [q] });
  }
  done.push(...live);
  return done.filter((w) => w.t.length >= 3 || (w.t.length > 0 && w.b.every((b) => b[4] > 0.85)));
}
export async function hideFaces(id: ID, how: 'blur' | 'mosaic' | 'none') {
  const w = where(id);
  if (!w || w.m.kind !== 'video') return toast('Choose a video clip first');
  const { c, m } = w,
    [a, b] = reach(c, m),
    j = uid();
  jobSet({ id: j, kind: 'vision', label: `Finding faces in ${m.name}`, state: 'run', progress: 0, mediaId: m.id });
  try {
    const fr = await call('vision:focus', { id: j, file: m.path, w: m.width, h: m.height, a, dur: b - a, rate: 10 }),
      T = faceTracks(fr);
    if (!T.length) {
      toast('No faces were found in this clip');
      return 0;
    }
    const { toTimeline } = await import('./smart'),
      G = F(),
      ids: ID[] = [];
    patchClips(
      'Find faces',
      [id],
      (q) => {
        const add: Mask[] = [];
        T.forEach((t, n) => {
          const n2 = t.t.length,
            sm = (i: number, z: number) => {
              let s = 0,
                k = 0;
              for (let e = Math.max(0, i - 1); e <= Math.min(n2 - 1, i + 1); e++) {
                const u = e === i ? 2 : 1;
                s += t.b[e][z] * u;
                k += u;
              }
              return s / k;
            },
            key = (g: (i: number) => number) => {
              const o: { t: number; v: number; e: 'linear' | 'hold' }[] = [];
              t.t.forEach((x, i) => {
                const f = Math.round(toTimeline(q, x, G)) - q.start,
                  v = +g(i).toFixed(2);
                if (!o.length || f > o[o.length - 1].t) o.push({ t: f, v, e: 'linear' });
              });
              return { k: o };
            };
          const vis = key(() => 100).k,
            first = vis[0].t,
            last = vis[vis.length - 1].t,
            pad = Math.round(G * 0.15);
          add.push({
            ...newMask('ellipse', { name: `Face ${n + 1}`, use: 'limit', feather: 12 }),
            x: key((i) => sm(i, 0) * 100),
            y: key((i) => (sm(i, 1) - sm(i, 3) * 0.06) * 100),
            w: key((i) => sm(i, 2) * 145),
            h: key((i) => sm(i, 3) * 150),
            opacity:
              first <= pad && last >= q.dur - 1 - pad
                ? 100
                : {
                    k: [
                      ...(first > pad ? [{ t: 0, v: 0, e: 'hold' as const }] : []),
                      { t: Math.max(0, first - pad), v: 100, e: 'hold' as const },
                      ...(last < q.dur - 1 - pad ? [{ t: last + pad, v: 0, e: 'hold' as const }] : []),
                    ],
                  },
          } as Mask);
        });
        q.masks = q.masks.filter((x) => !/^Face \d+$/.test(x.name || ''));
        q.masks.push(...add);
        ids.push(...add.map((x) => x.id));
        q.effects = q.effects.filter((e) => !(e.params as any).faces);
        if (how !== 'none') {
          const type = how === 'mosaic' ? 'pixel' : 'blur',
            o = q.masks.some((x) => x.use === 'limit' && !add.includes(x));
          for (const mk of o ? add.map((x) => x.id) : ['all']) {
            const e: Effect = {
              id: uid(),
              type,
              enabled: true,
              mask: mk as any,
              params: { ...Object.fromEntries(EFFECT[type].params.map((p) => [p.k, p.def])), faces: true },
            };
            if (type === 'blur') e.params.r = 70;
            else e.params.s = 44;
            q.effects.push(e);
          }
        }
      },
      false,
    );
    setUI({ selMask: ids[0], maskTool: 'edit' });
    toast(
      `Found ${T.length} face${T.length > 1 ? 's' : ''}. Play the clip through and check every moment before you share it.`,
      'ok',
    );
    return T.length;
  } catch (e: any) {
    if (!/Cancelled/.test(e.message)) toast(`Finding faces failed: ${e.message}`, 'error');
  } finally {
    jobDrop(j);
  }
}

// ---- erase ---------------------------------------------------------------------------
export async function eraseObject(id: ID, mids: ID[], quality: 'fast' | 'best', grow = 14) {
  const w = where(id);
  if (!w || w.m.kind !== 'video') return toast('Erase needs a video clip');
  const { c, m } = w,
    [a, b] = reach(c, m),
    j = uid(),
    l = c.masks.filter((x) => mids.includes(x.id));
  for (const x of l) {
    if (x.type === 'color' || x.type === 'luma')
      return toast('Erase works with shapes, brushes and magic select, not with color ranges', 'error');
    if (x.type === 'magic' && !covers(x, c, m))
      return toast(`Follow ${maskName(c, x)} through the clip first, then erase`, 'error');
  }
  if (!l.length) return;
  jobSet({ id: j, kind: 'vision', label: `Erasing from ${m.name}`, state: 'run', progress: 0, mediaId: m.id });
  const tmp: string[] = [];
  try {
    const masks: any[] = l.filter((x) => x.type === 'magic').map((x) => ({ path: x.sel!.path, a: x.sel!.a })),
      sh = l.filter(drawable);
    if (sh.length) {
      const { toTimeline } = await import('./smart'),
        W = 480,
        H = Math.max(2, Math.round((480 * m.height) / m.width)),
        f = fpsVal(m.fps),
        n = Math.max(1, Math.round((b - a) * f)),
        x = new OffscreenCanvas(W, H).getContext('2d', { willReadFrequently: true })!,
        y = new OffscreenCanvas(W, H).getContext('2d')!,
        out = new Uint8Array(W * H * n),
        one = sh.map((q) => ({ ...q, mode: 'add' as const }));
      for (let i = 0; i < n; i++) {
        drawMasks(x, y, one, clamp(toTimeline(c, a + i / f, F()) - c.start, 0, c.dur - 1), W, H);
        const d = x.getImageData(0, 0, W, H).data;
        for (let p = 0; p < W * H; p++) out[i * W * H + p] = d[p * 4];
      }
      const file: string = await call('fs:tmp', '.raw');
      tmp.push(file);
      await call('fs:write', file, out);
      masks.push({ raw: file, w: W, h: H, n, key: JSON.stringify(one.map((q) => ({ ...q, id: 0, name: 0 }))) });
    }
    const r = await call('vision:erase', {
      id: j,
      file: m.path,
      w: m.width,
      h: m.height,
      fps: m.fps,
      a,
      b,
      masks,
      grow,
      quality,
    });
    patchClips(
      'Erase object',
      [id],
      (q) => {
        q.erase = { on: true, a, b, path: r.path, hole: r.hole, from: mids };
        for (const x of q.masks)
          if (mids.includes(x.id)) {
            x.use = 'limit';
          }
      },
      false,
    );
    setUI({ maskView: 'off', maskTool: 'edit' });
    toast(
      r.real != null && r.real < 0.35
        ? 'Erased. Most of the area was never visible in this clip, so it was painted in. Check it closely.'
        : 'Erased',
      'ok',
    );
    return r;
  } catch (e: any) {
    if (!/Cancelled/.test(e.message)) toast(`Erasing failed: ${e.message}`, 'error');
  } finally {
    jobDrop(j);
    for (const f of tmp) void call('fs:rm', f).catch(() => 0);
  }
}
void ev;
void isAnim;
