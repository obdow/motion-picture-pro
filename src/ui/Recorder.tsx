import { useEffect, useRef, useState } from 'react';
import * as O from '../core/ops';
import { editSeq, proj, seq, setSel, setUI, toast } from '../core/store';
import { fmtDur, fpsVal, uid } from '../core/time';
import { seqDuration, snapFps } from '../core/factory';
import { call, importFiles } from '../media/library';
import { pause, seek } from '../render/engine';
import { Row, Sel, Tog, Icon } from './kit';
import { fit } from '../core/commands';
interface Src {
  id: string;
  name: string;
  screen: boolean;
  thumb: string;
}
interface Track {
  kind: 'Screen' | 'Webcam' | 'Microphone';
  stream: MediaStream;
  rec: MediaRecorder;
  raw: string;
  out: string;
  at: number;
  chain: Promise<any>;
  bytes: number;
}
let live: { tracks: Track[]; t0: number; stamp: string } | null = null;
let onEnd: (() => void) | null = null;
const VID = [
    'video/mp4;codecs=avc1.640034,mp4a.40.2',
    'video/mp4;codecs=avc1.64002A,mp4a.40.2',
    'video/mp4;codecs=avc1.42E01F,mp4a.40.2',
    'video/x-matroska;codecs=avc1',
    'video/webm;codecs=vp9,opus',
    'video/webm;codecs=vp8,opus',
  ],
  AUD = ['audio/webm;codecs=opus'];
