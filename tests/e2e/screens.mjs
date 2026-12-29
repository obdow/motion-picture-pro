import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, at, exportAs } from './harness.mjs';
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await R((f) => window.__rw.C.openFile(f), TEST + 'out/moved/Untitled/Untitled.mppro');
await jobsDone(page);
const st = await R(() => {
  const r = window.__rw,
    s = r.store.getState();
  return Object.values(r.proj().media)
    .filter((m) => m.path)
    .map((m) => [m.name, m.path, !!s.status[m.id]?.offline]);
});
ok(
  'collected project opens after the folder is moved',
  st.length === 3 && st.every((m) => !m[2] && m[1].includes('/moved/')),
  st,
);
await R(() => {
  const r = window.__rw;
  r.pushDoc ? r.C.openBlank?.() : 0;
});
await page.waitForTimeout(400);
await imp(page, ['four.wav', 'person.mp4', 'hlg.mp4']);
await jobsDone(page);
await R(() => {
  const r = window.__rw;
  r.id = (n) => Object.values(r.proj().media).find((x) => x.name === n)?.id;
  r.put = (n, at, a, b) => {
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active],
      ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[r.id(n)], at, a, b), 'overwrite');
    r.store.setState({ project: p });
    r.setUI({ sel: ids });
    return ids;
  };
});
await R(() => window.__rw.put('person.mp4', 0, 0, 3));
const v = await R(() => {
  const r = window.__rw,
    c = r
      .seq()
      .tracks.filter((t) => t.kind === 'video')
      .flatMap((t) => t.clips)[0];
  r.setUI({ sel: [c.id] });
  return c.id;
});
for (const [n, d] of [['reframe', {}], ['matte', { id: v }], ['collect'], ['beat'], ['template']]) {
  await R(([t, data]) => window.__rw.setUI({ dialog: { type: t, data } }), [n, d]);
  await page.waitForTimeout(250);
  await shot('s-' + n);
}
await R(() => window.__rw.setUI({ dialog: null }));
await R((id) => window.__rw.Smart.makeMatte(id, 'fast'), v);
await page.waitForTimeout(300);
await R(() => {
  const e = [...document.querySelectorAll('*')].find((x) => x.children.length === 0 && x.textContent === 'Background');
  e?.scrollIntoView({ block: 'center' });
});
await page.waitForTimeout(200);
await shot('s-bg');
await R(() => {
  const r = window.__rw,
    p = structuredClone(r.proj());
  p.media[r.id('person.mp4')].mattes = [];
  r.store.setState({ project: p });
});
const ex = await exportAs(page, 'master', TEST + 'out/no.mp4');
ok('refuses to export when a cut-out is missing', ex.state === 'refused', ex.toast || ex);
await R(() => {
  const r = window.__rw;
  r.C.selectAll();
  r.C.del();
});
await R(() => window.__rw.put('person.mp4', 0, 0, 8));
await R(async () => {
  const r = window.__rw,
    a = r
      .seq()
      .tracks.filter((t) => t.kind === 'audio')
      .flatMap((t) => t.clips)[0];
  await r.Cap.transcribe([a.mediaId], 'parakeet-en');
  await r.Smart.findSpeakers([a.mediaId]);
});
await jobsDone(page);
await page.click('text=Captions');
await page.waitForTimeout(500);
await shot('s-caps');
console.log('     words', await R(() => window.__rw.Cap.timelineWords(window.__rw.seq()).length));
await R(() => {
  const r = window.__rw,
    p = structuredClone(r.proj());
  p.sequences[p.active].hdr = true;
  r.store.setState({ project: p });
  r.setUI({ dialog: { type: 'sequence', data: { id: p.active } } });
});
await page.waitForTimeout(300);
await shot('s-seq');
await R(() => window.__rw.setUI({ dialog: null }));
await page.click('text=Deliver');
await page.waitForTimeout(500);
await shot('s-deliver');
await page.click('text=Color');
await page.waitForTimeout(400);
await shot('s-color');
await page.click('text=Edit >> nth=1');
for (const m of ['File', 'Clip', 'Sequence', 'View']) {
  await page.click(`text="${m}" >> nth=0`);
  await page.waitForTimeout(200);
  await shot('s-menu-' + m);
  await page.keyboard.press('Escape');
}
console.log(errs.length ? 'CONSOLE ' + errs.slice(0, 8).join('\n') : 'no console errors');
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
await app.close2();
process.exit(0);
