import type { ID, Media } from '../core/types';
import { edit, patchMedia, proj, setStatus, setUI, toast, ui, useStore, Job } from '../core/store';
import { mediaDuration } from '../core/factory';
import { uid } from '../core/time';
import { loadStill, openVideo, readBytes, needsRaw, isHdr } from './readers';
import { EncodedPacketSink, VideoSampleSink } from 'mediabunny';
export const call = (c: string, ...a: any[]) => window.rw.call(c, ...a);
export const jobSet = (j: Partial<Job> & { id: string }) =>
  useStore.setState((s) => ({
    jobs: s.jobs.some((x) => x.id === j.id)
      ? s.jobs.map((x) => (x.id === j.id ? { ...x, ...j } : x))
      : [...s.jobs, { kind: '', label: '', progress: 0, state: 'wait', ...j } as Job],
  }));
export const jobDrop = (id: string) => useStore.setState((s) => ({ jobs: s.jobs.filter((j) => j.id !== id) }));
export async function runJob(kind: string, label: string, m: Media, opts: any = {}, quiet = false): Promise<any> {
  const id = uid();
  jobSet({ id, kind, label, mediaId: m.id, state: 'wait' });
  try {
    const r = await call('media:job', { id, kind, file: m.path, stream: m.audioStream, duration: m.duration, opts });
    jobDrop(id);
    return r;
  } catch (e: any) {
    if (/Cancelled/.test(e.message)) jobDrop(id);
    else {
      jobSet({ id, state: 'error', error: e.message });
      if (!quiet) toast(`${label} failed: ${e.message}`, 'error');
    }
    throw e;
  }
}
let encP: Promise<Record<string, boolean>> | null = null;
export const encoders = () => (encP ??= call('sys:encoders'));
export async function hwEncoder(): Promise<string | undefined> {
  const e = await encoders();
  return ['h264_nvenc', 'h264_amf', 'h264_qsv'].find((x) => e[x]);
}
/** Background preparation: sound cache, waveform, and a proxy when the original is hard to play. */
export async function prepare(m: Media) {
  if (!m.path || m.kind === 'image' || m.sequenceId) return;
  const jobs: Promise<any>[] = [];
  if (m.hasAudio)
    jobs.push(
      runJob('audio', `Preparing sound for ${m.name}`, m)
        .then((r) => setStatus(m.id, r))
        .catch(() => 0),
    );
  if (
    m.kind === 'video' &&
    (needsRaw(m) || m.height > 1440 || isHdr(m)) &&
    !m.hasAlpha &&
    proj().media[m.id] &&
    ui().useProxies &&
    m.duration > 1
  )
    jobs.push(makeProxy(m, true));
  await Promise.all(jobs);
}
export const makeProxy = async (m: Media, quiet = false) => {
  try {
    const r = await runJob('proxy', `Making a proxy for ${m.name}`, m, { height: 720, encoder: await hwEncoder() }, quiet);
    setStatus(m.id, r);
  } catch {
    /* reported by runJob */
  }
};
export async function importFiles(paths: string[], bin = ui().bin): Promise<ID[]> {
  const files: string[] = await call('fs:expand', paths),
    added: Media[] = [],
    bad: string[] = [];
  const have = new Map(
      Object.values(proj().media)
        .filter((m) => m.path)
        .map((m) => [m.path, m.id]),
    ),
    ids: ID[] = [];
  for (const f of files) {
    if (/\.(srt|vtt|cube|mppro|rwproj|txt|json|xml|db|ini|ds_store)$/i.test(f)) continue;
    if (have.has(f)) {
      ids.push(have.get(f)!);
      continue;
    }
    try {
      const i = await call('media:probe', f);
      const m: Media = { ...i, id: uid(), bin, audioStream: 0, inputTransform: 'auto' };
      added.push(m);
      ids.push(m.id);
    } catch (e: any) {
      bad.push(`${f.split(/[\\/]/).pop()}: ${e.message}`);
    }
  }
  if (added.length) {
    edit(added.length === 1 ? `Import ${added[0].name}` : `Import ${added.length} files`, (p) => {
      for (const m of added) p.media[m.id] = m;
    });
    added.forEach((m) => void prepare(m));
    setUI({ selMedia: added.length === 1 ? [added[0].id] : [] });
  }
  if (bad.length)
    toast(
      bad.length === 1 ? `Could not import ${bad[0]}` : `${bad.length} files could not be imported. First: ${bad[0]}`,
      'error',
    );
  return ids;
}
export async function importDialog() {
  const f = await call('dlg:open', {
    title: 'Import media',
    properties: ['openFile', 'multiSelections'],
    filters: [
      {
        name: 'Media',
        extensions: [
          'mp4',
          'mov',
          'mkv',
          'webm',
          'avi',
          'm4v',
          'mts',
          'm2ts',
          'ts',
          'mxf',
          'wmv',
          'flv',
          'mpg',
          'mpeg',
          '3gp',
          'ogv',
          'mp3',
          'wav',
          'aac',
          'm4a',
          'flac',
          'ogg',
          'opus',
          'wma',
          'aiff',
          'aif',
          'png',
          'jpg',
          'jpeg',
          'webp',
          'gif',
          'bmp',
          'tif',
          'tiff',
          'heic',
          'avif',
          'psd',
          'exr',
          'dpx',
          'tga',
        ],
      },
      { name: 'All files', extensions: ['*'] },
    ],
  });
  if (f.length) await importFiles(f);
}
/** On project open: find what is missing, prepare the rest. */
export async function checkMedia() {
  const l = Object.values(proj().media).filter((m) => m.path),
    ok: boolean[] = await call(
      'fs:exists',
      l.map((m) => m.path),
    );
  const miss = l.filter((_, i) => !ok[i]);
  l.forEach((m, i) => {
    setStatus(m.id, { offline: !ok[i] });
    if (ok[i]) void prepare(m);
  });
  if (miss.length) setUI({ dialog: { type: 'relink' } });
  const mt = l.filter((m) => m.mattes?.length),
    okm: boolean[] = mt.length
      ? await call(
          'fs:exists',
          mt.flatMap((m) => m.mattes!.map((x) => x.path)),
        )
      : [];
  let k = 0,
    lost = 0;
  for (const m of mt) {
    const keep = m.mattes!.filter(() => okm[k++]);
    if (keep.length !== m.mattes!.length) {
      lost++;
      patchMedia(m.id, { mattes: keep });
    }
  }
  if (lost)
    toast(`Background removal for ${lost} clip${lost > 1 ? 's' : ''} must be made again, because the cache was cleared`, 'error');
  await checkSides();
}
/** Selections and erased areas whose files are gone keep their clicks, so they can be made again. */
async function checkSides() {
  const { sides } = await import('../core/share'),
    l = sides(proj());
  if (!l.length) return;
  const paths = l.flatMap(([, x]) => [x.path, x.hole || x.path]),
    ok: boolean[] = await call('fs:exists', paths),
    gone = new Set(paths.filter((_, i) => !ok[i]));
  if (!gone.size) return;
  edit('Missing selections', (p) => {
    for (const s of Object.values(p.sequences))
      for (const t of s.tracks)
        for (const c of t.clips) {
          for (const m of c.masks) if (m.sel?.path && gone.has(m.sel.path)) m.sel.path = undefined;
          if (c.erase && (gone.has(c.erase.path) || gone.has(c.erase.hole))) c.erase = undefined;
        }
  });
  toast('Some selections must be made again, because the cache was cleared', 'error');
}
export async function relink(id: ID, path: string) {
  const old = proj().media[id],
    i = await call('media:probe', path);
  edit(`Relink ${old.name}`, (p) => {
    p.media[id] = { ...p.media[id], ...i, id, name: old.name, bin: old.bin, inputTransform: old.inputTransform };
  });
  patchMedia(id, { path });
  setStatus(id, { offline: false, pcm: undefined, peaks: undefined, proxy: undefined, clean: undefined });
  void prepare(proj().media[id]);
}

