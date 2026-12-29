import { ReactNode, useEffect, useRef, useState } from 'react';
import type { Clip, ID } from '../core/types';
import { setUI, ui, usePlay, useStore } from '../core/store';
import { clamp, ev, isAnim } from '../core/time';
import * as C from '../core/commands';
import * as O from '../core/ops';
import { seq } from '../core/store';
import { seek } from '../render/engine';
const P: Record<string, string> = {
  play: 'M5 3l9 5-9 5z',
  pause: 'M4 3h3v10H4zM9 3h3v10H9z',
  prev: 'M3 3h2v10H3zM13 3v10L6 8z',
  next: 'M11 3h2v10h-2zM3 3v10l7-5z',
  back: 'M10 3v10L4 8z',
  fwd: 'M6 3v10l6-5z',
  eye: 'M1 8s2.6-4.5 7-4.5S15 8 15 8s-2.6 4.5-7 4.5S1 8 1 8zm7 2.2A2.2 2.2 0 1 0 8 5.800a2.200 2.200 0 0 0 0 4.400z',
  eyeoff:
    'M2 2l12 12-1 1L1 3zM8 3.500C12.400 3.500 15 8 15 8s-.8 1.400-2.300 2.700L10 8 7.500 5.500 5.700 3.800C6.400 3.600 7.200 3.500 8 3.500zM1 8s.8-1.500 2.400-2.800L10 12.200c-.6.2-1.300.3-2 .3C3.600 12.500 1 8 1 8z',
  lock: 'M4 7V5a4 4 0 0 1 8 0v2h1v7H3V7zm2 0h4V5a2 2 0 0 0-4 0z',
  unlock: 'M4 7V5a4 4 0 0 1 7.700-1.500l-1.800.8A2 2 0 0 0 6 5v2h7v7H3V7z',
  plus: 'M7 2h2v5h5v2H9v5H7V9H2V7h5z',
  x: 'M3.500 2.100L8 6.600l4.500-4.500 1.400 1.400L9.400 8l4.500 4.500-1.400 1.400L8 9.400l-4.500 4.500-1.400-1.400L6.600 8 2.100 3.500z',
  select: 'M4 1l9 8-4.300.5L11 14l-2 1-2.300-4.700L4 13z',
  razor: 'M9.500 1.500L13 5l-8 9H2v-3zM3 14.500h11V16H3z',
  ripple: 'M2 2h2v12H2zM6 7h5V4l4 4-4 4V9H6z',
  roll: 'M7 2h2v12H7zM5 4v8L1 8zM11 4l4 4-4 4z',
  slip: 'M2 3h12v2H2zM2 11h12v2H2zM5 6v4L2 8zM11 6l3 2-3 2z',
  slide: 'M5 4h6v8H5zM3.500 5.500v5L.5 8zM12.500 5.500l3 2.500-3 2.500z',
  hand: 'M5 8V3.500a1 1 0 0 1 2 0V7h.5V2a1 1 0 0 1 2 0v5h.5V3a1 1 0 0 1 2 0v5h.5V5a1 1 0 0 1 2 0v5.500C14.500 13.500 12.500 15 10 15c-2.500 0-3.600-1-4.700-2.800L2.600 8.600c-.5-1 .8-1.800 1.500-1z',
  trackfwd: 'M1 4h7V2l5 4-5 4V8H1zM1 11h13v2H1z',
  magnet: 'M3 2h3v6a2 2 0 0 0 4 0V2h3v6A5 5 0 0 1 3 8zM3 2h3v2.500H3zM10 2h3v2.500h-3z',
  link: 'M6.500 9.500a3 3 0 0 1 0-4.200l2.500-2.500a3 3 0 0 1 4.200 4.200l-1.300 1.300-1.100-1.100 1.300-1.300A1.400 1.400 0 0 0 10 3.900L7.600 6.400a1.400 1.400 0 0 0 0 2zM9.500 6.500a3 3 0 0 1 0 4.200L7 13.200A3 3 0 0 1 2.800 9l1.300-1.300 1.100 1.100L3.900 10A1.400 1.400 0 0 0 6 12.100l2.400-2.500a1.400 1.400 0 0 0 0-2z',
  camera: 'M1 4h3l1-2h6l1 2h3v9H1zm7 7a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
  full: 'M1 1h5v2H3v3H1zM10 1h5v5h-2V3h-3zM1 10h2v3h3v2H1zM13 10h2v5h-5v-2h3z',
  loop: 'M4 4h6V1.500L14 5l-4 3.500V6H4v3H2V6a2 2 0 0 1 2-2zM12 12H6v2.500L2 11l4-3.500V10h6V7h2v3a2 2 0 0 1-2 2z',
  marker: 'M4 1h8v9l-4 5-4-5z',
  diamond: 'M8 2l6 6-6 6-6-6z',
  graph: 'M2 13C7 13 7 3 14 3v2C8.500 5 9 15 2 15z',
  film: 'M2 2h12v12H2zM3.500 3.500v2h1.500v-2zM3.500 7v2H5V7zM3.500 10.500v2H5v-2zM11 3.500v2h1.500v-2zM11 7v2h1.500V7zM11 10.500v2h1.500v-2z',
  audio: 'M2 6h3l4-4v12L5 10H2zM11 5.500a3.500 3.500 0 0 1 0 5zM12 2.500a6.500 6.500 0 0 1 0 11V12a5 5 0 0 0 0-8z',
  image: 'M1 2h14v12H1zm2 9h10L9.500 6 7 9.500 5.500 8z',
  seq: 'M1 2h9v3H1zM4 6.500h11v3H4zM1 11h7v3H1z',
  cams: 'M1 2h6v5H1zM9 2h6v5H9zM1 9h6v5H1zM9 9h6v5H9z',
  folder: 'M1 3h5l1.500 2H15v9H1z',
  trash: 'M5 1h6v2h4v2H1V3h4zM3 6h10l-1 9H4z',
  rec: 'M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2zm0 1.600a4.400 4.400 0 1 1 0 8.800 4.400 4.400 0 0 1 0-8.800zM8 5.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5z',
  mic: 'M6 2a2 2 0 0 1 4 0v5a2 2 0 0 1-4 0zM3 7h1.500a3.500 3.500 0 0 0 7 0H13a5 5 0 0 1-4.200 4.900V15H7.200v-3.100A5 5 0 0 1 3 7z',
  dots: 'M2 6.500h3v3H2zM6.500 6.500h3v3h-3zM11 6.500h3v3h-3z',
  reset: 'M8 2a6 6 0 1 1-5.700 4.200l1.900.6A4 4 0 1 0 8 4v2.500L4 3.200 8 0z',
  down: 'M3 5h10l-5 6z',
  right: 'M5 3l6 5-6 5z',
  search:
    'M6.500 1a5.500 5.500 0 0 1 4.400 8.800l4 4-1.200 1.200-4-4A5.500 5.500 0 1 1 6.500 1zm0 1.700a3.800 3.800 0 1 0 0 7.600 3.800 3.800 0 0 0 0-7.600z',
  check: 'M2 8l2-2 3 3 6-6 1.500 1.500L7 12.500z',
  split: 'M7 1h2v14H7zM1 4h4v8H1zM11 4h4v8h-4z',
  compare: 'M1 2h14v12H1zM8 3.500v9h5.500v-9z',
  text: 'M2 2h12v3h-1.500L12 4H9v8.500l1.500.5v1h-5v-1l1.500-.5V4H4l-.5 1H2z',
  drop: 'M8 1s5 5.500 5 9a5 5 0 0 1-10 0c0-3.500 5-9 5-9z',
};
export const Icon = ({ n, s = 14 }: { n: string; s?: number }) => (
  <svg width={s} height={s} viewBox="0 0 16 16" fill="currentColor" fillRule="evenodd" aria-hidden>
    <path d={P[n] || ''} />
  </svg>
);
export const IB = ({
  n,
  t,
  on,
  act,
  dis,
  s,
}: {
  n: string;
  t: string;
  on?: () => void;
  act?: boolean;
  dis?: boolean;
  s?: number;
}) => (
  <button className={`ib ${act ? 'on' : ''}`} title={t} aria-label={t} disabled={dis} onClick={on}>
    <Icon n={n} s={s} />
  </button>
);
export const keyHint = (id: string) => (C.bindings[id]?.[0] ? ` (${C.bindings[id][0]})` : '');
export function Section({
  t,
  children,
  open = true,
  right,
}: {
  t: string;
  children: ReactNode;
  open?: boolean;
  right?: ReactNode;
}) {
  const k = 'sec:' + t,
    [o, set] = useState(() => {
      try {
        const v = localStorage.getItem(k);
        return v == null ? open : v === '1';
      } catch {
        return open;
      }
    });
  return (
    <section className="sec">
      <header
        onClick={() => {
          set(!o);
          try {
            localStorage.setItem(k, o ? '0' : '1');
          } catch {
            /* private */
          }
        }}
      >
        <Icon n={o ? 'down' : 'right'} s={9} />
        <b>{t}</b>
        <span onClick={(e) => e.stopPropagation()}>{right}</span>
      </header>
      {o && <div className="secb">{children}</div>}
    </section>
  );
}
const fmt = (v: number, step: number) => {
  const d = step >= 1 ? 0 : step >= 0.1 ? 1 : 2;
  return Number(v.toFixed(d)).toString();
};
export function Num({
  v,
  on,
  min = -1e9,
  max = 1e9,
  step = 1,
  unit = '',
  def,
  w,
}: {
  v: number;
  on: (v: number) => void;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  def?: number;
  w?: number;
}) {
  const [ed, set] = useState<string | null>(null);
  const d = useRef<{ x: number; v: number; m: boolean } | null>(null);
  if (ed != null)
    return (
      <input
        className="num"
        style={{ width: w }}
        autoFocus
        value={ed}
        onFocus={(e) => e.target.select()}
        onChange={(e) => set(e.target.value)}
        onBlur={() => {
          const n = calc(ed);
          if (n != null) on(clamp(n, min, max));
          set(null);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') (e.target as HTMLElement).blur();
          if (e.key === 'Escape') set(null);
          if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
            e.preventDefault();
            const n = clamp((calc(ed) ?? v) + (e.key === 'ArrowUp' ? 1 : -1) * step * (e.shiftKey ? 10 : 1), min, max);
            set(fmt(n, step));
            on(n);
          }
        }}
      />
    );
  return (
    <span
      className="num"
      style={{ width: w }}
      tabIndex={0}
      title="Drag to change, click to type"
      onFocus={() => 0}
      onKeyDown={(e) => {
        if (e.key === 'Enter') set(fmt(v, step));
      }}
      onDoubleClick={() => {
        if (def != null) on(def);
      }}
      onPointerDown={(e) => {
        (e.target as HTMLElement).setPointerCapture(e.pointerId);
        d.current = { x: e.clientX, v, m: false };
      }}
      onPointerMove={(e) => {
        const q = d.current;
        if (!q) return;
        const dx = e.clientX - q.x;
        if (Math.abs(dx) > 2) q.m = true;
        if (q.m) on(clamp(Math.round((q.v + dx * step * (e.shiftKey ? 5 : e.ctrlKey ? 0.1 : 1)) / step) * step, min, max));
      }}
      onPointerUp={() => {
        if (d.current && !d.current.m) set(fmt(v, step));
        d.current = null;
      }}
    >
      {fmt(v, step)}
      {unit && <i>{unit}</i>}
    </span>
  );
}
const calc = (s: string): number | null => {
  const m = /^\s*(-?[\d.]+)\s*(?:([-+*/])\s*(-?[\d.]+))?\s*[^\d]*$/.exec(s);
  if (!m) return null;
  const a = +m[1],
    b = +m[3];
  const r = !m[2] ? a : m[2] === '+' ? a + b : m[2] === '-' ? a - b : m[2] === '*' ? a * b : a / b;
  return isFinite(r) ? r : null;
};
export function Slider({
  v,
  on,
  min,
  max,
  step = 1,
  def,
  log,
}: {
  v: number;
  on: (v: number) => void;
  min: number;
  max: number;
  step?: number;
  def?: number;
  log?: boolean;
}) {
  const to = (x: number) => (log ? Math.log(x / min) / Math.log(max / min) : (x - min) / (max - min)),
    fr = (u: number) => (log ? min * (max / min) ** u : min + (max - min) * u),
    u = clamp(to(v), 0, 1),
    z = def != null ? clamp(to(def), 0, 1) : 0;
  const go = (e: React.PointerEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    let q = fr(clamp((e.clientX - r.left) / r.width, 0, 1));
    if (def != null && Math.abs(clamp((e.clientX - r.left) / r.width, 0, 1) - z) < 0.015) q = def;
    on(Math.round(q / step) * step);
  };
  return (
    <div
      className="slider"
      role="slider"
      tabIndex={0}
      aria-valuenow={v}
      aria-valuemin={min}
      aria-valuemax={max}
      onKeyDown={(e) => {
        const k = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
        if (k) {
          e.stopPropagation();
          e.preventDefault();
          on(clamp(v + k * step * (e.shiftKey ? 10 : 1), min, max));
        }
      }}
      onDoubleClick={() => def != null && on(def)}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        go(e);
      }}
      onPointerMove={(e) => {
        if (e.buttons & 1) go(e);
      }}
    >
      <div style={{ left: `${Math.min(u, z) * 100}%`, width: `${Math.abs(u - z) * 100}%` }} />
      <b style={{ left: `${u * 100}%` }} />
    </div>
  );
}
export const Row = ({ l, children, t }: { l: string; children: ReactNode; t?: string }) => (
  <div className="row" title={t}>
    <label>{l}</label>
    <div className="rc">{children}</div>
  </div>
);
export const Sld = (p: {
  l: string;
  v: number;
  on: (v: number) => void;
  min: number;
  max: number;
  step?: number;
  def?: number;
  unit?: string;
  log?: boolean;
}) => (
  <Row l={p.l}>
    <Slider {...p} />
    <Num {...p} />
  </Row>
);
export const Sel = <T extends string | number>({ v, on, o, w }: { v: T; on: (v: T) => void; o: [T, string][]; w?: number }) => (
  <select
    value={v}
    style={{ width: w }}
    onChange={(e) => on((typeof v === 'number' ? Number(e.target.value) : e.target.value) as T)}
  >
    {o.map(([k, l]) => (
      <option key={k} value={k}>
        {l}
      </option>
    ))}
  </select>
);
export const Tog = ({ v, on, l }: { v: boolean; on: (v: boolean) => void; l?: string }) => (
  <label className="tog">
    <input type="checkbox" checked={v} onChange={(e) => on(e.target.checked)} />
    <i />
    {l}
  </label>
);
export const Color = ({ v, on }: { v: string; on: (v: string) => void }) => (
  <span className="col">
    <input type="color" value={v} onChange={(e) => on(e.target.value)} />
    <input
      className="hex"
      value={v}
      spellCheck={false}
      onKeyDown={(e) => e.stopPropagation()}
      onChange={(e) => {
        const x = e.target.value;
        if (/^#[0-9a-f]{6}$/i.test(x)) on(x);
      }}
    />
  </span>
);
export const Seg = <T extends string>({ v, on, o }: { v: T; on: (v: T) => void; o: [T, string][] }) => (
  <div className="seg">
    {o.map(([k, l]) => (
      <button key={k} className={k === v ? 'on' : ''} onClick={() => on(k)}>
        {l}
      </button>
    ))}
  </div>
);
export interface KF {
  label: string;
  get: (c: Clip) => any;
  k: string;
}
export const focusKF: { v: KF | null; set: (k: KF | null) => void } = { v: null, set: () => {} };
/** A clip parameter with slider, value and keyframe controls. */
export function PRow({
  c,
  l,
  get,
  k,
  min,
  max,
  step = 1,
  def,
  unit,
  log,
}: {
  c: Clip;
  l: string;
  get: (c: Clip) => any;
  k: string;
  min: number;
  max: number;
  step?: number;
  def?: number;
  unit?: string;
  log?: boolean;
}) {
  const f = usePlay((p) => (p.playing ? -1 : Math.floor(p.frame)));
  const now = f < 0 ? Math.floor(usePlay.getState().frame) : f,
    p = get(c)?.[k],
    t = clamp(now - c.start, 0, c.dur),
    v = ev(p ?? def ?? 0, t),
    an = isAnim(p),
    on = an && p.k.some((q: any) => Math.abs(q.t - t) < 0.5),
    set = (x: number) => C.setParam(l, get, k, x);
  const go = (d: number) => {
    if (!an) return;
    const q = d > 0 ? p.k.find((z: any) => z.t > t + 0.5) : [...p.k].reverse().find((z: any) => z.t < t - 0.5);
    if (q) seek(c.start + q.t);
  };
  return (
    <div className="row prow">
      <label
        onContextMenu={(e) => {
          e.preventDefault();
          setUI({
            menu: {
              x: e.clientX,
              y: e.clientY,
              items: [
                {
                  label: 'Reset',
                  on: () => {
                    if (def != null) {
                      C.clearKeys(l, get, k, c.id);
                      set(def);
                    }
                  },
                },
                { label: 'Remove keyframes', disabled: !an, on: () => C.clearKeys(l, get, k, c.id) },
                { label: 'Show keyframe graph', disabled: !an, on: () => focusKF.set({ label: l, get, k }) },
              ],
            },
          });
        }}
      >
        {l}
      </label>
      <div className="rc">
        <Slider v={v} on={set} min={min} max={max} step={step} def={def} log={log} />
        <Num v={v} on={set} min={Math.min(min, min * 10)} max={max * 10} step={step} unit={unit} def={def} />
      </div>
      <span className="kf">
        {an && (
          <button title="Previous keyframe" onClick={() => go(-1)}>
            <Icon n="back" s={8} />
          </button>
        )}
        <button
          className={on ? 'on' : an ? 'an' : ''}
          title={an ? (on ? 'Remove keyframe here' : 'Add keyframe here') : 'Animate this setting'}
          onClick={() => {
            C.toggleKey(l, get, k, c.id);
            if (!an) focusKF.set({ label: l, get, k });
          }}
        >
          <Icon n="diamond" s={10} />
        </button>
        {an && (
          <button title="Next keyframe" onClick={() => go(1)}>
            <Icon n="fwd" s={8} />
          </button>
        )}
      </span>
    </div>
  );
}
export function useDrag(cb: (e: PointerEvent, s: { x: number; y: number }) => void, end?: () => void) {
  return (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const s = { x: e.clientX, y: e.clientY },
      m = (q: PointerEvent) => cb(q, s),
      u = () => {
        window.removeEventListener('pointermove', m);
        window.removeEventListener('pointerup', u);
        end?.();
      };
    window.addEventListener('pointermove', m);
    window.addEventListener('pointerup', u);
  };
}
export function useSel(kind: 'video' | 'audio' | 'caption' | null = null): Clip | null {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    sel = useStore((x) => x.ui.sel);
  for (const id of sel) {
    const f = O.find(s, id);
    if (f && (!kind || f.track.kind === kind)) return f.clip;
  }
  return null;
}
export const useRaf = (fn: () => void, deps: any[]) =>
  useEffect(() => {
    let r = 0;
    const l = () => {
      fn();
      r = requestAnimationFrame(l);
    };
    l();
    return () => cancelAnimationFrame(r);
  }, deps);
export const Empty = ({ children }: { children: ReactNode }) => <div className="empty">{children}</div>;
export const activeClip = (id: ID) => O.find(seq(), id)?.clip;
void ui;
