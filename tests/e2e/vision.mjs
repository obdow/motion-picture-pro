// Speakers, angle switching, background removal, preview files, HDR and recording.
import { TEST } from '../env.mjs';
import { launch, imp, jobsDone, at, code, exportAs } from './harness.mjs';
import fs from 'node:fs';
import { execFileSync as X } from 'node:child_process';
const only = process.argv[2] || 'speakers,matte,preview,hdr,record';
const O = TEST + 'out/';
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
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
  r.vid = () =>
    r
      .seq()
      .tracks.filter((t) => t.kind === 'video')
      .flatMap((t) => t.clips)
      .sort((a, b) => a.start - b.start);
});
const px = (f, x, y) =>
  at(page, f).then(() =>
    R(
      ([x, y]) => {
        const c = window.__rw.views.program.canvas,
          k = new OffscreenCanvas(c.width, c.height).getContext('2d');
        k.drawImage(c, 0, 0);
        return [...k.getImageData(Math.round(x * c.width), Math.round(y * c.height), 1, 1).data];
      },
      [x, y],
    ),
  );
if (only.includes('speakers')) {
  await imp(page, ['spkA.mp4', 'spkB.mp4']);
  await jobsDone(page);
  await R(() => {
    const r = window.__rw;
    r.setUI({ selMedia: [r.id('spkA.mp4'), r.id('spkB.mp4')] });
    return r.C.makeMulticam([r.id('spkA.mp4'), r.id('spkB.mp4')], 'Interview');
  });
  await jobsDone(page);
  await R(() => {
    const r = window.__rw,
      m = Object.values(r.proj().media).find((m) => m.kind === 'multicam');
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active];
    const ids = r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[m.id], 0), 'overwrite');
    r.store.setState({ project: p });
    r.setUI({ sel: ids });
    r.seek(10);
  });
  await R(() => window.__rw.Smart.findSpeakers([window.__rw.id('spkA.mp4')]));
  const sp = await R(() => window.__rw.proj().media[window.__rw.id('spkA.mp4')].speakers);
  ok('four voices told apart', sp?.names.length === 4, sp?.segs.map((s) => s.join('/')).join(' '));
  await R(() => window.__rw.setUI({ dialog: { type: 'switch' } }));
  await page.waitForTimeout(300);
  await shot('v-switch');
  await R(() => window.__rw.setUI({ dialog: null }));
  await R(() => window.__rw.Smart.switchBySpeaker({ 0: 0, 1: 1, 2: 0, 3: 1 }, 0, 1));
  const cl = await R(() => {
    const s = window.__rw.seq();
    return window.__rw
      .vid()
      .map((c) => ({ a: c.start / (s.fps.num / s.fps.den) + 0, i: c.srcIn, d: c.dur / (s.fps.num / s.fps.den), g: c.angle }));
  });
  let good = 0,
    tot = 0;
  for (const [a, b, k] of sp.segs)
    for (let t = a + 0.5; t < b - 0.3; t += 0.1) {
      const c = cl.find((c) => t >= c.a && t < c.a + c.d);
      if (!c) continue;
      tot++;
      if (c.g === [0, 1, 0, 1][k]) good++;
    }
  ok('picture shows whoever is talking', cl.length > 2 && good / tot > 0.9, [cl.length, (good / tot).toFixed(3)]);
  await shot('v-switched');
}
if (only.includes('matte')) {
  await imp(page, ['person.mp4']);
  await jobsDone(page);
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('person.mp4', 0, 0, 4);
  });
  const before = [await px(60, 0.03, 0.5)];
  const t0 = Date.now();
  await R(() => window.__rw.Smart.makeMatte(window.__rw.vid()[0].id, 'fast'));
  console.log('     matte took', ((Date.now() - t0) / 1000).toFixed(1), 's for 4.5 s of video');
  const cx = (f) =>
    (() => {
      const i = f;
      return 100 + 1100 * (0.5 - 0.5 * Math.cos((i / 239) * Math.PI));
    })();
  const c = await R(() => window.__rw.vid()[0].matte);
  ok('cut-out is attached to the clip', !!c?.on);
  const bg = [];
  for (const f of [10, 60, 110])
    bg.push((await px(f, 0.97, 0.1)).slice(0, 3).join('/'), (await px(f, 0.02, 0.1)).slice(0, 3).join('/'));
  ok('background is gone', bg.filter((b) => b.split('/').every((v) => +v < 12)).length >= 5, [before[0].join('/'), bg]);
  await at(page, 60);
  await shot('v-matte');
  await R(() => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    r.O.find(p.sequences[p.active], r.vid()[0].id).clip.matte.mode = 'blur';
    r.store.setState({ project: p });
  });
  await at(page, 61);
  await shot('v-blur');
  await R(() => {
    const r = window.__rw,
      p = structuredClone(r.proj()),
      c = r.O.find(p.sequences[p.active], r.vid()[0].id).clip;
    c.matte.mode = 'remove';
    r.store.setState({ project: p });
  });
  const e = await exportAs(page, 'master', O + 'matte.mp4', { height: 540 });
  ok('exports with the cut-out', e.state === 'done', e.error || '');
  X('ffmpeg', ['-v', 'error', '-y', '-ss', '2', '-i', O + 'matte.mp4', '-frames:v', '1', O + 'matte.png']);
}
if (only.includes('preview')) {
  await imp(page, ['camA.mp4']);
  await jobsDone(page);
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('camA.mp4', 0, 0, 9);
  });
  await page.waitForTimeout(600);
  await R(() => window.__rw.Pv.renderPreviews('all'));
  await page.waitForFunction(() => !window.__rw.Pv.usePv.getState().job, null, { timeout: 120000 });
  const pv = await R(() => {
    const s = window.__rw.Pv.usePv.getState();
    return s.list.map((c) => s.have.has(c.key));
  });
  ok('every section rendered', pv.length === 3 && pv.every(Boolean), pv);
  await page.waitForTimeout(300);
  await shot('v-pv');
  await at(page, 0);
  const play = await R(async () => {
    const r = window.__rw,
      v = r.views.program;
    const n0 = v.fromFile;
    r.play('program');
    await new Promise((z) => setTimeout(z, 3000));
    const f = r.usePlay.getState().frame;
    r.pause();
    return [v.fromFile - n0, f];
  });
  ok('playback reads the files', play[0] > 10, play);
  await at(page, 77);
  ok('paused picture is still exact', (await code(page)) === 77, await code(page));
  await R(() => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    const c = r.O.find(p.sequences[p.active], r.vid()[0].id).clip;
    c.tf.opacity = 60;
    r.store.setState({ project: p });
  });
  await page.waitForTimeout(600);
  ok(
    'an edit makes them out of date',
    await R(() => {
      const s = window.__rw.Pv.usePv.getState();
      return s.list.every((c) => !s.have.has(c.key));
    }),
  );
  await R(() => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    r.O.find(p.sequences[p.active], r.vid()[0].id).clip.tf.opacity = 100;
    r.store.setState({ project: p });
  });
  await page.waitForTimeout(600);
  ok(
    'undoing brings them back',
    await R(() => {
      const s = window.__rw.Pv.usePv.getState();
      return s.list.every((c) => s.have.has(c.key));
    }),
  );
  await R(() => window.__rw.Pv.clearPreviews());
}
if (only.includes('hdr')) {
  await imp(page, ['hlg.mp4', 'camA.mp4']);
  await jobsDone(page);
  await R(() => {
    const r = window.__rw;
    r.blank();
    const m = r.proj().media[r.id('hlg.mp4')];
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active];
    s.hdr = true;
    s.width = m.width;
    s.height = m.height;
    r.store.setState({ project: p });
    r.put('hlg.mp4', 0, 0, 1);
  });
  await at(page, 5);
  await shot('v-hdr');
  const raw = (f, t) => {
    const b = X(
      'ffmpeg',
      [
        '-v',
        'error',
        '-ss',
        String(t),
        '-i',
        f,
        '-frames:v',
        '1',
        '-vf',
        'scale=320:180:flags=area,format=yuv420p10le',
        '-f',
        'rawvideo',
        '-',
      ],
      { maxBuffer: 1 << 28 },
    );
    return new Uint16Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.length));
  };
  const probe = (f) =>
    JSON.parse(
      X('ffprobe', [
        '-v',
        'error',
        '-select_streams',
        'v',
        '-show_streams',
        '-show_frames',
        '-read_intervals',
        '%+#1',
        '-of',
        'json',
        f,
      ]).toString(),
    );
  const h = await exportAs(page, 'hlg', O + 'hlg.mp4');
  ok('HLG export', h.state === 'done', h.error || h.toast || '');
  if (h.state === 'done') {
    const s = probe(O + 'hlg.mp4').streams[0],
      a = raw(TEST + 'm/hlg.mp4', 0.3),
      b = raw(O + 'hlg.mp4', 0.3);
    let d = 0;
    for (let i = 0; i < 57600; i++) d += Math.abs(a[i] - b[i]);
    ok(
      'tagged HLG, 10-bit, Rec.2020',
      s.color_transfer === 'arib-std-b67' && s.color_primaries === 'bt2020' && /10/.test(s.pix_fmt),
      [s.codec_name, s.pix_fmt, s.color_transfer, s.color_primaries],
    );
    ok('HDR values pass through unchanged', d / 57600 < 6, (d / 57600).toFixed(2) + ' of 1023');
  }
  const q = await exportAs(page, 'hdr10', O + 'hdr10.mp4');
  ok('HDR10 export', q.state === 'done', q.error || q.toast || '');
  if (q.state === 'done') {
    const z = probe(O + 'hdr10.mp4'),
      s = z.streams[0];
    ok(
      'tagged PQ with mastering data',
      s.color_transfer === 'smpte2084' &&
        JSON.stringify(z.frames[0].side_data_list || s.side_data_list || '').includes('Mastering'),
      [s.color_transfer, JSON.stringify(z.frames[0].side_data_list || []).slice(0, 300)],
    );
    const a = raw(TEST + 'm/hlg.mp4', 0.3),
      b = raw(O + 'hdr10.mp4', 0.3),
      H = (v) => {
        const y = Math.max(0, (v - 64) / 876);
        return 1000 * Math.pow(y <= 0.5 ? (y * y) / 3 : (Math.exp((y - 0.55991073) / 0.17883277) + 0.28466892) / 12, 1.2);
      },
      P = (v) => {
        const y = Math.pow(Math.max(0, (v - 64) / 876), 1 / 78.84375);
        return 1e4 * Math.pow(Math.max(0, y - 0.8359375) / (18.8515625 - 18.6875 * y), 1 / 0.1593017578125);
      };
    const U = (i) => {
      const x = i % 320,
        y = (i / 320) | 0,
        c = 57600 + (y >> 1) * 160 + (x >> 1);
      return Math.max(Math.abs(a[c] - 512), Math.abs(a[c + 14400] - 512));
    };
    let n = 0,
      e = 0;
    for (let i = 0; i < 57600; i++)
      if (U(i) < 12 && a[i] > 200) {
        n++;
        e += Math.abs(Math.log2(P(b[i]) / H(a[i])));
      }
    ok('PQ brightness matches the source in nits', n > 50 && e / n < 0.06, [n, (e / n).toFixed(3) + ' stops']);
  }
  const sdr = await exportAs(page, 'master', O + 'hdr2sdr.mp4', { height: 540 });
  ok(
    'standard export from an HDR sequence',
    sdr.state === 'done' && probe(O + 'hdr2sdr.mp4').streams[0].color_transfer === 'bt709',
    sdr.error || '',
  );
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('camA.mp4', 0, 0, 2);
  });
  const inH = await px(20, 0.5, 0.8);
  await R(() => {
    const r = window.__rw,
      p = structuredClone(r.proj());
    p.sequences[p.active].hdr = false;
    r.store.setState({ project: p });
  });
  const inS = await px(20, 0.5, 0.8);
  ok(
    'standard footage looks the same in an HDR sequence',
    inH.every((v, i) => Math.abs(v - inS[i]) <= 6),
    [inH, inS],
  );
}
if (only.includes('record')) {
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.setUI({ dialog: { type: 'record' } });
  });
  await page.waitForTimeout(2500);
  await shot('v-rec');
  const src = await R(() => window.rw.call('rec:sources').then((l) => l.map((s) => [s.id, s.name, s.thumb.length])));
  console.log('     sources', JSON.stringify(src));
  const dv = await R(() =>
    navigator.mediaDevices.enumerateDevices().then((l) => l.map((d) => [d.kind, d.label, d.deviceId.slice(0, 8)])),
  );
  console.log('     devices', JSON.stringify(dv));
  await R(() => window.__rw.setUI({ dialog: null }));
  await R(async () => {
    const l = await navigator.mediaDevices.enumerateDevices(),
      s = await window.rw.call('rec:sources');
    await window.__rw.Rec.startRecording({
      screen: s.find((q) => q.screen)?.id || '',
      sound: false,
      cam: l.find((d) => d.kind === 'videoinput').deviceId,
      mic: l.find((d) => d.kind === 'audioinput').deviceId,
      fps: 30,
      hide: false,
      count: 0,
    });
  });
  await page.waitForTimeout(5000);
  const n = await R(() => window.__rw.Rec.stopRecording());
  await jobsDone(page);
  const t = await R(() =>
    window.__rw.seq().tracks.map((t) => [t.kind, t.name, t.clips.map((c) => [c.name, c.start, c.dur, c.tf?.scale])]),
  );
  ok('screen, webcam and microphone on their own tracks', n === 3 && t.filter((q) => q[2].length).length === 3, t);
  await shot('v-rec2');
  const md = await R(() =>
    Object.values(window.__rw.proj().media)
      .filter((m) => /Screen|Webcam|Microphone/.test(m.name))
      .map((m) => [m.name, m.duration, m.width, m.height, m.codec, m.audioCodec, m.fps]),
  );
  console.log('     ', JSON.stringify(md));
  ok(
    'durations are right',
    md.every((m) => m[1] > 4 && m[1] < 6.5),
  );
}
console.log(errs.length ? 'CONSOLE ' + errs.slice(0, 8).join('\n') : 'no console errors');
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
await app.close2();
process.exit(0);
