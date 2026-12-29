import { create } from 'zustand';
import { produce, setAutoFreeze } from 'immer';
import type { Clip, ID, Media, Project, Sequence } from './types';
import { newProject } from './factory';
import { find } from './ops';
setAutoFreeze(false);

export type Workspace = 'edit' | 'color' | 'audio' | 'captions' | 'deliver';
export type Tool = 'select' | 'razor' | 'ripple' | 'roll' | 'slip' | 'slide' | 'hand' | 'trackfwd';
interface Entry {
  label: string;
  project: Project;
}
export interface Job {
  id: string;
  kind: string;
  label: string;
  progress: number;
  state: 'run' | 'done' | 'error' | 'wait';
  mediaId?: ID;
  error?: string;
  out?: string;
  note?: string;
}
export interface MediaStatus {
  pcm?: string;
  peaks?: string;
  proxy?: string;
  clean?: string;
  cleanWet?: number;
  offline?: boolean;
}
interface UI {
  workspace: Workspace;
  tool: Tool;
  sel: ID[];
  selTrans: ID | null;
  selMedia: ID[];
  zoom: number;
  scrollX: number;
  scrollY: number;
  snap: boolean;
  linkSel: boolean;
  source: ID | null;
  focus: 'timeline' | 'source' | 'bin';
  previewScale: number;
  useProxies: boolean;
  safe: boolean;
  loop: boolean;
  multiview: boolean;
  overlay: 'transform' | 'mask' | 'crop' | 'none';
  selMask: ID | null;
  /** What a click or drag in the picture does while editing masks */ maskTool:
    'edit' | 'magic' | 'box' | 'pen' | 'lasso' | 'brush' | 'erase' | 'drop';
  brush: { s: number; hard: number };
  maskView: 'off' | 'tint' | 'bw';
  selSecondary: ID | null;
  matchRef: ID | null;
  dialog: { type: string; data?: any } | null;
  toast: { text: string; kind: 'info' | 'error' | 'ok'; id: number } | null;
  menu: { x: number; y: number; items: MenuItem[] } | null;
  inspectorTab: string;
  compare: boolean;
  bin: string;
  bypass: boolean;
  pickColor: null | ((x: number, y: number, rgb: [number, number, number]) => void);
}
export interface MenuItem {
  label?: string;
  key?: string;
  on?: () => void;
  sep?: boolean;
  disabled?: boolean;
  danger?: boolean;
  checked?: boolean;
}
interface Store {
  project: Project;
  path: string | null;
  dirty: boolean;
  past: Entry[];
  future: Entry[];
  base: Project | null;
  label: string;
  status: Record<ID, MediaStatus>;
  jobs: Job[];
  ui: UI;
}
export const useStore = create<Store>(() => ({
  project: newProject(),
  path: null,
  dirty: false,
  past: [],
  future: [],
  base: null,
  label: '',
  status: {},
  jobs: [],
  ui: {
    workspace: 'edit',
    tool: 'select',
    sel: [],
    selTrans: null,
    selMedia: [],
    zoom: 6,
    scrollX: 0,
    scrollY: 0,
    snap: true,
    linkSel: true,
    source: null,
    focus: 'timeline',
    previewScale: 0.5,
    useProxies: true,
    safe: false,
    loop: false,
    multiview: false,
    overlay: 'transform',
    selMask: null,
    maskTool: 'edit',
    brush: { s: 6, hard: 0.7 },
    maskView: 'off',
    selSecondary: null,
    matchRef: null,
    dialog: null,
    toast: null,
    menu: null,
    inspectorTab: 'video',
    compare: false,
    bin: '',
    bypass: false,
    pickColor: null,
  },
}));
const get = useStore.getState,
  set = useStore.setState;
export const proj = () => get().project;
export const seq = (): Sequence => {
  const p = get().project;
  return p.sequences[p.active];
};
export const ui = () => get().ui;
export const setUI = (u: Partial<UI>) => set((s) => ({ ui: { ...s.ui, ...u } }));
let tid = 0;
export const toast = (text: string, kind: 'info' | 'error' | 'ok' = 'info') => {
  const id = ++tid;
  setUI({ toast: { text, kind, id } });
  setTimeout(
    () => {
      if (ui().toast?.id === id) setUI({ toast: null });
    },
    kind === 'error' ? 9000 : 3500,
  );
};

