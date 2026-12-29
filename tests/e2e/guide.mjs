// The built-in guide opens, works offline, and the claims it makes about transitions hold.
import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, at, code } from './harness.mjs';
const { app, page, errs } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
const w = app.waitForEvent('window');
await page.keyboard.press('F1');
const g = await w;
await g.waitForSelector('#home.show');
ok('F1 opens the guide', (await g.title()) === 'Motion Picture Pro guide');
const im = await g.evaluate(async () => {
  const i = document.querySelector('.hero img');
  await i.decode();
  return [i.naturalWidth, Math.round((i.clientWidth / i.clientHeight) * 100) / 100, document.fonts.check('800 20px Archivo')];
});
ok('pictures and fonts load from the app', im[0] === 1600 && Math.abs(im[1] - 1.7) < 0.03 && im[2], im);
await R(() => window.rw.call('help:open', 'troubleshooting'));
await g.waitForFunction(() => document.querySelector('#troubleshooting.show'));
ok('a topic opens in the same window', app.windows().length === 2, app.windows().length);
await g.fill('#q', 'make music quieter under voice');
ok(
  'search copes with whole sentences',
  await g.evaluate(() =>
    [...document.querySelectorAll('#hits b')].slice(0, 4).some((b) => /music under speech/i.test(b.textContent)),
  ),
  await g.evaluate(() => [...document.querySelectorAll('#hits b')].slice(0, 4).map((b) => b.textContent)),
);
await g.screenshot({ path: TEST + 'shots/guide.png' });
await imp(page, ['camA.mp4', 'camB.mp4']);
await jobsDone(page);
await R(() => {
  const r = window.__rw,
    id = (n) => Object.values(r.proj().media).find((x) => x.name === n).id,
    p = structuredClone(r.proj()),
    s = p.sequences[p.active];
  const a = r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[id('camA.mp4')], 0), 'overwrite')[0],
    e = r.O.find(s, a).clip.dur,
    b = r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[id('camB.mp4')], e), 'overwrite')[0];
  r.O.addTransition(s, r.O.find(s, a).track.id, 'dissolve', 20, a, b);
  r.store.setState({ project: p });
  r.cutAt = e;
});
const e = await R(() => window.__rw.cutAt);
const lum = async (f) => {
  await at(page, f);
  return R(() => {
    const c = window.__rw.views.program.canvas,
      k = new OffscreenCanvas(16, 9).getContext('2d');
    k.drawImage(c, 0, 0, 16, 9);
    return [...k.getImageData(0, 0, 16, 9).data].reduce((a, v) => a + v, 0) / 576;
  });
};
const l = [];
for (const f of [e - 14, e - 6, e - 1, e, e + 5, e + 14]) l.push(+(await lum(f)).toFixed(0));
ok('a transition between full-length clips never goes black', Math.min(...l) > 25, l);
console.log(errs.length ? errs.slice(0, 4) : 'no console errors', fail ? fail + ' FAILED' : 'ALL PASSED');
await app.close2();
process.exit(0);
