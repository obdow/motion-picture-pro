// Wraps release/win-unpacked in a per-user installer. Works on Windows, Linux and macOS.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync as run } from 'node:child_process';
const root = path.resolve(import.meta.dirname, '..'),
  src = path.join(root, 'release/win-unpacked'),
  { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')),
  out = path.join(root, `release/Motion-Picture-Pro-Setup-${version}.exe`),
  list = path.join(root, 'release/uninstall-files.nsh');
if (!fs.existsSync(path.join(src, 'Motion Picture Pro.exe'))) throw new Error('Run electron-builder first');
const files = [],
  dirs = [];
const walk = (d) => {
  for (const e of fs.readdirSync(path.join(src, d), { withFileTypes: true })) {
    const p = d ? d + '\\' + e.name : e.name;
    e.isDirectory() ? (walk(p.split('\\').join('/')), dirs.push(p)) : files.push(p.split('/').join('\\'));
  }
};
walk('');
const q = (s) => s.split('/').join('\\').replace(/\$/g, '$$$$');
fs.writeFileSync(
  list,
  [...files.map((f) => `Delete "$INSTDIR\\${q(f)}"`), ...dirs.map((d) => `RMDir "$INSTDIR\\${q(d)}"`)].join('\n') + '\n',
);
let nsis = process.env.MAKENSIS;
const env = { ...process.env };
if (!nsis) {
  const d = path.join(root, 'vendor/nsis');
  if (!fs.existsSync(path.join(d, 'Include'))) {
    fs.mkdirSync(d, { recursive: true });
    const z = path.join(d, 'nsis.7z');
    run('curl', [
      '-fsSL',
      '-o',
      z,
      'https://github.com/electron-userland/electron-builder-binaries/releases/download/nsis-3.0.4.1/nsis-3.0.4.1.7z',
    ]);
    run(
      process.platform === 'win32' ? 'tar' : process.env.SEVENZIP || '7z',
      process.platform === 'win32' ? ['-xf', z, '-C', d] : ['x', '-y', `-o${d}`, z],
    );
  }
  env.NSISDIR = d;
  nsis = path.join(
    d,
    process.platform === 'win32' ? 'Bin/makensis.exe' : process.platform === 'darwin' ? 'mac/makensis' : 'linux/makensis',
  );
  if (process.platform !== 'win32') fs.chmodSync(nsis, 0o755);
}
run(
  nsis,
  [
    '-V2',
    `-DVERSION=${version}`,
    `-DROOT=${root}`,
    `-DFILES=${path.join(src, '*')}`,
    `-DOUT=${out}`,
    `-DLIST=${list}`,
    path.join(root, 'build/installer.nsi'),
  ],
  { env, stdio: 'inherit' },
);
console.log(out, (fs.statSync(out).size / 1e6).toFixed(0) + ' MB');
