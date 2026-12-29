// Step "old" runs the packaged 1.1 (Reelwright) and leaves real data behind; step "new" checks that this version picks it all up.
import { ROOT, TEST } from '../env.mjs';
import { launch, imp, jobsDone } from './harness.mjs';
import fs from 'node:fs';
import path from 'node:path';
const step = process.argv[2] || 'new',
  P = TEST + 'out/old project.rwproj';
if (step === 'new') {
  // tests/media/samples/from-1.1 is what the real 1.1 left behind, with {TEST} where its folder was.
  const ud = TEST + 'ud-upgrade',
    old = TEST + 'from-1.1';
  for (const d of [ud, old]) fs.rmSync(d, { recursive: true, force: true });
  fs.cpSync(ROOT + '/tests/media/samples/from-1.1', old, { recursive: true });
  for (const f of fs.readdirSync(old, { recursive: true }).map((n) => path.join(old, n)))
    if (/\.(json|rwproj)$/.test(f)) fs.writeFileSync(f, fs.readFileSync(f, 'utf8').replaceAll('{TEST}', TEST.slice(0, -1)));
  fs.copyFileSync(old + '/old project.rwproj', P);
  Object.assign(process.env, { UD: ud, RW_USERDATA_OLD: TEST + 'from-1.1', KEEP: '1' });
}
const { app, page, errs } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
if (step === 'old') {
  await imp(page, ['person.mp4']);
  await jobsDone(page);
  await R(async (P) => {
    const r = window.__rw,
      m = Object.values(r.proj().media)[0];
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active];
    const ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, m, 0, 0, 1), 'overwrite');
    r.store.setState({ project: p });
    r.setUI({ sel: ids });
    await r.Smart.makeMatte(ids[0], 'fast');
    await r.Share.saveTemplate('From 1.1', 'clips');
    r.store.setState({ path: P });
    await r.C.save();
    await window.rw.call('settings:set', { keys: { marker: ['F9'] } });
    await window.rw.call('auto:save', r.proj().id, 'old project', JSON.stringify(r.proj()));
  }, P);
  console.log('1.1 wrote', JSON.parse(fs.readFileSync(P, 'utf8')).app);
} else {
  const s = await R(() => window.rw.call('settings:get'));
  ok('recent projects and shortcuts came along', s.recent?.includes(P) && s.keys?.marker?.[0] === 'F9', s);
  ok('templates came along', await R(() => window.__rw.Share.useTpl.getState().list.some((t) => t.name === 'From 1.1')));
  ok('autosaves came along', (await R(() => window.rw.call('auto:list'))).length > 0);
  await R((P) => window.__rw.C.openFile(P), P);
  await jobsDone(page);
  const q = await R(() => {
    const r = window.__rw,
      m = Object.values(r.proj().media)[0];
    return [m.name, m.mattes?.length, r.seq().tracks.flatMap((t) => t.clips).length, document.title];
  });
  ok('a 1.1 project opens with its cut-out intact', q[1] === 1 && q[2] >= 1, q);
  await R((f) => {
    window.__rw.store.setState({ path: f });
    return window.__rw.C.save();
  }, TEST + 'out/new.mppro');
  const j = JSON.parse(fs.readFileSync(TEST + 'out/new.mppro', 'utf8'));
  ok('saves as the new kind of project', j.savedWith === 'Motion Picture Pro', [j.app, j.savedWith]);
  ok('app reports its new name', (await app.evaluate(({ app }) => app.getName())) === 'Motion Picture Pro');
  console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
}
if (errs.length) console.log(errs.slice(0, 5));
await app.close2();
process.exit(0);
