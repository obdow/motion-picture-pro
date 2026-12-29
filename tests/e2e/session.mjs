import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, code, at } from './harness.mjs';
import fs from 'node:fs';
const { app, page, errs, shot } = await launch();
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, c ? '' : JSON.stringify(x));
};
const R = (f, a) => page.evaluate(f, a);
const clips = () =>
  R(() => window.__rw.seq().tracks.map((t) => [t.name, t.clips.map((c) => [c.start, c.dur, +c.srcIn.toFixed(3), c.name])]));
await imp(page, ['camA.mp4', 'camB.mp4', 'music.mp3', 'still.png', 'green.mp4']);
await jobsDone(page);
await R(() => window.__rw.setUI({ selMedia: [] }));
// drag from bin with the mouse
const tl = await page.locator('[data-testid=timeline]').boundingBox();
const X = (f) =>
  R((f) => {
    const u = window.__rw.ui();
    return f * u.zoom - u.scrollX;
  }, f).then((x) => tl.x + x);
const rowY = (n) =>
  R((n) => {
    const s = window.__rw.seq();
    const v = s.tracks.filter((t) => t.kind === 'video').reverse(),
      a = s.tracks.filter((t) => t.kind === 'audio'),
      c = s.tracks.filter((t) => t.kind === 'caption');
    let y = 0;
    for (const t of [...c, ...v]) {
      if (t.name === n) return y + t.height / 2;
      y += t.height + 2;
    }
    y += 6;
    for (const t of a) {
      if (t.name === n) return y + t.height / 2;
      y += t.height + 2;
    }
  }, n).then((y) => tl.y + 26 + y);
const drag = async (x0, y0, x1, y1, mods = [], steps = 12) => {
  await page.mouse.move(x0, y0);
  for (const m of mods) await page.keyboard.down(m);
  await page.mouse.down();
  await page.mouse.move((x0 + x1) / 2, (y0 + y1) / 2, { steps });
  await page.mouse.move(x1, y1, { steps });
  await page.mouse.up();
  for (const m of mods) await page.keyboard.up(m);
  await page.waitForTimeout(60);
};
await page
  .locator('[data-media="camA.mp4"]')
  .dragTo(page.locator('[data-testid=timeline]'), { targetPosition: { x: 4, y: 26 + 2 * 64 + 30 } });
await page.waitForTimeout(200);
if (await page.locator('.dlg').count()) await page.keyboard.press('Enter');
await page.waitForTimeout(200);
let c = await clips();
ok('drag from bin', c.find((t) => t[0] === 'V1')[1][0]?.[0] === 0 && c.find((t) => t[0] === 'A1')[1].length === 1, c);
// The whole 600-frame clip has to fit, also on a small screen.
await R((z) => window.__rw.setUI({ zoom: z, scrollX: 0 }), Math.min(2, (tl.width - 200) / 640));
await page.waitForTimeout(300);
// trim tail with mouse (linked audio follows)
await drag((await X(600)) - 2, await rowY('V1'), await X(300), await rowY('V1'));
c = await clips();
ok(
  'trim end',
  Math.abs(c.find((t) => t[0] === 'V1')[1][0][1] - 300) <= 2 &&
    c.find((t) => t[0] === 'A1')[1][0][1] === c.find((t) => t[0] === 'V1')[1][0][1],
  c,
);
await drag((await X(0)) + 2, await rowY('V1'), await X(60), await rowY('V1'));
c = await clips();
{
  const v = c.find((t) => t[0] === 'V1')[1][0];
  ok('trim start', Math.abs(v[0] - 60) <= 2 && Math.abs(v[2] - v[0] / 30) < 1e-3, v);
}
await page.keyboard.press('Control+z');
c = await clips();
ok('undo trim', c.find((t) => t[0] === 'V1')[1][0][0] === 0, c);
// move to another track then snap back
await drag(await X(100), await rowY('V1'), await X(150), await rowY('V2'));
c = await clips();
ok('move across tracks', c.find((t) => t[0] === 'V2')[1][0]?.[0] === 50 && c.find((t) => t[0] === 'A1')[1][0][0] === 50, c);
await page.keyboard.press('Control+z');
// razor + ripple delete via keyboard
await at(page, 100);
await page.keyboard.press('Control+k');
await at(page, 200);
await page.keyboard.press('Control+k');
c = await clips();
ok('split twice', c.find((t) => t[0] === 'V1')[1].length === 3 && c.find((t) => t[0] === 'A1')[1].length === 3, c);
await page.mouse.click(await X(150), await rowY('V1'));
await page.keyboard.press('Shift+Delete');
c = await clips();
ok('ripple delete', c.find((t) => t[0] === 'V1')[1].length === 2 && c.find((t) => t[0] === 'V1')[1][1][0] === 100, c);
await at(page, 100);
ok('picture after cut', (await code(page)) === 200, await code(page));
await at(page, 99);
ok('picture before cut', (await code(page)) === 99);
// roll
await page.keyboard.press('n');
await drag((await X(100)) + 3, await rowY('V1'), (await X(120)) + 3, await rowY('V1'));
c = await clips();
{
  const v = c.find((t) => t[0] === 'V1')[1];
  ok('roll edit', v[0][1] === 120 && v[1][0] === 120 && Math.abs(v[1][2] - 220 / 30) < 0.01, v);
}
await page.keyboard.press('Control+z');
await page.keyboard.press('v');
// transition
await at(page, 100);
await page.mouse.click(await X(50), await rowY('V1'));
await page.keyboard.down('Shift');
await page.mouse.click(await X(150), await rowY('V1'));
await page.keyboard.up('Shift');
await page.keyboard.press('Control+d');
ok('transitions', (await R(() => window.__rw.seq().tracks.reduce((a, t) => a + t.transitions.length, 0))) === 2);
await shot('10-trans');
// playback
await R(() => window.__rw.seek(0));
await page.keyboard.press('Space');
await page.waitForTimeout(2500);
const pb = await R(() => {
  const p = window.__rw.usePlay.getState();
  return [p.playing, p.frame, window.__rw.views.program.drawn];
});
await page.keyboard.press('Space');
// GitHub's machines have no graphics card, so timing there says nothing about a real PC.
const slow = !!process.env.CI,
  note = slow ? (n, c, x = '') => console.log(`     ${n}: ${c ? 'yes' : 'no'}`, JSON.stringify(x)) : ok;
