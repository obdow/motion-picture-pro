// Face finding, motion analysis and person mattes. Runs in its own process so a slow model never blocks the editor.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawn, ChildProcess } from 'node:child_process';
import { segment, follow } from './select';
import { erase } from './erase';
const port = (process as any).parentPort;
/** Playback asked for the machine: wait between frames */ let paused = 0;
const hold = async () => {
  while (paused && Date.now() - paused < 600000) await new Promise((r) => setTimeout(r, 120));
};
const FF = process.env.RW_FF || 'ffmpeg';
let ort: any = null;
const sessions = new Map<string, Promise<{ s: any; ep: string }>>();
const kids = new Set<ChildProcess>();
const stopped = new Set<string>();
const O = () => {
  if (ort) return ort;
  const own = path.join(process.env.RW_RES || '', 'vision');
  if (fs.existsSync(path.join(own, 'onnxruntime-node'))) {
    process.env.NODE_PATH = own;
    (require('node:module') as any)._initPaths();
  }
  ort = require('onnxruntime-node');
  return ort;
};
async function session(file: string, cpu = false) {
  const k = file + cpu;
  let p = sessions.get(k);
  if (!p) {
    p = (async () => {
      const o = {
        intraOpNumThreads: Math.max(2, Math.floor(os.cpus().length / 2)),
        graphOptimizationLevel: 'all',
        logSeverityLevel: 3,
      };
      if (!cpu && process.platform === 'win32')
        try {
          return {
            s: await O().InferenceSession.create(file, {
              ...o,
              executionProviders: ['dml'],
              enableMemPattern: false,
              executionMode: 'sequential',
            }),
            ep: 'dml',
          };
        } catch {
          /* no usable GPU */
        }
      return { s: await O().InferenceSession.create(file, { ...o, executionProviders: ['cpu'] }), ep: 'cpu' };
    })();
    sessions.set(k, p);
  }
  return p;
}
const ff = (args: string[], stdin = false) => {
  const p = spawn(
    FF,
    ['-hide_banner', '-nostdin', '-v', 'error', ...args].filter((a) => !(stdin && a === '-nostdin')),
    { stdio: [stdin ? 'pipe' : 'ignore', 'pipe', 'pipe'], windowsHide: true },
  );
  kids.add(p);
  p.on('close', () => kids.delete(p));
  return p;
};
/** Read fixed-size frames one at a time, holding the decoder back while we think. */
async function* frames(args: string[], bytes: number): AsyncGenerator<Buffer> {
  const p = ff(args);
  let err = '';
  p.stderr!.on('data', (d) => {
    err = (err + d).slice(-600);
  });
  let buf = Buffer.allocUnsafe(bytes),
    o = 0;
  const code = new Promise<number>((r) => p.on('close', (c) => r(c ?? -1)));
  try {
    for await (const c of p.stdout as AsyncIterable<Buffer>) {
      let k = 0;
      while (k < c.length) {
        const n = Math.min(c.length - k, bytes - o);
        c.copy(buf, o, k, k + n);
        o += n;
        k += n;
        if (o === bytes) {
          yield buf;
          buf = Buffer.allocUnsafe(bytes);
          o = 0;
        }
      }
    }
    const c = await code;
    if (c !== 0 && err) throw new Error(err.trim());
  } finally {
    p.kill('SIGKILL');
  }
}
interface Face {
  x: number;
  y: number;
  w: number;
  h: number;
  s: number;
}
function decodeFaces(out: any, N: number, th: number): Face[] {
  const c: Face[] = [];
  for (const s of [8, 16, 32]) {
    const cls = out[`cls_${s}`].data,
      obj = out[`obj_${s}`].data,
      bb = out[`bbox_${s}`].data,
      n = N / s;
    for (let r = 0; r < n; r++)
      for (let q = 0; q < n; q++) {
        const i = r * n + q,
          sc = Math.sqrt(Math.max(0, Math.min(1, cls[i])) * Math.max(0, Math.min(1, obj[i])));
        if (sc < th) continue;
        const w = Math.exp(bb[i * 4 + 2]) * s,
          h = Math.exp(bb[i * 4 + 3]) * s;
        c.push({ x: (q + bb[i * 4]) * s, y: (r + bb[i * 4 + 1]) * s, w, h, s: sc });
      }
  }
  c.sort((a, b) => b.s - a.s);
  const k: Face[] = [];
  for (const f of c)
    if (
      !k.some((g) => {
        const x = Math.max(0, Math.min(f.x + f.w / 2, g.x + g.w / 2) - Math.max(f.x - f.w / 2, g.x - g.w / 2)),
          y = Math.max(0, Math.min(f.y + f.h / 2, g.y + g.h / 2) - Math.max(f.y - f.h / 2, g.y - g.h / 2)),
          v = x * y;
        return v / (f.w * f.h + g.w * g.h - v) > 0.35;
      })
    )
      k.push(f);
  return k.slice(0, 8);
}
/** Where to look, a few times a second: faces, the center of movement, and hard cuts. */
async function focus(m: any) {
  const N = 640,
    F = m.rate || 5,
    k = Math.min(N / m.w, N / m.h),
    W = Math.round((m.w * k) / 2) * 2,
    H = Math.round((m.h * k) / 2) * 2,
    { s } = await session(m.faces),
    out: any[] = [],
    G = 48,
    GH = Math.max(8, Math.round((G * H) / W));
  let prev: Float32Array | null = null,
    i = 0;
  const inp = new Float32Array(3 * N * N),
    total = Math.max(1, m.dur * F);
  for await (const b of frames(
    [
      ...(m.a > 0 ? ['-ss', String(m.a)] : []),
      '-i',
      m.file,
      '-t',
      String(m.dur),
      '-map',
      '0:v:0',
      '-an',
      '-vf',
      `fps=${F}:start_time=0,scale=${W}:${H}:flags=area`,
      '-f',
      'rawvideo',
      '-pix_fmt',
      'bgr24',
      '-',
    ],
    W * H * 3,
  )) {
    if (stopped.has(m.id)) throw new Error('Cancelled');
    await hold();
    inp.fill(0);
    for (let y = 0; y < H; y++)
      for (let x = 0; x < W; x++) {
        const p = (y * W + x) * 3,
          q = y * N + x;
        inp[q] = b[p];
        inp[q + N * N] = b[p + 1];
        inp[q + 2 * N * N] = b[p + 2];
      }
    const r = await s.run({ input: new (O().Tensor)('float32', inp, [1, 3, N, N]) }),
      faces = decodeFaces(r, N, 0.6).map((f) => [f.x / W, f.y / H, f.w / W, f.h / H, f.s].map((v) => +v.toFixed(4)));
    const g = new Float32Array(G * GH);
    for (let y = 0; y < GH; y++)
      for (let x = 0; x < G; x++) {
        let v = 0,
          n = 0;
        const x0 = Math.floor((x * W) / G),
          x1 = Math.floor(((x + 1) * W) / G),
          y0 = Math.floor((y * H) / GH),
          y1 = Math.floor(((y + 1) * H) / GH);
        for (let yy = y0; yy < y1; yy += 2)
          for (let xx = x0; xx < x1; xx += 2) {
            const p = (yy * W + xx) * 3;
            v += b[p] * 0.11 + b[p + 1] * 0.59 + b[p + 2] * 0.3;
            n++;
          }
        g[y * G + x] = v / Math.max(1, n);
      }
    let mx = 0,
      my = 0,
      e = 0,
      d = 0;
    if (prev) {
      const D = g.map((v, j) => Math.abs(v - prev![j]));
      d = D.reduce((a, v) => a + v, 0) / D.length;
      const med = [...D].sort((a, c) => a - c)[D.length >> 1];
      D.forEach((v, j) => {
        const w = Math.max(0, v - med * 1.5 - 3);
        e += w;
        mx += (w * ((j % G) + 0.5)) / G;
        my += (w * (Math.floor(j / G) + 0.5)) / GH;
      });
      if (e > 0) {
        mx /= e;
        my /= e;
      }
    }
    prev = g;
    out.push({
      t: +(m.a + i / F).toFixed(3),
      f: faces,
      m: [+mx.toFixed(4), +my.toFixed(4), +(e / g.length).toFixed(3)],
      cut: d > 28 ? 1 : 0,
    });
    if (++i % 5 === 0) port.postMessage({ id: m.id, progress: Math.min(0.99, i / total) });
  }
  fs.writeFileSync(m.out + '.part', JSON.stringify(out));
  fs.renameSync(m.out + '.part', m.out);
  return out.length;
}
/** Person cut-out as a grayscale video, frame-for-frame with the source range. */
async function matte(m: any) {
  let { s, ep } = await session(m.model);
  const T = O().Tensor,
    k = Math.min(1, m.height / m.h),
    W = Math.round((m.w * k) / 2) * 2,
    H = Math.round((m.h * k) / 2) * 2,
    dr = Math.min(1, m.inner / Math.max(W, H)),
    zero = () => [1, 2, 3, 4].map(() => new T('float32', new Float32Array(1), [1, 1, 1, 1]));
  let r = zero(),
    n = 0;
  const total = Math.max(1, (m.dur * m.fps.num) / m.fps.den),
    fps = `${m.fps.num}/${m.fps.den}`,
    px = W * H,
    src = new Float32Array(3 * px),
    dst = Buffer.alloc(px);
  const enc = ff(
    [
      '-y',
      '-f',
      'rawvideo',
      '-pix_fmt',
      'gray',
      '-s',
      `${W}x${H}`,
      '-r',
      fps,
      '-i',
      'pipe:0',
      '-vf',
      'format=yuv420p',
      '-c:v',
      'libx264',
      '-preset',
      'veryfast',
      '-crf',
      '14',
      '-g',
      '12',
      '-bf',
      '0',
      '-color_range',
      'tv',
      '-colorspace',
      'bt709',
      '-color_primaries',
      'bt709',
      '-color_trc',
      'bt709',
      '-movflags',
      '+faststart',
      '-f',
      'mp4',
      m.out + '.part',
    ],
    true,
  );
  let err = '';
  enc.stderr!.on('data', (d) => {
    err = (err + d).slice(-600);
  });
  enc.stdin!.on('error', () => 0);
  const done = new Promise<number>((z) => enc.on('close', (c) => z(c ?? -1)));
  try {
    for await (const b of frames(
      [
        ...(m.a > 0 ? ['-ss', String(Math.max(0, m.a - (0.25 * m.fps.den) / m.fps.num))] : []),
        '-i',
        m.file,
        '-t',
        String(m.dur),
        '-map',
        '0:v:0',
        '-an',
        '-vf',
        `fps=${fps}:start_time=0,scale=${W}:${H}:flags=area`,
        '-f',
        'rawvideo',
        '-pix_fmt',
        'rgb24',
        '-',
      ],
      px * 3,
    )) {
      if (stopped.has(m.id)) throw new Error('Cancelled');
      await hold();
      for (let i = 0; i < px; i++) {
        src[i] = b[i * 3] / 255;
        src[i + px] = b[i * 3 + 1] / 255;
        src[i + 2 * px] = b[i * 3 + 2] / 255;
      }
      const go = () =>
        s.run(
          {
            src: new T('float32', src, [1, 3, H, W]),
            r1i: r[0],
            r2i: r[1],
            r3i: r[2],
            r4i: r[3],
            downsample_ratio: new T('float32', new Float32Array([dr]), [1]),
          },
          ['pha', 'r1o', 'r2o', 'r3o', 'r4o'],
        );
      let o: any;
      try {
        o = await go();
        if (ep === 'dml' && n < 3 && !Number.isFinite(o.pha.data[px >> 1])) throw new Error('bad output');
      } catch (e) {
        if (ep !== 'dml') throw e;
        ({ s, ep } = await session(m.model, true));
        r = zero();
        o = await go();
      }
      r = [o.r1o, o.r2o, o.r3o, o.r4o];
      const a = o.pha.data as Float32Array;
      for (let i = 0; i < px; i++) dst[i] = a[i] <= 0 ? 0 : a[i] >= 1 ? 255 : Math.round(a[i] * 255);
      if (!enc.stdin!.write(Buffer.from(dst)))
        await new Promise<void>((z) => {
          const q = () => {
            enc.stdin!.off('drain', q);
            enc.off('close', q);
            z();
          };
          enc.stdin!.on('drain', q);
          enc.on('close', q);
        });
      if (++n % 4 === 0) port.postMessage({ id: m.id, progress: Math.min(0.99, n / total), note: ep });
    }
  } catch (e) {
    enc.kill('SIGKILL');
    fs.rmSync(m.out + '.part', { force: true });
    throw e;
  }
  enc.stdin!.end();
  if ((await done) !== 0) throw new Error(err || 'The cut-out could not be saved');
  fs.renameSync(m.out + '.part', m.out);
  return { frames: n, ep };
}
if (port)
  port.on('message', async (e: any) => {
    const m = e.data;
    if (m.cmd === 'stop') {
      stopped.add(m.id);
      return;
    }
    if (m.cmd === 'hold') {
      paused = m.on ? Date.now() : 0;
      return;
    }
    const env = {
      get T() {
        return O().Tensor;
      },
      session,
      ff,
      frames,
      stopped,
      post: (x: any) => port.postMessage(x),
      hold,
    };
    try {
      port.postMessage({
        id: m.id,
        ok:
          m.cmd === 'focus'
            ? await focus(m)
            : m.cmd === 'segment'
              ? await segment(env, m)
              : m.cmd === 'follow'
                ? await follow(env, m)
                : m.cmd === 'erase'
                  ? await erase(env, m)
                  : await matte(m),
      });
    } catch (x: any) {
      port.postMessage({ id: m.id, err: String(x?.message || x) });
    }
    stopped.delete(m.id);
  });
process.on('exit', () => kids.forEach((k) => k.kill('SIGKILL')));
