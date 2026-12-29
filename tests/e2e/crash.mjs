// Crashes the app the way a user would see it, and starts it again at once.
// The app runs without test mode and without the test tool's start-up tricks, so the check for a second copy is on,
// as in the installed app. crash:6 does six rounds.
import { APP, TEST, ROOT, electron } from '../env.mjs';
import { M } from './harness.mjs';
import { chromium } from 'playwright-core';
import { spawn, execFileSync as X } from 'node:child_process';
import fs from 'node:fs';
const N = +process.argv[2] || 4,
  ud = TEST + 'ud-crash',
  win = process.platform === 'win32',
  { version } = JSON.parse(fs.readFileSync(ROOT + '/package.json', 'utf8')),
  env = { ...process.env, RW_USERDATA: ud };
delete env.RW_TEST;
let fail = 0,
  port = 9400;
const ok = (n, c, x = '') => {
  if (!c) fail++;
  console.log((c ? 'ok   ' : 'FAIL ') + n, typeof x === 'string' ? x : JSON.stringify(x));
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Every running process as [id, parent, name]. Processes that ended but were not cleaned up yet don't count. */
const processes = () =>
  win
    ? JSON.parse(
        X('powershell', [
          '-NoProfile',
          '-Command',
          'Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name | ConvertTo-Json -Compress',
        ]).toString(),
      ).map((p) => [p.ProcessId, p.ParentProcessId, p.Name])
    : X('ps', ['-eo', 'pid=,ppid=,stat=,comm='])
        .toString()
        .trim()
        .split('\n')
        .map((l) => l.trim().split(/\s+/))
        .filter((p) => !p[2].startsWith('Z'))
        .map((p) => [+p[0], +p[1], p.slice(3).join(' ')]);
const family = (pid) => {
  const all = processes(),
    out = all.filter((p) => p[0] === pid);
  for (const p of out) out.push(...all.filter((q) => q[1] === p[0] && !out.includes(q)));
  return out;
};
const left = (before) => {
  const now = processes();
  return before.filter((p) => now.some((q) => q[0] === p[0] && q[2] === p[2]));
};
async function start() {
  const t = Date.now(),
    p = spawn(
      electron(),
      [
        ...(APP ? [APP] : []),
        ...(win ? [] : ['--no-sandbox', '--use-gl=angle', '--use-angle=swiftshader']),
        '--enable-unsafe-swiftshader',
        '--ignore-gpu-blocklist',
        `--remote-debugging-port=${++port}`,
      ],
      { env, stdio: 'ignore' },
    );
  let gone = null;
  p.on('exit', (c) => (gone = c ?? 'killed'));
  while (Date.now() - t < 60000 && gone === null) {
    await sleep(100);
    try {
      // Attach only once the editor has loaded: earlier, the test tool can miss the page and wait for it forever.
      const l = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      if (!l.some((x) => /index\.html/.test(x.url) && x.title && !/index\.html/.test(x.title))) continue;
      const b = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 5000 }),
        page = b
          .contexts()
          .flatMap((c) => c.pages())
          .find((x) => /index\.html/.test(x.url()));
      if (page) {
        await page.waitForFunction(() => window.__rw?.views.program, null, { timeout: 30000 });
        return { p, page, ms: Date.now() - t };
      }
      await b.close();
    } catch {
      /* not up yet */
    }
  }
  p.kill('SIGKILL');
  return { error: gone === null ? 'no window after 60 seconds' : `closed by itself, code ${gone}` };
}
fs.rmSync(ud, { recursive: true, force: true, maxRetries: 20, retryDelay: 300 });
fs.mkdirSync(ud, { recursive: true });
fs.writeFileSync(ud + '/settings.json', JSON.stringify({ seen: version, bounds: { x: 0, y: 0, width: 1600, height: 900 } }));
let a = await start();
ok('starts', !a.error, a.error || `${a.ms} ms`);
for (let i = 1; i <= N && !a.error; i++) {
  const busy = i % 2 === 0;
  await a.page.evaluate(
    async ([name, busy, file]) => {
      const r = window.__rw;
      r.setUI({ dialog: null });
      await window.rw.call('auto:save', r.proj().id, name, JSON.stringify(r.proj()));
      // Something slow for FFmpeg, so that the crash also happens in the middle of work.
      if (busy)
        void window.rw
          .call('media:job', {
            id: 'busy' + Date.now(),
            kind: 'stabilize',
            file,
            duration: 10,
            opts: { smoothing: 10, zoom: false },
          })
          .catch(() => 0);
    },
    ['Crash ' + i, busy, M + 'film24.mov'],
  );
  await sleep(2500);
  const before = family(a.p.pid);
  a.p.kill('SIGKILL');
  a = await start();
  const what = `round ${i}${busy ? ', while FFmpeg works' : ''}: `;
  ok(what + 'starts again right after a crash', !a.error, a.error || `${a.ms} ms`);
  // FFmpeg may finish the step it was on, but nothing may stay for good.
  const t = Date.now();
  let l = left(before);
  const first = l.map((p) => p[2]).join(', ');
  while (l.length && Date.now() - t < 60000) {
    await sleep(1000);
    l = left(before);
  }
  ok(
    what + 'the crashed copy goes away completely',
    before.length > 2 && !l.length,
    `${before.length} processes: ${before.map((p) => p[2]).join(', ')}. ` +
      (l.length
        ? `Still there: ${l.map((p) => p[2]).join(', ')}`
        : first
          ? `Left at first: ${first}. Gone after ${Math.round((Date.now() - t) / 1000)} s`
          : 'All gone at once'),
  );
  if (a.error) break;
  const d = a.page.locator('.dlg', { hasText: 'Recover your last session' });
  ok(
    what + 'offers the autosave',
    await d.waitFor({ timeout: 15000 }).then(
      async () => (await d.innerText()).includes('Crash ' + i),
      () => false,
    ),
  );
}
a.p?.kill('SIGKILL');
console.log(fail ? fail + ' FAILED' : 'ALL PASSED');
process.exit(0);
