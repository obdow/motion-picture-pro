import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, code, at, exportAs, M } from './harness.mjs';
import fs from 'node:fs';
import { execFileSync as X } from 'node:child_process';
const O = TEST + 'out/';
let { app, page, errs, shot } = await launch();
let R = (f, a) => page.evaluate(f, a),
  fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await imp(page, ['camA.mp4', 'camB.mp4', 'music.mp3', 'tone.wav', 'still.png']);
await jobsDone(page);
const setup = () =>
  R(() => {
    const r = window.__rw;
    r.id = (n) => Object.values(r.proj().media).find((x) => x.name === n)?.id;
    r.blank = () => {
      r.setUI({ focus: 'timeline', dialog: null });
      r.C.selectAll();
      r.C.del();
    };
    r.put = (n, at, a, b, v = 0, au = 0) => {
      const p = structuredClone(r.proj()),
        s = p.sequences[p.active],
        ids = r.O.placeClips(
          s,
          r.O.clipsFromMedia(p, s, p.media[r.id(n)], at, a, b),
          'overwrite',
          s.tracks.filter((t) => t.kind === 'video')[v].id,
          s.tracks.filter((t) => t.kind === 'audio')[au].id,
        );
      r.store.setState({ project: p });
      return ids;
    };
    r.mod = (i, f) => {
      const p = structuredClone(r.proj()),
        s = p.sequences[p.active];
      f(r.O.find(s, i)?.clip, s, p);
      r.store.setState({ project: p });
    };
  });
await setup();
const pcm = (f, a = []) => {
    const b = X('ffmpeg', ['-v', 'error', '-i', f, ...a, '-ac', '1', '-ar', '48000', '-f', 'f32le', '-'], { maxBuffer: 1 << 28 });
    return new Float32Array(b.buffer, b.byteOffset, b.length >> 2);
  },
  rms = (x, a, b) => Math.sqrt(x.subarray(a * 48000, b * 48000).reduce((q, v) => q + v * v, 0) / ((b - a) * 48000)),
  freq = (x, a, b) => {
    let n = 0;
    for (let i = (a * 48000) | 0; i < b * 48000; i++) if (x[i - 1] <= 0 && x[i] > 0) n++;
    return n / (b - a);
  };
