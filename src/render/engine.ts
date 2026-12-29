import type { Clip, Media, Project, Sequence } from '../core/types';
import { playhead, proj, seq, ui, usePlay, useStore } from '../core/store';
import { newClip, newSequence, seqDuration, snapFps, mediaDuration } from '../core/factory';
import { fpsVal } from '../core/time';
import { Compositor, RT } from './compositor';
import { Feeder, FeedOpts } from './feeder';
import { pvFrame } from './previews';
import { Meter, Player } from '../audio/player';
/** Pictures drawn since the app started */ export const painted = { n: 0 };
export type DrawHook = (r: RT, c: Compositor) => void;
/** One on-screen picture: program monitor, source monitor or multicam grid. */
export class View {
  comp: Compositor;
  feed = new Feeder();
  private want = -1;
  private busy = false;
  private last = '';
  hooks = new Set<DrawHook>();
  drawn = -1;
  dead = false;
  onError: (e: string) => void = () => {};
  constructor(
    public canvas: HTMLCanvasElement,
    public source: () => { p: Project; s: Sequence } | null,
    public frame: () => number,
    public scale: () => number,
  ) {
    this.comp = new Compositor(canvas);
    canvas.addEventListener('webglcontextlost', () => this.onError('The graphics driver was reset. Restoring the picture…'));
    canvas.addEventListener('webglcontextrestored', () => {
      if (this.dead) return;
      this.comp = new Compositor(canvas);
      this.drawn = -1;
      this.onError('');
      this.refresh();
    });
  }
  opts(): FeedOpts {
    const s = useStore.getState(),
      q = this.source()?.s;
    return {
      status: s.status,
      proxies: s.ui.useProxies,
      full: false,
      maxH: Math.max(270, Math.round(((q?.height || 1080) * this.scale()) / 90) * 90),
    };
  }
  private size(s: Sequence): [number, number] {
    const k = this.scale();
    return [Math.max(2, Math.round(s.width * k)), Math.max(2, Math.round(s.height * k))];
  }
  private paint(p: Project, s: Sequence, f: number, get: any) {
    if (this.dead || this.comp.lost) return;
    const [w, h] = this.size(s);
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    const u = ui(),
      r = this.comp.sequence(
        p,
        s,
        f,
        w,
        h,
        get,
        u.compare && u.sel[0]
          ? { noFx: u.sel.find((id) => s.tracks.some((t) => t.kind === 'video' && t.clips.some((c) => c.id === id))) }
          : this.useRendered && u.maskView !== 'off' && u.overlay === 'mask' && u.sel[0]
            ? {
                maskView: {
                  clip: u.sel.find((id) => s.tracks.some((t) => t.kind === 'video' && t.clips.some((c) => c.id === id))) || '',
                  mask: u.selMask || undefined,
                  bw: u.maskView === 'bw',
                },
              }
            : {},
      );
    this.comp.present(r, s.bg);
    this.drawn = f;
    painted.n++;
    this.hooks.forEach((k) => {
      try {
        k(r, this.comp);
      } catch (e) {
        console.error(e);
      }
    });
    this.comp.release(r);
  }
  /** Exact still frame for the current position; newest request wins, but every pass draws. */
  refresh() {
    this.want = this.frame();
    if (!this.busy) void this.run();
  }
  private async run() {
    this.busy = true;
    while (this.want >= 0 && !this.dead) {
      const f = this.want;
      this.want = -1;
      const x = this.source();
      if (!x) break;
      try {
        const get = await this.feed.exact(x.p, x.s, f, this.opts());
        const y = this.source();
        if (y && !usePlaying(this)) this.paint(y.p, y.s, f, get);
      } catch (e: any) {
        const m = String(e?.message || e);
        if (m !== this.last) {
          this.last = m;
          console.error(e);
          this.onError(m);
        }
      }
    }
    this.busy = false;
  }
  /** Rendered previews are used only while playing; a paused picture is always drawn live and exact. */
  useRendered = false;
  fromFile = 0;
  tick(f: number): boolean {
    const x = this.source();
    if (!x || this.dead) return true;
    if (this.useRendered && !ui().compare && (ui().maskView === 'off' || ui().overlay !== 'mask')) {
      const p = pvFrame(x.s, f);
      if (p) {
        if (!p.frame) return false;
        if (f === this.drawn) return p.ready;
        const [w, h] = this.size(x.s);
        if (this.canvas.width !== w || this.canvas.height !== h) {
          this.canvas.width = w;
          this.canvas.height = h;
        }
        this.comp.hdr = !!x.s.hdr;
        const r = this.comp.picture('pv', p.frame, w, h);
        this.comp.present(r, x.s.bg);
        this.drawn = f;
        painted.n++;
        this.fromFile++;
        this.hooks.forEach((k) => k(r, this.comp));
        this.comp.release(r);
        return p.ready;
      }
    }
    const o = this.opts(),
      g = this.feed.now(x.p, x.s, f, o);
    this.feed.preroll(x.p, x.s, f, o);
    if (!g.ready || f === this.drawn) return g.ready;
    try {
      this.paint(x.p, x.s, f, g.get);
    } catch (e: any) {
      this.onError(String(e?.message || e));
    }
    return g.complete;
  }
  dispose() {
    this.dead = true;
    this.feed.release();
    this.comp.dispose();
  }
}
export const player = new Player();
export const views: { program: View | null; source: View | null; multi: View | null } = {
  program: null,
  source: null,
  multi: null,
};
const usePlaying = (v: View) => (v === views.source ? usePlay.getState().srcPlaying : usePlay.getState().playing);
export let meter: Meter | null = null;
export const meterSubs = new Set<(m: Meter | null) => void>();
let mode: 'program' | 'source' = 'program',
  raf = 0,
  startT = 0;