const pickType = (video: boolean) => (video ? VID : AUD).find((m) => MediaRecorder.isTypeSupported(m)) || '';
const extOf = (m: string) => (/mp4/.test(m) ? '.mp4' : /matroska/.test(m) ? '.mkv' : '.webm');
export interface RecOpts {
  screen: string;
  sound: boolean;
  cam: string;
  mic: string;
  fps: number;
  hide: boolean;
  count: number;
}
export async function startRecording(o: RecOpts) {
  if (live) return;
  pause();
  const dir: string = await call('rec:dir'),
    sep = dir.includes('\\') ? '\\' : '/',
    stamp = new Date().toISOString().slice(0, 19).replace('T', ' ').replace(/:/g, '-'),
    got: [Track['kind'], MediaStream][] = [];
  const drop = () => got.forEach(([, s]) => s.getTracks().forEach((t) => t.stop()));
  try {
    if (o.screen) {
      await call('rec:pick', { id: o.screen, audio: o.sound });
      got.push([
        'Screen',
        await navigator.mediaDevices.getDisplayMedia({
          video: { frameRate: { ideal: o.fps, max: o.fps } },
          audio: o.sound,
        } as any),
      ]);
    }
    if (o.cam)
      got.push([
        'Webcam',
        await navigator.mediaDevices.getUserMedia({
          video: { deviceId: { exact: o.cam }, width: { ideal: 1920 }, height: { ideal: 1080 }, frameRate: { ideal: 30 } },
        }),
      ]);
    if (o.mic)
      got.push([
        'Microphone',
        await navigator.mediaDevices.getUserMedia({
          audio: { deviceId: { exact: o.mic }, echoCancellation: false, noiseSuppression: false, autoGainControl: false },
        }),
      ]);
  } catch (e: any) {
    drop();
    throw new Error(
      /NotAllowed|Permission/i.test(e.name + e.message)
        ? 'Windows is blocking access. Check Settings, Privacy and security, for Camera and Microphone.'
        : /NotReadable/i.test(e.name)
          ? 'The camera or microphone is in use by another app.'
          : e.message,
    );
  }
  if (!got.length) throw new Error('Choose at least one thing to record');
  const tracks: Track[] = got.map(([kind, stream]) => {
    const v = stream.getVideoTracks()[0],
      type = pickType(!!v),
      s = v?.getSettings(),
      bps = v ? Math.min(60e6, Math.max(6e6, (s!.width || 1920) * (s!.height || 1080) * (s!.frameRate || 30) * 0.11)) : undefined,
      rec = new MediaRecorder(stream, { mimeType: type, videoBitsPerSecond: bps, audioBitsPerSecond: 256000 }),
      base = `${dir}${sep}${kind} ${stamp}`,
      ext = extOf(type);
    return { kind, stream, rec, raw: `${base}.recording${ext}`, out: base + ext, at: 0, chain: Promise.resolve(), bytes: 0 };
  });
  live = { tracks, t0: performance.now(), stamp };
  for (const t of tracks) {
    t.rec.onstart = () => {
      t.at = performance.now();
    };
    t.rec.ondataavailable = (e) => {
      if (!e.data.size) return;
      t.bytes += e.data.size;
      t.chain = t.chain
        .then(async () => call('fs:append', t.raw, new Uint8Array(await e.data.arrayBuffer())))
        .catch((x) => {
          toast(`Recording stopped: ${x.message}`, 'error');
          void stopRecording();
        });
    };
    t.stream.getTracks().forEach((q) => q.addEventListener('ended', () => void stopRecording()));
  }
  tracks.forEach((t) => t.rec.start(1000));
  live.t0 = performance.now();
  const key = await call('rec:begin', o.hide);
  if (!key) toast('Ctrl+Shift+F9 is used by another app, so stop from this window instead');
}
let stopping: Promise<number> | null = null;
export function stopRecording(): Promise<number> {
  if (!live) return Promise.resolve(0);
  return (stopping ??= (async () => {
    const L = live!;
    await Promise.all(
      L.tracks.map(
        (t) =>
          new Promise<void>((r) => {
            if (t.rec.state === 'inactive') return r();
            t.rec.onstop = () => r();
            t.rec.stop();
          }),
      ),
    );
    L.tracks.forEach((t) => t.stream.getTracks().forEach((q) => q.stop()));
    await call('rec:end');
    try {
      const t0 = Math.min(...L.tracks.map((t) => t.at)),
        files: { t: Track; id: string }[] = [];
      for (const t of L.tracks) {
        await t.chain;
        await call('fs:append', t.raw, null);
        let f = t.raw;
        try {
          f = await call('rec:wrap', t.raw, t.out);
        } catch {
          toast(`${t.kind} was kept as recorded: ${t.raw}`, 'error');
        }
        const ids = await importFiles([f]);
        if (ids[0]) files.push({ t, id: ids[0] });
      }
      place(files.map((x) => ({ kind: x.t.kind, id: x.id, off: (x.t.at - t0) / 1000 })));
      return files.length;
    } finally {
      live = null;
      stopping = null;
      onEnd?.();
    }
  })());
}
/** Put each source on its own track. They never start at the same instant, so the early ones are trimmed to match the last. */
export function place(l: { kind: Track['kind']; id: string; off: number }[]) {
  if (!l.length) return;
  const empty = !O.allClips(seq()).length,
    lead = l.find((x) => x.kind === 'Screen') || l.find((x) => x.kind === 'Webcam');
  let at = 0;
  const out: string[] = [];
  editSeq('Add recording', (s, p) => {
    if (empty && lead) {
      const m = p.media[lead.id];
      s.width = m.width - (m.width % 2);
      s.height = m.height - (m.height % 2);
      const f = snapFps(m.fps);
      s.fps = fpsVal(f) > 45 ? { num: 60, den: 1 } : { num: 30, den: 1 };
    }
    at = seqDuration(s);
    const F = fpsVal(s.fps),
      late = Math.max(...l.map((q) => q.off)),
      link = uid(),
      row = { video: 0, audio: 0 };
    for (const x of ['Screen', 'Webcam', 'Microphone'].map((k) => l.find((q) => q.kind === k)).filter(Boolean) as typeof l) {
      const c = O.clipsFromMedia(p, s, p.media[x.id], at, late - x.off);
      const vt = s.tracks.filter((t) => t.kind === 'video' && !t.locked),
        au = s.tracks.filter((t) => t.kind === 'audio' && !t.locked);
      if (c.v) {
        c.v.linkId = link;
        if (x.kind === 'Webcam' && lead!.kind === 'Screen') {
          const q = 0.26,
            m = p.media[x.id],
            k = Math.min(s.width / m.width, s.height / m.height),
            pad = s.height * 0.03;
          c.v.tf.scale = q * 100;
          c.v.tf.radius = 60;
          c.v.tf.x = Math.round(s.width / 2 - (m.width * k * q) / 2 - pad);
          c.v.tf.y = Math.round(s.height / 2 - (m.height * k * q) / 2 - pad);
        }
      }
      if (c.a) c.a.linkId = link;
      out.push(...O.placeClips(s, c, 'top', vt[row.video]?.id, au[row.audio]?.id));
      if (c.v) row.video++;
      if (c.a) row.audio++;
    }
  });
  setSel(out);
  seek(at);
  if (empty) fit();
  toast('Recording added to the timeline', 'ok');
}
export function RecordDialog({ close }: { close: () => void }) {
  const [src, setSrc] = useState<Src[]>([]),
    [dev, setDev] = useState<MediaDeviceInfo[]>([]),
    [win, setWin] = useState(false),
    [err, setErr] = useState(''),
    [st, setSt] = useState<'set' | 'count' | 'rec' | 'end'>('set'),
    [n, setN] = useState(0),
    prev = useRef<HTMLVideoElement>(null);
  const saved = (() => {
    try {
      return JSON.parse(localStorage.getItem('rec') || '{}');
    } catch {
      return {};
    }
  })();
  const [o, set] = useState<RecOpts>({
    screen: '-',
    sound: true,
    cam: '',
    mic: 'default',
    fps: 60,
    hide: true,
    count: 3,
    ...saved,
  });
  const up = (p: Partial<RecOpts>) =>
    set((q) => {
      const z = { ...q, ...p };
      try {
        localStorage.setItem('rec', JSON.stringify({ ...z, screen: z.screen ? '-' : '' }));
      } catch {
        /* private */
      }
      return z;
    });
  const look = async () => {
    let l: Src[] = await call('rec:sources');
    for (let i = 0; i < 4 && !l.length; i++) {
      await new Promise((r) => setTimeout(r, 500));
      l = await call('rec:sources');
    }
    return l;
  };
  useEffect(() => {
    void look().then((l: Src[]) => {
      setSrc(l);
      set((q) => (q.screen === '-' ? { ...q, screen: l.find((s) => s.screen)?.id || l[0]?.id || '' } : q));
    });
    void navigator.mediaDevices.enumerateDevices().then((l) => {
      setDev(l);
      set((q) => ({
        ...q,
        cam: l.some((d) => d.kind === 'videoinput' && d.deviceId === q.cam) ? q.cam : '',
        mic: l.some((d) => d.kind === 'audioinput' && d.deviceId === q.mic)
          ? q.mic
          : l.find((d) => d.kind === 'audioinput')?.deviceId || '',
      }));
    });
    onEnd = close;
    return () => {
      onEnd = null;
    };
  }, []);
  useEffect(() => {
    if (st !== 'set' || !o.cam) return;
    let s: MediaStream | null = null,
      dead = false;
    void navigator.mediaDevices
      .getUserMedia({ video: { deviceId: { exact: o.cam } } })
      .then((x) => {
        if (dead) return x.getTracks().forEach((t) => t.stop());
        s = x;
        if (prev.current) prev.current.srcObject = x;
      })
      .catch(() => 0);
    return () => {
      dead = true;
      s?.getTracks().forEach((t) => t.stop());
    };
  }, [o.cam, st]);
  useEffect(() => {
    if (st !== 'rec') return;
    const i = setInterval(() => setN(live ? (performance.now() - live.t0) / 1000 : 0), 250);
    return () => clearInterval(i);
  }, [st]);
  const go = async () => {
    setErr('');
    setSt('count');
    for (let i = o.count; i > 0; i--) {
      setN(i);
      await new Promise((r) => setTimeout(r, 1000));
    }
    try {
      await startRecording(o);
      setN(0);
      setSt('rec');
    } catch (e: any) {
      setErr(e.message);
      setSt('set');
    }
  };
  const end = () => {
    setSt('end');
    void stopRecording().catch((e) => {
      toast(e.message, 'error');
      close();
    });
  };
  useEffect(() => {
    const f = () => end();
    (window as any).__recStop = f;
    return () => {
      delete (window as any).__recStop;
    };
  }, []);
  const cams = dev.filter((d) => d.kind === 'videoinput'),
    mics = dev.filter((d) => d.kind === 'audioinput' && d.deviceId !== 'communications'),
    list = src.filter((s) => (win ? !s.screen : s.screen));
  if (st !== 'set')
    return (
      <div className="modal">
        <div className="dlg" role="dialog" aria-label="Recording" style={{ width: 340 }}>
          <h2>{st === 'count' ? 'Starting in' : st === 'rec' ? 'Recording' : 'Finishing up'}</h2>
          <p className="recd">
            {st === 'count' ? (
              n
            ) : st === 'rec' ? (
              <>
                <i /> {fmtDur(n)}
              </>
            ) : (
              'Saving files…'
            )}
          </p>
          {st === 'rec' && (
            <>
              <p className="note">Press Ctrl+Shift+F9 anywhere to stop.</p>
              <footer>
                <span className="grow" />
                <button className="btn pri" autoFocus onClick={end}>
                  Stop recording
                </button>
              </footer>
            </>
          )}
        </div>
      </div>
    );
  return (
    <div className="modal" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <form
        className="dlg"
        role="dialog"
        aria-label="Record"
        style={{ width: 640 }}
        onSubmit={(e) => {
          e.preventDefault();
          void go();
        }}
      >
        <h2>Record</h2>
        <div className="dbody">
          <Row l="Screen">
            <Tog
              v={!!o.screen}
              on={(v) => up({ screen: v ? list[0]?.id || src[0]?.id || '' : '' })}
              l="Record a screen, window or game"
            />
          </Row>
          {o.screen && (
            <>
              <div style={{ display: 'flex', justifyContent: 'space-between', margin: '4px 0 8px' }}>
                <div className="seg" style={{ width: 'fit-content' }}>
                  <button type="button" className={win ? '' : 'on'} onClick={() => setWin(false)}>
                    Screens
                  </button>
                  <button type="button" className={win ? 'on' : ''} onClick={() => setWin(true)}>
                    Windows
                  </button>
                </div>
                <button
                  type="button"
                  className="btn xs"
                  title="Look for newly opened windows"
                  onClick={() => void look().then(setSrc)}
                >
                  Refresh
                </button>
              </div>
              <div className="rsrc">
                {list.map((s) => (
                  <button type="button" key={s.id} className={o.screen === s.id ? 'on' : ''} onClick={() => up({ screen: s.id })}>
                    {s.thumb ? (
                      <img src={s.thumb} alt="" />
                    ) : (
                      <span className="ph">
                        <Icon n="image" />
                      </span>
                    )}
                    <span>{s.name}</span>
                  </button>
                ))}
                {!list.length && <p className="note">Nothing to show here</p>}
              </div>
              <Row l="PC sound">
                <Tog v={o.sound} on={(v) => up({ sound: v })} l="Record what you hear" />
              </Row>
              <Row l="Frame rate">
                <Sel
                  v={o.fps}
                  on={(v) => up({ fps: v })}
                  o={[
                    [30, '30 fps'],
                    [60, '60 fps'],
                  ]}
                />
              </Row>
            </>
          )}
          <Row l="Webcam">
            <Sel
              v={o.cam}
              on={(v) => up({ cam: v })}
              o={[['', 'None'], ...cams.map((c, i) => [c.deviceId, c.label || `Camera ${i + 1}`] as [string, string])]}
            />
          </Row>
          {o.cam && <video ref={prev} autoPlay muted className="rcam" />}
          <Row l="Microphone">
            <Sel
              v={o.mic}
              on={(v) => up({ mic: v })}
              o={[['', 'None'], ...mics.map((c, i) => [c.deviceId, c.label || `Microphone ${i + 1}`] as [string, string])]}
            />
          </Row>
          <Row l="This window">
            <Tog v={o.hide} on={(v) => up({ hide: v })} l="Hide Motion Picture Pro while recording" />
          </Row>
          <Row l="Countdown">
            <Sel
              v={o.count}
              on={(v) => up({ count: v })}
              o={[
                [0, 'None'],
                [3, '3 seconds'],
                [5, '5 seconds'],
                [10, '10 seconds'],
              ]}
            />
          </Row>
          <p className="note">
            Each source is saved as its own file and placed on its own track. If a game records as black, set it to borderless
            window mode.
          </p>
          {err && <p className="bad">{err}</p>}
        </div>
        <footer>
          <span className="grow" />
          <button type="button" className="btn" onClick={close}>
            Cancel
          </button>
          <button className="btn pri" disabled={!o.screen && !o.cam && !o.mic}>
            Start recording
          </button>
        </footer>
      </form>
    </div>
  );
}
void proj;
void setUI;
