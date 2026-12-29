import { Input, UrlSource, VideoSampleSink, ALL_FORMATS } from 'mediabunny';
import type { Fps, Media } from '../core/types';
import { fpsVal } from '../core/time';
let uidN = 0;
export interface Planes {
  pix: 'yuv420p' | 'yuv420p10le' | 'yuv422p10le' | 'yuv444p10le' | 'yuva444p10le';
  data: Uint8Array;
  w: number;
  h: number;
  matrix: string;
  range: 'tv' | 'pc';
}
export interface Frame {
  id: number;
  ts: number;
  dur: number;
  rot: number;
  w: number;
  h: number;
  vf?: VideoFrame;
  bmp?: ImageBitmap;
  planes?: Planes;
  keep?: boolean;
  close(): void;
}
export const fileUrl = (p: string) => `rw://file/f?p=${encodeURIComponent(p)}`;
export async function readBytes(path: string, a?: number, b?: number): Promise<Uint8Array> {
  const r = await fetch(fileUrl(path), a != null ? { headers: { Range: `bytes=${a}-${b! - 1}` } } : undefined);
  if (!r.ok) throw new Error(await r.text());
  return new Uint8Array(await r.arrayBuffer());
}
const EPS = 0.0015;
/** Pulls frames in order, keeps a short look-ahead, restarts on seeks. Serves playback (take) and exact access (at). */
export abstract class StreamReader {
  q: Frame[] = [];
  gen = 0;
  eof = false;
  from = -1;
  /** Earliest time still available without restarting. */ low = -1;
  error: Error | null = null;
  dead = false;
  private wake: (() => void)[] = [];
  private space: (() => void) | null = null;
  private it: AsyncIterator<Frame> | null = null;
  private started = false;
  constructor(
    public cap = 5,
    public jump = 1.2,
  ) {}
  protected abstract open(t: number): AsyncGenerator<Frame>;
  private notify() {
    const w = this.wake;
    this.wake = [];
    w.forEach((f) => f());
  }
  start(t: number) {
    this.gen++;
    this.q.forEach((f) => f.close());
    this.q = [];
    this.eof = false;
    this.error = null;
    this.from = this.low = t;
    this.started = true;
    const old = this.it;
    this.it = null;
    this.space?.();
    this.space = null;
    old?.return?.(undefined).catch?.(() => 0);
    void this.pump(this.gen, (this.it = this.open(t)));
    this.notify();
  }
  private async pump(g: number, it: AsyncIterator<Frame>) {
    try {
      while (g === this.gen) {
        if (this.q.length >= this.cap) {
          await new Promise<void>((r) => {
            this.space = r;
          });
          continue;
        }
        const r = await it.next();
        if (g !== this.gen) {
          if (!r.done) r.value.close();
          return;
        }
        if (r.done) {
          this.eof = true;
          this.notify();
          return;
        }
        this.q.push(r.value);
        this.notify();
      }
    } catch (e: any) {
      if (g === this.gen) {
        this.error = e;
        this.eof = true;
        this.notify();
      }
    }
  }
  /** Make sure the stream is heading toward t. */
  want(t: number) {
    if (this.dead) return;
    if (!this.started) return this.start(t);
    const l = this.q[this.q.length - 1],
      edge = l ? l.ts : this.from;
    if (this.low <= t + EPS && (t - edge < this.jump || (this.eof && l && t >= l.ts))) return;
    this.start(t);
  }
  /** Best frame at or before t, dropping older ones. */
  take(t: number): Frame | null {
    let dropped = false;
    while (this.q.length > 1 && this.q[1].ts <= t + EPS) {
      this.q.shift()!.close();
      dropped = true;
    }
    if (dropped) {
      this.low = this.q[0].ts;
      this.space?.();
      this.space = null;
    }
    return this.q[0] || null;
  }
  settled(t: number): boolean {
    const f = this.take(t);
    return (!!f && (this.q.length > 1 || this.eof || t < f.ts + f.dur - EPS)) || (this.eof && !f);
  }
  async at(t: number): Promise<Frame | null> {
    this.want(t);
    const g = this.gen;
    while (!this.settled(t)) {
      await new Promise<void>((r) => this.wake.push(r));
      if (g !== this.gen || this.dead) return this.q[0] || null;
    }
    if (this.error && !this.q.length) throw this.error;
    return this.take(t);
  }
  dispose() {
    this.dead = true;
    this.gen++;
    this.q.forEach((f) => f.close());
    this.q = [];
    this.it?.return?.(undefined).catch?.(() => 0);
    this.space?.();
    this.notify();
  }
}
interface Opened {
  input: Input;
  sink: VideoSampleSink;
  track: any;
  refs: number;
  off: number;
}
const inputs = new Map<string, Promise<Opened>>();
export async function openVideo(path: string, off = 0): Promise<Opened> {
  let p = inputs.get(path);
  if (!p) {
    p = (async () => {
      const input = new Input({ source: new UrlSource(fileUrl(path), { maxCacheSize: 32 << 20 }), formats: ALL_FORMATS });
      const track = await input.getPrimaryVideoTrack();
      if (!track || !(await track.canDecode())) {
        input.dispose();
        throw new Error('unsupported');
      }
      return { input, track, sink: new VideoSampleSink(track), refs: 0, off };
    })();
    inputs.set(path, p);
    p.catch(() => inputs.delete(path));
  }
  return p;
}
export const closeInputs = () => {
  for (const [k, p] of inputs) {
    inputs.delete(k);
    p.then((o) => o.input.dispose()).catch(() => 0);
  }
};
export class WebReader extends StreamReader {
  constructor(
    private path: string,
    private off: number,
    private fallback: number,
    cap = 4,
  ) {
    super(cap);
  }
  protected async *open(t: number): AsyncGenerator<Frame> {
    const o = await openVideo(this.path);
    let first = true;
    for await (const s of o.sink.samples(Math.max(0, t + this.off))) {
      const vf = s.toVideoFrame(),
        fr: Frame = {
          id: ++uidN,
          ts: s.timestamp - this.off,
          dur: s.duration || this.fallback,
          rot: s.rotation,
          w: s.displayWidth,
          h: s.displayHeight,
          vf,
          close: () => vf.close(),
        };
      s.close();
      if (first) {
        first = false;
        if (fr.ts > t) fr.ts = Math.min(fr.ts, t);
      }
      yield fr;
    }
  }
}
export interface RawSpec {
  file: string;
  w: number;
  h: number;
  sw: number;
  fps: Fps;
  pix: Planes['pix'];
  matrix: string;
  range: 'tv' | 'pc';
  hw: boolean;
}
export const planeBytes = (pix: Planes['pix'], w: number, h: number) => {
  const n = w * h;
  return pix === 'yuv420p'
    ? n * 1.5
    : pix === 'yuv420p10le'
      ? n * 3
      : pix === 'yuv422p10le'
        ? n * 4
        : pix === 'yuv444p10le'
          ? n * 6
          : n * 8;
};
export class RawReader extends StreamReader {
  constructor(
    private s: RawSpec,
    cap = 5,
  ) {
    super(cap, 0.8);
  }
  protected async *open(t: number): AsyncGenerator<Frame> {
    const { s } = this,
      fps = fpsVal(s.fps),
      i0 = Math.max(0, Math.floor(t * fps + 0.02)),
      ch = new MessageChannel(),
      q: any[] = [];
    let wake: (() => void) | null = null;
    ch.port1.onmessage = (e) => {
      q.push(e.data);
      wake?.();
    };
    window.postMessage(
      { rwPort: 'frames', spec: { ...s, start: i0 / fps, bytes: planeBytes(s.pix, s.w, s.h), credit: this.cap } },
      '*',
      [ch.port2],
    );
    try {
      while (true) {
        if (!q.length)
          await new Promise<void>((r) => {
            wake = r;
          });
        wake = null;
        const m = q.shift();
        if (!m) continue;
        if (m.end) {
          if (m.err && !uidN) throw new Error(m.err);
          return;
        }
        ch.port1.postMessage(1);
        yield {
          id: ++uidN,
          ts: (i0 + m.i) / fps,
          dur: 1 / fps,
          rot: 0,
          w: s.w,
          h: s.h,
          planes: { pix: s.pix, data: m.d, w: s.w, h: s.h, matrix: s.matrix, range: s.range },
          close() {},
        };
      }
    } finally {
      ch.port1.postMessage('close');
    }
  }
}
/** Plays backwards by decoding short runs forward and holding them. */
export class ReverseReader {
  private runs = new Map<number, Promise<Frame[]>>();
  private span: number;
  dead = false;
  private cur: Frame | null = null;
  private chain: Promise<any> = Promise.resolve();
  constructor(
    private inner: StreamReader,
    fps: number,
  ) {
    this.span = Math.max(2, Math.min(14, Math.round(fps / 4))) / fps;
  }
  private run(k: number): Promise<Frame[]> {
    let r = this.runs.get(k);
    if (!r) {
      r = this.chain = this.chain.then(async () => {
        const out: Frame[] = [],
          a = k * this.span,
          b = a + this.span;
        if (this.dead || !this.runs.has(k)) return out;
        let t = a;
        for (let i = 0; i < 60; i++) {
          const f = await this.inner.at(t);
          if (!f) break;
          if (out.length && out[out.length - 1].ts === f.ts) {
            t = f.ts + f.dur + 1e-4;
            if (t >= b) break;
            if (i > 40) break;
            continue;
          }
          if (f.vf) {
            const bmp = await createImageBitmap(f.vf);
            out.push({ ...f, vf: undefined, bmp, close: () => bmp.close() });
          } else out.push({ ...f });
          t = f.ts + f.dur + 1e-4;
          if (t >= b) break;
        }
        return out;
      });
      this.runs.set(k, r);
      for (const [q, p] of this.runs)
        if (q > k + 1 || q < k - 2) {
          this.runs.delete(q);
          p.then((l) => l.forEach((f) => f !== this.cur && f.close()));
        }
    }
    return r;
  }
  async at(t: number): Promise<Frame | null> {
    t = Math.max(0, t);
    const k = Math.floor(t / this.span + 1e-6),
      l = await this.run(k);
    if (k > 0) void this.run(k - 1);
    let f = l[0] || null;
    for (const x of l) if (x.ts <= t + EPS) f = x;
    this.cur = f;
    return f;
  }
  private last: Frame | null = null;
  private busy = false;
  private wantT = 0;
  want(t: number) {
    this.wantT = t;
    if (this.busy) return;
    this.busy = true;
    this.at(t).then(
      (f) => {
        this.last = f;
        this.busy = false;
        if (Math.abs(this.wantT - t) > 1e-4) this.want(this.wantT);
      },
      () => {
        this.busy = false;
      },
    );
  }
  take(_t: number) {
    return this.last;
  }
  settled(t: number) {
    return !!this.last && Math.abs(this.last.ts - t) < this.last.dur * 1.6;
  }
  dispose() {
    this.dead = true;
    this.runs.forEach((p) => p.then((l) => l.forEach((f) => f.close())));
    this.runs.clear();
    this.inner.dispose();
  }
}
export type AnyReader = StreamReader | ReverseReader;

