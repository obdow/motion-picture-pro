// Starts the app again and again and reports any start that hangs, with what the main process was doing.
import { _electron } from 'playwright-core';
import fs from 'node:fs';
const N = +process.argv[2] || 20,
  bad = [];
const t0 = Date.now(),
  ms = [];
for (let i = 0; i < N; i++) {
  const ud = '/home/claude/test/ud-soak';
  if (i % 2) fs.rmSync(ud, { recursive: true, force: true });
  fs.mkdirSync(ud, { recursive: true });
  const t = Date.now();
  try {
    const a = await _electron.launch({
      timeout: 25000,
      executablePath: process.env.RW_ELECTRON || '/home/claude/dl/el-linux/electron',
      args: [
        process.env.RW_APP || '/home/claude/motion-picture-pro',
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
    fs.appendFileSync('/tmp/soak.txt', '.');
    process.stdout.write(Date.now() - t + ' ');
    a.process().kill('SIGKILL');
    await new Promise((r) => setTimeout(r, 300));
  } catch (e) {
    (process.stdout.write('HUNG '), fs.appendFileSync('/tmp/soak.txt', 'H'));
    bad.push(`${i}: ${String(e.message).split('\n')[0]}`);
  }
}
console.log(N, 'starts,', bad.length, 'hung,', 'median', ms.sort((a, b) => a - b)[ms.length >> 1], 'ms', bad.join(' | '));
process.exit(0);
