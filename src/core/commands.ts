import type { Clip, Effect, ID, Param, Sequence, TextProps } from './types';
import * as O from './ops';
import {
  begin,
  commit,
  cancel,
  edit,
  editSeq,
  loadProject,
  playhead,
  proj,
  redo,
  seq,
  setSel,
  setUI,
  toast,
  ui,
  undo,
  usePlay,
  useStore,
  live,
  patchClips,
} from './store';
import { defGrade, defText, newClip, newProject, newSequence, newTrack, normalizeName, seqDuration, snapFps } from './factory';
import { clamp, ev, fpsVal, isAnim, setKey, shiftParam, sourceTime, uid } from './time';
import { EFFECT } from '../render/effects';
import { call, checkMedia, importDialog, importFiles, runJob, jobSet, jobDrop } from '../media/library';
import { renderPreviews } from '../render/previews';
import { pause, play, player, seek, seekSource, shuttle, sourceSeq, toggle, views, isPlaying } from '../render/engine';
export const selClips = () => {
  const s = seq(),
    ids = new Set(ui().sel);
  return O.allClips(s).filter((c) => ids.has(c.id));
};
export const primary = (kind: 'video' | 'audio' | 'caption' | null = null): Clip | null => {
  const s = seq();
  for (const id of ui().sel) {
    const f = O.find(s, id);
    if (f && (!kind || f.track.kind === kind)) return f.clip;
  }
  return null;
};
const fps = () => fpsVal(seq().fps);
export const pick = (ids: ID[]) => setSel(ui().linkSel ? [...O.linked(seq(), ids)] : ids);

