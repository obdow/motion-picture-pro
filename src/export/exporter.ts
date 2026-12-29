import { Compositor, RT } from '../render/compositor';
import { Feeder } from '../render/feeder';
import * as G from '../render/glsl';
import { fpsVal } from '../core/time';
import { hex, sdrToHlg } from '../render/compositor';
import AudioWorker from '../audio/worker?worker';
import { audioArgs, colorArgs, ExportJob, hdrOk, outSize, pickEncoder, pixFor, videoArgs } from './settings';
import { toSrt } from '../core/captions';
import type { Project } from '../core/types';
const call = (c: string, ...a: any[]) => window.rw.call(c, ...a);
const yc = new MessageChannel(),
  yq: (() => void)[] = [];
yc.port1.onmessage = () => yq.shift()?.();
const yieldNow = () =>
  new Promise<void>((r) => {
    yq.push(r);
    yc.port2.postMessage(0);
  });
let cancelled = false;
let cancelNow: (() => void) | null = null;
export async function loadFonts(p: Project) {
  const f = new Set<string>();
  for (const s of Object.values(p.sequences))
    for (const t of s.tracks) {
      if (t.caption) f.add(`${t.caption.italic ? 'italic ' : ''}${t.caption.weight} 40px "${t.caption.font}"`);
      for (const c of t.clips)
        if (c.type === 'text' && c.text)
          f.add(`${c.text.style.italic ? 'italic ' : ''}${c.text.style.weight} 40px "${c.text.style.font}"`);
    }
  await Promise.all([...f].map((x) => document.fonts.load(x).catch(() => 0)));
}
/** One raw stream into FFmpeg with back-pressure. */
class Sink {
  private port: MessagePort;
  private inflight = 0;
  private wake: (() => void)[] = [];
  done: Promise<{ code: number; err: string }>;
  dead = false;
  constructor(args: string[]) {
    const ch = new MessageChannel();
    this.port = ch.port1;
    this.done = new Promise((res) => {
      this.port.onmessage = (e) => {
        if (e.data.ack) this.inflight--;
        if (e.data.done) {
          this.dead = true;
          res(e.data);
        }
        this.wake.splice(0).forEach((f) => f());
      };
    });
    window.postMessage({ rwPort: 'encode', spec: { args } }, '*', [ch.port2]);
  }
  async write(b: Uint8Array) {
    while (this.inflight >= 4 && !this.dead) await new Promise<void>((r) => this.wake.push(r));
    if (this.dead) return false;
    this.inflight++;
    this.port.postMessage(b);
    return true;
  }
  end() {
    this.port.postMessage('end');
  }
  kill() {
    this.port.postMessage('kill');
  }
}
/** Mix the timeline to a temporary float file and measure it. */
async function bounce(j: ExportJob, prog: (p: number) => void): Promise<{ file: string; lufs: number; peak: number }> {
  const file: string = await call('fs:tmp', '.f32'),
    w = new AudioWorker();
  let chain = Promise.resolve();
  try {
    const r = await new Promise<any>((res, rej) => {
      cancelNow = () => {
        w.postMessage({ type: 'cancel' });
        rej(new Error('Cancelled'));
      };
      w.onmessage = (e) => {
        const d = e.data;
        if (d.type === 'chunk') {
          prog(d.p);
          chain = chain.then(() => call('fs:append', file, new Uint8Array(d.d.buffer, d.d.byteOffset, d.d.byteLength)));
        } else if (d.type === 'reply') d.err ? rej(new Error(d.err)) : res(d.ok);
      };
      w.onerror = (e) => rej(new Error(e.message));
      w.postMessage({ type: 'bounce', id: 'x', project: j.project, status: j.status, seqId: j.seqId, from: j.from, to: j.to });
    });
    await chain;
    await call('fs:append', file, null);
    return { file, ...r };
  } catch (e) {
    await chain.catch(() => 0);
    await call('fs:append', file, null).catch(() => 0);
    await call('fs:rm', file);
    throw e;
  } finally {
    w.terminate();
    cancelNow = null;
  }
}
export async function runExport(j: ExportJob, emit: (d: any) => void) {
  const s = j.project.sequences[j.seqId],
    st: typeof j.s = { ...j.s, hdr: s.hdr && hdrOk(j.s) ? j.s.hdr : undefined },
    map = !s.hdr ? 0 : st.hdr === 'pq' ? 3 : st.hdr === 'hlg' ? 2 : 1;
  if (st.hdr) {
    st.tenBit = true;
    if (st.hdr === 'pq') st.encoder = 'cpu';
  }
  const F = fpsVal(s.fps),
    of = st.fps || s.fps,
    OF = fpsVal(of),
    sec = (j.to - j.from) / F,
    total = Math.max(1, Math.round(sec * OF)),
    t0 = performance.now();
  let a: Awaited<ReturnType<typeof bounce>> | null = null;
  const part = j.out.replace(/(\.\w+)$/, '.partial$1');
  const seqOut = st.vc === 'png' || st.vc === 'png16',
    deep = st.vc === 'png16';
  const aw = st.vc === 'none' ? 0.9 : st.ac === 'none' ? 0 : 0.06;
  try {
    await loadFonts(j.project);
    if (st.ac !== 'none') a = await bounce(j, (p) => emit({ state: 'run', progress: p * aw, note: 'Mixing sound' }));
    if (cancelled) throw new Error('Cancelled');
    const af =
        a && st.lufs != null && a.lufs > -65
          ? ['-af', `volume=${(st.lufs - a.lufs).toFixed(2)}dB,alimiter=limit=0.891:level=false:attack=3:release=60`]
          : [],
      ain = a ? ['-f', 'f32le', '-ar', '48000', '-ac', '2', '-i', a.file] : [];
    if (st.vc === 'none') {
      emit({ state: 'run', progress: 0.92, note: 'Writing file' });
      const k = new Sink([...ain, ...af, ...audioArgs(st), part]);
      const r = await k.done;
      if (r.code !== 0) throw new Error(r.err || 'The file could not be written');
    } else {
      const enc: Record<string, boolean> = await call('sys:encoders');
      let e = pickEncoder(st, enc);
      const [W, H] = outSize(s.width, s.height, st.height),
        fmt = pixFor(st, W, H);
      const attempt = async (e: string): Promise<{ ok: boolean; frames: number; err: string }> => {
        const cv = new OffscreenCanvas(16, 16),
          comp = new Compositor(cv),
          gl = comp.gl,
          feed = new Feeder(24);
        const rgba = st.vc === 'gif' || seqOut,
          bytes = rgba ? W * H * (deep ? 8 : 4) : fmt.bytes,
          tw = deep ? W * 2 : W,
          th = rgba ? H : Math.ceil(bytes / 4 / tw),
          tgt: RT = comp.target(tw, th, gl.RGBA8, 1);
        const vf =
          st.vc === 'gif'
            ? [
                '-filter_complex',
                '[0:v]split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle',
              ]
            : [];
        const args = [
          '-f',
          'rawvideo',
          '-pix_fmt',
          rgba ? (deep ? 'rgba64le' : 'rgba') : fmt.pix,
          '-s',
          `${W}x${H}`,
          '-r',
          `${of.num}/${of.den}`,
          ...(rgba ? [] : colorArgs(st)),
          '-i',
          'pipe:0',
          ...ain,
          ...vf,
          ...(st.vc === 'gif' ? [] : ['-map', '0:v']),
          ...(a ? ['-map', '1:a', ...af] : []),
          ...videoArgs(st, e, OF),
          ...(rgba ? [] : colorArgs(st)),
          ...audioArgs(st),
          ...(/mp4|mov/.test(st.ext) ? ['-movflags', '+faststart'] : []),
          ...(st.vc === 'gif' ? ['-loop', '0'] : []),
          ...(seqOut ? ['-start_number', '0', j.out.replace(/\.png$/i, '_%06d.png')] : [part]),
        ];
        const sink = new Sink(args);
        cancelNow = () => sink.kill();
        const ring = Array.from({ length: 3 }, () => ({ b: gl.createBuffer()!, f: null as WebGLSync | null }));
        for (const r of ring) {
          gl.bindBuffer(gl.PIXEL_PACK_BUFFER, r.b);
          gl.bufferData(gl.PIXEL_PACK_BUFFER, tw * th * 4, gl.STREAM_READ);
        }
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
        const drain = async (r: (typeof ring)[0]) => {
          if (!r.f) return true;
          for (let i = 0; ; i++) {
            const q = gl.clientWaitSync(r.f, gl.SYNC_FLUSH_COMMANDS_BIT, 0);
            if (q === gl.ALREADY_SIGNALED || q === gl.CONDITION_SATISFIED) break;
            if (q === gl.WAIT_FAILED || gl.isContextLost()) throw new Error('The graphics driver reset during export');
            await (i < 200 ? yieldNow() : new Promise((z) => setTimeout(z, 1)));
          }
          gl.deleteSync(r.f);
          r.f = null;
          const o = new Uint8Array(tw * th * 4);
          gl.bindBuffer(gl.PIXEL_PACK_BUFFER, r.b);
          gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, o);
          gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
          return sink.write(bytes === o.length ? o : o.subarray(0, bytes));
        };
        let n = 0,
          last = 0,
          ok = true;
        const opts = { status: j.status as any, proxies: false, full: true };
        try {
          for (; n < total && ok; n++) {
            if (cancelled) throw new Error('Cancelled');
            const f = Math.min(j.to - 1, j.from + Math.floor((n * F) / OF + 1e-6)),
              get = await feed.exact(j.project, s, f, opts),
              r = comp.sequence(j.project, s, f, W, H, get, { noCaptions: !st.captions, hq: st.effort !== 'fast' });
            if (comp.error) throw new Error('A graphics program failed to compile: ' + comp.error.slice(0, 300));
            if (rgba)
              comp.pass(
                deep ? 'outd' : 'outr',
                G.HEAD +
                  G.HDRLIB +
                  (deep
                    ? '#define TX vec2((floor(gl_FragCoord.x*.5)+.5)/float(textureSize(u_tex,0).x),v_uv.y)\n'
                    : '#define TX v_uv\n') +
                  'uniform sampler2D u_tex; uniform vec4 u_bg; uniform float u_keep; uniform int u_map; void main(){ vec4 c=texture(u_tex,TX); if(u_map==1&&c.a>0.) c.rgb=hlg2sdr(c.rgb/c.a)*c.a; o=u_keep>.5?vec4(c.a>0.?clamp(c.rgb/c.a,0.,1.):vec3(0),c.a):vec4(clamp(c.rgb+u_bg.rgb*(1.-c.a),0.,1.),1.); ' +
                  (deep
                    ? 'vec4 q=floor(clamp(o,0.,1.)*65535.+.5); vec2 k=int(gl_FragCoord.x)%2==0?q.rg:q.ba,h=floor(k/256.); o=vec4(k.x-h.x*256.,h.x,k.y-h.y*256.,h.y)/255.; }'
                    : '}'),
                tgt,
                { u_tex: r.tex },
                { u_bg: [...hex(s.bg), 1], u_keep: seqOut ? 1 : 0, u_map: { i: s.hdr ? 1 : 0 } },
              );
            else
              comp.pass(
                'pack',
                G.PACK,
                tgt,
                { u_tex: r.tex },
                {
                  u_wh: { i: [W, H] },
                  u_sub: { i: fmt.sub },
                  u_tw: { i: tw },
                  u_hi: { i: fmt.hi ? 1 : 0 },
                  u_alpha: { i: fmt.alpha ? 1 : 0 },
                  u_seed: { i: n % 64 },
                  u_bg: [...(s.hdr ? sdrToHlg(hex(s.bg)) : hex(s.bg)), 1],
                  u_map: { i: map },
                  u_dith: fmt.hi ? 1 : 0.9,
                },
              );
            comp.release(r);
            const slot = ring[n % 3];
            ok = await drain(slot);
            if (!ok) break;
            gl.bindFramebuffer(gl.FRAMEBUFFER, tgt.fbo);
            gl.bindBuffer(gl.PIXEL_PACK_BUFFER, slot.b);
            gl.readPixels(0, 0, tw, th, gl.RGBA, gl.UNSIGNED_BYTE, 0);
            gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
            slot.f = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
            gl.flush();
            const now = performance.now();
            if (now - last > 250) {
              last = now;
              const p = aw + ((0.99 - aw) * n) / total,
                el = (now - t0) / 1000;
              emit({
                state: 'run',
                progress: p,
                eta: p > 0.03 ? (el * (1 - p)) / p : null,
                fps: n / Math.max(0.1, el),
                note: `Encoding with ${label(e)}`,
              });
            }
          }
          for (let i = 0; i < 3 && ok; i++) ok = await drain(ring[(n + i) % 3]);
          sink.end();
        } catch (x) {
          sink.kill();
          await sink.done;
          throw x;
        } finally {
          feed.release();
          comp.dispose();
        }
        const r = await sink.done;
        cancelNow = null;
        if (cancelled) throw new Error('Cancelled');
        return { ok: r.code === 0, frames: n, err: r.err };
      };
      let r = await attempt(e);
      if (!r.ok && /nvenc|amf|qsv/.test(e)) {
        const cpu = pickEncoder({ ...st, encoder: 'cpu' }, enc);
        emit({ state: 'run', progress: aw, note: `${label(e)} refused this video. Continuing with ${label(cpu)}.` });
        e = cpu;
        r = await attempt(e);
      }
      if (!r.ok) throw new Error(r.err || 'The encoder stopped');
    }
    let size = 0;
    if (!seqOut) size = await call('fs:finish', part, j.out);
    if (st.srt) {
      const t = toSrt(s, false, j.from);
      if (t) await call('fs:write', j.out.replace(/\.\w+$/, '.srt'), t);
    }
    emit({ state: 'done', progress: 1, size, took: (performance.now() - t0) / 1000, lufs: a ? (st.lufs ?? a.lufs) : null });
  } catch (e: any) {
    if (!seqOut) await call('fs:finish', part, null).catch(() => 0);
    emit({ state: 'error', error: cancelled ? 'Cancelled' : friendly(String(e?.message || e)) });
  } finally {
    if (a) await call('fs:rm', a.file).catch(() => 0);
  }
}
const friendly = (e: string) =>
  /No space left/i.test(e)
    ? 'The disk is full. Free up space or choose another drive.'
    : /Permission denied/i.test(e)
      ? 'Windows would not let Motion Picture Pro write there. Choose another folder, or close the file if it is open elsewhere.'
      : e.split('\n').slice(-3).join(' ').slice(0, 400);
