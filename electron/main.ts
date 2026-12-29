import {
  app,
  BrowserWindow,
  dialog,
  ipcMain,
  protocol,
  shell,
  session,
  utilityProcess,
  MessagePortMain,
  UtilityProcess,
  net,
  screen,
  powerSaveBlocker,
  Menu,
  desktopCapturer,
  globalShortcut,
} from 'electron';
import path from 'node:path';
import fs from 'node:fs';
import fsp from 'node:fs/promises';
import os from 'node:os';
import { capture, detectEncoders, FFMPEG, killAll, probe, run, low } from './ffmpeg';
import { cacheKey, cancelJob, JobSpec, startJob } from './jobs';
import * as Perf from './perf';
import { MODELS, modelDir, downloadModel } from './models';

import { createHash } from 'node:crypto';
const TEST = !!process.env.RW_TEST;
// Microsoft's AI engine sends usage reports unless this is set before its process starts. The app promises that nothing is sent.
process.env.ORT_DISABLE_TELEMETRY = '1';
if (process.env.RW_USERDATA) app.setPath('userData', process.env.RW_USERDATA);
// This app was called Reelwright up to version 1.1. Bring its settings along the first time the new name starts.
(() => {
  const to = app.getPath('userData'),
    from = process.env.RW_USERDATA_OLD || path.join(app.getPath('appData'), 'Reelwright');
  try {
    if (
      (TEST && !process.env.RW_USERDATA_OLD) ||
      fs.existsSync(path.join(to, 'settings.json')) ||
      !fs.existsSync(path.join(from, 'settings.json'))
    )
      return;
    fs.mkdirSync(to, { recursive: true });
    for (const n of ['autosave', 'templates.json', 'Local Storage'])
      if (fs.existsSync(path.join(from, n))) fs.cpSync(path.join(from, n), path.join(to, n), { recursive: true });
    try {
      if (fs.existsSync(path.join(from, 'models')) && !fs.existsSync(path.join(to, 'models')))
        fs.renameSync(path.join(from, 'models'), path.join(to, 'models'));
    } catch {
      /* they can be downloaded again */
    }
    // Projects point at files in the old cache, so it stays where it is.
    const s = JSON.parse(fs.readFileSync(path.join(from, 'settings.json'), 'utf8')),
      oj = path.join(to, 'autosave/open.json');
    s.cacheDir ||= path.join(from, 'media-cache');
    if (fs.existsSync(oj)) {
      const o = JSON.parse(fs.readFileSync(oj, 'utf8'));
      o.f = path.join(to, 'autosave', path.basename(o.f));
      fs.writeFileSync(oj, JSON.stringify(o));
    }
    fs.writeFileSync(path.join(to, 'settings.json'), JSON.stringify(s));
  } catch (e) {
    console.error('Could not bring over earlier settings:', e);
  }
})();
app.commandLine.appendSwitch('enable-features', 'PlatformHEVCDecoderSupport');
app.commandLine.appendSwitch('disable-component-update');
app.commandLine.appendSwitch('disable-background-timer-throttling');
app.commandLine.appendSwitch('disable-renderer-backgrounding');
app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');
if (!TEST && !app.requestSingleInstanceLock()) app.quit();
protocol.registerSchemesAsPrivileged([
  { scheme: 'rw', privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true, corsEnabled: true } },
]);

let win: BrowserWindow | null = null,
  mayClose = false;
const exporters = new Map<string, BrowserWindow>();
const dist = path.join(__dirname, '../dist');
const userData = () => app.getPath('userData');
const settingsFile = () => path.join(userData(), 'settings.json');
let settings: any = {};
const loadSettings = () => {
  try {
    settings = JSON.parse(fs.readFileSync(settingsFile(), 'utf8'));
  } catch {
    settings = {};
  }
};
const cacheDir = () => {
  const d = settings.cacheDir || path.join(userData(), 'media-cache');
  fs.mkdirSync(d, { recursive: true });
  return d;
};
const MIME: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.json': 'application/json',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.ttf': 'font/ttf',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.gif': 'image/gif',
  '.bmp': 'image/bmp',
  '.wasm': 'application/wasm',
};

// Small pool of open handles: the decoder makes many short reads from the same files.
const fds = new Map<string, { h: Promise<fsp.FileHandle>; size: Promise<number>; used: number }>();
function handle(f: string) {
  let e = fds.get(f);
  if (!e) {
    const h = fsp.open(f, 'r');
    e = { h, size: h.then(async (x) => (await x.stat()).size), used: 0 };
    h.catch(() => fds.delete(f));
    fds.set(f, e);
  }
  e.used = Date.now();
  return e;
}
setInterval(() => {
  const t = Date.now();
  for (const [k, e] of fds)
    if (t - e.used > 20000) {
      fds.delete(k);
      e.h.then((h) => h.close()).catch(() => 0);
    }
}, 10000).unref();

