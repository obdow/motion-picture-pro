// Measures exports against a reference. node quality.mjs [label]
import { TEST } from '../env.mjs';
import { launch, jobsDone, exportAs } from './harness.mjs';
import fs from 'node:fs';
import { execFileSync as X, spawnSync } from 'node:child_process';
const Q = TEST + 'q/',
  label = process.argv[2] || 'run',
  only = process.argv[3]?.split(',');
const { app, page, errs } = await launch();
const R = (f, a) => page.evaluate(f, a);
await R(
  (l) => window.__rw.importFiles(l),
  ['city-4k.mp4', 'city-hd.mp4', 'mtn-4k.mp4', 'mtn-hd.mp4', 'grad10.mp4'].map((n) => Q + n),
);
await jobsDone(page);
const seq = (n, w, h) =>
  R(
    ([n, w, h]) => {
      const r = window.__rw,
        p = structuredClone(r.proj()),
        s = p.sequences[p.active];
      for (const t of s.tracks) {
        t.clips = [];
        t.transitions = [];
      }
      s.width = w;
      s.height = h;
      s.fps = { num: 24, den: 1 };
      const m = Object.values(p.media).find((x) => x.name === n);
      r.O.placeClips(s, r.O.clipsFromMedia(p, s, m, 0, 0, 0.5), 'overwrite');
      r.store.setState({ project: p });
    },
    [n, w, h],
  );
// luma, chroma and structure compared with a reference file, after both are turned into the same format
const cmp = (a, ref, w, h, pix = 'yuv420p10le', flags = 'lanczos') => {
  const o = spawnSync(
    'ffmpeg',
    [
      '-hide_banner',
      '-i',
      a,
      '-i',
      ref,
      '-lavfi',
      `[0:v]scale=${w}:${h}:flags=${flags}+accurate_rnd+full_chroma_int,format=${pix},split[a][c];[1:v]scale=${w}:${h}:flags=${flags}+accurate_rnd+full_chroma_int,format=${pix},trim=end_frame=12,split[b][d];[a][b]psnr=shortest=1;[c][d]ssim=shortest=1`,
      '-f',
      'null',
      '-',
    ],
    { maxBuffer: 1 << 26 },
  ).stderr.toString();
  const p = /PSNR y:([\d.inf]+) u:([\d.inf]+) v:([\d.inf]+)/.exec(o),
    s = /SSIM Y:([\d.]+)/.exec(o);
  return p ? `luma ${p[1]} dB, color ${p[2]}/${p[3]}, ssim ${s[1]}` : o.slice(-500);
};
const run = async (name, file, w, h, preset, over, ref, rw = w, rh = h) => {
  if (only && !only.includes(name)) return;
  await seq(file, w, h);
  const out = `${Q}${label}-${name}.${over.ext || 'mov'}`,
    t = Date.now(),
    e = await exportAs(page, preset, out, over);
  console.log(
    name.padEnd(10),
    e.state === 'done'
      ? cmp(out, Q + ref, rw, rh) + `, ${((Date.now() - t) / 1000).toFixed(1)} s, ${(fs.statSync(out).size / 1e6).toFixed(1)} MB`
      : 'ERROR ' + (e.error || e.toast),
  );
};
await run('same', 'city-hd.mp4', 1920, 1080, 'prores4', {}, 'city-hd.mp4');
await run('down2', 'city-4k.mp4', 1920, 1080, 'prores4', {}, 'city-4k.mp4');
await run('down1.5', 'city-4k.mp4', 2560, 1440, 'prores4', {}, 'city-4k.mp4');
await run('down3', 'city-4k.mp4', 1280, 720, 'prores4', {}, 'city-4k.mp4');
await run('up2', 'city-hd.mp4', 3840, 2160, 'prores4', {}, 'city-4k.mp4');
await run('up2mtn', 'mtn-hd.mp4', 3840, 2160, 'prores4', {}, 'mtn-4k.mp4');
await run('h264', 'mtn-hd.mp4', 1920, 1080, 'master', { ext: 'mp4', encoder: 'cpu' }, 'mtn-hd.mp4');
await run('yt', 'city-hd.mp4', 1920, 1080, 'yt', { ext: 'mp4', encoder: 'cpu' }, 'city-hd.mp4');
await run('grad8', 'grad10.mp4', 1920, 1080, 'yt4k', { ext: 'mp4', encoder: 'cpu', height: 0 }, 'grad10.mp4');
console.log(errs.slice(0, 3).join('\n') || 'clean');
await app.close2();
process.exit(0);
