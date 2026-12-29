import { useEffect, useMemo, useRef, useState } from 'react';
import type { CaptionStyle } from '../core/types';
import * as C from '../core/commands';
import * as O from '../core/ops';
import {
  addCaption,
  capTrack,
  cutWords,
  FILLERS,
  group,
  nameSpeakers,
  importSrt,
  setCaptionText,
  timelineWords,
  toSrt,
  transcribe,
  writeCaptions,
} from '../core/captions';
import { editSeq, playhead, proj, seq, setSel, setUI, toast, usePlay, useStore, ui } from '../core/store';
import { fpsVal, timecode, uid } from '../core/time';
import { CAPTION_LOOKS } from '../core/looks';
import { call, jobDrop, jobSet } from '../media/library';
import { seek } from '../render/engine';
import { edit } from '../core/store';
import { findSpeakers, speakerAt } from '../core/smart';
import { Color, Empty, Icon, IB, Row, Section, Sel, Sld, Tog } from './kit';
import { StyleRows } from './Inspector';
interface Mdl {
  id: string;
  name: string;
  note: string;
  size: number;
  ready: boolean;
}
export const LANGS: [string, string][] = [
  ['', 'Detect automatically'],
  ['en', 'English'],
  ['es', 'Spanish'],
  ['fr', 'French'],
  ['de', 'German'],
  ['pt', 'Portuguese'],
  ['it', 'Italian'],
  ['nl', 'Dutch'],
  ['pl', 'Polish'],
  ['ru', 'Russian'],
  ['uk', 'Ukrainian'],
  ['tr', 'Turkish'],
  ['ar', 'Arabic'],
  ['hi', 'Hindi'],
  ['ja', 'Japanese'],
  ['ko', 'Korean'],
  ['zh', 'Chinese'],
  ['vi', 'Vietnamese'],
  ['id', 'Indonesian'],
  ['th', 'Thai'],
  ['sv', 'Swedish'],
  ['el', 'Greek'],
  ['he', 'Hebrew'],
  ['cs', 'Czech'],
  ['ro', 'Romanian'],
  ['hu', 'Hungarian'],
];
export function CaptionPanel() {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    media = useStore((x) => x.project.media),
    jobs = useStore((x) => x.jobs.filter((j) => j.kind === 'asr' || j.kind === 'model').length),
    running = useStore((x) => x.jobs.find((j) => j.kind === 'asr' || j.kind === 'model')),
    [tab, setTab] = useState<'transcript' | 'captions'>('transcript'),
    [ms, setMs] = useState<Mdl[]>([]),
    [model, setModel] = useState(() => localStorage.getItem('asr') || 'parakeet-en'),
    [lang, setLang] = useState('');
  const load = () => call('speech:models').then(setMs);
  useEffect(() => {
    void load();
  }, []);
  const M = ms.find((m) => m.id === model);
  const ids = useMemo(
      () =>
        [
          ...new Set(
            s.tracks
              .filter((t) => t.kind === 'audio' && !t.muted)
              .flatMap((t) => t.clips.filter((c) => c.enabled && c.mediaId).map((c) => c.mediaId!)),
          ),
        ].filter((i) => media[i]?.path),
      [s, media],
    ),
    missing = ids.filter((i) => !media[i].transcript);
  const get = async () => {
    const j = uid();
    jobSet({ id: j, kind: 'model', label: `Downloading the ${M!.name} model`, state: 'run', progress: 0 });
    try {
      await call('speech:download', model, j);
      toast('Speech model installed', 'ok');
    } catch (e: any) {
      toast(e.message, 'error');
    }
    jobDrop(j);
    void load();
  };
  return (
    <div className="panel lib caps">
      <div className="tabs">
        <button className={tab === 'transcript' ? 'on' : ''} onClick={() => setTab('transcript')}>
          Transcript
        </button>
        <button className={tab === 'captions' ? 'on' : ''} onClick={() => setTab('captions')}>
          Captions
        </button>
      </div>
      <div className="capctl">
        <Row l="Language">
          <Sel
            v={model}
            on={(v) => {
              setModel(v);
              localStorage.setItem('asr', v);
            }}
            o={ms.map((m) => [m.id, m.name + (m.ready ? '' : ` (${Math.round(m.size / 1e6)} MB download)`)])}
          />
        </Row>
        {model === 'whisper-small' && (
          <Row l="Spoken">
            <Sel v={lang} on={setLang} o={LANGS} />
          </Row>
        )}
        {running ? (
          <div className="prog">
            <i style={{ width: `${running.progress * 100}%` }} />
            <span>
              {running.label}, {Math.round(running.progress * 100)}%
            </span>
            {running.kind === 'asr' && (
              <button className="lnk" onClick={() => void call('speech:stop')}>
                Stop
              </button>
            )}
          </div>
        ) : (
          <div className="btns">
            {M && !M.ready ? (
              <button className="btn pri" onClick={get}>
                Download speech model
              </button>
            ) : (
              <button
                className="btn pri"
                disabled={!ids.length}
                onClick={() => void transcribe(missing.length ? missing : ids, model, lang)}
              >
                {missing.length || !ids.length ? 'Transcribe timeline' : 'Transcribe again'}
              </button>
            )}
          </div>
        )}
        <p className="note">{M?.note.replace(/\.$/, '')}. Your audio never leaves this computer.</p>
      </div>
      {tab === 'transcript' ? <Transcript busy={!!jobs} /> : <List />}
    </div>
  );
}
function Transcript({ busy }: { busy: boolean }) {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    media = useStore((x) => x.project.media),
    ws = useMemo(() => timelineWords(s), [s, media]),
    [sel, set] = useState<[number, number] | null>(null),
    [q, setQ] = useState(''),
    box = useRef<HTMLDivElement>(null),
    fps = fpsVal(s.fps),
    dr = useRef(false);
  const act = usePlay((p) => {
      let lo = 0,
        hi = ws.length - 1,
        r = -1;
      while (lo <= hi) {
        const m = (lo + hi) >> 1;
        if (ws[m].f0 <= p.frame + 1) {
          r = m;
          lo = m + 1;
        } else hi = m - 1;
      }
      return r;
    }),
    playing = usePlay((p) => p.playing);
  useEffect(() => {
    if (playing) box.current?.querySelector('.act')?.scrollIntoView({ block: 'center', behavior: 'smooth' });
  }, [act, playing]);
  useEffect(() => set(null), [ws.length]);
  const fl = ws.map((w, i) => (FILLERS.test(w.w) ? i : -1)).filter((i) => i >= 0),
    rep = ws
      .map((w, i) =>
        i &&
        w.w.toLowerCase().replace(/\W/g, '') === ws[i - 1].w.toLowerCase().replace(/\W/g, '') &&
        w.w.length > 1 &&
        w.f0 - ws[i - 1].f1 < fps
          ? i - 1
          : -1,
      )
      .filter((i) => i >= 0);
  const [a, b] = sel ? [Math.min(...sel), Math.max(...sel)] : [-1, -2];
  const cut = () => {
    if (!sel) return;
    const n = new Set<number>();
    for (let i = a; i <= b; i++) n.add(i);
    cutWords(ws, n);
    set(null);
  };
  if (!ws.length)
    return (
      <Empty>
        {busy ? (
          'Listening…'
        ) : (
          <>
            Transcribe the timeline to edit it like a document.
            <br />
            Deleting words cuts the footage behind them.
          </>
        )}
      </Empty>
    );
  return (
    <>
      <div className="binbar">
        <span className="search wide">
          <Icon n="search" s={11} />
          <input
            placeholder="Find a word"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === 'Enter') {
                const i = ws.findIndex((w, k) => k > act && w.w.toLowerCase().includes(q.toLowerCase()));
                const z = i >= 0 ? i : ws.findIndex((w) => w.w.toLowerCase().includes(q.toLowerCase()));
                if (z >= 0) seek(ws[z].f0);
              }
            }}
          />
        </span>
      </div>
      <div className="btns pad">
        <button className="btn xs" disabled={!sel} onClick={cut}>
          Cut selected words
        </button>
        <button
          className="btn xs"
          disabled={!fl.length}
          onClick={() => {
            cutWords(ws, new Set(fl));
            toast(`Removed ${fl.length} filler words`, 'ok');
          }}
        >
          Remove fillers{fl.length ? ` (${fl.length})` : ''}
        </button>
        <button
          className="btn xs"
          disabled={!rep.length}
          onClick={() => {
            cutWords(ws, new Set(rep));
            toast(`Removed ${rep.length} repeats`, 'ok');
          }}
        >
          Remove repeats{rep.length ? ` (${rep.length})` : ''}
        </button>
      </div>
      <SpeakerBar ids={[...new Set(ws.map((w) => O.find(s, w.clip)?.clip.mediaId).filter(Boolean) as string[])]} />
      <div
        className="scroll words"
        ref={box}
        tabIndex={0}
        onKeyDown={(e) => {
          if ((e.key === 'Delete' || e.key === 'Backspace') && sel) {
            e.preventDefault();
            e.stopPropagation();
            cut();
          }
        }}
        onPointerUp={() => {
          dr.current = false;
        }}
      >
        {ws.map((w, i) => {
          const gap = i ? (w.f0 - ws[i - 1].f1) / fps : 0;
          const md = media[O.find(s, w.clip)?.clip.mediaId || ''],
            sp = speakerAt(md, w.t0, w.t1),
            pv = i ? speakerAt(media[O.find(s, ws[i - 1].clip)?.clip.mediaId || ''], ws[i - 1].t0, ws[i - 1].t1) : -1;
          return (
            <span key={i}>
              {sp >= 0 && sp !== pv && (
                <button
                  className="sp"
                  style={{ color: SPK[sp % 6] }}
                  title="Rename this speaker"
                  onClick={() =>
                    setUI({
                      dialog: {
                        type: 'rename',
                        data: {
                          title: 'Rename speaker',
                          value: md!.speakers!.names[sp],
                          go: (v: string) =>
                            edit('Rename speaker', (p) => {
                              p.media[md!.id].speakers!.names[sp] = v;
                            }),
                        },
                      },
                    })
                  }
                >
                  {md!.speakers!.names[sp]}
                </button>
              )}
              {gap > 1.2 && (
                <em
                  className="gap"
                  title="Pause. Click to cut it."
                  onClick={() => {
                    const p = ws[i - 1],
                      n = Math.round(0.15 * fps);
                    editSeq('Cut pause', (x) => O.extract(x, Math.round(p.f1) + n, Math.round(w.f0) - n));
                  }}
                >
                  {gap.toFixed(1)} s
                </em>
              )}
              <span
                className={`w ${i === act ? 'act' : ''} ${i >= a && i <= b ? 'sel' : ''} ${FILLERS.test(w.w) ? 'fil' : ''} ${q && w.w.toLowerCase().includes(q.toLowerCase()) ? 'fnd' : ''}`}
                onPointerDown={(e) => {
                  if (e.shiftKey && sel) {
                    set([sel[0], i]);
                    return;
                  }
                  dr.current = true;
                  set([i, i]);
                  seek(w.f0);
                }}
                onPointerEnter={() => {
                  if (dr.current && sel) set([sel[0], i]);
                }}
              >
                {w.w}
              </span>{' '}
            </span>
          );
        })}
      </div>
      <MakeCaptions ws={ws} />
    </>
  );
}
const SPK = ['#f2c744', '#6fc3df', '#e58a7b', '#8fc97f', '#b59be0', '#e0a94f'];
function SpeakerBar({ ids }: { ids: string[] }) {
  const [n, set] = useState(0),
    md = useStore((s) => s.project.media),
    any = ids.some((i) => md[i].speakers);
  return (
    <div className="btns spk">
      <button className="btn xs" onClick={() => void findSpeakers(ids, n)}>
        {any ? 'Find speakers again' : 'Find speakers'}
      </button>
      <Sel
        v={n}
        on={set}
        o={[[0, 'Any number'], ...[1, 2, 3, 4, 5, 6].map((k) => [k, `${k} speaker${k > 1 ? 's' : ''}`] as [number, string])]}
      />
    </div>
  );
}
function MakeCaptions({ ws }: { ws: ReturnType<typeof timelineWords> }) {
  const s = seq(),
    tall = s.height > s.width,
    [mc, setMc] = useState(tall ? 22 : 42),
    [mw, setMw] = useState(tall ? 4 : 12),
    [nm, setNm] = useState(false),
    md = useStore((x) => x.project.media),
    mo = (w: (typeof ws)[0]) => md[O.find(s, w.clip)?.clip.mediaId || ''],
    who = (w: (typeof ws)[0]) => speakerAt(mo(w), w.t0, w.t1),
    many = Object.values(md).some((m) => (m.speakers?.names.length || 0) > 1);
  return (
    <Section t="Create captions">
      <Sld l="Letters per caption" v={mc} on={setMc} min={8} max={90} def={42} />
      <Sld l="Words per caption" v={mw} on={setMw} min={1} max={20} def={12} />
      {many && (
        <Row l="Speakers">
          <Tog v={nm} on={setNm} l="Show names when the voice changes" />
        </Row>
      )}
      <button
        className="btn pri"
        onClick={() => {
          const w = many ? who : undefined,
            g0 = group(ws, fpsVal(s.fps), { maxChars: mc, maxWords: mw, gap: 0.7, minDur: 0.6 }, w),
            g = nm && w ? nameSpeakers(g0, w, (q) => mo(q)!.speakers!.names[who(q)]) : g0,
            had = capTrack(s)?.clips.length;
          const go = () => {
            writeCaptions(g);
            toast(`Created ${g.length} captions`, 'ok');
          };
          had
            ? setUI({
                dialog: {
                  type: 'confirm',
                  data: {
                    title: 'Replace existing captions?',
                    body: `The ${had} captions on the timeline will be replaced, including edits you made to them. You can undo this.`,
                    ok: 'Replace',
                    go,
                  },
                },
              })
            : go();
        }}
      >
        Create captions
      </button>
    </Section>
  );
}
function List() {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    t = capTrack(s),
    sel = useStore((x) => x.ui.sel),
    f = usePlay((p) => p.frame),
    box = useRef<HTMLDivElement>(null);
  const cur = t?.clips.find((c) => f >= c.start && f < O.end(c))?.id;
  useEffect(() => {
    if (usePlay.getState().playing) box.current?.querySelector('.cur')?.scrollIntoView({ block: 'nearest' });
  }, [cur]);
  return (
    <>
      <div className="btns pad">
        <button
          className="btn xs"
          onClick={() => {
            const id = addCaption(playhead());
            if (id) setSel([id]);
            else toast('There is already a caption here');
          }}
        >
          Add caption
        </button>
        <button
          className="btn xs"
          onClick={async () => {
            const p = await call('dlg:open', {
              title: 'Import captions',
              properties: ['openFile'],
              filters: [{ name: 'Captions', extensions: ['srt', 'vtt'] }],
            });
            if (p[0]) importSrt(await call('fs:read', p[0]));
          }}
        >
          Import SRT
        </button>
        <button
          className="btn xs"
          disabled={!t?.clips.length}
          onClick={async () => {
            const p = await call('dlg:save', {
              title: 'Export captions',
              defaultPath: `${s.name}.srt`,
              filters: [
                { name: 'SubRip', extensions: ['srt'] },
                { name: 'WebVTT', extensions: ['vtt'] },
              ],
            });
            if (p) {
              await call('fs:write', p, toSrt(seq(), /\.vtt$/i.test(p)));
              toast('Captions exported', 'ok');
            }
          }}
        >
          Export
        </button>
      </div>
      {!t?.clips.length ? (
        <Empty>No captions yet</Empty>
      ) : (
        <div className="scroll caplist" ref={box}>
          {t.clips.map((c, i) => (
            <div
              key={c.id}
              className={`cap ${c.id === cur ? 'cur' : ''} ${sel.includes(c.id) ? 'sel' : ''}`}
              onClick={() => {
                setSel([c.id]);
                seek(c.start);
              }}
            >
              <span className="ct">{timecode(c.start, s.fps)}</span>
              <textarea
                rows={Math.max(1, Math.ceil(c.text!.text.length / 34))}
                value={c.text!.text}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault();
                    const at = e.currentTarget.selectionStart,
                      tx = c.text!.text,
                      k = tx.slice(0, at).split(/\s+/).filter(Boolean).length;
                    if (c.words && k > 0 && k < c.words.length)
                      editSeq('Split caption', (q) => {
                        O.split(q, c.start + Math.max(1, Math.round(c.words![k].t0 * fpsVal(s.fps))), new Set([c.id]));
                      });
                  }
                }}
                onChange={(e) => setCaptionText(c.id, e.target.value)}
              />
              <span className="ca">
                {i < t.clips.length - 1 && (
                  <IB
                    n="link"
                    s={11}
                    t="Join with the next caption"
                    on={() =>
                      editSeq('Join captions', (q) => {
                        const T = capTrack(q)!,
                          a = T.clips[i],
                          b = T.clips[i + 1],
                          d = (b.start - a.start) / fpsVal(q.fps);
                        a.words = [...(a.words || []), ...(b.words || []).map((w) => ({ ...w, t0: w.t0 + d, t1: w.t1 + d }))];
                        a.text!.text += ' ' + b.text!.text;
                        a.dur = O.end(b) - a.start;
                        T.clips.splice(i + 1, 1);
                      })
                    }
                  />
                )}
                <IB
                  n="trash"
                  s={11}
                  t="Delete caption"
                  on={() =>
                    editSeq('Delete caption', (q) => {
                      const T = capTrack(q)!;
                      T.clips = T.clips.filter((x) => x.id !== c.id);
                    })
                  }
                />
              </span>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
export function CaptionStylePanel() {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    t = capTrack(s);
  const set = (n: string, f: (c: CaptionStyle) => void) =>
    editSeq(
      n,
      (q) => {
        const T = capTrack(q);
        if (T?.caption) f(T.caption);
      },
      true,
    );
  const k = Math.min(s.width, s.height) / 1080;
  if (!t?.caption)
    return (
      <div className="panel insp">
        <Empty>
          Caption styles appear here once the sequence has captions
          <br />
          <button className="btn" onClick={() => C.addTrack('caption')}>
            Add a caption track
          </button>
        </Empty>
      </div>
    );
  const c = t.caption;
  return (
    <div className="panel insp">
      <div className="clipname">
        <b>Caption style</b>
      </div>
      <div className="scroll">
        <div className="tgrid pad">
          {CAPTION_LOOKS.map((l) => (
            <button
              key={l.name}
              className="tcard"
              onClick={() =>
                editSeq('Caption style', (q) => {
                  const T = capTrack(q)!;
                  T.caption = { ...l.style, size: Math.round(l.style.size * k) };
                })
              }
            >
              <div
                style={{
                  fontFamily: `"${l.style.font}"`,
                  fontWeight: l.style.weight,
                  fontSize: 15,
                  textTransform: l.style.upper ? 'uppercase' : 'none',
                  background: l.style.box ? '#000a' : undefined,
                }}
              >
                Say&nbsp;
                <span
                  style={{
                    color: l.style.highlight === 'color' || l.style.highlight === 'scale' ? l.style.highlightColor : undefined,
                    background: l.style.highlight === 'box' ? l.style.highlightColor : undefined,
                  }}
                >
                  it
                </span>
              </div>
              <span>{l.name}</span>
            </button>
          ))}
        </div>
        <Section t="Placement">
          <Sld
            l="Height in frame"
            v={c.posY}
            on={(v) =>
              set('Caption position', (x) => {
                x.posY = v;
              })
            }
            min={3}
            max={97}
            def={84}
            unit="%"
          />
        </Section>
        <Section t="Spoken word">
          <Row l="Highlight">
            <Sel
              v={c.highlight}
              on={(v) =>
                set('Highlight', (x) => {
                  x.highlight = v;
                })
              }
              o={[
                ['none', 'None'],
                ['color', 'Change color'],
                ['box', 'Box behind'],
                ['scale', 'Color and grow'],
              ]}
            />
          </Row>
          {c.highlight !== 'none' && (
            <Row l="Highlight color">
              <Color
                v={c.highlightColor}
                on={(v) =>
                  set('Highlight color', (x) => {
                    x.highlightColor = v;
                  })
                }
              />
            </Row>
          )}
          <Row l="Reveal">
            <Tog
              v={c.wordByWord}
              on={(v) =>
                set('Reveal', (x) => {
                  x.wordByWord = v;
                })
              }
              l="Show words as they are spoken"
            />
          </Row>
          <Row l="Entrance">
            <Sel
              v={c.anim}
              on={(v) =>
                set('Entrance', (x) => {
                  x.anim = v;
                })
              }
              o={[
                ['none', 'None'],
                ['pop', 'Pop'],
                ['fade', 'Fade'],
              ]}
            />
          </Row>
        </Section>
        <StyleRows cap s={c} set={(n, f) => set(n, f)} />
      </div>
    </div>
  );
}
void proj;
void ui;