async function serve(req: Request): Promise<Response> {
  const u = new URL(req.url),
    base = { 'Cross-Origin-Resource-Policy': 'cross-origin', 'Access-Control-Allow-Origin': '*' };
  try {
    if (u.host === 'app') {
      let p = decodeURIComponent(u.pathname);
      if (p === '/') p = '/index.html';
      const f = path.normalize(path.join(dist, p));
      if (!f.startsWith(dist)) return new Response('', { status: 403 });
      return new Response(new Uint8Array(await fsp.readFile(f)), {
        headers: {
          ...base,
          'Content-Type': MIME[path.extname(f).toLowerCase()] || 'application/octet-stream',
          'Cross-Origin-Opener-Policy': 'same-origin',
          'Cross-Origin-Embedder-Policy': 'require-corp',
        },
      });
    }
    if (u.host === 'file') {
      const f = u.searchParams.get('p')!,
        e = handle(f),
        h = await e.h,
        size = await e.size,
        r = /bytes=(\d+)-(\d*)/.exec(req.headers.get('range') || '');
      const a = r ? +r[1] : 0,
        b = Math.min(size, r && r[2] ? +r[2] + 1 : size),
        n = Math.max(0, b - a);
      if (n > 256 * 1024 * 1024) return new Response('Range too large', { status: 413 });
      const buf = Buffer.allocUnsafeSlow(n);
      let o = 0;
      while (o < n) {
        const { bytesRead } = await h.read(buf, o, n - o, a + o);
        if (!bytesRead) break;
        o += bytesRead;
      }
      return new Response(buf.subarray(0, o), {
        status: r ? 206 : 200,
        headers: {
          ...base,
          'Content-Type': MIME[path.extname(f).toLowerCase()] || 'application/octet-stream',
          'Content-Length': String(o),
          'Accept-Ranges': 'bytes',
          'X-Size': String(size),
          'Access-Control-Expose-Headers': 'X-Size',
          ...(r ? { 'Content-Range': `bytes ${a}-${a + o - 1}/${size}` } : {}),
        },
      });
    }
  } catch (e: any) {
    return new Response(String(e.message), { status: 404 });
  }
  return new Response('', { status: 404 });
}

const webPreferences = () => ({
  preload: path.join(__dirname, 'preload.js'),
  contextIsolation: true,
  nodeIntegration: false,
  sandbox: false,
  backgroundThrottling: false,
  spellcheck: false,
});
function guard(w: BrowserWindow) {
  w.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https:/.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  w.webContents.on('will-navigate', (e) => e.preventDefault());
}
function createWindow() {
  const b = settings.bounds,
    area = screen.getPrimaryDisplay().workArea;
  win = new BrowserWindow({
    width: b?.width || Math.min(1680, area.width),
    height: b?.height || Math.min(1000, area.height),
    x: b?.x,
    y: b?.y,
    minWidth: 1080,
    minHeight: 640,
    show: false,
    backgroundColor: '#232323',
    title: 'Motion Picture Pro',
    icon: path.join(__dirname, '../build/icon.png'),
    titleBarStyle: 'hidden',
    ...(process.platform === 'win32' ? { titleBarOverlay: { color: '#1b1b1b', symbolColor: '#cfcfcf', height: 34 } } : {}),
    webPreferences: webPreferences(),
  });
  guard(win);
  if (b?.max || (!b && !TEST)) win.maximize();
  win.once('ready-to-show', () => win!.show());
  win.loadURL('rw://app/index.html');
  win.on('close', (e) => {
    if (!mayClose && !win!.webContents.isCrashed()) {
      e.preventDefault();
      win!.webContents.send('close-request');
      return;
    }
    settings.bounds = { ...win!.getNormalBounds(), max: win!.isMaximized() };
    saveSettings();
  });
  win.on('closed', () => {
    win = null;
    exporters.forEach((w) => w.destroy());
    app.quit();
  });
  win.webContents.on('render-process-gone', (_e, d) => {
    if (d.reason === 'clean-exit') return;
    const r = dialog.showMessageBoxSync({
      type: 'error',
      message: 'The editor stopped unexpectedly.',
      detail: 'Your last autosave is safe. Reload to recover it.',
      buttons: ['Reload', 'Quit'],
    });
    if (r === 0) win?.reload();
    else {
      mayClose = true;
      app.quit();
    }
  });
}
const saveSettings = () => {
  try {
    fs.writeFileSync(settingsFile(), JSON.stringify(settings, null, 1));
  } catch {
    /* disk full or read-only */
  }
};
const toMain = (ch: string, d: any) => {
  if (win && !win.isDestroyed()) win.webContents.send(ch, d);
};

