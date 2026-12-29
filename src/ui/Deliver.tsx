import { useEffect, useState } from 'react';
import { create } from 'zustand';
import { chromaOf, estimate, outSize, pickEncoder, PRESETS, Settings } from '../export/settings';
import { label } from '../export/exporter';
import { proj, seq, toast, usePlay, useStore } from '../core/store';
import { fmtDur, fpsVal, timecode, uid } from '../core/time';
import { COMMON_FPS, seqDuration } from '../core/factory';
import { call, encoders } from '../media/library';
import { pause } from '../render/engine';
import * as O from '../core/ops';
import { matteAt } from '../render/plan';
import { Empty, Icon, IB, Row, Section, Seg, Sel, Sld, Tog, Num } from './kit';
interface Q {
  id: string;
  name: string;
  out: string;
  state: 'wait' | 'run' | 'done' | 'error';
  progress: number;
  note?: string;
  eta?: number | null;
  fps?: number;
  size?: number;
  took?: number;
  error?: string;
  spec: any;
}
export const useQ = create<{ q: Q[] }>(() => ({ q: [] }));
const upd = (id: string, p: Partial<Q>) => useQ.setState((s) => ({ q: s.q.map((x) => (x.id === id ? { ...x, ...p } : x)) }));
let wired = false;
export function wireExports() {
  if (wired) return;
  wired = true;
  window.rw.on('export', (d) => {
    const { id, ...r } = d;
    const q = useQ.getState().q.find((x) => x.id === id);
    if (!q || q.state === 'error' || q.state === 'done') return;
    upd(id, r);
    if (d.state === 'done') toast(`${q.name} is ready`, 'ok');
    if (d.state === 'error' && d.error !== 'Cancelled') toast(`Export failed: ${d.error}`, 'error');
    if (d.state === 'done' || d.state === 'error') next();
  });
}
function next() {
  const q = useQ.getState().q;
  if (q.some((x) => x.state === 'run')) return;
  const j = q.find((x) => x.state === 'wait');
  if (!j) return;
  upd(j.id, { state: 'run', note: 'Starting' });
  call('export:start', j.id, j.spec).catch((e) => {
    upd(j.id, { state: 'error', error: e.message });
    next();
  });
}
export async function queueExport(s: Settings, out: string) {
  const p = proj(),
    q = seq(),
    st = useStore.getState().status,
    d = seqDuration(q),
    from = s.range ? (q.markIn ?? 0) : 0,
    to = s.range ? (q.markOut ?? d) : d;
  if (to <= from) return toast('This sequence is empty', 'error');
  const used = O.allClips(q)
      .map((c) => c.mediaId)
      .filter(Boolean) as string[],
    off = used.find((i) => st[i]?.offline);
  if (off) return toast(`${p.media[off].name} is missing. Relink it before exporting.`, 'error');
  const wait = used.find((i) => p.media[i].hasAudio && p.media[i].path && !st[i]?.pcm);
  if (wait) return toast(`Sound for ${p.media[wait].name} is still being prepared. Try again in a moment.`, 'error');
  const bare = q.tracks
    .filter((t) => t.kind === 'video' && !t.muted)
    .flatMap((t) => t.clips)
    .find((c) => c.enabled && c.matte?.on && c.mediaId && !matteAt(c, p.media[c.mediaId], c.srcIn + 0.05));
  if (bare)
    return toast(
      `${bare.name} needs its background removed again before exporting. Open it in the inspector, or turn that off.`,
      'error',
    );
  pause();
  const slim: any = {};
  for (const k in st) slim[k] = { pcm: st[k].pcm, clean: st[k].clean };
  const id = uid();
  useQ.setState((z) => ({
    q: [
      ...z.q,
      {
        id,
        name: out.split(/[\\/]/).pop()!,
        out,
        state: 'wait',
        progress: 0,
        spec: { project: p, seqId: q.id, status: slim, from, to, s, out },
      },
    ],
  }));
  next();
  return id;
}
let mem: { id: string; s: Settings } = { id: 'master', s: PRESETS[0].s };
export function DeliverSettings() {
  const seqn = useStore((x) => x.project.sequences[x.project.active]),
    [pid, setPid] = useState(mem.id),
    [s, setS] = useState(mem.s),
    [enc, setEnc] = useState<Record<string, boolean>>({});
  useEffect(() => {
    void encoders().then(setEnc);
    wireExports();
  }, []);
  const up = (p: Partial<Settings>) => {
    const n = { ...s, ...p };
    setS(n);
    mem = { id: pid, s: n };
  };
  const F = fpsVal(seqn.fps),
    d = seqDuration(seqn),
    fr = s.range ? (seqn.markOut ?? d) - (seqn.markIn ?? 0) : d,
    [W, H] = outSize(seqn.width, seqn.height, s.height),
    lossy = /h264|hevc|av1|vp9/.test(s.vc),
    e = pickEncoder(s, enc),
    base = s.vc,
    hws = ['nvenc', 'amf', 'qsv'].filter((x) => enc[`${base}_${x}`]);
  const vid = s.vc !== 'none';
  const go = async () => {
    const f = await call('dlg:save', {
      title: 'Export',
      defaultPath: `${seqn.name}.${s.ext}`,
      filters: [{ name: s.ext.toUpperCase(), extensions: [s.ext] }],
    });
    if (f) await queueExport(s, f.toLowerCase().endsWith('.' + s.ext) ? f : `${f}.${s.ext}`);
  };
  return (
    <div className="panel lib">
      <div className="tabs">
        <button className="on">Export settings</button>
      </div>
      <div className="scroll">
        <div className="presets">
          {PRESETS.filter((p) => seqn.hdr || !p.s.hdr).map((p) => (
            <button
              key={p.id}
              className={pid === p.id ? 'on' : ''}
              onClick={() => {
                setPid(p.id);
                setS(p.s);
                mem = { id: p.id, s: p.s };
              }}
            >
              <b>{p.name}</b>
              <span>{p.note}</span>
            </button>
          ))}
        </div>
        {vid && (
          <Section t="Picture">
            <Row l="Size">
              <Sel
                v={s.height}
                on={(v) => up({ height: v })}
                o={[
                  [0, `Sequence (${seqn.width} × ${seqn.height})`],
                  ...[4320, 2880, 2160, 1440, 1080, 720, 480, 360].map(
                    (h) => [h, `${outSize(seqn.width, seqn.height, h).join(' × ')}`] as [number, string],
                  ),
                ]}
              />
            </Row>
            <Row l="Frame rate">
              <Sel
                v={s.fps ? `${s.fps.num}/${s.fps.den}` : ''}
                on={(v) => up({ fps: v ? { num: +v.split('/')[0], den: +v.split('/')[1] } : null })}
                o={[
                  ['', `Sequence (${+F.toFixed(3)})`],
                  ...COMMON_FPS.map((f) => [`${f.fps.num}/${f.fps.den}`, f.label] as [string, string]),
                  ['15/1', '15'],
                ]}
              />
            </Row>
            {lossy && (
              <>
                <Row l="Format">
                  <Sel
                    v={s.vc}
                    on={(v) => up({ vc: v })}
                    o={
                      s.ext === 'webm'
                        ? [
                            ['vp9', 'VP9'],
                            ['av1', 'AV1'],
                          ]
                        : [
                            ['h264', 'H.264'],
                            ['hevc', 'H.265 (HEVC)'],
                            ['av1', 'AV1'],
                          ]
                    }
                  />
                </Row>
                {seqn.hdr && (s.vc === 'hevc' || s.vc === 'av1') && (
                  <Row l="Color">
                    <Sel
                      v={s.hdr || ''}
                      on={(v) => up({ hdr: (v || undefined) as any, tenBit: !!v || s.tenBit })}
                      o={[
                        ['', 'Standard (converted)'],
                        ['hlg', 'HDR, HLG'],
                        ['pq', 'HDR10, PQ'],
                      ]}
                    />
                  </Row>
                )}
                <Row l="Encoder">
                  <Sel
                    v={s.encoder}
                    on={(v) => up({ encoder: v })}
                    o={[
                      ['auto', `Automatic (${label(e)})`],
                      ...hws.map((h) => [h, label('_' + h)] as [string, string]),
                      ['cpu', 'Processor (slow, best quality)'],
                    ]}
                  />
                </Row>
                <Row l="Effort">
                  <Seg
                    v={s.effort || 'balanced'}
                    on={(v) => up({ effort: v })}
                    o={[
                      ['fast', 'Fast'],
                      ['balanced', 'Balanced'],
                      ['best', 'Best'],
                    ]}
                  />
                </Row>
                {s.effort === 'best' && /libx|svt|vpx/.test(e) && (
                  <p className="note">Best uses the processor and can take several times longer.</p>
                )}
                <Row l="Aim for">
                  <Sel
                    v={s.mode}
                    on={(v) => up({ mode: v })}
                    o={[
                      ['quality', 'Constant quality'],
                      ['bitrate', 'Target bitrate'],
                    ]}
                  />
                </Row>
                {s.mode === 'quality' ? (
                  <Sld l="Quality" v={s.quality} on={(v) => up({ quality: v })} min={0} max={100} def={88} />
                ) : (
                  <Row l="Bitrate">
                    <Num v={s.mbps} on={(v) => up({ mbps: v })} min={0.5} max={800} step={0.5} unit="Mbps" />
                  </Row>
                )}
                {(s.vc === 'h264' || s.vc === 'hevc') && !s.hdr && (
                  <Row l="Color detail">
                    <Sel
                      v={chromaOf(s)}
                      on={(v) => up({ chroma: v })}
                      o={[
                        ['420', 'Standard (4:2:0)'],
                        ['422', 'High (4:2:2, 10-bit)'],
                        ['444', 'Full (4:4:4, 10-bit)'],
                      ]}
                    />
                  </Row>
                )}
                {chromaOf(s) !== '420' && (
                  <p className="note">For editing and grading in other apps. Many phones, TVs and browsers cannot play it.</p>
                )}
                {(s.vc === 'hevc' || s.vc === 'av1') && chromaOf(s) === '420' && (
                  <Row l="Depth">
                    <Tog v={s.tenBit} on={(v) => up({ tenBit: v })} l="10-bit color" />
                  </Row>
                )}
              </>
            )}
          </Section>
        )}
        {s.ac !== 'none' && (
          <Section t="Sound">
            {/aac|opus|mp3/.test(s.ac) && (
              <Row l="Bitrate">
                <Sel
                  v={s.akbps}
                  on={(v) => up({ akbps: v })}
                  o={[96, 128, 160, 192, 256, 320, ...(s.ac === 'aac' ? [448, 512] : [])].map((k) => [k, `${k} kbps`])}
                />
              </Row>
            )}
            <Row l="Loudness">
              <Sel
                v={s.lufs == null ? 0 : s.lufs}
                on={(v) => up({ lufs: v || null })}
                o={[
                  [0, 'Leave as mixed'],
                  [-14, '−14 LUFS (YouTube, Spotify)'],
                  [-16, '−16 LUFS (podcasts)'],
                  [-23, '−23 LUFS (European TV)'],
                  [-24, '−24 LUFS (US TV)'],
                ]}
              />
            </Row>
          </Section>
        )}
        <Section t="Options">
          <Row l="Range">
            <Tog v={s.range} on={(v) => up({ range: v })} l="Only between in and out" />
          </Row>
          {vid && (
            <>
              <Row l="Captions">
                <Tog v={s.captions} on={(v) => up({ captions: v })} l="Draw into the picture" />
              </Row>
              <Row l="">
                <Tog v={s.srt} on={(v) => up({ srt: v })} l="Also save an SRT file" />
              </Row>
            </>
          )}
          {seqn.markers.length > 0 && (
            <button
              className="btn"
              onClick={() => {
                const t = seqn.markers.map((m) => `${fmtDur(m.t / F)} ${m.name || 'Chapter'}`);
                void navigator.clipboard.writeText((seqn.markers[0].t > F ? ['0:00 Intro', ...t] : t).join('\n'));
                toast('Chapter list copied, ready to paste into a YouTube description', 'ok');
              }}
            >
              Copy YouTube chapters from markers
            </button>
          )}
        </Section>
      </div>
      <div className="expfoot">
        <div>
          {vid ? `${W} × ${H}, ` : ''}
          {timecode(fr, seqn.fps)}
          <em>about {size(estimate(s, W, H, s.fps ? fpsVal(s.fps) : F, fr / F))}</em>
        </div>
        <button className="btn pri big" disabled={!d} onClick={() => void go()}>
          Export…
        </button>
      </div>
    </div>
  );
}
export const size = (b: number) =>
  b > 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b > 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.max(1, Math.round(b / 1e3))} KB`;
export function Queue() {
  const q = useQ((s) => s.q);
  usePlay(() => 0);
  return (
    <div className="panel insp">
      <div className="clipname">
        <b>Export queue</b>
        {q.some((x) => x.state === 'done' || x.state === 'error') && (
          <button className="lnk" onClick={() => useQ.setState({ q: q.filter((x) => x.state === 'run' || x.state === 'wait') })}>
            Clear finished
          </button>
        )}
      </div>
      <div className="scroll">
        {!q.length && <Empty>Exports appear here. You can keep editing while they run.</Empty>}
        {q.map((x) => (
          <div key={x.id} className={`qj ${x.state}`}>
            <header>
              <b title={x.out}>{x.name}</b>
              {x.state === 'run' || x.state === 'wait' ? (
                <IB
                  n="x"
                  s={11}
                  t="Cancel"
                  on={() => {
                    if (x.state === 'wait') upd(x.id, { state: 'error', error: 'Cancelled' });
                    else void call('export:cancel', x.id);
                  }}
                />
              ) : x.state === 'done' ? (
                <>
                  <button className="btn xs" onClick={() => void call('fs:open', x.out)}>
                    Play
                  </button>
                  <button className="btn xs" onClick={() => void call('fs:show', x.out)}>
                    Show in folder
                  </button>
                </>
              ) : (
                <button
                  className="btn xs"
                  onClick={() => {
                    upd(x.id, { state: 'wait', error: undefined, progress: 0 });
                    next();
                  }}
                >
                  Try again
                </button>
              )}
            </header>
            {x.state === 'run' && (
              <>
                <div className="prog">
                  <i style={{ width: `${x.progress * 100}%` }} />
                </div>
                <p>
                  {x.note}
                  {x.fps ? `, ${x.fps.toFixed(0)} fps` : ''}
                  {x.eta ? `, ${fmtDur(x.eta)} left` : ''}
                </p>
              </>
            )}
            {x.state === 'wait' && <p>Waiting</p>}
            {x.state === 'done' && (
              <p>
                <Icon n="check" s={10} /> {x.size ? size(x.size) : 'Finished'} in {fmtDur(x.took || 0)}
              </p>
            )}
            {x.state === 'error' && <p className="bad">{x.error}</p>}
          </div>
        ))}
      </div>
    </div>
  );
}
