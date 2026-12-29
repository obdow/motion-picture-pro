// Opens the real app and works through it.  npm run test:e2e              the everyday suites
//                                           npm run test:e2e -- masks export   only these
// One suite at a time: two copies of the app on a small machine slow each other down until tests time out.
import fs from 'node:fs';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { ROOT, TEST } from './env.mjs';
const all = [
    'session',
    'render',
    'export',
    'advanced',
    'crash',
    'extras',
    'smart',
    'vision',
    'masks',
    'perf',
    'formats',
    'guide',
    'upgrade',
  ],
  want = process.argv.slice(2),
  only = Number(process.env.MINUTES) || 12,
  linux = process.platform === 'linux' && !process.env.DISPLAY,
  logs = TEST + 'logs/';
if (!fs.existsSync(path.join(ROOT, 'dist-electron/main.js')) && !process.env.RW_ELECTRON)
  throw new Error('Run npm run build first');
if (!fs.existsSync(TEST + 'm/camA.mp4'))
  throw new Error('No test media yet. Run: node build/get-assets.mjs media   (or python tests/media/make.py)');
fs.mkdirSync(logs, { recursive: true });
const bad = [];
for (const s of want.length ? want : all) {
  const [name, ...args] = s.split(':'),
    file = logs + name + '.txt',
    out = fs.openSync(file, 'w'),
    t = Date.now(),
    cmd = [process.execPath, path.join(ROOT, 'tests/e2e', name + '.mjs'), ...args],
    [bin, ...rest] = linux ? ['xvfb-run', '-a', '-s', `-screen 0 ${process.env.SCREEN || '1700x1020'}x24`, ...cmd] : cmd;
  const code = await new Promise((done) => {
    const p = spawn(bin, rest, { cwd: ROOT, stdio: ['ignore', 'pipe', 'pipe'], detached: process.platform !== 'win32' });
    // On GitHub the output is shown as it happens, because a stuck machine may never get to upload its files.
    for (const o of [p.stdout, p.stderr])
      o.on('data', (d) => {
        fs.writeSync(out, d);
        if (process.env.CI) process.stdout.write(d);
      });
    const stop = () => {
      try {
        process.platform === 'win32'
          ? spawnSync('taskkill', ['/pid', String(p.pid), '/t', '/f'])
          : process.kill(-p.pid, 'SIGKILL');
      } catch {
        /* already gone */
      }
    };
    const timer = setTimeout(() => (stop(), done('ran out of time')), only * 60000);
    p.on('close', (c) => (clearTimeout(timer), stop(), done(c)));
    p.on('error', (e) => (clearTimeout(timer), done(e.message)));
  });
  // On GitHub, close copies that a test for crashes left behind. They would keep files locked for the next suite.
  if (process.env.CI && process.platform === 'win32') spawnSync('taskkill', ['/im', 'Motion Picture Pro.exe', '/f']);
  fs.closeSync(out);
  const text = fs.readFileSync(file, 'utf8'),
    fails = text.split('\n').filter((l) => /^FAIL|FAILED|Error:/.test(l)),
    good = (text.match(/^ok /gm) || []).length;
  // Some suites print measurements rather than checks, so an unexpected exit or a failed check is what counts.
  const failed = code !== 0 || fails.length;
  if (failed) bad.push(name);
  console.log(`${failed ? 'FAIL' : 'ok  '} ${name.padEnd(9)} ${good} checks, ${Math.round((Date.now() - t) / 1000)} s`);
  if (failed) console.log(...(code !== 0 ? ['  ended with:', code] : []), '\n' + (fails.join('\n') || text.slice(-1500)));
}
console.log(bad.length ? `\n${bad.length} failed: ${bad.join(', ')}. Full output: ${logs}` : '\nAll passed');
process.exit(bad.length ? 1 : 0);
