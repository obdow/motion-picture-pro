import type { Blend, Clip, Effect, Grade, Lut, Media, Project, Sequence, Wheel, Mask } from '../core/types';
import { clamp, ev, fpsVal, isAnim } from '../core/time';
import { EFFECT, EffectDef, TRANSITION } from './effects';
import * as G from './glsl';
import { drawable, drawCaption, drawMasks, drawShape, drawText, maskMoves, textAnimated } from './text';
import { bakeCurves, hasCurves, hasHue, lutFloats } from './lut';
import { LayerRef, srcT, viewAt, visTracks } from './plan';
import type { Frame } from '../media/readers';
import { isHdr } from '../media/readers';
export interface RT {
  tex: WebGLTexture;
  fbo: WebGLFramebuffer;
  w: number;
  h: number;
  mips?: boolean;
}
export interface Got {
  a: Frame;
  b?: Frame | null;
  mix: number;
}
export type Getter = (key: string) => Got | null;
interface Layer {
  rt: RT;
  box: [number, number, number, number];
  cw: number;
  ch: number;
  px: number;
  own: boolean;
}
interface Tex {
  tex: WebGLTexture;
  w: number;
  h: number;
  id: any;
  used: number;
  mips: boolean;
  rt?: RT;
}
const BLENDS: Blend[] = [
  'normal',
  'multiply',
  'screen',
  'overlay',
  'darken',
  'lighten',
  'dodge',
  'burn',
  'hardlight',
  'softlight',
  'difference',
  'exclusion',
  'add',
  'subtract',
  'hue',
  'saturation',
  'color',
  'luminosity',
];
type M3 = number[]; // row major
const mul = (a: M3, b: M3): M3 => {
  const o = new Array(9);
  for (let r = 0; r < 3; r++)
    for (let c = 0; c < 3; c++) o[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
  return o;
};
export const inv3 = (m: M3): M3 => {
  const [a, b, c, d, e, f, g, h, i] = m,
    A = e * i - f * h,
    B = f * g - d * i,
    C = d * h - e * g,
    D = a * A + b * B + c * C || 1e-12;
  return [A, c * h - b * i, b * f - c * e, B, a * i - c * g, c * d - a * f, C, b * g - a * h, a * e - b * d].map((x) => x / D);
};
const T = (x: number, y: number): M3 => [1, 0, x, 0, 1, y, 0, 0, 1],
  Sc = (x: number, y: number): M3 => [x, 0, 0, 0, y, 0, 0, 0, 1],
  colM = (m: M3) => new Float32Array([m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]);
/** Maps unit content coordinates to sequence pixels. */
export function clipMatrix(c: Clip, f: number, cw: number, ch: number, sw: number, sh: number): M3 {
  const t = c.tf,
    k = ev(t.scale, f) / 100,
    sx = (k * ev(t.scaleX, f)) / 100,
    sy = (k * ev(t.scaleY, f)) / 100,
    r = (ev(t.rotation, f) * Math.PI) / 180,
    tx = (ev(t.tiltX, f) * Math.PI) / 180,
    ty = (ev(t.tiltY, f) * Math.PI) / 180,
    ax = ev(t.anchorX, f),
    ay = ev(t.anchorY, f),
    d = sh * 1.5;
  let m = mul(Sc(sx, sy), mul(T(-ax, -ay), mul(Sc(cw, ch), T(-0.5, -0.5))));
  m = mul([Math.cos(r), -Math.sin(r), 0, Math.sin(r), Math.cos(r), 0, 0, 0, 1], m);
  if (tx || ty) {
    const cx = Math.cos(tx),
      sxn = Math.sin(tx),
      cy = Math.cos(ty),
      sy2 = Math.sin(ty);
    m = mul([cy, 0, 0, sxn * sy2, cx, 0, (-cx * sy2) / d, sxn / d, 1], m);
  }
  return mul(T(sw / 2 + ev(t.x, f) + ax, sh / 2 + ev(t.y, f) + ay), m);
}
export function contentSize(c: Clip, m: Media | undefined, p: Project, sw: number, sh: number): [number, number] {
  if (c.type !== 'media' || !m) return [sw, sh];
  const q = m.sequenceId ? p.sequences[m.sequenceId] : null,
    w = q ? q.width : m.width || sw,
    h = q ? q.height : m.height || sh;
  if (c.fit === 'stretch') return [sw, sh];
  if (c.fit === 'native') return [w, h];
  const k = c.fit === 'fill' ? Math.max(sw / w, sh / h) : Math.min(sw / w, sh / h);
  return [w * k, h * k];
}
const primToXYZ = (p: number[]): M3 => {
  const [rx, ry, gx, gy, bx, by] = p,
    W = [0.3127 / 0.329, 1, (1 - 0.3127 - 0.329) / 0.329],
    M: M3 = [rx / ry, gx / gy, bx / by, 1, 1, 1, (1 - rx - ry) / ry, (1 - gx - gy) / gy, (1 - bx - by) / by],
    i = inv3(M),
    s = [0, 1, 2].map((r) => i[r * 3] * W[0] + i[r * 3 + 1] * W[1] + i[r * 3 + 2] * W[2]);
  return M.map((v, k) => v * s[k % 3]);
};
const P709 = inv3(primToXYZ([0.64, 0.33, 0.3, 0.6, 0.15, 0.06])),
  P2020 = [0.708, 0.292, 0.17, 0.797, 0.131, 0.046];
const XF: Record<string, [number, number[], number]> = {
  hlg: [1, P2020, 0],
  pq: [2, P2020, 0],
  slog3: [3, [0.766, 0.275, 0.225, 0.8, 0.089, -0.087], 1],
  vlog: [4, [0.73, 0.28, 0.165, 0.84, 0.1, -0.03], 1],
  logc3: [5, [0.684, 0.313, 0.221, 0.848, 0.0861, -0.102], 0],
  clog3: [6, [0.74, 0.27, 0.17, 1.14, 0.08, -0.1], 1],
  applelog: [7, P2020, 0],
  dlog: [8, [0.71, 0.31, 0.21, 0.88, 0.09, -0.08], 1],
  flog: [9, P2020, 1],
};
const XM = Object.fromEntries(Object.entries(XF).map(([k, v]) => [k, colM(mul(P709, primToXYZ(v[1])))]));
const P2020i = inv3(primToXYZ(P2020)),
  XM20 = Object.fromEntries(Object.entries(XF).map(([k, v]) => [k, colM(mul(P2020i, primToXYZ(v[1])))]));
const I3 = () => colM([1, 0, 0, 0, 1, 0, 0, 0, 1]);
/** Standard color to the HDR working space, matching the shader. */
export function sdrToHlg(c: number[]): [number, number, number] {
  const l = c.map((v) => Math.max(0, v) ** 2.2),
    r = [
      0.627404 * l[0] + 0.329283 * l[1] + 0.043313 * l[2],
      0.069097 * l[0] + 0.91954 * l[1] + 0.011362 * l[2],
      0.016391 * l[0] + 0.088013 * l[1] + 0.895595 * l[2],
    ].map((v) => v * 0.203),
    y = Math.max(1e-6, 0.2627 * r[0] + 0.678 * r[1] + 0.0593 * r[2]) ** (-1 / 6);
  return r.map((v) => {
    const e = v * y;
    return e <= 1 / 12 ? Math.sqrt(3 * e) : 0.17883277 * Math.log(12 * e - 0.28466892) + 0.55991073;
  }) as any;
}
export const autoTransform = (m: Media) =>
  m.inputTransform !== 'auto'
    ? m.inputTransform
    : /arib-std-b67/.test(m.color.trc)
      ? 'hlg'
      : /smpte2084/.test(m.color.trc)
        ? 'pq'
        : 'none';
export const hex = (h: string): [number, number, number] => {
  const n = parseInt(String(h).slice(1), 16) || 0;
  return [(n >> 16) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
};
const wheel = (w: Wheel): [number, number, number] => {
  const a = Math.atan2(w.y, w.x),
    m = Math.min(1, Math.hypot(w.x, w.y)),
    v = [Math.cos(a), Math.cos(a - 2.0944), Math.cos(a + 2.0944)];
  return v.map((x) => x * m) as any;
};

export class Compositor {
  gl: WebGL2RenderingContext;
  private progs = new Map<string, { p: WebGLProgram; u: Map<string, WebGLUniformLocation | null>; t: number }>();
  private free: RT[] = [];
  private slots = new Map<string, Tex>();
  private luts = new Map<string, { t: WebGLTexture; src: Lut }>();
  private curves = new WeakMap<object, WebGLTexture>();
  private curveList: WebGLTexture[] = [];
  private white: WebGLTexture;
  private white3: WebGLTexture;
  private tick = 0;
  lost = false;
  hdr = false;
  private col(h: string) {
    const c = hex(h);
    return this.hdr ? sdrToHlg(c) : c;
  }
  private c2: OffscreenCanvasRenderingContext2D;
  private c3: OffscreenCanvasRenderingContext2D;
  error = '';
  private zeroU: WebGLTexture;
  constructor(public canvas: HTMLCanvasElement | OffscreenCanvas) {
    const gl = (canvas as any).getContext('webgl2', {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      desynchronized: false,
      preserveDrawingBuffer: true,
      powerPreference: 'high-performance',
    }) as WebGL2RenderingContext | null;
    if (!gl) throw new Error('This computer does not offer WebGL 2. Update the graphics driver and restart Motion Picture Pro.');
    this.gl = gl;
    if (!gl.getExtension('EXT_color_buffer_float') && !gl.getExtension('EXT_color_buffer_half_float'))
      throw new Error(
        'This graphics driver does not support floating-point rendering. Update the driver and restart Motion Picture Pro.',
      );
    gl.getExtension('OES_texture_float_linear');
    canvas.addEventListener('webglcontextlost', (e) => {
      e.preventDefault();
      this.lost = true;
    });
    gl.bindVertexArray(gl.createVertexArray());
    gl.disable(gl.DITHER);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    this.white = this.tex();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255, 255, 255, 255]));
    this.white3 = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_3D, this.white3);
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA8, 1, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    this.zeroU = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, this.zeroU);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8UI, 1, 1, 0, gl.RED_INTEGER, gl.UNSIGNED_BYTE, new Uint8Array(1));
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    this.c2 = new OffscreenCanvas(16, 16).getContext('2d')!;
    this.c3 = new OffscreenCanvas(16, 16).getContext('2d')!;
  }
  private tex() {
    const gl = this.gl,
      t = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  }
  acquire(w: number, h: number): RT {
    w = Math.max(1, Math.round(w));
    h = Math.max(1, Math.round(h));
    const i = this.free.findIndex((r) => r.w === w && r.h === h);
    if (i >= 0) return this.free.splice(i, 1)[0];
    if (this.free.length > 14) {
      const r = this.free.shift()!;
      this.gl.deleteTexture(r.tex);
      this.gl.deleteFramebuffer(r.fbo);
    }
    return this.target(w, h, this.gl.RGBA16F, 1);
  }
  target(w: number, h: number, fmt: number, levels: number): RT {
    const gl = this.gl,
      tex = this.tex();
    gl.texStorage2D(gl.TEXTURE_2D, levels, fmt, w, h);
    if (levels > 1) gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    const fbo = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    return { tex, fbo, w, h };
  }
  release(r: RT) {
    this.free.push(r);
  }
  private prog(key: string, frag: string) {
    let p = this.progs.get(key);
    if (p) return p;
    const gl = this.gl,
      mk = (t: number, s: string) => {
        const h = gl.createShader(t)!;
        gl.shaderSource(h, s);
        gl.compileShader(h);
        return h;
      };
    const pr = gl.createProgram()!,
      v = mk(gl.VERTEX_SHADER, G.VERT),
      f = mk(gl.FRAGMENT_SHADER, frag);
    gl.attachShader(pr, v);
    gl.attachShader(pr, f);
    gl.linkProgram(pr);
    if (!gl.getProgramParameter(pr, gl.LINK_STATUS) && !gl.isContextLost()) {
      this.error = `${key}: ${gl.getShaderInfoLog(f)} ${gl.getProgramInfoLog(pr)}`;
      console.error(this.error);
    }
    gl.deleteShader(v);
    gl.deleteShader(f);
    p = { p: pr, u: new Map(), t: 0 };
    this.progs.set(key, p);
    return p;
  }
  /** Draw a full-target pass. */
  pass(
    key: string,
    frag: string,
    dst: RT | null,
    texs: Record<string, WebGLTexture | null>,
    u: Record<string, any>,
    vp?: [number, number, number, number],
  ) {
    const gl = this.gl,
      p = this.prog(key, frag);
    gl.useProgram(p.p);
    gl.bindFramebuffer(gl.FRAMEBUFFER, dst ? dst.fbo : null);
    if (vp) gl.viewport(...vp);
    else if (dst) gl.viewport(0, 0, dst.w, dst.h);
    const L = (n: string) => {
      let l = p.u.get(n);
      if (l === undefined) {
        l = gl.getUniformLocation(p.p, n);
        p.u.set(n, l);
      }
      return l;
    };
    let i = 0;
    for (const n in texs) {
      const l = L(n);
      if (!l) continue;
      gl.activeTexture(gl.TEXTURE0 + i);
      const d3 = n === 'u_lut';
      gl.bindTexture(
        d3 ? gl.TEXTURE_3D : gl.TEXTURE_2D,
        texs[n] || (d3 ? this.white3 : /^u_(y|u|v|al)$/.test(n) ? this.zeroU : this.white),
      );
      gl.uniform1i(l, i++);
    }
    gl.activeTexture(gl.TEXTURE0);
    for (const n in u) {
      const l = L(n);
      if (!l) continue;
      const v = u[n];
      if (typeof v === 'number') gl.uniform1f(l, v);
      else if (typeof v === 'boolean') gl.uniform1f(l, v ? 1 : 0);
      else if (v.i != null) typeof v.i === 'number' ? gl.uniform1i(l, v.i) : gl.uniform2i(l, v.i[0], v.i[1]);
      else if (v.m) gl.uniformMatrix3fv(l, false, v.m);
      else if (v.v4) gl.uniform4fv(l, v.v4);
      else if (v.length === 2) gl.uniform2f(l, v[0], v[1]);
      else if (v.length === 3) gl.uniform3f(l, v[0], v[1], v[2]);
      else if (v.length === 4) gl.uniform4f(l, v[0], v[1], v[2], v[3]);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  private clear(r: RT, c = [0, 0, 0, 0]) {
    const gl = this.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, r.fbo);
    gl.clearColor(c[0], c[1], c[2], c[3]);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }
  private slot(key: string, id: any, make: (old?: Tex) => { tex: WebGLTexture; w: number; h: number; rt?: RT }): Tex {
    let s = this.slots.get(key);
    if (s && s.id === id) {
      s.used = this.tick;
      return s;
    }
    const n = make(s);
    s = { ...n, id, used: this.tick, mips: false };
    this.slots.set(key, s);
    return s;
  }
  private frameTex(key: string, f: Frame, mips: boolean): Tex {
    const gl = this.gl,
      s = this.slot(key, f.id, (old) => {
        if (f.planes) {
          const p = f.planes,
            hi = p.pix !== 'yuv420p',
            sx = /444/.test(p.pix) ? 1 : 2,
            sy = p.pix === 'yuv420p' || p.pix === 'yuv420p10le' ? 2 : 1,
            B = hi ? 2 : 1,
            cw = p.w / sx,
            ch = p.h / sy,
            n = p.w * p.h * B,
            m = cw * ch * B,
            D = p.data;
          const up = (nm: string, off: number, w: number, h: number) => {
            const t = this.slots.get(key + nm)?.tex || gl.createTexture()!;
            gl.bindTexture(gl.TEXTURE_2D, t);
            for (const q of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, q, gl.NEAREST);
            if (hi) {
              let a = D.byteOffset + off;
              const v = a % 2 ? new Uint16Array(D.slice(off, off + w * h * 2).buffer) : new Uint16Array(D.buffer, a, w * h);
              gl.texImage2D(gl.TEXTURE_2D, 0, gl.R16UI, w, h, 0, gl.RED_INTEGER, gl.UNSIGNED_SHORT, v);
            } else gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8UI, w, h, 0, gl.RED_INTEGER, gl.UNSIGNED_BYTE, D, off);
            this.slots.set(key + nm, { tex: t, w, h, id: f.id, used: this.tick, mips: false });
            return t;
          };
          const y = up('#y', 0, p.w, p.h),
            u = up('#u', n, cw, ch),
            v = up('#v', n + m, cw, ch),
            al = p.pix === 'yuva444p10le' ? up('#a', n + 2 * m, p.w, p.h) : null;
          let rt = old?.rt;
          if (!rt || rt.w !== p.w || rt.h !== p.h) {
            if (rt) {
              gl.deleteTexture(rt.tex);
              gl.deleteFramebuffer(rt.fbo);
            } else if (old) gl.deleteTexture(old.tex);
            rt = this.target(p.w, p.h, gl.RGBA16F, Math.floor(Math.log2(Math.max(p.w, p.h))) + 1);
          }
          this.pass(
            'yuv',
            G.YUV,
            rt,
            { u_y: y, u_u: u, u_v: v, u_al: al },
            {
              u_sub: [sx, sy],
              u_max: hi ? 1023 : 255,
              u_range: { i: p.range === 'pc' ? 1 : 0 },
              u_hasA: { i: al ? 1 : 0 },
              u_k: p.matrix === 'bt2020' ? [0.2627, 0.0593] : p.matrix === 'smpte170m' ? [0.299, 0.114] : [0.2126, 0.0722],
            },
          );
          return { tex: rt.tex, w: p.w, h: p.h, rt };
        }
        if (old?.rt) {
          gl.deleteFramebuffer(old.rt.fbo);
          gl.deleteTexture(old.rt.tex);
          old = undefined;
        }
        const t = old?.tex || this.tex(),
          src: any = f.vf || f.bmp,
          w = f.vf ? f.vf.displayWidth : f.bmp!.width,
          h = f.vf ? f.vf.displayHeight : f.bmp!.height;
        gl.bindTexture(gl.TEXTURE_2D, t);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
        if (w > gl.getParameter(gl.MAX_TEXTURE_SIZE)) throw new Error('Image is too large for this graphics card');
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, src);
        return { tex: t, w, h };
      });
    if (mips && !s.mips) {
      gl.bindTexture(gl.TEXTURE_2D, s.tex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.generateMipmap(gl.TEXTURE_2D);
      s.mips = true;
    }
    return s;
  }
  private draw2d(key: string, id: any, w: number, h: number, fn: (c: OffscreenCanvasRenderingContext2D) => void): Tex {
    return this.slot(key, id, (old) => {
      const c = this.c2;
      if (c.canvas.width !== w || c.canvas.height !== h) {
        c.canvas.width = w;
        c.canvas.height = h;
      } else {
        c.setTransform(1, 0, 0, 1, 0, 0);
        c.globalAlpha = 1;
        c.filter = 'none';
        c.globalCompositeOperation = 'source-over';
        c.clearRect(0, 0, w, h);
      }
      c.save();
      fn(c);
      c.restore();
      const gl = this.gl,
        t = old?.tex || this.tex();
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, c.canvas);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      return { tex: t, w, h };
    });
  }
  private flat(key: string, l: Mask[], f: number, w: number, h: number): WebGLTexture {
    return this.draw2d(key, maskMoves(l) ? `${f}|${w}|${this.sig(l)}` : `${w}|${h}|${this.sig(l)}`, w, h, (x) => {
      if (this.c3.canvas.width !== w || this.c3.canvas.height !== h) {
        this.c3.canvas.width = w;
        this.c3.canvas.height = h;
      }
      drawMasks(x, this.c3, l, f, w, h);
    }).tex;
  }
  private solos = new WeakMap<Mask, Mask>();
  /** The mask by itself, at full strength */ private solo(m: Mask): Mask {
    let s = this.solos.get(m);
    if (!s) this.solos.set(m, (s = { ...m, mode: 'add', opacity: 100 }));
    return s;
  }
  private sigs = new WeakMap<Mask, number>();
  private sigN = 0;
  private sig(l: Mask[]) {
    return l
      .map((m) => {
        let n = this.sigs.get(m);
        if (!n) this.sigs.set(m, (n = ++this.sigN));
        return n;
      })
      .join();
  }
  /** One mask texture from a list of masks: shapes are drawn, selections and ranges are worked out on the graphics chip. */
  private maskOf(
    key: string,
    L: Layer,
    l: Mask[],
    f: number,
    get: Getter,
    hq: boolean,
    flip: number[],
  ): { tex: WebGLTexture; rt?: RT } {
    const k = Math.min(1, (hq ? 3840 : 1280) / Math.max(L.cw, L.ch)),
      w = Math.max(2, Math.round(L.cw * k)),
      h = Math.max(2, Math.round(L.ch * k));
    if (l.every(drawable)) return { tex: this.flat(key, l, f, w, h) };
    const u = h / 1080;
    let acc = this.acquire(w, h);
    this.clear(acc, l[0].mode === 'add' ? [0, 0, 0, 1] : [1, 1, 1, 1]);
    for (const m of l) {
      let one: RT | null = null,
        tex: WebGLTexture | null = null;
      if (drawable(m)) tex = this.flat(key + '#' + m.id, [this.solo(m)], f, w, h);
      else {
        one = this.acquire(w, h);
        if (m.type === 'magic') {
          const g = get(key.replace(/#mask.*$/, '') + '#s' + m.id);
          if (g) {
            const s = m.sel!;
            this.pass(
              'm-magic',
              G.M_MAGIC,
              one,
              { u_sel: this.frameTex(key.replace(/#mask.*$/, '') + '#s' + m.id, g.a, false).tex, u_pic: L.rt.tex },
              { u_box: L.box, u_flip: flip, u_snap: (s.snap ?? 50) / 100, u_lim: [0.12, 0.88] },
            );
          } else this.clear(one, [0, 0, 0, 1]);
        } else {
          const q = m.range!;
          this.pass(
            'm-range',
            G.M_RANGE,
            one,
            { u_pic: L.rt.tex },
            {
              u_box: L.box,
              u_r1: [q.hue / 360, q.hueW / 180, q.satLo / 100, q.satHi / 100],
              u_r2: [q.lumLo / 100, q.lumHi / 100, q.soft / 100],
              u_lum: { i: m.type === 'luma' ? 1 : 0 },
            },
          );
        }
        const two = (n: string, src: string, r2: number) => {
            for (const d of [
              [1, 0],
              [0, 1],
            ]) {
              const o = this.acquire(w, h);
              this.pass(n, src, o, { u_tex: one!.tex }, { u_dir: d, u_r: r2 });
              this.release(one!);
              one = o;
            }
          },
          ex = m.expand ? ev(m.expand, f) * u : 0,
          fe = ev(m.feather, f) * u * 0.5;
        if (Math.abs(ex) > 0.2) two('m-grow', G.M_GROW, ex);
        if (fe > 0.3) two('m-blur', G.M_BLUR, fe);
        tex = one.tex;
      }
      const o = this.acquire(w, h);
      this.pass(
        'm-join',
        G.M_JOIN,
        o,
        { u_a: acc.tex, u_b: tex },
        {
          u_mode: { i: m.mode === 'add' ? 0 : m.mode === 'subtract' ? 1 : 2 },
          u_inv: { i: m.invert && !drawable(m) ? 1 : 0 },
          u_op: clamp(ev(m.opacity, f) / 100, 0, 1),
        },
      );
      this.release(acc);
      acc = o;
      if (one) this.release(one);
    }
    return { tex: acc.tex, rt: acc };
  }
  /** Works out every mask a clip needs before anything changes its picture. */
  private maskSet(key: string, L: Layer, c: Clip, f: number, get: Getter, opt: Opts) {
    const on = c.masks.filter((m) => m.enabled && (m.type !== 'magic' || m.sel?.path)),
      old = !!(c.grade?.enabled && c.grade.secondaries.some((s) => s.enabled && s.useMask)),
      limits = (m: Mask) => m.use === 'limit' || (!m.use && old),
      made = new Map<string, { tex: WebGLTexture; rt?: RT } | null>(),
      flip = [c.tf.flipH ? 1 : 0, c.tf.flipV ? 1 : 0];
    const pick = (id?: string) => {
      if (!id) return null;
      let r = made.get(id);
      if (r === undefined) {
        const lim = on.filter(limits),
          l =
            id === '#cut'
              ? on.filter((m) => !limits(m))
              : id === 'all'
                ? lim.length
                  ? lim
                  : on
                : on.filter((m) => m.id === id).map((m) => (m.mode === 'add' ? m : this.solo(m)));
        r = l.length ? this.maskOf(`${key}#mask${id}`, L, l, f, get, !!opt.hq, flip) : null;
        made.set(id, r);
      }
      return r;
    };
    if (on.length) {
      pick('#cut');
      for (const e of c.effects) if (e.enabled) pick(e.mask);
      if (c.grade?.enabled) {
        pick(c.grade.mask);
        for (const s of c.grade.secondaries) if (s.enabled && s.useMask) pick(s.mask || 'all');
      }
    }
    const v = opt.maskView?.clip === c.id ? opt.maskView : null;
    if (v) pick(v.mask || 'all');
    return {
      pick: (id?: string) => (on.length && id && made.get(id)) || null,
      done: () => made.forEach((r) => r?.rt && this.release(r.rt)),
    };
  }
  private lutTex(p: Project, id?: string): { t: WebGLTexture; l: Lut } | null {
    const l = id && p.luts[id];
    if (!l) return null;
    const gl = this.gl;
    let e = this.luts.get(l.id);
    if (!e || e.src !== l) {
      const t = gl.createTexture()!;
      gl.bindTexture(gl.TEXTURE_3D, t);
      for (const a of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R])
        gl.texParameteri(gl.TEXTURE_3D, a, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA16F, l.size, l.size, l.size, 0, gl.RGBA, gl.FLOAT, lutFloats(l));
      e = { t, src: l };
      this.luts.set(l.id, e);
    }
    return { t: e.t, l };
  }
  private curveTex(g: Grade): WebGLTexture {
    let t = this.curves.get(g.curves);
    if (!t) {
      const gl = this.gl;
      t = this.tex();
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, 256, 2, 0, gl.RGBA, gl.FLOAT, bakeCurves(g));
      this.curves.set(g.curves, t);
      this.curveList.push(t);
      if (this.curveList.length > 64) gl.deleteTexture(this.curveList.shift()!);
    } else if (!this.gl.isTexture(t)) {
      this.curves.delete(g.curves);
      return this.curveTex(g);
    }
    return t;
  }
  grade(src: RT, g: Grade, f: number, p: Project, box: number[], pick: (id?: string) => { tex: WebGLTexture } | null): RT {
    const q = g.primary,
      E = (x: any) => ev(x, f),
      lut = this.lutTex(p, g.lut),
      out = this.acquire(src.w, src.h),
      S = g.secondaries.filter((s) => s.enabled).slice(0, 4),
      v = [1, 2, 3, 4].map(() => new Float32Array(16));
    S.forEach((s, i) => {
      v[0].set([s.hue / 360, s.hueW / 180, s.satLo / 100, s.satHi / 100], i * 4);
      v[1].set([s.lumLo / 100, s.lumHi / 100, s.exposure, s.saturation / 100], i * 4);
      v[2].set([s.soft / 100, (s.hueShift * Math.PI) / 180, s.temp / 100, s.contrast / 100], i * 4);
      v[3].set([s.invert ? 1 : 0, s.useMask && pick(s.mask || 'all') ? 1 : 0, 0, 0], i * 4);
    });
    const t = E(q.temp) / 100,
      ti = E(q.tint) / 100,
      wb = [2 ** (t * 0.55), 2 ** (-ti * 0.35), 2 ** (-t * 0.55)],
      n = 0.2126 * wb[0] + 0.7152 * wb[1] + 0.0722 * wb[2],
      li = wheel(q.lift),
      ga = wheel(q.gamma),
      gn = wheel(q.gain),
      of = wheel(q.offset);
    this.pass(
      'grade',
      G.GRADE,
      out,
      {
        u_tex: src.tex,
        u_curves: hasCurves(g) || hasHue(g) ? this.curveTex(g) : null,
        u_lut: lut?.t || null,
        ...Object.fromEntries(
          ['u_mask', 'u_maskB', 'u_maskC', 'u_maskD'].map((n, i) => [
            n,
            S[i]?.useMask ? pick(S[i].mask || 'all')?.tex || null : null,
          ]),
        ),
      },
      {
        u_hdr: { i: this.hdr ? 1 : 0 },
        u_exposure: E(q.exposure),
        u_contrast: 2 ** (E(q.contrast) / 100),
        u_pivot: E(q.pivot),
        u_sat: E(q.saturation) / 100,
        u_vib: E(q.vibrance) / 100,
        u_hi: E(q.highlights) / 100,
        u_sh: E(q.shadows) / 100,
        u_wh: E(q.whites) / 100,
        u_bl: E(q.blacks) / 100,
        u_hue: (E(q.hue) * Math.PI) / 180,
        u_wb: wb.map((x) => x / n),
        u_lift: li.map((x) => x * 0.14 + q.lift.l * 0.25),
        u_gamma: ga.map((x) => 2 ** (x * 0.6 + q.gamma.l * 1.2)),
        u_gain: gn.map((x) => 2 ** (x * 0.6 + q.gain.l * 1.2)),
        u_offset: of.map((x) => x * 0.14 + q.offset.l * 0.25),
        u_hasCurves: { i: hasCurves(g) ? 1 : 0 },
        u_hasHue: { i: hasHue(g) ? 1 : 0 },
        u_ns: { i: S.length },
        u_show: { i: g.showMask ? S.findIndex((s) => s.id === g.showMask) : -1 },
        u_s1: { v4: v[0] },
        u_s2: { v4: v[1] },
        u_s3: { v4: v[2] },
        u_s4: { v4: v[3] },
        u_hasMask: { i: 1 },
        u_box: box,
        u_lutN: { i: lut?.l.size || 0 },
        u_dmin: lut?.l.domainMin || [0, 0, 0],
        u_dmax: lut?.l.domainMax || [1, 1, 1],
        u_lutMix: g.lutMix / 100,
      },
    );
    return out;
  }
  private fxParams(d: EffectDef, e: Effect, f: number) {
    const o: Record<string, any> = {};
    for (const q of d.params) {
      const v = e.params[q.k] ?? q.def;
      o[q.k] = q.type === 'color' ? this.col(v as string) : typeof v === 'boolean' ? (v ? 1 : 0) : ev(v as any, f);
    }
    return o;
  }
  effect(src: RT, e: Effect, f: number, px: number, box: number[], time: number): RT {
    const d = EFFECT[e.type];
    if (!d || !d.passes.length) return src;
    const p = this.fxParams(d, e, f),
      orig = src;
    let cur = src;
    const U: Record<string, any> = {};
    for (const k in p) U[d.type === 'vignette' && k === 'size' ? 'u_sizeP' : 'u_' + k] = p[k];
    d.passes.forEach((ps, i) => {
      const down = ps.down ? ps.down(p, px) : 1,
        w = Math.max(1, Math.ceil(src.w / down)),
        h = Math.max(1, Math.ceil(src.h / down)),
        out = this.acquire(w, h);
      const decl = d.params
        .map(
          (q) =>
            `uniform ${q.type === 'color' ? 'vec3' : 'float'} ${d.type === 'vignette' && q.k === 'size' ? 'u_sizeP' : 'u_' + q.k};`,
        )
        .join('');
      this.pass(
        `fx-${d.type}-${i}`,
        G.FX_HEAD + decl + `\nvoid main(){${ps.frag}}`,
        out,
        { u_tex: cur.tex, u_orig: orig.tex },
        { ...U, u_size: [w, h], u_dir: ps.dir || [0, 0], u_time: time, u_px: px, u_down: down, u_box: box },
      );
      if (cur !== orig) this.release(cur);
      cur = out;
    });
    return cur;
  }
  private box(w: number, h: number, pad: number): [number, number, number, number] {
    return [pad / w, pad / h, 1 - pad / w, 1 - pad / h];
  }

  /** Source pixels + color + effects for one clip, before it is placed in the frame. */
  private layer(
    p: Project,
    s: Sequence,
    l: LayerRef,
    W: number,
    H: number,
    get: Getter,
    key: string,
    opt: Opts,
    depth: number,
  ): Layer | null {
    const { clip: c, local: f } = l,
      rs = W / s.width,
      fps = fpsVal(s.fps),
      fx = opt.noFx === c.id ? [] : c.effects.filter((e) => e.enabled && EFFECT[e.type]?.passes.length);
    let L: Layer;
    const time = f / fps;
    if (c.type === 'media') {
      const m = p.media[c.mediaId!];
      if (!m) return null;
      const [cw, ch] = contentSize(c, m, p, s.width, s.height),
        k = ev(c.tf.scale, f) / 100,
        need = Math.max(cw * Math.abs((k * ev(c.tf.scaleX, f)) / 100), ch * Math.abs((k * ev(c.tf.scaleY, f)) / 100)) * rs;
      let tex: WebGLTexture,
        w: number,
        h: number,
        lod = 0,
        uv = [1, 0, 0, 0, 1, 0, 0, 0, 1],
        t2: WebGLTexture | null = null,
        mix = 0,
        sub: RT | null = null;
      if (m.sequenceId) {
        const q = p.sequences[m.sequenceId];
        if (!q || depth > 8) return null;
        const kq = Math.min(
            opt.hq ? Math.max(1, Math.min(4, 7680 / Math.max(q.width, q.height))) : 1,
            Math.max(0.05, (need / Math.max(cw, ch)) * Math.max(cw / q.width, ch / q.height)),
          ),
          qw = Math.max(2, Math.round(q.width * kq)),
          qh = Math.max(2, Math.round(q.height * kq));
        sub = this.sequence(
          p,
          q,
          Math.floor(srcT(p, c, m, f, fps) * fpsVal(q.fps) + 0.01),
          qw,
          qh,
          get,
          { ...opt, noFx: undefined },
          key + '/',
          m.kind === 'multicam' ? (c.angle ?? 0) : undefined,
          depth + 1,
        );
        tex = sub.tex;
        w = qw;
        h = qh;
      } else {
        const g = get(key);
        if (!g) return null;
        const F = g.a,
          big = Math.max(F.w, F.h);
        const shrink = big / Math.max(1, need);
        lod = opt.hq
          ? Math.max(0, Math.ceil(Math.log2(shrink / 3) - 0.01), big > 4608 && shrink > 1.4 ? 1 : 0)
          : Math.max(0, Math.floor(Math.log2(shrink) + 0.02));
        const t = this.frameTex(key, F, lod > 0);
        tex = t.tex;
        w = F.w / 2 ** lod;
        h = F.h / 2 ** lod;
        if (F.rot === 90) uv = [0, 1, 0, -1, 0, 1, 0, 0, 1];
        else if (F.rot === 180) uv = [-1, 0, 1, 0, -1, 1, 0, 0, 1];
        else if (F.rot === 270) uv = [0, -1, 1, 1, 0, 0, 0, 0, 1];
        if (g.b && g.mix > 0.02) {
          t2 = this.frameTex(key + '#2', g.b, lod > 0).tex;
          mix = g.mix;
        }
      }
      w = Math.max(1, Math.round(w));
      h = Math.max(1, Math.round(h));
      const px = ((h / ch) * s.height) / 1080,
        pad = Math.min(
          Math.ceil(Math.max(0, ...fx.map((e) => EFFECT[e.type].pad?.(this.fxParams(EFFECT[e.type], e, f)) || 0)) * px),
          Math.round(h * 0.75),
        ),
        rt = this.acquire(w + 2 * pad, h + 2 * pad),
        box = this.box(rt.w, rt.h, pad),
        it = autoTransform(m),
        xf = XF[it],
        ilut = this.lutTex(p, m.inputLut),
        crop = [c.tf.cropL, c.tf.cropT, c.tf.cropR, c.tf.cropB].map((x) => ev(x, f) / 100);
      const er = c.erase?.on && !m.sequenceId ? get(key + '#fill') : null,
        eh = er ? get(key + '#hole') : null;
      this.pass(
        'source',
        G.SOURCE,
        rt,
        {
          u_tex: tex,
          u_tex2: t2,
          u_lut: ilut?.t || null,
          u_fill: er && eh ? this.frameTex(key + '#fill', er.a, false).tex : null,
          u_hole: er && eh ? this.frameTex(key + '#hole', eh.a, false).tex : null,
        },
        {
          u_hasFill: { i: er && eh ? 1 : 0 },
          u_uv: { m: colM(uv) },
          u_box: box,
          u_crop: crop,
          u_radius: ev(c.tf.radius, f) * px,
          u_size: [rt.w, rt.h],
          u_lod: lod,
          u_xf: { i: xf ? xf[0] : 0 },
          u_hdr: { i: this.hdr ? 1 : 0 },
          u_gm: { m: xf ? (this.hdr && !ilut ? XM20 : XM)[it] : I3() },
          u_tvcode: { i: xf && xf[2] && m.color.range === 'tv' ? 1 : 0 },
          u_lutN: { i: ilut?.l.size || 0 },
          u_dmin: ilut?.l.domainMin || [0, 0, 0],
          u_dmax: ilut?.l.domainMax || [1, 1, 1],
          u_blend: mix,
          u_flip: [c.tf.flipH ? 1 : 0, c.tf.flipV ? 1 : 0],
        },
      );
      if (sub) this.release(sub);
      L = { rt, box, cw, ch, px, own: true };
      const mg = c.matte?.on ? get(key + '#matte') : null;
      if (mg) this.cutout(L, c, this.frameTex(key + '#matte', mg.a, false).tex);
    } else {
      const up = clamp(ev(c.tf.scale, f) / 100, 1, 2),
        k = rs * up,
        w = Math.min(8192, Math.round(s.width * k)),
        h = Math.min(8192, Math.round(s.height * k)),
        px = h / 1080,
        id = `${w}`;
      let tex: WebGLTexture;
      if (c.type === 'solid') {
        const rt = this.acquire(w, h);
        this.clear(rt, [...this.col(c.color || '#000000'), 1]);
        L = { rt, box: [0, 0, 1, 1], cw: s.width, ch: s.height, px, own: true };
      } else {
        if (c.type === 'text' && c.text) {
          const an = textAnimated(c.text, f, c.dur);
          const t = c.text;
          const prev = this.slots.get(key);
          const sig: any = an ? `${f}|${id}|${c.dur}` : t;
          if (!an && prev && prev.w !== w) prev.id = null;
          if (an) this.slots.get(key) && (this.slots.get(key)!.id = null);
          tex = this.draw2d(key, sig, w, h, (x) => {
            drawText(x, t, s.width, s.height, k, f, c.dur);
          }).tex;
        } else if (c.type === 'shape' && c.shape) {
          const prev = this.slots.get(key);
          if (prev && prev.w !== w) prev.id = null;
          tex = this.draw2d(key, c.shape, w, h, (x) => drawShape(x, c.shape!, s.width, s.height, k)).tex;
        } else return null;
        const rt = this.acquire(w, h);
        const crop = [c.tf.cropL, c.tf.cropT, c.tf.cropR, c.tf.cropB].map((x) => ev(x, f) / 100);
        this.pass(
          'source',
          G.SOURCE,
          rt,
          { u_tex: tex, u_tex2: null, u_lut: null, u_fill: null, u_hole: null },
          {
            u_hasFill: { i: 0 },
            u_uv: { m: colM([1, 0, 0, 0, 1, 0, 0, 0, 1]) },
            u_box: [0, 0, 1, 1],
            u_crop: crop,
            u_radius: 0,
            u_size: [w, h],
            u_lod: 0,
            u_xf: { i: 0 },
            u_hdr: { i: this.hdr ? 1 : 0 },
            u_gm: { m: I3() },
            u_tvcode: { i: 0 },
            u_lutN: { i: 0 },
            u_blend: 0,
            u_flip: [c.tf.flipH ? 1 : 0, c.tf.flipV ? 1 : 0],
          },
        );
        L = { rt, box: [0, 0, 1, 1], cw: s.width, ch: s.height, px, own: true };
      }
    }
    this.process(p, L, c, f, fx, time, key, opt, get);
    return L;
  }
  private cutout(L: Layer, c: Clip, matte: WebGLTexture) {
    const m = c.matte!,
      mid = clamp(0.5 + m.edge * 0.045, 0.03, 0.97),
      wd = 0.04 + (m.feather / 100) * 0.46,
      lim = [Math.max(0, mid - wd), Math.min(1, mid + wd)],
      flip = [c.tf.flipH ? 1 : 0, c.tf.flipV ? 1 : 0],
      run = (mode: number, dst: RT, bg: WebGLTexture | null) =>
        this.pass(
          'matte',
          G.MATTE,
          dst,
          { u_tex: L.rt.tex, u_bg: bg, u_matte: matte },
          { u_box: L.box, u_flip: flip, u_lim: lim, u_mode: { i: mode } },
        );
    const out = this.acquire(L.rt.w, L.rt.h);
    if (m.mode === 'blur') {
      const b = this.acquire(L.rt.w, L.rt.h);
      run(1, b, null);
      const f = this.effect(b, { id: '', type: 'blur', enabled: true, params: { r: m.blur } }, 0, L.px, L.box, 0);
      run(2, out, f.tex);
      if (f !== b) this.release(f);
      this.release(b);
    } else run(m.mode === 'person' ? 1 : 0, out, null);
    this.release(L.rt);
    L.rt = out;
  }
  private process(
    p: Project,
    L: Layer,
    c: Clip,
    f: number,
    fx: Effect[],
    time: number,
    key: string,
    opt: Opts,
    get: Getter,
    cut?: (m: WebGLTexture | null) => void,
  ) {
    const swap = (r: RT) => {
        if (r !== L.rt) {
          this.release(L.rt);
          L.rt = r;
        }
      },
      M = this.maskSet(key, L, c, f, get, opt),
      only = (r: RT, id?: string, inv?: boolean) => {
        const m = id ? M.pick(id) : null;
        if (r === L.rt || !id || !m) return swap(r);
        const o = this.acquire(L.rt.w, L.rt.h);
        this.pass('m-mix', G.M_MIX, o, { u_a: L.rt.tex, u_b: r.tex, u_mask: m.tex }, { u_box: L.box, u_inv: { i: inv ? 1 : 0 } });
        this.release(r);
        swap(o);
      },
      run = (e: Effect) => only(this.effect(L.rt, e, f, L.px, L.box, time), e.mask, e.maskInvert);
    for (const e of fx) if (EFFECT[e.type].first) run(e);
    if (c.grade?.enabled && opt.noFx !== c.id)
      only(this.grade(L.rt, c.grade, f, p, L.box, M.pick), c.grade.mask, c.grade.maskInvert);
    for (const e of fx) if (!EFFECT[e.type].first) run(e);
    const v = opt.maskView?.clip === c.id ? opt.maskView : null,
      mt = M.pick('#cut'),
      vm = v && M.pick(v.mask || 'all');
    if (v && vm) {
      const o = this.acquire(L.rt.w, L.rt.h);
      this.pass('m-view', G.M_VIEW, o, { u_tex: L.rt.tex, u_mask: vm.tex }, { u_box: L.box, u_bw: { i: v.bw ? 1 : 0 } });
      swap(o);
      cut?.(null);
    } else if (cut) cut(mt?.tex || null);
    else if (mt) {
      const o = this.acquire(L.rt.w, L.rt.h);
      this.pass('mask', G.MASK, o, { u_tex: L.rt.tex, u_mask: mt.tex }, { u_box: L.box });
      swap(o);
    }
    M.done();
  }
  private place(acc: RT, s: Sequence, L: Layer, c: Clip, f: number, hq = false): RT {
    const W = acc.w,
      rs = W / s.width,
      n = c.tf.motionBlur > 0 && [c.tf.x, c.tf.y, c.tf.scale, c.tf.rotation, c.tf.scaleX, c.tf.scaleY].some(isAnim) ? 9 : 1,
      ms = new Float32Array(81),
      [bx, by, bz, bw] = L.box,
      full: M3 = [1 / (bz - bx), 0, -bx / (bz - bx), 0, 1 / (bw - by), -by / (bw - by), 0, 0, 1];
    for (let i = 0; i < n; i++)
      ms.set(
        colM(
          inv3(
            mul(
              mul(
                Sc(rs, rs),
                clipMatrix(c, n > 1 ? f + ((i / 8 - 0.5) * c.tf.motionBlur) / 100 : f, L.cw, L.ch, s.width, s.height),
              ),
              full,
            ),
          ),
        ),
        i * 9,
      );
    const out = this.acquire(W, acc.h);
    this.pass(
      'comp',
      G.COMP,
      out,
      { u_back: acc.tex, u_layer: L.rt.tex, u_mask: null },
      {
        u_blend: { i: BLENDS.indexOf(c.blend) },
        u_ns: { i: n },
        'u_inv[0]': { m: ms },
        u_opacity: clamp(ev(c.tf.opacity, f) / 100, 0, 1),
        u_size: [W, acc.h],
        u_box: [0, 0, 1, 1],
        u_hasMask: { i: 0 },
        u_hq: { i: hq && n === 1 ? 1 : 0 },
      },
    );
    this.release(acc);
    return out;
  }
  private backfill(acc: RT, s: Sequence, L: Layer, e: Effect, f: number): RT {
    const q = this.fxParams(EFFECT.bars, e, f),
      w = Math.round(acc.w / 4),
      h = Math.round(acc.h / 4),
      a = this.acquire(w, h),
      k = (Math.max(s.width / L.cw, s.height / L.ch) * q.z) / 100,
      m = mul(Sc(w / s.width, w / s.width), mul(T(s.width / 2, s.height / 2), mul(Sc(L.cw * k, L.ch * k), T(-0.5, -0.5)))),
      z = this.acquire(w, h);
    this.clear(z);
    const ms = new Float32Array(81);
    ms.set(colM(inv3(m)));
    this.pass(
      'comp',
      G.COMP,
      a,
      { u_back: z.tex, u_layer: L.rt.tex },
      {
        u_blend: { i: 0 },
        u_ns: { i: 1 },
        'u_inv[0]': { m: ms },
        u_opacity: 1,
        u_size: [w, h],
        u_box: L.box,
        u_hasMask: { i: 0 },
        u_hq: { i: 0 },
      },
    );
    this.release(z);
    const b = this.effect(a, { id: '', type: 'blur', enabled: true, params: { r: q.r } }, 0, h / 1080, [0, 0, 1, 1], 0);
    if (b !== a) this.release(a);
    const o = this.acquire(acc.w, acc.h),
      id = new Float32Array(81);
    id.set(colM(inv3(Sc(acc.w, acc.h))));
    const dk = this.acquire(w, h);
    this.pass(
      'dim',
      G.HEAD +
        'uniform sampler2D u_tex; uniform float u_d; void main(){ vec4 c=texture(u_tex,v_uv); o=vec4(c.rgb*(1.-u_d),c.a); }',
      dk,
      { u_tex: b.tex },
      { u_d: q.dim / 100 },
    );
    this.release(b);
    this.pass(
      'comp',
      G.COMP,
      o,
      { u_back: acc.tex, u_layer: dk.tex },
      {
        u_blend: { i: 0 },
        u_ns: { i: 1 },
        'u_inv[0]': { m: id },
        u_opacity: 1,
        u_size: [acc.w, acc.h],
        u_box: [0, 0, 1, 1],
        u_hasMask: { i: 0 },
        u_hq: { i: 0 },
      },
    );
    this.release(dk);
    this.release(acc);
    return o;
  }
  private put(acc: RT, p: Project, s: Sequence, l: LayerRef, get: Getter, prefix: string, opt: Opts, depth: number): RT {
    const c = l.clip,
      key = prefix + c.id;
    if (c.type === 'adjustment') {
      const L: Layer = {
        rt: this.acquire(acc.w, acc.h),
        box: [0, 0, 1, 1],
        cw: s.width,
        ch: s.height,
        px: acc.h / 1080,
        own: true,
      };
      this.pass('copy', G.COPY, L.rt, { u_tex: acc.tex }, {});
      const o = this.acquire(acc.w, acc.h),
        src = acc;
      this.process(
        p,
        L,
        c,
        l.local,
        c.effects.filter((e) => e.enabled && EFFECT[e.type]?.passes.length && opt.noFx !== c.id),
        l.local / fpsVal(s.fps),
        key,
        opt,
        get,
        (m) =>
          this.pass(
            'mixm',
            G.MIXM,
            o,
            { u_a: src.tex, u_b: L.rt.tex, u_mask: m },
            { u_hasMask: { i: m ? 1 : 0 }, u_opacity: clamp(ev(c.tf.opacity, l.local) / 100, 0, 1) },
          ),
      );
      this.release(L.rt);
      this.release(acc);
      return o;
    }
    const L = this.layer(p, s, l, acc.w, acc.h, get, key, opt, depth);
    if (!L) return acc;
    const bf = c.effects.find((e) => e.type === 'bars' && e.enabled);
    if (bf && opt.noFx !== c.id) acc = this.backfill(acc, s, L, bf, l.local);
    const o = this.place(acc, s, L, c, l.local, opt.hq);
    this.release(L.rt);
    return o;
  }
  /** Render a sequence frame to a premultiplied floating-point target. Caller releases it. */
  sequence(
    p: Project,
    s: Sequence,
    frame: number,
    W: number,
    H: number,
    get: Getter,
    opt: Opts = {},
    prefix = '',
    only?: number,
    depth = 0,
  ): RT {
    if (!depth) {
      this.hdr = !!s.hdr;
      this.tick++;
      if (this.tick % 60 === 0) this.sweep();
    }
    let acc = this.acquire(W, H);
    this.clear(acc);
    for (const t of visTracks(s, only)) {
      const v = viewAt(t, frame);
      if (!v) continue;
      if (v.kind === 'clip') {
        acc = this.put(acc, p, s, v.l, get, prefix, opt, depth);
        continue;
      }
      const side = (l?: LayerRef) => {
        const z = this.acquire(W, H);
        this.clear(z);
        return l
          ? this.put(
              z,
              p,
              s,
              { ...l, clip: l.clip.blend === 'normal' ? l.clip : { ...l.clip, blend: 'normal' } },
              get,
              prefix,
              opt,
              depth,
            )
          : z;
      };
      const a = side(v.a),
        b = side(v.b),
        d = TRANSITION[v.x.type] || TRANSITION.dissolve,
        o = this.acquire(W, H),
        U: Record<string, any> = {};
      for (const q of d.params || []) {
        const x = v.x.params[q.k] ?? q.def;
        U['u_' + q.k] = q.type === 'color' ? this.col(x as string) : Number(x);
      }
      this.pass(
        'tr-' + d.type,
        G.TR_HEAD +
          (d.params || []).map((q) => `uniform ${q.type === 'color' ? 'vec3' : 'float'} u_${q.k};`).join('') +
          `\nvoid main(){${d.frag}}`,
        o,
        { u_a_: a.tex, u_b_: b.tex },
        { ...U, u_p: v.p, u_ratio: W / H, u_time: frame / fpsVal(s.fps) },
      );
      this.release(a);
      this.release(b);
      const id = new Float32Array(81);
      id.set(colM(inv3(Sc(W, H))));
      const r = this.acquire(W, H);
      this.pass(
        'comp',
        G.COMP,
        r,
        { u_back: acc.tex, u_layer: o.tex },
        {
          u_blend: { i: BLENDS.indexOf((v.b || v.a)!.clip.blend) },
          u_ns: { i: 1 },
          'u_inv[0]': { m: id },
          u_opacity: 1,
          u_size: [W, H],
          u_box: [0, 0, 1, 1],
          u_hasMask: { i: 0 },
          u_hq: { i: 0 },
        },
      );
      this.release(o);
      this.release(acc);
      acc = r;
    }
    if (only == null && !opt.noCaptions)
      for (const t of s.tracks)
        if (t.kind === 'caption' && !t.muted && t.caption) {
          const c = t.clips.find((c) => frame >= c.start && frame < c.start + c.dur);
          if (!c?.text) continue;
          const key = `${prefix}${t.id}#cap`,
            fps = fpsVal(s.fps),
            sec = (frame - c.start) / fps,
            live = t.caption.anim !== 'none' || (t.caption.highlight !== 'none' && c.words?.length) || t.caption.wordByWord;
          const sl = this.slots.get(key);
          if (sl) sl.id = null;
          void live;
          const tx = this.draw2d(key, `${frame}`, W, H, (x) =>
            drawCaption(x, t.caption!, c.text!.text, c.words, s.width, s.height, W / s.width, sec, c.dur / fps),
          );
          let ctex = tx.tex,
            crt: RT | null = null;
          if (this.hdr) {
            crt = this.acquire(W, H);
            this.pass(
              'source',
              G.SOURCE,
              crt,
              { u_tex: tx.tex, u_tex2: null, u_lut: null },
              {
                u_uv: { m: I3() },
                u_box: [0, 0, 1, 1],
                u_crop: [0, 0, 0, 0],
                u_radius: 0,
                u_size: [W, H],
                u_lod: 0,
                u_xf: { i: 0 },
                u_hdr: { i: 1 },
                u_gm: { m: I3() },
                u_tvcode: { i: 0 },
                u_lutN: { i: 0 },
                u_blend: 0,
                u_flip: [0, 0],
              },
            );
            ctex = crt.tex;
          }
          const id = new Float32Array(81);
          id.set(colM(inv3(Sc(W, H))));
          const r = this.acquire(W, H);
          this.pass(
            'comp',
            G.COMP,
            r,
            { u_back: acc.tex, u_layer: ctex },
            {
              u_blend: { i: 0 },
              u_ns: { i: 1 },
              'u_inv[0]': { m: id },
              u_opacity: 1,
              u_size: [W, H],
              u_box: [0, 0, 1, 1],
              u_hasMask: { i: 0 },
              u_hq: { i: 0 },
            },
          );
          if (crt) this.release(crt);
          this.release(acc);
          acc = r;
        }
    return acc;
  }
  present(r: RT, bg: string, check = false) {
    const gl = this.gl,
      c = this.canvas;
    gl.viewport(0, 0, c.width, c.height);
    this.pass(
      'present',
      G.PRESENT,
      null,
      { u_tex: r.tex },
      { u_bg: [...hex(bg), 1], u_check: { i: check ? 1 : 0 }, u_hdr: { i: this.hdr ? 1 : 0 }, u_size: [r.w, r.h] },
      [0, 0, c.width, c.height],
    );
  }
  /** Small 8-bit copy for scopes, stills and color picking. Rows run top to bottom. */
  /** Draw a finished picture (a rendered preview) into a working target. */
  picture(key: string, f: Frame, w: number, h: number): RT {
    const t = this.frameTex(key, f, false),
      o = this.acquire(w, h);
    this.pass('copy', G.COPY, o, { u_tex: t.tex }, {});
    return o;
  }
  read(r: RT, w: number, h: number, bg = '#000000', straight = false, display = false): Uint8Array {
    const gl = this.gl;
    if (!this.small || this.small.w !== w || this.small.h !== h) {
      if (this.small) {
        gl.deleteTexture(this.small.tex);
        gl.deleteFramebuffer(this.small.fbo);
      }
      this.small = this.target(w, h, gl.RGBA8, 1);
    }
    if (straight) this.pass('outrgba', G.OUTRGBA, this.small, { u_tex: r.tex }, { u_straight: { i: 1 } });
    else
      this.pass(
        'flat',
        G.HEAD +
          G.HDRLIB +
          'uniform sampler2D u_tex; uniform vec4 u_bg; uniform int u_map; void main(){ vec4 c=texture(u_tex,v_uv); if(u_map==1&&c.a>0.) c.rgb=hlg2sdr(c.rgb/c.a)*c.a; o=vec4(clamp(c.rgb+u_bg.rgb*(1.-c.a),0.,1.),1.); }',
        this.small,
        { u_tex: r.tex },
        { u_bg: [...hex(bg), 1], u_map: { i: display && this.hdr ? 1 : 0 } },
      );
    const o = new Uint8Array(w * h * 4);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.small.fbo);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, o);
    return o;
  }
  private small: RT | null = null;
  private sweep() {
    const gl = this.gl;
    for (const [k, s] of this.slots)
      if (this.tick - s.used > 240) {
        if (s.rt) gl.deleteFramebuffer(s.rt.fbo);
        gl.deleteTexture(s.tex);
        this.slots.delete(k);
      }
  }
  dispose() {
    this.gl.getExtension('WEBGL_lose_context')?.loseContext();
  }
}
export interface Opts {
  noFx?: string;
  noCaptions?: boolean;
  /** Full-quality resizing, for exports and saved frames. */ hq?: boolean;
  /** Show a clip's masks instead of using them */ maskView?: { clip: string; mask?: string; bw: boolean };
}
void isHdr;
