// What the computer is doing: processor, memory, graphics and disk. Runs only while something on screen shows it.
import { app } from 'electron';
import os from 'node:os';
import fs from 'node:fs';
import { ChildProcess, spawn } from 'node:child_process';
export interface Perf {
  cpu: number;
  app: number;
  mem: number;
  memApp: number;
  memTotal: number;
  gpu: number | null;
  gpuApp: number | null;
  dec: number | null;
  enc: number | null;
  vram: number | null;
  disk: number | null;
  diskRate: number | null;
  free: number | null;
}
let timer: any = null,
  last = os.cpus(),
  win: ChildProcess | null = null,
  live: Partial<Perf> = {},
  tries = 0,
  n = 0;
/** One line of typeperf output against its header. Graphics engines are added up per kind, the way Task Manager does. */
export function parseCounters(head: string[], row: string[], pids: number[]): Partial<Perf> {
  const eng: Record<string, number> = {},
    mine: Record<string, number> = {};
  let vram = 0,
    seen = false,
    disk: number | null = null,
    rate: number | null = null;
  head.forEach((h, i) => {
    if (!i) return;
    const v = parseFloat((row[i] || '').replace(',', '.'));
    if (!Number.isFinite(v)) return;
    const e = /GPU Engine\(pid_(\d+)_.*engtype_([^)]+)\)/i.exec(h);
    if (e) {
      seen = true;
      const k = /luid_(\w+)_phys/i.exec(h)?.[1] + '|' + e[2].toLowerCase();
      eng[k] = (eng[k] || 0) + v;
      if (pids.includes(+e[1])) mine[k] = (mine[k] || 0) + v;
      return;
    }
    if (/GPU Adapter Memory/i.test(h)) {
      vram += v;
      return;
    }
    if (/% (Disk|Idle)/i.test(h)) disk = /idle/i.test(h) ? 100 - v : v;
    else if (/Disk Bytes/i.test(h)) rate = v;
  });
  const top = (o: Record<string, number>, f = (_k: string) => true) =>
    Math.min(
      100,
      Math.max(
        0,
        ...Object.keys(o)
          .filter(f)
          .map((k) => o[k]),
      ),
    );
  return {
    gpu: seen ? top(eng) : null,
    gpuApp: seen ? top(mine) : null,
    dec: seen ? top(eng, (k) => /decode|codec/.test(k)) : null,
    enc: seen ? top(eng, (k) => /encode/.test(k)) : null,
    vram: vram || null,
    disk: disk == null ? null : Math.max(0, Math.min(100, disk)),
    diskRate: rate,
  };
}
export const csv = (l: string) => [...l.matchAll(/"([^"]*)"/g)].map((m) => m[1]);
function counters() {
  if (process.platform !== 'win32' || win || tries > 3) return;
  let buf = '',
    head: string[] | null = null;
  const p = (win = spawn(
    'typeperf',
    [
      '\\GPU Engine(*)\\Utilization Percentage',
      '\\GPU Adapter Memory(*)\\Dedicated Usage',
      '\\GPU Adapter Memory(*)\\Shared Usage',
      '\\PhysicalDisk(_Total)\\% Idle Time',
      '\\PhysicalDisk(_Total)\\Disk Bytes/sec',
      '-si',
      '1',
    ],
    { windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] },
  ));
  p.stdout!.on('data', (d) => {
    buf += d;
    let i: number;
    while ((i = buf.indexOf('\n')) >= 0) {
      const l = buf.slice(0, i).trim();
      buf = buf.slice(i + 1);
      if (!l.startsWith('"')) continue;
      const c = csv(l);
      if (/PDH-CSV/i.test(c[0])) head = c;
      else if (head) {
        live = parseCounters(
          head,
          c,
          app.getAppMetrics().map((m) => m.pid),
        );
        tries = 0;
      }
    }
  });
  p.on('error', () => {
    tries = 9;
    win = null;
  });
  p.on('close', () => {
    if (win === p) {
      win = null;
      if (!head) tries++;
    }
  });
}
/** Programs that start later are missing from the list of graphics engines, so it is read again now and then. */
const again = () => {
  const p = win;
  win = null;
  p?.kill();
  counters();
};
export async function sample(cache: string): Promise<Perf> {
  const c = os.cpus();
  let a = 0,
    b = 0;
  c.forEach((x, i) => {
    const y = last[i];
    if (!y) return;
    const t = (z: typeof x) => z.times.user + z.times.nice + z.times.sys + z.times.idle + z.times.irq;
    a += t(x) - t(y) - (x.times.idle - y.times.idle);
    b += t(x) - t(y);
  });
  last = c;
  const m = app.getAppMetrics();
  let free: number | null = null;
  try {
    const s = await fs.promises.statfs(cache);
    free = s.bavail * s.bsize;
  } catch {
    /* not available */
  }
  return {
    cpu: b ? (a / b) * 100 : 0,
    app: Math.min(100, m.reduce((q, x) => q + (x.cpu?.percentCPUUsage || 0), 0) / (process.platform === 'win32' ? 1 : 1)),
    mem: os.totalmem() - os.freemem(),
    memTotal: os.totalmem(),
    memApp: m.reduce((q, x) => q + (x.memory?.privateBytes || x.memory?.workingSetSize || 0), 0) * 1024,
    gpu: null,
    gpuApp: null,
    dec: null,
    enc: null,
    vram: null,
    disk: null,
    diskRate: null,
    free,
    ...live,
  };
}
export function start(send: (p: Perf) => void, cache: () => string) {
  if (timer) return;
  counters();
  timer = setInterval(() => {
    if (++n % 45 === 0) again();
    else counters();
    void sample(cache()).then(send);
  }, 1000);
}
export function stop() {
  clearInterval(timer);
  timer = null;
  const p = win;
  win = null;
  p?.kill();
  live = {};
}
export async function hardware() {
  const g: any = await app.getGPUInfo('complete').catch(() => ({})),
    f = app.getGPUFeatureStatus(),
    d = (g.gpuDevice || []).find((x: any) => x.active) || g.gpuDevice?.[0];
  return {
    cpu: os.cpus()[0]?.model.replace(/\s+/g, ' ').trim() || '',
    threads: os.cpus().length,
    mem: os.totalmem(),
    os: `${os.type() === 'Windows_NT' ? 'Windows' : os.type()} ${os.release()}`,
    gpu: g.auxAttributes?.glRenderer || d?.deviceString || '',
    driver: d?.driverVersion || '',
    software:
      /swiftshader|llvmpipe|basic render/i.test(g.auxAttributes?.glRenderer || '') ||
      !/enabled/.test(f.webgl2 || f.webgl || 'enabled'),
    decode: f.video_decode,
  };
}
app.on('will-quit', stop);
