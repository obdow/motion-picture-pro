import { useEffect, useRef, useState } from 'react';
import type { Clip, Sequence, Track, Transition } from '../core/types';
import * as O from '../core/ops';
import * as C from '../core/commands';
import {
  begin,
  cancel,
  commit,
  editSeq,
  live,
  patchClips,
  playhead,
  proj,
  seq,
  setSel,
  setUI,
  toast,
  ui,
  usePlay,
  useStore,
  MenuItem,
} from '../core/store';
import { clamp, ev, fpsVal, isAnim, setKey, sourceTime, timecode, uid } from '../core/time';
import { getPeaks, importFiles, onAssets, thumb } from '../media/library';
import { seek, pause, isPlaying } from '../render/engine';
import { transRange } from '../render/plan';
import { AUDIO_TRANSITIONS, TRANSITION } from '../render/effects';
import { mediaDuration, seqDuration } from '../core/factory';
import { drag } from './dnd';
import { Icon } from './kit';
import { beatFrames, findBeatsFor, findSpeakers, shiftBeats } from '../core/smart';
import { usePv } from '../render/previews';

const RULER = 26,
  HEAD = 156,
  GAP = 2;
const VC = '#3f6b78',
  AC = '#456b4a',
  TC = '#6d5487',
  GC = '#7a6236',
  SC = '#5b4a76',
  CC = '#8a5a3a',
  NC = '#3d5a86';
export interface Row {
  t: Track;
  y: number;
  h: number;
}
/** Rows shown for the current workspace: Color keeps only pictures, Audio only sound. */
export function rows(s: Sequence): { list: Row[]; total: number; split: number } {
  const w = ui().workspace;
  let v = s.tracks.filter((t) => t.kind === 'video').reverse(),
    a = s.tracks.filter((t) => t.kind === 'audio'),
    c = s.tracks.filter((t) => t.kind === 'caption');
  if (w === 'color') {
    const f = v.filter((t) => t.clips.length);
    v = f.length ? f : v.slice(-1);
    a = [];
    c = [];
  }
  if (w === 'audio') {
    v = [];
    c = [];
  }
  let y = 0,
    split = 0;
  const list: Row[] = [];
  for (const t of [...c, ...v]) {
    list.push({ t, y, h: t.height });
    y += t.height + GAP;
  }
  split = y;
  y += 6;
  for (const t of a) {
    list.push({ t, y, h: t.height });
    y += t.height + GAP;
  }
  return { list, total: y + 40, split };
}
const snaps = (s: Sequence, skip: Set<string>, ph: number) => [...O.snapPoints(s, skip, ph), ...beatFrames(s)];
const color = (c: Clip, t: Track) => {
  if (c.label) return c.label;
  if (t.kind === 'caption') return CC;
  const m = c.mediaId ? proj().media[c.mediaId] : null;
  if (t.kind === 'audio') return AC;
  if (c.type === 'text' || c.type === 'shape') return TC;
  if (c.type === 'adjustment') return SC;
  if (c.type === 'solid') return GC;
  return m?.sequenceId ? NC : VC;
};
const GMAX = 12,
  GMIN = -48;
const gy = (db: number, h: number) => {
  const u = db >= 0 ? 0.62 + (0.38 * db) / GMAX : 0.62 * (1 - Math.min(1, db / GMIN)) ** 1.5;
  return h - 3 - u * (h - 20);
};
const yg = (y: number, h: number) => {
  const u = clamp((h - 3 - y) / (h - 20), 0, 1);
  return u >= 0.62 ? ((u - 0.62) / 0.38) * GMAX : u <= 0 ? -96 : GMIN * (1 - (u / 0.62) ** (1 / 1.5));
};
type Zone = 'body' | 'in' | 'out' | 'fadeIn' | 'fadeOut' | 'gain';
interface Hit {
  row: Row | null;
  clip?: Clip;
  zone?: Zone;
  trans?: Transition;
  tz?: 'in' | 'out' | 'body';
  f: number;
  ly: number;
  key?: number;
}

