import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, code, at, exportAs } from './harness.mjs';
import { execFileSync as X } from 'node:child_process';
const O = TEST + 'out/';
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await imp(page, ['camA.mp4', 'green.mp4', 'tone.wav']);
await jobsDone(page);
await R(() => {
  const r = window.__rw;
  r.id = (n) => Object.values(r.proj().media).find((x) => x.name === n)?.id;
  r.blank = () => {
    r.setUI({ focus: 'timeline', dialog: null });
    r.C.selectAll();
    r.C.del();
  };
  r.put = (n, at, a, b) => {
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active],
      ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[r.id(n)], at, a, b), 'overwrite');
    r.store.setState({ project: p });
    r.setUI({ sel: ids });
    return ids;
  };
});
await R(() => window.__rw.put('camA.mp4', 0, 0, 3));
await at(page, 20);
await R(() => {
  const r = window.__rw,
    e = r.views.program.comp.gl.getExtension('WEBGL_lose_context');
  e.loseContext();
  setTimeout(() => e.restoreContext(), 400);
});
await page.waitForTimeout(1500);
await at(page, 33);
ok('picture returns after a graphics driver reset', (await code(page)) === 33, await code(page));
await at(page, 40);
await R(() => window.__rw.C.freeze());
const fz = [];
for (const f of [39, 40, 70, 99, 100, 101]) {
  await at(page, f);
  fz.push(await code(page));
}
ok('freeze frame holds, then continues', fz.join() === '39,40,40,40,40,41', fz);
// speed ramp: exported frames must follow the integral of the curve
await R(() => {
  const r = window.__rw;
  r.blank();
  const i = r.put('camA.mp4', 0, 0, 4);
  const p = structuredClone(r.proj()),
    s = p.sequences[p.active];
  for (const id of i)
    r.O.find(s, id).clip.speed = {
      k: [
        { t: 0, v: 1, e: 'linear' },
        { t: 60, v: 3, e: 'linear' },
        { t: 120, v: 1, e: 'linear' },
      ],
    };
  r.store.setState({ project: p });
});
const r = await exportAs(page, 'master', O + 'ramp.mp4', { height: 540 });
const raw = X('ffmpeg', ['-v', 'error', '-i', O + 'ramp.mp4', '-f', 'rawvideo', '-pix_fmt', 'gray', '-'], { maxBuffer: 1 << 30 }),
  W = 960,
  H = 540;
let bad = 0;
const N = raw.length / (W * H);
for (let i = 0; i < N; i++) {
  let v = 0;
  for (let k = 0; k < 16; k++) if (raw[i * W * H + 15 * W + Math.round((k + 0.5) * 30)] > 128) v |= 1 << k;
  const t = i <= 60 ? i + (i * i) / 60 : 120 + 3 * (i - 60) - (i - 60) ** 2 / 60;
  if (Math.abs(v - Math.floor(t + 0.03)) > 1) bad++;
}
ok('speed ramp export follows the curve', N === 120 && bad === 0, [N, bad]);
// background processors
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('green.mp4', 0, 0, 1.5);
});
await R(() => window.__rw.C.stabilize(window.__rw.ui().sel[0], 10, true));
ok(
  'stabilize replaces the clip',
  await R(() => /stabilized/.test(window.__rw.proj().media[window.__rw.C.primary('video').mediaId].name)),
);
await R(() => {
  const r = window.__rw;
  r.blank();
  const i = r.put('green.mp4', 0, 0, 0.4);
  r.C.setSpeedPct(50, true);
  r.setUI({ sel: [i[0]] });
});
await R(() => window.__rw.C.smoothSlow(window.__rw.ui().sel[0]));
ok(
  'smooth slow motion makes a 60 fps clip',
  await R(() => {
    const m = window.__rw.proj().media[window.__rw.C.primary('video').mediaId];
    return /smooth 60/.test(m.name) && Math.round(m.fps.num / m.fps.den) === 60;
  }),
  await R(() => window.__rw.ui().toast?.text || ''),
);
// cancel an export midway
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('camA.mp4', 0, 0, 20);
});
const pr = exportAs(page, 'master', O + 'cancel.mp4');
await page.waitForTimeout(4000);
await R(() => window.rw.call('export:cancel', window.__rw.useQ.getState().q.at(-1).id));
const c = await pr;
await page.waitForTimeout(500);
const fs = await import('node:fs');
ok(
  'cancel stops and leaves no file',
  c.error === 'Cancelled' && !fs.existsSync(O + 'cancel.mp4') && !fs.existsSync(O + 'cancel.partial.mp4'),
  c.error,
);
// dialogs
await R(() => window.__rw.setUI({ dialog: { type: 'welcome' } }));
await page.waitForTimeout(300);
await shot('30-welcome');
await R(() => window.__rw.setUI({ dialog: { type: 'shortcuts' } }));
await page.waitForTimeout(300);
await shot('31-keys');
await page.keyboard.press('Escape');
await page.locator('.menus button', { hasText: 'Clip' }).click();
await page.waitForTimeout(200);
await shot('32-menu');
await page.keyboard.press('Escape');
await page.locator('.lib .tabs button', { hasText: 'Titles' }).click();
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('camA.mp4', 0, 0, 20);
  r.C.fit();
});
await page.locator('.tcard', { hasText: 'Name and role' }).click();
await at(page, 40);
await page.waitForTimeout(500);
await shot('33-titles');
// unsaved changes guard
await R(() => window.__rw.C.guard(() => 0));
await page.waitForTimeout(200);
ok('asks before losing work', (await page.locator('.dlg', { hasText: 'Save changes' }).count()) === 1);
console.log(
  fail ? fail + ' FAILED' : 'ALL PASSED',
  [...new Set(errs)]
    .filter((e) => !/performance warning/.test(e))
    .slice(0, 10)
    .join('\n'),
);
await app.close2();
process.exit(0);