// multicam
await R(() => window.__rw.C.makeMulticam([window.__rw.id('camA.mp4'), window.__rw.id('camB.mp4')], 'MC'));
const off = await R(() => {
  const r = window.__rw,
    m = Object.values(r.proj().media).find((x) => x.kind === 'multicam'),
    s = r.proj().sequences[m.sequenceId];
  return s.tracks.filter((t) => t.kind === 'video').map((t) => [t.clips[0].start / 30, t.clips[0].srcIn]);
});
const d = off[1][0] - off[1][1] - (off[0][0] - off[0][1]);
ok('multicam sync offset (true 3.217 s)', Math.abs(d - 3.217) < 0.03, d.toFixed(4));
await R(() => {
  const r = window.__rw,
    m = Object.values(r.proj().media).find((x) => x.kind === 'multicam');
  r.blank();
  r.C.addAtPlayhead([m.id], 0);
  r.setUI({ dialog: null, multiview: true });
});
await at(page, 150);
const a0 = await code(page);
await page.keyboard.press('2');
await at(page, 180);
await page.waitForTimeout(800);
const a1 = await code(page);
ok('angle switch shows the other camera in sync', a0 === 150 && Math.abs(a1 - (6 - 3.217) * 29.97) < 2, [a0, a1]);
await shot('20-multicam');
ok(
  'switch made a cut',
  (await R(() =>
    window.__rw
      .seq()
      .tracks[0].clips.map((c) => c.angle)
      .join(),
  )) === '0,1',
);
await R(() => window.__rw.setUI({ multiview: false }));
// tracking
{
  const ids = await R(() => {
    const r = window.__rw;
    r.blank();
    const i = r.put('camA.mp4', 0, 0, 4)[0];
    r.setUI({ sel: [i], inspectorTab: 'masks' });
    r.mod(i, (c) => {
      c.masks = [
        {
          id: 'k',
          type: 'ellipse',
          invert: false,
          mode: 'add',
          enabled: true,
          x: 20,
          y: 50,
          w: 12.5,
          h: 22,
          rotation: 0,
          feather: 10,
          opacity: 100,
          points: [],
        },
      ];
    });
    r.seek(0);
    return i;
  });
  await page.waitForTimeout(500);
  await page.locator('button', { hasText: 'Track forward' }).click();
  await page.waitForTimeout(300);
  await jobsDone(page);
  const k = await R((i) => window.__rw.O.find(window.__rw.seq(), i).clip.masks[0], ids);
  let e = 0;
  if (k.x.k)
    for (const q of k.x.k) {
      const i = Math.round(q.t),
        y = k.y.k.find((z) => z.t === q.t).v;
      e = Math.max(e, Math.hypot(q.v - (20 + (60 * i) / 600), ((y - (50 + 10 * Math.sin(i / 9))) * 9) / 16));
    }
  ok('motion tracking, worst error in % of width', k.x.k?.length === 120 && e < 0.6, [k.x.k?.length, +e.toFixed(3)]);
  await page.waitForTimeout(300);
  await at(page, 90);
  await page.waitForTimeout(400);
  await shot('21-track');
}
// speed with pitch kept, plus ramp
{
  const i = await R(() => {
    const r = window.__rw;
    r.blank();
    return r.put('tone.wav', 0, 0, 8)[0];
  });
  await R((i) => {
    const r = window.__rw;
    r.mod(i, (c, s, p) => r.O.setSpeed(p, s, i, 2, true));
  }, i);
  let r = await exportAs(page, 'wav', O + 'sp.wav');
  let x = pcm(O + 'sp.wav');
  ok('2x speed keeps 440 Hz and halves length', Math.abs(freq(x, 1, 3) - 440) < 4 && Math.abs(x.length / 48000 - 4) < 0.05, [
    freq(x, 1, 3),
    x.length / 48000,
  ]);
  await R(
    (i) =>
      window.__rw.mod(i, (c) => {
        c.audio.preservePitch = false;
      }),
    i,
  );
  await exportAs(page, 'wav', O + 'sp.wav');
  x = pcm(O + 'sp.wav');
  ok('without it, pitch doubles', Math.abs(freq(x, 1, 3) - 880) < 6, freq(x, 1, 3));
}
// ducking
{
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('camA.mp4', 0, 0, 10, 0, 0);
    r.put('music.mp3', 0, 0, 10, 0, 1);
    r.mod('', (c, s) => {
      const a = s.tracks.filter((t) => t.kind === 'audio');
      a[1].duck = { on: true, source: a[0].id, amount: 18, threshold: -40, attack: 60, release: 300 };
      a[0].gain = -96;
    });
  });
  await exportAs(page, 'wav', O + 'duck.wav');
  const x = pcm(O + 'duck.wav'),
    sp = rms(x, 1.5, 2.8),
    q = rms(x, 8.6, 9.4);
  ok(
    'ducking lowers music under speech (18 dB asked)',
    Math.abs(20 * Math.log10(q / sp) - 18) < 3,
    (20 * Math.log10(q / sp)).toFixed(1) + ' dB',
  );
}
// silence removal through the dialog
{
  await R(() => {
    const r = window.__rw;
    r.blank();
    const i = r.put('camA.mp4', 0, 0, 20);
    r.setUI({ sel: i, dialog: { type: 'silence', data: { id: i[1] } } });
  });
  await page.waitForTimeout(1500);
  await shot('22-silence');
  const t = await page.locator('.float p').last().innerText();
  await page.keyboard.press('Enter');
  await page.waitForTimeout(300);
  const q = await R(() =>
    window.__rw
      .seq()
      .tracks.map((t) => t.clips.length)
      .join(),
  );
  ok(
    'silence dialog cuts picture and sound together',
    /pauses shown/.test(t) && +q[0] > 1 && q.split(',')[0] === q.split(',')[3],
    [t, q],
  );
}
// voice isolation, stabilize, smooth slow motion
{
  const i = await R(() => {
    const r = window.__rw;
    r.blank();
    return r.put('camA.mp4', 0, 0, 2);
  });
  await R((i) => window.__rw.C.isolateVoice(window.__rw.id('camA.mp4')), i);
  ok('voice isolation file', await R(() => !!window.__rw.store.getState().status[window.__rw.id('camA.mp4')].clean));
}
// LUT, reframe, nested export
{
  const n = 5;
  let t = `LUT_3D_SIZE ${n}\n`;
  for (let b = 0; b < n; b++)
    for (let g = 0; g < n; g++) for (let r = 0; r < n; r++) t += `${1 - r / 4} ${1 - g / 4} ${1 - b / 4}\n`;
  fs.writeFileSync(O + 'inv.cube', t);
  const px = await R(async (f) => {
    const r = window.__rw;
    r.blank();
    const i = r.put('camA.mp4', 0, 0, 2)[0];
    const get = async () => {
      r.seek(10);
      r.views.program.drawn = -1;
      r.views.program.refresh();
      await new Promise((z) => setTimeout(z, 900));
      const c = r.views.program.canvas,
        k = new OffscreenCanvas(c.width, c.height).getContext('2d');
      k.drawImage(c, 0, 0);
      return [...k.getImageData(700, 100, 1, 1).data];
    };
    const a = await get();
    const txt = await window.rw.call('fs:read', f);
    const lines = txt
        .split('\n')
        .slice(1)
        .filter(Boolean)
        .flatMap((l) => l.split(' ').map(Number)),
      u = new Uint16Array(lines.length);
    lines.forEach((v, j) => {
      u[j] = Math.round(((v + 0.5) / 2) * 65535);
    });
    const b = btoa(String.fromCharCode(...new Uint8Array(u.buffer)));
    r.setUI({ sel: [i] });
    r.C.ensureGrade();
    r.mod(i, (c, s, p) => {
      p.luts.z = { id: 'z', name: 'inv', size: 5, data: b, domainMin: [0, 0, 0], domainMax: [1, 1, 1] };
      c.grade.lut = 'z';
    });
    return [a, await get()];
  }, O + 'inv.cube');
  ok(
    'LUT applied exactly (invert)',
    [0, 1, 2].every((i) => Math.abs(px[0][i] + px[1][i] - 255) < 4),
    px,
  );
}
{
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('camA.mp4', 0, 5, 7);
    r.C.selectAll();
    r.C.nest();
    r.C.dupSeq(1080, 1920, '9x16');
  });
  await at(page, 10);
  await page.waitForTimeout(400);
  await shot('23-vertical');
  ok(
    'vertical copy',
    await R(() => {
      const s = window.__rw.seq();
      return s.width === 1080 && s.height === 1920 && s.tracks[0].clips[0].fit === 'fill';
    }),
  );
  const r = await exportAs(page, 'short', O + 'v.mp4');
  ok('nested vertical export', r.state === 'done', r.error || '');
}
// crash recovery
await R(async () => {
  const r = window.__rw;
  await window.rw.call('auto:save', r.proj().id, 'Crashy', JSON.stringify(r.proj()));
});
const n0 = await R(() => Object.keys(window.__rw.proj().media).length);
const alive = await app.crash();
ok('a crash leaves nothing running', alive === 0, alive ? alive + ' processes left' : '');
({ app, page, errs, shot } = await launch({ fresh: false }));
R = (f, a) => page.evaluate(f, a);
await page.waitForTimeout(600);
ok('offers recovery after a crash', (await page.locator('.dlg', { hasText: 'Recover your last session' }).count()) === 1);
await page.keyboard.press('Enter');
await page.waitForTimeout(1200);
ok('recovers the project', (await R(() => Object.keys(window.__rw.proj().media).length)) === n0);
// relink
{
  await setup();
  fs.mkdirSync(O + 'moved', { recursive: true });
  fs.copyFileSync(M + 'still.png', O + 'a_still.png');
  await R((f) => window.__rw.importFiles([f]), O + 'a_still.png');
  const P = O + 'rl.rwproj';
  await R((p) => {
    window.__rw.store.setState({ path: p });
    return window.__rw.C.save();
  }, P);
  fs.renameSync(O + 'a_still.png', O + 'moved/a_still.png');
  await R((p) => window.__rw.C.openFile(p), P);
  await page.waitForTimeout(900);
  ok('missing file dialog', (await page.locator('.dlg', { hasText: 'missing' }).count()) === 1);
  await shot('24-relink');
}
console.log(
  fail ? fail + ' FAILED' : 'ALL PASSED',
  [...new Set(errs)]
    .filter((e) => !/performance warning/.test(e))
    .slice(0, 12)
    .join('\n'),
);
await app.close2();
process.exit(0);