/** One undoable edit. */
export function edit(label: string, fn: (p: Project) => void, merge = false) {
  const s = get(),
    next = produce(s.project, (d) => {
      fn(d as Project);
    });
  if (next === s.project) return;
  const last = s.past[s.past.length - 1];
  const past =
    merge && last && last.label === label && Date.now() - lastAt < 900
      ? s.past
      : [...s.past.slice(-199), { label, project: s.project }];
  lastAt = Date.now();
  set({ project: next, past, future: [], dirty: true });
}
let lastAt = 0;
export const editSeq = (label: string, fn: (s: Sequence, p: Project) => void, merge = false) =>
  edit(label, (p) => fn(p.sequences[p.active], p), merge);
/** Drag gestures: begin, repeatedly apply against the starting state, then commit or cancel. */
export function begin(label: string) {
  set({ base: get().project, label });
}
export function live(fn: (s: Sequence, p: Project) => void) {
  const b = get().base;
  if (!b) return;
  set({
    project: produce(b, (d) => {
      fn(d.sequences[d.active] as Sequence, d as Project);
    }),
  });
}
export function commit() {
  const s = get();
  if (!s.base) return;
  if (s.base !== s.project) set({ past: [...s.past.slice(-199), { label: s.label, project: s.base }], future: [], dirty: true });
  set({ base: null });
  lastAt = 0;
}
export function cancel() {
  const b = get().base;
  if (b) set({ project: b, base: null });
}
export const patchClips = (label: string, ids: ID[], fn: (c: Clip) => void, merge = true) =>
  editSeq(
    label,
    (s) => {
      for (const id of ids) {
        const f = find(s, id);
        if (f && !f.track.locked) fn(f.clip);
      }
    },
    merge,
  );
/** Not undoable: facts about media discovered in the background. */
export const patchMedia = (id: ID, m: Partial<Media>) => {
  set((s) =>
    s.project.media[id]
      ? { project: { ...s.project, media: { ...s.project.media, [id]: { ...s.project.media[id], ...m } } } }
      : {},
  );
};
export const setStatus = (id: ID, m: Partial<MediaStatus>) =>
  set((s) => ({ status: { ...s.status, [id]: { ...s.status[id], ...m } } }));
const fixSel = () => {
  const s = seq();
  if (!s) return;
  const ids = new Set(s.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  setUI({ sel: ui().sel.filter((x) => ids.has(x)), selTrans: null });
};
/** Media facts live outside history, so keep the newest media table entries when stepping. */
const mergeMedia = (to: Project, cur: Project): Project => {
  const media = { ...to.media };
  for (const id in media)
    if (cur.media[id])
      media[id] = {
        ...cur.media[id],
        markIn: media[id].markIn,
        markOut: media[id].markOut,
        name: media[id].name,
        bin: media[id].bin,
        inputTransform: media[id].inputTransform,
        inputLut: media[id].inputLut,
        path: cur.media[id].path,
      };
  return { ...to, media };
};
export function undo() {
  const s = get(),
    e = s.past[s.past.length - 1];
  if (!e || s.base) return;
  set({
    project: mergeMedia(e.project, s.project),
    past: s.past.slice(0, -1),
    future: [{ label: e.label, project: s.project }, ...s.future],
    dirty: true,
  });
  fixSel();
}
export function redo() {
  const s = get(),
    e = s.future[0];
  if (!e || s.base) return;
  set({
    project: mergeMedia(e.project, s.project),
    future: s.future.slice(1),
    past: [...s.past, { label: e.label, project: s.project }],
    dirty: true,
  });
  fixSel();
}
export function loadProject(p: Project, path: string | null) {
  set({
    project: p,
    path,
    dirty: false,
    past: [],
    future: [],
    base: null,
    status: {},
    jobs: get().jobs.filter((j) => j.kind === 'export'),
  });
  setUI({ sel: [], selTrans: null, selMedia: [], source: null, scrollX: 0, dialog: null, multiview: false });
}
export const setSel = (ids: ID[]) => setUI({ sel: ids, selTrans: null, focus: 'timeline' });

/** Playhead kept out of the main store so 60 fps updates do not re-render panels. */
interface Play {
  frame: number;
  playing: boolean;
  rate: number;
  srcFrame: number;
  srcPlaying: boolean;
  dropped: number;
}
export const usePlay = create<Play>(() => ({ frame: 0, playing: false, rate: 1, srcFrame: 0, srcPlaying: false, dropped: 0 }));
export const playhead = () => Math.floor(usePlay.getState().frame);
