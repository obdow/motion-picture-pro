import { useEffect, useRef, useState } from 'react';
import type { Clip, Mask, Sequence } from '../core/types';
import * as C from '../core/commands';
import * as O from '../core/ops';
import { begin, cancel, commit, live, playhead, proj, seq, setUI, toast, ui, usePlay, useStore, setSel } from '../core/store';
import { clamp, ev, fpsVal, isAnim, setKey, timecode } from '../core/time';
import { seqDuration, newClip, newSequence } from '../core/factory';
import { clipMatrix, contentSize } from '../render/compositor';
import { drawText, maskPath } from '../render/text';
import { pause, play, player, seek, seekSource, sourceSeq, toggle, View, views } from '../render/engine';
import { IB, Icon, keyHint, Sel } from './kit';
import { drag } from './dnd';
import { MaskTools } from './Masks';
import { liveScale } from '../core/perf';
import { PlayNote } from './Perf';
import { editShape } from '../core/masks';
import { shapeAt } from '../render/text';
import { importFiles } from '../media/library';
const scratch = () => new OffscreenCanvas(4, 4).getContext('2d')!;
/** Content rectangle in unit coordinates: full frame for media, tight bounds for titles and shapes. */
function bounds(c: Clip, s: Sequence): [number, number, number, number] {
  if (c.type === 'text' && c.text) {
    const k = 0.25,
      b = drawText(scratch(), c.text, s.width, s.height, k, 1e6, 1e9),
      p = 10;
    return [(b.x - p) / s.width, (b.y - p) / s.height, (b.x + b.w + p) / s.width, (b.y + b.h + p) / s.height];
  }
  if (c.type === 'shape' && c.shape)
    return [
      0.5 - c.shape.w / s.width / 2,
      0.5 - c.shape.h / s.height / 2,
      0.5 + c.shape.w / s.width / 2,
      0.5 + c.shape.h / s.height / 2,
    ];
  const t = c.tf,
    f = playhead() - c.start;
  return [ev(t.cropL, f) / 100, ev(t.cropT, f) / 100, 1 - ev(t.cropR, f) / 100, 1 - ev(t.cropB, f) / 100];
}
const ap = (m: number[], x: number, y: number): [number, number] => {
  const z = m[6] * x + m[7] * y + m[8];
  return [(m[0] * x + m[1] * y + m[2]) / z, (m[3] * x + m[4] * y + m[5]) / z];
};