app.on('second-instance', (_e, argv) => {
  if (win) {
    if (win.isMinimized()) win.restore();
    win.focus();
    const f = argv.find((a) => /\.(mppro|rwproj)$/i.test(a));
    if (f) toMain('open-project', f);
  }
});
app.on('window-all-closed', () => app.quit());
app.on('before-quit', () => {
  killAll();
  asr?.kill();
  vis?.kill();
  globalShortcut.unregisterAll();
});
app.whenReady().then(() => {
  Menu.setApplicationMenu(null);
  loadSettings();
  session.defaultSession.setSpellCheckerEnabled(false);
  if (process.platform !== 'darwin') session.defaultSession.setSpellCheckerLanguages([]);
  protocol.handle('rw', serve);
  const allow = (p: string) => ['media', 'display-capture', 'local-fonts', 'clipboard-sanitized-write', 'fullscreen'].includes(p);
  session.defaultSession.setPermissionRequestHandler((_w, p, cb) => cb(allow(p)));
  session.defaultSession.setPermissionCheckHandler((_w, p) => allow(p));
  session.defaultSession.setSpellCheckerEnabled(false);
  session.defaultSession.setDisplayMediaRequestHandler(async (_r, cb) => {
    const l = await desktopCapturer.getSources({ types: ['screen', 'window'], thumbnailSize: { width: 0, height: 0 } }),
      s = l.find((x) => x.id === recPick.id) || l[0];
    cb(s ? { video: s, ...(recPick.audio && process.platform === 'win32' ? { audio: 'loopback' as const } : {}) } : {});
  });
  // The test tool can get stuck if it attaches while the window is being made, so tests say when they are ready for it.
  if (TEST && process.env.RW_HOLD) (globalThis as any).__rwOpen = createWindow;
  else createWindow();
});

// ---- IPC -------------------------------------------------------------------
const H = (ch: string, fn: (...a: any[]) => any) =>
  ipcMain.handle(ch, async (_e, ...a) => {
    try {
      return { ok: await fn(...a) };
    } catch (e: any) {
      return { err: String(e?.message || e) };
    }
  });
