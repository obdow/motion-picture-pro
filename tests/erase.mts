import { TEST } from './env.mjs';
import { env } from './select.mts';
import * as S from '../electron/select.ts';
import { erase } from '../electron/erase.ts';
const D = TEST + 'edgetam/examples/',
  O = TEST + 'out/select/';
for (const [n, cl, len] of [
  [
    '05_default_juggle',
    [
      [0.515, 0.37, 2],
      [0.5125, 0.45, 1],
    ],
    3,
  ],
] as [string, number[][], number][]) {
  const b = { file: D + n + '.mp4', w: 1280, h: 720, fps: { num: 24, den: 1 } },
    dir = 'vendor/models/select',
    masks: any[] = [];
  for (const [i, [x, y, level]] of cl.entries()) {
    const s = await S.segment(env, { ...b, dir, t: 0, level: level === 1 ? -1 : level, pts: [{ x, y, l: 1 }], out: O + 'e.mp4' });
    console.log('part', i, 'area', s.area.toFixed(4));
    const out = `${O}${n}-e${i}.mp4`;
    await S.follow(env, { ...b, dir, id: 'x', a: 0, b: len, quality: 'fast', prompts: [{ t: 0, pts: [], m: s.bits }], out });
    masks.push({ path: out, a: 0 });
  }
  const r = await erase(env, {
    ...b,
    id: 'y',
    a: 0,
    b: len,
    masks,
    quality: 'fast',
    grow: 14,
    fill: 'vendor/models/fill',
    out: `${O}${n}-fill.mp4`,
    outMask: `${O}${n}-hole.mp4`,
  });
  console.log(n, JSON.stringify(r), (r.secs / r.frames).toFixed(2), 's/frame');
}
process.exit(0);
