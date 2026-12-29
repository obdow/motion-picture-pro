import type { AudioFx, CaptionStyle, Clip, Effect, Grade, ID, Lut, Media, Sequence, Transition } from './types';
import * as O from './ops';
import { edit, editSeq, playhead, proj, seq, setSel, setStatus, setUI, toast, ui, useStore } from './store';
import { newTrack } from './factory';
import { fpsVal, isAnim, uid } from './time';
import { call, importFiles, jobDrop, jobSet, prepare } from '../media/library';
import { fromXmeml, settle, toXmeml } from './xmeml';
import { create } from 'zustand';
import { capTrack } from './captions';
import { views } from '../render/engine';
const deep = <T>(x: T): T => JSON.parse(JSON.stringify(x));
// ---- exchange with other editors -------------------------------------------------
export async function exportXml() {
  const s = seq();
  if (!O.allClips(s).length) return toast('This sequence is empty', 'error');
  const { xml, report } = toXmeml(proj(), s);
  const f = await call('dlg:save', {
    title: 'Export timeline for Premiere or Resolve',
    defaultPath: `${s.name}.xml`,
    filters: [{ name: 'Final Cut Pro 7 XML', extensions: ['xml'] }],
  });
  if (!f) return;
  await call('fs:write', f, xml);
  setUI({
    dialog: {
      type: 'report',
      data: {
        title: 'Timeline exported',
        lines: [
          `${report.clips} clips were written with their cuts, positions, speed, volume and dissolves.`,
          'In Premiere use File, Import. In Resolve use File, Import, Timeline.',
        ],
        skip: report.skipped,
        skipTitle: 'Not carried over',
      },
    },
  });
}
export async function importXml(path?: string) {
  const f =
    path ||
    (
      await call('dlg:open', {
        title: 'Import timeline',
        properties: ['openFile'],
        filters: [{ name: 'Final Cut Pro 7 XML', extensions: ['xml'] }],
      })
    )[0];
  if (!f) return;
  try {
    const x = fromXmeml(await call('fs:read', f)),
      list = [...x.files],
      ok: boolean[] = await call(
        'fs:exists',
        list.map(([, q]) => q.path),
      ),
      here = f.slice(0, f.length - f.split(/[\\/]/).pop()!.length);
    const ids = new Map<string, ID>(),
      gone: Media[] = [];
    for (let i = 0; i < list.length; i++) {
      const [k, q] = list[i];
      let p = q.path;
      if (!ok[i]) {
        const near = here + p.split(/[\\/]/).pop();
        if ((await call('fs:exists', [near]))[0]) p = near;
        else {
          const m: Media = {
            id: uid(),
            name: q.name,
            kind: q.video ? 'video' : 'audio',
            path: q.path,
            bin: '',
            duration: q.dur,
            width: q.w,
            height: q.h,
            fps: q.fps,
            rotation: 0,
            codec: '',
            pixFmt: '',
            bitDepth: 8,
            hasAlpha: false,
            color: { trc: 'bt709', prim: 'bt709', matrix: 'bt709', range: 'tv' },
            container: '',
            hasAudio: q.audio,
            audioCodec: '',
            channels: 2,
            audioStreams: 1,
            audioStream: 0,
            startTime: 0,
            vfr: false,
            size: 0,
            mtime: 0,
            inputTransform: 'auto',
          };
          gone.push(m);
          ids.set(k, m.id);
          continue;
        }
      }
      const r = await importFiles([p]);
      if (r[0]) ids.set(k, r[0]);
    }
    edit('Import timeline', (p) => {
      for (const m of gone) p.media[m.id] = m;
      for (const s of x.sequences) {
        p.sequences[s.id] = s;
        p.seqOrder.push(s.id);
      }
      const nm = new Map<ID, ID>();
      for (const s of x.sequences)
        for (const t of s.tracks) {
          for (const c of t.clips) {
            const k = c.mediaId!;
            if (k.startsWith('file:')) c.mediaId = ids.get(k.slice(5));
            else {
              const sid = k.slice(4);
              let mid = nm.get(sid);
              if (!mid) {
                const q = O.seqMedia(p.sequences[sid]);
                p.media[q.id] = q;
                nm.set(sid, (mid = q.id));
              }
              c.mediaId = mid;
            }
          }
          t.clips = t.clips.filter((c) => c.mediaId && p.media[c.mediaId]);
        }
      for (const s of x.sequences) settle(p as any, s);
      p.active = x.sequences[x.sequences.length - 1].id;
    });
    gone.forEach((m) => setStatus(m.id, { offline: true }));
    setSel([]);
    const n = x.sequences.reduce((a, s) => a + O.allClips(s).length, 0);
    setUI({
      dialog: gone.length
        ? { type: 'relink' }
        : {
            type: 'report',
            data: {
              title: 'Timeline imported',
              lines: [`${n} clips in ${x.sequences.length} sequence${x.sequences.length > 1 ? 's' : ''}.`],
              skip: x.notes,
              skipTitle: 'Worth checking',
            },
          },
    });
    return n;
  } catch (e: any) {
    toast(`Could not import the timeline: ${e.message}`, 'error');
  }
}
// ---- collect files -----------------------------------------------------------------
/** Copy the project and its media into one folder. The open project keeps using the originals. */
/** Selections and erased areas are files too. */
export const sides = (p: any): [string, any][] =>
  Object.values(p.sequences).flatMap((s: any) =>
    s.tracks.flatMap((t: any) =>
      t.clips.flatMap((c: any) => [
        ...c.masks.filter((m: any) => m.sel?.path).map((m: any) => [`${c.id}@${m.id}`, m.sel]),
        ...(c.erase?.path ? [[`${c.id}@e`, c.erase]] : []),
      ]),
    ),
  );
