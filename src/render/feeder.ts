import type { Project, Sequence } from '../core/types';
import type { MediaStatus } from '../core/store';
import { fpsVal } from '../core/time';
import {
  AnyReader,
  Frame,
  loadStill,
  makeReader,
  markBad,
  needsRaw,
  ReverseReader,
  StreamReader,
  WebReader,
} from '../media/readers';
import type { Getter, Got } from './compositor';
import { needs, Need } from './plan';
interface Slot {
  r: AnyReader;
  sig: string;
  used: number;
  second?: AnyReader;
}
export interface FeedOpts {
  status: Record<string, MediaStatus>;
  proxies: boolean;
  full: boolean;
  maxH?: number;
}
/** Keeps one decoder per visible clip and hands the compositor the frames it asks for. */
export class Feeder {
  private slots = new Map<string, Slot>();
  private stills = new Map<string, Frame>();
  private n = 0;
  errors = new Map<string, string>();
  constructor(private limit = 22) {}
  private slot(d: Need, o: FeedOpts): Slot {
    if (d.file) {
      const sig = `${d.file.path}|${d.clip.reverse}`;
      let s = this.slots.get(d.key);
      if (s && s.sig !== sig) {
        s.r.dispose();
        this.slots.delete(d.key);
        s = undefined;
      }
      if (!s) {
        const f = fpsVal(d.media.fps) || 30,
          w = new WebReader(d.file.path, -d.file.a, 1 / f);
        s = { r: d.clip.reverse ? new ReverseReader(w, f) : w, sig, used: 0 };
        this.slots.set(d.key, s);
      }
      s.used = ++this.n;
      return s;
    }
    const st = o.status[d.media.id],
      proxy = o.proxies && !o.full ? st?.proxy : undefined,
      sig = `${d.media.path}|${proxy || ''}|${d.clip.reverse}|${o.full}|${needsRaw(d.media)}|${needsRaw(d.media) && !proxy ? o.maxH : ''}|${d.media.duration}`;
    let s = this.slots.get(d.key);
    if (s && s.sig !== sig) {
      s.r.dispose();
      s.second?.dispose();
      this.slots.delete(d.key);
      s = undefined;
    }
    if (!s) {
      s = { r: makeReader(d.media, { proxy, full: o.full, maxH: o.maxH, reverse: d.clip.reverse }), sig, used: 0 };
      this.slots.set(d.key, s);
    }
    s.used = ++this.n;
    return s;
  }
  private trim() {
    if (this.slots.size <= this.limit) return;
    const l = [...this.slots].sort((a, b) => a[1].used - b[1].used);
    for (const [k, s] of l.slice(0, this.slots.size - this.limit)) {
      s.r.dispose();
      s.second?.dispose();
      this.slots.delete(k);
    }
  }
  /** Second frame and mix amount for frame blending on slowed clips. */
  private pair(d: Need, r: AnyReader, a: Frame): Got {
    if (d.next && r instanceof StreamReader && r.q.length > 1 && r.q[0] === a) {
      const b = r.q[1];
      return { a, b, mix: Math.max(0, Math.min(1, (d.t - a.ts) / Math.max(1e-6, b.ts - a.ts))) };
    }
    return { a, mix: 0 };
  }
  async exact(p: Project, s: Sequence, f: number, o: FeedOpts): Promise<Getter> {
    const got = new Map<string, Got>();
    await Promise.all(
      needs(p, s, f).map(async (d) => {
        if (o.status[d.media.id]?.offline) return;
        try {
          if (d.media.kind === 'image' && !d.file) {
            got.set(d.key, { a: await loadStill(d.media), mix: 0 });
            return;
          }
          let sl = this.slot(d, o),
            a: Frame | null;
          try {
            a = await sl.r.at(d.t);
          } catch (e) {
            if (d.file || needsRaw(d.media) || (o.proxies && !o.full && o.status[d.media.id]?.proxy)) throw e;
            markBad(d.media);
            sl = this.slot(d, o);
            a = await sl.r.at(d.t);
          }
          if (a) {
            if (d.next && sl.r instanceof StreamReader)
              for (let i = 0; i < 100 && sl.r.q.length < 2 && !sl.r.eof; i++) await new Promise((r) => setTimeout(r, 4));
            got.set(d.key, this.pair(d, sl.r, a));
          }
          this.errors.delete(d.media.id);
        } catch (e: any) {
          this.errors.set(d.media.id, String(e?.message || e));
          if (o.full) throw new Error(`Could not read ${d.media.name}: ${e?.message || e}`);
        }
      }),
    );
    this.trim();
    return (k) => got.get(k) || null;
  }
  /** Non-blocking: whatever is decoded right now. */
  now(p: Project, s: Sequence, f: number, o: FeedOpts): { get: Getter; ready: boolean; complete: boolean } {
    const got = new Map<string, Got>();
    let ready = true,
      complete = true;
    for (const d of needs(p, s, f)) {
      if (o.status[d.media.id]?.offline) continue;
      if (d.media.kind === 'image' && !d.file) {
        const x = this.stills.get(d.media.path);
        if (x) got.set(d.key, { a: x, mix: 0 });
        else {
          ready = false;
          void loadStill(d.media)
            .then((v) => this.stills.set(d.media.path, v))
            .catch(() => 0);
        }
        continue;
      }
      const sl = this.slot(d, o);
      sl.r.want(d.t);
      const a = sl.r.take(d.t);
      if (!sl.r.settled(d.t)) complete = false;
      if (a) got.set(d.key, this.pair(d, sl.r, a));
      else if (!(sl.r instanceof StreamReader && sl.r.error)) ready = false;
      else if (!d.file && !needsRaw(d.media)) markBad(d.media);
    }
    this.trim();
    return { get: (k) => got.get(k) || null, ready, complete };
  }
  preroll(p: Project, s: Sequence, f: number, o: FeedOpts, secs = 0.9) {
    const a = f + 1,
      b = f + Math.ceil(secs * fpsVal(s.fps)),
      cur = new Set(needs(p, s, f).map((d) => d.key));
    for (const t of s.tracks)
      if (t.kind === 'video' && !t.muted) {
        const st = [
          ...t.clips.map((c) => c.start),
          ...t.transitions.flatMap((x) => {
            const r = x.right && t.clips.find((c) => c.id === x.right);
            return r ? [r.start - Math.floor(x.dur / 2)] : [];
          }),
        ];
        for (const e of st)
          if (e >= a && e <= b)
            for (const d of needs(p, s, e))
              if (!cur.has(d.key)) {
                if (d.media.kind === 'image' && !d.file)
                  void loadStill(d.media)
                    .then((v) => this.stills.set(d.media.path, v))
                    .catch(() => 0);
                else if (!o.status[d.media.id]?.offline) {
                  const sl = this.slot(d, o);
                  sl.r.want(d.t);
                }
              }
      }
  }
  release() {
    for (const s of this.slots.values()) {
      s.r.dispose();
      s.second?.dispose();
    }
    this.slots.clear();
  }
}
