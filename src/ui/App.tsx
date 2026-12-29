import { useEffect, useRef, useState } from 'react';
import * as C from '../core/commands';
import * as O from '../core/ops';
import { proj, redo, seq, setUI, ui, undo, usePlay, useStore, Workspace, MenuItem, Tool } from '../core/store';
import { watch, pushDoc, views, player, seek, play, pause } from '../render/engine';
import { call, importFiles, jobDrop, jobSet } from '../media/library';
import { Timeline } from './Timeline';
import { MultiView, Program, Source } from './Viewer';
import { Library } from './Library';
import { AudioIns, Inspector, systemFonts } from './Inspector';
import { ColorPanel, Looks, Scopes } from './Color';
import { Mixer, MiniMeter } from './Mixer';
import { CaptionPanel, CaptionStylePanel } from './Captions';
import { DeliverSettings, Queue, queueExport, wireExports, useQ } from './Deliver';
import { Dialogs } from './Dialogs';
import { Readout } from './Perf';
import * as Perf from '../core/perf';
import * as Masks from '../core/masks';
import { Empty, Icon, IB, keyHint, useDrag, useSel } from './kit';
import { PRESETS } from '../export/settings';
import { loadFonts } from '../export/exporter';
import { clearPreviews, initPreviews, renderPreviews, setAuto, usePv } from '../render/previews';
import { exportXml, importXml, loadTemplates } from '../core/share';
import * as Smart from '../core/smart';
import * as Reframe from '../core/reframe';
import * as Share from '../core/share';
import * as Pv from '../render/previews';
import * as Rec from './Recorder';
import * as Cap from '../core/captions';
const WS: [Workspace, string][] = [
  ['edit', 'Edit'],
  ['color', 'Color'],
  ['audio', 'Audio'],
  ['captions', 'Captions'],
  ['deliver', 'Deliver'],
];
const run = (id: string) => C.COMMANDS.find((c) => c.id === id)!.run;
const it = (id: string, label?: string, x: Partial<MenuItem> = {}): MenuItem => {
  const c = C.COMMANDS.find((z) => z.id === id)!;
  return { label: label || c.label, key: C.bindings[id][0], on: c.run, ...x };
};
const sep: MenuItem = { sep: true };
const vidId = () => {
  const c = C.primary('video'),
    m = c?.mediaId ? proj().media[c.mediaId] : null;
  return m?.kind === 'video' && m.path ? c!.id : null;
};
function menus(): [string, MenuItem[]][] {
  const s = useStore.getState(),
    u = s.ui,
    has = u.sel.length > 0;
  return [
    [
      'File',
      [
        it('new', 'New project'),
        it('open', 'Open project…'),
        sep,
        it('save'),
        it('saveAs', 'Save project as…'),
        {
          label: 'Open an autosave…',
          on: async () => {
            const l = await call('auto:list');
            const m = l.filter((x: any) => x.id === proj().id);
            setUI({
              menu: {
                x: 60,
                y: 40,
                items: (m.length ? m : l)
                  .slice(0, 20)
                  .map((x: any) => ({
                    label: new Date(x.at).toLocaleString(),
                    on: () => C.guard(() => void C.openFile(x.file, true)),
                  }))
                  .concat(l.length ? [] : [{ label: 'No autosaves yet', disabled: true }]),
              },
            });
          },
        },
        sep,
        it('import', 'Import media…'),
        {
          label: 'Import folder…',
          on: async () => {
            const f = await call('dlg:open', { title: 'Import folder', properties: ['openDirectory'] });
            if (f[0]) await importFiles(f);
          },
        },
        it('record', 'Record…'),
        sep,
        { label: 'Import timeline from Premiere or Resolve…', on: () => void importXml() },
        { label: 'Export timeline for Premiere or Resolve…', on: () => void exportXml() },
        { label: 'Collect project files…', on: () => setUI({ dialog: { type: 'collect' } }) },
        {
          label: 'Find missing files…',
          disabled: !Object.values(s.status).some((x) => x.offline),
          on: () => setUI({ dialog: { type: 'relink' } }),
        },
        sep,
        it('export', 'Export…'),
        sep,
        { label: 'Preferences…', on: () => setUI({ dialog: { type: 'prefs' } }) },
        { label: 'Quit', on: () => C.guard(() => void call('app:close')) },
      ],
    ],
    [
      'Edit',
      [
        it('undo', s.past.length ? `Undo ${s.past.at(-1)!.label.toLowerCase()}` : 'Undo', { disabled: !s.past.length }),
        it('redo', s.future.length ? `Redo ${s.future[0].label.toLowerCase()}` : 'Redo', { disabled: !s.future.length }),
        { label: 'History…', on: () => setUI({ dialog: { type: 'history' } }) },
        sep,
        it('cut', undefined, { disabled: !has }),
        it('copy', undefined, { disabled: !has }),
        it('paste'),
        it('pasteIns'),
        it('pasteAttr', 'Paste attributes…', { disabled: !has || !C.hasAttrs() }),
        it('dup', undefined, { disabled: !has }),
        sep,
        it('delete', undefined, { disabled: !has && !u.selTrans }),
        it('rdelete', undefined, { disabled: !has }),
        it('all'),
        it('none'),
        sep,
        { label: 'Keyboard shortcuts…', on: () => setUI({ dialog: { type: 'shortcuts' } }) },
      ],
    ],
    [
      'Clip',
      [
        it('split'),
        it('splitAll'),
        it('trimIn'),
        it('trimOut'),
        sep,
        it('speed', 'Speed…', { disabled: !has }),
        it('freeze'),
        it('transition'),
        sep,
        it('enable', undefined, { disabled: !has }),
        it('link', undefined, { disabled: !has }),
        it('nest', undefined, { disabled: !has }),
        {
          label: 'Remove silence…',
          disabled: !C.primary('audio'),
          on: () => setUI({ dialog: { type: 'silence', data: { id: C.primary('audio')!.id } } }),
        },
        { label: 'Cut selected clips to the beat…', disabled: u.sel.length < 2, on: () => setUI({ dialog: { type: 'beat' } }) },
        { label: 'Find shots…', disabled: !vidId(), on: () => setUI({ dialog: { type: 'shots', data: { id: vidId() } } }) },
        {
          label: 'Magic select',
          disabled: !vidId(),
          on: () => {
            setUI({ inspectorTab: 'masks', workspace: 'edit' });
            setTimeout(() => Masks.addMask(vidId()!, 'magic'));
          },
        },
        { label: 'Find faces…', disabled: !vidId(), on: () => setUI({ dialog: { type: 'faces', data: { id: vidId() } } }) },
        {
          label: 'Remove background…',
          disabled: !vidId(),
          on: () => setUI({ dialog: { type: 'matte', data: { id: vidId() } } }),
        },
        {
          label: 'Stabilize…',
          disabled: C.primary('video')?.type !== 'media',
          on: () => setUI({ dialog: { type: 'stabilize', data: { id: C.primary('video')!.id } } }),
        },
        sep,
        it('match'),
      ],
    ],
    [
      'Sequence',
      [
        { label: 'New sequence…', on: () => setUI({ dialog: { type: 'sequence', data: {} } }) },
        { label: 'Sequence settings…', on: () => setUI({ dialog: { type: 'sequence', data: { id: seq().id } } }) },
        { label: 'Duplicate sequence', on: () => C.dupSeq() },
        { label: 'Auto reframe…', on: () => setUI({ dialog: { type: 'reframe', data: {} } }) },
        { label: 'Make vertical copy (9:16)', on: () => C.dupSeq(1080, 1920, '9x16') },
        { label: 'Make square copy (1:1)', on: () => C.dupSeq(1080, 1080, '1x1') },
        { label: 'Switch angles by speaker…', disabled: !Smart.multicamInfo(), on: () => setUI({ dialog: { type: 'switch' } }) },
        sep,
        it('renderPv'),
        { label: 'Render whole timeline', on: () => void renderPreviews('all') },
        { label: 'Delete rendered previews', on: () => void clearPreviews() },
        sep,
        { label: 'Add video track', on: () => C.addTrack('video') },
        { label: 'Add audio track', on: () => C.addTrack('audio') },
        sep,
        it('marker'),
        it('in'),
        it('out'),
        it('clearIO'),
        it('extract'),
        it('lift'),
        sep,
        it('goto', 'Go to timecode…'),
      ],
    ],
    [
      'View',
      [
        ...WS.map(([k, l], i) => ({
          label: `${l} workspace`,
          checked: u.workspace === k,
          key: `Shift+${i + 1}`,
          on: () => setUI({ workspace: k }),
        })),
        sep,
        { label: 'Multicam angles', checked: u.multiview, on: () => setUI({ multiview: !u.multiview, workspace: 'edit' }) },
        { label: 'Render previews when idle', checked: usePv.getState().auto, on: () => setAuto(!usePv.getState().auto) },
        { label: 'Use proxies', checked: u.useProxies, on: () => setUI({ useProxies: !u.useProxies }) },
        { label: 'Safe margins', checked: u.safe, on: () => setUI({ safe: !u.safe }) },
        it('snap', undefined, { checked: u.snap }),
        sep,
        { label: 'Performance…', on: () => setUI({ dialog: { type: 'perf' } }) },
        sep,
        it('zin'),
        it('zout'),
        it('zfit'),
        sep,
        it('full'),
      ],
    ],
    [
      'Help',
      [
        it('help', 'Guide'),
        { label: 'Getting started', on: () => void call('help:open', 'first-video') },
        { label: 'Troubleshooting', on: () => void call('help:open', 'troubleshooting') },
        sep,
        { label: 'Keyboard shortcuts…', on: () => setUI({ dialog: { type: 'shortcuts' } }) },
        { label: "What's new", on: () => setUI({ dialog: { type: 'news' } }) },
        { label: 'About Motion Picture Pro', on: () => setUI({ dialog: { type: 'about' } }) },
      ],
    ],
  ];
}
function Top() {
  const w = useStore((s) => s.ui.workspace),
    dirty = useStore((s) => s.dirty),
    name = useStore((s) => s.project.name),
    jobs = useStore((s) => s.jobs),
    q = useQ((s) => s.q.find((x) => x.state === 'run')),
    [open, set] = useState<number | null>(null);
  const run = jobs.filter((j) => j.state !== 'done'),
    act = run.filter((j) => j.state === 'run' || j.state === 'wait'),
    err = run.filter((j) => j.state === 'error');
  const ref = useRef<HTMLDivElement>(null);
  const show = (i: number) => {
    const b = ref.current!.children[i].getBoundingClientRect();
    set(i);
    setUI({ menu: { x: b.left, y: b.bottom, items: menus()[i][1] } });
  };
  const m = useStore((s) => s.ui.menu);
  useEffect(() => {
    if (!m) set(null);
  }, [m]);
  return (
    <div className="top">
      <img src="./icon.svg" width={18} height={18} alt="" />
      <div className="menus" ref={ref}>
        {menus().map(([l], i) => (
          <button
            key={l}
            className={open === i ? 'on' : ''}
            onPointerDown={(e) => {
              e.stopPropagation();
              open === i ? setUI({ menu: null }) : show(i);
            }}
            onPointerEnter={() => open != null && open !== i && show(i)}
          >
            {l}
          </button>
        ))}
      </div>
      <div className="pname">
        {name}
        {dirty ? ' (unsaved)' : ''}
      </div>
      <div className="wss">
        {WS.map(([k, l]) => (
          <button key={k} data-ws={k} className={w === k ? 'on' : ''} onClick={() => setUI({ workspace: k })}>
            {l}
          </button>
        ))}
      </div>
      <Readout />
      <div className="jobs">
        {q && (
          <button className="job" onClick={() => setUI({ workspace: 'deliver' })}>
            <i style={{ width: `${q.progress * 100}%` }} />
            <span>Exporting {Math.round(q.progress * 100)}%</span>
          </button>
        )}
        {act.length > 0 && (
          <button
            className="job"
            title={act.map((j) => j.label).join('\n')}
            onClick={(e) =>
              setUI({
                menu: {
                  x: e.clientX - 120,
                  y: 36,
                  items: act.map((j) => ({
                    label: `Cancel: ${j.label}`,
                    on: () => {
                      if (j.kind === 'vision') void call('vision:stop', j.id);
                      if (j.kind === 'collect') void call('collect:stop');
                      if (j.kind === 'preview') void call('export:cancel', j.id);
                      void call('media:cancel', j.id);
                      if (j.kind === 'track') void import('../media/track').then((t) => t.cancelTrack());
                      if (j.kind === 'asr' || j.kind === 'clean') void call('speech:stop');
                    },
                  })),
                },
              })
            }
          >
            <i style={{ width: `${act[0].progress * 100}%` }} />
            <span>
              {act[0].label}
              {act.length > 1 ? ` and ${act.length - 1} more` : ''}
            </span>
          </button>
        )}
        {!act.length && err.length > 0 && (
          <button
            className="job bad"
            title={err.map((j) => `${j.label}: ${j.error}`).join('\n')}
            onClick={() => err.forEach((j) => jobDrop(j.id))}
          >
            <span>
              {err.length} background task{err.length > 1 ? 's' : ''} failed
            </span>
          </button>
        )}
      </div>
    </div>
  );
}
const TOOLS: [Tool, string, string][] = [
  ['select', 'select', 'Select'],
  ['trackfwd', 'trackfwd', 'Select forward'],
  ['razor', 'razor', 'Razor'],
  ['ripple', 'ripple', 'Ripple trim'],
  ['roll', 'roll', 'Roll trim'],
  ['slip', 'slip', 'Slip'],
  ['slide', 'slide', 'Slide'],
  ['hand', 'hand', 'Hand'],
];
function Tools() {
  const u = useStore((s) => s.ui),
    past = useStore((s) => s.past.length),
    fut = useStore((s) => s.future.length);
  return (
    <div className="tools">
      {TOOLS.map(([k, i, l]) => (
        <IB key={k} n={i} t={l + keyHint(k)} act={u.tool === k} on={() => setUI({ tool: k })} s={15} />
      ))}
      <span className="vr" />
      <IB n="split" t={'Split at playhead' + keyHint('split')} on={() => C.splitAtPlayhead()} />
      <IB n="trash" t={'Delete' + keyHint('delete')} on={() => C.del()} />
      <IB n="text" t={'Add title' + keyHint('title')} on={() => C.addGenerated('text')} />
      <IB n="marker" t={'Add marker' + keyHint('marker')} on={C.addMarker} />
      <IB n="cams" t="Multicam angles" act={u.multiview} on={() => setUI({ multiview: !u.multiview })} />
      <span className="vr" />
      <IB n="magnet" t={'Snapping' + keyHint('snap')} act={u.snap} on={() => setUI({ snap: !u.snap })} />
      <IB n="link" t="Select linked picture and sound together" act={u.linkSel} on={() => setUI({ linkSel: !u.linkSel })} />
      <span className="vr" />
      <button className="tbtn" disabled={!past} title={'Undo' + keyHint('undo')} onClick={undo}>
        Undo
      </button>
      <button className="tbtn" disabled={!fut} title={'Redo' + keyHint('redo')} onClick={redo}>
        Redo
      </button>
      <span className="grow" />
      <button className="tbtn" title={'Zoom out' + keyHint('zout')} onClick={run('zout')}>
        −
      </button>
      <button className="tbtn" title={'Show the whole sequence' + keyHint('zfit')} onClick={C.fit}>
        Fit
      </button>
      <button className="tbtn" title={'Zoom in' + keyHint('zin')} onClick={run('zin')}>
        +
      </button>
    </div>
  );
}
export function Menu() {
  const m = useStore((s) => s.ui.menu),
    ref = useRef<HTMLDivElement>(null),
    [p, set] = useState({ x: 0, y: 0 });
  useEffect(() => {
    if (!m) return;
    const r = ref.current!.getBoundingClientRect();
    set({ x: Math.max(4, Math.min(m.x, innerWidth - r.width - 4)), y: Math.max(4, Math.min(m.y, innerHeight - r.height - 4)) });
    const c = (e: Event) => {
        if (!ref.current?.contains(e.target as Node)) setUI({ menu: null });
      },
      k = (e: KeyboardEvent) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          setUI({ menu: null });
        }
        const l = [...ref.current!.querySelectorAll('button:not(:disabled)')] as HTMLElement[],
          i = l.indexOf(document.activeElement as HTMLElement);
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault();
          e.stopPropagation();
          l[(i + (e.key === 'ArrowDown' ? 1 : -1) + l.length) % l.length]?.focus();
        }
      };
    window.addEventListener('pointerdown', c);
    window.addEventListener('keydown', k, true);
    return () => {
      window.removeEventListener('pointerdown', c);
      window.removeEventListener('keydown', k, true);
    };
  }, [m]);
  if (!m) return null;
  return (
    <div className="menu" ref={ref} role="menu" style={{ left: p.x || m.x, top: p.y || m.y }}>
      {m.items.map((i, k) =>
        i.sep ? (
          <hr key={k} />
        ) : (
          <button
            key={k}
            role="menuitem"
            disabled={i.disabled}
            className={i.danger ? 'danger' : ''}
            onClick={() => {
              setUI({ menu: null });
              i.on?.();
            }}
          >
            <i>{i.checked && <Icon n="check" s={10} />}</i>
            <span>{i.label}</span>
            {i.key && <kbd>{i.key}</kbd>}
          </button>
        ),
      )}
    </div>
  );
}
function AudioSide() {
  const a = useSel('audio');
  return (
    <div className="panel insp">
      {a ? (
        <>
          <div className="clipname">
            <b>{a.name}</b>
          </div>
          <div className="scroll">
            <AudioIns c={a} />
          </div>
        </>
      ) : (
        <Empty>Select an audio clip to clean it up, or use the mixer below for whole tracks</Empty>
      )}
    </div>
  );
}
const store = (k: string, d: number) => {
  try {
    return Number(localStorage.getItem(k)) || d;
  } catch {
    return d;
  }
};
export function App() {
  const w = useStore((s) => s.ui.workspace),
    src = useStore((s) => s.ui.source),
    mv = useStore((s) => s.ui.multiview),
    tst = useStore((s) => s.ui.toast),
    prev = useRef(w);
  const [L, sL] = useState(store('L', 300)),
    [R, sR] = useState(store('R', 330)),
    [B, sB] = useState(store('B', 356)),
    [CB, sCB] = useState(store('CB', 430)),
    base = useRef(0);
  const save = (k: string, v: number) => {
    try {
      localStorage.setItem(k, String(v));
    } catch {
      /* private */
    }
  };
  useEffect(() => {
    void init();
  }, []);
  useEffect(() => {
    if (prev.current !== w && isColor(w) && !ui().sel.length) selectUnder();
    prev.current = w;
  }, [w]);
  const bot = w === 'color' ? CB : w === 'audio' ? Math.max(B, 400) : w === 'deliver' ? Math.min(B, 240) : B;
  const dl = useDrag((e, s) => {
      const v = Math.max(200, Math.min(560, base.current + e.clientX - s.x));
      sL(v);
      save('L', v);
    }),
    dr = useDrag((e, s) => {
      const v = Math.max(240, Math.min(620, base.current - e.clientX + s.x));
      sR(v);
      save('R', v);
    }),
    db = useDrag((e, s) => {
      const v = Math.max(160, Math.min(innerHeight - 280, base.current - e.clientY + s.y));
      w === 'color' ? (sCB(v), save('CB', v)) : (sB(v), save('B', v));
    });
  return (
    <div
      className={`app ws-${w}`}
      style={{ gridTemplateColumns: `${L}px 4px minmax(0,1fr) 4px ${R}px`, gridTemplateRows: `34px minmax(0,1fr) 4px ${bot}px` }}
    >
      <Top />
      <div className="a-left">
        {w === 'edit' || w === 'audio' ? (
          <Library />
        ) : w === 'color' ? (
          <Looks />
        ) : w === 'captions' ? (
          <CaptionPanel />
        ) : (
          <DeliverSettings />
        )}
      </div>
      <div
        className="split v s1"
        onPointerDown={(e) => {
          base.current = L;
          dl(e);
        }}
      />
      <div className="a-mid">
        <div className="vw" style={{ display: w === 'edit' && src && !mv ? 'flex' : 'none' }}>
          <Source />
        </div>
        {mv && w === 'edit' && (
          <div className="vw">
            <MultiView />
          </div>
        )}
        <div className="vw">
          <Program />
        </div>
      </div>
      <div
        className="split v s2"
        onPointerDown={(e) => {
          base.current = R;
          dr(e);
        }}
      />
      <div className="a-right">
        {w === 'edit' ? (
          <Inspector />
        ) : w === 'color' ? (
          <Scopes />
        ) : w === 'audio' ? (
          <AudioSide />
        ) : w === 'captions' ? (
          <CaptionStylePanel />
        ) : (
          <Queue />
        )}
      </div>
      <div
        className="split h"
        onPointerDown={(e) => {
          base.current = bot;
          db(e);
        }}
      />
      <div className="a-bot">
        {w === 'color' && <ColorPanel />}
        <div className="tlwrap">
          <Tools />
          <div className="tlrow">
            <Timeline />
            {w !== 'audio' && <MiniMeter />}
          </div>
        </div>
        {w === 'audio' && <Mixer h={210} />}
      </div>
      <Dialogs />
      <Menu />
      {tst && (
        <div className={`toast ${tst.kind}`} role="status">
          {tst.text}
        </div>
      )}
    </div>
  );
}
const isColor = (w: Workspace) => w === 'color';
function selectUnder() {
  const f = Math.floor(usePlay.getState().frame),
    c = seq()
      .tracks.filter((t) => t.kind === 'video')
      .map((t) => O.clipAt(t, f))
      .filter(Boolean)
      .pop();
  if (c) C.pick([c!.id]);
}
let started = false;
async function init() {
  if (started) return;
  started = true;
  watch();
  wireExports();
  window.addEventListener('keydown', C.onKey);
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());
  window.rw.on('job', (d) => {
    if (useStore.getState().jobs.some((j) => j.id === d.id)) jobSet(d);
  });
  window.rw.on('close-request', () => C.guard(() => void call('app:close')));
  window.rw.on('open-project', (f) => C.guard(() => void C.openFile(f)));
  let last: any = null;
  useStore.subscribe((s) => {
    if (s.dirty !== last?.dirty || s.project.name !== last?.project.name) {
      last = s;
      C.setTitle();
    }
  });
  const g = await call('settings:get');
  C.bind(g.keys || {});
  if (g.useProxies === false) setUI({ useProxies: false });
  useStore.subscribe((s, p) => {
    if (s.project.id !== p.project.id) void loadFonts(s.project).then(() => views.program?.refresh());
  });
  await Promise.all(
    [
      '700 20px Archivo',
      '900 20px Archivo',
      '800 20px Archivo',
      '400 20px Anton',
      '500 20px "IBM Plex Sans"',
      '700 20px Caveat',
      '500 20px "Cormorant Garamond"',
      '500 20px "IBM Plex Mono"',
    ].map((f) => document.fonts.load(f).catch(() => 0)),
  );
  C.startAutosave();
  void systemFonts();
  void loadTemplates();
  void initPreviews(!!g.autoPreviews);
  window.rw.on('rec-stop', () => (window as any).__recStop?.());
  const i = await call('sys:info'),
    cr = await call('auto:crashed');
  Perf.initPerf(g.perf, i.test);
  const go = () => {
    if (cr) setUI({ dialog: { type: 'recover', data: cr } });
    else if (!i.test && !i.argv) setUI({ dialog: { type: 'welcome' } });
    else setUI({ dialog: null });
  };
  if (i.argv) await C.openFile(i.argv);
  if (g.seen !== i.version && (!i.test || g.testNews))
    setUI({ dialog: { type: 'news', data: { next: go, version: i.version } } });
  else go();
}
(window as any).__rw = {
  store: useStore,
  usePlay,
  seq,
  proj,
  C,
  O,
  ui,
  setUI,
  importFiles,
  seek,
  play,
  pause,
  player,
  views,
  pushDoc,
  queueExport,
  PRESETS,
  useQ,
  Smart,
  Reframe,
  Share,
  Pv,
  Rec,
  Cap,
  Perf,
  Masks,
};