// ---- waveforms ---------------------------------------------------------------
const peaks = new Map<string, Int8Array | null>();
let redraw = () => {};
export const onAssets = (f: () => void) => {
  redraw = f;
};
export function getPeaks(path?: string): Int8Array | null {
  if (!path) return null;
  const p = peaks.get(path);
  if (p !== undefined) return p;
  peaks.set(path, null);
  readBytes(path)
    .then((b) => {
      peaks.set(path, new Int8Array(b.buffer, b.byteOffset, b.byteLength));
      redraw();
    })
    .catch(() => peaks.delete(path));
  return null;
}
// ---- thumbnails ---------------------------------------------------------------
interface Strip {
  step: number;
  got: Map<number, ImageBitmap | null>;
}
const strips = new Map<string, Strip>();
const queue: { k: string; run: () => Promise<void> }[] = [];
let busy = 0;
const TH = 68;
const pump = () => {
  while (busy < 2 && queue.length) {
    const j = queue.pop()!;
    busy++;
    j.run()
      .catch(() => 0)
      .finally(() => {
        busy--;
        pump();
        redraw();
      });
  }
  if (queue.length > 160) queue.splice(0, queue.length - 160);
};
async function grab(m: Media, t: number): Promise<ImageBitmap | null> {
  if (m.kind === 'image') {
    const f = await loadStill(m);
    return createImageBitmap(f.bmp!, { resizeHeight: TH * 2, resizeQuality: 'medium' });
  }
  const st = useStore.getState().status[m.id];
  const path = st?.proxy || (!needsRaw(m) ? m.path : '');
  if (path) {
    const o = await openVideo(path),
      off = st?.proxy ? 0 : m.startTime,
      pk = await new EncodedPacketSink(o.track).getKeyPacket(t + off + 0.01),
      s = await new VideoSampleSink(o.track).getSample(pk ? Math.max(pk.timestamp, 0) : t + off);
    if (!s) return null;
    const h = TH * 2,
      w = Math.round((h * s.displayWidth) / s.displayHeight),
      c = new OffscreenCanvas(w, h);
    s.draw(c.getContext('2d')!, 0, 0, w, h);
    s.close();
    return c.transferToImageBitmap();
  }
  const b = await call('media:still', m.path, t, TH * 2, 'jpg');
  return createImageBitmap(new Blob([b], { type: 'image/jpeg' }));
}
/** Nearest available thumbnail; missing ones are fetched in the background. */
export function thumb(m: Media, t: number, stepWanted: number): ImageBitmap | null {
  if (m.sequenceId || m.kind === 'audio') return null;
  const dur = mediaDuration(proj(), m);
  const step = m.kind === 'image' ? 1e9 : 2 ** Math.ceil(Math.log2(Math.max(0.5, stepWanted))),
    key = `${m.id}|${m.path}|${step}`;
  let s = strips.get(key);
  if (!s) strips.set(key, (s = { step, got: new Map() }));
  const i = Math.max(0, Math.floor(Math.min(t, dur) / step)),
    e = s.got.get(i);
  if (e) return e;
  if (e === undefined && !useStore.getState().status[m.id]?.offline) {
    s.got.set(i, null);
    queue.push({
      k: key,
      run: async () => {
        const b = await grab(m, m.kind === 'image' ? 0 : Math.min(i * step + 0.05, Math.max(0, dur - 0.05))).catch(() => null);
        if (b) s!.got.set(i, b);
      },
    });
    pump();
  }
  for (let d = 1; d < 40; d++) {
    const q = s.got.get(i - d) || s.got.get(i + d);
    if (q) return q;
  }
  return null;
}
export const clearThumbs = (id: ID) => {
  for (const k of strips.keys()) if (k.startsWith(id + '|')) strips.delete(k);
};
