// Shots, beats, reframe, matching, templates, exchange and collecting, checked against footage with known answers.
import { ROOT, TEST } from '../env.mjs';
import { launch, imp, jobsDone, at, exportAs } from './harness.mjs';
import fs from 'node:fs';
import { execFileSync as X } from 'node:child_process';
const O = TEST + 'out/';
fs.mkdirSync(O, { recursive: true });
const { app, page, errs, shot } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await imp(page, ['person.mp4', 'beat.wav', 'camA.mp4', 'tinted.mp4', 'camB.mp4']);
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
  r.vid = () =>
    r
      .seq()
      .tracks.filter((t) => t.kind === 'video')
      .flatMap((t) => t.clips)
      .sort((a, b) => a.start - b.start);
});
const seqFps = await R(() => {
  const f = window.__rw.seq().fps;
  return f.num / f.den;
});
// shots
await R(() => window.__rw.put('person.mp4', 0));
const sid = await R(() => window.__rw.vid()[0].id);
await R((id) => window.__rw.setUI({ dialog: { type: 'shots', data: { id } } }), sid);
await page.waitForFunction(() => /cuts?,|No cuts/.test(document.querySelector('.float')?.textContent || ''), null, {
  timeout: 60000,
});
await shot('n-shots');
await page.click('.float .btn.pri');
const sh = await R(() => window.__rw.vid().map((c) => [c.start, c.dur]));
ok('one cut found, on the exact frame', sh.length === 2 && sh[1][0] === Math.round(5 * seqFps), sh);
await R(() => window.__rw.C.undo?.());
// beats
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('beat.wav', 0);
});
await R(() => window.__rw.Smart.findBeatsFor(window.__rw.id('beat.wav')));
const bt = await R(() => window.__rw.proj().media[window.__rw.id('beat.wav')].beats);
const per = 60 / 128,
  e = bt
    ? bt.t.map((t) => {
        const q = (t - 0.37) / per;
        return Math.abs(q - Math.round(q)) * per;
      })
    : [9];
ok('tempo', bt && Math.abs(bt.bpm - 128) < 0.5, bt?.bpm);
ok('beats land on the drum hits', bt && bt.t.length >= 48 && Math.max(...e) < 0.025, [bt?.t.length, Math.max(...e)]);
await R(() => {
  const r = window.__rw;
  const a = r.put('camA.mp4', 0, 0, 3),
    b = r.put('person.mp4', 400, 0, 3),
    c = r.put('camB.mp4', 700, 0, 3);
  r.setUI({ sel: [...a, ...b, ...c].filter((i) => r.O.find(r.seq(), i)?.track.kind === 'video') });
  r.Smart.cutToBeat(4);
});
const cb = await R(() => {
  const r = window.__rw,
    b = new Set(r.Smart.beatFrames(r.seq()));
  return r.vid().map((c) => [c.start, c.dur, b.has(c.start + c.dur)]);
});
ok('cuts sit on beats', cb.length === 3 && cb.slice(0, 2).every((q) => q[2]) && cb[1][0] === cb[0][0] + cb[0][1], cb);
await shot('n-beat');
// reframe
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('person.mp4', 0);
  return r.Reframe.autoReframe({ w: 1080, h: 1920, follow: 'auto', pace: 'normal', tag: '9x16' });
});
await jobsDone(page);
const rf = await R(() => {
  const s = window.__rw.seq(),
    c = window.__rw.vid();
  return { w: s.width, h: s.height, n: s.name, c: c.map((q) => ({ s: q.start, d: q.dur, tf: q.tf })) };
});
ok('makes a vertical copy', rf.w === 1080 && rf.h === 1920, rf.n);
const face = [];
for (const f of [0, 40, 75, 110, 145, 149, 150, 151, 200, 230]) {
  await at(page, f);
  const p = O + 'rf.png';
  fs.writeFileSync(
    p,
    Buffer.from((await R(() => window.__rw.views.program.canvas.toDataURL('image/png'))).split(',')[1], 'base64'),
  );
  if (f === 75 || f === 200) fs.copyFileSync(p, O + `rf${f}.png`);
  const o = X('python3', [
    '-c',
    `import cv2,sys
im=cv2.imread('${p}');h,w=im.shape[:2];d=cv2.FaceDetectorYN.create('${ROOT}/vendor/models/faces/yunet.onnx','',(w,h),0.6);_,r=d.detect(im);print(-1 if r is None else (max(r,key=lambda q:q[2]*q[3])[0]+max(r,key=lambda q:q[2]*q[3])[2]/2)/w)`,
  ])
    .toString()
    .trim();
  face.push([f, +(+o).toFixed(2)]);
}
ok(
  'the face stays inside the frame',
  face.every((q) => q[1] > 0.2 && q[1] < 0.8),
  face,
);
ok(
  'movement is ordinary keyframes',
  rf.c.some((c) => c.tf.x?.k?.length),
  rf.c.map((c) => c.tf.x?.k?.length ?? c.tf.x),
);
await shot('n-reframe');
// matching
await R(() => {
  const r = window.__rw,
    p = r.proj();
  const first = Object.keys(p.sequences)[0];
  r.store.setState({ project: { ...p, active: first } });
});
await R(() => {
  const r = window.__rw;
  r.blank();
  r.put('camA.mp4', 0, 0, 2);
  r.put('tinted.mp4', 200, 0, 2);
});
const px = (f) =>
  R(() => {
    const c = window.__rw.views.program.canvas,
      k = new OffscreenCanvas(64, 36).getContext('2d');
    k.drawImage(c, 0, 0, 64, 36);
    return [...k.getImageData(0, 0, 64, 36).data];
  });
