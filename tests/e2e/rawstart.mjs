// Starts the packaged app without any test tool attached. A start counts when the editor page answers over the debugging port.
import { TEST } from '../env.mjs';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
const N = +process.argv[2] || 30,
  ms = [];
let hung = 0;
const load = process.argv[3] === 'busy' ? [1, 2, 3].map(() => spawn('sh', ['-c', 'while :; do :; done'])) : [];
for (let i = 0; i < N; i++) {
  const ud = TEST + 'ud-raw',
    port = 9300 + i;
  if (i % 2) fs.rmSync(ud, { recursive: true, force: true });
  fs.mkdirSync(ud, { recursive: true });
  const t = Date.now(),
    p = spawn(
      process.env.RW_ELECTRON,
      [
        process.env.RW_APP,
        '--no-sandbox',
        '--use-gl=angle',
        '--use-angle=swiftshader',
        '--enable-unsafe-swiftshader',
        '--ignore-gpu-blocklist',
        `--remote-debugging-port=${port}`,
      ],
      { env: { ...process.env, RW_TEST: '1', RW_USERDATA: ud }, stdio: 'ignore', detached: true },
    );
  let ok = false;
  while (Date.now() - t < 40000 && !ok) {
    await new Promise((r) => setTimeout(r, 150));
    try {
      const l = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      ok = l.some((x) => x.type === 'page' && /index\.html/.test(x.url) && x.title && !/index\.html/.test(x.title));
    } catch {
      /* not up yet */
    }
  }
  if (ok) ms.push(Date.now() - t);
  else hung++;
  process.stdout.write(ok ? '.' : 'H');
  try {
    process.kill(-p.pid, 'SIGKILL');
  } catch {
    /* gone */
  }
  await new Promise((r) => setTimeout(r, 200));
}
load.forEach((l) => l.kill('SIGKILL'));
console.log(`\n${N} starts, ${hung} hung, median ${ms.sort((a, b) => a - b)[ms.length >> 1]} ms, slowest ${ms.at(-1)} ms`);
process.exit(0);