// ---- timeline ---------------------------------------------------------------
export function splitAtPlayhead(all = false) {
  const f = playhead(),
    s = seq(),
    hit = O.allClips(s).filter((c) => f > c.start && f < O.end(c)),
    sel = new Set(ui().sel);
  let only = hit.filter((c) => sel.has(c.id));
  if (all || !only.length) only = all ? hit : hit.filter((c) => s.tracks.some((t) => t.target && t.clips.includes(c)));
  if (!only.length) return toast('Move the playhead over a clip to split it');
  editSeq('Split', (q) => {
    O.split(q, f, new Set(only.map((c) => c.id)));
  });
}
export function del(ripple = false) {
  const u = ui();
  if (u.selTrans) {
    const id = u.selTrans;
    editSeq('Delete transition', (s) => {
      for (const t of s.tracks) t.transitions = t.transitions.filter((x) => x.id !== id);
    });
    setUI({ selTrans: null });
    return;
  }
  if (u.focus === 'bin' && u.selMedia.length) return delMedia();
  if (!u.sel.length) return;
  const ids = new Set(u.sel);
  editSeq(ripple ? 'Ripple delete' : 'Delete', (s) => O.removeClips(s, ids, ripple));
  setSel([]);
}
export function delMedia() {
  const ids = new Set(ui().selMedia),
    used = Object.values(proj().sequences).some((s) => O.allClips(s).some((c) => ids.has(c.mediaId!)));
  const go = () => {
    edit('Remove media', (p) => {
      for (const s of Object.values(p.sequences)) {
        O.removeClips(
          s,
          new Set(
            O.allClips(s)
              .filter((c) => ids.has(c.mediaId!))
              .map((c) => c.id),
          ),
          false,
        );
      }
      for (const id of ids) delete p.media[id];
    });
    setUI({ selMedia: [], source: ids.has(ui().source!) ? null : ui().source });
  };
  used
    ? setUI({
        dialog: {
          type: 'confirm',
          data: {
            title: 'Remove media that is in use?',
            body: 'Clips made from it will be removed from every sequence. The original files stay on your computer.',
            ok: 'Remove',
            go,
          },
        },
      })
    : go();
}
export function mark(which: 'in' | 'out' | 'clear') {
  if (ui().focus === 'source' && ui().source) {
    const id = ui().source!,
      t = usePlay.getState().srcFrame / fpsVal(sourceSeq()!.s.fps),
      one = 1 / fpsVal(sourceSeq()!.s.fps);
    edit(
      'Set source range',
      (p) => {
        const m = p.media[id];
        if (which === 'clear') {
          delete m.markIn;
          delete m.markOut;
        } else if (which === 'in') {
          m.markIn = t;
          if (m.markOut != null && m.markOut <= t) delete m.markOut;
        } else {
          m.markOut = t + one;
          if (m.markIn != null && m.markIn >= t) delete m.markIn;
        }
      },
      true,
    );
    return;
  }
  const f = playhead();
  editSeq(
    'Set range',
    (s) => {
      if (which === 'clear') {
        delete s.markIn;
        delete s.markOut;
      } else if (which === 'in') {
        s.markIn = f;
        if (s.markOut != null && s.markOut <= f) delete s.markOut;
      } else {
        s.markOut = f + 1;
        if (s.markIn != null && s.markIn > f) delete s.markIn;
      }
    },
    true,
  );
}
export function editFromSource(mode: 'insert' | 'overwrite') {
  const id = ui().source || ui().selMedia[0],
    m = id && proj().media[id];
  if (!m) return toast('Open a clip in the source monitor first');
  if (m.sequenceId && O.contains(proj(), m.sequenceId, seq().id))
    return toast('A sequence cannot be placed inside itself', 'error');
  let ids: ID[] = [],
    e = 0;
  editSeq(mode === 'insert' ? 'Insert' : 'Overwrite', (s, p) => {
    const c = O.clipsFromMedia(p, s, p.media[m.id], playhead());
    ids = O.placeClips(s, c, mode);
    e = O.end((c.v || c.a)!);
  });
  setSel(ids);
  seek(e);
}
export function addAtPlayhead(ids: ID[], at = playhead(), v?: ID, a?: ID, mode: 'insert' | 'overwrite' | 'top' = 'top') {
  const s0 = seq(),
    first = !O.allClips(s0).length;
  const f0 = proj().media[ids[0]];
  const go = (match: boolean) => {
    let out: ID[] = [],
      t = at;
    editSeq(ids.length > 1 ? `Add ${ids.length} clips` : 'Add clip', (s, p) => {
      if (match && f0) {
        s.width = f0.width - (f0.width % 2);
        s.height = f0.height - (f0.height % 2);
        s.fps = snapFps(f0.fps);
      }
      for (const id of ids) {
        const m = p.media[id];
        if (!m || (m.sequenceId && O.contains(p, m.sequenceId, s.id))) continue;
        const c = O.clipsFromMedia(p, s, m, t);
        out.push(...O.placeClips(s, c, mode, v, a));
        t = O.end((c.v || c.a)!);
      }
    });
    setSel(out);
    if (first) fit();
  };
  if (
    first &&
    f0?.kind === 'video' &&
    f0.width &&
    (f0.width !== s0.width || f0.height !== s0.height || Math.abs(fpsVal(snapFps(f0.fps)) - fpsVal(s0.fps)) > 0.01)
  )
    setUI({ dialog: { type: 'match', data: { media: f0, go } } });
  else go(false);
}
export function nav(dir: 1 | -1) {
  const f = playhead(),
    s = seq(),
    pts = [
      ...new Set(
        s.tracks.filter((t) => t.target || t.kind === 'video').flatMap((t) => t.clips.flatMap((c) => [c.start, O.end(c)])),
      ),
    ]
      .concat(
        s.markers.map((m) => m.t),
        [0],
      )
      .sort((a, b) => a - b);
  const n = dir > 0 ? pts.find((x) => x > f) : [...pts].reverse().find((x) => x < f);
  if (n != null) seek(n);
}
export function step(n: number) {
  const u = ui();
  if (u.focus === 'source' && u.source) seekSource(usePlay.getState().srcFrame + n);
  else {
    if (isPlaying()) pause();
    seek(playhead() + n, true);
  }
}
export function nudge(n: number) {
  const ids = new Set(ui().sel);
  if (!ids.size) return step(n);
  editSeq(
    'Nudge',
    (s) => {
      O.moveClips(s, ids, n, { video: 0, audio: 0 });
    },
    true,
  );
}
export function trimToPlayhead(edge: 'in' | 'out', ripple = true) {
  const f = playhead(),
    s = seq();
  let ids = ui().sel.filter((id) => {
    const x = O.find(s, id);
    return x && f > x.clip.start && f < O.end(x.clip);
  });
  if (!ids.length) {
    const v = [...s.tracks].reverse().find((t) => t.kind === 'video' && t.target && O.clipAt(t, f));
    const c = v && O.clipAt(v, f);
    if (c) ids = [...O.linked(s, [c.id])];
  }
  if (!ids.length) return;
  const c = O.find(s, ids[0])!.clip,
    st = c.start;
  editSeq(edge === 'in' ? 'Trim start to playhead' : 'Trim end to playhead', (q, p) => {
    const d = edge === 'in' ? f - c.start : f - O.end(c);
    if (ripple) O.rippleTrim(p, q, new Set(ids), edge, d);
    else for (const id of ids) O.trimEdge(p, q, id, edge, d, 'normal');
  });
  if (edge === 'in' && ripple) seek(st);
}
export function addMarker() {
  const f = playhead();
  editSeq('Add marker', (s) => {
    if (!s.markers.some((m) => m.t === f)) s.markers.push({ id: uid(), t: f, dur: 0, name: '', color: '#f2c744', note: '' });
    s.markers.sort((a, b) => a.t - b.t);
  });
}
export function extractRange(liftOnly = false) {
  const s = seq();
  if (s.markIn == null || s.markOut == null) return toast('Set an in and out point first (I and O)');
  const [a, b] = [s.markIn, s.markOut];
  editSeq(liftOnly ? 'Lift range' : 'Extract range', (q) => {
    liftOnly ? O.lift(q, a, b) : O.extract(q, a, b);
    delete q.markIn;
    delete q.markOut;
  });
  seek(a);
}
export function defaultTransition(type = 'dissolve') {
  const s = seq(),
    f = playhead(),
    d = Math.round(fps() * 0.6);
  const ids = new Set(ui().sel);
  let n = 0;
  editSeq('Add transition', (q) => {
    for (const t of q.tracks) {
      if (t.locked || t.kind === 'caption') continue;
      t.clips.forEach((c, i) => {
        const nx = t.clips[i + 1],
          cut = O.end(c);
        const near = ids.size ? ids.has(c.id) : t.target && Math.abs(cut - f) < fps() / 2;
        if (!near && !(nx && ids.has(nx.id))) return;
        if (nx && nx.start === cut) {
          if (
            (ids.size < 2 || (ids.has(c.id) && ids.has(nx.id)) || Math.abs(cut - f) < fps() / 2) &&
            O.addTransition(q, t.id, t.kind === 'audio' ? 'xfade' : type, d, c.id, nx.id)
          )
            n++;
        }
      });
    }
  });
  if (!n) toast('Select two clips that touch, or park the playhead on a cut');
  void s;
}
let clipboard: { clips: { c: Clip; kind: string; track: number }[]; at: number } | null = null;
let attrs: Clip | null = null;
export function copy(cut = false) {
  const s = seq(),
    ids = new Set(ui().sel);
  const l = s.tracks.flatMap((t, ti) =>
    t.clips.filter((c) => ids.has(c.id)).map((c) => ({ c, kind: t.kind as string, track: ti })),
  );
  if (!l.length) return;
  clipboard = JSON.parse(JSON.stringify({ clips: l, at: Math.min(...l.map((x) => x.c.start)) }));
  attrs = clipboard!.clips[0].c;
  if (cut) del(false);
}
export function paste(insert = false) {
  if (!clipboard) return;
  const { clips, at } = clipboard,
    f = playhead(),
    len = Math.max(...clips.map((x) => O.end(x.c))) - at,
    out: ID[] = [];
  editSeq('Paste', (s) => {
    if (insert) O.insertGap(s, f, len);
    const map = new Map<ID, ID>();
    for (const { c, kind, track } of clips) {
      let t = s.tracks[track]?.kind === kind ? s.tracks[track] : s.tracks.find((x) => x.kind === kind && !x.locked);
      if (!t) {
        t = newTrack(kind as any, '');
        s.tracks.push(t);
        O.normalizeTracks(s);
      }
      if (t.locked) continue;
      const n = O.cloneClip(c);
      n.start = c.start - at + f;
      if (n.linkId) {
        if (!map.has(n.linkId)) map.set(n.linkId, uid());
        n.linkId = map.get(n.linkId);
      }
      O.carve(t, n.start, O.end(n), fps());
      t.clips.push(n);
      O.sortTrack(t);
      out.push(n.id);
    }
    O.healLinks(s);
    O.tidy(s);
  });
  setSel(out);
  seek(f + len);
}
export function pasteAttrs(what: Record<string, boolean>) {
  const a = attrs;
  if (!a) return;
  patchClips(
    'Paste attributes',
    ui().sel,
    (c) => {
      const k = JSON.parse(JSON.stringify(a)) as Clip;
      if (what.motion) {
        c.tf = { ...k.tf, opacity: c.tf.opacity };
        c.fit = k.fit;
      }
      if (what.opacity) {
        c.tf.opacity = k.tf.opacity;
        c.blend = k.blend;
      }
      if (what.effects) c.effects = k.effects.map((e) => ({ ...e, id: uid() }));
      if (what.grade) c.grade = k.grade;
      if (what.masks) c.masks = k.masks;
      if (what.audio) c.audio = { ...k.audio, fadeIn: c.audio.fadeIn, fadeOut: c.audio.fadeOut };
    },
    false,
  );
}
export const hasAttrs = () => !!attrs;
export function duplicate() {
  const ids = new Set(ui().sel);
  if (!ids.size) return;
  const l = selClips(),
    a = Math.min(...l.map((c) => c.start)),
    b = Math.max(...l.map(O.end));
  let out: ID[] = [];
  editSeq('Duplicate', (s) => {
    out = O.moveClips(s, ids, b - a, { video: 0, audio: 0 }, true);
  });
  setSel(out);
}
export function link(on: boolean) {
  const ids = ui().sel,
    id = uid();
  patchClips(
    on ? 'Link clips' : 'Unlink clips',
    ids,
    (c) => {
      if (on) c.linkId = id;
      else delete c.linkId;
    },
    false,
  );
}
export function nest() {
  const ids = new Set(ui().sel);
  if (!ids.size) return;
  edit('Nest clips', (p) => {
    O.nest(p, p.sequences[p.active], ids, `Nest ${p.seqOrder.length}`);
  });
  setSel([]);
}
export function enable() {
  const l = selClips();
  if (!l.length) return;
  const on = !l[0].enabled;
  patchClips(
    on ? 'Enable clip' : 'Disable clip',
    ui().sel,
    (c) => {
      c.enabled = on;
    },
    false,
  );
}
/** Hold the current frame for two seconds, pushing later clips along. */
export function freeze() {
  const f = playhead(),
    s = seq(),
    c =
      primary('video') ||
      s.tracks
        .filter((t) => t.kind === 'video')
        .map((t) => O.clipAt(t, f))
        .filter(Boolean)
        .pop();
  if (!c || c.type !== 'media' || f < c.start || f >= O.end(c)) return toast('Move the playhead over a video clip first');
  const len = Math.round(fps() * 2);
  editSeq('Freeze frame', (q) => {
    const x = O.find(q, c.id)!;
    const src = sourceTime(x.clip, f - x.clip.start, fps());
    O.insertGap(q, f, len);
    const base = x.track.clips.find((y) => y.id === c.id) || x.track.clips.find((y) => y.start === f + len)!;
    const h = O.cloneClip(base);
    h.start = f;
    h.dur = len;
    h.speed = 0;
    h.reverse = false;
    h.srcIn = src;
    delete h.linkId;
    h.name += ' (freeze)';
    O.carve(x.track, f, f + len, fps());
    x.track.clips.push(h);
    O.sortTrack(x.track);
    O.tidy(q);
  });
}
export function matchFrame() {
  const f = playhead(),
    c =
      primary('video') ||
      seq()
        .tracks.filter((t) => t.kind === 'video')
        .map((t) => O.clipAt(t, f))
        .filter(Boolean)
        .pop();
  if (!c?.mediaId) return;
  const t = sourceTime(c, f - c.start, fps());
  openSource(c.mediaId);
  const x = sourceSeq();
  if (x) seekSource(Math.floor(t * fpsVal(x.s.fps) + 0.01));
}
export function openSource(id: ID) {
  pause();
  setUI({ source: id, focus: 'source' });
  const m = proj().media[id],
    x = sourceSeq();
  usePlay.setState({ srcFrame: m.markIn && x ? Math.round(m.markIn * fpsVal(x.s.fps)) : 0 });
  views.source?.refresh();
}
export function addTrack(kind: 'video' | 'audio' | 'caption') {
  editSeq(`Add ${kind} track`, (s) => {
    s.tracks.push(newTrack(kind, kind === 'caption' ? 'Captions' : ''));
    O.normalizeTracks(s);
  });
}
export function removeTrack(id: ID) {
  editSeq('Delete track', (s) => {
    s.tracks = s.tracks.filter((t) => t.id !== id);
    O.normalizeTracks(s);
  });
}
export function addGenerated(
  type: 'text' | 'solid' | 'adjustment' | 'shape',
  extra: Partial<Clip> = {},
  at = playhead(),
  track?: ID,
) {
  const d = Math.round(fps() * (type === 'adjustment' ? 5 : 4));
  let ids: ID[] = [];
  editSeq(`Add ${type === 'text' ? 'title' : type}`, (s) => {
    const name = { text: 'Title', solid: 'Solid color', adjustment: 'Adjustment layer', shape: 'Shape' }[type];
    const c = newClip(type, at, d, {
      name,
      ...(type === 'text'
        ? { text: defText() }
        : type === 'solid'
          ? { color: '#2f6f8f' }
          : type === 'shape'
            ? {
                shape: {
                  shape: 'rect',
                  fill: '#f2c744',
                  stroke: '#ffffff',
                  strokeW: 0,
                  w: 600,
                  h: 300,
                  radius: 24,
                  fillOn: true,
                },
              }
            : {}),
      ...JSON.parse(JSON.stringify(extra)),
    });
    if (c.text) {
      const k = Math.min(s.width, s.height) / 1080;
      if (k !== 1) {
        c.text.style.size = Math.round(c.text.style.size * k);
        c.text.posX *= s.width / 1920;
        c.text.posY *= s.height / 1080;
      }
    }
    const vs = s.tracks.filter((t) => t.kind === 'video');
    const under = Math.max(-1, ...vs.map((t, i) => (O.overlapFree(t, at, at + d) ? -1 : i)));
    ids = O.placeClips(s, { v: c }, track ? 'overwrite' : 'top', track || vs[Math.min(vs.length - 1, under + 1)]?.id);
  });
  setSel(ids);
  setUI({ inspectorTab: type === 'text' ? 'text' : 'video' });
  return ids[0];
}
export function addEffect(type: string, ids = ui().sel) {
  const d = EFFECT[type];
  if (!d) return;
  const s = seq(),
    v = ids.filter((id) => O.find(s, id)?.track.kind === 'video');
  if (!v.length) return toast('Select a video clip first');
  patchClips(
    `Add ${d.name}`,
    v,
    (c) => {
      c.effects.push({
        id: uid(),
        type,
        enabled: true,
        params: Object.fromEntries(d.params.map((p) => [p.k, p.def as any])),
      } as Effect);
    },
    false,
  );
  setUI({ inspectorTab: 'effects' });
}
/** Write a value, adding a keyframe when the parameter is animated. */
export function setParam(label: string, get: (c: Clip) => any, key: string, v: number, ids = ui().sel) {
  const f = playhead();
  patchClips(label, ids, (c) => {
    const o = get(c);
    if (!o) return;
    o[key] = isAnim(o[key]) ? setKey(o[key], f - c.start, v) : v;
  });
}
export function toggleKey(label: string, get: (c: Clip) => any, key: string, id: ID) {
  const f = playhead();
  patchClips(
    label,
    [id],
    (c) => {
      const o = get(c),
        p: Param = o[key],
        t = f - c.start;
      if (!isAnim(p)) {
        o[key] = { k: [{ t, v: p, e: 'ease' }] };
        return;
      }
      const i = p.k.findIndex((k) => Math.abs(k.t - t) < 0.5);
      if (i >= 0) {
        const k = p.k.filter((_, j) => j !== i);
        o[key] = k.length ? { k } : p.k[i].v;
      } else o[key] = setKey(p, t, ev(p, t));
    },
    false,
  );
}
export function clearKeys(label: string, get: (c: Clip) => any, key: string, id: ID) {
  const f = playhead();
  patchClips(
    label,
    [id],
    (c) => {
      const o = get(c);
      o[key] = ev(o[key], f - c.start);
    },
    false,
  );
}
export function kenBurns() {
  const s = seq();
  patchClips(
    'Slow zoom',
    ui().sel.filter((id) => O.find(s, id)?.track.kind === 'video'),
    (c) => {
      const b = ev(c.tf.scale, 0);
      c.tf.scale = {
        k: [
          { t: 0, v: b, e: 'linear' },
          { t: c.dur, v: b * 1.12, e: 'linear' },
        ],
      };
    },
    false,
  );
}
export function ensureGrade(ids = ui().sel) {
  const s = seq(),
    need = ids.filter((id) => {
      const f = O.find(s, id);
      return f && f.track.kind === 'video' && !f.clip.grade;
    });
  if (need.length)
    patchClips(
      'Enable color',
      need,
      (c) => {
        c.grade = defGrade();
      },
      false,
    );
}
export function goTo() {
  setUI({ dialog: { type: 'goto' } });
}
export function selectAll() {
  setSel(O.allClips(seq()).map((c) => c.id));
}
export function selectForward(track = false) {
  const f = playhead(),
    s = seq(),
    l = s.tracks.filter((t) => !t.locked && (!track || t.target)).flatMap((t) => t.clips.filter((c) => O.end(c) > f));
  setSel(l.map((c) => c.id));
}
export function setSpeedPct(pct: number, ripple: boolean) {
  const ids = ui().sel;
  editSeq('Change speed', (s, p) => {
    for (const id of ids) O.setSpeed(p, s, id, pct / 100, ripple);
  });
}
// ---- sequences ---------------------------------------------------------------
export function newSeq(o: { name: string; width: number; height: number; fps: any }) {
  const s = newSequence(o.name, o.width, o.height, o.fps);
  edit('New sequence', (p) => {
    p.sequences[s.id] = s;
    p.seqOrder.push(s.id);
    p.active = s.id;
  });
  setSel([]);
  seek(0);
}
export function openSeq(id: ID) {
  if (proj().active === id) return;
  pause();
  useStore.setState((s) => ({
    project: { ...s.project, active: id },
    ui: { ...s.ui, sel: [], selTrans: null, scrollX: 0, multiview: false },
  }));
  usePlay.setState({ frame: 0 });
}
export function dupSeq(w?: number, h?: number, tag?: string) {
  const p0 = proj(),
    s = seq(),
    n = O.reframe(p0, s, w || s.width, h || s.height, `${s.name} ${tag || 'copy'}`);
  if (!w)
    n.tracks.forEach((t, i) =>
      t.clips.forEach((c, j) => {
        c.fit = s.tracks[i].clips[j].fit;
      }),
    );
  edit('Duplicate sequence', (p) => {
    p.sequences[n.id] = n;
    p.seqOrder.push(n.id);
    p.active = n.id;
  });
  setSel([]);
}
export function delSeq(id: ID) {
  const p = proj();
  if (p.seqOrder.length < 2) return toast('A project needs at least one sequence');
  edit('Delete sequence', (q) => {
    const ms = Object.values(q.media)
      .filter((m) => m.sequenceId === id)
      .map((m) => m.id);
    for (const s of Object.values(q.sequences))
      O.removeClips(
        s,
        new Set(
          O.allClips(s)
            .filter((c) => ms.includes(c.mediaId!))
            .map((c) => c.id),
        ),
        false,
      );
    ms.forEach((m) => delete q.media[m]);
    delete q.sequences[id];
    q.seqOrder = q.seqOrder.filter((x) => x !== id);
    if (q.active === id) q.active = q.seqOrder[0];
  });
}
export function seqAsMedia(id: ID): ID {
  const m = Object.values(proj().media).find((x) => x.sequenceId === id);
  if (m) return m.id;
  const n = O.seqMedia(proj().sequences[id]);
  edit(
    'Use sequence as clip',
    (p) => {
      p.media[n.id] = n;
    },
    true,
  );
  return n.id;
}
/** Line up angles by their sound and build a multicam clip. */
export async function makeMulticam(ids: ID[], name: string) {
  const p = proj(),
    st = useStore.getState().status,
    ms = ids.map((i) => p.media[i]),
    jid = uid();
  if (ms.some((m) => !m.hasAudio || !st[m.id]?.pcm))
    return toast('Every angle needs sound, and it must finish preparing first', 'error');
  jobSet({ id: jid, kind: 'sync', label: 'Matching angles by sound', state: 'run', progress: 0 });
  try {
    const off = [0],
      low: string[] = [];
    for (let i = 1; i < ms.length; i++) {
      const r = await player.call('align', { a: st[ms[0].id].pcm, da: ms[0].duration, b: st[ms[i].id].pcm, db: ms[i].duration });
      off.push(r.off);
      if (r.score < 6) low.push(ms[i].name);
      jobSet({ id: jid, progress: i / (ms.length - 1) });
    }
    const min = Math.min(...off),
      v0 = ms.find((m) => m.kind === 'video')!,
      s = newSequence(name, v0.width, v0.height, snapFps(v0.fps), ms.length, ms.length),
      F = fpsVal(s.fps);
    s.multicam = true;
    ms.forEach((m, i) => {
      const c = O.clipsFromMedia(p, s, m, 0, 0, m.duration),
        st0 = (off[i] - min) * F,
        start = Math.round(st0),
        frac = (start - st0) / F;
      for (const [k, x] of [
        ['video', c.v],
        ['audio', c.a],
      ] as const)
        if (x) {
          x.start = start;
          if (frac > 0) {
            x.srcIn = frac;
            x.dur = Math.max(1, x.dur - 1);
          }
          const t = s.tracks.filter((q) => q.kind === k)[i];
          t.clips.push(x);
          t.name = m.name.replace(/\.\w+$/, '');
        }
    });
    const mm = O.seqMedia(s, true);
    edit('Create multicam clip', (q) => {
      q.sequences[s.id] = s;
      q.media[mm.id] = mm;
    });
    setUI({ selMedia: [mm.id] });
    toast(
      low.length
        ? `Created, but check the sync of ${low.join(', ')}: the sound match was weak`
        : `${name} is ready in the media panel`,
      low.length ? 'error' : 'ok',
    );
  } catch (e: any) {
    toast(`Could not sync the angles: ${e.message}`, 'error');
  }
  jobDrop(jid);
}
/** Cut to another angle at the playhead; works while playing. */
export function switchAngle(n: number, cut = true) {
  const f = playhead(),
    s = seq();
  const hit = s.tracks.flatMap((t) =>
    t.locked
      ? []
      : t.clips.filter(
          (c) => c.mediaId && proj().media[c.mediaId]?.kind === 'multicam' && f >= c.start && f < O.end(c) && t.kind === 'video',
        ),
  );
  const c0 = hit[hit.length - 1];
  if (!c0 || n >= (proj().media[c0.mediaId!].angles?.length || 0) || c0.angle === n) return;
  editSeq(`Switch to angle ${n + 1}`, (q) => {
    let id = c0.id;
    if (cut && f > c0.start) {
      const r = O.split(q, f, new Set([c0.id]));
      if (r[0]) id = r[0];
    }
    const x = O.find(q, id);
    if (x) x.clip.angle = n;
  });
}
// ---- project files -------------------------------------------------------------
const base = (p: string) => p.split(/[\\/]/).pop()!,
  dir = (p: string) => p.slice(0, p.length - base(p).length);