H('settings:get', () => settings);
H('settings:set', (s: any) => {
  Object.assign(settings, s);
  saveSettings();
});
let help: BrowserWindow | null = null;
H('help:open', (page: string) => {
  const u = `rw://app/help/index.html#${String(page || 'home').replace(/[^a-z0-9-]/gi, '')}`;
  if (help && !help.isDestroyed()) {
    void help.loadURL(u);
    help.show();
    help.focus();
    return;
  }
  help = new BrowserWindow({
    width: 1180,
    height: 860,
    minWidth: 420,
    minHeight: 400,
    title: 'Motion Picture Pro guide',
    backgroundColor: '#ffffff',
    autoHideMenuBar: true,
    icon: path.join(__dirname, '../build/icon.png'),
    webPreferences: { contextIsolation: true, nodeIntegration: false, sandbox: true, spellcheck: false },
  });
  guard(help);
  help.on('closed', () => {
    help = null;
  });
  win?.once('closed', () => help?.destroy());
  void help.loadURL(u);
});
H('sys:info', () => ({
  platform: process.platform,
  version: app.getVersion(),
  cpus: os.cpus().length,
  mem: os.totalmem(),
  cache: cacheDir(),
  ffmpeg: FFMPEG(),
  videos: app.getPath('videos'),
  documents: app.getPath('documents'),
  argv: process.argv.find((a) => /\.(mppro|rwproj)$/i.test(a)) || null,
  test: TEST,
}));
let enc: Promise<Record<string, boolean>> | null = null;
H('sys:encoders', () => (enc ??= detectEncoders()));
H('dlg:open', async (o: any) => {
  const r = await dialog.showOpenDialog(win!, o);
  return r.canceled ? [] : r.filePaths;
});
H('dlg:save', async (o: any) => {
  const r = await dialog.showSaveDialog(win!, o);
  return r.canceled ? null : r.filePath;
});
H('fs:read', (f: string) => fsp.readFile(f, 'utf8'));
H('fs:write', async (f: string, d: string | Uint8Array) => {
  const t = f + '.tmp';
  await fsp.writeFile(t, d);
  await fsp.rename(t, f);
});
H('fs:exists', (l: string[]) => l.map((f) => fs.existsSync(f)));
H('fs:show', (f: string) => shell.showItemInFolder(f));
H('fs:open', (f: string) => shell.openPath(f));
H('fs:expand', async (l: string[]) => {
  const out: string[] = [];
  const walk = async (p: string, d: number) => {
    const s = await fsp.stat(p);
    if (s.isDirectory()) {
      if (d < 6)
        for (const n of (await fsp.readdir(p)).sort()) if (n[0] !== '.') await walk(path.join(p, n), d + 1).catch(() => 0);
    } else out.push(p);
  };
  for (const p of l) await walk(p, 0).catch(() => 0);
  return out.slice(0, 5000);
});
H('fs:find', async (root: string, names: string[]) => {
  const want = new Set(names.map((n) => n.toLowerCase())),
    out: Record<string, string> = {};
  let n = 0;
  const walk = async (p: string, d: number) => {
    if (d > 8 || n > 200000) return;
    for (const e of await fsp.readdir(p, { withFileTypes: true }).catch(() => [])) {
      n++;
      const f = path.join(p, e.name);
      if (e.isDirectory()) await walk(f, d + 1);
      else if (want.has(e.name.toLowerCase()) && !out[e.name.toLowerCase()]) out[e.name.toLowerCase()] = f;
    }
  };
  await walk(root, 0);
  return out;
});
H('fs:tmp', (ext: string) => path.join(cacheDir(), `tmp_${Date.now()}_${Math.random().toString(36).slice(2, 7)}${ext}`));
H('fs:rm', async (f: string) => {
  if (path.dirname(path.resolve(f)) === path.resolve(cacheDir()) && path.basename(f).startsWith('tmp_'))
    await fsp.rm(f, { force: true });
});
H('fs:finish', async (tmp: string, out: string | null) => {
  if (!/\.partial\.\w+$/.test(tmp)) throw new Error('Bad file');
  if (out) {
    await fsp.rm(out, { force: true });
    await fsp.rename(tmp, out);
    return (await fsp.stat(out)).size;
  }
  await fsp.rm(tmp, { force: true }).catch(() => 0);
});
H('fs:mkdir', (d: string) => {
  fs.mkdirSync(d, { recursive: true });
});
const append = new Map<string, fs.WriteStream>();
H(
  'fs:append',
  (f: string, d: Uint8Array | null) =>
    new Promise<void>((res, rej) => {
      let s = append.get(f);
      if (!s) {
        s = fs.createWriteStream(f);
        append.set(f, s);
      }
      if (d) s.write(Buffer.from(d.buffer, d.byteOffset, d.byteLength), (e) => (e ? rej(e) : res()));
      else {
        append.delete(f);
        s.end(() => res());
      }
    }),
);
H('media:probe', probe);
H('media:job', async (j: Omit<JobSpec, 'key'>) => startJob({ ...j, key: cacheKey(j.file) }, cacheDir(), (e) => toMain('job', e)));
H('media:cancel', cancelJob);
H('media:still', async (f: string, t: number, h: number, fmt: 'png' | 'jpg') => {
  const r = await capture(
    FFMPEG(),
    [
      '-hide_banner',
      '-nostdin',
      '-v',
      'error',
      ...(t > 0 ? ['-ss', String(t)] : []),
      '-i',
      f,
      '-map',
      '0:v:0',
      '-frames:v',
      '1',
      ...(h ? ['-vf', `scale=-2:${h}`] : []),
      '-f',
      'image2pipe',
      '-c:v',
      fmt === 'png' ? 'png' : 'mjpeg',
      'pipe:1',
    ],
    30000,
  );
  if (r.code || !r.out.length) throw new Error(r.err || 'No frame');
  return new Uint8Array(r.out);
});
H('cache:info', async () => {
  let n = 0,
    c = 0;
  for (const f of await fsp.readdir(cacheDir())) {
    const s = await fsp.stat(path.join(cacheDir(), f)).catch(() => null);
    if (s?.isFile()) {
      n += s.size;
      c++;
    }
  }
  return { dir: cacheDir(), bytes: n, files: c };
});
H('cache:clear', async () => {
  for (const [k, e] of fds) {
    fds.delete(k);
    e.h.then((h) => h.close()).catch(() => 0);
  }
  for (const f of await fsp.readdir(cacheDir()))
    if (/\.(pcm|pk|mp4|mov|part|trf|wav|json)$/.test(f)) await fsp.rm(path.join(cacheDir(), f), { force: true }).catch(() => 0);
});
H('cache:set', async () => {
  const r = await dialog.showOpenDialog(win!, {
    properties: ['openDirectory', 'createDirectory'],
    title: 'Choose where to keep cached media',
  });
  if (r.canceled) return null;
  settings.cacheDir = path.join(r.filePaths[0], 'Motion Picture Pro Cache');
  saveSettings();
  return cacheDir();
});

