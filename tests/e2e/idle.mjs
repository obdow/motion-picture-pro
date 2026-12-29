// What the app costs while nobody touches it, and how quickly each part answers. Prints measurements.
import { TEST } from '../env.mjs';
import { launch, jobsDone } from './harness.mjs';
import { execFileSync as X } from 'node:child_process';
import os from 'node:os';
const t0 = Date.now(),
  say = (...a) => console.log(`${((Date.now() - t0) / 1000).toFixed(1)}s`, ...a);
const { app, page } = await launch();
say('open.', os.cpus().length, 'cores', os.cpus()[0].model, (os.totalmem() / 1e9).toFixed(1), 'GB');
const top = () => {
  if (process.platform !== 'win32')
    return X('ps', ['-eo', 'comm,time,rss', '--sort=-time']).toString().split('\n').slice(0, 8).join(' | ');
  return X('powershell', [
    '-NoProfile',
    '-Command',
    "Get-Process | Sort-Object CPU -Descending | Select-Object -First 9 | ForEach-Object { '{0}:{1:n0}s:{2:n0}MB' -f $_.Name,$_.CPU,($_.WorkingSet64/1MB) }",
  ])
    .toString()
    .trim()
    .replace(/\s*\n/g, ' | ');
};
const look = async (what) => {
  await app.evaluate(({ app }) => void app.getAppMetrics());
  await new Promise((r) => setTimeout(r, 6000));
  const m = await app.evaluate(({ app }) =>
    app.getAppMetrics().map((p) => `${p.type}${p.name ? '/' + p.name : ''} ${p.cpu.percentCPUUsage.toFixed(1)}%`),
  );
  const main = await app.evaluate(async () => {
    let worst = 0,
      t = Date.now();
    for (let i = 0; i < 40; i++) {
      await new Promise((r) => setTimeout(r, 25));
      worst = Math.max(worst, Date.now() - t - 25);
      t = Date.now();
    }
    return worst;
  });
  const win = await page.evaluate(async () => {
    let worst = 0,
      t = performance.now(),
      n = 0;
    const end = t + 2000;
    while (performance.now() < end) {
      await new Promise((r) => requestAnimationFrame(r));
      worst = Math.max(worst, performance.now() - t);
      t = performance.now();
      n++;
    }
    return { framesPerSecond: n / 2, worst: Math.round(worst) };
  });
  say(
    what,
    '\n   use:',
    m.join(', '),
    '\n   main process held up for',
    main,
    'ms, window:',
    JSON.stringify(win),
    '\n   all:',
    top(),
  );
};
await look('just started');
await look('still idle');
await page.evaluate((l) => window.__rw.importFiles(l), [TEST + 'm/camA.mp4']);
say('importing');
await jobsDone(page, 120000).catch(async () =>
  say(
    'still busy:',
    await page.evaluate(() =>
      JSON.stringify(window.__rw.store.getState().jobs.map((j) => [j.kind, j.label, j.state, j.progress])),
    ),
  ),
);
await look('one clip in');
await app.close2();
process.exit(0);