export function Overlay({ w, h }: { w: number; h: number }) {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    sel = useStore((x) => x.ui.sel),
    mode = useStore((x) => x.ui.overlay),
    selMask = useStore((x) => x.ui.selMask),
    safe = useStore((x) => x.ui.safe),
    picking = useStore((x) => x.ui.pickColor),
    playing = usePlay((p) => p.playing),
    frame = usePlay((p) => (p.playing ? -1 : p.frame));
  const [guide, setGuide] = useState<{ x?: boolean; y?: boolean }>({});
  const svg = useRef<SVGSVGElement>(null);
  const k = w / s.width;
  void frame;
  const vis = s.tracks.filter((t) => t.kind === 'video' && !t.muted),
    f = playhead();
  let c: Clip | null = null,
    locked = false;
  for (const id of sel) {
    const x = O.find(s, id);
    if (x?.track.kind === 'video') {
      c = x.clip;
      locked = x.track.locked;
      break;
    }
  }
  if (c && (f < c.start || f >= O.end(c) || locked || (c.type === 'adjustment' && mode !== 'mask'))) c = null;
  const m = c?.mediaId ? proj().media[c.mediaId] : undefined,
    [cw, ch] = c ? contentSize(c, m, proj(), s.width, s.height) : [1, 1],
    lf = c ? f - c.start : 0,
    M = c ? clipMatrix(c, lf, cw, ch, s.width, s.height) : [],
    b = c ? bounds(c, s) : [0, 0, 1, 1],
    pt = (x: number, y: number) => ap(M, x, y).map((v) => v * k) as [number, number];
  const gesture =
    (label: string, fn: (dx: number, dy: number, e: PointerEvent, q: Clip, s: Sequence) => void) => (e: React.PointerEvent) => {
      if (e.button) return;
      e.preventDefault();
      e.stopPropagation();
      const x0 = e.clientX,
        y0 = e.clientY,
        id = c!.id;
      begin(label);
      const mv = (z: PointerEvent) => live((q) => fn((z.clientX - x0) / k, (z.clientY - y0) / k, z, O.find(q, id)!.clip, q)),
        done = () => {
          window.removeEventListener('pointermove', mv);
          window.removeEventListener('pointerup', up);
          window.removeEventListener('keydown', esc, true);
          setGuide({});
        },
        up = () => {
          commit();
          done();
        },
        esc = (z: KeyboardEvent) => {
          if (z.key === 'Escape') {
            z.stopPropagation();
            cancel();
            done();
          }
        };
      window.addEventListener('pointermove', mv);
      window.addEventListener('pointerup', up);
      window.addEventListener('keydown', esc, true);
    };
  const put = (o: any, key: string, v: number) => {
    o[key] = isAnim(o[key]) ? setKey(o[key], lf, v) : v;
  };
  function pickClip(e: React.PointerEvent) {
    const r = svg.current!.getBoundingClientRect(),
      X = (e.clientX - r.left) / k,
      Y = (e.clientY - r.top) / k;
    if (picking) {
      const v = views.program!;
      const px = new Uint8ClampedArray(4 * 9),
        g = document.createElement('canvas').getContext('2d')!;
      g.canvas.width = v.canvas.width;
      g.canvas.height = v.canvas.height;
      g.drawImage(v.canvas, 0, 0);
      const d = g.getImageData(
        clamp(Math.round((X / s.width) * v.canvas.width) - 1, 0, v.canvas.width - 3),
        clamp(Math.round((Y / s.height) * v.canvas.height) - 1, 0, v.canvas.height - 3),
        3,
        3,
      ).data;
      let R = 0,
        G = 0,
        B = 0;
      for (let i = 0; i < 9; i++) {
        R += d[i * 4];
        G += d[i * 4 + 1];
        B += d[i * 4 + 2];
      }
      void px;
      picking(X, Y, [R / 9, G / 9, B / 9]);
      setUI({ pickColor: null });
      return;
    }
    if (playing) return pause();
    for (const t of [...vis].reverse()) {
      const q = O.clipAt(t, f);
      if (!q || !q.enabled || t.locked || q.type === 'adjustment' || q.type === 'solid') continue;
      const md = q.mediaId ? proj().media[q.mediaId] : undefined,
        [a, z] = contentSize(q, md, proj(), s.width, s.height),
        mm = clipMatrix(q, f - q.start, a, z, s.width, s.height),
        B = bounds(q, s),
        P = [
          [B[0], B[1]],
          [B[2], B[1]],
          [B[2], B[3]],
          [B[0], B[3]],
        ].map(([x, y]) => ap(mm, x, y));
      let inside = false;
      for (let i = 0, j = 3; i < 4; j = i++)
        if (P[i][1] > Y !== P[j][1] > Y && X < ((P[j][0] - P[i][0]) * (Y - P[i][1])) / (P[j][1] - P[i][1]) + P[i][0])
          inside = !inside;
      if (inside) {
        C.pick([q.id]);
        return;
      }
    }
    setSel([]);
  }
  const moveG = gesture('Move in frame', (dx, dy, e, q) => {
    let x = ev(c!.tf.x, lf) + dx,
      y = ev(c!.tf.y, lf) + dy;
    if (e.shiftKey) Math.abs(dx) > Math.abs(dy) ? (y = ev(c!.tf.y, lf)) : (x = ev(c!.tf.x, lf));
    const g: typeof guide = {};
    if (!e.ctrlKey) {
      if (Math.abs(x) * k < 6) {
        x = 0;
        g.x = true;
      }
      if (Math.abs(y) * k < 6) {
        y = 0;
        g.y = true;
      }
    }
    setGuide(g);
    put(q.tf, 'x', Math.round(x * 10) / 10);
    put(q.tf, 'y', Math.round(y * 10) / 10);
  });
  const ctr = () => {
    const [x, y] = ap(M, 0.5, 0.5);
    return [x, y];
  };
  const scaleG = (ax: number, ay: number, kind: 'u' | 'x' | 'y') => {
    const p0 = c ? ap(M, ax, ay) : [0, 0];
    return gesture('Scale', (dx, dy, e, q) => {
      const [cx, cy] = ctr(),
        d0 = Math.hypot(p0[0] - cx, p0[1] - cy) || 1;
      if (kind === 'u') {
        const r = ((p0[0] + dx - cx) * (p0[0] - cx) + (p0[1] + dy - cy) * (p0[1] - cy)) / (d0 * d0);
        let v = Math.max(1, ev(c!.tf.scale, lf) * r);
        if (!e.ctrlKey && Math.abs(v - 100) < 1.5) v = 100;
        put(q.tf, 'scale', Math.round(v * 10) / 10);
      } else {
        const r = ((p0[0] + dx - cx) * (p0[0] - cx) + (p0[1] + dy - cy) * (p0[1] - cy)) / (d0 * d0),
          key = kind === 'x' ? 'scaleX' : 'scaleY';
        put(q.tf, key, Math.round(Math.max(1, ev(c!.tf[key], lf) * r) * 10) / 10);
      }
    });
  };
  const rotG = (e: React.PointerEvent) => {
    const [cx, cy] = ctr(),
      r = svg.current!.getBoundingClientRect(),
      a0 = Math.atan2((e.clientY - r.top) / k - cy, (e.clientX - r.left) / k - cx);
    gesture('Rotate', (_x, _y, z, q) => {
      let v =
        ev(c!.tf.rotation, lf) + ((Math.atan2((z.clientY - r.top) / k - cy, (z.clientX - r.left) / k - cx) - a0) * 180) / Math.PI;
      const s15 = Math.round(v / 45) * 45;
      if (z.shiftKey) v = Math.round(v / 15) * 15;
      else if (Math.abs(v - s15) < 2) v = s15;
      put(q.tf, 'rotation', Math.round(v * 10) / 10);
    })(e);
  };
  const cropG = (side: 'L' | 'T' | 'R' | 'B') => {
    const a = c ? ap(M, 0, 0) : [0, 0],
      bx = c ? ap(M, 1, 0) : [1, 0],
      by = c ? ap(M, 0, 1) : [0, 1];
    return gesture('Crop', (dx, dy, _e, q) => {
      const u = side === 'L' || side === 'R' ? [bx[0] - a[0], bx[1] - a[1]] : [by[0] - a[0], by[1] - a[1]],
        L = u[0] * u[0] + u[1] * u[1],
        d = ((dx * u[0] + dy * u[1]) / L) * 100,
        key = ('crop' + side) as 'cropL';
      put(q.tf, key, clamp(Math.round((ev(c!.tf[key], lf) + (side === 'L' || side === 'T' ? d : -d)) * 10) / 10, 0, 99));
    });
  };
  const mask = c?.masks.find((q) => q.id === selMask) || null;
  const inv = (): number[] => {
    const [a, B, C1, d, e, F1] = M;
    const D = a * e - B * d;
    return [e / D, -B / D, -d / D, a / D, C1, F1];
  };
  const toC = (dx: number, dy: number) => {
    const i = inv();
    return [(i[0] * dx + i[1] * dy) * 100, (i[2] * dx + i[3] * dy) * 100];
  };
  const mg = (fn: (dx: number, dy: number, q: Mask, m0: Mask) => void, label = 'Edit mask') =>
    gesture(label, (dx, dy, _e, q) => {
      const [a, z] = toC(dx, dy),
        t = q.masks.find((x) => x.id === mask!.id)!;
      fn(a, z, t, mask!);
    });
  const mp = mask ? shapeAt(mask, lf) : [],
    mtool = useStore((x) => x.ui.maskTool);
  let maskEl = null;
  if (
    c &&
    mask &&
    mode === 'mask' &&
    !playing &&
    mtool === 'edit' &&
    (mask.type === 'rect' || mask.type === 'ellipse' || mask.type === 'path')
  ) {
    const p = new Path2D();
    void p;
    const cmds: string[] = [];
    const rec: any = {
      moveTo: (x: number, y: number) => cmds.push(`M${pt(x / 1000, y / 1000)}`),
      lineTo: (x: number, y: number) => cmds.push(`L${pt(x / 1000, y / 1000)}`),
      bezierCurveTo: (a: number, b2: number, d: number, e: number, x: number, y: number) =>
        cmds.push(`C${pt(a / 1000, b2 / 1000)} ${pt(d / 1000, e / 1000)} ${pt(x / 1000, y / 1000)}`),
      closePath: () => cmds.push('Z'),
      ellipse: (cx: number, cy: number, rx: number, ry: number, r: number) => {
        for (let i = 0; i <= 48; i++) {
          const t = (i / 48) * Math.PI * 2,
            x = Math.cos(t) * rx,
            y = Math.sin(t) * ry;
          cmds.push(
            `${i ? 'L' : 'M'}${pt((cx + x * Math.cos(r) - y * Math.sin(r)) / 1000, (cy + x * Math.sin(r) + y * Math.cos(r)) / 1000)}`,
          );
        }
      },
    };
    maskPath(rec, mask, lf, 1000, 1000);
    const mx = ev(mask.x, lf),
      my = ev(mask.y, lf),
      mw = ev(mask.w, lf),
      mh = ev(mask.h, lf),
      r = (ev(mask.rotation, lf) * Math.PI) / 180,
      L = (x: number, y: number) =>
        pt((mx + x * mw * Math.cos(r) - y * mh * Math.sin(r)) / 100, (my + x * mw * Math.sin(r) + y * mh * Math.cos(r)) / 100),
      un = (a: number, z: number) => [(a * Math.cos(r) + z * Math.sin(r)) / mw, (-a * Math.sin(r) + z * Math.cos(r)) / mh];
    maskEl = (
      <g className="mask">
        <path
          d={cmds.join('')}
          className="mp"
          onPointerDown={mg((a, z, t, o) => {
            put(t, 'x', ev(o.x, lf) + a);
            put(t, 'y', ev(o.y, lf) + z);
          })}
          onDoubleClick={(e) => {
            if (mask.type !== 'path') return;
            const R = svg.current!.getBoundingClientRect(),
              q = [e.clientX - R.left, e.clientY - R.top];
            let bi = 0,
              bd = 1e9;
            mp.forEach((p1, i) => {
              const n = mp[(i + 1) % mp.length],
                A = L(p1.x, p1.y),
                B = L(n.x, n.y),
                d = Math.hypot((A[0] + B[0]) / 2 - q[0], (A[1] + B[1]) / 2 - q[1]);
              if (d < bd) {
                bd = d;
                bi = i;
              }
            });
            const nx = mp.length;
            void nx;
            const [ox, oy] = [q[0] / k, q[1] / k],
              ce = ap(M, mx / 100, my / 100),
              [a, z] = toC(ox - ce[0], oy - ce[1]),
              [u, v] = un(a, z);
            begin('Add mask point');
            live((s2) => {
              const mk = O.find(s2, c!.id)!.clip.masks.find((x) => x.id === mask.id)!;
              for (const L2 of mk.shapes?.length ? mk.shapes.map((z) => z.p) : [mk.points]) {
                const a = L2[bi],
                  b = L2[(bi + 1) % L2.length];
                L2.splice(
                  bi + 1,
                  0,
                  mk.shapes?.length && L2 !== shapeAt(mk, lf)
                    ? { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, ix: 0, iy: 0, ox: 0, oy: 0 }
                    : { x: u, y: v, ix: 0, iy: 0, ox: 0, oy: 0 },
                );
              }
            });
            commit();
          }}
        />
        {mask.type !== 'path' &&
          [
            [-0.5, -0.5],
            [0.5, -0.5],
            [0.5, 0.5],
            [-0.5, 0.5],
          ].map(([x, y], i) => {
            const q = L(x, y);
            return (
              <rect
                key={i}
                x={q[0] - 5}
                y={q[1] - 5}
                width={10}
                height={10}
                onPointerDown={mg((a, z, t, o) => {
                  const [u, v] = [
                    (a * Math.cos(r) + z * Math.sin(r)) * Math.sign(x) * 2,
                    (-a * Math.sin(r) + z * Math.cos(r)) * Math.sign(y) * 2,
                  ];
                  put(t, 'w', Math.max(1, ev(o.w, lf) + u));
                  put(t, 'h', Math.max(1, ev(o.h, lf) + v));
                })}
              />
            );
          })}
        {mask.type === 'path' &&
          mp.map((p1, i) => {
            const q = L(p1.x, p1.y),
              hi = L(p1.x + p1.ix, p1.y + p1.iy),
              ho = L(p1.x + p1.ox, p1.y + p1.oy),
              hs = p1.ix || p1.iy || p1.ox || p1.oy;
            return (
              <g key={i}>
                {hs ? (
                  <>
                    <line x1={q[0]} y1={q[1]} x2={hi[0]} y2={hi[1]} />
                    <line x1={q[0]} y1={q[1]} x2={ho[0]} y2={ho[1]} />
                    <circle
                      cx={hi[0]}
                      cy={hi[1]}
                      r={4}
                      onPointerDown={mg((a, z, t, o) => {
                        const [u, v] = un(a, z),
                          n = editShape(t, lf)[i],
                          z0 = mp[i];
                        n.ix = z0.ix + u;
                        n.iy = z0.iy + v;
                        n.ox = -n.ix;
                        n.oy = -n.iy;
                      })}
                    />
                    <circle
                      cx={ho[0]}
                      cy={ho[1]}
                      r={4}
                      onPointerDown={mg((a, z, t, o) => {
                        const [u, v] = un(a, z),
                          n = editShape(t, lf)[i],
                          z0 = mp[i];
                        n.ox = z0.ox + u;
                        n.oy = z0.oy + v;
                        n.ix = -n.ox;
                        n.iy = -n.oy;
                      })}
                    />
                  </>
                ) : null}
                <rect
                  x={q[0] - 4.5}
                  y={q[1] - 4.5}
                  width={9}
                  height={9}
                  onPointerDown={(e) => {
                    if (e.altKey && mp.length > 3) {
                      e.stopPropagation();
                      begin('Remove mask point');
                      live((s2) => {
                        const mk = O.find(s2, c!.id)!.clip.masks.find((x) => x.id === mask.id)!;
                        for (const L2 of mk.shapes?.length ? mk.shapes.map((z) => z.p) : [mk.points]) L2.splice(i, 1);
                      });
                      commit();
                      return;
                    }
                    mg((a, z, t, o) => {
                      const [u, v] = un(a, z);
                      const n = editShape(t, lf)[i];
                      n.x = mp[i].x + u;
                      n.y = mp[i].y + v;
                    })(e);
                  }}
                />
              </g>
            );
          })}
      </g>
    );
  }
  const Q = c ? [pt(b[0], b[1]), pt(b[2], b[1]), pt(b[2], b[3]), pt(b[0], b[3])] : [],
    mid = (i: number, j: number): [number, number] => [(Q[i][0] + Q[j][0]) / 2, (Q[i][1] + Q[j][1]) / 2],
    top = c ? mid(0, 1) : [0, 0],
    cen = c ? pt((b[0] + b[2]) / 2, (b[1] + b[3]) / 2) : [0, 0],
    rl = Math.hypot(top[0] - cen[0], top[1] - cen[1]) || 1,
    rot = [top[0] + ((top[0] - cen[0]) / rl) * 24, top[1] + ((top[1] - cen[1]) / rl) * 24];
  return (
    <svg ref={svg} className={`ov ${picking ? 'pick' : ''}`} width={w} height={h} onPointerDown={pickClip} data-testid="overlay">
      {safe && (
        <g className="safe">
          <rect x={w * 0.05} y={h * 0.05} width={w * 0.9} height={h * 0.9} />
          <rect x={w * 0.1} y={h * 0.1} width={w * 0.8} height={h * 0.8} />
          <line x1={w / 2 - 10} x2={w / 2 + 10} y1={h / 2} y2={h / 2} />
          <line y1={h / 2 - 10} y2={h / 2 + 10} x1={w / 2} x2={w / 2} />
          {s.height > s.width && (
            <>
              <rect className="ui" x={w * 0.84} y={h * 0.42} width={w * 0.16} height={h * 0.42} />
              <rect className="ui" x={0} y={h * 0.82} width={w} height={h * 0.18} />
            </>
          )}
        </g>
      )}
      {guide.x && <line className="guide" x1={w / 2} x2={w / 2} y1={0} y2={h} />}
      {guide.y && <line className="guide" y1={h / 2} y2={h / 2} x1={0} x2={w} />}
      {c && !playing && mode === 'transform' && (
        <g className="tf">
          <polygon
            points={Q.map((q) => q.join()).join(' ')}
            onPointerDown={moveG}
            onDoubleClick={() => c!.type === 'text' && setUI({ inspectorTab: 'text' })}
          />
          <line x1={top[0]} y1={top[1]} x2={rot[0]} y2={rot[1]} />
          <circle cx={rot[0]} cy={rot[1]} r={5.5} onPointerDown={rotG} />
          {(
            [
              [b[0], b[1]],
              [b[2], b[1]],
              [b[2], b[3]],
              [b[0], b[3]],
            ] as const
          ).map(([x, y], i) => (
            <rect
              key={i}
              x={Q[i][0] - 5}
              y={Q[i][1] - 5}
              width={10}
              height={10}
              style={{ cursor: i % 2 ? 'nesw-resize' : 'nwse-resize' }}
              onPointerDown={scaleG(x, y, 'u')}
            />
          ))}
          {c.type === 'media' &&
            (
              [
                [1, 2, 'x', b[2], (b[1] + b[3]) / 2],
                [3, 0, 'x', b[0], (b[1] + b[3]) / 2],
                [0, 1, 'y', (b[0] + b[2]) / 2, b[1]],
                [2, 3, 'y', (b[0] + b[2]) / 2, b[3]],
              ] as const
            ).map(([i, j, kd, x, y]) => {
              const q = mid(i, j);
              return (
                <rect
                  key={i + kd}
                  x={q[0] - 3.5}
                  y={q[1] - 3.5}
                  width={7}
                  height={7}
                  style={{ cursor: kd === 'x' ? 'ew-resize' : 'ns-resize' }}
                  onPointerDown={scaleG(x, y, kd)}
                />
              );
            })}
        </g>
      )}
      {c && !playing && mode === 'crop' && (
        <g className="tf crop">
          <polygon points={Q.map((q) => q.join()).join(' ')} />
          {(
            [
              [3, 0, 'L'],
              [0, 1, 'T'],
              [1, 2, 'R'],
              [2, 3, 'B'],
            ] as const
          ).map(([i, j, sd]) => (
            <line
              key={sd}
              x1={Q[i][0]}
              y1={Q[i][1]}
              x2={Q[j][0]}
              y2={Q[j][1]}
              style={{ cursor: sd === 'L' || sd === 'R' ? 'ew-resize' : 'ns-resize' }}
              onPointerDown={cropG(sd)}
            />
          ))}
        </g>
      )}
      {maskEl}
      {c && mode === 'mask' && !playing && <MaskTools c={c} M={M} k={k} w={w} h={h} lf={lf} />}
    </svg>
  );
}
function useFit(ar: number) {
  const ref = useRef<HTMLDivElement>(null),
    [z, set] = useState<[number, number]>([320, 180]);
  useEffect(() => {
    const f = () => {
      const e = ref.current!;
      const W = e.clientWidth - 2,
        H = e.clientHeight - 2,
        w = Math.min(W, H * ar);
      set([Math.max(40, Math.floor(w)), Math.max(24, Math.floor(w / ar))]);
    };
    const r = new ResizeObserver(f);
    r.observe(ref.current!);
    f();
    return () => r.disconnect();
  }, [ar]);
  return [ref, z] as const;
}
export function Program() {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    u = useStore((x) => x.ui),
    playing = usePlay((p) => p.playing),
    empty = !s.tracks.some((t) => t.clips.length),
    [ref, [w, h]] = useFit(s.width / s.height),
    cv = useRef<HTMLCanvasElement>(null),
    [err, setErr] = useState(''),
    dropped = usePlay((p) => p.dropped);
  useEffect(() => {
    try {
      const v = new View(cv.current!, () => ({ p: proj(), s: seq() }), playhead, liveScale);
      v.onError = setErr;
      v.useRendered = true;
      views.program = v;
      v.refresh();
    } catch (e: any) {
      setErr(e.message);
    }
    return () => {
      views.program?.dispose();
      views.program = null;
    };
  }, []);
  const d = seqDuration(s);
  return (
    <div
      className={`mon ${u.focus !== 'source' ? 'foc' : ''}`}
      onPointerDown={() => ui().focus !== 'timeline' && setUI({ focus: 'timeline' })}
      onDragOver={(e) => {
        if (drag.cur?.type === 'media' || drag.cur?.type === 'gen' || e.dataTransfer.types.includes('Files')) e.preventDefault();
      }}
      onDrop={async (e) => {
        e.preventDefault();
        const q = drag.cur;
        drag.cur = null;
        if (q?.type === 'media') C.addAtPlayhead(q.ids);
        else if (q?.type === 'gen') C.addGenerated(q.kind, q.extra);
        else if (e.dataTransfer.files.length) {
          const ids = await importFiles([...e.dataTransfer.files].map((f) => window.rw.pathOf(f)));
          if (ids.length) C.addAtPlayhead(ids);
        }
      }}
    >
      <div className="monbar">
        <b>{s.name}</b>
        <span className="grow" />
        <Sel
          v={u.overlay}
          on={(v) => setUI({ overlay: v })}
          o={[
            ['transform', 'Move and scale'],
            ['crop', 'Crop'],
            ['mask', 'Masks'],
            ['none', 'No handles'],
          ]}
        />
        <Sel
          v={u.previewScale}
          on={(v) => setUI({ previewScale: v })}
          o={[
            [1, 'Full quality'],
            [0.5, 'Half'],
            [0.25, 'Quarter'],
          ]}
        />
      </div>
      <div className="stage" ref={ref}>
        <div style={{ width: w, height: h, position: 'relative' }}>
          <canvas ref={cv} style={{ width: w, height: h }} data-testid="program" />
          <Overlay w={w} h={h} />
          {empty && <div className="hint">Drop clips here or on the timeline to start editing</div>}
          {u.compare && <div className="cmp">Original</div>}
          {err && (
            <div className="err">
              {err}
              <button
                onClick={() => {
                  setErr('');
                  views.program?.refresh();
                }}
              >
                Try again
              </button>
            </div>
          )}
        </div>
      </div>
      <Transport f={() => playhead()} dur={d} on={seek} src={false} playing={playing}>
        <PlayNote />
      </Transport>
    </div>
  );
}
function Transport({
  dur,
  on,
  src,
  playing,
  children,
}: {
  f: () => number;
  dur: number;
  on: (f: number) => void;
  src: boolean;
  playing: boolean;
  children?: React.ReactNode;
}) {
  const u = useStore((x) => x.ui),
    s = useStore((x) => x.project.sequences[x.project.active]),
    f = usePlay((p) => (src ? p.srcFrame : p.frame)),
    fps = src ? sourceSeq()?.s.fps || s.fps : s.fps,
    m = src && u.source ? proj().media[u.source] : null,
    F = fpsVal(fps),
    a = src ? (m?.markIn != null ? m.markIn * F : null) : s.markIn,
    b = src ? (m?.markOut != null ? m.markOut * F : null) : s.markOut,
    D = Math.max(1, dur),
    [vol, setVol] = useState(player.volume);
  const md = src ? 'source' : 'program';
  const foc = () => setUI({ focus: src ? 'source' : 'timeline' });
  return (
    <div className="trans">
      <div
        className="scrub"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          foc();
          const r = e.currentTarget.getBoundingClientRect();
          if (playing) pause();
          on(clamp((e.clientX - r.left) / r.width, 0, 1) * (D - 1));
        }}
        onPointerMove={(e) => {
          if (e.buttons & 1) {
            const r = e.currentTarget.getBoundingClientRect();
            on(clamp((e.clientX - r.left) / r.width, 0, 1) * (D - 1));
          }
        }}
      >
        {(a != null || b != null) && (
          <i style={{ left: `${((a ?? 0) / D) * 100}%`, width: `${(((b ?? D) - (a ?? 0)) / D) * 100}%` }} />
        )}
        <b style={{ left: `${clamp(f / Math.max(1, D - 1), 0, 1) * 100}%` }} />
      </div>
      <div className="tctl">
        <span className="tcv">{timecode(Math.floor(f), fps)}</span>
        <div className="mid">
          <IB
            n="prev"
            t={src ? 'Go to start' : 'Previous edit' + keyHint('prevEdit')}
            on={() => {
              foc();
              src ? seekSource(0) : C.nav(-1);
            }}
          />
          <IB
            n="back"
            t={'Back one frame' + keyHint('back1')}
            on={() => {
              foc();
              setTimeout(() => C.step(-1));
            }}
          />
          <button
            className="playb"
            data-testid={src ? 'splay' : 'play'}
            title={(playing ? 'Pause' : 'Play') + keyHint('play')}
            aria-label={playing ? 'Pause' : 'Play'}
            onClick={() => {
              foc();
              toggle(md);
            }}
          >
            <Icon n={playing ? 'pause' : 'play'} s={16} />
          </button>
          <IB
            n="fwd"
            t={'Forward one frame' + keyHint('fwd1')}
            on={() => {
              foc();
              setTimeout(() => C.step(1));
            }}
          />
          <IB
            n="next"
            t={src ? 'Go to end' : 'Next edit' + keyHint('nextEdit')}
            on={() => {
              foc();
              src ? seekSource(dur - 1) : C.nav(1);
            }}
          />
        </div>
        <span className="tr">
          {children}
          {src ? (
            <>
              <button
                className="tbtn"
                title={'Insert at playhead, pushing later clips' + keyHint('insert')}
                onClick={() => C.editFromSource('insert')}
              >
                Insert
              </button>
              <button
                className="tbtn"
                title={'Overwrite at playhead' + keyHint('overwrite')}
                onClick={() => C.editFromSource('overwrite')}
              >
                Overwrite
              </button>
            </>
          ) : (
            <>
              <input
                className="vol"
                type="range"
                min={0}
                max={1.5}
                step={0.01}
                value={vol}
                title={`Monitor volume ${Math.round(vol * 100)}%`}
                onChange={(e) => {
                  player.setVolume(+e.target.value);
                  setVol(+e.target.value);
                }}
                onDoubleClick={() => {
                  player.setVolume(1);
                  setVol(1);
                }}
              />
              <IB n="loop" t={'Loop' + keyHint('loop')} act={u.loop} on={() => setUI({ loop: !u.loop })} />
              <IB
                n="compare"
                t={'Show the selected clip without its effects and grade' + keyHint('before')}
                act={u.compare}
                on={() => setUI({ compare: !u.compare })}
              />
              <IB n="select" t="Safe margins" act={u.safe} on={() => setUI({ safe: !u.safe })} />
              <IB n="camera" t="Save this frame as an image" on={() => void snapshot()} />
            </>
          )}
          <span className="tcv dim">{timecode(dur, fps)}</span>
        </span>
      </div>
    </div>
  );
}
export async function snapshot() {
  const s = seq(),
    v = views.program;
  if (!v) return;
  const f = playhead(),
    get = await v.feed.exact(proj(), s, f, { ...v.opts(), full: true }),
    r = v.comp.sequence(proj(), s, f, s.width, s.height, get, { hq: true }),
    px = v.comp.read(r, s.width, s.height, s.bg, false, true);
  v.comp.release(r);
  const c = new OffscreenCanvas(s.width, s.height);
  c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(px.buffer as ArrayBuffer), s.width, s.height), 0, 0);
  const p = await window.rw.call('dlg:save', {
    title: 'Save frame',
    defaultPath: `${s.name} ${timecode(f, s.fps).replace(/[:;]/g, '-')}.png`,
    filters: [
      { name: 'PNG image', extensions: ['png'] },
      { name: 'JPEG image', extensions: ['jpg'] },
    ],
  });
  if (!p) return;
  const b = await c.convertToBlob({ type: /jpe?g$/i.test(p) ? 'image/jpeg' : 'image/png', quality: 0.95 });
  await window.rw.call('fs:write', p, new Uint8Array(await b.arrayBuffer()));
  toast('Frame saved', 'ok');
}
export function Source() {
  const id = useStore((x) => x.ui.source),
    m = useStore((x) => (id ? x.project.media[id] : null)),
    foc = useStore((x) => x.ui.focus),
    cv = useRef<HTMLCanvasElement>(null),
    playing = usePlay((p) => p.srcPlaying),
    x = m ? sourceSeq() : null,
    ar = x ? x.s.width / x.s.height : 16 / 9,
    [ref, [w, h]] = useFit(ar),
    [err, setErr] = useState('');
  useEffect(() => {
    try {
      const v = new View(
        cv.current!,
        sourceSeq,
        () => usePlay.getState().srcFrame,
        () => {
          const q = sourceSeq();
          return q ? Math.min(1, 720 / q.s.height) : 0.5;
        },
      );
      v.onError = setErr;
      views.source = v;
      v.refresh();
    } catch (e: any) {
      setErr(e.message);
    }
    return () => {
      views.source?.dispose();
      views.source = null;
    };
  }, []);
  useEffect(() => setErr(''), [id]);
  return (
    <div className={`mon ${foc === 'source' ? 'foc' : ''}`} onPointerDown={() => m && setUI({ focus: 'source' })}>
      <div className="monbar">
        <b title={m?.path}>{m ? m.name : 'Source'}</b>
        <span className="grow" />
        {m && (
          <IB
            n="x"
            t="Close source"
            on={() => {
              pause();
              setUI({ source: null, focus: 'timeline' });
            }}
          />
        )}
      </div>
      <div className="stage" ref={ref}>
        <div
          style={{ width: w, height: h, position: 'relative' }}
          draggable={!!m}
          onDragStart={(e) => {
            drag.cur = { type: 'media', ids: [m!.id] };
            e.dataTransfer.setData('text/plain', 'rw');
          }}
        >
          <canvas ref={cv} style={{ width: w, height: h, visibility: m && m.kind !== 'audio' ? 'visible' : 'hidden' }} />
          {!m && <div className="hint">Double-click a clip in the media panel to preview it, then set in and out points</div>}
          {m?.kind === 'audio' && (
            <div className="hint">
              <Icon n="audio" s={40} />
            </div>
          )}
          {err && <div className="err">{err}</div>}
        </div>
      </div>
      {x ? <Transport f={() => 0} dur={seqDuration(x.s)} on={seekSource} src playing={playing} /> : <div className="trans" />}
    </div>
  );
}
/** All angles of the multicam clip under the playhead, playing together. */
export function MultiView() {
  const cv = useRef<HTMLCanvasElement>(null);
  const cur = () => {
    const s = seq(),
      f = playhead(),
      hit = s.tracks
        .filter((t) => t.kind === 'video')
        .map((t) => O.clipAt(t, f))
        .filter((c) => c?.mediaId && proj().media[c.mediaId]?.kind === 'multicam')
        .pop();
    return hit ? { c: hit, m: proj().media[hit.mediaId!], s } : null;
  };
  const x = cur(),
    n = x?.m.angles?.length || 4,
    g = Math.ceil(Math.sqrt(n)),
    rowsN = Math.ceil(n / g),
    s0 = seq(),
    [ref, [w, h]] = useFit((s0.width * g) / (s0.height * rowsN));
  usePlay((p) => Math.floor(p.frame / 6));
  useStore((q) => q.project);
  const cache = useRef<{ k: string; s: Sequence } | null>(null);
  useEffect(() => {
    const v = new View(
      cv.current!,
      () => {
        const q = cur();
        if (!q) return null;
        const N = q.m.angles?.length || 1,
          G = Math.ceil(Math.sqrt(N)),
          R = Math.ceil(N / G),
          k = `${q.c.id}|${q.c.start}|${q.c.srcIn}|${q.c.dur}|${N}`;
        if (cache.current?.k !== k) {
          const S = newSequence('multi', q.s.width * G, q.s.height * R, q.s.fps, N, 0);
          S.id = 'multi';
          S.tracks.forEach((t, i) => {
            const cl = newClip('media', q.c.start, q.c.dur, {
              id: `mc${i}${q.c.id}`,
              mediaId: q.m.id,
              srcIn: q.c.srcIn,
              speed: q.c.speed,
              angle: i,
              fit: 'native',
            });
            cl.tf.scale = 100 * Math.min(q.s.width / q.m.width, q.s.height / q.m.height) * 0.98;
            cl.tf.x = ((i % G) + 0.5) * q.s.width - S.width / 2;
            cl.tf.y = (Math.floor(i / G) + 0.5) * q.s.height - S.height / 2;
            t.clips = [cl];
          });
          cache.current = { k, s: S };
        }
        return { p: proj(), s: cache.current.s };
      },
      playhead,
      () => Math.min(1, 960 / (s0.width * 2)),
    );
    views.multi = v;
    v.refresh();
    return () => {
      v.dispose();
      views.multi = null;
    };
  }, []);
  return (
    <div className="mon">
      <div className="monbar">
        <b>Angles</b>
        <span className="grow" />
        <button className="tbtn" onClick={() => setUI({ dialog: { type: 'switch' } })}>
          Switch by speaker…
        </button>
        <IB n="x" t="Close angles" on={() => setUI({ multiview: false })} />
      </div>
      <div className="stage" ref={ref}>
        <div style={{ width: w, height: h, position: 'relative' }}>
          <canvas ref={cv} style={{ width: w, height: h }} />
          <div className="angles" style={{ gridTemplateColumns: `repeat(${g},1fr)`, gridTemplateRows: `repeat(${rowsN},1fr)` }}>
            {x?.m.angles?.map((a, i) => (
              <button key={i} className={x.c.angle === i ? 'on' : ''} onClick={() => C.switchAngle(i)}>
                <span>{i + 1}</span>
                {a}
              </button>
            ))}
          </div>
          {!x && <div className="hint">Move the playhead over a multicam clip</div>}
        </div>
      </div>
      <div className="trans note">Press 1 to {n} while playing to cut between angles</div>
    </div>
  );
}
void play;
void toast;