const stills = new Map<string, Promise<Frame>>();
export function loadStill(m: Media): Promise<Frame> {
  const k = `${m.path}|${m.mtime}`;
  let p = stills.get(k);
  if (!p) {
    p = (async () => {
      let blob: Blob;
      if (/^(png|mjpeg|webp|bmp|gif)$/.test(m.codec) && m.bitDepth <= 8) blob = new Blob([(await readBytes(m.path)) as any]);
      else blob = new Blob([await window.rw.call('media:still', m.path, 0, 0, 'png')], { type: 'image/png' });
      const bmp = await createImageBitmap(blob, { premultiplyAlpha: 'premultiply' });
      return { id: ++uidN, ts: 0, dur: 1e9, rot: 0, w: bmp.width, h: bmp.height, bmp, keep: true, close() {} };
    })();
    stills.set(k, p);
    p.catch(() => stills.delete(k));
  }
  return p;
}
const bad = new Set<string>();
export const isHdr = (m: Media) => /arib-std-b67|smpte2084/.test(m.color.trc);
export function needsRaw(m: Media): boolean {
  return (
    m.bitDepth > 8 ||
    m.hasAlpha ||
    isHdr(m) ||
    !/^(h264|hevc|vp8|vp9|av1)$/.test(m.codec) ||
    !/mov|mp4|matroska|webm|mpegts/.test(m.container) ||
    /422|444/.test(m.pixFmt) ||
    bad.has(m.path)
  );
}
export const markBad = (m: Media) => bad.add(m.path);
export interface ReadOpts {
  proxy?: string;
  full: boolean;
  maxH?: number;
  reverse?: boolean;
  cap?: number;
}
export function makeReader(m: Media, o: ReadOpts): AnyReader {
  const f = fpsVal(m.fps) || 30;
  let r: StreamReader;
  if (o.proxy && !o.full) r = new WebReader(o.proxy, 0, 1 / f, o.cap);
  else if (!needsRaw(m)) r = new WebReader(m.path, m.startTime, 1 / f, o.cap);
  else {
    const H = o.full ? m.height : Math.min(m.height, o.maxH || 540),
      h = Math.max(2, Math.round(H / 2) * 2),
      w = Math.max(2, Math.round((m.width * h) / m.height / 2) * 2);
    r = new RawReader(
      {
        file: m.path,
        w,
        h,
        sw: m.width,
        fps: m.fps,
        pix: m.hasAlpha
          ? 'yuva444p10le'
          : o.full && /444|rgb|gbr|bgr/.test(m.pixFmt)
            ? 'yuv444p10le'
            : o.full && /422/.test(m.pixFmt)
              ? 'yuv422p10le'
              : m.bitDepth > 8
                ? 'yuv420p10le'
                : 'yuv420p',
        matrix: /2020/.test(m.color.matrix) ? 'bt2020' : /170m|470bg|601/.test(m.color.matrix) ? 'smpte170m' : 'bt709',
        range: m.color.range,
        hw: !m.hasAlpha && /h264|hevc|vp9|av1/.test(m.codec),
      },
      o.cap,
    );
  }
  return o.reverse ? new ReverseReader(r, f) : r;
}