const clean = () => {
  const p = proj();
  return JSON.stringify({ ...p, savedWith: 'Motion Picture Pro' });
};
export const setTitle = () => {
  const s = useStore.getState();
  void call('app:title', `${s.dirty ? '• ' : ''}${s.project.name} – Motion Picture Pro`);
};
export async function save(as = false): Promise<boolean> {
  const s = useStore.getState();
  let f = s.path;
  if (!f || as) {
    f = await call('dlg:save', {
      title: 'Save project',
      defaultPath: `${s.project.name}.mppro`,
      filters: [{ name: 'Motion Picture Pro project', extensions: ['mppro'] }],
    });
    if (!f) return false;
    useStore.setState((x) => ({ path: f, project: { ...x.project, name: base(f!).replace(/\.(mppro|rwproj)$/i, '') } }));
  }
  const at = proj();
  try {
    await call('fs:write', f, clean());
  } catch (e: any) {
    toast(`Could not save: ${e.message}`, 'error');
    return false;
  }
  useStore.setState((x) => ({ dirty: x.project !== at }));
  const g = await call('settings:get');
  await call('settings:set', { recent: [f, ...(g.recent || []).filter((x: string) => x !== f)].slice(0, 12) });
  setTitle();
  toast('Project saved', 'ok');
  return true;
}
export function guard(go: () => void) {
  if (!useStore.getState().dirty) return go();
  setUI({ dialog: { type: 'unsaved', data: { go } } });
}
export async function openFile(f: string, recovered = false) {
  try {
    const p = JSON.parse(await call('fs:read', f));
    if (!['motion-picture-pro', 'reelwright'].includes(p.app) || !p.sequences)
      throw new Error('This is not a Motion Picture Pro project');
    if (p.version > 1) throw new Error('This project was made with a newer version of Motion Picture Pro');
    p.app = 'motion-picture-pro';
    pause();
    const ms: any[] = Object.values(p.media).filter((m: any) => m.path),
      ok: boolean[] = await call(
        'fs:exists',
        ms.map((m) => m.path),
      );
    for (let i = 0; i < ms.length; i++)
      if (!ok[i]) {
        const sep = f.includes('\\') ? '\\' : '/',
          parts = ms[i].path.split(/[\\/]/),
          c = [dir(f) + parts.at(-1), dir(f) + parts.slice(-2).join(sep)],
          e: boolean[] = await call('fs:exists', c),
          k = e.indexOf(true);
        if (k >= 0) ms[i].path = c[k];
      }
    loadProject(p, recovered ? null : f);
    usePlay.setState({ frame: 0, srcFrame: 0 });
    if (recovered) useStore.setState({ dirty: true });
    setTitle();
    void checkMedia();
    if (!recovered) {
      const g = await call('settings:get');
      await call('settings:set', { recent: [f, ...(g.recent || []).filter((x: string) => x !== f)].slice(0, 12) });
    }
  } catch (e: any) {
    toast(`Could not open ${base(f)}: ${e.message}`, 'error');
  }
}
export const openProject = () =>
  guard(async () => {
    const f = await call('dlg:open', {
      title: 'Open project',
      properties: ['openFile'],
      filters: [{ name: 'Motion Picture Pro project', extensions: ['mppro', 'rwproj'] }],
    });
    if (f[0]) await openFile(f[0]);
  });