export function Timeline() {
  const cv = useRef<HTMLCanvasElement>(null),
    box = useRef<HTMLDivElement>(null),
    bar = useRef<HTMLDivElement>(null);
  const s = useStore((x) => x.project.sequences[x.project.active]),
    scrollY = useStore((x) => x.ui.scrollY),
    zoom = useStore((x) => x.ui.zoom),
    scrollX = useStore((x) => x.ui.scrollX);
  const st = useRef({
    w: 0,
    h: 0,
    dirty: true,
    snapAt: null as number | null,
    band: null as null | [number, number, number, number],
    ghost: null as null | { f: number; d: number; row: Row | null; label: string },
    hover: null as Hit | null,
    tip: null as null | { x: number; y: number; t: string },
    silent: null as null | [number, number][],
  });
  const mark = () => {
    st.current.dirty = true;
  };
  useEffect(() => {
    onAssets(mark);
    const un = [
      useStore.subscribe(mark),
      usePv.subscribe(mark),
      usePlay.subscribe((p, q) => {
        mark();
        if (p.playing && p.frame !== q.frame) follow(p.frame);
      }),
    ];
    const ro = new ResizeObserver(() => {
      const b = box.current!;
      st.current.w = b.clientWidth;
      st.current.h = b.clientHeight;
      C.tlWidth.w = b.clientWidth;
      mark();
    });
    ro.observe(box.current!);
    let raf = 0;
    const loop = () => {
      if (st.current.dirty) {
        st.current.dirty = false;
        draw();
      }
      raf = requestAnimationFrame(loop);
    };
    loop();
    (window as any).__silence = (r: any) => {
      st.current.silent = r;
      mark();
    };
    return () => {
      un.forEach((f) => f());
      ro.disconnect();
      cancelAnimationFrame(raf);
    };
  }, []);
  const follow = (f: number) => {
    const u = ui(),
      x = f * u.zoom - u.scrollX,
      w = st.current.w;
    if (x > w - 30 || x < 0) setUI({ scrollX: Math.max(0, f * u.zoom - w * 0.1) });
  };
  const X = (f: number) => f * ui().zoom - ui().scrollX,
    F = (x: number) => (x + ui().scrollX) / ui().zoom;

  function draw() {
    const c = cv.current!,
      { w, h } = st.current,
      d = devicePixelRatio || 1;
    if (!w || !h) return;
    if (c.width !== Math.round(w * d) || c.height !== Math.round(h * d)) {
      c.width = Math.round(w * d);
      c.height = Math.round(h * d);
      c.style.width = w + 'px';
      c.style.height = h + 'px';
    }
    const g = c.getContext('2d')!;
    g.setTransform(d, 0, 0, d, 0, 0);
    const s = seq(),
      u = ui(),
      P = proj(),
      R = rows(s),
      fps = fpsVal(s.fps),
      sel = new Set(u.sel);
    g.fillStyle = '#1c1c1c';
    g.fillRect(0, 0, w, h);
    g.font = '11px "IBM Plex Sans", "Segoe UI", sans-serif';
    g.textBaseline = 'middle';
    g.save();
    g.beginPath();
    g.rect(0, RULER, w, h - RULER);
    g.clip();
    g.translate(0, RULER - u.scrollY);
    for (const r of R.list) {
      g.fillStyle = r.t.locked ? '#202020' : '#262626';
      g.fillRect(0, r.y, w, r.h);
    }
    g.fillStyle = '#111';
    g.fillRect(0, R.split, w, 4);
    if (s.markIn != null || s.markOut != null) {
      const a = X(s.markIn ?? 0),
        b = X(s.markOut ?? seqDuration(s));
      g.fillStyle = 'rgba(242,199,68,.07)';
      g.fillRect(a, 0, b - a, R.total);
    }
    for (const r of R.list) {
      g.globalAlpha = r.t.muted && r.t.kind !== 'audio' ? 0.4 : r.t.muted ? 0.45 : 1;
      for (const k of r.t.clips) {
        const x = X(k.start),
          e = X(k.start + k.dur);
        if (e < -2 || x > w + 2) continue;
        clip(g, k, r, x, Math.max(1.5, e - x), sel.has(k.id), P, s, fps, w);
      }
      for (const t of r.t.transitions) {
        const q = transRange(r.t, t);
        if (!q) continue;
        const x = X(q[0]),
          e = X(q[1]);
        if (e < 0 || x > w) continue;
        const on = u.selTrans === t.id;
        g.fillStyle = on ? 'rgba(242,199,68,.55)' : 'rgba(225,225,225,.28)';
        g.fillRect(x, r.y + 1, e - x, r.h - 2);
        g.strokeStyle = on ? '#f2c744' : 'rgba(255,255,255,.55)';
        g.lineWidth = 1;
        g.strokeRect(x + 0.5, r.y + 1.5, e - x - 1, r.h - 3);
        g.beginPath();
        if (t.left && t.right) {
          g.moveTo(x, r.y + r.h - 2);
          g.lineTo(e, r.y + 2);
        } else if (t.right) {
          g.moveTo(x, r.y + r.h - 2);
          g.lineTo(e, r.y + 2);
        } else {
          g.moveTo(x, r.y + 2);
          g.lineTo(e, r.y + r.h - 2);
        }
        g.stroke();
      }
      g.globalAlpha = 1;
      if (r.t.locked) {
        g.save();
        g.beginPath();
        g.rect(0, r.y, w, r.h);
        g.clip();
        g.strokeStyle = 'rgba(255,255,255,.05)';
        g.lineWidth = 2;
        g.beginPath();
        for (let x = -r.h - (u.scrollX % 12); x < w; x += 12) {
          g.moveTo(x, r.y + r.h);
          g.lineTo(x + r.h, r.y);
        }
        g.stroke();
        g.restore();
      }
    }
    const S = st.current;
    if (S.silent) {
      g.fillStyle = 'rgba(214,72,60,.38)';
      for (const [a, b] of S.silent) g.fillRect(X(a), 0, Math.max(1, X(b) - X(a)), R.total);
    }
    if (S.ghost) {
      const G = S.ghost,
        y = G.row ? G.row.y : 0,
        hh = G.row ? G.row.h : 40;
      g.fillStyle = 'rgba(242,199,68,.25)';
      g.strokeStyle = '#f2c744';
      g.fillRect(X(G.f), y, Math.max(3, G.d * u.zoom), hh);
      g.strokeRect(X(G.f) + 0.5, y + 0.5, Math.max(3, G.d * u.zoom) - 1, hh - 1);
      g.fillStyle = '#fff';
      g.fillText(G.label, X(G.f) + 6, y + 10);
    }
    if (S.band) {
      const [a, b, x2, y2] = S.band;
      g.strokeStyle = '#f2c744';
      g.fillStyle = 'rgba(242,199,68,.1)';
      g.fillRect(a, b, x2 - a, y2 - b);
      g.strokeRect(a + 0.5, b + 0.5, x2 - a, y2 - b);
    }
    g.restore();
    // ruler
    g.fillStyle = '#232323';
    g.fillRect(0, 0, w, RULER);
    const steps = [1, 2, 5, 10, 15, 30]
        .filter((x) => x < fps)
        .concat([1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600].map((x) => x * Math.round(fps))),
      st0 = steps.find((x) => x * u.zoom >= 84) || 7200 * Math.round(fps),
      sub = st0 / (st0 % 5 === 0 ? 5 : st0 % 4 === 0 ? 4 : 2);
    g.strokeStyle = '#4a4a4a';
    g.fillStyle = '#a8a8a8';
    g.lineWidth = 1;
    g.beginPath();
    for (let f = Math.floor(F(0) / st0) * st0; f <= F(w); f += st0) {
      const x = Math.round(X(f)) + 0.5;
      g.moveTo(x, RULER - 11);
      g.lineTo(x, RULER);
      g.fillText(timecode(f, s.fps), x + 4, 9);
      for (let k = sub; k < st0 - 0.01; k += sub) {
        const q = Math.round(X(f + k)) + 0.5;
        g.moveTo(q, RULER - 5);
        g.lineTo(q, RULER);
      }
    }
    g.stroke();
    if (s.markIn != null || s.markOut != null) {
      const a = X(s.markIn ?? 0),
        b = X(s.markOut ?? seqDuration(s));
      g.fillStyle = 'rgba(242,199,68,.4)';
      g.fillRect(a, RULER - 4, b - a, 4);
      g.fillStyle = '#f2c744';
      if (s.markIn != null) g.fillRect(a, RULER - 12, 3, 12);
      if (s.markOut != null) g.fillRect(b - 3, RULER - 12, 3, 12);
    }
    {
      const pv = usePv.getState();
      if (pv.seqId === s.id)
        for (const c of pv.list) {
          const x = X(c.a),
            e = X(c.b);
          if (e < 0 || x > w || c.empty) continue;
          const ok = pv.have.has(c.key);
          if (!ok && !c.heavy) continue;
          g.fillStyle = ok ? '#4fae63' : '#c4553f';
          g.fillRect(x, RULER - 2, e - x, 2);
        }
    }
    for (const m of s.markers) {
      const x = X(m.t);
      if (x < -10 || x > w + 10) continue;
      g.fillStyle = m.color;
      g.beginPath();
      g.moveTo(x - 5, 13);
      g.lineTo(x + 5, 13);
      g.lineTo(x + 5, 20);
      g.lineTo(x, 25);
      g.lineTo(x - 5, 20);
      g.fill();
      g.globalAlpha = 0.25;
      g.fillRect(x, RULER, 1, h);
      g.globalAlpha = 1;
      if (m.name) {
        g.fillStyle = '#ddd';
        g.fillText(m.name, x + 8, 18);
      }
    }
    if (S.snapAt != null) {
      g.strokeStyle = '#ffffff';
      g.setLineDash([3, 3]);
      g.beginPath();
      g.moveTo(X(S.snapAt) + 0.5, RULER);
      g.lineTo(X(S.snapAt) + 0.5, h);
      g.stroke();
      g.setLineDash([]);
    }
    const px = Math.round(X(playhead()));
    if (px > -8 && px < w + 8) {
      g.fillStyle = '#f2c744';
      g.fillRect(px, 14, 1.5, h);
      g.beginPath();
      g.moveTo(px - 6, 2);
      g.lineTo(px + 7, 2);
      g.lineTo(px + 7, 11);
      g.lineTo(px + 0.5, 18);
      g.lineTo(px - 6, 11);
      g.fill();
    }
    if (S.tip) {
      g.font = '12px "IBM Plex Sans", sans-serif';
      const tw = g.measureText(S.tip.t).width + 14,
        tx = clamp(S.tip.x + 12, 2, w - tw - 2),
        ty = clamp(S.tip.y - 28, RULER, h - 24);
      g.fillStyle = '#0d0d0de8';
      g.beginPath();
      g.roundRect(tx, ty, tw, 22, 3);
      g.fill();
      g.fillStyle = '#fff';
      g.fillText(S.tip.t, tx + 7, ty + 11);
    }
    if (bar.current) {
      const total = Math.max(seqDuration(s) + (st.current.w / u.zoom) * 0.5, (u.scrollX + w) / u.zoom);
      bar.current.style.left = `${(u.scrollX / u.zoom / total) * 100}%`;
      bar.current.style.width = `${Math.max(2, (w / u.zoom / total) * 100)}%`;
    }
  }
  function clip(
    g: CanvasRenderingContext2D,
    k: Clip,
    r: Row,
    x: number,
    w: number,
    on: boolean,
    P: ReturnType<typeof proj>,
    s: Sequence,
    fps: number,
    W: number,
  ) {
    const y = r.y + 1,
      h = r.h - 2,
      m = k.mediaId ? P.media[k.mediaId] : null,
      zoom = ui().zoom,
      off = m && useStore.getState().status[m.id]?.offline;
    g.save();
    g.beginPath();
    g.rect(x, y, w, h);
    g.clip();
    g.globalAlpha *= k.enabled ? 1 : 0.35;
    g.fillStyle = off ? '#7a2f2a' : color(k, r.t);
    g.fillRect(x, y, w, h);
    const vis0 = Math.max(x, 0),
      vis1 = Math.min(x + w, W);
    if (r.t.kind === 'video' && m && !m.sequenceId && h > 34 && w > 12 && !off) {
      const th = h - 16,
        tw = (th * (m.width || 16)) / (m.height || 9),
        stepS = (tw / zoom / fps) * (typeof k.speed === 'number' ? Math.max(k.speed, 0.01) : 1);
      for (let i = Math.max(0, Math.floor((vis0 - x) / tw)); x + i * tw < vis1; i++) {
        const t = sourceTime(k, Math.min(k.dur - 1, ((i + 0.02) * tw) / zoom), fps),
          b = thumb(m, t, stepS);
        if (b) g.drawImage(b, x + i * tw, y + 16, tw, th);
      }
    }
    if (r.t.kind === 'audio' && m && w > 3) {
      const sp = useStore.getState().status[m.id],
        pk = getPeaks(sp?.peaks),
        H0 = h - 16,
        mid = y + 15 + H0 / 2;
      if (pk) {
        const gn = isAnim(k.audio.gain) ? null : 10 ** (k.audio.gain / 20),
          n = pk.length / 2;
        g.fillStyle = 'rgba(214,238,214,.82)';
        g.beginPath();
        const adv = 1;
        for (let px = Math.floor(vis0); px < vis1; px += adv) {
          const l0 = (px - x) / zoom,
            l1 = (px + adv - x) / zoom;
          let a = sourceTime(k, l0, fps) * 187.5,
            b = sourceTime(k, l1, fps) * 187.5;
          if (a > b) [a, b] = [b, a];
          let lo = 0,
            hi = 0;
          const i0 = Math.max(0, Math.floor(a)),
            i1 = Math.min(n - 1, Math.max(i0, Math.floor(b))),
            inc = Math.max(1, Math.floor((i1 - i0) / 24));
          for (let i = i0; i <= i1; i += inc) {
            if (pk[i * 2] < lo) lo = pk[i * 2];
            if (pk[i * 2 + 1] > hi) hi = pk[i * 2 + 1];
          }
          const q = gn ?? 10 ** (ev(k.audio.gain, l0) / 20);
          let fd = 1;
          if (k.audio.fadeIn && l0 < k.audio.fadeIn) fd = l0 / k.audio.fadeIn;
          if (k.audio.fadeOut && l0 > k.dur - k.audio.fadeOut) fd = Math.min(fd, (k.dur - l0) / k.audio.fadeOut);
          const A = Math.min(1, (hi / 127) * q * fd),
            B = Math.min(1, (-lo / 127) * q * fd);
          g.rect(px, mid - (A * H0) / 2, adv, Math.max(0.6, ((A + B) * H0) / 2));
        }
        g.fill();
      } else if (sp?.peaks === undefined && !m.sequenceId && !off && w > 90) {
        g.fillStyle = 'rgba(255,255,255,.4)';
        g.fillText('Preparing sound…', Math.max(x, 0) + 8, mid);
      }
      if (m.beats && k.enabled) {
        g.fillStyle = 'rgba(255,255,255,.75)';
        let last = -9;
        for (const b of m.beats.t) {
          if (b < k.srcIn) continue;
          const q = x + (typeof k.speed === 'number' && !k.reverse ? ((b - k.srcIn) * fps) / (k.speed || 1) : -1) * zoom;
          if (q > vis1) break;
          if (q < vis0 || q - last < 4) continue;
          last = q;
          g.fillRect(q, y + 15, 1, 5);
        }
      }
      if (h > 30) {
        g.strokeStyle = 'rgba(242,199,68,.75)';
        g.lineWidth = 1;
        g.beginPath();
        if (isAnim(k.audio.gain)) {
          for (let px = vis0; px <= vis1; px += 3) {
            const yy = y + gy(ev(k.audio.gain, (px - x) / zoom), h);
            px === vis0 ? g.moveTo(px, yy) : g.lineTo(px, yy);
          }
        } else {
          const yy = Math.round(y + gy(k.audio.gain, h)) + 0.5;
          g.moveTo(vis0, yy);
          g.lineTo(vis1, yy);
        }
        g.stroke();
        if (isAnim(k.audio.gain)) {
          g.fillStyle = '#f2c744';
          for (const q of k.audio.gain.k) g.fillRect(x + q.t * zoom - 3, y + gy(q.v, h) - 3, 6, 6);
        }
        g.strokeStyle = 'rgba(255,255,255,.7)';
        g.fillStyle = 'rgba(0,0,0,.35)';
        if (k.audio.fadeIn) {
          const q = k.audio.fadeIn * zoom;
          g.beginPath();
          g.moveTo(x, y + 15);
          g.lineTo(x + q, y + 15);
          g.lineTo(x, y + h);
          g.fill();
        }
        if (k.audio.fadeOut) {
          const q = k.audio.fadeOut * zoom;
          g.beginPath();
          g.moveTo(x + w, y + 15);
          g.lineTo(x + w - q, y + 15);
          g.lineTo(x + w, y + h);
          g.fill();
        }
        if (on && w > 24) {
          g.fillStyle = '#fff';
          for (const q of [x + k.audio.fadeIn * zoom, x + w - k.audio.fadeOut * zoom]) {
            g.beginPath();
            g.arc(clamp(q, x + 4, x + w - 4), y + 17, 3.5, 0, 7);
            g.fill();
          }
        }
      }
    }
    if (h > 18) {
      g.fillStyle = 'rgba(0,0,0,.28)';
      g.fillRect(x, y, w, 15);
    }
    if (w > 22) {
      const nm = r.t.kind === 'caption' || k.type === 'text' ? k.text?.text.replace(/\n/g, ' ') || k.name : k.name;
      let bx = Math.max(x, 0) + 5;
      g.fillStyle = '#fff';
      const bs: string[] = [];
      if (k.speed !== 1)
        bs.push(typeof k.speed === 'number' ? (k.speed === 0 ? 'Freeze' : `${Math.round(k.speed * 100)}%`) : 'Ramp');
      if (k.reverse) bs.push('Reversed');
      if (k.angle != null && m?.angles) bs.push(`Angle ${k.angle + 1}`);
      if (off) bs.push('Missing file');
      if (k.effects.some((e) => e.enabled) || k.grade?.enabled || k.masks.length || k.audio.fx.length) {
        g.fillStyle = '#f2c744';
        g.fillRect(bx, y + 4.5, 6, 6);
        bx += 11;
      }
      g.fillStyle = 'rgba(255,255,255,.95)';
      g.fillText((bs.length ? `[${bs.join(', ')}] ` : '') + nm, bx, y + (h > 18 ? 8 : h / 2));
    }
    if (on && k.type !== 'caption') {
      const ks = new Set<number>();
      const add = (p: any) => isAnim(p) && p.k.forEach((q) => ks.add(q.t));
      if (r.t.kind === 'video') {
        Object.values(k.tf).forEach(add);
        k.effects.forEach((e) => Object.values(e.params).forEach(add));
        add(k.speed);
        if (k.grade) Object.values(k.grade.primary).forEach(add);
        k.masks.forEach((q) => Object.values(q).forEach(add));
        g.fillStyle = '#f2c744';
        for (const t of ks) {
          const q = x + t * zoom;
          g.beginPath();
          g.moveTo(q, y + h - 9);
          g.lineTo(q + 4, y + h - 5);
          g.lineTo(q, y + h - 1);
          g.lineTo(q - 4, y + h - 5);
          g.fill();
        }
      }
    }
    g.restore();
    g.strokeStyle = on ? '#f2c744' : 'rgba(0,0,0,.55)';
    g.lineWidth = on ? 2 : 1;
    g.strokeRect(x + (on ? 1 : 0.5), y + (on ? 1 : 0.5), Math.max(1, w - (on ? 2 : 1)), h - (on ? 2 : 1));
  }
  function hit(x: number, y: number): Hit {
    const s = seq(),
      u = ui(),
      f = F(x),
      ly0 = y - RULER + u.scrollY,
      R = rows(s),
      row = R.list.find((r) => ly0 >= r.y && ly0 < r.y + r.h) || null,
      ly = row ? ly0 - row.y : 0;
    if (!row || y < RULER) return { row: y < RULER ? null : row, f, ly };
    for (const t of row.t.transitions) {
      const q = transRange(row.t, t);
      if (!q) continue;
      const a = X(q[0]),
        b = X(q[1]);
      if (x >= a - 2 && x <= b + 2) return { row, f, ly, trans: t, tz: x < a + 5 ? 'in' : x > b - 5 ? 'out' : 'body' };
    }
    let best: Clip | undefined;
    for (const c of row.t.clips) {
      const a = X(c.start),
        b = X(c.start + c.dur);
      if (x >= a - 3 && x <= b + 3) {
        best = c;
        if (x >= a && x < b) break;
      }
    }
    if (!best) return { row, f, ly };
    const c = best,
      a = X(c.start),
      b = X(c.start + c.dur),
      e = Math.min(8, (b - a) / 3);
    let zone: Zone = 'body';
    if (row.t.kind === 'audio' && row.h > 32 && u.sel.includes(c.id) && ly > 11 && ly < 24 && b - a > 24) {
      if (Math.abs(x - clamp(a + c.audio.fadeIn * u.zoom, a + 4, b - 4)) < 7) return { row, f, ly, clip: c, zone: 'fadeIn' };
      if (Math.abs(x - clamp(b - c.audio.fadeOut * u.zoom, a + 4, b - 4)) < 7) return { row, f, ly, clip: c, zone: 'fadeOut' };
    }
    if (x < a + e) zone = 'in';
    else if (x > b - e) zone = 'out';
    else if (row.t.kind === 'audio' && row.h > 32) {
      if (isAnim(c.audio.gain)) {
        const i = c.audio.gain.k.findIndex(
          (q) => Math.abs(a + q.t * u.zoom - x) < 6 && Math.abs(gy(q.v, row.h - 2) + 1 - ly) < 7,
        );
        if (i >= 0) return { row, f, ly, clip: c, zone: 'gain', key: i };
      }
      if (Math.abs(gy(ev(c.audio.gain, f - c.start), row.h - 2) + 1 - ly) < 4) zone = 'gain';
    }
    return { row, f, ly, clip: c, zone };
  }
  /** Snap a set of moving edges to nearby cut points. Returns the adjusted delta. */
  function snapDelta(d: number, edges: number[], pts: number[], noSnap: boolean): number {
    st.current.snapAt = null;
    if (!ui().snap || noSnap) return d;
    const tol = 8 / ui().zoom;
    let best = tol,
      out = d;
    for (const e of edges)
      for (const p of pts) {
        const q = Math.abs(e + d - p);
        if (q < best) {
          best = q;
          out = p - e;
          st.current.snapAt = p;
        }
      }
    return out;
  }

  function down(e: React.PointerEvent) {
    if (e.button === 2) return;
    const b = cv.current!.getBoundingClientRect(),
      x0 = e.clientX - b.left,
      y0 = e.clientY - b.top;
    const cap = e.currentTarget as HTMLElement;
    cap.setPointerCapture(e.pointerId);
    const u = ui();
    setUI({ focus: 'timeline' });
    const s = seq(),
      fps = fpsVal(s.fps);
    const S = st.current;
    const run = (move: (x: number, y: number, ev: PointerEvent) => void, up?: (moved: boolean) => void) => {
      let moved = false,
        last: PointerEvent | null = null,
        tm: any = 0;
      const mv = (ev: PointerEvent) => {
        const x = ev.clientX - b.left,
          y = ev.clientY - b.top;
        if (!moved && Math.abs(x - x0) + Math.abs(y - y0) < 3) return;
        moved = true;
        last = ev;
        move(x, y, ev);
        mark();
        if (!tm)
          tm = setInterval(() => {
            if (!last) return;
            const q = last.clientX - b.left,
              w = S.w;
            const v = q < 20 ? -14 : q > w - 20 ? 14 : 0;
            if (v) {
              setUI({ scrollX: Math.max(0, ui().scrollX + v) });
              move(q, last.clientY - b.top, last);
              mark();
            }
          }, 30);
      };
      const end = () => {
        clearInterval(tm);
        cap.removeEventListener('pointermove', mv);
        cap.removeEventListener('pointerup', end);
        cap.removeEventListener('pointercancel', end);
        window.removeEventListener('keydown', esc, true);
        S.snapAt = null;
        S.tip = null;
        S.band = null;
        up?.(moved);
        mark();
      };
      const esc = (k: KeyboardEvent) => {
        if (k.key === 'Escape') {
          k.stopPropagation();
          cancel();
          up = undefined;
          end();
        }
      };
      cap.addEventListener('pointermove', mv);
      cap.addEventListener('pointerup', end);
      cap.addEventListener('pointercancel', end);
      window.addEventListener('keydown', esc, true);
    };
    if (e.button === 1 || u.tool === 'hand') {
      const sx = u.scrollX,
        sy = u.scrollY;
      return run((x, y) => setUI({ scrollX: Math.max(0, sx - (x - x0)), scrollY: clampY(sy - (y - y0)) }));
    }
    if (y0 < RULER) {
      const mk = s.markers.find((m) => Math.abs(X(m.t) - x0) < 6 && y0 > 11);
      if (mk && !e.shiftKey) {
        begin('Move marker');
        const pts = snaps(s, new Set(), playhead());
        return run(
          (x, _y, ev) => {
            const d = snapDelta(Math.round(F(x)) - mk.t, [mk.t], pts, ev.ctrlKey);
            live((q) => {
              q.markers.find((m) => m.id === mk.id)!.t = Math.max(0, mk.t + d);
            });
          },
          (m) => {
            commit();
            if (!m) seek(mk.t);
          },
        );
      }
      if (isPlaying()) pause();
      const go = (x: number, ev: { ctrlKey: boolean }) => {
        let f = Math.max(0, Math.round(F(x)));
        if (ev.ctrlKey || e.shiftKey) f += snapDelta(0, [f], snaps(s, new Set(), -1), false);
        seek(f, true);
      };
      go(x0, e);
      let sel = false;
      return run(
        (x, _y, ev) => {
          sel = true;
          go(x, ev);
        },
        () => {
          void sel;
        },
      );
    }
    const H = hit(x0, y0),
      tool = u.tool;
    if (H.row?.t.locked && !e.shiftKey) {
      setSel([]);
      return;
    }
    if (H.trans && tool === 'select') {
      const t = H.trans,
        tr = H.row!.t;
      setUI({ selTrans: t.id, sel: [] });
      if (H.tz === 'body') return;
      begin('Change transition length');
      const both = !!(t.left && t.right);
      return run((x) => {
        const d = Math.round((x - x0) / ui().zoom) * (H.tz === 'in' ? -1 : 1) * (both ? 2 : 1);
        live((q) => {
          const y = q.tracks.find((k) => k.id === tr.id)!.transitions.find((k) => k.id === t.id)!;
          y.dur = Math.max(2, t.dur + d);
          O.tidy(q);
          S.tip = { x, y: y0, t: `${(y.dur / fps).toFixed(2)} s` };
        });
      }, commit);
    }
    const c = H.clip;
    if (tool === 'razor') {
      if (c) {
        const f = Math.round(H.f) + snapDelta(0, [Math.round(H.f)], [playhead()], e.ctrlKey);
        S.snapAt = null;
        editSeq('Split', (q) => {
          O.split(q, f, e.shiftKey ? undefined : u.linkSel ? O.linked(s, [c.id]) : new Set([c.id]));
        });
      }
      return;
    }
    if (tool === 'trackfwd') {
      const f = H.f,
        l = s.tracks
          .filter((t) => !t.locked && (!e.shiftKey || t === H.row?.t))
          .flatMap((t) => t.clips.filter((k) => O.end(k) > f));
      setSel(l.map((k) => k.id));
      if (!l.length) return;
    }
    if (!c) {
      const add = e.shiftKey ? u.sel : [];
      if (!add.length) setSel([]);
      const oy = RULER - u.scrollY;
      return run(
        (x, y) => {
          const a = Math.min(x0, x),
            z = Math.max(x0, x),
            t = Math.min(y0, y) - oy,
            bt = Math.max(y0, y) - oy;
          S.band = [a, t, z, bt];
          const f0 = F(a),
            f1 = F(z);
          C.pick([
            ...add,
            ...rows(seq())
              .list.filter((r) => r.y < bt && r.y + r.h > t && !r.t.locked)
              .flatMap((r) => r.t.clips.filter((k) => k.start < f1 && O.end(k) > f0).map((k) => k.id)),
          ]);
        },
        (m) => {
          if (!m && !e.shiftKey) {
            /* plain click clears */
          }
        },
      );
    }
    const alone = e.altKey && !e.ctrlKey;
    const was = u.sel.includes(c.id);
    if (tool !== 'trackfwd') {
      if (e.shiftKey || e.ctrlKey) {
        const g = O.linked(s, [c.id]);
        if (was && H.zone === 'body') {
          setSel(u.sel.filter((i) => !g.has(i)));
          return;
        }
        setSel([...new Set([...u.sel, ...(u.linkSel ? g : [c.id])])]);
      } else if (!was || alone) alone ? setSel([c.id]) : C.pick([c.id]);
    }
    const ids = new Set(ui().sel),
      group = u.linkSel && !alone ? O.linked(s, [c.id]) : new Set([c.id]);
    if (H.zone === 'fadeIn' || H.zone === 'fadeOut') {
      const k = H.zone;
      begin(k === 'fadeIn' ? 'Fade in' : 'Fade out');
      return run(
        (x) =>
          live((q) => {
            const y = O.find(q, c.id)!.clip,
              v = clamp(Math.round(k === 'fadeIn' ? F(x) - c.start : O.end(c) - F(x)), 0, c.dur);
            y.audio[k] = v;
            S.tip = { x, y: y0, t: `${(v / fps).toFixed(2)} s` };
          }),
        commit,
      );
    }
    if (H.zone === 'gain' && tool === 'select') {
      begin('Adjust volume');
      const hh = H.row!.h - 2,
        g0 = c.audio.gain,
        lf = Math.round(H.f - c.start);
      if ((e.ctrlKey || e.altKey) && H.key == null) {
        live((q) => {
          const y = O.find(q, c.id)!.clip;
          y.audio.gain = setKey(y.audio.gain, lf, ev(g0, lf), 'linear');
        });
        commit();
        return;
      }
      if ((e.ctrlKey || e.altKey) && H.key != null && isAnim(g0)) {
        live((q) => {
          const y = O.find(q, c.id)!.clip,
            k = g0.k.filter((_, i) => i !== H.key);
          y.audio.gain = k.length ? { k } : g0.k[0].v;
        });
        commit();
        return;
      }
      const y00 = gy(ev(g0, H.key != null && isAnim(g0) ? g0.k[H.key].t : lf), hh);
      return run(
        (x, y) =>
          live((q) => {
            const k = O.find(q, c.id)!.clip;
            let v = yg(y00 + (y - y0), hh);
            if (Math.abs(v) < 0.6) v = 0;
            v = Math.round(v * 10) / 10;
            const v0 = ev(g0, lf);
            if (H.key != null && isAnim(g0)) {
              const t = Math.round(g0.k[H.key].t + (x - x0) / ui().zoom),
                kk = g0.k.map((z, i) => (i === H.key ? { ...z, v, t } : z)).sort((a, b2) => a.t - b2.t);
              k.audio.gain = { k: kk };
            } else k.audio.gain = isAnim(g0) ? { k: g0.k.map((z) => ({ ...z, v: clamp(z.v + v - v0, -96, 12) })) } : v;
            S.tip = { x, y, t: `${v > 0 ? '+' : ''}${v.toFixed(1)} dB` };
          }),
        commit,
      );
    }
    const pts = snaps(s, group, playhead()).filter((p) => p !== -1);
    if (tool === 'slip' || tool === 'slide') {
      begin(tool === 'slip' ? 'Slip' : 'Slide');
      return run((x) => {
        const d = Math.round((x - x0) / ui().zoom);
        live((q, p) => {
          for (const id of group) tool === 'slip' ? O.slip(p, q, id, d) : O.slide(p, q, id, d);
        });
        S.tip = { x, y: y0, t: `${d > 0 ? '+' : ''}${timecode(d, s.fps)}` };
      }, commit);
    }
    const zone =
      H.zone === 'in' || H.zone === 'out'
        ? H.zone
        : tool === 'ripple' || tool === 'roll'
          ? H.f - c.start < c.dur / 2
            ? 'in'
            : 'out'
          : null;
    if (zone && tool !== 'trackfwd') {
      const edge = zone,
        md = tool === 'ripple' || (tool === 'select' && e.ctrlKey) ? 'ripple' : tool === 'roll' ? 'roll' : 'normal',
        at = edge === 'in' ? c.start : O.end(c);
      begin({ normal: 'Trim', ripple: 'Ripple trim', roll: 'Roll edit' }[md]);
      return run((x, _y, ev2) => {
        const d = Math.round(snapDelta((x - x0) / ui().zoom, [at], pts, ev2.shiftKey));
        let r = 0;
        live((q, p) => {
          if (md === 'ripple') r = O.rippleTrim(p, q, group, edge, d);
          else
            for (const id of group) {
              const o = O.find(s, id)!.clip;
              if ((edge === 'in' ? o.start : O.end(o)) === at) r = O.trimEdge(p, q, id, edge, d, md);
            }
        });
        const n = O.find(seq(), c.id)?.clip;
        S.tip = { x, y: y0, t: `${r > 0 ? '+' : ''}${timecode(r, s.fps)}   ${n ? timecode(n.dur, s.fps) : ''}` };
        if (!usePlay.getState().playing && n) {
          /* picture follows through the store subscription */
        }
      }, commit);
    }
    // move
    begin(e.altKey ? 'Duplicate' : 'Move');
    const sel = [...ids].map((id) => O.find(s, id)!).filter(Boolean),
      edges = sel.flatMap((z) => [z.clip.start, O.end(z.clip)]),
      mpts = snaps(s, ids, playhead()),
      R0 = rows(s),
      row0 = H.row!,
      same = R0.list.filter((r) => r.t.kind === row0.t.kind);
    let dupIds: string[] | null = null;
    return run(
      (x, y, ev2) => {
        let d = Math.round(snapDelta((x - x0) / ui().zoom, edges, mpts, ev2.shiftKey));
        const ly = y - RULER + ui().scrollY;
        let k = same.findIndex((r) => ly < r.y + r.h + GAP);
        if (k < 0) k = same.length - 1;
        const kd = s.tracks.filter((z) => z.kind === row0.t.kind),
          dt = kd.findIndex((z) => z.id === same[k].t.id) - kd.findIndex((z) => z.id === row0.t.id);
        live((q) => {
          const out = O.moveClips(
            q,
            ids,
            d,
            { video: row0.t.kind === 'video' ? dt : 0, audio: row0.t.kind === 'audio' ? dt : 0 },
            e.altKey,
          );
          if (e.altKey) dupIds = out;
        });
        S.tip = { x, y, t: timecode(c.start + d, s.fps) };
      },
      (m) => {
        commit();
        if (dupIds) setSel(dupIds);
        if (!m && !e.shiftKey && !e.ctrlKey && was && !alone) C.pick([c.id]);
      },
    );
  }
  const clampY = (y: number) => clamp(y, 0, Math.max(0, rows(seq()).total - (st.current.h - RULER)));
  function hover(e: React.PointerEvent) {
    if (e.buttons) return;
    const b = cv.current!.getBoundingClientRect(),
      H = hit(e.clientX - b.left, e.clientY - b.top),
      t = ui().tool;
    let c = 'default';
    if (t === 'razor') c = 'crosshair';
    else if (t === 'hand') c = 'grab';
    else if (t === 'slip' || t === 'slide') c = 'ew-resize';
    else if (H.trans) c = H.tz === 'body' ? 'pointer' : 'col-resize';
    else if (H.zone === 'in' || H.zone === 'out') c = 'col-resize';
    else if (H.zone === 'gain') c = 'ns-resize';
    else if (H.zone === 'fadeIn' || H.zone === 'fadeOut') c = 'ew-resize';
    cv.current!.style.cursor = c;
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    const u = ui(),
      b = cv.current!.getBoundingClientRect();
    if (e.ctrlKey || e.altKey) C.zoomBy(Math.exp(-e.deltaY * 0.0022), e.clientX - b.left);
    else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY))
      setUI({ scrollX: Math.max(0, u.scrollX + (e.deltaX || e.deltaY)) });
    else if (rows(seq()).total > st.current.h - RULER) setUI({ scrollY: clampY(u.scrollY + e.deltaY) });
    else setUI({ scrollX: Math.max(0, u.scrollX + e.deltaY) });
  }
  useEffect(() => {
    const el = box.current!;
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, []);
  function menu(e: React.MouseEvent) {
    e.preventDefault();
    const b = cv.current!.getBoundingClientRect(),
      x = e.clientX - b.left,
      y = e.clientY - b.top,
      H = hit(x, y),
      K = (id: string) => C.bindings[id]?.[0];
    let items: MenuItem[] = [];
    const s = seq();
    if (y < RULER) {
      const m = s.markers.find((q) => Math.abs(X(q.t) - x) < 7);
      items = m
        ? [
            { label: 'Edit marker…', on: () => setUI({ dialog: { type: 'marker', data: { id: m.id } } }) },
            {
              label: 'Delete marker',
              on: () =>
                editSeq('Delete marker', (q) => {
                  q.markers = q.markers.filter((z) => z.id !== m.id);
                }),
            },
          ]
        : [
            {
              label: 'Set in point',
              key: K('in'),
              on: () => {
                seek(F(x));
                C.mark('in');
              },
            },
            {
              label: 'Set out point',
              key: K('out'),
              on: () => {
                seek(F(x));
                C.mark('out');
              },
            },
            { label: 'Clear in and out', key: K('clearIO'), on: () => C.mark('clear') },
            { sep: true },
            {
              label: 'Add marker here',
              on: () => {
                seek(F(x));
                C.addMarker();
              },
            },
            {
              label: 'Clear all markers',
              disabled: !s.markers.length,
              on: () =>
                editSeq('Clear markers', (q) => {
                  q.markers = [];
                }),
            },
          ];
    } else if (H.trans) {
      const t = H.trans,
        tr = H.row!.t;
      setUI({ selTrans: t.id, sel: [] });
      const list = tr.kind === 'audio' ? AUDIO_TRANSITIONS : Object.values(TRANSITION);
      items = [
        { label: 'Delete transition', key: K('delete'), on: () => C.del() },
        { sep: true },
        ...list.map((d) => ({
          label: d.name,
          checked: d.type === t.type,
          on: () =>
            editSeq('Change transition', (q) => {
              const z = q.tracks.find((k) => k.id === tr.id)!.transitions.find((k) => k.id === t.id)!;
              z.type = d.type;
              z.params = {};
            }),
        })),
      ];
    } else if (H.clip) {
      if (!ui().sel.includes(H.clip.id)) C.pick([H.clip.id]);
      const c = H.clip,
        m = c.mediaId ? proj().media[c.mediaId] : null,
        vid = H.row!.t.kind === 'video';
      items = [
        { label: 'Cut', key: K('cut'), on: () => C.copy(true) },
        { label: 'Copy', key: K('copy'), on: () => C.copy() },
        {
          label: 'Paste attributes…',
          key: K('pasteAttr'),
          disabled: !C.hasAttrs(),
          on: () => setUI({ dialog: { type: 'attrs' } }),
        },
        { label: 'Duplicate', key: K('dup'), on: C.duplicate },
        { label: 'Delete', key: K('delete'), on: () => C.del() },
        { label: 'Ripple delete', key: K('rdelete'), on: () => C.del(true) },
        { sep: true },
        { label: 'Split at playhead', key: K('split'), on: () => C.splitAtPlayhead() },
        {
          label: 'Speed…',
          key: K('speed'),
          disabled: c.type !== 'media' || m?.kind === 'image',
          on: () => setUI({ dialog: { type: 'speed' } }),
        },
        ...(vid
          ? [
              {
                label: 'Freeze frame here',
                key: K('freeze'),
                disabled: c.type !== 'media',
                on: () => {
                  seek(F(x));
                  C.freeze();
                },
              },
              {
                label: 'Stabilize…',
                disabled: !m?.path || m.kind !== 'video',
                on: () => setUI({ dialog: { type: 'stabilize', data: { id: c.id } } }),
              },
            ]
          : []),
        ...(vid && m?.kind === 'video' && m.path
          ? [
              { label: 'Remove background…', on: () => setUI({ dialog: { type: 'matte', data: { id: c.id } } }) },
              { label: 'Follow the subject…', on: () => setUI({ dialog: { type: 'reframe', data: { id: c.id } } }) },
              { label: 'Find shots…', on: () => setUI({ dialog: { type: 'shots', data: { id: c.id } } }) },
            ]
          : []),
        ...(!vid && m?.path && m.hasAudio
          ? [
              { label: m.beats ? 'Find the beat again' : 'Find the beat', on: () => void findBeatsFor(m.id) },
              ...(m.beats ? [{ label: 'Shift beats by half a beat', on: () => shiftBeats(m.id) }] : []),
              { label: 'Find speakers', on: () => void findSpeakers([m.id]) },
            ]
          : []),
        {
          label: 'Remove silence…',
          disabled: !m?.hasAudio || !!m.sequenceId,
          on: () => {
            const a =
              H.row!.t.kind === 'audio'
                ? c
                : O.allClips(s).find(
                    (z) => z.linkId === c.linkId && s.tracks.some((t) => t.kind === 'audio' && t.clips.includes(z)),
                  );
            if (a) setUI({ dialog: { type: 'silence', data: { id: a.id } } });
            else toast('This clip has no linked sound');
          },
        },
        { sep: true },
        { label: c.enabled ? 'Disable' : 'Enable', key: K('enable'), on: C.enable },
        { label: c.linkId ? 'Unlink' : 'Link', key: K('link'), on: () => C.link(!c.linkId) },
        { label: 'Nest into one clip', key: K('nest'), on: C.nest },
        { label: 'Save as template…', on: () => setUI({ dialog: { type: 'template' } }) },
        ...(m?.sequenceId ? [{ label: 'Open nested sequence', on: () => C.openSeq(m.sequenceId!) }] : []),
        ...(m
          ? [
              { label: 'Show in media panel', on: () => setUI({ workspace: 'edit', selMedia: [m.id], bin: m.bin }) },
              ...(m.path ? [{ label: 'Show file in folder', on: () => void window.rw.call('fs:show', m.path) }] : []),
            ]
          : []),
        { sep: true },
        ...[
          ['#3f6b78', 'Teal'],
          ['#7c3f4d', 'Rose'],
          ['#7a6236', 'Ochre'],
          ['#3d5a86', 'Blue'],
          ['', 'Default'],
        ].map(([v, n]) => ({
          label: `Color: ${n}`,
          checked: (c.label || '') === v,
          on: () =>
            patchClips(
              'Clip color',
              ui().sel,
              (z) => {
                if (v) z.label = v;
                else delete z.label;
              },
              false,
            ),
        })),
      ];
    } else if (H.row)
      items = [
        {
          label: 'Paste here',
          key: K('paste'),
          on: () => {
            seek(F(x));
            C.paste();
          },
        },
        { label: 'Close gap', on: () => editSeq('Close gap', (q) => O.closeGap(q, H.row!.t.id, H.f)) },
        {
          label: 'Close all gaps on this track',
          on: () =>
            editSeq('Close gaps', (q) => {
              const t = q.tracks.find((z) => z.id === H.row!.t.id)!;
              let e = 0;
              for (const c of t.clips) {
                if (c.start > e) c.start = e;
                e = O.end(c);
              }
              O.tidy(q);
            }),
        },
        { sep: true },
        { label: 'Add title', on: () => C.addGenerated('text', {}, Math.round(F(x))) },
        { label: 'Add adjustment layer', on: () => C.addGenerated('adjustment', {}, Math.round(F(x))) },
        { label: 'Select all', key: K('all'), on: C.selectAll },
      ];
    if (items.length) setUI({ menu: { x: e.clientX, y: e.clientY, items } });
  }
  // ---- drops ----
  const isFiles = (e: React.DragEvent) => [...e.dataTransfer.types].includes('Files');
  function over(e: React.DragEvent) {
    const d = drag.cur;
    if (!d && !isFiles(e)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'copy';
    const b = cv.current!.getBoundingClientRect(),
      x = e.clientX - b.left,
      H = hit(x, e.clientY - b.top),
      s = seq(),
      fps = fpsVal(s.fps);
    let len = 60,
      label = 'Import here';
    if (d?.type === 'media') {
      const m = d.ids.map((i) => proj().media[i]).filter(Boolean);
      len = m.reduce((a, q) => a + (q.kind === 'image' ? 5 : (q.markOut ?? mediaDuration(proj(), q)) - (q.markIn ?? 0)) * fps, 0);
      label = e.ctrlKey ? 'Insert' : m.length > 1 ? `${m.length} clips` : m[0]?.name;
    } else if (d?.type === 'gen') {
      len = 4 * fps;
      label = 'Add';
    } else if (d) {
      st.current.ghost = H.clip ? { f: H.clip.start, d: H.clip.dur, row: H.row, label: '' } : null;
      if (d.type === 'trans' && H.clip) {
        const e2 = H.f - H.clip.start > H.clip.dur / 2 ? O.end(H.clip) : H.clip.start,
          w = Math.min(H.clip.dur, Math.round(fps * 0.6));
        st.current.ghost = { f: e2 - w / 2, d: w, row: H.row, label: '' };
      }
      mark();
      return;
    }
    let f = Math.max(0, Math.round(H.f));
    f = Math.max(0, Math.round(f + snapDelta(0, [f, f + len], snaps(s, new Set(), playhead()), e.shiftKey)));
    st.current.ghost = { f, d: len, row: H.row, label };
    mark();
  }
  async function drop(e: React.DragEvent) {
    e.preventDefault();
    const g = st.current.ghost,
      d = drag.cur,
      b = cv.current!.getBoundingClientRect(),
      H = hit(e.clientX - b.left, e.clientY - b.top);
    st.current.ghost = null;
    st.current.snapAt = null;
    drag.cur = null;
    mark();
    const kind = H.row?.t.kind,
      v = kind === 'video' ? H.row!.t.id : undefined,
      a = kind === 'audio' ? H.row!.t.id : undefined,
      mode = e.ctrlKey ? 'insert' : v || a ? 'overwrite' : 'top';
    if (d?.type === 'media' && g) return C.addAtPlayhead(d.ids, g.f, v, a, mode);
    if (d?.type === 'gen' && g) {
      C.addGenerated(d.kind, d.extra, g.f, v);
      return;
    }
    if (d?.type === 'effect' && H.clip) {
      C.pick([H.clip.id]);
      C.addEffect(d.id, [H.clip.id]);
      return;
    }
    if (d?.type === 'trans' && H.clip && H.row) {
      const c = H.clip,
        t = H.row.t,
        au = t.kind === 'audio';
      if (au !== !!d.audio) return toast(au ? 'Use an audio transition on audio clips' : 'Use a video transition on video clips');
      const i = t.clips.indexOf(c),
        left = H.f - c.start < c.dur / 2,
        n = left ? t.clips[i - 1] : t.clips[i + 1],
        touch = n && (left ? O.end(n) === c.start : n.start === O.end(c)),
        dur = Math.round(fpsVal(seq().fps) * 0.6);
      let x: Transition | null = null;
      editSeq('Add transition', (s) => {
        x = O.addTransition(s, t.id, d.id, dur, left ? (touch ? n.id : undefined) : c.id, left ? c.id : touch ? n.id : undefined);
      });
      if (x) setUI({ selTrans: (x as Transition).id, sel: [] });
      return;
    }
    if (!d && e.dataTransfer.files.length) {
      const ps = [...e.dataTransfer.files].map((f) => window.rw.pathOf(f)).filter(Boolean),
        ids = await importFiles(ps);
      if (ids.length && g) C.addAtPlayhead(ids, g.f, v, a, mode);
    }
  }
  function dbl(e: React.MouseEvent) {
    const b = cv.current!.getBoundingClientRect(),
      y = e.clientY - b.top,
      x = e.clientX - b.left,
      H = hit(x, y);
    if (y < RULER) {
      const m = seq().markers.find((q) => Math.abs(X(q.t) - x) < 7);
      if (m) setUI({ dialog: { type: 'marker', data: { id: m.id } } });
      return;
    }
    const c = H.clip;
    if (!c) return;
    if (c.mediaId) {
      const m = proj().media[c.mediaId];
      if (m?.sequenceId && m.kind === 'sequence') C.openSeq(m.sequenceId);
      else if (m) C.openSource(m.id);
    } else if (c.text) {
      if (H.row!.t.kind === 'caption') setUI({ workspace: 'captions' });
      else setUI({ inspectorTab: 'text' });
    }
  }
  const barDown = (e: React.PointerEvent, part: 'l' | 'm' | 'r') => {
    e.stopPropagation();
    const p = bar.current!.parentElement as HTMLElement,
      W = p.clientWidth,
      u0 = { ...ui() },
      x0 = e.clientX,
      w = st.current.w,
      total = Math.max(seqDuration(seq()) + (w / u0.zoom) * 0.5, (u0.scrollX + w) / u0.zoom),
      a0 = u0.scrollX / u0.zoom,
      b0 = a0 + w / u0.zoom;
    const mv = (ev: PointerEvent) => {
        const d = ((ev.clientX - x0) / W) * total;
        if (part === 'm') setUI({ scrollX: Math.max(0, (a0 + d) * u0.zoom) });
        else {
          const a = part === 'l' ? clamp(a0 + d, 0, b0 - 5) : a0,
            b = part === 'r' ? Math.max(a0 + 5, b0 + d) : b0,
            z = clamp(w / (b - a), 0.005, 60);
          setUI({ zoom: z, scrollX: a * z });
        }
      },
      up = () => {
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', up);
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  useStore((x) => x.ui.workspace);
  const R = rows(s);
  void zoom;
  void scrollX;
  const anySolo = s.tracks.some((t) => t.solo);
  const tog = (t: Track, k: 'muted' | 'solo' | 'locked' | 'target') =>
    editSeq({ muted: 'Toggle track', solo: 'Solo track', locked: 'Lock track', target: 'Target track' }[k], (q) => {
      const z = q.tracks.find((x) => x.id === t.id)!;
      z[k] = !z[k];
    });
  const resize = (e: React.PointerEvent, t: Track) => {
    e.preventDefault();
    begin('Resize track');
    const y0 = e.clientY;
    const mv = (ev: PointerEvent) =>
        live((q) => {
          q.tracks.find((x) => x.id === t.id)!.height = clamp(t.height + ev.clientY - y0, 22, 220);
        }),
      up = () => {
        commit();
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', up);
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  return (
    <div className="tl">
      <div className="tl-heads" style={{ width: HEAD }}>
        <div className="tl-corner">
          <Timecode />
        </div>
        <div className="tl-headclip">
          <div
            style={{
              transform: `translateY(${-Math.min(scrollY, Math.max(0, R.total - 60))}px)`,
              position: 'relative',
              height: R.total,
            }}
          >
            {R.list.map(({ t, y, h }) => (
              <div
                key={t.id}
                className={`th ${t.kind}`}
                style={{ top: y, height: h }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setUI({
                    menu: {
                      x: e.clientX,
                      y: e.clientY,
                      items: [
                        {
                          label: 'Rename track…',
                          on: () =>
                            setUI({
                              dialog: {
                                type: 'rename',
                                data: {
                                  title: 'Rename track',
                                  value: t.name,
                                  go: (v: string) =>
                                    editSeq('Rename track', (q) => {
                                      q.tracks.find((x) => x.id === t.id)!.name = v;
                                    }),
                                },
                              },
                            }),
                        },
                        { label: 'Add video track', on: () => C.addTrack('video') },
                        { label: 'Add audio track', on: () => C.addTrack('audio') },
                        { label: 'Delete track', danger: true, on: () => C.removeTrack(t.id) },
                        { sep: true },
                        ...[28, 56, 96, 150].map((hh, i) => ({
                          label: ['Small', 'Medium', 'Large', 'Extra large'][i] + ' height',
                          on: () =>
                            editSeq('Resize tracks', (q) => {
                              q.tracks.forEach((x) => {
                                if (x.kind === t.kind) x.height = hh;
                              });
                            }),
                        })),
                      ],
                    },
                  });
                }}
              >
                <button
                  className={`tgt ${t.target ? 'on' : ''}`}
                  title="Edit target: shortcuts and pasted clips use this track"
                  onClick={() => tog(t, 'target')}
                >
                  {t.kind === 'caption' ? 'CC' : t.name.length > 9 ? t.name.slice(0, 8) + '…' : t.name}
                </button>
                <span className="tb">
                  {t.kind === 'audio' ? (
                    <>
                      <button className={t.muted ? 'on red' : ''} title="Mute" onClick={() => tog(t, 'muted')}>
                        M
                      </button>
                      <button className={t.solo ? 'on' : ''} title="Solo" onClick={() => tog(t, 'solo')}>
                        S
                      </button>
                    </>
                  ) : (
                    <button
                      className={t.muted ? 'on' : ''}
                      title={t.muted ? 'Show track' : 'Hide track'}
                      onClick={() => tog(t, 'muted')}
                    >
                      <Icon n={t.muted ? 'eyeoff' : 'eye'} />
                    </button>
                  )}
                  <button
                    className={t.locked ? 'on' : ''}
                    title={t.locked ? 'Unlock track' : 'Lock track'}
                    onClick={() => tog(t, 'locked')}
                  >
                    <Icon n={t.locked ? 'lock' : 'unlock'} />
                  </button>
                </span>
                {t.kind === 'audio' && anySolo && !t.solo && <i className="dim" />}
                <div className="rs" onPointerDown={(e) => resize(e, t)} />
              </div>
            ))}
          </div>
        </div>
      </div>
      <div className="tl-main">
        <div
          className="tl-canvas"
          ref={box}
          data-testid="timeline"
          onPointerDown={down}
          onPointerMove={hover}
          onContextMenu={menu}
          onDoubleClick={dbl}
          onDragOver={over}
          onDragLeave={() => {
            st.current.ghost = null;
            mark();
          }}
          onDrop={drop}
        >
          <canvas ref={cv} />
        </div>
        <div className="tl-bar">
          <div ref={bar} className="thumb" onPointerDown={(e) => barDown(e, 'm')}>
            <i onPointerDown={(e) => barDown(e, 'l')} />
            <i onPointerDown={(e) => barDown(e, 'r')} />
          </div>
        </div>
      </div>
    </div>
  );
}
function Timecode() {
  const f = usePlay((p) => p.frame),
    fps = useStore((s) => s.project.sequences[s.project.active].fps);
  const [ed, set] = useState<string | null>(null);
  if (ed != null)
    return (
      <input
        autoFocus
        className="tc"
        value={ed}
        onFocus={(e) => e.target.select()}
        onChange={(e) => set(e.target.value)}
        onBlur={() => set(null)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') {
            import('../core/time').then((m) => {
              const v = m.parseTimecode(ed, fps, Math.floor(f));
              if (v != null) seek(v);
            });
            set(null);
          }
          if (e.key === 'Escape') set(null);
        }}
      />
    );
  return (
    <button className="tc" title="Click to type a timecode. Try +24 or 1:10:00" onClick={() => set(timecode(Math.floor(f), fps))}>
      {timecode(Math.floor(f), fps)}
    </button>
  );
}
void uid;
