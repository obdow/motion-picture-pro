process.on('uncaughtException', (e) => {
  console.log(String(e.stack).slice(0, 600));
  try {
    console.log((globalThis.__errs || []).slice(0, 4).join('\n'));
  } catch {}
  process.exit(1);
});
// Masks as a person uses them: click, drag and paint in the picture, then check the pixels.
import { TEST } from '../env.mjs';
import { launch, jobsDone, exportAs, at } from './harness.mjs';
import fs from 'node:fs';
const V = TEST + 'v/',
  part = process.argv[2] || 'all',
  want = (p) => part === 'all' || part.split(',').includes(p);
const { app, page, errs, shot } = await launch();
globalThis.__errs = errs;
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await R(() => {
  const r = window.__rw;
  r.put = (n, len) => {
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active];
    for (const t of s.tracks) {
      t.clips = [];
      t.transitions = [];
    }
    s.width = 1280;
    s.height = 720;
    s.fps = { num: 24, den: 1 };
    const m = Object.values(p.media).find((m) => m.name === n),
      ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, m, 0, 0, len), 'overwrite');
    r.store.setState({ project: p });
    r.setUI({ sel: ids, inspectorTab: 'masks', overlay: 'mask', maskTool: 'edit', maskView: 'off', selMask: null });
    return ids[0];
  };
  r.clip = () => r.seq().tracks.flatMap((t) => t.clips)[0];
  // pixels of the current frame, exactly as an export would draw them, over magenta where nothing is left
  r.px = async (pts, w = 320, h = 180) => {
    const v = r.views.program,
      s = { ...r.seq(), bg: '#ff00ff' },
      f = r.usePlay.getState().frame,
      get = await v.feed.exact(r.proj(), s, f, v.opts()),
      t = v.comp.sequence(r.proj(), s, f, w, h, get, { hq: true }),
      a = v.comp.read(t, w, h, '#ff00ff', false, true);
    v.comp.release(t);
    let gone = 0;
    for (let i = 0; i < a.length; i += 4) if (a[i] > 230 && a[i + 1] < 30 && a[i + 2] > 230) gone++;
    return {
      at: pts.map(([x, y]) => [0, 1, 2].map((c) => a[(Math.floor(y * h) * w + Math.floor(x * w)) * 4 + c])),
      kept: 1 - gone / (w * h),
      a: Array.from(a),
    };
  };
});
const idle = () =>
    page.waitForFunction(
      () => !window.__rw.store.getState().jobs.some((j) => (j.kind === 'vision' || j.kind === 'select') && j.state !== 'error'),
      null,
      { timeout: 500000 },
    ),
  px = (pts) => R((p) => window.__rw.px(p), pts),
  mag = (p) => p[0] > 200 && p[1] < 60 && p[2] > 200,
  box = async () => page.locator('[data-testid=program]').boundingBox(),
  xy = async (x, y) => {
    const b = await box();
    return [b.x + x * b.width, b.y + y * b.height];
  };
const click = async (x, y, o = {}) => {
    const [a, b] = await xy(x, y);
    if (o.alt) await page.keyboard.down('Alt');
    if (o.shift) await page.keyboard.down('Shift');
    await page.mouse.click(a, b);
    if (o.alt) await page.keyboard.up('Alt');
    if (o.shift) await page.keyboard.up('Shift');
    await page.waitForTimeout(250);
  },
  drag = async (l, o = {}) => {
    const p = [];
    for (const q of l) p.push(await xy(...q));
    if (o.alt) await page.keyboard.down('Alt');
    await page.mouse.move(...p[0]);
    await page.mouse.down();
    for (const q of p.slice(1)) await page.mouse.move(...q, { steps: 6 });
    await page.mouse.up();
    if (o.alt) await page.keyboard.up('Alt');
    await page.waitForTimeout(150);
  },
  btn = (t) => page.locator('.panel.insp button', { hasText: t }).first().click(),
  masks = () => R(() => window.__rw.clip().masks),
  clear = () =>
    R(() => {
      const r = window.__rw,
        id = r.clip().id;
      r.store.setState({ project: structuredClone(r.proj()) });
      for (const m of [...r.clip().masks]) r.Masks.removeMask(id, m.id);
      r.C;
      const p = structuredClone(r.proj());
      const c = p.sequences[p.active].tracks.flatMap((t) => t.clips)[0];
      c.effects = [];
      c.grade = null;
      c.erase = undefined;
      r.store.setState({ project: p });
      r.setUI({ workspace: 'edit', overlay: 'mask', maskTool: 'edit', maskView: 'off' });
    });
