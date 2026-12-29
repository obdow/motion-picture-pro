import { useEffect, useMemo, useRef, useState } from 'react';
import type { Media } from '../core/types';
import * as C from '../core/commands';
import * as O from '../core/ops';
import { edit, proj, setUI, toast, ui, useStore, MenuItem } from '../core/store';
import { AUDIO_TRANSITIONS, EFFECTS, TRANSITIONS } from '../render/effects';
import { TITLES } from '../core/looks';
import { fmtDur, fpsVal } from '../core/time';
import { mediaDuration } from '../core/factory';
import { importDialog, importFiles, makeProxy, relink, thumb, call, prepare } from '../media/library';
import { needsRaw, isHdr } from '../media/readers';
import { drag, endDrag, startDrag } from './dnd';
import { Empty, Icon, IB } from './kit';
import { startVoiceover } from './record';
import { removeTemplate, renameTemplate, useTemplate, useTpl } from '../core/share';
import { findBeatsFor, findSpeakers } from '../core/smart';
const TABS = [
  ['media', 'Media'],
  ['effects', 'Effects'],
  ['transitions', 'Transitions'],
  ['titles', 'Titles'],
  ['templates', 'Templates'],
] as const;
export function Library() {
  const [tab, setTab] = useState<string>('media');
  return (
    <div className="panel lib">
      <div className="tabs">
        {TABS.map(([k, l]) => (
          <button key={k} className={tab === k ? 'on' : ''} onClick={() => setTab(k)}>
            {l}
          </button>
        ))}
      </div>
      {tab === 'media' ? (
        <Bin />
      ) : tab === 'effects' ? (
        <Effects />
      ) : tab === 'transitions' ? (
        <Transitions />
      ) : tab === 'titles' ? (
        <Titles />
      ) : (
        <Templates />
      )}
    </div>
  );
}
function Thumb({ m }: { m: Media }) {
  const r = useRef<HTMLCanvasElement>(null),
    [n, set] = useState(0);
  useEffect(() => {
    let t: any;
    const go = (k: number) => {
      const c = r.current;
      if (!c) return;
      const b = thumb(m, Math.min(1, m.duration / 3), 1e6);
      if (b) {
        c.width = 160;
        c.height = 90;
        const g = c.getContext('2d')!,
          z = Math.min(160 / b.width, 90 / b.height);
        g.drawImage(b, (160 - b.width * z) / 2, (90 - b.height * z) / 2, b.width * z, b.height * z);
      } else if (k < 40) t = setTimeout(() => go(k + 1), 250);
    };
    go(0);
    return () => clearTimeout(t);
  }, [m.id, m.path, n]);
  void set;
  if (m.kind === 'audio' || m.sequenceId)
    return (
      <div className="ph">
        <Icon n={m.kind === 'audio' ? 'audio' : m.kind === 'multicam' ? 'cams' : 'seq'} s={26} />
      </div>
    );
  return <canvas ref={r} />;
}
function Bin() {
  const media = useStore((s) => s.project.media),
    bins = useStore((s) => s.project.bins),
    seqs = useStore((s) => s.project.sequences),
    order = useStore((s) => s.project.seqOrder),
    active = useStore((s) => s.project.active),
    sel = useStore((s) => s.ui.selMedia),
    bin = useStore((s) => s.ui.bin),
    st = useStore((s) => s.status),
    jobs = useStore((s) => s.jobs),
    [q, setQ] = useState(''),
    [list, setList] = useState(false),
    [over, setOver] = useState(false);
  const last = useRef<string | null>(null);
  const items = useMemo(
    () =>
      Object.values(media)
        .filter((m) => (q ? m.name.toLowerCase().includes(q.toLowerCase()) : m.bin === bin))
        .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })),
    [media, q, bin],
  );
  const click = (e: React.MouseEvent, id: string) => {
    setUI({ focus: 'bin' });
    if (e.shiftKey && last.current) {
      const a = items.findIndex((m) => m.id === last.current),
        b = items.findIndex((m) => m.id === id);
      setUI({ selMedia: items.slice(Math.min(a, b), Math.max(a, b) + 1).map((m) => m.id) });
    } else {
      setUI({ selMedia: e.ctrlKey ? (sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id]) : [id] });
      last.current = id;
    }
  };
  const menu = (e: React.MouseEvent, m: Media) => {
    e.preventDefault();
    e.stopPropagation();
    const ids = sel.includes(m.id) ? sel : [m.id];
    if (!sel.includes(m.id)) setUI({ selMedia: ids });
    const ms = ids.map((i) => media[i]),
      many = ids.length > 1;
    const it: MenuItem[] = [
      { label: 'Open in source monitor', on: () => C.openSource(m.id) },
      { label: 'Add to timeline', on: () => C.addAtPlayhead(ids) },
      {
        label: 'New sequence from clip',
        disabled: !m.width || !!m.sequenceId,
        on: () => {
          C.newSeq({ name: m.name.replace(/\.\w+$/, ''), width: m.width, height: m.height, fps: m.fps });
          C.addAtPlayhead([m.id]);
        },
      },
      {
        label: `Create multicam clip from ${ids.length} angles`,
        disabled: ms.filter((x) => x.kind === 'video').length < 2,
        on: () =>
          void C.makeMulticam(
            ms.filter((x) => x.path).map((x) => x.id),
            'Multicam',
          ),
      },
      { sep: true },
      {
        label: 'Rename…',
        disabled: many,
        on: () =>
          setUI({
            dialog: {
              type: 'rename',
              data: {
                title: 'Rename clip',
                value: m.name,
                go: (v: string) =>
                  edit('Rename clip', (p) => {
                    p.media[m.id].name = v;
                  }),
              },
            },
          }),
      },
      ...(bins.length
        ? [
            {
              label: 'Move out of folder',
              disabled: !m.bin,
              on: () =>
                edit('Move to folder', (p) =>
                  ids.forEach((i) => {
                    p.media[i].bin = '';
                  }),
                ),
            },
            ...bins.map((b) => ({
              label: `Move to ${b}`,
              on: () =>
                edit('Move to folder', (p) =>
                  ids.forEach((i) => {
                    p.media[i].bin = b;
                  }),
                ),
            })),
          ]
        : []),
      { sep: true },
      {
        label: st[m.id]?.proxy ? 'Proxy ready' : 'Make proxy',
        disabled: m.kind !== 'video' || !!st[m.id]?.proxy,
        on: () => ms.forEach((x) => x.kind === 'video' && void makeProxy(x)),
      },
      {
        label: 'Find the beat',
        disabled: !m.hasAudio || !m.path,
        on: () => ids.forEach((i) => media[i].hasAudio && void findBeatsFor(i)),
      },
      {
        label: 'Find speakers',
        disabled: !m.hasAudio || !m.path,
        on: () => void findSpeakers(ids.filter((i) => media[i].hasAudio)),
      },
      {
        label: 'Interpret footage…',
        disabled: m.kind === 'audio' || !!m.sequenceId,
        on: () => setUI({ dialog: { type: 'interpret', data: { ids } } }),
      },
      {
        label: 'Replace file…',
        disabled: !m.path || many,
        on: async () => {
          const f = await call('dlg:open', { title: 'Replace file', properties: ['openFile'] });
          if (f[0]) await relink(m.id, f[0]).catch((x) => toast(x.message, 'error'));
        },
      },
      { label: 'Show in folder', disabled: !m.path, on: () => void call('fs:show', m.path) },
      { label: 'Details…', on: () => setUI({ dialog: { type: 'details', data: { id: m.id } } }) },
      { sep: true },
      {
        label: 'Remove from project',
        danger: true,
        on: () => {
          setUI({ focus: 'bin' });
          C.delMedia();
        },
      },
    ];
    setUI({ menu: { x: e.clientX, y: e.clientY, items: it } });
  };
  return (
    <div
      className={`bin ${over ? 'over' : ''}`}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes('Files')) {
          e.preventDefault();
          setOver(true);
        }
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        if (e.dataTransfer.files.length)
          void importFiles([...e.dataTransfer.files].map((f) => window.rw.pathOf(f)).filter(Boolean));
      }}
    >
      <div className="binbar">
        <button className="btn pri" onClick={() => void importDialog()}>
          Import
        </button>
        <IB
          n="folder"
          t="New folder"
          on={() =>
            setUI({
              dialog: {
                type: 'rename',
                data: {
                  title: 'New folder',
                  value: 'Folder',
                  go: (v: string) =>
                    edit('New folder', (p) => {
                      if (v && !p.bins.includes(v)) p.bins.push(v);
                    }),
                },
              },
            })
          }
        />
        <IB n="rec" t="Record screen, webcam or game" on={() => setUI({ dialog: { type: 'record' } })} />
        <IB n="mic" t="Record a voice-over at the playhead" on={() => void startVoiceover()} />
        <span className="search">
          <Icon n="search" s={11} />
          <input placeholder="Search" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.stopPropagation()} />
        </span>
        <IB n={list ? 'film' : 'dots'} t={list ? 'Show thumbnails' : 'Show as list'} on={() => setList(!list)} />
      </div>
      <div className="scroll" onClick={(e) => e.target === e.currentTarget && setUI({ selMedia: [] })}>
        <div className="seqs">
          {order.map((id) => (
            <div
              key={id}
              className={`li ${id === active ? 'on' : ''}`}
              onDoubleClick={() => C.openSeq(id)}
              draggable
              onDragStart={(e) => {
                if (O.contains(proj(), id, active)) {
                  e.preventDefault();
                  return;
                }
                startDrag({ type: 'media', ids: [C.seqAsMedia(id)] })(e);
              }}
              onDragEnd={endDrag}
              onContextMenu={(e) => {
                e.preventDefault();
                setUI({
                  menu: {
                    x: e.clientX,
                    y: e.clientY,
                    items: [
                      { label: 'Open', on: () => C.openSeq(id) },
                      {
                        label: 'Sequence settings…',
                        on: () => {
                          C.openSeq(id);
                          setUI({ dialog: { type: 'sequence', data: { id } } });
                        },
                      },
                      {
                        label: 'Duplicate',
                        on: () => {
                          C.openSeq(id);
                          C.dupSeq();
                        },
                      },
                      {
                        label: 'Make vertical copy (9:16)',
                        on: () => {
                          C.openSeq(id);
                          C.dupSeq(1080, 1920, '9x16');
                        },
                      },
                      {
                        label: 'Make square copy (1:1)',
                        on: () => {
                          C.openSeq(id);
                          C.dupSeq(1080, 1080, '1x1');
                        },
                      },
                      { sep: true },
                      { label: 'Delete', danger: true, on: () => C.delSeq(id) },
                    ],
                  },
                });
              }}
            >
              <Icon n="seq" s={12} />
              <span>{seqs[id].name}</span>
              <em>
                {seqs[id].width}×{seqs[id].height}, {+fpsVal(seqs[id].fps).toFixed(2)} fps
              </em>
            </div>
          ))}
          <button className="li add" onClick={() => setUI({ dialog: { type: 'sequence', data: {} } })}>
            <Icon n="plus" s={10} />
            <span>New sequence</span>
          </button>
        </div>
        {(bins.length > 0 || bin) && !q && (
          <div className="bins">
            {bin ? (
              <button className="li" onClick={() => setUI({ bin: '' })}>
                <Icon n="back" s={10} />
                <span>All media</span>
              </button>
            ) : (
              bins.map((b) => (
                <div
                  key={b}
                  className="li"
                  onDoubleClick={() => setUI({ bin: b })}
                  onDragOver={(e) => drag.cur?.type === 'media' && e.preventDefault()}
                  onDrop={() => {
                    const d = drag.cur;
                    if (d?.type === 'media')
                      edit('Move to folder', (p) =>
                        d.ids.forEach((i) => {
                          if (p.media[i]) p.media[i].bin = b;
                        }),
                      );
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setUI({
                      menu: {
                        x: e.clientX,
                        y: e.clientY,
                        items: [
                          { label: 'Open', on: () => setUI({ bin: b }) },
                          {
                            label: 'Delete folder, keep clips',
                            on: () =>
                              edit('Delete folder', (p) => {
                                p.bins = p.bins.filter((x) => x !== b);
                                Object.values(p.media).forEach((m) => {
                                  if (m.bin === b) m.bin = '';
                                });
                              }),
                          },
                        ],
                      },
                    });
                  }}
                >
                  <Icon n="folder" s={12} />
                  <span>{b}</span>
                  <em>{Object.values(media).filter((m) => m.bin === b).length}</em>
                </div>
              ))
            )}
          </div>
        )}
        {!items.length && (
          <Empty>
            {q ? (
              'No clips match that search'
            ) : (
              <>
                Drag video, audio or images here,
                <br />
                or press Import
              </>
            )}
          </Empty>
        )}
        <div className={list ? 'mlist' : 'mgrid'}>
          {items.map((m) => {
            const j = jobs.find((x) => x.mediaId === m.id && x.state !== 'done'),
              off = st[m.id]?.offline;
            return (
              <div
                key={m.id}
                data-media={m.name}
                className={`mi ${sel.includes(m.id) ? 'sel' : ''} ${off ? 'off' : ''}`}
                draggable
                onDragStart={(e) => {
                  const ids = sel.includes(m.id) ? sel : [m.id];
                  startDrag({ type: 'media', ids })(e);
                }}
                onDragEnd={endDrag}
                onClick={(e) => click(e, m.id)}
                onDoubleClick={() => C.openSource(m.id)}
                onContextMenu={(e) => menu(e, m)}
              >
                {!list && (
                  <div className="mt">
                    <Thumb m={m} />
                    <span className="md">{m.kind === 'image' ? 'Image' : fmtDur(mediaDuration(proj(), m))}</span>
                    {st[m.id]?.proxy && (
                      <span className="mp" title="Playing from a fast proxy; export uses the original">
                        Proxy
                      </span>
                    )}
                    {j && <i className="mj" style={{ width: `${Math.max(3, j.progress * 100)}%` }} />}
                  </div>
                )}
                <div className="mn" title={m.name}>
                  {list && (
                    <Icon
                      n={m.kind === 'audio' ? 'audio' : m.kind === 'image' ? 'image' : m.sequenceId ? 'seq' : 'film'}
                      s={11}
                    />
                  )}
                  <span>{m.name}</span>
                  {list && <em>{m.kind === 'image' ? '' : fmtDur(mediaDuration(proj(), m))}</em>}
                </div>
                {off && <div className="mo">File missing</div>}
                {j?.state === 'error' && (
                  <button className="mo" title={j.error} onClick={() => void prepare(m)}>
                    Preparing failed, retry
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
export function mediaFacts(m: Media): [string, string][] {
  return [
    ['File', m.path || 'Made in this project'],
    ['Length', m.kind === 'image' ? 'Still image' : fmtDur(mediaDuration(proj(), m))],
    ...(m.width
      ? ([
          [
            'Picture',
            `${m.width} × ${m.height}${m.kind === 'video' ? `, ${+fpsVal(m.fps).toFixed(3)} fps${m.vfr ? ' (variable)' : ''}` : ''}`,
          ],
          ['Video codec', `${m.codec}, ${m.bitDepth}-bit ${m.pixFmt}`],
          ['Color', isHdr(m) ? 'HDR' : 'Standard range'],
        ] as [string, string][])
      : []),
    ...(m.hasAudio && m.path
      ? ([
          [
            'Sound',
            `${m.audioCodec}, ${m.channels} channel${m.channels === 1 ? '' : 's'}${m.audioStreams > 1 ? `, ${m.audioStreams} tracks` : ''}`,
          ],
        ] as [string, string][])
      : []),
    ...(m.path && m.kind === 'video'
      ? ([['Playback', needsRaw(m) ? 'Through FFmpeg; a proxy plays more smoothly' : 'Direct, using the graphics card']] as [
          string,
          string,
        ][])
      : []),
  ];
}
function Search({ q, set, p }: { q: string; set: (s: string) => void; p: string }) {
  return (
    <div className="binbar">
      <span className="search wide">
        <Icon n="search" s={11} />
        <input placeholder={p} value={q} onChange={(e) => set(e.target.value)} onKeyDown={(e) => e.stopPropagation()} />
      </span>
    </div>
  );
}
function Effects() {
  const [q, set] = useState('');
  const cats = [...new Set(EFFECTS.map((e) => e.cat))];
  return (
    <>
      <Search q={q} set={set} p="Search effects" />
      <div className="scroll">
        {cats.map((c) => {
          const l = EFFECTS.filter((e) => e.cat === c && e.name.toLowerCase().includes(q.toLowerCase()));
          return l.length ? (
            <div key={c} className="cat">
              <h4>{c}</h4>
              {l.map((e) => (
                <div
                  key={e.type}
                  className="li fx"
                  draggable
                  onDragStart={startDrag({ type: 'effect', id: e.type })}
                  onDragEnd={endDrag}
                  onDoubleClick={() => C.addEffect(e.type)}
                  title="Drag onto a clip, or double-click to add to the selected clip"
                >
                  <span>{e.name}</span>
                  <button title="Add to selected clip" onClick={() => C.addEffect(e.type)}>
                    <Icon n="plus" s={10} />
                  </button>
                </div>
              ))}
            </div>
          ) : null;
        })}
        <div className="cat">
          <h4>Layers</h4>
          <div
            className="li fx"
            draggable
            onDragStart={startDrag({ type: 'gen', kind: 'adjustment' })}
            onDragEnd={endDrag}
            onDoubleClick={() => C.addGenerated('adjustment')}
          >
            <span>Adjustment layer</span>
            <button title="Add at playhead" onClick={() => C.addGenerated('adjustment')}>
              <Icon n="plus" s={10} />
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
function Transitions() {
  const [q, set] = useState('');
  const cats = [...new Set(TRANSITIONS.map((e) => e.cat))];
  return (
    <>
      <Search q={q} set={set} p="Search transitions" />
      <div className="scroll">
        {cats.map((c) => {
          const l = TRANSITIONS.filter((e) => e.cat === c && e.name.toLowerCase().includes(q.toLowerCase()));
          return l.length ? (
            <div key={c} className="cat">
              <h4>{c}</h4>
              {l.map((e) => (
                <div
                  key={e.type}
                  className="li fx"
                  draggable
                  onDragStart={startDrag({ type: 'trans', id: e.type })}
                  onDragEnd={endDrag}
                  onDoubleClick={() => C.defaultTransition(e.type)}
                  title="Drag onto a cut, or double-click to add at the selected cut"
                >
                  <span>{e.name}</span>
                  <button title="Add at the nearest cut" onClick={() => C.defaultTransition(e.type)}>
                    <Icon n="plus" s={10} />
                  </button>
                </div>
              ))}
            </div>
          ) : null;
        })}
        <div className="cat">
          <h4>Audio</h4>
          {AUDIO_TRANSITIONS.map((e) => (
            <div
              key={e.type}
              className="li fx"
              draggable
              onDragStart={startDrag({ type: 'trans', id: e.type, audio: true })}
              onDragEnd={endDrag}
            >
              <span>{e.name} crossfade</span>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}
function Templates() {
  const l = useTpl((s) => s.list),
    sel = useStore((s) => s.ui.sel.length);
  return (
    <div className="scroll pad">
      <div className="btns">
        <button className="btn pri" disabled={!sel} onClick={() => setUI({ dialog: { type: 'template' } })}>
          Save selection…
        </button>
      </div>
      {!l.length && (
        <Empty>
          Save intros, titles, caption styles or effects here and use them in any project.
          <br />
          Select clips on the timeline to start.
        </Empty>
      )}
      {(
        [
          ['clips', 'Clips'],
          ['effects', 'Effects and color'],
          ['captions', 'Caption styles'],
        ] as const
      ).map(([k, n]) => {
        const q = l.filter((t) => t.kind === k);
        return q.length ? (
          <div key={k} className="cat">
            <h4>{n}</h4>
            <div className="tgrid">
              {q.map((t) => (
                <button
                  key={t.id}
                  className="tcard"
                  title={k === 'clips' ? 'Click to add at the playhead' : 'Click to apply to the selected clips'}
                  onClick={() => useTemplate(t.id)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setUI({
                      menu: {
                        x: e.clientX,
                        y: e.clientY,
                        items: [
                          { label: 'Use', on: () => useTemplate(t.id) },
                          {
                            label: 'Rename…',
                            on: () =>
                              setUI({
                                dialog: {
                                  type: 'rename',
                                  data: {
                                    title: 'Rename template',
                                    value: t.name,
                                    go: (v: string) => void renameTemplate(t.id, v),
                                  },
                                },
                              }),
                          },
                          { label: 'Delete', danger: true, on: () => void removeTemplate(t.id) },
                        ],
                      },
                    });
                  }}
                >
                  <div style={{ background: t.thumb ? `#000 center/contain no-repeat url(${t.thumb})` : undefined }} />
                  <span>{t.name}</span>
                </button>
              ))}
            </div>
          </div>
        ) : null;
      })}
    </div>
  );
}
function Titles() {
  const cats = [...new Set(TITLES.map((e) => e.cat))];
  return (
    <div className="scroll pad">
      {cats.map((c) => (
        <div key={c} className="cat">
          <h4>{c}</h4>
          <div className="tgrid">
            {TITLES.filter((t) => t.cat === c).map((t) => {
              const s = t.make().text!.style,
                tx = t.make().text!.text;
              return (
                <button
                  key={t.name}
                  className="tcard"
                  draggable
                  onDragStart={startDrag({ type: 'gen', kind: 'text', extra: t.make() })}
                  onDragEnd={endDrag}
                  onClick={() => C.addGenerated('text', t.make())}
                  title="Click to add at the playhead, or drag to the timeline"
                >
                  <div
                    style={{
                      fontFamily: `"${s.font}"`,
                      fontWeight: s.weight,
                      fontStyle: s.italic ? 'italic' : 'normal',
                      color: s.color,
                      background: s.box ? s.boxColor : 'transparent',
                      textTransform: s.upper ? 'uppercase' : 'none',
                      fontSize: Math.max(8.5, Math.min(20, 9 + s.size / 14, 200 / tx.split('\n')[0].length)),
                      ...(s.gradient
                        ? {
                            background: `linear-gradient(${s.color},${s.color2})`,
                            WebkitBackgroundClip: 'text',
                            color: 'transparent',
                          }
                        : {}),
                    }}
                  >
                    {tx.split('\n')[0]}
                  </div>
                  <span>{t.name}</span>
                </button>
              );
            })}
          </div>
        </div>
      ))}
      <div className="cat">
        <h4>Shapes and backgrounds</h4>
        <div className="tgrid">
          {(['rect', 'ellipse', 'arrow', 'line', 'star', 'triangle'] as const).map((k) => {
            const line = k === 'arrow' || k === 'line',
              shape = {
                shape: k,
                fill: '#f2c744',
                stroke: '#f2c744',
                strokeW: line ? 14 : 0,
                w: k === 'rect' ? 600 : line ? 600 : 360,
                h: line ? 80 : k === 'rect' ? 300 : 360,
                radius: k === 'rect' ? 24 : 0,
                fillOn: true,
              };
            const ex = {
              name: { rect: 'Rectangle', ellipse: 'Ellipse', arrow: 'Arrow', line: 'Line', star: 'Star', triangle: 'Triangle' }[
                k
              ],
              shape,
            };
            return (
              <button
                key={k}
                className="tcard"
                draggable
                onDragStart={startDrag({ type: 'gen', kind: 'shape', extra: ex })}
                onDragEnd={endDrag}
                onClick={() => C.addGenerated('shape', ex)}
              >
                <div className="shp">
                  <svg width="40" height="28" viewBox="0 0 40 28" fill="#f2c744" stroke="#f2c744">
                    {k === 'rect' ? (
                      <rect x="4" y="5" width="32" height="18" rx="3" />
                    ) : k === 'ellipse' ? (
                      <ellipse cx="20" cy="14" rx="13" ry="11" />
                    ) : k === 'triangle' ? (
                      <path d="M20 3l13 22H7z" />
                    ) : k === 'star' ? (
                      <path d="M20 2l3.500 8 8.500.8-6.400 5.700 1.900 8.500L20 20.500 12.500 25l1.900-8.500L8 10.800l8.500-.8z" />
                    ) : (
                      <path d={k === 'line' ? 'M4 14h32' : 'M4 14h26m-7-7l8 7-8 7'} fill="none" strokeWidth="3" />
                    )}
                  </svg>
                </div>
                <span>{ex.name}</span>
              </button>
            );
          })}
          <button
            className="tcard"
            draggable
            onDragStart={startDrag({ type: 'gen', kind: 'solid' })}
            onDragEnd={endDrag}
            onClick={() => C.addGenerated('solid')}
          >
            <div className="shp">
              <i style={{ background: '#2f6f8f', width: 48, height: 27, display: 'block' }} />
            </div>
            <span>Solid color</span>
          </button>
        </div>
      </div>
    </div>
  );
}
void ui;
