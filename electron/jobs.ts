import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { FFMPEG, run, low } from './ffmpeg';
import type { ChildProcess } from 'node:child_process';
export interface JobSpec {
  id: string;
  kind: string;
  file: string;
  stream?: number;
  duration: number;
  opts?: any;
  key: string;
}
type Send = (ev: any) => void;
const running = new Map<string, ChildProcess | 'cancelled'>();
export const cacheKey = (file: string, extra = '') => {
  const s = fs.statSync(file);
  return crypto
    .createHash('sha1')
    .update(`${file}|${s.size}|${Math.round(s.mtimeMs)}|${extra}`)
    .digest('hex')
    .slice(0, 20);
};
export function cancelJob(id: string) {
  const p = running.get(id);
  if (p && p !== 'cancelled') {
    running.set(id, 'cancelled');
    p.kill('SIGKILL');
  }
}
const queues: Record<string, Promise<any>[]> = {};
const LIMIT: Record<string, number> = { fast: 3, heavy: 1 };
async function slot<T>(lane: string, fn: () => Promise<T>): Promise<T> {
  const q = (queues[lane] ??= []);
  while (q.length >= LIMIT[lane]) await Promise.race(q).catch(() => 0);
  const p = fn();
  q.push(p);
  try {
    return await p;
  } finally {
    q.splice(q.indexOf(p), 1);
  }
}

