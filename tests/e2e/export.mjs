import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, exportAs, at } from './harness.mjs';
import fs from 'node:fs';
const O = TEST + 'out/';
fs.mkdirSync(O, { recursive: true });
const { app, page, errs, shot } = await launch();
await imp(page, ['camA.mp4', 'camB.mp4', 'film24.mov', 'hlg.mp4', 'alpha.mov', 'music.mp3', 'still.png']);
await jobsDone(page);
await page.evaluate(() => {
  const r = window.__rw,
    id = (n) => Object.values(r.proj().media).find((x) => x.name === n).id;
  r.id = id;
  const V = (i) => r.seq().tracks.filter((t) => t.kind === 'video')[i].id,
    A = (i) => r.seq().tracks.filter((t) => t.kind === 'audio')[i].id;
  const p = structuredClone(r.proj()),
    s = p.sequences[p.active],
    O = r.O,
    m = (n) => p.media[id(n)];
  const place = (n, at, a, b, v, au) => {
    const c = O.clipsFromMedia(p, s, m(n), at, a, b);
    return O.placeClips(s, c, 'overwrite', V(v), A(au));
  };
  place('camA.mp4', 0, 2, 5, 0, 0);
  place('camA.mp4', 90, 10, 13, 0, 0);
  r.store.setState({ project: p });
});
const show = (n, r) =>
  console.log(
    (r.state === 'done' ? 'ok   ' : 'FAIL ') + n.padEnd(10),
    r.state,
    r.error || '',
    r.size || '',
    r.took?.toFixed(1) + 's',
    r.note || '',
    r.lufs?.toFixed(1) ?? '',
    r.toast || '',
  );
show('h264', await exportAs(page, 'master', O + 'cuts.mp4', { quality: 90 }));
show('yt', await exportAs(page, 'yt', O + 'loud.mp4'));
show('fps60', await exportAs(page, 'master', O + 'f60.mp4', { fps: { num: 60, den: 1 }, height: 720 }));
for (const [p, f] of [
  ['yt4k', 'k4.mp4'],
  ['av1', 'a.mp4'],
  ['prores', 'p.mov'],
  ['prores4', 'p4.mov'],
  ['dnx', 'd.mov'],
  ['webm', 'w.webm'],
  ['gif', 'g.gif'],
  ['wav', 'w.wav'],
  ['mp3', 'm.mp3'],
  ['png', 'img.png'],
]) {
  await page.evaluate(() => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    p.sequences[p.active].markIn = 10;
    p.sequences[p.active].markOut = 30;
    r.store.setState({ project: p });
  });
  show(p, await exportAs(page, p, O + f, { range: true, ...(p === 'yt4k' ? { height: 1080, tenBit: true } : {}) }));
}
console.log([...new Set(errs)].slice(0, 15).join('\n'));
await app.close2();
process.exit(0);