export const createProject = () =>
  guard(() => {
    pause();
    loadProject(newProject(), null);
    usePlay.setState({ frame: 0, srcFrame: 0 });
    setTitle();
    setUI({ dialog: { type: 'welcome' } });
  });
let autoFor: any = null;
export function startAutosave() {
  setInterval(async () => {
    const s = useStore.getState();
    if (!s.dirty || s.project === autoFor || s.base) return;
    autoFor = s.project;
    try {
      await call('auto:save', s.project.id, s.project.name, clean());
    } catch (e: any) {
      toast(`Autosave failed: ${e.message}`, 'error');
    }
  }, 45000);
}
// ---- derived media ---------------------------------------------------------------
export async function stabilize(id: ID, smoothing: number, zoom: boolean) {
  const f = O.find(seq(), id),
    m = f && proj().media[f.clip.mediaId!];
  if (!m?.path) return;
  const src = m.derivedFrom ? proj().media[m.derivedFrom] || m : m;
  try {
    const r = await runJob('stabilize', `Stabilizing ${src.name}`, src, { smoothing, zoom });
    await swapDerived(id, src.id, r.file, `${src.name} (stabilized)`, 0);
  } catch {
    /* reported */
  }
}
export async function smoothSlow(id: ID) {
  const f = O.find(seq(), id),
    m = f && proj().media[f.clip.mediaId!];
  if (!f || !m?.path) return;
  const c = f.clip,
    sp = typeof c.speed === 'number' ? c.speed : 0.5;
  if (sp >= 1) return toast('Slow the clip down first, then add smooth motion');
  const span = (c.dur / fps()) * sp,
    start = Math.max(0, c.srcIn - 0.5),
    target = Math.min(240, Math.round(fps() / sp));
  try {
    const r = await runJob('smooth', `Creating in-between frames for ${m.name}`, m, { start, dur: span + 1, fps: target });
    await swapDerived(id, m.id, r.file, `${m.name} (smooth ${target} fps)`, start);
  } catch {
    /* reported */
  }
}
async function swapDerived(clipId: ID, from: ID, file: string, name: string, off: number) {
  const ids = await importFiles([file]);
  const mid = ids[0];
  if (!mid) return;
  edit('Apply processed clip', (p) => {
    p.media[mid].name = name;
    p.media[mid].derivedFrom = from;
    for (const s of Object.values(p.sequences)) {
      const f = O.find(s, clipId);
      if (f) {
        f.clip.mediaId = mid;
        f.clip.srcIn = Math.max(0, f.clip.srcIn - off);
      }
    }
  });
}
export async function isolateVoice(id: ID) {
  const m = proj().media[id],
    st = useStore.getState().status[id];
  if (!st?.pcm) return toast('The sound for this clip is still being prepared');
  if (st.clean) return;
  const j = uid();
  jobSet({ id: j, kind: 'clean', label: `Isolating voice in ${m.name}`, state: 'run', mediaId: id });
  try {
    const out = await call('speech:clean', { id: j, pcm: st.pcm });
    useStore.setState((s) => ({ status: { ...s.status, [id]: { ...s.status[id], clean: out } } }));
  } catch (e: any) {
    toast(`Voice isolation failed: ${e.message}`, 'error');
  }
  jobDrop(j);
}
/** Quiet stretches of a clip, as timeline ranges ready to remove. */
export async function findSilence(
  id: ID,
  o: { threshold: number; min: number; pad: number; auto?: boolean },
): Promise<{ ranges: [number, number][]; threshold: number }> {
  const f = O.find(seq(), id);
  if (!f) return { ranges: [], threshold: o.threshold };
  const m = proj().media[f.clip.mediaId!],
    st = useStore.getState().status[m.id];
  if (!st?.pcm) throw new Error('The sound for this clip is still being prepared');
  const env: Float32Array = await envOf(m.id, st.pcm, m.duration),
    F = fps(),
    c = f.clip,
    n = c.dur;
  let th = o.threshold;
  if (o.auto) {
    const v = Array.from(env).sort((a, b) => a - b),
      lo = v[Math.floor(v.length * 0.1)],
      hi = v[Math.floor(v.length * 0.9)];
    th = Math.round(clamp(Math.max(lo + (hi - lo) * 0.35, hi - 32), -65, -18));
  }
  const out: [number, number][] = [];
  let st0 = -1;
  for (let i = 0; i <= n; i++) {
    let q = false;
    if (i < n) {
      const a = Math.floor(sourceTime(c, i, F) * 100),
        b = Math.max(a + 1, Math.floor(sourceTime(c, i + 1, F) * 100));
      q = true;
      for (let k = Math.min(a, b); k < Math.max(a, b); k++)
        if ((env[k] ?? -90) > th) {
          q = false;
          break;
        }
    }
    if (q && st0 < 0) st0 = i;
    if (!q && st0 >= 0) {
      let a = st0 === 0 ? 0 : st0 + Math.round(o.pad * F),
        b = i >= n ? n : i - Math.round(o.pad * F);
      if ((i - st0) / F >= o.min && b - a >= 2) out.push([c.start + a, c.start + b]);
      st0 = -1;
    }
  }
  return { ranges: out, threshold: th };
}
const envs = new Map<string, Promise<Float32Array>>();
export const envOf = (id: ID, pcm: string, dur: number) => {
  let p = envs.get(pcm);
  if (!p) {
    p = player.call('env', { path: pcm, dur });
    envs.set(pcm, p);
    p.catch(() => envs.delete(pcm));
  }
  void id;
  return p;
};
export function removeRanges(label: string, r: [number, number][]) {
  if (!r.length) return;
  editSeq(label, (s) => O.extractMany(s, r));
  setSel([]);
  const f = playhead();
  seek(f - r.reduce((a, [x, y]) => a + Math.max(0, Math.min(f, y) - x), 0));
}
void begin;
void commit;
void cancel;
void live;
void shiftParam;
void newClip;
void ensureT;
void normalizeName;
function ensureT(_: Sequence | TextProps) {}