function ff(
  job: { id: string },
  args: string[],
  dur: number,
  send: Send,
  span: [number, number] = [0, 1],
  onData?: (b: Buffer) => void,
): Promise<void> {
  return new Promise((res, rej) => {
    const p = run(FFMPEG(), [
      '-hide_banner',
      '-nostdin',
      '-y',
      '-v',
      'error',
      ...(onData ? [] : ['-progress', 'pipe:1']),
      ...args,
    ]);
    low(p);
    running.set(job.id, p);
    let err = '',
      last = 0;
    p.stdout!.on('data', (d) => {
      if (onData) return onData(d);
      const m = /out_time_us=(\d+)/.exec(String(d));
      if (m && dur > 0 && Date.now() - last > 150) {
        last = Date.now();
        send({ id: job.id, state: 'run', progress: span[0] + (span[1] - span[0]) * Math.min(1, +m[1] / 1e6 / dur) });
      }
    });
    p.stderr!.on('data', (d) => {
      err = (err + d).slice(-4000);
    });
    p.on('error', rej);
    p.on('close', (c) => {
      const was = running.get(job.id);
      running.delete(job.id);
      if (was === 'cancelled') rej(new Error('Cancelled'));
      else if (c === 0) res();
      else rej(new Error(err.trim().split('\n').slice(-2).join(' ') || `FFmpeg stopped with code ${c}`));
    });
  });
}
export const PEAK_BLOCK = 256;
export async function startJob(j: JobSpec, cache: string, send: Send): Promise<any> {
  const out = (ext: string) => path.join(cache, `${j.key}${ext}`);
  const wrap = async (final: string[], fn: () => Promise<any>, lane: string, result: any) => {
    if (final.every((f) => fs.existsSync(f))) {
      const t = new Date();
      final.forEach((f) => fs.utimesSync(f, t, t));
      return result;
    }
    send({ id: j.id, state: 'wait', progress: 0 });
    return slot(lane, async () => {
      send({ id: j.id, state: 'run', progress: 0 });
      try {
        await fn();
      } catch (e) {
        final.forEach((f) => fs.rmSync(f + '.part', { force: true }));
        throw e;
      }
      return result;
    });
  };
  const commit = (f: string) => fs.renameSync(f + '.part', f);
  if (j.kind === 'audio') {
    const s = j.stream ?? 0,
      pcm = out(`_a${s}.pcm`),
      pk = out(`_a${s}.pk`);
    return wrap(
      [pcm, pk],
      async () => {
        const w = fs.createWriteStream(pcm + '.part'),
          peaks: number[] = [];
        let mn = 32767,
          mx = -32768,
          n = 0,
          bytes = 0,
          carry: Buffer | null = null,
          last = 0;
        let chunks: Int8Array[] = [];
        await ff(
          j,
          [
            '-i',
            j.file,
            '-map',
            `0:a:${s}`,
            '-vn',
            '-af',
            'aresample=48000:async=1:first_pts=0',
            '-ac',
            '2',
            '-c:a',
            'pcm_s16le',
            '-f',
            's16le',
            'pipe:1',
          ],
          j.duration,
          send,
          [0, 1],
          (b) => {
            w.write(b);
            bytes += b.length;
            if (carry) b = Buffer.concat([carry, b]);
            const m = b.length - (b.length % 4);
            for (let i = 0; i < m; i += 4) {
              const v = (b.readInt16LE(i) + b.readInt16LE(i + 2)) >> 1;
              if (v < mn) mn = v;
              if (v > mx) mx = v;
              if (++n === PEAK_BLOCK) {
                peaks.push(mn >> 8, mx >> 8);
                mn = 32767;
                mx = -32768;
                n = 0;
                if (peaks.length > 65536) {
                  chunks.push(Int8Array.from(peaks));
                  peaks.length = 0;
                }
              }
            }
            carry = m < b.length ? Buffer.from(b.subarray(m)) : null;
            if (j.duration && Date.now() - last > 200) {
              last = Date.now();
              send({ id: j.id, state: 'run', progress: Math.min(1, bytes / 192000 / j.duration) });
            }
          },
        );
        if (n) peaks.push(mn >> 8, mx >> 8);
        chunks.push(Int8Array.from(peaks));
        await new Promise<void>((r, x) => {
          w.on('error', x);
          w.end(r);
        });
        fs.writeFileSync(pk + '.part', Buffer.concat(chunks.map((c) => Buffer.from(c.buffer, c.byteOffset, c.byteLength))));
        commit(pcm);
        commit(pk);
      },
      'fast',
      { pcm, peaks: pk },
    );
  }
  if (j.kind === 'proxy') {
    // Short GOP so scrubbing is instant. Code values stay as recorded (HLG, log...) so grading matches the original.
    const f = out('_px.mp4'),
      h = j.opts?.height || 720;
    return wrap(
      [f],
      async () => {
        const enc = (c: string[], hw: string[]) =>
          ff(
            j,
            [
              ...hw,
              '-i',
              j.file,
              '-map',
              '0:v:0',
              '-an',
              '-vf',
              `scale=-2:'min(${h},ih)':flags=bilinear:out_color_matrix=bt709:out_range=tv,format=yuv420p`,
              ...c,
              '-g',
              '12',
              '-bf',
              '0',
              '-colorspace',
              'bt709',
              '-color_primaries',
              'bt709',
              '-color_trc',
              'bt709',
              '-color_range',
              'tv',
              '-video_track_timescale',
              '90000',
              '-movflags',
              '+faststart',
              '-f',
              'mp4',
              f + '.part',
            ],
            j.duration,
            send,
          );
        const hw = j.opts?.encoder as string | undefined,
          x264 = ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '20', '-tune', 'fastdecode'];
        if (hw)
          try {
            await enc(['-c:v', hw, '-b:v', '12M'], ['-hwaccel', 'auto']);
            return commit(f);
          } catch (e: any) {
            if (e.message === 'Cancelled') throw e;
          }
        await enc(x264, process.platform === 'win32' ? ['-hwaccel', 'auto'] : []);
        commit(f);
      },
      'heavy',
      { proxy: f },
    );
  }
  if (j.kind === 'stabilize') {
    const f = out(`_st${j.opts.smoothing}_${j.opts.zoom}_hq.mp4`),
      trf = out('_st.trf'),
      esc = (s: string) => s.replace(/\\/g, '/').replace(/:/g, '\\:').replace(/'/g, "\\'");
    return wrap(
      [f],
      async () => {
        await ff(
          j,
          ['-i', j.file, '-map', '0:v:0', '-vf', `vidstabdetect=shakiness=7:accuracy=13:result='${esc(trf)}'`, '-f', 'null', '-'],
          j.duration,
          send,
          [0, 0.4],
        );
        await ff(
          j,
          [
            '-i',
            j.file,
            '-map',
            '0:v:0',
            '-map',
            '0:a?',
            '-vf',
            `vidstabtransform=input='${esc(trf)}':smoothing=${j.opts.smoothing}:optzoom=${j.opts.zoom ? 1 : 0}:interpol=bicubic,unsharp=5:5:0.4:3:3:0.2`,
            '-c:v',
            'libx264',
            '-preset',
            'medium',
            '-crf',
            '9',
            '-pix_fmt',
            'yuv420p',
            '-c:a',
            'aac',
            '-b:a',
            '384k',
            '-movflags',
            '+faststart',
            '-f',
            'mp4',
            f + '.part',
          ],
          j.duration,
          send,
          [0.4, 1],
        );
        commit(f);
        fs.rmSync(trf, { force: true });
      },
      'heavy',
      { file: f },
    );
  }
  if (j.kind === 'smooth') {
    const { start, dur, fps } = j.opts,
      f = out(`_sm${Math.round(start * 1000)}_${Math.round(dur * 1000)}_${fps}_hq.mp4`);
    return wrap(
      [f],
      async () => {
        await ff(
          j,
          [
            '-ss',
            String(start),
            '-t',
            String(dur),
            '-i',
            j.file,
            '-map',
            '0:v:0',
            '-an',
            '-vf',
            `minterpolate=fps=${fps}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:vsbmc=1`,
            '-c:v',
            'libx264',
            '-preset',
            'medium',
            '-crf',
            '9',
            '-pix_fmt',
            'yuv420p',
            '-movflags',
            '+faststart',
            '-f',
            'mp4',
            f + '.part',
          ],
          dur,
          send,
        );
        commit(f);
      },
      'heavy',
      { file: f },
    );
  }
  if (j.kind === 'scenes') {
    const f = out('_sc.json');
    return wrap(
      [f],
      async () => {
        let s = '',
          last = 0;
        const r: [number, number][] = [];
        let t = 0;
        await ff(
          j,
          [
            '-i',
            j.file,
            '-map',
            '0:v:0',
            '-an',
            '-vf',
            'scale=320:-2:flags=fast_bilinear,scdet=threshold=0:sc_pass=0,metadata=print:key=lavfi.scd.score:file=-',
            '-f',
            'null',
            '-',
          ],
          j.duration,
          send,
          [0, 1],
          (b) => {
            s += b;
            let i: number;
            while ((i = s.indexOf('\n')) >= 0) {
              const l = s.slice(0, i);
              s = s.slice(i + 1);
              const a = /pts_time:([\d.]+)/.exec(l),
                c = /scd\.score=([\d.]+)/.exec(l);
              if (a) t = +a[1];
              if (c && +c[1] > 2) r.push([t, +c[1]]);
            }
            if (Date.now() - last > 200 && j.duration) {
              last = Date.now();
              send({ id: j.id, state: 'run', progress: Math.min(1, t / j.duration) });
            }
          },
        );
        fs.writeFileSync(f, JSON.stringify(r));
      },
      'fast',
      { file: f },
    );
  }
  if (j.kind === 'optimize') {
    const f = out('_opt.mov');
    return wrap(
      [f],
      async () => {
        await ff(
          j,
          [
            '-i',
            j.file,
            '-map',
            '0:v:0',
            '-map',
            '0:a?',
            '-c:v',
            'prores_ks',
            '-profile:v',
            '3',
            '-vendor',
            'apl0',
            '-pix_fmt',
            'yuv422p10le',
            '-c:a',
            'pcm_s16le',
            '-f',
            'mov',
            f + '.part',
          ],
          j.duration,
          send,
        );
        commit(f);
      },
      'heavy',
      { file: f },
    );
  }
  throw new Error('Unknown job ' + j.kind);
}
