// Starts the app again and again and reports any start that hangs, with what the main process was doing.
import { APP, TEST, electron } from '../env.mjs';
import { _electron } from 'playwright-core';
import fs from 'node:fs';
const N = +process.argv[2] || 20,
  bad = [];
const t0 = Date.now(),
  ms = [];
for (let i = 0; i < N; i++) {
  const ud = TEST + 'ud-soak';
  if (i % 2) fs.rmSync(ud, { recursive: true, force: true });
  fs.mkdirSync(ud, { recursive: true });
  const t = Date.now();
  try {
    const a = await _electron.launch({
      timeout: 25000,
      executablePath: electron(),
      args: [
        APP,
        '--no-sandbox',
        '--use-gl=angle',
        '--use-angle=swiftshader',
        '--enable-unsafe-swiftshader',
        '--ignore-gpu-blocklist',
      ],
      env: { ...process.env, RW_TEST: '1', RW_USERDATA: ud, NODE_OPTIONS: '' },
    });
    const p = await a.firstWindow();
    await p.waitForFunction(() => window.__rw && window.__rw.views.program, null, { timeout: 25000 });
    ms.push(Date.now() - t);
    fs.appendFileSync(TEST + 'out/soak.txt', '.');
    process.stdout.write(Date.now() - t + ' ');
    // Not a.process(): on Windows that is the cmd.exe the test tool starts the app with.
    process.kill(await a.evaluate(() => process.pid), 'SIGKILL');
    await new Promise((r) => setTimeout(r, 300));
  } catch (e) {
    (process.stdout.write('HUNG '), fs.appendFileSync(TEST + 'out/soak.txt', 'H'));
    bad.push(`${i}: ${String(e.message).split('\n')[0]}`);
  }
}
console.log(N, 'starts,', bad.length, 'hung,', 'median', ms.sort((a, b) => a - b)[ms.length >> 1], 'ms', bad.join(' | '));
process.exit(0);
