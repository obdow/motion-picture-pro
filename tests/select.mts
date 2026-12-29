// Runs the select engine on sample footage without the app. node --experimental-strip-types tests/select.mts
import { TEST } from './env.mjs';
import * as S from '../electron/select.ts';
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
const ort = createRequire(import.meta.url)('onnxruntime-node');
const ss = new Map<string, any>();
const ff = (a: string[], stdin = false) =>
  spawn('ffmpeg', ['-hide_banner', '-v', 'error', ...(stdin ? [] : ['-nostdin']), ...a], {
    stdio: [stdin ? 'pipe' : 'ignore', 'pipe', 'pipe'],
  });
export const env: S.Env = {
  T: ort.Tensor,
  ff,
  stopped: new Set(),
  post: () => 0,
  hold: async () => {},
  session: async (f) => {
    if (!ss.has(f))
      ss.set(f, { s: await ort.InferenceSession.create(f, { intraOpNumThreads: 2, logSeverityLevel: 3 }), ep: 'cpu' });
    return ss.get(f);
  },
  frames: async function* (a, n) {
    const p = ff(a);
    let b = Buffer.allocUnsafe(n),
      o = 0;
    try {
      for await (const c of p.stdout as any) {
        let k = 0;
        while (k < c.length) {
          const q = Math.min(c.length - k, n - o);
          c.copy(b, o, k, k + q);
          o += q;
          k += q;
          if (o === n) {
            yield b;
            b = Buffer.allocUnsafe(n);
            o = 0;
          }
        }
      }
    } finally {
      p.kill('SIGKILL');
    }
  },
};
if (process.argv[1].endsWith('.out.select.mjs') && !process.env.LIB) {
  const D = TEST + 'edgetam/examples/',
    O = TEST + 'out/select/',
    dir = 'vendor/models/select';
  (await import('node:fs')).mkdirSync(O, { recursive: true });
  for (const [n, x, y] of [
    ['18_threedogs', 0.82, 0.62],
    ['05_default_juggle', 0.55, 0.35],
    ['08_driving', 0.5, 0.2],
  ] as [string, number, number][]) {
    const b = { file: D + n + '.mp4', w: 1280, h: 720, fps: { num: 24, den: 1 }, dir };
    let t = Date.now();
    const s = await S.segment(env, { ...b, t: 0.5, pts: [{ x, y, l: 1 }], out: O + n + '-1.mp4' });
    console.log(n, 'click', Date.now() - t, 'ms', s.area.toFixed(4), 'level', s.level);
    t = Date.now();
    const s2 = await S.segment(env, {
      ...b,
      t: 0.5,
      pts: [
        { x, y, l: 1 },
        { x: x + 0.01, y, l: 1 },
      ],
      out: O + n + '-2.mp4',
    });
    console.log('  second click', Date.now() - t, 'ms', s2.area.toFixed(4));
    for (const q of ['fast', 'best']) {
      const r = await S.follow(env, {
        ...b,
        id: 'x',
        a: 0,
        b: 1.5,
        quality: q,
        prompts: [{ t: 0.5, pts: [], m: s.bits }],
        out: `${O}${n}-${q}.mp4`,
      });
      console.log('  ', q, r.frames, 'frames', (r.secs / r.frames).toFixed(2), 's each, lost', r.lost);
    }
  }
}