const autoDir = () => {
  const d = path.join(userData(), 'autosave');
  fs.mkdirSync(d, { recursive: true });
  return d;
};
H('auto:save', async (id: string, name: string, data: string) => {
  const f = path.join(autoDir(), `${id}__${Date.now()}.mppro`);
  await fsp.writeFile(f, data);
  const mine = (await fsp.readdir(autoDir())).filter((x) => x.startsWith(id + '__')).sort();
  for (const x of mine.slice(0, -20)) await fsp.rm(path.join(autoDir(), x), { force: true });
  fs.writeFileSync(path.join(autoDir(), 'open.json'), JSON.stringify({ f, name, at: Date.now() }));
});
H('auto:list', async () => {
  const out = [];
  for (const f of (await fsp.readdir(autoDir())).filter((x) => /\.(mppro|rwproj)$/.test(x))) {
    const [id, t] = f.replace(/\.(mppro|rwproj)$/, '').split('__');
    out.push({ file: path.join(autoDir(), f), id, at: +t });
  }
  return out.sort((a, b) => b.at - a.at);
});
H('auto:crashed', () => {
  try {
    return JSON.parse(fs.readFileSync(path.join(autoDir(), 'open.json'), 'utf8'));
  } catch {
    return null;
  }
});
H('auto:clear', () => fs.rmSync(path.join(autoDir(), 'open.json'), { force: true }));
H('app:close', () => {
  mayClose = true;
  fs.rmSync(path.join(autoDir(), 'open.json'), { force: true });
  win?.close();
});
H('app:title', (t: string) => win?.setTitle(t));
H('app:fullscreen', () => win?.setFullScreen(!win.isFullScreen()));
H('app:external', (u: string) => {
  if (/^https:\/\//.test(u)) shell.openExternal(u);
});

// ---- raw frame streams (formats the browser engine cannot decode, and 10-bit) ----
ipcMain.on('frames', (e, s: any) => {
  const port = e.ports[0] as MessagePortMain;
  let credit = s.credit || 4,
    i = 0,
    dead = false;
  const fps = `${s.fps.num}/${s.fps.den}`,
    t0 = Math.max(0, s.start - (0.25 * s.fps.den) / s.fps.num);
  const p = run(FFMPEG(), [
    '-hide_banner',
    '-nostdin',
    '-v',
    'error',
    ...(s.hw && process.platform === 'win32' ? ['-hwaccel', 'auto'] : []),
    ...(t0 > 0 ? ['-ss', t0.toFixed(6)] : []),
    '-i',
    s.file,
    '-map',
    '0:v:0',
    '-an',
    '-sn',
    '-dn',
    '-vf',
    `fps=${fps}:start_time=0,scale=${s.w}:${s.h}:flags=${s.w < s.sw ? 'area' : 'bicubic'}:out_range=${s.range}:out_color_matrix=${s.matrix}:in_color_matrix=${s.matrix}`,
    '-f',
    'rawvideo',
    '-pix_fmt',
    s.pix,
    'pipe:1',
  ]);
  let cur = Buffer.allocUnsafeSlow(s.bytes),
    o = 0,
    err = '';
  const ready: Buffer[] = [];
  const pump = () => {
    while (credit > 0 && ready.length) {
      credit--;
      port.postMessage({ i: i++, d: ready.shift() });
    }
    if (ready.length > 1) p.stdout!.pause();
    else if (!dead) p.stdout!.resume();
  };
  p.stdout!.on('data', (b: Buffer) => {
    let k = 0;
    while (k < b.length) {
      const n = Math.min(b.length - k, s.bytes - o);
      b.copy(cur, o, k, k + n);
      o += n;
      k += n;
      if (o === s.bytes) {
        ready.push(cur);
        cur = Buffer.allocUnsafeSlow(s.bytes);
        o = 0;
      }
    }
    pump();
  });
  p.stderr!.on('data', (d) => {
    err = (err + d).slice(-1000);
  });
  let ended = false;
  const fin = () => {
    if (ready.length) setTimeout(fin, 10);
    else if (!dead) port.postMessage({ end: true, err });
  };
  p.on('close', () => {
    ended = true;
    fin();
  });
  p.on('error', (x) => port.postMessage({ end: true, err: String(x) }));
  const kill = () => {
    dead = true;
    ready.length = 0;
    if (!ended) p.kill('SIGKILL');
  };
  port.on('message', (m) => {
    if (m.data === 'close') {
      kill();
      port.close();
    } else {
      credit += m.data;
      pump();
    }
  });
  port.on('close', kill);
  port.start();
});
// ---- encoder: raw frames in, finished file out ----
ipcMain.on('encode', (e, s: { args: string[] }) => {
  const port = e.ports[0] as MessagePortMain,
    p = run(FFMPEG(), ['-hide_banner', '-y', '-v', 'error', ...s.args], 'pipe');
  low(p);
  let err = '',
    gone = false;
  p.stderr!.on('data', (d) => {
    err = (err + d).slice(-6000);
  });
  p.stdin!.on('error', () => 0);
  const fin = (code: number) => {
    if (gone) return;
    gone = true;
    port.postMessage({ done: true, code, err: err.trim() });
  };
  p.on('close', (c) => fin(c ?? -1));
  p.on('error', (x) => {
    err += x;
    fin(-1);
  });
  port.on('message', (m) => {
    const d = m.data;
    if (d === 'end') p.stdin!.end();
    else if (d === 'kill') {
      p.kill('SIGKILL');
    } else {
      const b = Buffer.from(d.buffer ?? d, d.byteOffset ?? 0, d.byteLength);
      p.stdin!.write(b, () => {
        if (!gone) port.postMessage({ ack: 1 });
      });
    }
  });
  port.start();
});
// ---- export runs in its own hidden window so editing stays responsive ----
// ---- recording ----
let recPick = { id: '', audio: false };
H('rec:sources', async () =>
  (
    await desktopCapturer.getSources({
      types: ['screen', 'window'],
      thumbnailSize: { width: 320, height: 180 },
      fetchWindowIcons: false,
    })
  )
    .filter((s) => !/^Motion Picture Pro/.test(s.name) || s.id.startsWith('screen'))
    .map((s) => ({
      id: s.id,
      name: s.name,
      screen: s.id.startsWith('screen'),
      thumb: s.thumbnail.isEmpty() ? '' : s.thumbnail.toDataURL(),
    })),
);
H('rec:pick', (p: any) => {
  recPick = p;
});
H('rec:begin', (hide: boolean) => {
  const ok = globalShortcut.register('CommandOrControl+Shift+F9', () => toMain('rec-stop', 0));
  if (hide) win?.minimize();
  return ok;
});
H('rec:end', () => {
  globalShortcut.unregister('CommandOrControl+Shift+F9');
  if (win?.isMinimized()) win.restore();
  win?.focus();
});
H('rec:dir', () => {
  const d = settings.recordDir || path.join(app.getPath('videos'), 'Motion Picture Pro recordings');
  fs.mkdirSync(d, { recursive: true });
  return d;
});
/** Recorder output has no index; rewrap it so it opens instantly and seeks properly. */
H('rec:wrap', async (raw: string, out: string) => {
  const r = await capture(
    FFMPEG(),
    [
      '-hide_banner',
      '-nostdin',
      '-y',
      '-v',
      'error',
      '-fflags',
      '+genpts',
      '-i',
      raw,
      '-map',
      '0',
      '-c',
      'copy',
      ...(/\.mp4$/.test(out) ? ['-movflags', '+faststart'] : []),
      out,
    ],
    600000,
  );
  if (r.code) throw new Error(r.err.trim() || 'The recording could not be finished');
  await fsp.rm(raw, { force: true });
  return out;
});
// ---- collect a project and its files ----
let stopCollect = false;
H('collect:stop', () => {
  stopCollect = true;
});
H('collect:run', async (o: { id: string; dir: string; files: { id: string; path: string }[] }) => {
  stopCollect = false;
  const media = path.join(o.dir, 'Media');
  await fsp.mkdir(media, { recursive: true });
  const map: Record<string, string> = {},
    used = new Map<string, string>();
  let total = 0,
    done = 0,
    last = 0;
  const sizes = new Map<string, number>();
  for (const f of o.files) {
    const s = (await fsp.stat(f.path)).size;
    sizes.set(f.path, s);
    if (!used.has(f.path)) {
      used.set(f.path, '');
      total += s;
    }
  }
  const free = await fsp
    .statfs(o.dir)
    .then((s) => s.bavail * s.bsize)
    .catch(() => Infinity);
  if (free < total * 1.01)
    throw new Error(`This needs ${(total / 1e9).toFixed(1)} GB, but the drive has ${(free / 1e9).toFixed(1)} GB free`);
  used.clear();
  const names = new Set<string>();
  for (const f of o.files) {
    let to = used.get(f.path);
    if (!to) {
      const e = path.extname(f.path),
        b = path.basename(f.path, e);
      let n = b + e,
        i = 2;
      while (names.has(n.toLowerCase())) n = `${b} (${i++})${e}`;
      names.add(n.toLowerCase());
      to = path.join(media, n);
      used.set(f.path, to);
      const same = await fsp
        .stat(to)
        .then((s) => s.size === sizes.get(f.path))
        .catch(() => false);
      if (same && path.resolve(to) !== path.resolve(f.path)) done += sizes.get(f.path)!;
      else if (path.resolve(to) !== path.resolve(f.path)) {
        const rs = fs.createReadStream(f.path, { highWaterMark: 1 << 20 }),
          ws = fs.createWriteStream(to + '.part');
        for await (const c of rs) {
          if (stopCollect) {
            ws.destroy();
            await fsp.rm(to + '.part', { force: true });
            throw new Error('Cancelled');
          }
          done += c.length;
          if (!ws.write(c)) await new Promise((r) => ws.once('drain', r));
          if (Date.now() - last > 200) {
            last = Date.now();
            toMain('job', { id: o.id, state: 'run', progress: done / Math.max(1, total) });
          }
        }
        await new Promise<void>((r, x) => {
          ws.on('error', x);
          ws.end(() => r());
        });
        if ((await fsp.stat(to + '.part')).size !== sizes.get(f.path)) throw new Error(`${n} was not copied completely`);
        await fsp.rename(to + '.part', to);
      }
    }
    map[f.id] = to;
  }
  return { map, bytes: total, count: used.size };
});
// ---- rendered previews ----
H('pv:list', async () => {
  const d = cacheDir(),
    out: string[] = [],
    old = Date.now() - 14 * 864e5;
  for (const f of await fsp.readdir(d))
    if (/^pv_\w+\.mp4$/.test(f)) {
      const s = await fsp.stat(path.join(d, f));
      if (s.mtimeMs < old) await fsp.rm(path.join(d, f), { force: true }).catch(() => 0);
      else out.push(f.slice(3, -4));
    }
  return { dir: d, list: out };
});
H('pv:clear', async () => {
  for (const f of await fsp.readdir(cacheDir()))
    if (/^pv_/.test(f)) {
      const p = path.join(cacheDir(), f),
        e = fds.get(p);
      if (e) {
        fds.delete(p);
        await e.h.then((h) => h.close()).catch(() => 0);
      }
      await fsp.rm(p, { force: true }).catch(() => 0);
    }
});
H('export:msg', (id: string, m: any) => exporters.get(id)?.webContents.send('export-msg', m));
// ---- templates shared by every project ----
const tplFile = () => path.join(userData(), 'templates.json');
H('tpl:get', () => {
  try {
    return JSON.parse(fs.readFileSync(tplFile(), 'utf8'));
  } catch {
    return [];
  }
});
H('tpl:set', async (l: any[]) => {
  const t = tplFile() + '.tmp';
  await fsp.writeFile(t, JSON.stringify(l));
  await fsp.rename(t, tplFile());
});
let blocker = -1;
const pendingJobs = new Map<number, any>();
H('export:start', async (id: string, spec: any) => {
  const w = new BrowserWindow({ show: false, width: 400, height: 300, webPreferences: webPreferences() });
  guard(w);
  exporters.set(id, w);
  if (blocker < 0) blocker = powerSaveBlocker.start('prevent-app-suspension');
  w.webContents.on('render-process-gone', () => {
    toMain('export', {
      id,
      state: 'error',
      error:
        'The export process stopped. Your graphics driver may have run out of memory; try a lower resolution or CPU encoding.',
    });
    endExport(id);
  });
  w.webContents.on('console-message', (ev: any) => {
    if (TEST) console.log('[export]', ev.message);
  });
  pendingJobs.set(w.webContents.id, { id, ...spec });
  await w.loadURL('rw://app/index.html#export');
});
function endExport(id: string) {
  const w = exporters.get(id);
  exporters.delete(id);
  if (w && !w.isDestroyed()) setTimeout(() => w.destroy(), 50);
  if (!exporters.size && blocker >= 0) {
    powerSaveBlocker.stop(blocker);
    blocker = -1;
  }
  win?.setProgressBar(-1);
}
ipcMain.on('export-event', (e, d) => {
  if (d.ready) {
    const j = pendingJobs.get(e.sender.id);
    pendingJobs.delete(e.sender.id);
    if (j) e.sender.send('export-job', j);
    return;
  }
  toMain('export', d);
  if (d.state === 'run' && d.note) win?.setProgressBar(d.progress);
  if (d.state === 'done' || d.state === 'error') endExport(d.id);
});
H('export:cancel', (id: string) => {
  exporters.get(id)?.webContents.send('export-cancel');
  setTimeout(() => {
    if (exporters.has(id)) {
      toMain('export', { id, state: 'error', error: 'Cancelled' });
      endExport(id);
    }
  }, 4000);
});

// ---- speech: transcription and voice isolation in a separate process ----
let vis: UtilityProcess | null = null;
const visWait = new Map<string, { res: (v: any) => void; rej: (e: any) => void }>();
function vision(msg: any): Promise<any> {
  if (!vis) {
    vis = utilityProcess.fork(path.join(__dirname, 'vision.js'), [], {
      env: { ...process.env, RW_RES: process.resourcesPath, RW_FF: FFMPEG() },
      stdio: TEST ? 'inherit' : 'ignore',
      serviceName: 'Motion Picture Pro vision',
    });
    vis.on('message', (m: any) => {
      if (m.progress != null)
        return toMain('job', { id: m.id, state: 'run', progress: m.progress, ...(m.note ? { note: m.note } : {}) });
      const w = visWait.get(m.id);
      visWait.delete(m.id);
      if (m.err) w?.rej(new Error(m.err));
      else w?.res(m.ok);
    });
    vis.on('exit', () => {
      vis = null;
      visWait.forEach((w) => w.rej(new Error('The picture analysis stopped unexpectedly')));
      visWait.clear();
    });
  }
  return new Promise((res, rej) => {
    visWait.set(msg.id, { res, rej });
    vis!.postMessage(msg);
  });
}
const need = (id: string, f: string) => {
  const d = modelDir(id, userData());
  if (!d) throw new Error('A model file is missing from this installation. Reinstall Motion Picture Pro to restore it.');
  return path.join(d, f);
};
H('vision:focus', async (o: any) => {
  const out = path.join(cacheDir(), `${cacheKey(o.file, `focus|${o.a}|${o.dur}${o.rate ? '|' + o.rate : ''}`)}_fc.json`);
  if (!fs.existsSync(out)) await vision({ cmd: 'focus', ...o, out, faces: need('faces', 'yunet.onnx') });
  return JSON.parse(await fsp.readFile(out, 'utf8'));
});
H('vision:matte', async (o: any) => {
  const out = path.join(cacheDir(), `${cacheKey(o.file, `matte|${o.a}|${o.dur}|${o.height}|${o.inner}`)}_mt.mp4`);
  if (!fs.existsSync(out)) await vision({ cmd: 'matte', ...o, out, model: need('matte', 'rvm_mobilenetv3_fp32.onnx') });
  return out;
});
const hash = (x: any) => createHash('sha1').update(JSON.stringify(x)).digest('hex').slice(0, 16),
  side = (o: any, tag: string, x: any, ext = 'mp4') => path.join(cacheDir(), `${cacheKey(o.file, tag + hash(x))}_${tag}.${ext}`);
H('vision:segment', async (o: any) => {
  const out = side(o, 'sl', [o.t, o.pts, o.level, o.base]);
  return { path: out, ...(await vision({ cmd: 'segment', ...o, out, dir: path.dirname(need('select', 'weights.bin')) })) };
});
H('vision:follow', async (o: any) => {
  const out = side(o, 'sf', [o.a, o.b, o.prompts, o.quality]);
  if (fs.existsSync(out)) return { path: out, lost: 0, cached: true };
  return { path: out, ...(await vision({ cmd: 'follow', ...o, out, dir: path.dirname(need('select', 'weights.bin')) })) };
});
H('vision:erase', async (o: any) => {
  const x = [o.a, o.b, o.masks.map((m: any) => m.path || m.key), o.grow, o.quality],
    out = side(o, 'ef', x),
    outMask = side(o, 'eh', x);
  if (fs.existsSync(out) && fs.existsSync(outMask)) return { path: out, hole: outMask, cached: true };
  return {
    path: out,
    hole: outMask,
    ...(await vision({ cmd: 'erase', ...o, out, outMask, fill: path.dirname(need('fill', 'lama.onnx')) })),
  };
});
H('perf:start', () => Perf.start((p) => toMain('perf', p), cacheDir));
H('perf:stop', () => Perf.stop());
H('perf:info', () => Perf.hardware());
H('vision:hold', (on: boolean) => vis?.postMessage({ cmd: 'hold', on }));
H('vision:stop', (id: string) => vis?.postMessage({ cmd: 'stop', id }));
H('speech:speakers', async (o: any) => speech({ cmd: 'speakers', ...o, dir: path.dirname(need('speakers', 'embedding.onnx')) }));
let asr: UtilityProcess | null = null;
const waiting = new Map<string, { res: (v: any) => void; rej: (e: any) => void }>();
function speech(msg: any): Promise<any> {
  if (!asr) {
    asr = utilityProcess.fork(path.join(__dirname, 'speech.js'), [], {
      env: { ...process.env, RW_RES: process.resourcesPath },
      stdio: TEST ? 'inherit' : 'ignore',
      serviceName: 'Motion Picture Pro speech',
    });
    asr.on('message', (m: any) => {
      if (m.progress != null) return toMain('job', { id: m.id, state: 'run', progress: m.progress, partial: m.partial });
      const w = waiting.get(m.id);
      waiting.delete(m.id);
      if (m.err) w?.rej(new Error(m.err));
      else w?.res(m.ok);
    });
    asr.on('exit', () => {
      asr = null;
      waiting.forEach((w) => w.rej(new Error('The speech engine stopped unexpectedly')));
      waiting.clear();
    });
  }
  return new Promise((res, rej) => {
    waiting.set(msg.id, { res, rej });
    asr!.postMessage(msg);
  });
}
H('speech:models', () =>
  MODELS.map((m) => ({ id: m.id, name: m.name, note: m.note, size: m.size, ready: !!modelDir(m.id, userData()) })),
);
H('speech:download', (id: string, jobId: string) =>
  downloadModel(
    id,
    userData(),
    (u: string) => net.fetch(u),
    (p) => toMain('job', { id: jobId, state: 'run', progress: p }),
  ),
);
H('speech:transcribe', async (o: { id: string; model: string; pcm: string; language?: string; from?: number; to?: number }) => {
  const dir = modelDir(o.model, userData());
  if (!dir) throw new Error('That speech model is not installed yet');
  return speech({ cmd: 'asr', ...o, dir, vad: path.join(modelDir('vad', userData())!, 'silero_vad.onnx') });
});
H('speech:clean', async (o: { id: string; pcm: string }) => {
  const out = o.pcm.replace(/\.pcm$/, '_clean.pcm');
  if (fs.existsSync(out)) return out;
  const dir = modelDir('denoise', userData());
  if (!dir) throw new Error('The voice isolation model is missing from this installation');
  await speech({ cmd: 'clean', ...o, out, model: path.join(dir, 'dpdfnet2_48khz_hr.onnx') });
  return out;
});
H('speech:stop', () => {
  asr?.kill();
});