const st = await R(() => window.__rw.vid().map((c) => c.start));
await at(page, st[0] + 20);
const A = await px();
await at(page, st[1] + 20);
const B = await px();
await R(() => {
  const v = window.__rw.vid();
  return window.__rw.Smart.matchShots([v[1].id], v[0].id);
});
await page.waitForTimeout(400);
await at(page, st[1] + 21);
await at(page, st[1] + 20);
const D = await px();
const df = (a, b) => a.reduce((s, v, i) => s + Math.abs(v - b[i]), 0) / a.length;
ok('matching removes a color cast', df(A, D) < df(A, B) * 0.35, [df(A, B).toFixed(1), df(A, D).toFixed(1)]);
// templates
const g0 = await R(() => {
  const r = window.__rw,
    v = r.vid();
  r.setUI({ sel: [v[1].id] });
  return JSON.stringify(v[1].grade);
});
await R(() => window.__rw.Share.saveTemplate('Look A', 'effects'));
await R(() => {
  const r = window.__rw,
    v = r.vid();
  r.setUI({ sel: [v[0].id] });
  r.Share.useTemplate(r.Share.useTpl.getState().list.find((t) => t.name === 'Look A').id);
});
ok('effect template applies a grade', (await R(() => JSON.stringify(window.__rw.vid()[0].grade))) === g0);
await R(() => {
  const r = window.__rw,
    v = r.vid();
  r.setUI({ sel: v.map((c) => c.id) });
  return r.Share.saveTemplate('Both', 'clips');
});
const n0 = await R(() => window.__rw.vid().length);
await R(() => {
  const r = window.__rw;
  r.Share.useTemplate(r.Share.useTpl.getState().list.find((t) => t.name === 'Both').id, 600);
});
const tp = await R(() => window.__rw.vid().map((c) => c.start));
ok('clip template keeps its timing', tp.length === n0 + 2 && tp[3] - tp[2] === tp[1] - tp[0], tp);
await page.click('text=Templates');
await page.waitForTimeout(300);
await shot('n-templates');
// exchange
const rt = await R(() => {
  const r = window.__rw,
    { xml, report } = r.Share.__x?.toXmeml(r.proj(), r.seq()) || {};
  return { xml, report };
});
if (rt.xml) {
  fs.writeFileSync(O + 'x.xml', rt.xml);
  const before = await R(() => window.__rw.vid().map((c) => [c.start, c.dur, +c.srcIn.toFixed(3)]));
  await R((p) => window.__rw.Share.importXml(p), O + 'x.xml');
  await jobsDone(page);
  const after = await R(() => window.__rw.vid().map((c) => [c.start, c.dur, +c.srcIn.toFixed(3)]));
  ok('XML goes out and comes back the same', JSON.stringify(before) === JSON.stringify(after), [before, after]);
  X('xmllint', ['--noout', O + 'x.xml']);
  await shot('n-xml');
} else ok('exchange exposed', false);
const xr = await R(() => {
  const r = window.__rw,
    p = structuredClone(r.proj()),
    s = p.sequences[p.active];
  for (const t of s.tracks) {
    t.clips = [];
    t.transitions = [];
  }
  s.fps = { num: 30000, den: 1001 };
  const A = p.media[r.id('camA.mp4')],
    B = p.media[r.id('camB.mp4')];
  A.path = 'C:\\Users\\Sam Lee\\a & b.mp4';
  r.O.placeClips(s, r.O.clipsFromMedia(p, s, A, 0, 5, 12), 'overwrite');
  const e = r.O.allClips(s)[0].dur;
  for (const id of r.O.placeClips(s, r.O.clipsFromMedia(p, s, B, e, 2, 12), 'overwrite')) {
    const c = r.O.find(s, id).clip;
    c.speed = 2;
    c.dur = 150;
    c.tf.scale = 50;
    c.tf.opacity = 40;
  }
  const v = s.tracks.find((t) => t.kind === 'video' && t.clips.length);
  v.transitions.push({
    id: 'x',
    type: 'dissolve',
    kind: 'dissolve',
    dur: 20,
    align: 'center',
    left: v.clips[0].id,
    right: v.clips[1].id,
    params: {},
  });
  const { xml } = r.Share.__x.toXmeml(p, s),
    q = r.Share.__x.fromXmeml(xml),
    z = q.sequences[q.sequences.length - 1],
    w = (() => {
      for (const t of z.tracks)
        for (const c of t.clips)
          c.mediaId = Object.values(p.media).find((m) => m.path === q.files.get(c.mediaId.slice(5)).path).id;
      r.Share.__x.settle(p, z);
      return z.tracks.find((t) => t.kind === 'video' && t.clips.length);
    })(),
    f = (c) => [c.start, c.dur, c.speed, c.tf.scale, c.tf.opacity, +c.srcIn.toFixed(2)];
  return {
    a: v.clips.map(f),
    b: w.clips.map(f),
    t: w.transitions.length,
    fps: z.fps,
    paths: [...q.files.values()].map((x) => x.path),
  };
});
ok(
  'speed, scale, opacity, dissolve and Windows paths survive',
  JSON.stringify(xr.a) === JSON.stringify(xr.b) &&
    xr.t === 1 &&
    xr.fps.num === 30000 &&
    xr.paths.includes('C:\\Users\\Sam Lee\\a & b.mp4'),
  xr,
);
// collecting
const cd = O + 'collected';
fs.rmSync(cd, { recursive: true, force: true });
fs.mkdirSync(cd);
await R(() => window.__rw.setUI({ dialog: null }));
await R((d) => window.__rw.Share.collect(true, d), cd);
await jobsDone(page);
const tree = X('find', [cd, '-type', 'f']).toString().trim().split('\n');
ok(
  'used files and the project were collected',
  tree.some((f) => f.endsWith('.rwp') || /mppro$/.test(f)) &&
    tree.some((f) => /tinted/.test(f)) &&
    !tree.some((f) => /beat\.wav/.test(f)),
  tree,
);
await shot('n-collect');
const mv = O + 'moved';
fs.rmSync(mv, { recursive: true, force: true });
fs.renameSync(cd, mv);
console.log('project file:', X('find', [mv, '-type', 'f']).toString().trim().split('\n').join(' | '));
console.log(errs.length ? 'CONSOLE ' + errs.slice(0, 8).join('\n') : 'no console errors');
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
await app.close2();
process.exit(0);
