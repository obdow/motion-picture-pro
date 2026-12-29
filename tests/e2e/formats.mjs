// Every high-end format: right codec and pixel format, close to the source, transparency and 16-bit precision kept, 8K works.
import { TEST } from '../env.mjs';
import { launch, jobsDone, exportAs } from './harness.mjs';
import fs from 'node:fs';
import { execFileSync as X, spawnSync } from 'node:child_process';
const Q = TEST + 'q/';
const { app, page, errs } = await launch();
const R = (f, a) => page.evaluate(f, a);
let fail = 0;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
await R((l) => window.__rw.importFiles(l), ['city-hd.mp4', 'mtn-4k.mp4'].map((n) => Q + n).concat(TEST + 'm/voice10.wav'));
await jobsDone(page);
await R(() => {
  const r = window.__rw;
  r.put = (n, w, h, len = 0.25) => {
    const p = structuredClone(r.proj()),
      s = p.sequences[p.active];
    for (const t of s.tracks) {
      t.clips = [];
      t.transitions = [];
    }
    s.width = w;
    s.height = h;
    s.fps = { num: 24, den: 1 };
    const f = (x) => Object.values(p.media).find((m) => m.name === x);
    if (n) r.O.placeClips(s, r.O.clipsFromMedia(p, s, f(n), 0, 0, len), 'overwrite');
    r.O.placeClips(s, r.O.clipsFromMedia(p, s, f('voice10.wav'), 0, 0, len), 'overwrite');
    r.store.setState({ project: p });
  };
});
const probe = (f) => JSON.parse(X('ffprobe', ['-v', 'error', '-show_streams', '-of', 'json', f]).toString()).streams,
  psnr = (a, b) =>
    +(
      /PSNR y:([\d.]+|inf)/.exec(
        spawnSync('ffmpeg', [
          '-hide_banner',
          '-r',
          '24',
          '-i',
          a,
          '-r',
          '24',
          '-i',
          b,
          '-lavfi',
          '[0:v]format=yuv420p10le[a];[1:v]format=yuv420p10le,trim=end_frame=6[b];[a][b]psnr=shortest=1',
          '-f',
          'null',
          '-',
        ]).stderr.toString(),
      )?.[1] || 0
    );
