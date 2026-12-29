// Live readout, performance panel, slowdown test, automatic quality, settings, and the what's new popup.
import { launch, jobsDone } from './harness.mjs';
import fs from 'node:fs';
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await R(
  (l) => window.__rw.importFiles(l),
  ['/home/claude/test/v/cricket.mp4', '/home/claude/test/v/juggle.mp4', '/home/claude/test/q/mtn-4k.mp4'],
);
await jobsDone(page);
await R(() => window.__rw.Perf.setPerf({ readout: true }));
await page.waitForTimeout(3500);
const h = await R(() => window.__rw.Perf.usePerf.getState().hist.at(-1));
ok(
  'numbers arrive',
  h && h.cpu >= 0 && h.cpu <= 100 && h.memTotal > 1e9 && h.memApp > 5e7 && h.memApp < h.memTotal && h.free > 0,
  h,
);
ok(
  'readout is in the title bar',
  /CPU \d+%.*RAM \d+%/.test(
    await page
      .locator('.perf')
      .innerText()
      .then((t) => t.replace(/\n/g, ' ')),
  ),
);
await R(() => {
  const r = window.__rw,
    p = structuredClone(r.proj()),
    s = p.sequences[p.active],
    f = (n) => Object.values(p.media).find((m) => m.name === n);
  const vt = s.tracks.filter((t) => t.kind === 'video'),
    all = ['mtn-4k.mp4', 'juggle.mp4', 'cricket.mp4'].map((n) => {
      for (const t of s.tracks) t.clips = [];
      const ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, f(n), 0, 0, 2), 'overwrite');
      return structuredClone(r.O.find(s, ids[0]).clip);
    });
  vt.forEach((t, i) => {
    t.clips = [{ ...all[i], start: 0 }];
  });
  const c = vt.map((t) => t.clips[0]);
  c.forEach((x, i) => {
    if (i) x.tf.scale = 40;
  });
  c[0].effects = [
    { id: 'z', type: 'denoisev', enabled: true, params: {} },
    { id: 'y', type: 'zoomblur', enabled: true, params: {} },
  ];
  r.store.setState({ project: p });
  r.setUI({ previewScale: 1 });
});
await page.locator('.perf').click();
await page.waitForTimeout(300);
await page.locator('.perfp button', { hasText: 'Test this frame' }).click();
await page.waitForFunction(() => window.__rw.Perf.usePerf.getState().finding, null, { timeout: 120000 });
const f = await R(() =>
  window.__rw.Perf.usePerf.getState().finding.map((x) => [x.title, x.ms && Math.round(x.ms), x.fix?.label]),
);
console.log('     ', JSON.stringify(f));
ok(
  'names the clip or effect that is slow',
  /graphics chip/.test(f[0][0]) &&
    f.some((x) => /^Zoom blur on|^.* on mtn/.test(x[0]) && x[1] > 5) &&
    f.some((x) => x[0] === 'Drawing the picture' && x[1] > 26),
);
await page.waitForTimeout(1200);
await shot('p1');
await page.locator('.perfp button', { hasText: 'This computer' }).click();
await page.waitForTimeout(600);
await shot('p2');
ok('hardware is listed', /Processor/.test(await page.locator('.perfp').innerText()));
// playback can't keep up here (software drawing), so quality must drop by itself, and return when paused
await R(() => {
  window.__rw.setUI({ dialog: null });
  window.__rw.seek(0);
  window.__rw.setUI({ loop: true });
  window.__rw.play('program');
});
await page.waitForTimeout(6500);
const m = await R(() => [
  window.__rw.Perf.usePerf.getState().mul,
  window.__rw.views.program.canvas.width,
  document.querySelector('.drop')?.textContent,
]);
await shot('p3');
ok('quality drops while playing', m[0] < 1 && m[1] < 1920, m);
await R(() => window.__rw.pause());
await page.waitForTimeout(2500);
ok('full quality again when paused', (await R(() => window.__rw.views.program.canvas.width)) === 1920);
await R(() => window.__rw.Perf.setPerf({ auto: false }));
await R(() => {
  window.__rw.seek(0);
  window.__rw.play('program');
});
await page.waitForTimeout(5000);
ok('stays put when the setting is off', (await R(() => window.__rw.views.program.canvas.width)) === 1920);
await R(() => window.__rw.pause());
await page.waitForTimeout(500);
await R(() => window.__rw.setUI({ dialog: { type: 'prefs' } }));
await page.waitForTimeout(500);
await shot('p4');
ok('settings are in Preferences', (await page.locator('.dlg label.tog', { hasText: 'Lower preview quality' }).count()) === 1);
await page.locator('.dlg label.tog', { hasText: 'Show the live readout' }).click();
await page.waitForTimeout(400);
ok('readout can be hidden', (await page.locator('.perf').count()) === 0);
const st = await R(() => window.rw.call('settings:get'));
ok('settings are saved', st.perf?.readout === false && st.perf?.auto === false, st.perf);
await app.close2();
const ud = '/home/claude/test/ud/settings.json';
fs.writeFileSync(ud, JSON.stringify({ ...JSON.parse(fs.readFileSync(ud, 'utf8')), testNews: true, seen: '1.3.0' }));
process.env.KEEP = '1';
let b = await launch();
await b.page.waitForSelector('.dlg.news');
await b.page.waitForTimeout(300);
await b.shot('p5');
const t = await b.page.locator('.dlg.news').innerText(),
  v = await b.page.evaluate(() => window.rw.call('sys:info'));
ok('popup after an update, with the version', t.includes(v.version) && /Magic select/.test(t), v.version);
await b.page.locator('.dlg.news button.pri').click();
await b.page.waitForTimeout(400);
ok('popup closes', (await b.page.locator('.dlg.news').count()) === 0);
await b.app.close2();
b = await launch();
await b.page.waitForTimeout(1500);
ok('and does not come back', (await b.page.locator('.dlg.news').count()) === 0);
await b.page.locator('.menus button', { hasText: 'Help' }).dispatchEvent('pointerdown');
await b.page.locator('.menu button', { hasText: "What's new" }).click();
ok('until asked for in the Help menu', (await b.page.locator('.dlg.news').count()) === 1);
await b.app.close2();
console.log(
  [...errs]
    .filter((e) => !/performance/i.test(e))
    .slice(0, 5)
    .join('\n') || 'no console errors',
  fail ? fail + ' FAILED' : 'ALL PASSED',
);
process.exit(0);
