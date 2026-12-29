import { APP, TEST, electron } from '../env.mjs';
import { _electron } from 'playwright-core';
import fs from 'node:fs';
import path from 'node:path';
export const M = TEST + 'm/',
  SH = TEST + 'shots/';
fs.mkdirSync(SH, { recursive: true });
export async function launch({ w = 1680, h = 1000, fresh = true } = {}) {
  const ud = process.env.UD || TEST + 'ud';
  if (process.env.KEEP) fresh = false;
  if (fresh)
    for (const f of ['settings.json', 'autosave', 'Local Storage'])
      fs.rmSync(path.join(ud, f), { recursive: true, force: true, maxRetries: 20, retryDelay: 300 });
  fs.mkdirSync(ud, { recursive: true });
  if (!process.env.KEEP)
    fs.writeFileSync(path.join(ud, 'settings.json'), JSON.stringify({ bounds: { x: 0, y: 0, width: w, height: h } }));
  // If the test tool attaches between the window being made and its page loading, it misses the page and waits forever.
  // The app itself is fine then. RW_HOLD makes the app wait with its window until the tool has attached.
  const open = async (app) => {
    for (let i = 0; i < 400; i++) {
      const done = await app.evaluate(() => {
        const f = globalThis.__rwOpen;
        delete globalThis.__rwOpen;
        f?.();
        return !!f;
      });
      if (done) return app;
      await new Promise((r) => setTimeout(r, 50));
    }
    throw new Error('The app started, but was not ready to open its window after 20 seconds');
  };
  const start = async (n = 0) => {
      try {
        return await open(await _electron.launch(opts));
      } catch (e) {
        if (n > 2 || !/Timeout/.test(e.message)) throw e;
        return start(n + 1);
      }
    },
    opts = {
      timeout: 40000,
      executablePath: electron(),
      args: [
        ...(APP ? [APP] : []),
        '--no-sandbox',
        // Test machines have no graphics card. Linux needs to be told to draw in software. Windows has its own way, and
        // forcing this one there makes the app too slow to test.
        ...(process.platform === 'win32'
          ? ['--enable-unsafe-swiftshader', '--ignore-gpu-blocklist']
          : ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist']),
        '--use-fake-device-for-media-stream',
      ],
      env: { ...process.env, RW_TEST: '1', RW_USERDATA: ud, RW_HOLD: '1', NODE_OPTIONS: '' },
    };
  const app = await start();
  const page = await app.firstWindow();
  const errs = [];
  page.on('console', (m) => {
    if (/willReadFrequently/.test(m.text())) return;
    if (m.type() === 'error' || m.type() === 'warning') errs.push(m.text().slice(0, 600));
  });
  page.on('pageerror', (e) => errs.push('PAGEERROR ' + (e.stack || e).slice(0, 900)));
  app.process().stdout.on('data', (d) => {
    const s = String(d);
    if (/export\]/.test(s)) s.split('\n').forEach((l) => l.trim() && errs.push(l.slice(0, 400)));
  });
  await page.waitForFunction(() => window.__rw && window.__rw.views.program, null, { timeout: 30000 });
  await page.waitForTimeout(500);
  // On Windows the test tool starts the app through cmd.exe, and app.process() is that cmd.exe. Killing it leaves the app
  // running, with its settings folder in use. So ask the app itself which processes it has.
  const pids = () => app.evaluate(({ app }) => [process.pid, ...app.getAppMetrics().map((m) => m.pid)]),
    [main] = await pids();
  const gone = (pid) => {
    try {
      process.kill(pid, 0);
    } catch {
      return true;
    }
    // Linux keeps a finished process in the list until its parent has noticed.
    return process.platform === 'linux' && /\) Z/.test(fs.readFileSync(`/proc/${pid}/stat`, 'utf8'));
  };
  const kill = () => {
    try {
      process.kill(main, 'SIGKILL');
    } catch {
      /* already closed */
    }
  };
  /** Ends the main process without warning, like a crash. The others have to notice by themselves. Returns how many did not. */
  app.crash = async () => {
    const all = [...new Set(await pids())];
    kill();
    for (let i = 0; i < 50 && !all.every(gone); i++) await new Promise((r) => setTimeout(r, 200));
    return all.filter((p) => !gone(p)).length;
  };
  app.close2 = async () => {
    await page
      .evaluate(() => {
        window.rw.call('app:close');
      })
      .catch(() => 0);
    await new Promise((r) => setTimeout(r, 1200));
    kill();
  };
  return { app, page, errs, shot: (n) => page.screenshot({ path: SH + n + '.png' }) };
}
export const imp = (page, names) =>
  page.evaluate(
    async (p) => window.__rw.importFiles(p),
    names.map((n) => M + n),
  );
export const jobsDone = (page, t = 180000) =>
  page.waitForFunction(() => !window.__rw.store.getState().jobs.some((j) => j.state === 'run' || j.state === 'wait'), null, {
    timeout: t,
  });
/** Read the frame-number bars burned into test clips from the program monitor. */
export const code = (page, x0 = 0, y0 = 0, wFrac = 1) =>
  page.evaluate(
    ([x0, y0, wf]) => {
      const c = window.__rw.views.program.canvas,
        k = new OffscreenCanvas(c.width, c.height).getContext('2d');
      k.drawImage(c, 0, 0);
      const b = (c.width * wf) / 32;
      let v = 0;
      for (let i = 0; i < 16; i++) {
        const p = k.getImageData(Math.round(x0 * c.width + (i + 0.5) * b), Math.round(y0 * c.height + b / 2), 1, 1).data;
        if (p[0] > 128) v |= 1 << i;
      }
      return v;
    },
    [x0, y0, wFrac],
  );
export const at = async (page, f) => {
  await page.evaluate((f) => window.__rw.seek(f), f);
  await page.waitForFunction((f) => window.__rw.views.program.drawn === f && !window.__rw.views.program.busy, f, {
    timeout: 20000,
  });
};
export async function exportAs(page, preset, out, over = {}) {
  fs.rmSync(out, { force: true });
  return page.evaluate(
    async ([preset, out, over]) => {
      const r = window.__rw,
        s = { ...r.PRESETS.find((p) => p.id === preset).s, ...over };
      const id = await r.queueExport(s, out);
      if (!id) return { state: 'refused', toast: r.ui().toast?.text };
      return new Promise((res) => {
        const un = r.useQ.subscribe((st) => {
          const q = st.q.find((x) => x.id === id);
          if (q.state === 'done' || q.state === 'error') {
            un();
            const { spec, ...o } = q;
            res(o);
          }
        });
      });
    },
    [preset, out, over],
  );
}