await R(() => window.__rw.put('city-hd.mp4', 1920, 1080));
for (const [id, over, codec, pix, tag] of process.argv[2] === 'color'
  ? []
  : [
      ['max', {}, 'hevc', 'yuv420p10le'],
      ['yt4k', { height: 0, encoder: 'cpu' }, 'hevc', 'yuv420p10le'],
      ['master', { chroma: '422', encoder: 'cpu' }, 'h264', 'yuv422p10le'],
      ['master', { chroma: '444' }, 'h264', 'yuv444p10le'],
      ['max', { chroma: '422' }, 'hevc', 'yuv422p10le'],
      ['max', { chroma: '444', effort: 'fast' }, 'hevc', 'yuv444p10le'],
      ['master', { quality: 100, effort: 'best' }, 'h264', 'yuv420p'],
      ['av1', {}, 'av1', 'yuv420p10le'],
      ['proresxq', {}, 'prores', 'yuva444p1', 'ap4x'],
      ['prores', {}, 'prores', 'yuv422p10le', 'apch'],
      ['dnx444', {}, 'dnxhd', 'yuv444p10le'],
      ['dnx', {}, 'dnxhd', 'yuv422p10le'],
      ['lossless', {}, 'ffv1', 'yuv444p10le'],
    ]) {
  const ext = { lossless: 'mkv', proresxq: 'mov', prores: 'mov', dnx444: 'mov', dnx: 'mov' }[id] || 'mp4',
    o = `${Q}f-${id}-${over.chroma || ''}${over.quality || ''}.${ext}`,
    e = await exportAs(page, id, o, over);
  if (e.state !== 'done') {
    ok(id + ' ' + JSON.stringify(over), false, e.error || e.toast || '');
    continue;
  }
  const st = probe(o),
    v = st.find((s) => s.codec_type === 'video'),
    a = st.find((s) => s.codec_type === 'audio'),
    db = psnr(o, Q + 'city-hd.mp4');
  ok(
    `${id} ${JSON.stringify(over)}`,
    v.codec_name === codec &&
      v.pix_fmt.startsWith(pix) &&
      (!tag || v.codec_tag_string === tag) &&
      db > 48 &&
      v.color_space === 'bt709',
    `${v.codec_name} ${v.profile || ''} ${v.pix_fmt}, ${db} dB, ${(fs.statSync(o).size / 1e6).toFixed(1)} MB, ${a?.codec_name} ${a?.bits_per_raw_sample || a?.bit_rate || ''}`,
  );
}
// full-color sources keep their color detail
for (const [n, pix] of [
  ['c444', 'yuv444p'],
  ['c422', 'yuv422p10le'],
]) {
  const src = `${Q}${n}.mkv`;
  if (!fs.existsSync(src))
    X('ffmpeg', [
      '-v',
      'error',
      '-y',
      '-f',
      'lavfi',
      '-i',
      `nullsrc=s=1280x720:r=24:d=1,format=yuv444p,geq=lum='120':cb='128+45*sin(X*0.8+N)':cr='128+45*sin(X*0.6+Y*0.2)',scale=out_h_chr_pos=0`,
      '-pix_fmt',
      pix,
      '-chroma_sample_location',
      'left',
      '-c:v',
      'ffv1',
      '-colorspace',
      'bt709',
      '-color_range',
      'tv',
      src,
    ]);
  await R((l) => window.__rw.importFiles(l), [src]);
  await jobsDone(page);
  await R((n) => window.__rw.put(n, 1280, 720), `${n}.mkv`);
  const o = `${Q}${n}-out.mkv`,
    e = await exportAs(page, 'lossless', o);
  const raw = (f) =>
    X(
      'ffmpeg',
      ['-v', 'error', '-i', f, '-frames:v', '1', '-vf', 'scale=in_h_chr_pos=0', '-pix_fmt', 'yuv444p10le', '-f', 'rawvideo', '-'],
      { maxBuffer: 1e9 },
    );
  const a = raw(o),
    b = raw(src),
    N = 1280 * 720;
  let se = 0;
  for (let i = N; i < N * 3; i++) {
    const d = a.readUInt16LE(i * 2) - b.readUInt16LE(i * 2);
    se += d * d;
  }
  const db = 10 * Math.log10(1023 ** 2 / (se / (2 * N)));
  ok(`${n} color detail`, e.state === 'done' && db > (n === 'c444' ? 60 : 32), db.toFixed(1) + ' dB');
}
// 16-bit PNG: a very shallow gradient has far more than 256 levels, and transparency survives
await R(() => {
  const r = window.__rw;
  r.put(null, 1920, 1080);
  r.mod2 = 0;
  const p = structuredClone(r.proj()),
    s = p.sequences[p.active];
  r.store.setState({ project: p });
  r.C.addGenerated('solid', { color: '#4060a0' }, 0);
  const q = structuredClone(r.proj()),
    c = r.O.allClips(q.sequences[q.active]).find((c) => c.type === 'solid');
  c.dur = 2;
  c.tf.scale = 60;
  c.tf.opacity = 50;
  c.effects = [{ id: 'v', type: 'vignette', enabled: true, params: { amt: 40, size: 5, soft: 100, round: 30 } }];
  for (const t of q.sequences[q.active].tracks) if (t.kind === 'audio') t.clips = [];
  r.store.setState({ project: q });
});
for (const id of ['png', 'png16']) {
  X('bash', ['-c', `rm -f ${Q}${id}_*.png`]);
  const e = await exportAs(page, id, `${Q}${id}.png`);
  const n = X('python3', [
    '-c',
    `import cv2,numpy as np
a=cv2.imread('${Q}${id}_000001.png',cv2.IMREAD_UNCHANGED);print(a.dtype,a.shape[2],len(np.unique(a[:,:,0][a[:,:,3]>0])),a[540,960,3]/np.iinfo(a.dtype).max,a[5,5,3], a[540,960,:3]/np.iinfo(a.dtype).max)`,
  ])
    .toString()
    .trim();
  console.log('     ', id, n);
  ok(
    id,
    e.state === 'done' &&
      (id === 'png' ? n.startsWith('uint8 4') : n.startsWith('uint16 4') && +n.split(' ')[2] > 65 * 8) &&
      Math.abs(+n.split(' ')[3] - 0.5) < 0.004 &&
      n.split(' ')[4] === '0',
  );
}
// a nested HD-size sequence exported at 4K uses the 4K footage inside it
const sharp = (f) =>
  +X('python3', ['-c', `import cv2;a=cv2.imread('${f}',0);print(cv2.Laplacian(a,cv2.CV_64F).var())`]).toString();
await R(() => window.__rw.put('mtn-4k.mp4', 1920, 1080, 0.1));
await exportAs(page, 'prores', Q + 'n0.mov', { height: 2160 });
await R(() => {
  const r = window.__rw;
  r.C.selectAll();
  r.C.nest();
});
await exportAs(page, 'prores', Q + 'n1.mov', { height: 2160 });
for (const k of ['n0', 'n1']) X('ffmpeg', ['-v', 'error', '-y', '-i', `${Q}${k}.mov`, '-frames:v', '1', `${Q}${k}.png`]);
const [a, b] = [sharp(Q + 'n0.png'), sharp(Q + 'n1.png')];
ok('nested clips keep 4K detail', b > a * 0.97, [a.toFixed(1), b.toFixed(1)]);
await R(() => window.__rw.put('mtn-4k.mp4', 1920, 1080, 0.1));
const k8 = await exportAs(page, 'max', Q + '8k.mp4', { height: 4320, effort: 'fast' });
ok('8K', k8.state === 'done' && probe(Q + '8k.mp4')[0].width === 7680, k8.error || '');
console.log(
  errs
    .filter((e) => !/performance/.test(e))
    .slice(0, 4)
    .join('\n') || 'no console errors',
  fail ? fail + ' FAILED' : 'ALL PASSED',
);
await app.close2();
process.exit(0);