let srcCache: { m: Media; s: Sequence } | null = null;
/** A one-clip sequence so the source monitor shares the whole playback path. */
export function sourceSeq(): { p: Project; s: Sequence } | null {
  const p = proj(),
    id = ui().source,
    m = id ? p.media[id] : null;
  if (!m) return null;
  if (srcCache?.m !== m) {
    const q = m.sequenceId ? p.sequences[m.sequenceId] : null,
      s = newSequence(
        'source',
        q?.width || m.width || 1280,
        q?.height || m.height || 720,
        q?.fps || (m.kind === 'video' ? snapFps(m.fps) : { num: 30, den: 1 }),
        1,
        1,
      ),
      d = Math.max(1, Math.round((m.kind === 'image' ? 5 : mediaDuration(p, m)) * fpsVal(s.fps)));
    s.id = 'src:' + m.id;
    const c: Partial<Clip> = { mediaId: m.id };
    if (m.kind !== 'audio') s.tracks[0].clips = [newClip('media', 0, d, { ...c, id: 'srcv' + m.id })];
    if (m.hasAudio) s.tracks[1].clips = [newClip('media', 0, d, { ...c, id: 'srca' + m.id })];
    srcCache = { m, s };
  }
  return { p, s: srcCache.s };
}
const cur = () => (mode === 'source' ? sourceSeq() : { p: proj(), s: seq() });
export const pushDoc = () => {
  const s = useStore.getState(),
    st: any = {};
  for (const k in s.status) st[k] = { pcm: s.status[k].pcm, clean: s.status[k].clean };
  player.doc(s.project, st, mode === 'source' ? sourceSeq()?.s : null);
};
function loop() {
  const P = usePlay.getState(),
    x = cur();
  if (!x) return pause();
  const fps = fpsVal(x.s.fps),
    dur = seqDuration(x.s),
    t = player.time();
  let f = Math.floor(t * fps + 0.001);
  const r = P.rate,
    u = ui(),
    a = u.loop && x.s.markIn != null ? x.s.markIn : 0,
    b = u.loop && x.s.markOut != null ? x.s.markOut : dur;
  if (r > 0 && f >= b) {
    if (u.loop && b > a) {
      start(mode, a / fps, r);
      return;
    }
    if (startT < b / fps) {
      setF(Math.max(0, Math.max(b, 0) - (b >= dur ? 1 : 0)));
      pause();
      return;
    }
  }
  if (r < 0 && f <= 0) {
    setF(0);
    pause();
    return;
  }
  f = Math.max(0, f);
  setF(f);
  const ok = mode === 'source' ? views.source?.tick(f) : views.program?.tick(f);
  if (mode === 'program') views.multi?.tick(f);
  if (ok === false) usePlay.setState((s) => ({ dropped: s.dropped + 1 }));
  const m = player.meter();
  if (m) {
    meter = m;
    meterSubs.forEach((k) => k(m));
  }
  raf = requestAnimationFrame(loop);
}
const setF = (f: number) => {
  const k = mode === 'source' ? 'srcFrame' : 'frame';
  if ((usePlay.getState() as any)[k] !== f) usePlay.setState({ [k]: f } as any);
};
function start(m: typeof mode, t: number, rate: number) {
  cancelAnimationFrame(raf);
  mode = m;
  startT = t;
  pushDoc();
  usePlay.setState({ playing: m === 'program', srcPlaying: m === 'source', rate, dropped: 0 });
  void player.play(t, rate, cur()!.s.id).then(() => {
    cancelAnimationFrame(raf);
    if (usePlay.getState().playing || usePlay.getState().srcPlaying) raf = requestAnimationFrame(loop);
  });
}
export function play(m: typeof mode = ui().focus === 'source' && ui().source ? 'source' : 'program', rate = 1) {
  const x = m === 'source' ? sourceSeq() : { s: seq() };
  if (!x) return;
  let f = m === 'source' ? usePlay.getState().srcFrame : playhead();
  const d = seqDuration(x.s);
  if (!d) return;
  if (f >= d - 1 && rate > 0) f = ui().loop && x.s.markIn != null ? x.s.markIn : 0;
  start(m, f / fpsVal(x.s.fps), rate);
}
export function pause() {
  cancelAnimationFrame(raf);
  player.stop();
  const was = usePlay.getState();
  usePlay.setState({ playing: false, srcPlaying: false, rate: 1 });
  meter = null;
  meterSubs.forEach((k) => k(null));
  if (was.srcPlaying) views.source?.refresh();
  else {
    views.program?.refresh();
    views.multi?.refresh();
  }
}
export const isPlaying = () => usePlay.getState().playing || usePlay.getState().srcPlaying;
export function toggle(m?: typeof mode) {
  isPlaying() ? pause() : play(m);
}
/** J-K-L shuttle */
export function shuttle(dir: number) {
  const P = usePlay.getState(),
    on = isPlaying(),
    r = on ? P.rate : 0;
  let n = dir > 0 ? (r <= 0 ? 1 : Math.min(8, r * 2)) : r >= 0 ? -1 : Math.max(-8, r * 2);
  if (on && ((dir > 0 && r < 0) || (dir < 0 && r > 0))) n = dir;
  play(mode && ui().focus === 'source' && ui().source ? 'source' : 'program', n);
}
let scrubT = 0;
export function seek(f: number, scrubSound = false) {
  f = Math.max(0, Math.round(f));
  if (usePlay.getState().playing) {
    usePlay.setState({ frame: f });
    start('program', f / fpsVal(seq().fps), usePlay.getState().rate);
    return;
  }
  if (usePlay.getState().srcPlaying) pause();
  usePlay.setState({ frame: f });
  mode = 'program';
  views.program?.refresh();
  views.multi?.refresh();
  if (scrubSound && performance.now() - scrubT > 70) {
    scrubT = performance.now();
    pushDoc();
    void player.play(f / fpsVal(seq().fps), 1, seq().id, 3600);
  }
}
export function seekSource(f: number) {
  if (isPlaying()) pause();
  usePlay.setState({ srcFrame: Math.max(0, Math.round(f)) });
  views.source?.refresh();
}
let docT: any = 0,
  lastP: any = null,
  lastS: any = null,
  lastU: any = null;
/** Redraw whenever anything that affects the picture or sound changes. */
export function watch() {
  return useStore.subscribe((s) => {
    const uk = [
      s.ui.previewScale,
      s.ui.useProxies,
      s.ui.compare && s.ui.sel[0],
      s.ui.source,
      s.ui.multiview,
      s.ui.maskView,
      s.ui.maskView !== 'off' && [s.ui.selMask, s.ui.overlay, s.ui.sel[0]].join('/'),
    ].join();
    if (s.project === lastP && s.status === lastS && uk === lastU) return;
    lastP = s.project;
    lastS = s.status;
    lastU = uk;
    if (isPlaying()) {
      clearTimeout(docT);
      docT = setTimeout(pushDoc, 40);
      if (views.program) views.program.drawn = -1;
    } else {
      views.program?.refresh();
      views.source?.refresh();
      views.multi?.refresh();
    }
  });
}