await R(
  (l) => window.__rw.importFiles(l),
  ['juggle.mp4', 'cricket.mp4', 'dogs.mp4'].map((n) => V + n).concat(TEST + 'm/person.mp4'),
);
await jobsDone(page);
if (want('magic')) {
  await R(() => window.__rw.put('juggle.mp4', 2.3));
  await at(page, 0);
  await btn('Magic select');
  await click(0.55, 0.35);
  await idle();
  let m = (await masks())[0],
    k = await px([
      [0.55, 0.35],
      [0.56, 0.62],
      [0.2, 0.8],
    ]);
  ok(
    'one click selects the shirt and cuts it out',
    m.sel.prompts.length === 1 && !mag(k.at[0]) && mag(k.at[2]) && k.kept > 0.015 && k.kept < 0.04,
    [k.kept.toFixed(4), m.sel.prompts[0].level],
  );
  await shot('m1');
  await btn('Whole');
  await idle();
  k = await px([
    [0.55, 0.35],
    [0.56, 0.62],
    [0.2, 0.8],
  ]);
  ok('Whole takes the person', !mag(k.at[1]) && k.kept > 0.055 && k.kept < 0.09, k.kept.toFixed(4));
  const w = k.kept;
  await click(0.56, 0.62, { alt: true });
  await idle();
  await shot('m1b');
  k = await px([
    [0.55, 0.35],
    [0.56, 0.62],
  ]);
  ok('Alt+click takes a part away', k.kept < w - 0.008 && k.kept > 0.032 && !mag(k.at[0]) && mag(k.at[1]), k.kept.toFixed(4));
  await click(0.56, 0.62);
  await idle();
  k = await px([[0.56, 0.62]]);
  ok('clicking it again adds it back', !mag(k.at[0]) && k.kept > w * 0.85, k.kept.toFixed(4));
  await page.keyboard.press('Control+z');
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(200);
  k = await px([[0.56, 0.62]]);
  ok('undo brings it back', Math.abs(k.kept - w) < 0.004, k.kept.toFixed(4));
  ok('says it is only one frame so far', (await page.locator('text=Only this frame is selected').count()) === 1);
  const t0 = Date.now();
  await btn('Follow through clip');
  await page.waitForTimeout(400);
  await idle();
  console.log('      followed in', ((Date.now() - t0) / 1000).toFixed(0), 's');
  const l = [];
  for (const f of [0, 12, 30, 50]) {
    await at(page, f);
    l.push((await px([[0.2, 0.8]])).kept);
  }
  ok(
    'the whole clip is covered',
    l.every((x) => x > 0.05 && x < 0.09),
    l.map((x) => x.toFixed(3)),
  );
  await shot('m2');
  await R(() => {
    const r = window.__rw;
    r.C.selectAll();
    r.seek(30);
    r.C.splitAtPlayhead();
  });
  await at(page, 40);
  ok(
    'still works after a split',
    (await R(async () => {
      const r = window.__rw;
      return (await r.px([[0.2, 0.8]])).kept;
    })) > 0.05,
  );
  await page.keyboard.press('Control+z');
  await at(page, 20);
  await R(() => {
    const r = window.__rw,
      c = r.clip();
    r.setUI({ sel: [c.id] });
    r.Masks.useMaskFor(c.id, c.masks[0].id, 'blurOut');
  });
  k = await px([[0.5, 0.1]]);
  await shot('m3');
  ok('blur the rest keeps the whole frame', k.kept > 0.999);
  const e = await exportAs(page, 'master', V + 'out-blur.mp4', { encoder: 'cpu', effort: 'fast' });
  ok('exports', e.state === 'done', e.error || '');
}
if (want('draw')) {
  await R(() => window.__rw.put('cricket.mp4', 2));
  await clear();
  await at(page, 5);
  await btn('Brush');
  await drag([
    [0.2, 0.5],
    [0.5, 0.5],
    [0.5, 0.7],
  ]);
  let k = await px([
    [0.3, 0.5],
    [0.5, 0.6],
    [0.8, 0.2],
  ]);
  ok('painting keeps what was painted', !mag(k.at[0]) && !mag(k.at[1]) && mag(k.at[2]), k.kept.toFixed(3));
  await drag(
    [
      [0.28, 0.5],
      [0.32, 0.5],
    ],
    { alt: true },
  );
  k = await px([
    [0.3, 0.5],
    [0.45, 0.5],
  ]);
  ok('Alt erases', mag(k.at[0]) && !mag(k.at[1]));
  const s0 = await R(() => window.__rw.ui().brush.s);
  await page.keyboard.press(']');
  ok('] makes the brush bigger', (await R(() => window.__rw.ui().brush.s)) > s0);
  await shot('m4');
  await clear();
  await btn('Lasso');
  await drag([
    [0.3, 0.3],
    [0.6, 0.3],
    [0.7, 0.5],
    [0.6, 0.7],
    [0.3, 0.7],
    [0.25, 0.5],
    [0.3, 0.32],
  ]);
  k = await px([
    [0.45, 0.5],
    [0.1, 0.1],
    [0.9, 0.9],
  ]);
  let m = await masks();
  ok(
    'lasso makes a shape',
    m.length === 1 && m[0].type === 'path' && m[0].points.length < 30 && !mag(k.at[0]) && mag(k.at[1]) && mag(k.at[2]),
    [m[0]?.points.length, k.kept.toFixed(3)],
  );
  await clear();
  await btn('Pen');
  await click(0.2, 0.2);
  await click(0.8, 0.2);
  await click(0.8, 0.8);
  await click(0.2, 0.8);
  await click(0.2, 0.2);
  m = await masks();
  k = await px([
    [0.5, 0.5],
    [0.1, 0.5],
    [0.9, 0.5],
  ]);
  ok(
    'pen closes on the first point',
    m.length === 1 && m[0].points.length === 4 && Math.abs(k.kept - 0.36) < 0.02 && mag(k.at[1]),
    k.kept.toFixed(3),
  );
  await R(() => {
    const r = window.__rw,
      c = r.clip();
    r.Masks.animateShape(c.id, c.masks[0].id, true);
  });
  await at(page, 25);
  await drag([
    [0.8, 0.2],
    [0.55, 0.45],
  ]);
  m = await masks();
  ok(
    'moving a point later saves a second shape',
    m[0].shapes?.length === 2,
    m[0].shapes?.map((s) => s.t),
  );
  const a = [];
  for (const f of [5, 15, 25]) {
    await at(page, f);
    a.push((await px([])).kept);
  }
  ok(
    'the shape changes in between',
    a[0] > a[1] + 0.02 && a[1] > a[2] + 0.02,
    a.map((x) => x.toFixed(3)),
  );
  await shot('m5');
  await clear();
  await btn('Gradient');
  await at(page, 5);
  k = await px([
    [0.5, 0.05],
    [0.5, 0.95],
  ]);
  ok('gradient fades top to bottom', !mag(k.at[0]) && mag(k.at[1]));
  await clear();
  await btn('Rectangle');
  const full = (await px([])).kept;
  await R(() => {
    const r = window.__rw,
      id = r.clip().id;
    r.store.setState({
      project: (() => {
        const p = structuredClone(r.proj()),
          m = p.sequences[p.active].tracks.flatMap((t) => t.clips)[0].masks[0];
        m.feather = 0;
        m.radius = 100;
        return p;
      })(),
    });
  });
  const rnd = (await px([])).kept;
  await R(() => {
    const p = structuredClone(window.__rw.proj()),
      m = p.sequences[p.active].tracks.flatMap((t) => t.clips)[0].masks[0];
    m.radius = 0;
    m.expand = 60;
    window.__rw.store.setState({ project: p });
  });
  const big = (await px([])).kept;
  ok(
    'round corners and expand',
    rnd < full - 0.01 && Math.abs(big - 0.2826) < 0.006,
    [full, rnd, big].map((x) => x.toFixed(3)),
  );
  await clear();
}
if (want('range')) {
  await R(() => window.__rw.put('cricket.mp4', 2));
  await clear();
  await at(page, 5);
  await btn('Color range');
  await click(0.7, 0.15);
  let k = await px([
      [0.7, 0.15],
      [0.24, 0.67],
    ]),
    m = await masks();
  await shot('m6');
  ok('picking grass keeps grass, not the red shirt', !mag(k.at[0]) && k.kept > 0.5 && k.kept < 0.99, [
    k.kept.toFixed(3),
    m[0].range,
  ]);
  const was = k.kept;
  await click(0.14, 0.13, { shift: true });
  k = await px([]);
  ok('Shift+click adds to the range', k.kept >= was, k.kept.toFixed(3));
  await clear();
  await btn('Brightness');
  await click(0.7, 0.15);
  k = await px([]);
  ok('brightness range', k.kept > 0.2 && k.kept < 0.99, k.kept.toFixed(3));
  await clear();
  // an effect and a grade that only change the inside of a mask
  await btn('Rectangle');
  const b0 = await px([]);
  await R(() => {
    const p = structuredClone(window.__rw.proj()),
      c = p.sequences[p.active].tracks.flatMap((t) => t.clips)[0];
    c.masks[0].feather = 0;
    c.masks[0].enabled = false;
    window.__rw.store.setState({ project: p });
  });
  const orig = await px([]);
  await R(() => {
    const p = structuredClone(window.__rw.proj()),
      c = p.sequences[p.active].tracks.flatMap((t) => t.clips)[0];
    c.masks[0].enabled = true;
    window.__rw.store.setState({ project: p });
    const r = window.__rw;
    r.Masks.useMaskFor(c.id, c.masks[0].id, 'color');
    const q = structuredClone(r.proj());
    q.sequences[q.active].tracks.flatMap((t) => t.clips)[0].grade.primary.saturation = 0;
    r.store.setState({ project: q });
    r.setUI({ workspace: 'edit' });
  });
  const lim = await px([]);
  let inn = 0,
    out = 0,
    ni = 0,
    no = 0;
  for (let y = 0; y < 180; y++)
    for (let x = 0; x < 320; x++) {
      const i = (y * 320 + x) * 4,
        d = Math.abs(orig.a[i] - lim.a[i]) + Math.abs(orig.a[i + 1] - lim.a[i + 1]) + Math.abs(orig.a[i + 2] - lim.a[i + 2]),
        q = x > 100 && x < 220 && y > 50 && y < 130,
        z = x < 90 || x > 230 || y < 40 || y > 140;
      if (q) {
        inn += d;
        ni++;
      }
      if (z) {
        out = Math.max(out, d);
        no++;
      }
    }
  ok('a grade limited to a mask leaves the rest untouched', inn / ni > 60 && out <= 3, [(inn / ni).toFixed(0), out]);
  void b0;
  void no;
  await R(() => {
    const r = window.__rw,
      c = r.clip();
    r.Masks.removeMask(c.id, c.masks[0].id);
  });
  const g = await R(() => window.__rw.clip().grade.mask);
  ok('deleting a mask clears what used it', g === undefined || g === null);
  await clear();
}
if (want('faces')) {
  await R(() => window.__rw.put('person.mp4', 2));
  await clear();
  await at(page, 10);
  const a = await px([]);
  await page.locator('.panel.insp button', { hasText: 'Find faces' }).click();
  await page.locator('.dlg button.pri').click();
  await page.waitForTimeout(300);
  await idle();
  const m = await masks(),
    b = await px([]);
  await shot('m7');
  let d = 0;
  for (let i = 0; i < a.a.length; i += 4) if (Math.abs(a.a[i] - b.a[i]) > 12) d++;
  ok(
    'faces found, followed and blurred',
    m.length >= 1 && m[0].name === 'Face 1' && typeof m[0].x === 'object' && b.kept > 0.999 && d > 50,
    [m.length, m[0]?.x?.k?.length, d],
  );
}
if (want('erase')) {
  await R(() => window.__rw.put('cricket.mp4', 2.2));
  await clear();
  await at(page, 0);
  await btn('Magic select');
  await click(0.69, 0.78);
  await idle();
  await btn('Whole');
  await idle();
  await btn('Follow through clip');
  await page.waitForTimeout(400);
  await idle();
  const a = await R(async () => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    p.sequences[p.active].tracks.flatMap((t) => t.clips)[0].masks[0].use = 'limit';
    r.store.setState({ project: p });
    return await r.px([[0.69, 0.8]]);
  });
  await btn('Erase it');
  await shot('m8a');
  await page.locator('.dlg button.pri').click();
  await page.waitForTimeout(400);
  await idle();
  const er = await R(() => window.__rw.clip().erase),
    b = await px([
      [0.69, 0.8],
      [0.24, 0.67],
    ]);
  await shot('m8');
  const blues = (q) => {
      let n = 0;
      for (let y = 90; y < 175; y++)
        for (let x = 200; x < 250; x++) {
          const i = (y * 320 + x) * 4;
          if (q.a[i + 2] > q.a[i + 1] + 15) n++;
        }
      return n;
    },
    B0 = blues(a);
  ok('the player is gone and grass is there', er?.on && B0 > 60 && blues(b) < 3, [B0, blues(b)]);
  let far = 0;
  for (let y = 0; y < 180; y++)
    for (let x = 0; x < 180; x++) {
      const i = (y * 320 + x) * 4;
      far = Math.max(far, Math.abs(a.a[i] - b.a[i]));
    }
  ok('everything else is untouched', far <= 1, String(far));
  await R(() => {
    const p = structuredClone(window.__rw.proj());
    p.sequences[p.active].tracks.flatMap((t) => t.clips)[0].erase.on = false;
    window.__rw.store.setState({ project: p });
  });
  const c = await px([[0.69, 0.8]]);
  ok('switching it off brings the player back', blues(c) > B0 * 0.9, String(blues(c)));
  await R(() => {
    const p = structuredClone(window.__rw.proj());
    p.sequences[p.active].tracks.flatMap((t) => t.clips)[0].erase.on = true;
    window.__rw.store.setState({ project: p });
  });
  const f = TEST + 'out/masks.mppro';
  await R(async (f) => {
    const r = window.__rw;
    r.store.setState({ path: f });
    await r.C.save();
    await r.C.openFile(f);
  }, f);
  await jobsDone(page);
  await at(page, 0);
  const d = await px([[0.69, 0.8]]);
  ok('saved and reopened with the object still gone', blues(d) < 3, String(blues(d)));
  const e = await exportAs(page, 'master', V + 'out-erase.mp4', { encoder: 'cpu', effort: 'fast' });
  ok('exports erased', e.state === 'done', e.error || '');
}
if (await page.evaluate(() => !window.__rw.views.program)) console.log('INTERFACE CRASHED');
console.log(
  errs
    .filter((e) => !/performance/i.test(e))
    .slice(0, 5)
    .join('\n') || 'no console errors',
  fail ? fail + ' FAILED' : 'ALL PASSED',
);
await app.close2();
process.exit(0);
