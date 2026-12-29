// A short pass over everything that differs between computers: engines, encoders, odd folder names, performance counters.
// GitHub runs it on real Windows against the packaged app (RW_ELECTRON). It works on Linux too.
import { ROOT, TEST } from '../env.mjs';
import { launch, jobsDone, exportAs, at, code } from './harness.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync as X } from 'node:child_process';
const win = process.platform === 'win32',
  quick = process.argv[2] === 'start',
  noExport = process.argv[2] === 'fast',
  own = ROOT + '/vendor/win/ffmpeg/ffprobe.exe',
  probe = (f) =>
    JSON.parse(
      X(win && fs.existsSync(own) ? own : 'ffprobe', [
        '-v',
        'error',
        '-show_streams',
        '-show_format',
        '-of',
        'json',
        f,
      ]).toString(),
    );
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
/** Runs one step so that a crash in it is reported and the rest still runs. */
const step = async (n, f) => {
  const t = Date.now();
  console.log(`     ${n} ...`);
  try {
    await f();
  } catch (e) {
    ok(n, false, String(e.message || e).slice(0, 500));
  }
  console.log(`     ${n}: ${((Date.now() - t) / 1000).toFixed(1)} s`);
};
const { version } = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'));
ok('starts and is the right version', (await app.evaluate(({ app }) => app.getVersion())) === version, version);
ok("the AI engine's usage reports are off", (await app.evaluate(() => process.env.ORT_DISABLE_TELEMETRY)) === '1');
console.log('     system:', await app.evaluate(() => `${process.platform} ${process.getSystemVersion()} ${process.arch}`));
console.log(
  '     graphics:',
  await R(() => {
    const g = document.createElement('canvas').getContext('webgl2'),
      e = g?.getExtension('WEBGL_debug_renderer_info');
    return g ? g.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : g.RENDERER) : 'no WebGL2';
  }),
);
await shot('smoke-start');
if (!quick) {
  // Real people have accents, spaces and brackets in their folders.
  const dir = TEST + "out/Björk's vidéos (1) 日本/";
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  for (const [f, n] of [
    ['m/camA.mp4', 'Été #1 & 100%.mp4'],
    ['m/voice10.wav', 'my voice.wav'],
    ['m/hlg.mp4', 'hdr.mp4'],
    ['v/juggle.mp4', 'juggle.mp4'],
    ['m/person.mp4', 'person.mp4'],
  ])
    fs.copyFileSync(TEST + f, dir + n);
  await step('import', async () => {
    await R(
      (l) => window.__rw.importFiles(l),
      fs.readdirSync(dir).map((n) => dir + n),
    );
    await jobsDone(page);
    const m = await R(() =>
      Object.values(window.__rw.proj().media).map((m) => [m.name, m.width || 0, +(m.duration || 0).toFixed(1)]),
    );
    ok('imports from a folder with accents and symbols', m.length === 5 && m.every((x) => x[2] > 1), m);
  });
  await R(() => {
    const r = window.__rw;
    r.only = (n, len) => {
      const p = structuredClone(r.proj()),
        s = p.sequences[p.active];
      for (const t of s.tracks) ((t.clips = []), (t.transitions = []));
      const m = Object.values(p.media).find((x) => x.name === n),
        ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, m, 0, 0, len), 'overwrite');
      r.store.setState({ project: p });
      r.setUI({ sel: ids, workspace: 'edit' });
      return ids[0];
    };
    return r.only('Été #1 & 100%.mp4', 4);
  });
  await step('preview', async () => {
    const seen = [];
    for (const f of [0, 37, 90]) {
      await at(page, f);
      seen.push(await code(page));
    }
    ok('shows the exact frame asked for', seen.join() === '0,37,90', seen);
    await shot('smoke-edit');
  });
  for (const [id, file, over, codec] of noExport
    ? []
    : [
        ['master', 'H.264.mp4', { encoder: 'cpu', height: 720 }, 'h264'],
        ['prores', 'ProRes.mov', {}, 'prores'],
        ['max', 'H.265.mp4', { encoder: 'cpu', height: 720 }, 'hevc'],
      ])
    await step('export ' + file, async () => {
      if (!(await R((id) => window.__rw.PRESETS.some((p) => p.id === id), id))) return ok('has the preset ' + id, false);
      const e = await exportAs(page, id, dir + file, over);
      if (e.state !== 'done') return ok('exports ' + file, false, e.error || e.toast || '');
      const p = probe(dir + file),
        v = p.streams.find((s) => s.codec_type === 'video');
      ok('exports ' + file, v.codec_name === codec && Math.abs(p.format.duration - 4) < 0.1 && p.streams.length === 2, [
        v.codec_name,
        v.width,
        p.format.duration,
        p.streams.length,
      ]);
    });
  await step('automatic encoder', async () => {
    const e = await exportAs(page, 'master', dir + 'auto.mp4', { height: 720 });
    ok('exports with whichever encoder it picks', e.state === 'done', e.error || e.encoder || '');
  });
  await step('captions', async () => {
    const t = await R(async () => {
      const r = window.__rw,
        m = Object.values(r.proj().media).find((x) => x.name === 'my voice.wav');
      await r.Cap.transcribe([m.id], 'parakeet-en');
      const w = r.proj().media[m.id].transcript?.words || [];
      return w.map((x) => x.w).join(' ') || 'nothing: ' + r.ui().toast?.text;
    });
    ok('turns speech into words', t.split(' ').length > 15, t.slice(0, 160));
  });
  await step('magic select', async () => {
    await R(() => {
      window.__rw.only('juggle.mp4', 1);
      window.__rw.setUI({ inspectorTab: 'masks', overlay: 'mask', maskTool: 'edit' });
    });
    await at(page, 0);
    await page.locator('.panel.insp button', { hasText: 'Magic select' }).first().click();
    const b = await R(() => {
      const r = window.__rw.views.program.canvas.getBoundingClientRect();
      return [r.x, r.y, r.width, r.height];
    });
    await page.waitForTimeout(500);
    await page.mouse.click(b[0] + b[2] * 0.55, b[1] + b[3] * 0.35);
    await page.waitForFunction(
      () => window.__rw.seq().tracks.some((t) => t.clips.some((c) => c.masks?.some((m) => m.sel?.prompts?.length))),
      null,
      { timeout: 120000 },
    );
    ok('finds what was clicked', true);
    await shot('smoke-select');
  });
  await step('background removal', async () => {
    const m = await R(async () => {
      const id = window.__rw.only('person.mp4', 1);
      await window.__rw.Smart.makeMatte(id, 'fast');
      return window.__rw.seq().tracks.flatMap((t) => t.clips)[0].matte;
    });
    ok('cuts out the person', !!m?.on, m);
  });
  await step('performance readout', async () => {
    await R(() => window.__rw.Perf.setPerf({ readout: true }));
    await page.waitForTimeout(6000);
    const h = await R(() => window.__rw.Perf.usePerf.getState().hist.at(-1));
    ok('processor and memory', h?.cpu >= 0 && h.cpu <= 100 && h.memTotal > 1e9 && h.memApp > 5e7, h);
  });
  await step('save and reopen', async () => {
    const f = dir + 'Projet (é).mppro';
    await R((f) => {
      window.__rw.store.setState({ path: f });
      return window.__rw.C.save();
    }, f);
    ok('saves', fs.existsSync(f));
    await R((f) => window.__rw.C.openFile(f), f);
    await jobsDone(page);
    const s = await R(() => [
      Object.keys(window.__rw.proj().media).length,
      Object.values(window.__rw.proj().media).filter((m) => m.offline).length,
    ]);
    ok('opens again with every file found', s[0] === 5 && s[1] === 0, s);
  });
}
const real = errs.filter((e) => !/performance warning|too many errors|GPU stall|swiftshader|fallback/i.test(e));
ok('no errors in the log', real.length === 0, real.slice(0, 8));
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
await app.close2();
process.exit(0);