export async function collect(usedOnly: boolean, dir?: string) {
  const p = deep(proj()),
    st = useStore.getState().status;
  dir ??= (
    await call('dlg:open', { title: 'Choose where to put the project folder', properties: ['openDirectory', 'createDirectory'] })
  )[0];
  if (!dir) return;
  const sep = dir.includes('\\') ? '\\' : '/',
    name = p.name.replace(/[<>:"/\\|?*]/g, '_') || 'Project',
    out = `${dir}${sep}${name}`;
  if (usedOnly) {
    const used = new Set<ID>(),
      walk = (sid: ID, d = 0) => {
        if (d > 10) return;
        for (const c of O.allClips(p.sequences[sid] || ({ tracks: [] } as any)))
          if (c.mediaId && !used.has(c.mediaId)) {
            used.add(c.mediaId);
            const q = p.media[c.mediaId]?.sequenceId;
            if (q) walk(q, d + 1);
          }
      };
    p.seqOrder.forEach((s) => walk(s));
    for (const k in p.media) if (!used.has(k)) delete p.media[k];
  }
  const files: { id: string; path: string }[] = [],
    miss: string[] = [];
  for (const m of Object.values(p.media)) {
    if (!m.path) continue;
    if (st[m.id]?.offline) {
      miss.push(m.name);
      continue;
    }
    files.push({ id: m.id, path: m.path });
    m.mattes?.forEach((x, i) => files.push({ id: `${m.id}#${i}`, path: x.path }));
  }
  for (const [k, x] of sides(p)) files.push({ id: k, path: x.path }, ...(x.hole ? [{ id: k + 'h', path: x.hole }] : []));
  const keep = await call(
      'fs:exists',
      files.map((f) => f.path),
    ),
    id = uid();
  jobSet({ id, kind: 'collect', label: `Copying ${files.length} files`, state: 'run', progress: 0 });
  try {
    const r = await call('collect:run', { id, dir: out, files: files.filter((_, i) => keep[i]) });
    for (const m of Object.values(p.media)) {
      if (r.map[m.id]) m.path = r.map[m.id];
      if (m.mattes) m.mattes = m.mattes.map((x, i) => ({ ...x, path: r.map[`${m.id}#${i}`] || x.path }));
    }
    for (const [k, x] of sides(p)) {
      x.path = r.map[k] || x.path;
      if (x.hole) x.hole = r.map[k + 'h'] || x.hole;
    }
    const f = `${out}${sep}${name}.mppro`;
    await call('fs:write', f, JSON.stringify({ ...p, savedWith: 'Motion Picture Pro' }));
    setUI({
      dialog: {
        type: 'report',
        data: {
          title: 'Project collected',
          lines: [
            `${r.count} files, ${(r.bytes / 1e6).toFixed(0)} MB, copied with the project. Move the whole folder anywhere and it opens with its media.`,
          ],
          skip: miss,
          skipTitle: 'Missing, so not copied',
          show: f,
        },
      },
    });
    return f;
  } catch (e: any) {
    if (!/Cancelled/.test(e.message)) toast(`Could not collect the project: ${e.message}`, 'error');
  } finally {
    jobDrop(id);
  }
}
// ---- templates ------------------------------------------------------------------------
interface TClip {
  kind: 'video' | 'audio' | 'caption';
  row: number;
  c: Clip;
}
export interface Template {
  id: ID;
  name: string;
  kind: 'clips' | 'effects' | 'captions';
  at: number;
  thumb?: string;
  clips?: TClip[];
  trans?: { kind: string; row: number; x: Transition }[];
  media?: Media[];
  seqs?: Sequence[];
  luts?: Lut[];
  w?: number;
  h?: number;
  fps?: number;
  dur?: number;
  fx?: { effects: Effect[]; grade: Grade | null; audio?: AudioFx[] };
  caption?: CaptionStyle;
}
export const useTpl = create<{ list: Template[] }>(() => ({ list: [] }));
export const loadTemplates = async () => useTpl.setState({ list: await call('tpl:get') });
const put = async (l: Template[]) => {
  useTpl.setState({ list: l });
  await call('tpl:set', l);
};
async function shot(): Promise<string> {
  const v = views.program;
  if (!v) return '';
  const c = v.canvas,
    k = 200 / Math.max(c.width, c.height),
    o = new OffscreenCanvas(Math.max(1, Math.round(c.width * k)), Math.max(1, Math.round(c.height * k)));
  o.getContext('2d')!.drawImage(c, 0, 0, o.width, o.height);
  const b = new Uint8Array(await (await o.convertToBlob({ type: 'image/jpeg', quality: 0.7 })).arrayBuffer());
  let s = '';
  b.forEach((x) => {
    s += String.fromCharCode(x);
  });
  return 'data:image/jpeg;base64,' + btoa(s);
}
const lutsOf = (cs: Clip[], ms: Media[]) => {
  const p = proj(),
    ids = new Set([...cs.map((c) => c.grade?.lut), ...ms.map((m) => m.inputLut)].filter(Boolean) as string[]);
  return [...ids].map((i) => p.luts[i]).filter(Boolean);
};
export async function saveTemplate(name: string, kind: Template['kind']) {
  const s = seq(),
    p = proj(),
    sel = new Set(ui().sel),
    t: Template = { id: uid(), name, kind, at: Date.now(), thumb: await shot() };
  if (kind === 'captions') {
    const c = capTrack(s)?.caption;
    if (!c) return toast('Add captions first', 'error');
    t.caption = deep(c);
    t.h = Math.min(s.width, s.height);
  } else if (kind === 'effects') {
    const v = s.tracks
        .filter((q) => q.kind === 'video')
        .flatMap((q) => q.clips)
        .find((c) => sel.has(c.id)),
      a = s.tracks
        .filter((q) => q.kind === 'audio')
        .flatMap((q) => q.clips)
        .find((c) => sel.has(c.id));
    if (!v && !a) return toast('Select a clip first', 'error');
    t.fx = deep({ effects: v?.effects || [], grade: v?.grade || null, audio: a?.audio.fx });
    t.luts = lutsOf(v ? [v] : [], []);
  } else {
    const items: TClip[] = [];
    t.trans = [];
    for (const k of ['video', 'audio', 'caption'] as const)
      s.tracks
        .filter((q) => q.kind === k)
        .forEach((q, row) => {
          q.clips.forEach((c) => sel.has(c.id) && items.push({ kind: k, row, c: deep(c) }));
          q.transitions.forEach((x) => {
            if ((!x.left || sel.has(x.left)) && (!x.right || sel.has(x.right))) t.trans!.push({ kind: k, row, x: deep(x) });
          });
        });
    if (!items.length) return toast('Select the clips to save first', 'error');
    const a = Math.min(...items.map((i) => i.c.start)),
      low = Math.min(...items.filter((i) => i.kind === 'video').map((i) => i.row), 99);
    items.forEach((i) => {
      i.c.start -= a;
      if (i.kind === 'video') i.row -= low === 99 ? 0 : low;
    });
    t.trans.forEach((x) => {
      if (x.kind === 'video') x.row -= low;
    });
    t.clips = items;
    t.dur = Math.max(...items.map((i) => O.end(i.c)));
    t.w = s.width;
    t.h = s.height;
    t.fps = fpsVal(s.fps);
    const md = new Map<ID, Media>(),
      sq = new Map<ID, Sequence>(),
      add = (id?: ID) => {
        const m = id && p.media[id];
        if (!m || md.has(m.id)) return;
        const { transcript, ...lean } = m;
        md.set(m.id, deep(lean as Media));
        const q = m.sequenceId && p.sequences[m.sequenceId];
        if (q && !sq.has(q.id)) {
          sq.set(q.id, deep(q));
          O.allClips(q).forEach((c) => add(c.mediaId));
        }
      };
    items.forEach((i) => add(i.c.mediaId));
    t.media = [...md.values()];
    t.seqs = [...sq.values()];
    t.luts = lutsOf([...items.map((i) => i.c), ...t.seqs.flatMap(O.allClips)], t.media);
  }
  await put([t, ...useTpl.getState().list]);
  toast(`${name} saved. It is available in every project.`, 'ok');
}
export const removeTemplate = (id: ID) => put(useTpl.getState().list.filter((t) => t.id !== id));
export const renameTemplate = (id: ID, name: string) =>
  put(useTpl.getState().list.map((t) => (t.id === id ? { ...t, name } : t)));
export function useTemplate(id: ID, at = playhead()) {
  const t = deep(useTpl.getState().list.find((q) => q.id === id));
  if (!t) return;
  if (t.kind === 'captions') {
    const s = seq();
    if (!capTrack(s)) return toast('Add captions first, then apply this style', 'error');
    editSeq('Apply caption style', (q) => {
      const k = Math.min(q.width, q.height) / (t.h || 1080);
      capTrack(q)!.caption = { ...t.caption!, size: Math.round(t.caption!.size * k) };
    });
    return;
  }
  if (t.kind === 'effects') {
    const ids = ui().sel;
    if (!ids.length) return toast('Select the clips to change first');
    edit('Apply saved effects', (p) => {
      t.luts?.forEach((l) => {
        p.luts[l.id] = l;
      });
      const s = p.sequences[p.active];
      for (const i of ids) {
        const f = O.find(s, i);
        if (!f || f.track.locked) continue;
        if (f.track.kind === 'video') {
          f.clip.effects.push(...deep(t.fx!.effects).map((e) => ({ ...e, id: uid() })));
          if (t.fx!.grade) f.clip.grade = deep(t.fx!.grade);
        } else if (f.track.kind === 'audio' && t.fx!.audio)
          f.clip.audio.fx.push(...deep(t.fx!.audio).map((e) => ({ ...e, id: uid() })));
      }
    });
    return;
  }
  const fresh: Media[] = [],
    out: ID[] = [];
  edit(`Add ${t.name}`, (p) => {
    const s = p.sequences[p.active],
      F = fpsVal(s.fps),
      r = F / (t.fps || F),
      k = Math.min(s.width, s.height) / Math.min(t.w!, t.h!),
      mm = new Map<ID, ID>(),
      sm = new Map<ID, ID>();
    t.luts?.forEach((l) => {
      p.luts[l.id] = l;
    });
    for (const q of t.seqs || []) sm.set(q.id, uid());
    for (const m of t.media || []) {
      const have = m.path && Object.values(p.media).find((x) => x.path === m.path);
      if (have) {
        mm.set(m.id, have.id);
        continue;
      }
      const n = { ...m, id: uid(), bin: '', sequenceId: m.sequenceId ? sm.get(m.sequenceId) : undefined };
      p.media[n.id] = n;
      mm.set(m.id, n.id);
      fresh.push(n);
    }
    for (const q of t.seqs || []) {
      const n = { ...q, id: sm.get(q.id)! };
      O.allClips(n).forEach((c) => {
        if (c.mediaId) c.mediaId = mm.get(c.mediaId);
      });
      p.sequences[n.id] = n;
      p.seqOrder.push(n.id);
    }
    const L = new Map<ID, ID>(),
      cid = new Map<ID, ID>(),
      len = Math.max(1, Math.round(t.dur! * r)),
      place = new Map<string, ID>();
    for (const i of t.clips!) {
      const c = i.c,
        old = c.id;
      c.id = uid();
      cid.set(old, c.id);
      if (c.mediaId) c.mediaId = mm.get(c.mediaId);
      if (c.linkId) {
        if (!L.has(c.linkId)) L.set(c.linkId, uid());
        c.linkId = L.get(c.linkId);
      }
      if (Math.abs(r - 1) > 1e-6) {
        O.scaleKeys(c, r);
        if (isAnim(c.speed)) c.speed = { k: c.speed.k.map((q) => ({ ...q, t: Math.round(q.t * r) })) };
      }
      const a = Math.round(c.start * r),
        b = Math.max(a + 1, Math.round(O.end(c) * r));
      c.start = at + a;
      c.dur = b - a;
      if (k !== 1 || s.width / s.height !== t.w! / t.h!) {
        if (c.text) {
          c.text.style.size = Math.round(c.text.style.size * k);
          c.text.posX *= s.width / t.w!;
          c.text.posY *= s.height / t.h!;
        }
        for (const [key, z] of [
          ['x', s.width / t.w!],
          ['y', s.height / t.h!],
        ] as const) {
          const v = c.tf[key];
          c.tf[key] = isAnim(v) ? { k: v.k.map((q) => ({ ...q, v: q.v * z })) } : v * z;
        }
      }
    }
    const rows = (kind: string) => [...new Set(t.clips!.filter((i) => i.kind === kind).map((i) => i.row))].sort((a, b) => a - b);
    for (const kind of ['video', 'audio', 'caption'] as const) {
      let from = 0;
      for (const row of rows(kind)) {
        const ts = () => s.tracks.filter((q) => q.kind === kind && !q.locked);
        let i = ts().findIndex(
          (q, z) =>
            z >= from &&
            O.overlapFree(q, at, at + len) &&
            (kind !== 'video' ||
              ts()
                .slice(z)
                .every((w) => O.overlapFree(w, at, at + len))),
        );
        if (i < 0) {
          s.tracks.push(newTrack(kind, kind === 'caption' ? 'Captions' : ''));
          O.normalizeTracks(s);
          i = ts().length - 1;
        }
        const tk = ts()[i];
        from = i + 1;
        place.set(kind + row, tk.id);
        for (const c of t.clips!.filter((q) => q.kind === kind && q.row === row)) {
          tk.clips.push(c.c);
          out.push(c.c.id);
        }
        O.sortTrack(tk);
      }
    }
    for (const x of t.trans || []) {
      const tk = s.tracks.find((q) => q.id === place.get(x.kind + x.row));
      if (tk)
        tk.transitions.push({
          ...x.x,
          id: uid(),
          dur: Math.max(2, Math.round(x.x.dur * r)),
          left: x.x.left && cid.get(x.x.left),
          right: x.x.right && cid.get(x.x.right),
        });
    }
    O.tidy(s);
  });
  setSel(out);
  if (fresh.some((m) => m.path))
    void call(
      'fs:exists',
      fresh.map((m) => m.path),
    ).then((ok: boolean[]) => {
      fresh.forEach((m, i) => {
        if (!m.path) return;
        if (ok[i]) void prepare(proj().media[m.id]);
        else setStatus(m.id, { offline: true });
      });
      if (fresh.some((m, i) => m.path && !ok[i])) setUI({ dialog: { type: 'relink' } });
    });
}
/** For the tests that drive the real app. */
export const __x = { toXmeml, fromXmeml, settle };
