import { useEffect, useRef, useState } from 'react';
import { analyze, computer, liveScale, panel, PerfSet, Sample, setPerf, usePerf } from '../core/perf';
import { setUI, ui, usePlay, useStore } from '../core/store';
import { call, encoders } from '../media/library';
import { setAuto, usePv } from '../render/previews';
import { label } from '../export/exporter';
import { timecode } from '../core/time';
import { seq } from '../core/store';
import { IB, Row, Sel, Tog } from './kit';
const gb = (b: number) => `${(b / 2 ** 30).toFixed(1)} GB`,
  pc = (v: number | null | undefined) => (v == null ? '–' : `${Math.round(v)}%`);
/** Small numbers in the title bar. Click for the full panel. */
export function Readout() {
  const s = usePerf((x) => x.hist[x.hist.length - 1]),
    on = usePerf((x) => x.set.readout);
  if (!on || !s) return null;
  const m = (s.mem / s.memTotal) * 100,
    slow = s.fps != null && s.want != null && s.fps < s.want * 0.87;
  return (
    <button
      className="perf"
      title="Processor, graphics and memory use of the whole computer. Click for details."
      onClick={() => setUI({ dialog: ui().dialog?.type === 'perf' ? null : { type: 'perf' } })}
    >
      <span className={s.cpu > 92 ? 'hot' : ''}>CPU {pc(s.cpu)}</span>
      {s.gpu != null && <span className={s.gpu > 95 ? 'hot' : ''}>GPU {pc(s.gpu)}</span>}
      <span className={m > 92 ? 'hot' : ''}>RAM {pc(m)}</span>
      {s.exp != null ? (
        <span>{Math.round(s.exp)} fps export</span>
      ) : (
        s.fps != null && <span className={slow ? 'hot' : 'ok'}>{Math.round(s.fps)} fps</span>
      )}
    </button>
  );
}
/** Under the picture while playing: says when quality was lowered, or offers to find the cause. */
export function PlayNote() {
  const mul = usePerf((s) => s.mul),
    slow = usePerf((s) => s.slow),
    hints = usePerf((s) => s.set.hints),
    playing = usePlay((p) => p.playing),
    sc = useStore((s) => s.ui.previewScale);
  if (playing && mul < 1 && liveScale() < sc)
    return (
      <span
        className="drop"
        title="Playback could not keep up, so the preview is smaller while playing. Exports are never affected."
      >
        Playing at {liveScale() <= 0.13 ? 'low' : liveScale() <= 0.26 ? 'quarter' : 'half'} quality
      </span>
    );
  if (slow && hints)
    return (
      <button
        className="lnk drop"
        onClick={() => {
          usePerf.setState({ slow: false });
          setUI({ dialog: { type: 'perf', data: { run: true } } });
        }}
      >
        Playback is struggling. Find out why
      </button>
    );
  return null;
}
function Graph({
  h,
  get,
  max,
  col,
  l,
  v,
}: {
  h: Sample[];
  get: (s: Sample) => (number | null)[];
  max: number;
  col: string[];
  l: string;
  v: string;
}) {
  const W = 218,
    H = 44,
    p = (k: number) => {
      let d = '';
      h.forEach((s, i) => {
        const y = get(s)[k];
        if (y == null) {
          d += ' ';
          return;
        }
        d += `${d.trim() && !d.endsWith(' ') ? 'L' : 'M'}${(W - ((h.length - 1 - i) * W) / 119).toFixed(1)},${(H - 1 - Math.min(1, y / max) * (H - 3)).toFixed(1)}`;
      });
      return d;
    };
  return (
    <div className="pg">
      <header>
        <b>{l}</b>
        <span>{v}</span>
      </header>
      <svg width={W} height={H} aria-hidden>
        <line x1={0} x2={W} y1={H / 2} y2={H / 2} />
        {col.map((c, i) => (
          <path key={c} d={p(i)} stroke={c} />
        ))}
      </svg>
    </div>
  );
}
export function PerfSettings() {
  const s = usePerf((x) => x.set),
    pv = usePv((x) => x.auto),
    T = (k: keyof PerfSet, l: string, t: string) => (
      <div className="ps" key={k}>
        <Tog v={s[k] as boolean} on={(v) => void setPerf({ [k]: v })} l={l} />
        <p className="note">{t}</p>
      </div>
    );
  return (
    <>
      {T(
        'auto',
        'Lower preview quality when playback falls behind',
        'Returns to your chosen quality when you pause. Exports are never affected.',
      )}
      {s.auto && (
        <Row l="Lowest quality">
          <Sel
            v={s.min}
            on={(v) => void setPerf({ min: v })}
            o={[
              [0.5, 'Half'],
              [0.25, 'Quarter'],
              [0.125, 'Low'],
            ]}
          />
        </Row>
      )}
      {T('hold', 'Pause AI work while playing', 'Following, erasing and background removal wait, then carry on when you stop.')}
      {T(
        'proxies',
        'Make proxies when footage is too heavy to play',
        'Prepares a smaller stand-in on its own. Uses some disk space.',
      )}
      <div className="ps">
        <Tog v={pv} on={(v) => setAuto(v)} l="Render heavy sections when idle" />
        <p className="note">Prepares demanding parts of the timeline after a few quiet seconds.</p>
      </div>
      {T('memory', 'Clear saved pictures when memory runs low', 'Keeps the app stable when other programs need the memory.')}
      {T('hints', 'Tell me when playback struggles', 'Shows a link under the picture that finds the cause.')}
      {T('readout', 'Show the live readout', 'Processor, graphics and memory in the title bar.')}
    </>
  );
}
export function PerfPanel({ d, close }: { d: any; close: () => void }) {
  const h = usePerf((s) => s.hist),
    fnd = usePerf((s) => s.finding),
    busy = usePerf((s) => s.busy),
    at = usePerf((s) => s.at),
    [hw, sh] = useState<any>(null),
    [enc, se] = useState<Record<string, boolean>>({}),
    [tab, st] = useState<'live' | 'hw' | 'set'>('live'),
    s = h[h.length - 1],
    ran = useRef(false);
  useEffect(() => {
    panel(true);
    void computer().then(sh);
    void encoders().then(se);
    return () => panel(false);
  }, []);
  useEffect(() => {
    if (d.run && !ran.current) {
      ran.current = true;
      setTimeout(() => void analyze(), 200);
    }
  }, [d.run]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        close();
      }
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, []);
  const [p, sp] = useState(() => ({ x: Math.max(8, innerWidth - 506), y: 40 })),
    drag = (e: React.PointerEvent) => {
      if ((e.target as HTMLElement).closest('button')) return;
      const x = e.clientX - p.x,
        y = e.clientY - p.y,
        mv = (z: PointerEvent) =>
          sp({
            x: Math.max(0, Math.min(innerWidth - 200, z.clientX - x)),
            y: Math.max(0, Math.min(innerHeight - 60, z.clientY - y)),
          }),
        up = () => {
          window.removeEventListener('pointermove', mv);
          window.removeEventListener('pointerup', up);
        };
      window.addEventListener('pointermove', mv);
      window.addEventListener('pointerup', up);
    };
  const works = (c: string) =>
      ['nvenc', 'amf', 'qsv']
        .filter((x) => enc[`${c}_${x}`])
        .map((x) => label(`_${x}`) + (enc[`${c}_${x}10`] ? ', 10-bit too' : ''))
        .join('; ') || 'No, uses the processor',
    A = '#f2c744',
    B = '#6a9be0';
  return (
    <div className="perfp" role="dialog" aria-label="Performance" style={{ left: p.x, top: p.y }}>
      <header onPointerDown={drag}>
        <b>Performance</b>
        <div className="seg">
          {(
            [
              ['live', 'Live'],
              ['hw', 'This computer'],
              ['set', 'Settings'],
            ] as const
          ).map(([k, l]) => (
            <button key={k} className={tab === k ? 'on' : ''} onClick={() => st(k)}>
              {l}
            </button>
          ))}
        </div>
        <span className="grow" />
        <IB n="x" t="Close" on={close} />
      </header>
      <div className="pb">
        {tab === 'set' ? (
          <PerfSettings />
        ) : tab === 'hw' ? (
          <>
            {hw && (
              <>
                <Row l="Processor">
                  <span>
                    {hw.cpu}, {hw.threads} threads
                  </span>
                </Row>
                <Row l="Graphics">
                  <span>
                    {hw.gpu
                      .replace(/^ANGLE \((.*)\)$/, '$1')
                      .replace(/ Direct3D.*$| \(0x[0-9a-f]+\).*$/i, '')
                      .replace(/^(AMD|Intel|NVIDIA), /, '') || 'Unknown'}
                    {hw.software && <em className="bad"> Not in use</em>}
                  </span>
                </Row>
                {hw.driver && (
                  <Row l="Driver">
                    <span>{hw.driver}</span>
                  </Row>
                )}
                <Row l="Memory">
                  <span>{gb(hw.mem)}</span>
                </Row>
                <Row l="System">
                  <span>{hw.os}</span>
                </Row>
                {s?.free != null && (
                  <Row l="Cache drive">
                    <span>{gb(s.free)} free</span>
                  </Row>
                )}
              </>
            )}
            <h4>Fast export with the graphics chip</h4>
            <Row l="H.264">
              <span>{works('h264')}</span>
            </Row>
            <Row l="H.265">
              <span>{works('hevc')}</span>
            </Row>
            <Row l="AV1">
              <span>{works('av1')}</span>
            </Row>
          </>
        ) : (
          <>
            {!s ? (
              <p className="note">Collecting numbers…</p>
            ) : (
              <div className="pgs">
                <Graph
                  h={h}
                  l="Processor"
                  v={`${pc(s.cpu)}, this app ${pc(s.app)}`}
                  max={100}
                  get={(x) => [x.cpu, x.app]}
                  col={[B, A]}
                />
                {s.gpu != null ? (
                  <Graph
                    h={h}
                    l="Graphics"
                    v={`${pc(s.gpu)}, this app ${pc(s.gpuApp)}`}
                    max={100}
                    get={(x) => [x.gpu, x.gpuApp]}
                    col={[B, A]}
                  />
                ) : (
                  <div className="pg">
                    <header>
                      <b>Graphics</b>
                    </header>
                    <p className="note">Your system does not report graphics use.</p>
                  </div>
                )}
                <Graph
                  h={h}
                  l="Memory"
                  v={`${gb(s.mem)} of ${gb(s.memTotal)}, this app ${gb(s.memApp)}`}
                  max={s.memTotal}
                  get={(x) => [x.mem, x.memApp]}
                  col={[B, A]}
                />
                {s.disk != null && (
                  <Graph
                    h={h}
                    l="Disk"
                    v={`${pc(s.disk)}, ${((s.diskRate || 0) / 1e6).toFixed(0)} MB/s`}
                    max={100}
                    get={(x) => [x.disk]}
                    col={[B]}
                  />
                )}
                <Graph
                  h={h}
                  l={s.exp != null ? 'Export speed' : 'Playback'}
                  v={
                    s.exp != null
                      ? `${Math.round(s.exp)} fps`
                      : s.fps != null
                        ? `${Math.round(s.fps)} of ${Math.round(s.want!)} fps`
                        : 'Not playing'
                  }
                  max={Math.max(30, ...h.map((x) => Math.max(x.want || 0, x.exp || 0)))}
                  get={(x) => [x.exp ?? x.fps]}
                  col={[A]}
                />
                {(s.dec != null || s.enc != null) && (
                  <div className="pg">
                    <header>
                      <b>Video engine</b>
                    </header>
                    <p className="note">
                      Decoding {pc(s.dec)}
                      <br />
                      Encoding {pc(s.enc)}
                    </p>
                  </div>
                )}
              </div>
            )}
            <p className="key">
              <i style={{ background: B }} />
              Whole computer
              <i style={{ background: A }} />
              This app
            </p>
            <h4>What's slowing playback down?</h4>
            {!fnd && (
              <p className="note">
                Tests the frame under the playhead, one clip and effect at a time. Move the playhead to where it stutters first.
              </p>
            )}
            <div className="btns">
              <button className="btn pri" disabled={busy} onClick={() => void analyze()}>
                {busy ? 'Testing…' : fnd ? 'Test again' : 'Test this frame'}
              </button>
            </div>
            {fnd && (
              <>
                <p className="note">Tested at {timecode(at, seq().fps)}</p>
                {fnd.map((x, i) => (
                  <div key={i} className={`find ${x.bad ? 'b' : ''}`}>
                    <header>
                      <b>{x.title}</b>
                      {x.ms != null && <span>{x.ms < 10 ? x.ms.toFixed(1) : Math.round(x.ms)} ms</span>}
                    </header>
                    <p>{x.detail}</p>
                    {x.fix && (
                      <button className="btn xs" onClick={x.fix.run}>
                        {x.fix.label}
                      </button>
                    )}
                  </div>
                ))}
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
}
