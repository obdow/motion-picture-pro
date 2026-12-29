import type { CaptionStyle, Clip, Mask, MaskPoint, ShapeProps, TextAnim, TextProps, TextStyle, Word } from '../core/types';
import { clamp, ev } from '../core/time';
type Ctx = OffscreenCanvasRenderingContext2D;
interface W {
  text: string;
  x: number;
  w: number;
  line: number;
  i: number;
}
interface Layout {
  lines: { words: W[]; w: number; y: number }[];
  lh: number;
  w: number;
  h: number;
  asc: number;
}
const fontStr = (s: TextStyle, k: number) =>
  `${s.italic ? 'italic ' : ''}${s.weight} ${s.size * k}px "${s.font}", "Segoe UI", "Noto Sans", sans-serif`;
const split = (s: string) =>
  /[\u3040-\u30ff\u3400-\u9fff\u0e00-\u0e7f]/.test(s)
    ? [...new Intl.Segmenter(undefined, { granularity: 'word' }).segment(s)].map((x) => x.segment)
    : s.split(/ +/);
function layout(ctx: Ctx, text: string, s: TextStyle, maxW: number, k: number): Layout {
  ctx.font = fontStr(s, k);
  (ctx as any).letterSpacing = `${(s.tracking / 1000) * s.size * k}px`;
  if (s.upper) text = text.toLocaleUpperCase();
  const sp = ctx.measureText(' ').width + Math.min(s.stroke, s.size * 0.12) * k * 1.3,
    lines: Layout['lines'] = [];
  let n = 0,
    w = 0;
  for (const para of text.split('\n')) {
    let cur: W[] = [],
      x = 0;
    const cjk = /[\u3040-\u30ff\u3400-\u9fff\u0e00-\u0e7f]/.test(para);
    const push = () => {
      lines.push({ words: cur, w: cur.length ? cur[cur.length - 1].x + cur[cur.length - 1].w : 0, y: 0 });
      cur = [];
      x = 0;
    };
    for (const t of split(para)) {
      const ww = ctx.measureText(t).width;
      if (cur.length && x + ww > maxW) push();
      cur.push({ text: t, x, w: ww, line: lines.length, i: n++ });
      x += ww + (cjk ? 0 : sp);
    }
    push();
  }
  const lh = s.size * k * s.leading,
    asc = s.size * k * 0.76;
  lines.forEach((l, i) => {
    l.y = i * lh;
    w = Math.max(w, l.w);
  });
  return { lines, lh, w, h: lines.length * lh, asc };
}
const ease = (p: number) => 1 - (1 - p) ** 3,
  back = (p: number) => 1 + 2.7 * (p - 1) ** 3 + 1.7 * (p - 1) ** 2;
interface St {
  a: number;
  dx: number;
  dy: number;
  s: number;
  r: number;
  b: number;
}
function anim(a: TextAnim, p: number, sz: number, sign: number): St {
  const o: St = { a: 1, dx: 0, dy: 0, s: 1, r: 0, b: 0 };
  if (a === 'none' || p >= 1) return o;
  const e = ease(p),
    q = 1 - e;
  o.a = clamp(p * 2, 0, 1);
  if (a === 'fade') o.a = p;
  if (a === 'slideUp') o.dy = q * sz * 0.8 * sign;
  if (a === 'slideDown') o.dy = -q * sz * 0.8 * sign;
  if (a === 'slideLeft') o.dx = q * sz * 1.2 * sign;
  if (a === 'pop') {
    o.s = Math.max(0.001, back(p));
    o.a = clamp(p * 4, 0, 1);
  }
  if (a === 'blur') {
    o.b = q * sz * 0.35;
    o.a = p;
  }
  if (a === 'rise') {
    o.dy = q * sz * 1.1 * sign;
    o.a = p > 0 ? 1 : 0;
  }
  if (a === 'spin') {
    o.r = q * 0.9 * sign;
    o.s = 0.4 + 0.6 * e;
  }
  if (a === 'typewriter') o.a = p > 0 ? 1 : 0;
  return o;
}
const rgba = (h: string, a: number) => {
  const n = parseInt(h.slice(1), 16);
  return `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},${a})`;
};
export const textAnimated = (t: TextProps, f: number, dur: number) => {
  const n = t.text.length,
    span = t.animDur + t.stagger * n + 2;
  return (t.animIn !== 'none' && f < span) || (t.animOut !== 'none' && f > dur - span);
};

