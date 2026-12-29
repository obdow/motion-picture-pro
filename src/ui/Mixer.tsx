import { useEffect, useRef, useState } from 'react';
import type { AudioFx, Clip, Param, Sequence, Track } from '../core/types';
import * as C from '../core/commands';
import { AUDIO_FX, newFx, VOICE_PRESETS } from '../core/factory';
import { editSeq, patchClips, setUI, usePlay, useStore, MenuItem, ui } from '../core/store';
import { clamp, ev, fpsVal } from '../core/time';
import { Eq, SR } from '../audio/dsp';
import { meterSubs, meter } from '../render/engine';
import { Icon, IB, Num, Row, Section, Sel, Slider, Tog, Sld } from './kit';
void SR;
const EZ = (v: number) => clamp((20 * Math.log10(Math.max(1e-6, v)) + 60) / 66, 0, 1);
function EqGraph({ fx }: { fx: AudioFx }) {
  const r = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = r.current!,
      w = c.clientWidth,
      h = 70,
      d = devicePixelRatio;
    c.width = w * d;
    c.height = h * d;
    const g = c.getContext('2d')!;
    g.scale(d, d);
    g.fillStyle = '#1a1a1a';
    g.fillRect(0, 0, w, h);
    g.strokeStyle = '#333';
    g.beginPath();
    for (const f of [100, 1000, 10000]) {
      const x = (Math.log(f / 20) / Math.log(1000)) * w;
      g.moveTo(x, 0);
      g.lineTo(x, h);
    }
    g.moveTo(0, h / 2);
    g.lineTo(w, h / 2);
    g.stroke();
    const e = new Eq();
    e.set(fx.params);
    g.strokeStyle = '#8fc79a';
    g.lineWidth = 1.5;
    g.beginPath();
    for (let x = 0; x <= w; x++) {
      const v = 20 * Math.log10(e.response(20 * 1000 ** (x / w)) + 1e-6),
        y = h / 2 - ((v / 24) * h) / 2;
      x ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    g.stroke();
  }, [fx]);
  return <canvas ref={r} style={{ width: '100%', height: 70, display: 'block', marginBottom: 6 }} />;
}
export function FxChain({ fx, set }: { fx: AudioFx[]; set: (label: string, f: (fx: AudioFx[]) => AudioFx[]) => void }) {
  const add = (e: React.MouseEvent) => {
    const items: MenuItem[] = AUDIO_FX.map((d) => ({
      label: d.name,
      on: () => set(`Add ${d.name}`, (l) => [...l, newFx(d.type)]),
    }));
    setUI({ menu: { x: e.clientX, y: e.clientY, items } });
  };
  return (
    <>
      <div className="fxhead">
        <b>Audio effects</b>
        <button className="btn xs" onClick={add}>
          Add effect
        </button>
      </div>
      {fx.map((f, i) => {
        const d = AUDIO_FX.find((x) => x.type === f.type);
        if (!d) return null;
        const up = (n: string, g: (f: AudioFx) => AudioFx) => set(n, (l) => l.map((x) => (x.id === f.id ? g(x) : x)));
        return (
          <Section
            key={f.id}
            t={d.name}
            right={
              <>
                {i > 0 && (
                  <button
                    className="ib"
                    title="Move earlier"
                    onClick={() =>
                      set('Reorder effects', (l) => {
                        const q = [...l];
                        [q[i - 1], q[i]] = [q[i], q[i - 1]];
                        return q;
                      })
                    }
                  >
                    <Icon n="down" s={9} />
                  </button>
                )}
                <Tog v={f.enabled} on={(v) => up('Toggle effect', (x) => ({ ...x, enabled: v }))} />
                <IB n="trash" s={11} t="Remove" on={() => set(`Remove ${d.name}`, (l) => l.filter((x) => x.id !== f.id))} />
              </>
            }
          >
            {f.type === 'eq' && <EqGraph fx={f} />}
            {d.params.map((p) => (
              <Row key={p.k} l={p.label}>
                <Slider
                  v={f.params[p.k] ?? p.def}
                  on={(v) => up(p.label, (x) => ({ ...x, params: { ...x.params, [p.k]: v } }))}
                  min={p.min}
                  max={p.max}
                  step={p.step || 1}
                  def={p.def}
                  log={p.log}
                />
                <Num
                  v={f.params[p.k] ?? p.def}
                  on={(v) => up(p.label, (x) => ({ ...x, params: { ...x.params, [p.k]: v } }))}
                  min={p.min}
                  max={p.max}
                  step={p.step || 1}
                  def={p.def}
                  unit={p.unit}
                />
              </Row>
            ))}
          </Section>
        );
      })}
    </>
  );
}
export function VoiceTools({ c }: { c: Clip }) {
  const st = useStore((s) => s.status[c.mediaId!]),
    job = useStore((s) => s.jobs.find((j) => j.kind === 'clean' && j.mediaId === c.mediaId));
  return (
    <Section t="Voice">
      <div className="btns">
        {VOICE_PRESETS.map((p) => (
          <button
            key={p.name}
            className="btn xs"
            onClick={() =>
              patchClips(
                p.name,
                ui().sel,
                (q) => {
                  q.audio.fx = p.fx();
                },
                false,
              )
            }
          >
            {p.name}
          </button>
        ))}
      </div>
      <Row l="Voice isolation" t="Removes music, traffic and room noise using a speech model on this PC">
        <Tog
          v={c.audio.useClean}
          on={async (v) => {
            patchClips(
              'Voice isolation',
              ui().sel,
              (q) => {
                q.audio.useClean = v;
              },
              false,
            );
            if (v) await C.isolateVoice(c.mediaId!);
          }}
          l={job ? `Working, ${Math.round(job.progress * 100)}%` : c.audio.useClean && st?.clean ? 'On' : 'Keep speech only'}
        />
      </Row>
      <button className="btn" onClick={() => setUI({ dialog: { type: 'silence', data: { id: c.id } } })}>
        Remove silence…
      </button>
    </Section>
  );
}
function Meter({ id, h }: { id: string; h: number }) {
  const r = useRef<HTMLCanvasElement>(null),
    st = useRef({ v: [0, 0], p: [0, 0], t: [0, 0] });
  useEffect(() => {
    let raf = 0;
    const S = st.current,
      go = () => {
        const c = r.current;
        if (!c) return;
        const m = meter,
          v = m ? (id === 'master' ? m.out : m.m[id]) || [0, 0] : [0, 0],
          n = performance.now();
        for (let i = 0; i < 2; i++) {
          S.v[i] = Math.max(EZ(v[i]), S.v[i] - 0.018);
          if (S.v[i] >= S.p[i]) {
            S.p[i] = S.v[i];
            S.t[i] = n;
          } else if (n - S.t[i] > 1200) S.p[i] = Math.max(0, S.p[i] - 0.01);
        }
        const g = c.getContext('2d')!,
          H = c.height;
        g.fillStyle = '#141414';
        g.fillRect(0, 0, c.width, H);
        for (let i = 0; i < 2; i++) {
          const x = i * 7,
            y = (1 - S.v[i]) * H,
            y0 = (1 - EZ(1)) * H,
            y1 = (1 - EZ(0.25)) * H;
          g.fillStyle = '#57a567';
          g.fillRect(x, Math.max(y, y1), 6, H);
          if (y < y1) {
            g.fillStyle = '#d9b43a';
            g.fillRect(x, Math.max(y, y0), 6, y1 - Math.max(y, y0));
          }
          if (y < y0) {
            g.fillStyle = '#d6483c';
            g.fillRect(x, y, 6, y0 - y);
          }
          g.fillStyle = S.p[i] > EZ(1) ? '#ff6a5c' : '#ddd';
          if (S.p[i] > 0.01) g.fillRect(x, (1 - S.p[i]) * H, 6, 1.5);
        }
        raf = requestAnimationFrame(go);
      };
    go();
    return () => cancelAnimationFrame(raf);
  }, [id]);
  return <canvas ref={r} width={13} height={h} className="meter" />;
}
function Fader({ v, on, h }: { v: number; on: (v: number) => void; h: number }) {
  const to = (d: number) => (d <= -60 ? 0 : d < 0 ? 0.75 * (1 + d / 60) ** 1.6 : 0.75 + (d / 12) * 0.25),
    fr = (u: number) => (u <= 0.002 ? -96 : u < 0.75 ? 60 * ((u / 0.75) ** (1 / 1.6) - 1) : ((u - 0.75) / 0.25) * 12);
  const go = (e: React.PointerEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    let d = fr(clamp(1 - (e.clientY - r.top - 9) / (h - 18), 0, 1));
    if (Math.abs(d) < 0.4) d = 0;
    on(Math.round(d * 10) / 10);
  };
  return (
    <div
      className="fader"
      style={{ height: h }}
      role="slider"
      aria-valuenow={v}
      tabIndex={0}
      onDoubleClick={() => on(0)}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        go(e);
      }}
      onPointerMove={(e) => {
        if (e.buttons & 1) go(e);
      }}
      onKeyDown={(e) => {
        const k = e.key === 'ArrowUp' ? 0.5 : e.key === 'ArrowDown' ? -0.5 : 0;
        if (k) {
          e.stopPropagation();
          e.preventDefault();
          on(clamp(v + k, -96, 12));
        }
      }}
    >
      <i style={{ top: 9 + (1 - 0.75) * (h - 18) }} />
      <b style={{ top: (1 - to(v)) * (h - 18) }} />
    </div>
  );
}
export function Mixer({ h }: { h: number }) {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    [open, setOpen] = useState<string | null>(null),
    f = usePlay((p) => (p.playing ? 0 : p.frame));
  void f;
  const tr = s.tracks.filter((t) => t.kind === 'audio'),
    fh = Math.max(70, h - 128);
  const up = (t: Track, n: string, g: (t: Track, s: Sequence) => void) =>
      editSeq(
        n,
        (q) =>
          g(
            q.tracks.find((x) => x.id === t.id)!,
            q,
          ),
        true,
      ),
    o = tr.find((t) => t.id === open);
  return (
    <div className="mixer">
      <div className="strips">
        {tr.map((t) => {
          const g = ev(t.gain as Param, usePlay.getState().frame);
          return (
            <div key={t.id} className={`strip ${open === t.id ? 'on' : ''}`}>
              <button className="sname" title="Show effects and ducking" onClick={() => setOpen(open === t.id ? null : t.id)}>
                {t.name}
              </button>
              <div className="pan" title="Pan">
                <Slider
                  v={t.pan}
                  on={(v) =>
                    up(t, 'Pan', (x) => {
                      x.pan = v;
                    })
                  }
                  min={-100}
                  max={100}
                  def={0}
                />
              </div>
              <div className="fm">
                <Fader
                  v={g}
                  h={fh}
                  on={(v) =>
                    up(t, 'Track volume', (x) => {
                      x.gain = v;
                    })
                  }
                />
                <Meter id={t.id} h={fh} />
              </div>
              <Num
                v={g}
                on={(v) =>
                  up(t, 'Track volume', (x) => {
                    x.gain = v;
                  })
                }
                min={-96}
                max={12}
                step={0.1}
                def={0}
                unit="dB"
              />
              <div className="ms">
                <button
                  className={t.muted ? 'on red' : ''}
                  onClick={() =>
                    up(t, 'Mute', (x) => {
                      x.muted = !x.muted;
                    })
                  }
                >
                  M
                </button>
                <button
                  className={t.solo ? 'on' : ''}
                  onClick={() =>
                    up(t, 'Solo', (x) => {
                      x.solo = !x.solo;
                    })
                  }
                >
                  S
                </button>
                <button className={t.fx.length || t.duck.on ? 'on' : ''} onClick={() => setOpen(open === t.id ? null : t.id)}>
                  FX
                </button>
              </div>
            </div>
          );
        })}
        <div className={`strip master ${open === 'master' ? 'on' : ''}`}>
          <button className="sname" onClick={() => setOpen(open === 'master' ? null : 'master')}>
            Master
          </button>
          <Lufs />
          <div className="fm">
            <Fader
              v={s.masterGain}
              h={fh}
              on={(v) =>
                editSeq(
                  'Master volume',
                  (q) => {
                    q.masterGain = v;
                  },
                  true,
                )
              }
            />
            <Meter id="master" h={fh} />
          </div>
          <Num
            v={s.masterGain}
            on={(v) =>
              editSeq(
                'Master volume',
                (q) => {
                  q.masterGain = v;
                },
                true,
              )
            }
            min={-96}
            max={12}
            step={0.1}
            def={0}
            unit="dB"
          />
          <div className="ms">
            <button className={s.masterFx.length ? 'on' : ''} onClick={() => setOpen(open === 'master' ? null : 'master')}>
              FX
            </button>
          </div>
        </div>
      </div>
      {o && (
        <div className="mixfx scroll">
          <Section t="Ducking">
            <Row l="Lower this track">
              <Tog
                v={o.duck.on}
                on={(v) =>
                  up(o, 'Ducking', (x) => {
                    x.duck.on = v;
                    if (v && !x.duck.source) x.duck.source = tr.find((y) => y.id !== o.id)?.id || '';
                  })
                }
                l="When another track is speaking"
              />
            </Row>
            {o.duck.on && (
              <>
                <Row l="Listen to">
                  <Sel
                    v={o.duck.source}
                    on={(v) =>
                      up(o, 'Ducking source', (x) => {
                        x.duck.source = v;
                      })
                    }
                    o={tr.filter((x) => x.id !== o.id).map((x) => [x.id, x.name])}
                  />
                </Row>
                {(
                  [
                    ['Lower by', 'amount', 0, 40, 12, 'dB'],
                    ['Trigger level', 'threshold', -60, 0, -36, 'dB'],
                    ['Fade down', 'attack', 5, 1000, 80, 'ms'],
                    ['Fade up', 'release', 50, 4000, 500, 'ms'],
                  ] as const
                ).map(([l, k, a, b, d, u]) => (
                  <Sld
                    key={k}
                    l={l}
                    v={o.duck[k]}
                    on={(v) =>
                      up(o, l, (x) => {
                        x.duck[k] = v;
                      })
                    }
                    min={a}
                    max={b}
                    def={d}
                    unit={u}
                  />
                ))}
              </>
            )}
          </Section>
          <FxChain
            fx={o.fx}
            set={(n, g) =>
              up(o, n, (x) => {
                x.fx = g(x.fx);
              })
            }
          />
        </div>
      )}
      {open === 'master' && (
        <div className="mixfx scroll">
          <FxChain
            fx={s.masterFx}
            set={(n, g) =>
              editSeq(
                n,
                (q) => {
                  q.masterFx = g(q.masterFx);
                },
                true,
              )
            }
          />
        </div>
      )}
    </div>
  );
}
function Lufs() {
  const [v, set] = useState<[number, number, number] | null>(null);
  useEffect(() => {
    let t = 0;
    const f = (m: any) => {
      if (m && performance.now() - t > 200) {
        t = performance.now();
        set(m.lufs);
      }
    };
    meterSubs.add(f);
    return () => {
      meterSubs.delete(f);
    };
  }, []);
  const q = (n?: number) => (n == null || n <= -69 ? '--' : n.toFixed(1));
  return (
    <div className="lufs" title="Loudness in LUFS. Most platforms play back at about -14.">
      <span>Now {q(v?.[1])}</span>
      <span>Average {q(v?.[2])}</span>
    </div>
  );
}
export function MiniMeter() {
  return (
    <div className="minim" title="Output level">
      <Meter id="master" h={64} />
    </div>
  );
}
void fpsVal;