export interface Cmd {
  id: string;
  label: string;
  group: string;
  keys: string[];
  run: () => void;
}
const T = (t: any) => () => setUI({ tool: t });
export const COMMANDS: Cmd[] = [
  { id: 'play', label: 'Play or pause', group: 'Playback', keys: ['Space'], run: () => toggle() },
  { id: 'jklJ', label: 'Shuttle backward', group: 'Playback', keys: ['J'], run: () => shuttle(-1) },
  { id: 'jklK', label: 'Stop', group: 'Playback', keys: ['K'], run: () => pause() },
  { id: 'jklL', label: 'Shuttle forward', group: 'Playback', keys: ['L'], run: () => shuttle(1) },
  { id: 'back1', label: 'Back one frame', group: 'Playback', keys: ['Left'], run: () => step(-1) },
  { id: 'fwd1', label: 'Forward one frame', group: 'Playback', keys: ['Right'], run: () => step(1) },
  { id: 'back10', label: 'Back ten frames', group: 'Playback', keys: ['Shift+Left'], run: () => step(-10) },
  { id: 'fwd10', label: 'Forward ten frames', group: 'Playback', keys: ['Shift+Right'], run: () => step(10) },
  { id: 'prevEdit', label: 'Previous edit', group: 'Playback', keys: ['Up'], run: () => nav(-1) },
  { id: 'nextEdit', label: 'Next edit', group: 'Playback', keys: ['Down'], run: () => nav(1) },
  {
    id: 'home',
    label: 'Go to start',
    group: 'Playback',
    keys: ['Home'],
    run: () => (ui().focus === 'source' ? seekSource(0) : seek(0)),
  },
  {
    id: 'end',
    label: 'Go to end',
    group: 'Playback',
    keys: ['End'],
    run: () => (ui().focus === 'source' && sourceSeq() ? seekSource(seqDuration(sourceSeq()!.s) - 1) : seek(seqDuration(seq()))),
  },
  { id: 'goto', label: 'Go to timecode', group: 'Playback', keys: ['Ctrl+G'], run: goTo },
  { id: 'loop', label: 'Loop playback', group: 'Playback', keys: ['Ctrl+L'], run: () => setUI({ loop: !ui().loop }) },
  { id: 'select', label: 'Selection tool', group: 'Tools', keys: ['V'], run: T('select') },
  { id: 'razor', label: 'Razor tool', group: 'Tools', keys: ['C'], run: T('razor') },
  { id: 'ripple', label: 'Ripple trim tool', group: 'Tools', keys: ['B'], run: T('ripple') },
  { id: 'roll', label: 'Roll trim tool', group: 'Tools', keys: ['N'], run: T('roll') },
  { id: 'slip', label: 'Slip tool', group: 'Tools', keys: ['Y'], run: T('slip') },
  { id: 'slide', label: 'Slide tool', group: 'Tools', keys: ['U'], run: T('slide') },
  { id: 'hand', label: 'Hand tool', group: 'Tools', keys: ['H'], run: T('hand') },
  { id: 'trackfwd', label: 'Select forward tool', group: 'Tools', keys: ['A'], run: T('trackfwd') },
  { id: 'split', label: 'Split at playhead', group: 'Editing', keys: ['Ctrl+K', 'S'], run: () => splitAtPlayhead() },
  { id: 'splitAll', label: 'Split all tracks', group: 'Editing', keys: ['Ctrl+Shift+K'], run: () => splitAtPlayhead(true) },
  { id: 'delete', label: 'Delete', group: 'Editing', keys: ['Delete', 'Backspace'], run: () => del() },
  { id: 'rdelete', label: 'Ripple delete', group: 'Editing', keys: ['Shift+Delete', 'Shift+Backspace'], run: () => del(true) },
  { id: 'trimIn', label: 'Ripple trim start to playhead', group: 'Editing', keys: ['Q'], run: () => trimToPlayhead('in') },
  { id: 'trimOut', label: 'Ripple trim end to playhead', group: 'Editing', keys: ['W'], run: () => trimToPlayhead('out') },
  { id: 'insert', label: 'Insert from source', group: 'Editing', keys: [','], run: () => editFromSource('insert') },
  { id: 'overwrite', label: 'Overwrite from source', group: 'Editing', keys: ['.'], run: () => editFromSource('overwrite') },
  { id: 'extract', label: 'Extract range', group: 'Editing', keys: ["'"], run: () => extractRange() },
  { id: 'lift', label: 'Lift range', group: 'Editing', keys: [';'], run: () => extractRange(true) },
  { id: 'nudgeL', label: 'Nudge left', group: 'Editing', keys: ['Alt+Left'], run: () => nudge(-1) },
  { id: 'nudgeR', label: 'Nudge right', group: 'Editing', keys: ['Alt+Right'], run: () => nudge(1) },
  { id: 'transition', label: 'Add cross dissolve', group: 'Editing', keys: ['Ctrl+D'], run: () => defaultTransition() },
  { id: 'freeze', label: 'Freeze frame', group: 'Editing', keys: ['Shift+F'], run: freeze },
  { id: 'nest', label: 'Nest selected clips', group: 'Editing', keys: ['Ctrl+Alt+N'], run: nest },
  { id: 'enable', label: 'Enable or disable clip', group: 'Editing', keys: ['Shift+E'], run: enable },
  { id: 'link', label: 'Link or unlink', group: 'Editing', keys: ['Ctrl+Alt+L'], run: () => link(!selClips()[0]?.linkId) },
  {
    id: 'speed',
    label: 'Clip speed',
    group: 'Editing',
    keys: ['Ctrl+R'],
    run: () => selClips().length && setUI({ dialog: { type: 'speed' } }),
  },
  { id: 'marker', label: 'Add marker', group: 'Editing', keys: ['M'], run: addMarker },
  { id: 'in', label: 'Set in point', group: 'Editing', keys: ['I'], run: () => mark('in') },
  { id: 'out', label: 'Set out point', group: 'Editing', keys: ['O'], run: () => mark('out') },
  { id: 'clearIO', label: 'Clear in and out', group: 'Editing', keys: ['Alt+X'], run: () => mark('clear') },
  { id: 'match', label: 'Match frame', group: 'Editing', keys: ['F'], run: matchFrame },
  { id: 'title', label: 'Add title', group: 'Editing', keys: ['Ctrl+T'], run: () => addGenerated('text') },
  { id: 'undo', label: 'Undo', group: 'General', keys: ['Ctrl+Z'], run: undo },
  { id: 'redo', label: 'Redo', group: 'General', keys: ['Ctrl+Shift+Z', 'Ctrl+Y'], run: redo },
  { id: 'cut', label: 'Cut', group: 'General', keys: ['Ctrl+X'], run: () => copy(true) },
  { id: 'copy', label: 'Copy', group: 'General', keys: ['Ctrl+C'], run: () => copy() },
  { id: 'paste', label: 'Paste', group: 'General', keys: ['Ctrl+V'], run: () => paste() },
  { id: 'pasteIns', label: 'Paste insert', group: 'General', keys: ['Ctrl+Shift+V'], run: () => paste(true) },
  {
    id: 'pasteAttr',
    label: 'Paste attributes',
    group: 'General',
    keys: ['Ctrl+Alt+V'],
    run: () => hasAttrs() && ui().sel.length && setUI({ dialog: { type: 'attrs' } }),
  },
  { id: 'dup', label: 'Duplicate', group: 'General', keys: ['Ctrl+Shift+D'], run: duplicate },
  { id: 'all', label: 'Select all', group: 'General', keys: ['Ctrl+A'], run: selectAll },
  {
    id: 'none',
    label: 'Clear selection',
    group: 'General',
    keys: ['Escape'],
    run: () => {
      setSel([]);
      setUI({ tool: 'select', selMask: null, pickColor: null });
    },
  },
  { id: 'save', label: 'Save project', group: 'General', keys: ['Ctrl+S'], run: () => void save() },
  { id: 'saveAs', label: 'Save project as', group: 'General', keys: ['Ctrl+Shift+S'], run: () => void save(true) },
  { id: 'open', label: 'Open project', group: 'General', keys: ['Ctrl+O'], run: () => void openProject() },
  { id: 'new', label: 'New project', group: 'General', keys: ['Ctrl+N'], run: () => createProject() },
  { id: 'import', label: 'Import media', group: 'General', keys: ['Ctrl+I'], run: () => void importDialog() },
  { id: 'export', label: 'Export', group: 'General', keys: ['Ctrl+M', 'Ctrl+E'], run: () => setUI({ workspace: 'deliver' }) },
  { id: 'help', label: 'Open the guide', group: 'General', keys: ['F1'], run: () => void call('help:open', '') },
  {
    id: 'renderPv',
    label: 'Render previews',
    group: 'Playback',
    keys: ['Enter'],
    run: () => void renderPreviews(seq().markIn != null || seq().markOut != null ? 'range' : 'heavy'),
  },
  {
    id: 'record',
    label: 'Record screen, webcam or voice',
    group: 'General',
    keys: ['Ctrl+Alt+R'],
    run: () => setUI({ dialog: { type: 'record' } }),
  },
  {
    id: 'snap',
    label: 'Snapping',
    group: 'View',
    keys: ['Shift+S'],
    run: () => {
      setUI({ snap: !ui().snap });
    },
  },
  { id: 'zin', label: 'Zoom in', group: 'View', keys: ['=', 'Shift+='], run: () => zoomBy(1.4) },
  { id: 'zout', label: 'Zoom out', group: 'View', keys: ['-'], run: () => zoomBy(1 / 1.4) },
  { id: 'zfit', label: 'Fit timeline', group: 'View', keys: ['\\', 'Shift+Z'], run: () => fit() },
  { id: 'full', label: 'Full screen', group: 'View', keys: ['F11'], run: () => void call('app:fullscreen') },
  {
    id: 'before',
    label: 'Compare with original',
    group: 'View',
    keys: ['Shift+D'],
    run: () => setUI({ compare: !ui().compare }),
  },
  { id: 'wEdit', label: 'Edit workspace', group: 'View', keys: ['Shift+1'], run: () => setUI({ workspace: 'edit' }) },
  { id: 'wColor', label: 'Color workspace', group: 'View', keys: ['Shift+2'], run: () => setUI({ workspace: 'color' }) },
  { id: 'wAudio', label: 'Audio workspace', group: 'View', keys: ['Shift+3'], run: () => setUI({ workspace: 'audio' }) },
  { id: 'wCap', label: 'Captions workspace', group: 'View', keys: ['Shift+4'], run: () => setUI({ workspace: 'captions' }) },
  { id: 'wDel', label: 'Deliver workspace', group: 'View', keys: ['Shift+5'], run: () => setUI({ workspace: 'deliver' }) },
  ...Array.from({ length: 9 }, (_, i) => ({
    id: `cam${i + 1}`,
    label: `Cut to camera angle ${i + 1}`,
    group: 'Multicam',
    keys: [String(i + 1)],
    run: () => switchAngle(i),
  })),
];
export const tlWidth = { w: 1000 };
export function zoomBy(k: number, anchor?: number) {
  const u = ui(),
    a = anchor ?? clamp(playhead() * u.zoom - u.scrollX, 0, tlWidth.w),
    f = (u.scrollX + a) / u.zoom,
    z = clamp(u.zoom * k, 0.005, 60);
  setUI({ zoom: z, scrollX: Math.max(0, f * z - a) });
}
export function fit() {
  const d = Math.max(1, seqDuration(seq()));
  setUI({ zoom: clamp((tlWidth.w - 60) / d, 0.005, 60), scrollX: 0 });
}
let map = new Map<string, Cmd>();
export let bindings: Record<string, string[]> = {};
export function bind(custom: Record<string, string[]> = {}) {
  bindings = Object.fromEntries(COMMANDS.map((c) => [c.id, custom[c.id] || c.keys]));
  map = new Map();
  for (const c of COMMANDS) for (const k of bindings[c.id]) if (!map.has(k)) map.set(k, c);
}
bind();
export function combo(e: KeyboardEvent): string {
  const N: Record<string, string> = { ' ': 'Space', ArrowLeft: 'Left', ArrowRight: 'Right', ArrowUp: 'Up', ArrowDown: 'Down' };
  let k = N[e.key] || e.key;
  const d = /^Digit(\d)$/.exec(e.code);
  if (d) k = d[1];
  else if (e.code === 'Equal') k = '=';
  else if (k.length === 1) k = k.toUpperCase();
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(k)) return '';
  return `${e.ctrlKey || e.metaKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${k}`;
}
export function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement;
  const typing =
    t.isContentEditable ||
    t.tagName === 'TEXTAREA' ||
    (t.tagName === 'INPUT' && !/range|checkbox|color/.test((t as HTMLInputElement).type));
  if (ui().dialog) return;
  const k = combo(e),
    c = map.get(k);
  if (!c) return;
  if (k === 'Enter' && /^(BUTTON|SELECT|INPUT|A)$/.test(t.tagName)) return;
  if (typing && !/^(Ctrl\+[SOEMI]|F11)$/.test(k)) return;
  e.preventDefault();
  if (t.tagName === 'BUTTON' || t.tagName === 'INPUT' || t.tagName === 'SELECT') t.blur();
  if (e.repeat && !/^(back|fwd|nudge|z|undo|redo|prev|next)/.test(c.id)) return;
  c.run();
}
