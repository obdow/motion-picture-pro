import type { Clip, ID, Sequence, Word } from './types';
import * as O from './ops';
import { editSeq, proj, seq, useStore, patchMedia, toast, setSel } from './store';
import { fpsVal, speedIntegral, uid, isAnim } from './time';
import { defCaptionStyle, defText, newClip, newTrack } from './factory';
import { call, jobDrop, jobSet } from '../media/library';
/** A spoken word where it is heard on the timeline. */
export interface TWord extends Word {
  clip: ID;
  f0: number;
  f1: number;
}
export function timelineWords(s: Sequence, trackId?: ID): TWord[] {
  const fps = fpsVal(s.fps),
    out: TWord[] = [],
    p = proj();
  for (const t of s.tracks) {
    if (t.kind !== 'audio' || (trackId ? t.id !== trackId : t.muted)) continue;
    for (const c of t.clips) {
      const tr = c.mediaId && p.media[c.mediaId]?.transcript;
      if (!tr || !c.enabled || c.reverse) continue;
      const span = speedIntegral(c.speed, c.dur) / fps,
        to = (sec: number) => {
          const x = (sec - c.srcIn) * fps;
          if (!isAnim(c.speed)) return x / (c.speed || 1);
          let lo = 0,
            hi = c.dur;
          for (let i = 0; i < 20; i++) {
            const m = (lo + hi) / 2;
            speedIntegral(c.speed, m) < x ? (lo = m) : (hi = m);
          }
          return lo;
        };
      for (const w of tr.words) {
        const m = (w.t0 + w.t1) / 2;
        if (m < c.srcIn || m >= c.srcIn + span) continue;
        out.push({ ...w, clip: c.id, f0: c.start + Math.max(0, to(w.t0)), f1: c.start + Math.min(c.dur, to(w.t1)) });
      }
    }
  }
  return out.sort((a, b) => a.f0 - b.f0);
}
export interface CapOpts {
  maxChars: number;
  maxWords: number;
  gap: number;
  minDur: number;
}
/** Group words into readable captions, breaking at pauses, sentence ends and length limits. */
export function group(ws: TWord[], fps: number, o: CapOpts, who?: (w: TWord) => number): TWord[][] {
  const out: TWord[][] = [];
  let cur: TWord[] = [],
    n = 0;
  for (const w of ws) {
    const l = cur[cur.length - 1];
    if (
      l &&
      ((who && who(w) !== who(l)) ||
        w.f0 - l.f1 > o.gap * fps ||
        n + w.w.length + 1 > o.maxChars ||
        cur.length >= o.maxWords ||
        (/[.!?…]$/.test(l.w) && n > o.maxChars * 0.25) ||
        (/[,;:]$/.test(l.w) && n > o.maxChars * 0.7))
    ) {
      out.push(cur);
      cur = [];
      n = 0;
    }
    cur.push(w);
    n += w.w.length + 1;
  }
  if (cur.length) out.push(cur);
  return out;
}
/** Put the name in front whenever the voice changes. */
export function nameSpeakers(gs: TWord[][], who: (w: TWord) => number, name: (w: TWord) => string): TWord[][] {
  let last = -2;
  return gs.map((g) => {
    const k = who(g[0]);
    if (k === last || k < 0) return g;
    last = k;
    return [...`${name(g[0])}:`.split(/\s+/).map((w) => ({ ...g[0], w, f1: g[0].f0 })), ...g];
  });
}
export const capTrack = (s: Sequence) => s.tracks.find((t) => t.kind === 'caption');
export function writeCaptions(groups: TWord[][], label = 'Create captions') {
  editSeq(label, (s) => {
    const fps = fpsVal(s.fps);
    let t = capTrack(s);
    if (!t) {
      t = newTrack('caption', 'Captions');
      t.caption = defCaptionStyle();
      const k = Math.min(s.width, s.height) / 1080;
      t.caption.size = Math.round(t.caption.size * k);
      s.tracks.push(t);
      O.normalizeTracks(s);
      t = capTrack(s)!;
    }
    t.clips = groups.map((g, i) => {
      const a = Math.round(g[0].f0),
        nx = groups[i + 1] ? Math.round(groups[i + 1][0].f0) : Infinity,
        b = Math.min(
          nx,
          Math.max(
            a + Math.round(0.6 * fps),
            Math.round(g[g.length - 1].f1 + 0.18 * fps),
            nx - g[g.length - 1].f1 < 0.4 * fps ? nx : 0,
          ),
        );
      return cap(
        a,
        Math.max(1, b - a),
        g.map((w) => ({ w: w.w, t0: (w.f0 - a) / fps, t1: (w.f1 - a) / fps })),
      );
    });
  });
}
const cap = (start: number, dur: number, words: Word[], text?: string): Clip => {
  const tx = text ?? words.map((w) => w.w).join(' ');
  return newClip('caption', start, dur, { name: 'Caption', words: words.length ? words : undefined, text: defText(tx) });
};
/** Retime word marks when caption text is edited by hand. */
export function setCaptionText(id: ID, text: string) {
  editSeq(
    'Edit caption',
    (s) => {
      const f = O.find(s, id);
      if (!f?.clip.text) return;
      const c = f.clip,
        fps = fpsVal(s.fps),
        ws = text.split(/\s+/).filter(Boolean),
        old = c.words || [];
      c.text!.text = text;
      if (ws.length === old.length) c.words = old.map((w, i) => ({ ...w, w: ws[i] }));
      else {
        const a = old[0]?.t0 ?? 0,
          b = old.at(-1)?.t1 ?? c.dur / fps,
          n = ws.reduce((x, w) => x + w.length + 1, 0) || 1;
        let k = 0;
        c.words = ws.map((w) => {
          const t0 = a + ((b - a) * k) / n;
          k += w.length + 1;
          return { w, t0, t1: a + ((b - a) * (k - 1)) / n };
        });
      }
    },
    true,
  );
}
export async function transcribe(ids: ID[], model: string, language = '') {
  for (const id of ids) {
    const m = proj().media[id],
      pcm = useStore.getState().status[id]?.pcm;
    if (!m || !pcm) {
      toast(`The sound for ${m?.name || 'a clip'} is still being prepared`, 'error');
      continue;
    }
    const j = uid();
    jobSet({ id: j, kind: 'asr', label: `Transcribing ${m.name}`, state: 'run', progress: 0, mediaId: id });
    try {
      const words = await call('speech:transcribe', { id: j, model, pcm, language });
      patchMedia(id, { transcript: { model, words } });
      useStore.setState({ dirty: true });
      if (!words.length) toast(`No speech was found in ${m.name}`);
    } catch (e: any) {
      toast(`Transcription failed: ${e.message}`, 'error');
    }
    jobDrop(j);
  }
}
/** Text-based editing: drop the footage behind the chosen words. */
export function cutWords(ws: TWord[], idx: Set<number>) {
  const s = seq(),
    fps = fpsVal(s.fps),
    r: [number, number][] = [];
  const l = [...idx].sort((a, b) => a - b);
  for (let i = 0; i < l.length;) {
    let j = i;
    while (j + 1 < l.length && l[j + 1] === l[j] + 1) j++;
    const a = ws[l[i]],
      b = ws[l[j]],
      pv = ws[l[i] - 1],
      nx = ws[l[j] + 1];
    const st = pv && a.f0 - pv.f1 < fps * 2 ? (pv.f1 + a.f0) / 2 : a.f0 - 0.05 * fps,
      en = nx && nx.f0 - b.f1 < fps * 2 ? (nx.f0 + b.f1) / 2 : b.f1 + 0.1 * fps;
    r.push([Math.max(0, Math.round(st)), Math.round(en)]);
    i = j + 1;
  }
  if (!r.length) return;
  editSeq(idx.size > 1 ? `Cut ${idx.size} words` : 'Cut word', (q) => O.extractMany(q, r));
  setSel([]);
}
export const FILLERS = /^(um+|uh+|uhm+|erm*|er|ah+|hm+|mm+|mhm)[.,!?…]*$/i;
const ts = (sec: number, sep: string) => {
  const ms = Math.round(sec * 1000),
    p = (n: number, l = 2) => String(n).padStart(l, '0');
  return `${p(Math.floor(ms / 3600000))}:${p(Math.floor(ms / 60000) % 60)}:${p(Math.floor(ms / 1000) % 60)}${sep}${p(ms % 1000, 3)}`;
};
export function toSrt(s: Sequence, vtt = false, off = 0): string {
  const t = capTrack(s),
    fps = fpsVal(s.fps);
  if (!t) return '';
  const l = t.clips
    .filter((c) => O.end(c) > off)
    .map(
      (c, i) =>
        `${vtt ? '' : i + 1 + '\n'}${ts(Math.max(0, c.start - off) / fps, vtt ? '.' : ',')} --> ${ts((O.end(c) - off) / fps, vtt ? '.' : ',')}\n${c.text!.text}\n`,
    );
  return (vtt ? 'WEBVTT\n\n' : '') + l.join('\n');
}
export function parseSrt(x: string): { a: number; b: number; t: string }[] {
  const T = (q: string) => {
    const m = /(?:(\d+):)?(\d+):(\d+)[.,](\d+)/.exec(q);
    return m ? (+(m[1] || 0) * 60 + +m[2]) * 60 + +m[3] + +`0.${m[4]}` : 0;
  };
  const o: { a: number; b: number; t: string }[] = [];
  for (const bl of x
    .replace(/\r/g, '')
    .replace(/^\ufeff/, '')
    .split(/\n\n+/)) {
    const ls = bl.split('\n'),
      i = ls.findIndex((l) => l.includes('-->'));
    if (i < 0) continue;
    const [a, b] = ls[i].split('-->'),
      t = ls
        .slice(i + 1)
        .join('\n')
        .replace(/<[^>]+>/g, '')
        .trim();
    if (t) o.push({ a: T(a), b: T(b), t });
  }
  return o;
}
export function importSrt(text: string) {
  const l = parseSrt(text);
  if (!l.length) return toast('No captions were found in that file', 'error');
  editSeq('Import captions', (s) => {
    const fps = fpsVal(s.fps);
    let t = capTrack(s);
    if (!t) {
      t = newTrack('caption', 'Captions');
      s.tracks.push(t);
      O.normalizeTracks(s);
      t = capTrack(s)!;
    }
    let e = 0;
    t.clips = l.map((c) => {
      const a = Math.max(e, Math.round(c.a * fps)),
        b = Math.max(a + 1, Math.round(c.b * fps));
      e = b;
      const ws = c.t.split(/\s+/),
        n = ws.reduce((x, w) => x + w.length + 1, 0),
        D = (b - a) / fps;
      let k = 0;
      return cap(
        a,
        b - a,
        ws.map((w) => {
          const t0 = (D * k) / n;
          k += w.length + 1;
          return { w, t0, t1: (D * (k - 1)) / n };
        }),
        c.t,
      );
    });
  });
  toast(`Imported ${l.length} captions`, 'ok');
}
export function addCaption(at: number) {
  let id = '';
  editSeq('Add caption', (s) => {
    let t = capTrack(s);
    if (!t) {
      t = newTrack('caption', 'Captions');
      s.tracks.push(t);
      O.normalizeTracks(s);
      t = capTrack(s)!;
    }
    const d = Math.round(2 * fpsVal(s.fps)),
      nx = t.clips.find((c) => O.end(c) > at);
    const c = cap(at, nx ? Math.min(d, Math.max(1, nx.start - at)) : d, [], 'New caption');
    if (nx && nx.start <= at) return;
    t.clips.push(c);
    O.sortTrack(t);
    id = c.id;
  });
  return id;
}