export const label = (e: string) =>
  /nvenc/.test(e)
    ? 'NVIDIA encoder'
    : /amf/.test(e)
      ? 'AMD encoder'
      : /qsv/.test(e)
        ? 'Intel encoder'
        : /prores/.test(e)
          ? 'ProRes'
          : /dnxhd/.test(e)
            ? 'DNxHR'
            : e === 'ffv1'
              ? 'FFV1'
              : e === 'gif' || e === 'png'
                ? e.toUpperCase()
                : 'the processor';
export function exportMain() {
  window.rw.on('export-cancel', () => {
    cancelled = true;
    cancelNow?.();
  });
  window.rw.on(
    'export-job',
    (j: ExportJob) =>
      void ((j as any).kind === 'preview' ? (runPreviews as any) : runExport)(j, (d: any) =>
        window.rw.exportEvent({ id: j.id, ...d }),
      ),
  );
  window.rw.on('export-msg', (m) => {
    if (m.hold != null) {
      hold = m.hold;
      if (!hold) holdWake.splice(0).forEach((f) => f());
    }
  });
  window.rw.exportEvent({ ready: true });
}
let hold = false;
const holdWake: (() => void)[] = [];
export interface PreviewJob {
  id: string;
  kind: 'preview';
  project: Project;
  seqId: string;
  status: any;
  chunks: { a: number; b: number; file: string }[];
  height: number;
  proxies: boolean;
}
/** Render timeline sections to small, instantly seekable files. Pauses while you play so it never competes for the GPU. */
async function runPreviews(j: PreviewJob, emit: (d: any) => void) {
  const s = j.project.sequences[j.seqId],
    F = fpsVal(s.fps),
    k = Math.min(1, j.height / Math.min(s.width, s.height)),
    W = Math.max(2, Math.round((s.width * k) / 2) * 2),
    H = Math.max(2, Math.round((s.height * k) / 2) * 2),
    bytes = W * H * 1.5,
    tw = W,
    th = Math.ceil(bytes / 4 / tw);
  const comp = new Compositor(new OffscreenCanvas(16, 16)),
    gl = comp.gl,
    feed = new Feeder(24),
    tgt = comp.target(tw, th, gl.RGBA8, 1),
    px = new Uint8Array(tw * th * 4);
  try {
    await loadFonts(j.project);
    const enc: Record<string, boolean> = await call('sys:encoders');
    let hw = ['h264_nvenc', 'h264_amf', 'h264_qsv'].find((x) => enc[x]);
    const total = j.chunks.reduce((n, c) => n + c.b - c.a, 0);
    let done = 0,
      last = 0;
    for (const c of j.chunks) {
      let ok = false;
      for (let go = 0; go < 2 && !ok; go++) {
        const part = c.file.replace(/\.mp4$/, '.partial.mp4'),
          q = hw
            ? /amf/.test(hw)
              ? ['-c:v', hw, '-usage', 'transcoding', '-rc', 'cqp', '-qp_i', '17', '-qp_p', '19', '-pix_fmt', 'nv12']
              : /nvenc/.test(hw)
                ? ['-c:v', hw, '-preset', 'p3', '-rc', 'vbr', '-cq', '18', '-b:v', '0']
                : ['-c:v', hw, '-global_quality', '18', '-pix_fmt', 'nv12']
            : ['-c:v', 'libx264', '-preset', 'veryfast', '-crf', '15', '-tune', 'fastdecode'],
          tags = colorArgs({} as any);
        const sink = new Sink([
          '-f',
          'rawvideo',
          '-pix_fmt',
          'yuv420p',
          '-s',
          `${W}x${H}`,
          '-r',
          `${s.fps.num}/${s.fps.den}`,
          ...tags,
          '-i',
          'pipe:0',
          ...q,
          '-g',
          '12',
          '-bf',
          '0',
          ...tags,
          '-movflags',
          '+faststart',
          '-f',
          'mp4',
          part,
        ]);
        cancelNow = () => sink.kill();
        for (let f = c.a; f < c.b; f++) {
          if (hold) await new Promise<void>((r) => holdWake.push(r));
          if (cancelled) {
            sink.kill();
            await sink.done;
            await call('fs:finish', part, null);
            throw new Error('Cancelled');
          }
          const get = await feed.exact(j.project, s, f, { status: j.status, proxies: j.proxies, full: false, maxH: H }),
            r = comp.sequence(j.project, s, f, W, H, get);
          comp.pass(
            'pack',
            G.PACK,
            tgt,
            { u_tex: r.tex },
            {
              u_wh: { i: [W, H] },
              u_sub: { i: [2, 2] },
              u_tw: { i: tw },
              u_hi: { i: 0 },
              u_alpha: { i: 0 },
              u_seed: { i: f % 64 },
              u_bg: [...(s.hdr ? sdrToHlg(hex(s.bg)) : hex(s.bg)), 1],
              u_map: { i: 0 },
              u_dith: 0.9,
            },
          );
          comp.release(r);
          gl.bindFramebuffer(gl.FRAMEBUFFER, tgt.fbo);
          gl.readPixels(0, 0, tw, th, gl.RGBA, gl.UNSIGNED_BYTE, px);
          if (!(await sink.write(px.slice(0, bytes)))) break;
          done++;
          const n = performance.now();
          if (n - last > 200) {
            last = n;
            emit({ state: 'run', progress: done / total });
          }
        }
        sink.end();
        const r = await sink.done;
        if (cancelled) {
          await call('fs:finish', part, null);
          throw new Error('Cancelled');
        }
        if (r.code === 0) {
          await call('fs:finish', part, c.file);
          ok = true;
          emit({ state: 'run', progress: done / total, chunk: c.file });
        } else {
          await call('fs:finish', part, null);
          if (!hw) throw new Error(friendly(r.err));
          hw = undefined;
          done -= c.b - c.a;
        }
      }
    }
    emit({ state: 'done', progress: 1 });
  } catch (e: any) {
    emit({ state: 'error', error: cancelled ? 'Cancelled' : friendly(String(e?.message || e)) });
  } finally {
    feed.release();
    comp.dispose();
  }
}