export function drawText(ctx: Ctx, t: TextProps, sw: number, sh: number, k: number, f: number, dur: number) {
  const s = t.style,
    L = layout(ctx, t.text, s, (sw * k * s.maxWidth) / 100, k),
    sz = s.size * k,
    bw = (sw * k * s.maxWidth) / 100;
  const bx = (sw * k) / 2 - bw / 2 + t.posX * k,
    top =
      (s.valign === 'top' ? sh * k * 0.08 : s.valign === 'bottom' ? sh * k * 0.92 - L.h : (sh * k) / 2 - L.h / 2) + t.posY * k;
  const lx = (w: number) => (s.align === 'left' ? bx : s.align === 'right' ? bx + bw - w : bx + (bw - w) / 2);
  const unit = t.animIn === 'typewriter' || t.animOut === 'typewriter' ? 'char' : t.animUnit;
  interface U {
    text: string;
    x: number;
    y: number;
    w: number;
    line: number;
    ws?: W[];
  }
  const put = (u: U, fn: (t: string, x: number) => void) => (u.ws ? u.ws.forEach((w) => fn(w.text, u.x + w.x)) : fn(u.text, u.x));
  const us: U[] = [];
  L.lines.forEach((l, li) => {
    const x0 = lx(l.w),
      y = top + l.y + (L.lh - sz) / 2 + L.asc + sz * 0.1;
    if (unit === 'all' || unit === 'line') {
      if (l.words.length) us.push({ text: l.words.map((w) => w.text).join(' '), x: x0, y, w: l.w, line: li, ws: l.words });
    } else
      for (const w of l.words) {
        if (unit === 'word') us.push({ text: w.text, x: x0 + w.x, y, w: w.w, line: li });
        else {
          let p = '';
          for (const { segment } of new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(w.text)) {
            const a = ctx.measureText(p).width;
            p += segment;
            us.push({ text: segment, x: x0 + w.x + a, y, w: ctx.measureText(p).width - a, line: li });
          }
        }
      }
  });
  const n = unit === 'all' ? 1 : us.length,
    st = us.map((_, i0) => {
      const i = unit === 'all' ? 0 : i0,
        g = Math.max(t.stagger, t.animIn === 'typewriter' ? 1 : 0),
        D = Math.max(1, t.animDur),
        a = anim(t.animIn, clamp((f + 1 - i * g) / D, 0, 1), sz, 1),
        g2 = Math.max(t.stagger, t.animOut === 'typewriter' ? 1 : 0),
        b = anim(t.animOut, clamp((dur - f - (n - 1 - i) * g2) / D, 0, 1), sz, -1);
      return { a: a.a * b.a, dx: a.dx + b.dx, dy: a.dy + b.dy, s: a.s * b.s, r: a.r + b.r, b: a.b + b.b };
    });
  const clipRise = t.animIn === 'rise' || t.animOut === 'rise';
  if (s.box) {
    const av = st.reduce((m, x) => Math.max(m, x.a), 0),
      pad = s.boxPad * k;
    ctx.fillStyle = rgba(s.boxColor, (s.boxOpacity / 100) * av);
    if (s.boxFull) ctx.fillRect(0, top - pad, sw * k, L.h + pad * 2);
    else {
      const w = L.w,
        x = lx(w);
      ctx.beginPath();
      ctx.roundRect(x - pad, top - pad * 0.6, w + pad * 2, L.h + pad * 1.2, s.boxRadius * k);
      ctx.fill();
    }
  }
  let fill: string | CanvasGradient = s.color;
  if (s.gradient) {
    const g = ctx.createLinearGradient(0, top, 0, top + L.h);
    g.addColorStop(0, s.color);
    g.addColorStop(1, s.color2);
    fill = g;
  }
  ctx.lineJoin = 'round';
  ctx.miterLimit = 2;
  ctx.textBaseline = 'alphabetic';
  const each = (fn: (u: U) => void) =>
    us.forEach((u, i) => {
      const q = st[i];
      if (q.a <= 0.001) return;
      ctx.save();
      if (clipRise) {
        ctx.beginPath();
        ctx.rect(-1e4, u.y - L.asc - sz * 0.22, 2e4, sz * 1.28);
        ctx.clip();
      }
      ctx.globalAlpha = q.a;
      if (q.b > 0.3) ctx.filter = `blur(${q.b}px)`;
      const cx = u.x + u.w / 2,
        cy = u.y - sz * 0.35;
      ctx.translate(cx + q.dx, cy + q.dy);
      ctx.rotate(q.r);
      ctx.scale(q.s, q.s);
      ctx.translate(-cx, -cy);
      fn(u);
      ctx.restore();
    });
  if (s.shadow > 0 || s.shadowX || (s.shadowY && s.shadow >= 0 && s.shadow > 0))
    each((u) => {
      ctx.shadowColor = s.shadowColor;
      ctx.shadowBlur = s.shadow * k;
      ctx.shadowOffsetX = s.shadowX * k;
      ctx.shadowOffsetY = s.shadowY * k;
      ctx.fillStyle = s.shadowColor;
      if (s.stroke > 0) {
        ctx.lineWidth = s.stroke * 2 * k;
        ctx.strokeStyle = s.shadowColor;
        put(u, (t, x) => ctx.strokeText(t, x, u.y));
      }
      put(u, (t, x) => ctx.fillText(t, x, u.y));
    });
  if (s.stroke > 0)
    each((u) => {
      ctx.lineWidth = s.stroke * 2 * k;
      ctx.strokeStyle = s.strokeColor;
      put(u, (t, x) => ctx.strokeText(t, x, u.y));
    });
  each((u) => {
    ctx.fillStyle = fill;
    put(u, (t, x) => ctx.fillText(t, x, u.y));
  });
  return { x: lx(L.w) / k, y: top / k, w: L.w / k, h: L.h / k };
}
export function drawCaption(
  ctx: Ctx,
  s: CaptionStyle,
  text: string,
  words: Word[] | undefined,
  sw: number,
  sh: number,
  k: number,
  sec: number,
  durSec: number,
) {
  const ws = words?.length ? words.filter((w) => w.w) : undefined,
    str = ws ? ws.map((w) => w.w).join(' ') : text;
  if (!str.trim()) return;
  const L = layout(ctx, str, s, (sw * k * s.maxWidth) / 100, k),
    sz = s.size * k,
    top = (sh * k * s.posY) / 100 - L.h / 2,
    cx = (sw * k) / 2,
    bw = (sw * k * s.maxWidth) / 100;
  const lx = (w: number) => (s.align === 'left' ? cx - bw / 2 : s.align === 'right' ? cx + bw / 2 - w : cx - w / 2);
  let act = -1;
  if (ws) for (let i = 0; i < ws.length; i++) if (sec >= ws[i].t0 - 0.02) act = i;
  let sc = 1,
    al = 1;
  if (s.anim === 'pop') {
    sc = 0.7 + 0.3 * back(clamp(sec / 0.18, 0, 1));
    al = clamp(sec / 0.06, 0, 1);
  } else if (s.anim === 'fade') al = clamp(Math.min(sec / 0.12, (durSec - sec) / 0.12), 0, 1);
  ctx.save();
  ctx.globalAlpha = al;
  ctx.translate(cx, top + L.h / 2);
  ctx.scale(sc, sc);
  ctx.translate(-cx, -(top + L.h / 2));
  ctx.lineJoin = 'round';
  ctx.textBaseline = 'alphabetic';
  const Y = (l: Layout['lines'][0]) => top + l.y + (L.lh - sz) / 2 + L.asc + sz * 0.1;
  if (s.box) {
    const p = s.boxPad * k;
    ctx.fillStyle = rgba(s.boxColor, s.boxOpacity / 100);
    ctx.beginPath();
    for (const l of L.lines) ctx.roundRect(lx(l.w) - p, top + l.y - p * 0.25, l.w + 2 * p, L.lh + p * 0.5, s.boxRadius * k);
    ctx.fill();
  }
  const vis = (i: number) => !s.wordByWord || !ws || i <= act;
  const pass = (fn: (w: W, x: number, y: number, on: boolean) => void) => {
    for (const l of L.lines)
      for (const w of l.words)
        if (vis(w.i)) {
          const on = !!ws && w.i === act,
            x = lx(l.w) + w.x,
            y = Y(l);
          ctx.save();
          if (on && s.highlight === 'scale') {
            const c = x + w.w / 2,
              d = y - sz * 0.35;
            ctx.translate(c, d);
            ctx.scale(1.14, 1.14);
            ctx.translate(-c, -d);
          }
          fn(w, x, y, on);
          ctx.restore();
        }
  };
  if (s.highlight === 'box')
    pass((w, x, y, on) => {
      if (!on) return;
      ctx.fillStyle = s.highlightColor;
      ctx.beginPath();
      ctx.roundRect(x - sz * 0.16, y - L.asc - sz * 0.12, w.w + sz * 0.32, sz * 1.14, sz * 0.16);
      ctx.fill();
    });
  if (s.shadow > 0)
    pass((w, x, y) => {
      ctx.shadowColor = s.shadowColor;
      ctx.shadowBlur = s.shadow * k;
      ctx.shadowOffsetX = s.shadowX * k;
      ctx.shadowOffsetY = s.shadowY * k;
      ctx.fillStyle = s.shadowColor;
      ctx.fillText(w.text, x, y);
    });
  if (s.stroke > 0)
    pass((w, x, y) => {
      ctx.lineWidth = s.stroke * 2 * k;
      ctx.strokeStyle = s.strokeColor;
      ctx.strokeText(w.text, x, y);
    });
  pass((w, x, y, on) => {
    ctx.fillStyle = on && (s.highlight === 'color' || s.highlight === 'scale') ? s.highlightColor : s.color;
    ctx.fillText(w.text, x, y);
  });
  ctx.restore();
}
export function drawShape(ctx: Ctx, p: ShapeProps, sw: number, sh: number, k: number) {
  const w = p.w * k,
    h = p.h * k,
    x = (sw * k) / 2 - w / 2,
    y = (sh * k) / 2 - h / 2;
  ctx.beginPath();
  ctx.lineJoin = 'round';
  if (p.shape === 'rect') ctx.roundRect(x, y, w, h, p.radius * k);
  else if (p.shape === 'ellipse') ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, 7);
  else if (p.shape === 'triangle') {
    ctx.moveTo(x + w / 2, y);
    ctx.lineTo(x + w, y + h);
    ctx.lineTo(x, y + h);
    ctx.closePath();
  } else if (p.shape === 'star') {
    for (let i = 0; i < 10; i++) {
      const a = -Math.PI / 2 + (i * Math.PI) / 5,
        r = i % 2 ? 0.4 : 1;
      ctx.lineTo(x + w / 2 + ((Math.cos(a) * w) / 2) * r, y + h / 2 + ((Math.sin(a) * h) / 2) * r);
    }
    ctx.closePath();
  } else {
    const lw = Math.max(1, p.strokeW * k),
      y0 = y + h / 2;
    ctx.lineWidth = lw;
    ctx.lineCap = 'round';
    ctx.strokeStyle = p.stroke;
    if (p.shape === 'line') {
      ctx.moveTo(x, y0);
      ctx.lineTo(x + w, y0);
      ctx.stroke();
    } else {
      const hd = Math.max(lw * 3, h / 2);
      ctx.moveTo(x, y0);
      ctx.lineTo(x + w - hd * 0.8, y0);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(x + w, y0);
      ctx.lineTo(x + w - hd, y0 - hd * 0.6);
      ctx.lineTo(x + w - hd, y0 + hd * 0.6);
      ctx.closePath();
      ctx.fillStyle = p.stroke;
      ctx.fill();
    }
    return;
  }
  if (p.fillOn) {
    ctx.fillStyle = p.fill;
    ctx.fill();
  }
  if (p.strokeW > 0) {
    ctx.lineWidth = p.strokeW * k;
    ctx.strokeStyle = p.stroke;
    ctx.stroke();
  }
}
/** The outline of a free shape at frame f, between its animated versions. */
export function shapeAt(m: Mask, f: number): MaskPoint[] {
  const k = m.shapes;
  if (!k?.length) return m.points;
  if (f <= k[0].t) return k[0].p;
  const z = k[k.length - 1];
  if (f >= z.t) return z.p;
  let i = 0;
  while (k[i + 1].t <= f) i++;
  const a = k[i],
    b = k[i + 1];
  if (a.p.length !== b.p.length) return a.p;
  const u = (f - a.t) / (b.t - a.t);
  return a.p.map((p, n) => {
    const q = b.p[n],
      L = (x: number, y: number) => x + (y - x) * u;
    return { x: L(p.x, q.x), y: L(p.y, q.y), ix: L(p.ix, q.ix), iy: L(p.iy, q.iy), ox: L(p.ox, q.ox), oy: L(p.oy, q.oy) };
  });
}
export const drawable = (m: Mask) => m.type !== 'magic' && m.type !== 'color' && m.type !== 'luma';
export function maskPath(ctx: CanvasRenderingContext2D | Ctx | Path2D, m: Mask, f: number, W: number, H: number) {
  const cx = (ev(m.x, f) / 100) * W,
    cy = (ev(m.y, f) / 100) * H,
    w = (ev(m.w, f) / 100) * W,
    h = (ev(m.h, f) / 100) * H,
    r = (ev(m.rotation, f) * Math.PI) / 180,
    c = Math.cos(r),
    s = Math.sin(r),
    T = (x: number, y: number): [number, number] => [cx + x * w * c - y * h * s, cy + x * w * s + y * h * c];
  if (m.type === 'rect' && m.radius && ev(m.radius, f) > 0 && 'rotate' in ctx) {
    const k = ((Math.min(Math.abs(w), Math.abs(h)) / 2) * Math.min(100, ev(m.radius, f))) / 100,
      p = new Path2D();
    p.roundRect(-Math.abs(w) / 2, -Math.abs(h) / 2, Math.abs(w), Math.abs(h), k);
    const q = new Path2D();
    q.addPath(p, new DOMMatrix([c, s, -s, c, cx, cy]));
    (ctx as any).__p = q;
    return;
  }
  if (m.type === 'rect') {
    (
      [
        [-0.5, -0.5],
        [0.5, -0.5],
        [0.5, 0.5],
        [-0.5, 0.5],
      ] as const
    ).forEach(([x, y], i) => (i ? ctx.lineTo(...T(x, y)) : ctx.moveTo(...T(x, y))));
    ctx.closePath();
  } else if (m.type === 'ellipse') ctx.ellipse(cx, cy, Math.abs(w / 2), Math.abs(h / 2), r, 0, Math.PI * 2);
  else {
    const P = shapeAt(m, f);
    if (P.length < 2) return;
    const q = (p: MaskPoint, a: 'x' | 'i' | 'o') =>
      a === 'x' ? T(p.x, p.y) : a === 'i' ? T(p.x + p.ix, p.y + p.iy) : T(p.x + p.ox, p.y + p.oy);
    ctx.moveTo(...q(P[0], 'x'));
    for (let i = 0; i < P.length; i++) {
      const a = P[i],
        b = P[(i + 1) % P.length];
      ctx.bezierCurveTo(...q(a, 'o'), ...q(b, 'i'), ...q(b, 'x'));
    }
    ctx.closePath();
  }
}
let pad: OffscreenCanvas | null = null;
/** Brush strokes, gradients, and shapes that grow or shrink. */
function drawOne(tmp: Ctx, m: Mask, f: number, W: number, H: number, bl: string, ex: number) {
  if (m.type === 'linear') {
    const cx = (ev(m.x, f) / 100) * W,
      cy = (ev(m.y, f) / 100) * H,
      r = (ev(m.rotation, f) * Math.PI) / 180,
      l = Math.max(0.5, ((Math.abs(ev(m.h, f)) / 100) * H) / 2),
      dx = -Math.sin(r) * l,
      dy = Math.cos(r) * l,
      g = tmp.createLinearGradient(cx - dx, cy - dy, cx + dx, cy + dy);
    for (let i = 0; i <= 8; i++) {
      const u = i / 8,
        a = 1 - u * u * (3 - 2 * u);
      g.addColorStop(u, `rgba(255,255,255,${m.invert ? 1 - a : a})`);
    }
    tmp.fillStyle = g;
    tmp.fillRect(0, 0, W, H);
    return;
  }
  pad ||= new OffscreenCanvas(W, H);
  if (pad.width !== W || pad.height !== H) {
    pad.width = W;
    pad.height = H;
  }
  const x = pad.getContext('2d')!;
  x.globalCompositeOperation = 'source-over';
  x.filter = 'none';
  x.setTransform(1, 0, 0, 1, 0, 0);
  x.clearRect(0, 0, W, H);
  x.fillStyle = x.strokeStyle = '#fff';
  x.lineJoin = x.lineCap = 'round';
  if (m.type === 'brush') {
    const cx = ((ev(m.x, f) - 50) / 100) * W,
      cy = ((ev(m.y, f) - 50) / 100) * H,
      sx = ev(m.w, f) / 100,
      sy = ev(m.h, f) / 100,
      r = (ev(m.rotation, f) * Math.PI) / 180;
    x.translate(W / 2 + cx, H / 2 + cy);
    x.rotate(r);
    x.scale(sx, sy);
    x.translate(-W / 2, -H / 2);
    for (const s of m.strokes || []) {
      const d = Math.max(0.5, (s.s / 100) * H + ex * 2),
        soft = (1 - s.hard) * d * 0.25;
      x.globalCompositeOperation = s.erase ? 'destination-out' : 'source-over';
      x.filter = soft > 0.3 ? `blur(${soft}px)` : 'none';
      x.lineWidth = Math.max(0.5, d - soft * 2);
      x.beginPath();
      const p = s.p,
        n = p.length / 2,
        X = (i: number) => (p[i * 2] / 100) * W,
        Y = (i: number) => (p[i * 2 + 1] / 100) * H;
      x.moveTo(X(0), Y(0));
      if (n === 1) x.lineTo(X(0) + 0.01, Y(0));
      for (let i = 1; i < n - 1; i++) x.quadraticCurveTo(X(i), Y(i), (X(i) + X(i + 1)) / 2, (Y(i) + Y(i + 1)) / 2);
      if (n > 1) x.lineTo(X(n - 1), Y(n - 1));
      x.stroke();
    }
    x.setTransform(1, 0, 0, 1, 0, 0);
    x.filter = 'none';
  } else {
    x.beginPath();
    (x as any).__p = null;
    maskPath(x, m, f, W, H);
    const q = (x as any).__p as Path2D | null;
    q ? x.fill(q) : x.fill();
    if (ex) {
      x.lineWidth = Math.abs(ex) * 2;
      if (ex < 0) x.globalCompositeOperation = 'destination-out';
      q ? x.stroke(q) : x.stroke();
    }
    (x as any).__p = null;
  }
  if (m.invert) {
    x.globalCompositeOperation = 'source-out';
    x.fillRect(0, 0, W, H);
  }
  x.globalCompositeOperation = 'source-over';
  tmp.filter = bl;
  tmp.drawImage(pad, 0, 0);
  tmp.filter = 'none';
}
export function drawMasks(ctx: Ctx, tmp: Ctx, masks: Mask[], f: number, W: number, H: number) {
  const on = masks.filter((m) => m.enabled);
  ctx.globalCompositeOperation = 'source-over';
  ctx.filter = 'none';
  ctx.fillStyle = on[0]?.mode === 'subtract' || on[0]?.mode === 'intersect' ? '#fff' : '#000';
  ctx.fillRect(0, 0, W, H);
  for (const m of on) {
    tmp.filter = 'none';
    tmp.globalAlpha = 1;
    tmp.clearRect(0, 0, W, H);
    if (!drawable(m)) continue;
    const fe = (ev(m.feather, f) / 1080) * H * 0.5,
      bl = fe > 0.2 ? `blur(${fe}px)` : 'none',
      ex = m.expand ? (ev(m.expand, f) / 1080) * H : 0;
    tmp.fillStyle = '#fff';
    if (m.type === 'linear' || m.type === 'brush' || ex || (m.type === 'rect' && m.radius)) drawOne(tmp, m, f, W, H, bl, ex);
    else {
      tmp.filter = bl;
      tmp.beginPath();
      maskPath(tmp, m, f, W, H);
      if (m.invert) tmp.rect(-W, -H, W * 3, H * 3);
      tmp.fill('evenodd');
      tmp.filter = 'none';
    }
    const op = clamp(ev(m.opacity, f) / 100, 0, 1);
    if (m.mode === 'add') {
      ctx.globalCompositeOperation = 'source-over';
      ctx.globalAlpha = op;
      ctx.drawImage(tmp.canvas, 0, 0);
    } else if (m.mode === 'subtract') {
      tmp.globalCompositeOperation = 'source-in';
      tmp.fillStyle = '#000';
      tmp.fillRect(0, 0, W, H);
      tmp.globalCompositeOperation = 'source-over';
      ctx.globalAlpha = op;
      ctx.drawImage(tmp.canvas, 0, 0);
    } else {
      tmp.globalCompositeOperation = 'destination-over';
      tmp.fillStyle = '#000';
      tmp.fillRect(0, 0, W, H);
      tmp.globalCompositeOperation = 'source-over';
      ctx.globalCompositeOperation = 'multiply';
      ctx.globalAlpha = op;
      ctx.drawImage(tmp.canvas, 0, 0);
      ctx.globalCompositeOperation = 'source-over';
    }
    ctx.globalAlpha = 1;
  }
}
const isA = (p: any) => typeof p === 'object';
export const maskMoves = (l: Mask[]) =>
  l.some(
    (m) => [m.x, m.y, m.w, m.h, m.rotation, m.feather, m.opacity, m.expand, m.radius].some(isA) || (m.shapes?.length || 0) > 1,
  );
export const maskAnimated = (c: Clip) => maskMoves(c.masks);