note('playback runs in real time', pb[0] && pb[1] > 45 && pb[1] < 85, pb);
await page.waitForTimeout(slow ? 4000 : 700);
note('picture matches after pause', (await code(page)) === (await R(() => window.__rw.usePlay.getState().frame)));
await at(page, 5);
ok('seek back after playing', (await code(page)) === 5, await code(page));
console.log('     play state', pb, 'code', await code(page), 'frame', await R(() => window.__rw.usePlay.getState().frame));
// title + inspector typing
await at(page, 30);
await page.keyboard.press('Control+t');
await page.waitForTimeout(300);
await page.locator('.ttext').fill('Hello Motion Picture Pro');
await page.waitForTimeout(400);
await shot('11-title');
ok('title text', (await R(() => window.__rw.C.primary('video').text.text)) === 'Hello Motion Picture Pro');
// move in viewer
{
  const o = await page.locator('.tf polygon').boundingBox();
  await drag(o.x + o.width / 2, o.y + o.height / 2, o.x + o.width / 2 + 60, o.y + o.height / 2 + 40, ['Control']);
  const t = await R(() => window.__rw.C.primary('video').tf);
  ok('drag in viewer', t.x > 60 && t.y > 40, t);
}
// animate position using the diamond, then change at another frame
await page.locator('.insp .tabs button', { hasText: 'Video' }).click();
await at(page, 40);
await page.locator('.prow', { hasText: 'Position X' }).locator('.kf button').first().click();
await at(page, 80);
await page.locator('.prow', { hasText: 'Position X' }).locator('.num').click();
await page.keyboard.type('-300');
await page.keyboard.press('Enter');
await page.waitForTimeout(200);
ok(
  'keyframes',
  (await R(() => window.__rw.C.primary('video').tf.x.k?.length)) === 2,
  await R(() => window.__rw.C.primary('video').tf.x),
);
await at(page, 60);
await page.waitForTimeout(300);
await shot('12-keyframes');
// speech
await page.locator('[data-ws=captions]').click();
await page.waitForTimeout(500);
await page.locator('button', { hasText: 'Transcribe timeline' }).click();
await page.waitForTimeout(300);
await jobsDone(page);
await page.waitForTimeout(400);
ok('transcript', (await page.locator('.w').count()) > 8, await page.locator('.w').count());
await page.locator('button.pri', { hasText: 'Create captions' }).click();
await page.waitForTimeout(300);
await at(page, 40);
await page.waitForTimeout(400);
await shot('13-captions');
const n0 = await page.locator('.w').count(),
  d0 = await R(() => Math.max(...window.__rw.seq().tracks.flatMap((t) => t.clips.map((c) => c.start + c.dur))));
await page.locator('.w').nth(3).click();
await page.keyboard.press('Delete');
await page.waitForTimeout(300);
const d1 = await R(() => Math.max(...window.__rw.seq().tracks.flatMap((t) => t.clips.map((c) => c.start + c.dur))));
ok('cut a word', d1 < d0 && (await page.locator('.w').count()) === n0 - 1, [n0, await page.locator('.w').count(), d0, d1]);
for (const w of ['color', 'audio', 'deliver']) {
  await page.locator(`[data-ws=${w}]`).click();
  await page.waitForTimeout(200);
  await page.mouse.click(
    await X(60).then((x) => x),
    await rowY(w === 'audio' ? 'A1' : 'V1').then(
      async (y) => (await page.locator('[data-testid=timeline]').boundingBox()).y - tl.y + y,
    ),
  );
  await page.waitForTimeout(900);
  await shot('14-' + w);
}
// save, reload, compare
const P = TEST + 'out/proj.mppro';
await R((p) => {
  window.__rw.store.setState({ path: p });
  return window.__rw.C.save();
}, P);
const before = await clips();
await R((p) => window.__rw.C.openFile(p), P);
await page.waitForTimeout(800);
ok('save and reopen', JSON.stringify(before) === JSON.stringify(await clips()));
ok('project is not dirty', !(await R(() => window.__rw.store.getState().dirty)));
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
console.log([...new Set(errs)].slice(0, 15).join('\n'));
await app.close2();
process.exit(0);
