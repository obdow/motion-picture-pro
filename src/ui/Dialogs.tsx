import { ReactNode, useEffect, useRef, useState } from 'react';
import * as C from '../core/commands';
import * as O from '../core/ops';
import { edit, editSeq, playhead, proj, seq, setUI, toast, ui, usePlay, useStore } from '../core/store';
import { COMMON_FPS, snapFps } from '../core/factory';
import { fmtDur, fpsVal, isAnim, parseTimecode, timecode } from '../core/time';
import { seek } from '../render/engine';
import { call, importFiles, relink } from '../media/library';
import { mediaFacts } from './Library';
import { Row, Sel, Sld, Tog, Seg, Num, Icon } from './kit';
import { stopVoiceover } from './record';
import { size } from './Deliver';
import { loadLut } from './Color';
import { InputTransform } from '../core/types';
import { RecordDialog } from './Recorder';
import { autoReframe, Follow, Pace, sceneScores } from '../core/reframe';
import {
  applyShots,
  beatFrames,
  cutToBeat,
  findSpeakers,
  makeMatte,
  multicamInfo,
  shotCuts,
  switchBySpeaker,
} from '../core/smart';
import { collect, saveTemplate, Template } from '../core/share';
import { capTrack } from '../core/captions';
import { matteAt } from '../render/plan';
import { sourceSpan } from '../core/time';
import { eraseObject, hideFaces, maskName } from '../core/masks';
import { PerfPanel, PerfSettings } from './Perf';
import { NEWS } from './news';
const close = () => setUI({ dialog: null });
function Box({
  t,
  children,
  ok,
  go,
  w = 420,
  cancel = 'Cancel',
  extra,
}: {
  t: string;
  children: ReactNode;
  ok?: string;
  go?: () => void;
  w?: number;
  cancel?: string | null;
  extra?: ReactNode;
}) {
  const r = useRef<HTMLFormElement>(null);
  useEffect(() => {
    const e = r.current!;
    (e.querySelector('input,select,textarea,button.pri') as HTMLElement)?.focus();
    const k = (z: KeyboardEvent) => {
      if (z.key === 'Escape') {
        z.stopPropagation();
        close();
      }
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, []);
  return (
    <div className="modal" onPointerDown={(e) => e.target === e.currentTarget && cancel && close()}>
      <form
        ref={r}
        className="dlg"
        role="dialog"
        aria-label={t}
        style={{ width: w }}
        onSubmit={(e) => {
          e.preventDefault();
          go?.();
        }}
      >
        <h2>{t}</h2>
        <div className="dbody">{children}</div>
        <footer>
          {extra}
          <span className="grow" />
          {cancel && (
            <button type="button" className="btn" onClick={close}>
              {cancel}
            </button>
          )}
          {ok && <button className="btn pri">{ok}</button>}
        </footer>
      </form>
    </div>
  );
}
export function Dialogs() {
  const d = useStore((s) => s.ui.dialog);
  if (!d) return null;
  const M: Record<string, (p: { d: any }) => ReactNode> = {
    welcome: Welcome,
    confirm: Confirm,
    unsaved: Unsaved,
    match: Match,
    rename: Rename,
    sequence: SeqDlg,
    speed: Speed,
    silence: Silence,
    stabilize: Stab,
    attrs: Attrs,
    marker: MarkerDlg,
    goto: Goto,
    relink: Relink,
    interpret: Interpret,
    details: Details,
    recover: Recover,
    shortcuts: Shortcuts,
    prefs: Prefs,
    recording: Rec,
    history: Hist,
    about: About,
    record: () => <RecordDialog close={close} />,
    shots: Shots,
    reframe: Refr,
    switch: SwitchDlg,
    matte: MatteDlg,
    collect: Collect,
    beat: Beat,
    template: Tpl,
    report: Report,
    faces: Faces,
    erase: EraseDlg,
    news: News,
    perf: ({ d }) => <PerfPanel d={d} close={close} />,
  };
  const X = M[d.type];
  return X ? <X key={d.type + (d.data?.id || '')} d={d.data || {}} /> : null;
}
function Confirm({ d }: { d: any }) {
  return (
    <Box
      t={d.title}
      ok={d.ok}
      go={() => {
        close();
        d.go();
      }}
    >
      <p>{d.body}</p>
    </Box>
  );
}
function Unsaved({ d }: { d: any }) {
  return (
    <Box
      t={`Save changes to ${proj().name}?`}
      ok="Save"
      go={async () => {
        if (await C.save()) {
          close();
          d.go();
        }
      }}
      extra={
        <button
          type="button"
          className="btn danger"
          onClick={() => {
            useStore.setState({ dirty: false });
            close();
            d.go();
          }}
        >
          Discard changes
        </button>
      }
    >
      <p>Your edits since the last save will be lost if you discard them.</p>
    </Box>
  );
}
function Match({ d }: { d: any }) {
  const m = d.media,
    s = seq();
  return (
    <Box
      t="Match the sequence to this clip?"
      ok="Match clip"
      go={() => {
        close();
        d.go(true);
      }}
      cancel={null}
      extra={
        <button
          type="button"
          className="btn"
          onClick={() => {
            close();
            d.go(false);
          }}
        >
          Keep sequence settings
        </button>
      }
    >
      <p>
        {m.name} is {m.width} × {m.height} at {+fpsVal(snapFps(m.fps)).toFixed(3)} fps. The sequence is {s.width} × {s.height} at{' '}
        {+fpsVal(s.fps).toFixed(3)} fps.
      </p>
    </Box>
  );
}
function Rename({ d }: { d: any }) {
  const [v, set] = useState(d.value);
  return (
    <Box
      t={d.title}
      ok="Save"
      go={() => {
        if (!v.trim()) return;
        close();
        d.go(v.trim());
      }}
    >
      <input className="inp" value={v} onFocus={(e) => e.target.select()} onChange={(e) => set(e.target.value)} />
    </Box>
  );
}
const setSil = (r: [number, number][] | null) => (window as any).__silence?.(r);
function Shots({ d }: { d: any }) {
  const [sc, set] = useState<[number, number][] | null>(null),
    [err, se] = useState(''),
    [sens, ss] = useState(60),
    [mn, sm] = useState(0.4),
    s = seq(),
    c = O.find(s, d.id)?.clip,
    F = fpsVal(s.fps);
  useEffect(() => {
    let on = true;
    if (c)
      sceneScores(proj().media[c.mediaId!])
        .then((r) => on && set(r))
        .catch((e) => on && se(e.message));
    return () => {
      on = false;
      setSil(null);
    };
  }, [d.id]);
  const cuts = sc && c ? shotCuts(c, sc, 34 * Math.pow(0.12, sens / 100), mn, F) : [];
  useEffect(() => {
    setSil(cuts.map((f) => [f, f + Math.max(1, 2 / ui().zoom)] as [number, number]));
  }, [cuts.join()]);
  if (!c) return null;
  const go = (how: 'split' | 'markers') => {
    close();
    applyShots(d.id, cuts, how);
  };
  return (
    <div className="float">
      <Box
        t="Find shots"
        ok={cuts.length ? `Split into ${cuts.length + 1} shots` : undefined}
        go={() => go('split')}
        extra={
          <button type="button" className="btn" disabled={!cuts.length} onClick={() => go('markers')}>
            Add markers instead
          </button>
        }
      >
        <Sld l="Sensitivity" v={sens} on={ss} min={0} max={100} def={60} />
        <Sld l="Shortest shot" v={mn} on={sm} min={0.1} max={5} step={0.1} def={0.4} unit="s" />
        <p className={err ? 'bad' : ''}>
          {err ||
            (!sc
              ? 'Watching the clip for cuts…'
              : cuts.length
                ? `${cuts.length} cut${cuts.length > 1 ? 's' : ''}, shown in red on the timeline`
                : 'No cuts found. Raise the sensitivity to look for softer changes.')}
        </p>
      </Box>
    </div>
  );
}
const ASP: [string, string, number, number][] = [
  ['9x16', 'Vertical 9:16', 1080, 1920],
  ['1x1', 'Square 1:1', 1080, 1080],
  ['4x5', 'Portrait 4:5', 1080, 1350],
  ['16x9', 'Landscape 16:9', 1920, 1080],
];
function Refr({ d }: { d: any }) {
  const [a, sa] = useState('9x16'),
    [f, sf] = useState<Follow>('auto'),
    [p, sp] = useState<Pace>('normal');
  const one = !!d.id;
  return (
    <Box
      t={one ? 'Follow the subject' : 'Auto reframe'}
      ok={one ? 'Follow' : 'Create reframed copy'}
      go={() => {
        close();
        const q = ASP.find((z) => z[0] === a)!;
        void autoReframe({ w: q[2], h: q[3], tag: q[0], follow: f, pace: p, only: one ? [d.id] : undefined });
      }}
    >
      {!one && (
        <Row l="Shape">
          <Sel v={a} on={sa} o={ASP.map((q) => [q[0], q[1]])} />
        </Row>
      )}
      <Row l="Follow">
        <Sel
          v={f}
          on={sf}
          o={[
            ['auto', 'Faces, or movement if there are none'],
            ['faces', 'Faces only'],
            ['action', 'Movement only'],
          ]}
        />
      </Row>
      <Row l="Camera">
        <Seg
          v={p}
          on={sp}
          o={[
            ['calm', 'Calm'],
            ['normal', 'Normal'],
            ['quick', 'Quick'],
          ]}
        />
      </Row>
      <p className="note">
        {one ? 'This clip is scaled to fill the frame and its position is animated.' : 'Your original sequence is not changed.'}{' '}
        The result is ordinary keyframes, so you can adjust any of it afterwards.
      </p>
    </Box>
  );
}
function Faces({ d }: { d: any }) {
  const [h, sh] = useState<'blur' | 'mosaic' | 'none'>('blur');
  return (
    <Box
      t="Find faces"
      ok="Find faces"
      go={() => {
        close();
        void hideFaces(d.id, h);
      }}
    >
      <Row l="Then">
        <Seg
          v={h}
          on={sh}
          o={[
            ['blur', 'Blur them'],
            ['mosaic', 'Pixelate them'],
            ['none', 'Only make masks'],
          ]}
        />
      </Row>
      <p className="note">
        Finds each face, follows it, and makes a mask you can adjust. Faces that are turned away, very small or covered can be
        missed. If someone must not be recognized, check every moment yourself before you share the video.
      </p>
    </Box>
  );
}
function EraseDlg({ d }: { d: any }) {
  const c = O.find(seq(), d.id)?.clip,
    l = c?.masks.filter((m) => m.type !== 'color' && m.type !== 'luma') || [],
    [on, so] = useState<string[]>([d.mask]),
    [q, sq] = useState<'fast' | 'best'>('fast'),
    [g, sg] = useState(14);
  if (!c) return null;
  const sec = sourceSpan(c, fpsVal(seq().fps));
  return (
    <Box
      t="Erase object"
      ok="Erase"
      go={() => {
        if (!on.length) return;
        close();
        void eraseObject(d.id, on, q, g);
      }}
    >
      {l.length > 1 && (
        <Row l="Erase">
          <div>
            {l.map((m) => (
              <div key={m.id}>
                <Tog v={on.includes(m.id)} on={(v) => so(v ? [...on, m.id] : on.filter((x) => x !== m.id))} l={maskName(c, m)} />
              </div>
            ))}
          </div>
        </Row>
      )}
      <Row l="Quality">
        <Seg
          v={q}
          on={sq}
          o={[
            ['fast', 'Fast'],
            ['best', 'Best'],
          ]}
        />
      </Row>
      <Sld l="Extra edge" v={g} on={sg} min={2} max={60} def={14} />
      <p className="note">
        Fills {sec.toFixed(1)} seconds with the real background from other moments in the clip. What the camera never saw is
        painted in.
      </p>
      <p className="note">
        Works best when the camera is steady and the object moves. Select its shadow and anything it carries too, each with its
        own mask, or they stay behind. Your original file is never changed.
      </p>
    </Box>
  );
}
/** Shown once after each update. */
function News({ d }: { d: any }) {
  const [v, sv] = useState(d.version || ''),
    done = () => {
      if (d.version) void call('settings:set', { seen: d.version });
      close();
      d.next?.();
    };
  useEffect(() => {
    if (!v) void call('sys:info').then((i) => sv(i.version));
  }, []);
  const n = NEWS[0];
  return (
    <div className="modal">
      <div className="dlg news" role="dialog" aria-label="What's new">
        <div className="nh">
          <img src="./icon.svg" width={44} height={44} alt="" />
          <div>
            <h2>What's new in version {n.v}</h2>
            <p>Motion Picture Pro {v}</p>
          </div>
        </div>
        <div className="nb">
          {n.items.map((i) => (
            <div key={i.t}>
              <b>{i.t}</b>
              <p>{i.d}</p>
            </div>
          ))}
        </div>
        <footer>
          <button type="button" className="btn" onClick={() => void call('help:open', 'whats-new')}>
            Everything that changed
          </button>
          <span className="grow" />
          <button
            type="button"
            className="btn pri"
            autoFocus
            onClick={done}
            onKeyDown={(e) => {
              if (e.key === 'Escape') done();
            }}
          >
            Start editing
          </button>
        </footer>
      </div>
    </div>
  );
}
function MatteDlg({ d }: { d: any }) {
  const c = O.find(seq(), d.id)?.clip,
    [q, sq] = useState<'fast' | 'fine'>('fast');
  if (!c) return null;
  const sec = sourceSpan(c, fpsVal(seq().fps));
  return (
    <Box
      t="Remove background"
      ok="Remove background"
      go={() => {
        close();
        void makeMatte(d.id, q);
      }}
    >
      <Row l="Quality">
        <Seg
          v={q}
          on={sq}
          o={[
            ['fast', 'Faster'],
            ['fine', 'Finer edges'],
          ]}
        />
      </Row>
      <p className="note">
        Finds the person in {sec.toFixed(1)} seconds of video and cuts them out, without a green screen. It works best on people
        from the waist up. This runs in the background and can take several times longer than the clip
        {sec > 60 ? '. Trimming the clip first saves a lot of time.' : '.'}
      </p>
    </Box>
  );
}
function SwitchDlg() {
  const x = multicamInfo(),
    md = useStore((s) => s.project.media),
    jobs = useStore((s) => s.jobs.filter((j) => j.kind === 'asr').length),
    [ref, sr] = useState(x?.c.angle ?? 0),
    [mn, sm] = useState(1.5),
    [map, set] = useState<Record<number, number>>({});
  if (!x)
    return (
      <Box t="Switch angles by speaker" cancel="Close">
        <p>Move the playhead over a multicam clip first.</p>
      </Box>
    );
  const a = x.audio[ref],
    m = a ? md[a.mediaId!] : null,
    sp = m?.speakers,
    g = (i: number) => map[i] ?? (i < x.angles.length ? i : 0);
  return (
    <Box
      t="Switch angles by speaker"
      ok={sp?.names.length ? 'Cut the angles' : undefined}
      go={() => {
        close();
        switchBySpeaker(Object.fromEntries(sp!.names.map((_, i) => [i, g(i)])), ref, mn);
      }}
    >
      <Row l="Listen to">
        <Sel v={ref} on={sr} o={x.angles.map((n, i) => [i, n])} />
      </Row>
      {!sp ? (
        <div className="btns">
          <button type="button" className="btn pri" disabled={!!jobs || !m} onClick={() => void findSpeakers([m!.id])}>
            {jobs ? 'Listening…' : 'Find speakers'}
          </button>
        </div>
      ) : (
        <>
          {sp.names.map((n, i) => (
            <Row key={i} l={n}>
              <Sel v={g(i)} on={(v) => set({ ...map, [i]: v })} o={x.angles.map((q, k) => [k, `Show ${q}`])} />
            </Row>
          ))}
          <Sld l="Shortest shot" v={mn} on={sm} min={0.5} max={8} step={0.1} def={1.5} unit="s" />
          <p className="note">Replaces the angle choices in this clip. You can still change any cut by hand.</p>
        </>
      )}
    </Box>
  );
}
function Collect() {
  const [u, su] = useState(true);
  return (
    <Box
      t="Collect project files"
      ok="Choose folder…"
      go={() => {
        close();
        void collect(u);
      }}
    >
      <p>
        Copies this project and its footage into one folder, for backup or to move to another computer. Your originals stay where
        they are.
      </p>
      <Row l="Include">
        <Sel
          v={u ? 'u' : 'a'}
          on={(v) => su(v === 'u')}
          o={[
            ['u', 'Media used in sequences'],
            ['a', 'Everything imported'],
          ]}
        />
      </Row>
    </Box>
  );
}
function Beat() {
  const n = ui().sel.filter((i) => O.find(seq(), i)?.track.kind === 'video').length,
    [e, se] = useState(4),
    b = beatFrames(seq()).length;
  return (
    <Box
      t="Cut to the beat"
      ok={b ? `Arrange ${n} clips` : undefined}
      go={() => {
        close();
        cutToBeat(e);
      }}
    >
      {b ? (
        <>
          <Row l="Cut every">
            <Seg
              v={String(e)}
              on={(v) => se(+v)}
              o={[
                ['1', 'Beat'],
                ['2', '2 beats'],
                ['4', '4 beats'],
                ['8', '8 beats'],
              ]}
            />
          </Row>
          <p className="note">Trims the selected clips and places them end to end so each cut lands on the music.</p>
        </>
      ) : (
        <p>Find the beat first: right-click the music clip on the timeline and choose Find the beat.</p>
      )}
    </Box>
  );
}
function Tpl() {
  const has = !!capTrack(seq())?.caption,
    [k, sk] = useState<Template['kind']>('clips'),
    [n, sn] = useState('My template');
  return (
    <Box
      t="Save as template"
      ok="Save"
      go={() => {
        if (!n.trim()) return;
        close();
        void saveTemplate(n.trim(), k);
      }}
    >
      <Row l="Name">
        <input className="inp" value={n} onFocus={(e) => e.target.select()} onChange={(e) => sn(e.target.value)} />
      </Row>
      <Row l="Save">
        <Sel
          v={k}
          on={sk}
          o={[
            ['clips', 'The selected clips, with their timing'],
            ['effects', 'Only the effects, color and audio settings'],
            ...(has ? [['captions', 'The caption style'] as [Template['kind'], string]] : []),
          ]}
        />
      </Row>
      <p className="note">
        Templates are available in every project on this computer. Clips made from footage still need the original files.
      </p>
    </Box>
  );
}
function Report({ d }: { d: any }) {
  return (
    <Box
      t={d.title}
      cancel="Close"
      w={480}
      extra={
        d.show && (
          <button type="button" className="btn" onClick={() => void call('fs:show', d.show)}>
            Show in folder
          </button>
        )
      }
    >
      {d.lines.map((l: string, i: number) => (
        <p key={i}>{l}</p>
      ))}
      {d.skip?.length > 0 && (
        <>
          <p className="note" style={{ marginBottom: 0 }}>
            {d.skipTitle}:
          </p>
          <ul className="skip">
            {d.skip.map((l: string, i: number) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
        </>
      )}
    </Box>
  );
}
void matteAt;
const SZ: [string, number, number][] = [
  ['1080p landscape', 1920, 1080],
  ['4K landscape', 3840, 2160],
  ['1440p landscape', 2560, 1440],
  ['720p landscape', 1280, 720],
  ['Vertical 9:16', 1080, 1920],
  ['Vertical 4K', 2160, 3840],
  ['Square', 1080, 1080],
  ['Portrait 4:5', 1080, 1350],
  ['Cinema 2.39:1', 1920, 804],
  ['Cinema 4K DCI', 4096, 2160],
];
function SeqDlg({ d }: { d: any }) {
  const o = d.id ? proj().sequences[d.id] : null,
    [n, sn] = useState(o?.name || `Sequence ${proj().seqOrder.length + 1}`),
    [w, sw] = useState(o?.width || 1920),
    [h, sh] = useState(o?.height || 1080),
    [f, sf] = useState(o ? `${o.fps.num}/${o.fps.den}` : '30/1'),
    [bg, sbg] = useState(o?.bg || '#000000'),
    [hdr, shdr] = useState(!!o?.hdr);
  return (
    <Box
      t={o ? 'Sequence settings' : 'New sequence'}
      ok={o ? 'Save' : 'Create sequence'}
      go={() => {
        const fps = { num: +f.split('/')[0], den: +f.split('/')[1] },
          W = Math.max(16, Math.round(w / 2) * 2),
          H = Math.max(16, Math.round(h / 2) * 2);
        close();
        if (!o) return C.newSeq({ name: n, width: W, height: H, fps });
        edit('Sequence settings', (p) => {
          const s = p.sequences[o.id],
            r = fpsVal(fps) / fpsVal(s.fps);
          Object.assign(s, { name: n, width: W, height: H, fps, bg, hdr });
          if (Math.abs(r - 1) > 1e-6) {
            for (const t of s.tracks) {
              let e = 0;
              for (const c of t.clips) {
                const a = Math.max(e, Math.round(c.start * r)),
                  b = Math.max(a + 1, Math.round((c.start + c.dur) * r));
                O.scaleKeys(c, r);
                if (isAnim(c.speed)) c.speed = { k: c.speed.k.map((k) => ({ ...k, t: Math.round(k.t * r) })) };
                c.start = a;
                c.dur = b - a;
                c.audio.fadeIn = Math.round(c.audio.fadeIn * r);
                c.audio.fadeOut = Math.round(c.audio.fadeOut * r);
                e = b;
              }
              for (const x of t.transitions) x.dur = Math.max(2, Math.round(x.dur * r));
            }
            for (const m of s.markers) m.t = Math.round(m.t * r);
            if (s.markIn != null) s.markIn = Math.round(s.markIn * r);
            if (s.markOut != null) s.markOut = Math.round(s.markOut * r);
            O.tidy(s);
          }
          for (const m of Object.values(p.media))
            if (m.sequenceId === s.id) {
              m.name = n;
              m.width = W;
              m.height = H;
              m.fps = fps;
            }
        });
      }}
    >
      <Row l="Name">
        <input className="inp" value={n} onChange={(e) => sn(e.target.value)} />
      </Row>
      <Row l="Preset">
        <Sel
          v={SZ.find((z) => z[1] === w && z[2] === h)?.[0] || ''}
          on={(v) => {
            const z = SZ.find((q) => q[0] === v);
            if (z) {
              sw(z[1]);
              sh(z[2]);
            }
          }}
          o={[['', 'Custom'], ...SZ.map((z) => [z[0], z[0]] as [string, string])]}
        />
      </Row>
      <Row l="Size">
        <input className="inp n" type="number" value={w} onChange={(e) => sw(+e.target.value)} /> ×{' '}
        <input className="inp n" type="number" value={h} onChange={(e) => sh(+e.target.value)} />
      </Row>
      <Row l="Frame rate">
        <Sel v={f} on={sf} o={COMMON_FPS.map((x) => [`${x.fps.num}/${x.fps.den}`, x.label + ' fps'])} />
      </Row>
      {o && (
        <Row l="Background">
          <input type="color" value={bg} onChange={(e) => sbg(e.target.value)} />
        </Row>
      )}
      {o && (
        <>
          <Row l="Color">
            <Seg
              v={hdr ? 'h' : 's'}
              on={(v) => shdr(v === 'h')}
              o={[
                ['s', 'Standard'],
                ['h', 'HDR'],
              ]}
            />
          </Row>
          {hdr && (
            <p className="note">
              Keeps bright highlights from HDR and log footage for HDR export. The preview shows a standard-range version. Grades
              and LUTs made for standard color will look different.
            </p>
          )}
        </>
      )}
    </Box>
  );
}
function Speed() {
  const c = C.selClips()[0],
    [v, set] = useState(c && !isAnim(c.speed) ? (c.speed as number) * 100 : 100),
    [r, sr] = useState(true);
  return (
    <Box
      t="Clip speed"
      ok="Change speed"
      go={() => {
        close();
        editSeq('Change speed', (s, p) => {
          for (const id of ui().sel) {
            const q = O.find(s, id)?.clip;
            if (!q) continue;
            if (isAnim(q.speed)) q.speed = 1;
            O.setSpeed(p, s, id, v / 100, r);
          }
        });
      }}
    >
      <Sld l="Speed" v={v} on={set} min={10} max={800} def={100} unit="%" log />
      {c && (
        <p className="note">
          New length: {timecode(Math.round((c.dur * (isAnim(c.speed) ? 1 : (c.speed as number)) * 100) / v), seq().fps)}
        </p>
      )}
      <Row l="Later clips">
        <Tog v={r} on={sr} l="Move to make room" />
      </Row>
    </Box>
  );
}
function Silence({ d }: { d: any }) {
  const [th, st] = useState(-40),
    [mn, sm] = useState(0.5),
    [pad, sp] = useState(0.12),
    [auto, sa] = useState(true),
    [r, sr] = useState<[number, number][]>([]),
    [err, se] = useState(''),
    [scan, ss] = useState(true);
  const F = fpsVal(seq().fps);
  useEffect(() => {
    let on = true;
    ss(true);
    const t = setTimeout(
      () =>
        C.findSilence(d.id, { threshold: th, min: mn, pad, auto })
          .then((x) => {
            if (!on) return;
            sr(x.ranges);
            if (auto && x.threshold !== th) st(x.threshold);
            (window as any).__silence?.(x.ranges);
            se('');
            ss(false);
          })
          .catch((e) => {
            if (on) {
              se(e.message);
              ss(false);
            }
          }),
      60,
    );
    return () => {
      on = false;
      clearTimeout(t);
    };
  }, [th, mn, pad, auto, d.id]);
  useEffect(() => () => (window as any).__silence?.(null), []);
  const tot = r.reduce((a, [x, y]) => a + y - x, 0) / F;
  return (
    <div className="float">
      <Box
        t="Remove silence"
        ok={r.length ? `Cut ${r.length} pauses` : undefined}
        go={() => {
          const n = r.length;
          close();
          C.removeRanges('Remove silence', r);
          toast(`Removed ${n} pauses, ${tot.toFixed(1)} seconds`, 'ok');
        }}
      >
        <Row l="Level">
          <Tog v={auto} on={sa} l="Find it automatically" />
        </Row>
        <Sld
          l="Quieter than"
          v={th}
          on={(v) => {
            sa(false);
            st(v);
          }}
          min={-70}
          max={-10}
          unit="dB"
        />
        <Sld l="Longer than" v={mn} on={sm} min={0.1} max={3} step={0.05} def={0.5} unit="s" />
        <Sld l="Keep around speech" v={pad} on={sp} min={0} max={0.6} step={0.01} def={0.12} unit="s" />
        <p className={err ? 'bad' : ''}>
          {err ||
            (scan
              ? 'Listening to the clip…'
              : r.length
                ? `${r.length} pauses shown in red on the timeline, ${tot.toFixed(1)} seconds in all. All unlocked tracks are cut together.`
                : 'No pauses match these settings')}
        </p>
      </Box>
    </div>
  );
}
function Stab({ d }: { d: any }) {
  const [s, set] = useState(18),
    [z, sz] = useState(true);
  return (
    <Box
      t="Stabilize clip"
      ok="Stabilize"
      go={() => {
        close();
        void C.stabilize(d.id, s, z);
      }}
    >
      <Sld l="Smoothness" v={s} on={set} min={3} max={60} def={18} />
      <Row l="Edges">
        <Tog v={z} on={sz} l="Zoom in slightly to hide black edges" />
      </Row>
      <p className="note">Runs in the background and replaces this clip when it finishes. Your original file is not changed.</p>
    </Box>
  );
}
function Attrs() {
  const [w, set] = useState<Record<string, boolean>>({
    motion: true,
    opacity: true,
    effects: true,
    grade: true,
    masks: true,
    audio: true,
  });
  return (
    <Box
      t="Paste attributes"
      ok="Paste"
      go={() => {
        close();
        C.pasteAttrs(w);
      }}
    >
      {[
        ['motion', 'Position, scale and rotation'],
        ['opacity', 'Opacity and blend mode'],
        ['effects', 'Effects'],
        ['grade', 'Color grade'],
        ['masks', 'Masks'],
        ['audio', 'Volume and audio effects'],
      ].map(([k, l]) => (
        <div key={k} className="ck">
          <Tog v={w[k]} on={(v) => set({ ...w, [k]: v })} l={l} />
        </div>
      ))}
    </Box>
  );
}
function MarkerDlg({ d }: { d: any }) {
  const m = seq().markers.find((x) => x.id === d.id),
    [n, sn] = useState(m?.name || ''),
    [c, sc] = useState(m?.color || '#f2c744');
  if (!m) return null;
  return (
    <Box
      t="Marker"
      ok="Save"
      go={() => {
        close();
        editSeq('Edit marker', (s) => {
          const x = s.markers.find((q) => q.id === d.id);
          if (x) {
            x.name = n;
            x.color = c;
          }
        });
      }}
      extra={
        <button
          type="button"
          className="btn danger"
          onClick={() => {
            close();
            editSeq('Delete marker', (s) => {
              s.markers = s.markers.filter((q) => q.id !== d.id);
            });
          }}
        >
          Delete marker
        </button>
      }
    >
      <Row l="Name">
        <input className="inp" value={n} placeholder="Chapter or note" onChange={(e) => sn(e.target.value)} />
      </Row>
      <Row l="Color">
        <Seg
          v={c}
          on={sc}
          o={[
            ['#f2c744', 'Yellow'],
            ['#d6483c', 'Red'],
            ['#57a567', 'Green'],
            ['#5a8fd6', 'Blue'],
            ['#a06cc0', 'Purple'],
          ]}
        />
      </Row>
    </Box>
  );
}
function Goto() {
  const [v, set] = useState(timecode(playhead(), seq().fps));
  return (
    <Box
      t="Go to timecode"
      ok="Go"
      go={() => {
        const f = parseTimecode(v, seq().fps, playhead());
        close();
        if (f != null) seek(f);
      }}
    >
      <input className="inp" value={v} onFocus={(e) => e.target.select()} onChange={(e) => set(e.target.value)} />
      <p className="note">Type 1:10:00, or +24 to move ahead 24 frames.</p>
    </Box>
  );
}
function Relink() {
  const st = useStore((s) => s.status),
    md = useStore((s) => s.project.media),
    miss = Object.values(md).filter((m) => st[m.id]?.offline),
    [busy, sb] = useState(false);
  useEffect(() => {
    if (!miss.length) close();
  }, [miss.length]);
  const search = async () => {
    const r = await call('dlg:open', { title: 'Choose a folder to search', properties: ['openDirectory'] });
    if (!r[0]) return;
    sb(true);
    const names = miss.map((m) => m.path.split(/[\\/]/).pop()!),
      f = await call('fs:find', r[0], names);
    let n = 0;
    for (const m of miss) {
      const p = f[m.path.split(/[\\/]/).pop()!.toLowerCase()];
      if (p)
        try {
          await relink(m.id, p);
          n++;
        } catch {
          /* unreadable */
        }
    }
    sb(false);
    toast(n ? `Found ${n} of ${miss.length} files` : 'None of the missing files are in that folder', n ? 'ok' : 'error');
  };
  return (
    <Box
      w={560}
      t={`${miss.length} file${miss.length === 1 ? ' is' : 's are'} missing`}
      ok={busy ? 'Searching…' : 'Search a folder…'}
      go={search}
      cancel="Continue without them"
    >
      <p>They may have been moved or renamed. Choose a folder and every match in it is relinked.</p>
      <div className="rl">
        {miss.map((m) => (
          <div key={m.id}>
            <span title={m.path}>
              {m.name}
              <em>{m.path}</em>
            </span>
            <button
              type="button"
              className="btn xs"
              onClick={async () => {
                const r = await call('dlg:open', { title: `Find ${m.name}`, properties: ['openFile'] });
                if (r[0]) await relink(m.id, r[0]).catch((e) => toast(e.message, 'error'));
              }}
            >
              Locate…
            </button>
          </div>
        ))}
      </div>
    </Box>
  );
}
const XF: [InputTransform, string][] = [
  ['auto', 'Automatic'],
  ['none', 'None'],
  ['hlg', 'HLG (HDR)'],
  ['pq', 'PQ / HDR10'],
  ['slog3', 'Sony S-Log3, S-Gamut3.Cine'],
  ['vlog', 'Panasonic V-Log'],
  ['clog3', 'Canon Log 3'],
  ['logc3', 'ARRI LogC3'],
  ['applelog', 'Apple Log'],
  ['dlog', 'DJI D-Log'],
  ['flog', 'Fujifilm F-Log'],
];
function Interpret({ d }: { d: any }) {
  const m = useStore((s) => s.project.media[d.ids[0]]),
    luts = useStore((s) => s.project.luts),
    [x, sx] = useState(m.inputTransform),
    [l, sl] = useState(m.inputLut || ''),
    [f, sf] = useState('');
  return (
    <Box
      t="Interpret footage"
      ok="Apply"
      go={() => {
        close();
        edit('Interpret footage', (p) => {
          for (const i of d.ids) {
            const q = p.media[i];
            q.inputTransform = x;
            if (l) q.inputLut = l;
            else delete q.inputLut;
          }
        });
        if (f) {
          const [a, b] = f.split('/').map(Number);
          void Promise.all(
            d.ids.map(async (i: string) => {
              const q = proj().media[i],
                r = a / b / fpsVal(q.fps);
              editSeq('Change clip speed to match frame rate', (s, p) => {
                for (const c of O.allClips(s))
                  if (c.mediaId === i && !isAnim(c.speed)) O.setSpeed(p, s, c.id, (c.speed as number) * r, true);
              });
            }),
          );
        }
      }}
    >
      <Row l="Camera color">
        <Sel v={x} on={sx} o={XF} />
      </Row>
      <Row l="Input LUT">
        <Sel
          v={l}
          on={async (v) => {
            if (v === '+') {
              const id = await loadLut();
              if (id) sl(id);
            } else sl(v);
          }}
          o={[['', 'None'], ...Object.values(luts).map((q) => [q.id, q.name] as [string, string]), ['+', 'Load .cube file…']]}
        />
      </Row>
      {m.kind === 'video' && (
        <Row l="Play back at">
          <Sel
            v={f}
            on={sf}
            o={[
              ['', `Recorded rate (${+fpsVal(m.fps).toFixed(2)})`],
              ...COMMON_FPS.filter((q) => fpsVal(q.fps) < fpsVal(m.fps) - 1).map(
                (q) => [`${q.fps.num}/${q.fps.den}`, `${q.label} fps (slow motion)`] as [string, string],
              ),
            ]}
          />
        </Row>
      )}
      <p className="note">
        Camera color converts log or HDR footage to a normal picture before your grade. Automatic handles iPhone and other tagged
        HDR clips.
      </p>
    </Box>
  );
}
function Details({ d }: { d: any }) {
  const m = useStore((s) => s.project.media[d.id]);
  return m ? (
    <Box t={m.name} cancel="Close" w={520}>
      <dl>
        {mediaFacts(m).map(([a, b]) => (
          <div key={a}>
            <dt>{a}</dt>
            <dd>{b}</dd>
          </div>
        ))}
        <div>
          <dt>Size</dt>
          <dd>{m.size ? size(m.size) : ''}</dd>
        </div>
      </dl>
    </Box>
  ) : null;
}
function Recover({ d }: { d: any }) {
  return (
    <Box
      t="Recover your last session?"
      ok="Recover"
      go={async () => {
        close();
        await C.openFile(d.f, true);
        await call('auto:clear');
        toast('Recovered. Save the project to keep it.', 'ok');
      }}
      cancel={null}
      extra={
        <button
          type="button"
          className="btn"
          onClick={() => {
            void call('auto:clear');
            setUI({ dialog: { type: 'welcome' } });
          }}
        >
          Start fresh
        </button>
      }
    >
      <p>
        Motion Picture Pro closed unexpectedly. An autosave of {d.name} from {new Date(d.at).toLocaleString()} is available.
      </p>
    </Box>
  );
}
function Rec({ d }: { d: any }) {
  const [, t] = useState(0);
  useEffect(() => {
    const i = setInterval(() => t((x) => x + 1), 250);
    return () => clearInterval(i);
  }, []);
  return (
    <div className="float">
      <Box t="Recording voice-over" ok="Stop and add" go={stopVoiceover} cancel={null}>
        <p className="recd">
          <i /> {fmtDur((performance.now() - d.t) / 1000)}
        </p>
      </Box>
    </div>
  );
}
function Hist() {
  const past = useStore((s) => s.past),
    fut = useStore((s) => s.future);
  return (
    <Box t="History" cancel="Close">
      <div className="hist">
        <button
          type="button"
          onClick={() => {
            while (useStore.getState().past.length) C.COMMANDS.find((c) => c.id === 'undo')!.run();
          }}
        >
          Opened
        </button>
        {past.map((e, i) => (
          <button
            type="button"
            key={i}
            className={i === past.length - 1 ? 'on' : ''}
            onClick={() => {
              const u = C.COMMANDS.find((c) => c.id === 'undo')!;
              while (useStore.getState().past.length > i + 1) u.run();
            }}
          >
            {e.label}
          </button>
        ))}
        {fut.map((e, i) => (
          <button
            type="button"
            key={'f' + i}
            className="fut"
            onClick={() => {
              const r = C.COMMANDS.find((c) => c.id === 'redo')!;
              for (let k = 0; k <= i; k++) r.run();
            }}
          >
            {e.label}
          </button>
        ))}
      </div>
    </Box>
  );
}
function Shortcuts() {
  const [q, sq] = useState(''),
    [cap, sc] = useState<string | null>(null),
    [, t] = useState(0);
  useEffect(() => {
    if (!cap) return;
    const k = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') return sc(null);
      const c = C.combo(e);
      if (!c) return;
      const cu: Record<string, string[]> = {};
      for (const x of C.COMMANDS) {
        let l = C.bindings[x.id];
        if (x.id === cap) l = [c];
        else if (l.includes(c)) l = l.filter((y) => y !== c);
        if (l.join() !== x.keys.join()) cu[x.id] = l;
      }
      C.bind(cu);
      void call('settings:set', { keys: cu });
      sc(null);
      t((x) => x + 1);
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, [cap]);
  const gs = [...new Set(C.COMMANDS.map((c) => c.group))];
  return (
    <Box
      t="Keyboard shortcuts"
      w={620}
      cancel="Close"
      extra={
        <button
          type="button"
          className="btn"
          onClick={() => {
            C.bind();
            void call('settings:set', { keys: {} });
            t((x) => x + 1);
          }}
        >
          Restore defaults
        </button>
      }
    >
      <input className="inp" placeholder="Search commands" value={q} onChange={(e) => sq(e.target.value)} />
      <div className="keys">
        {gs.map((g) => {
          const l = C.COMMANDS.filter((c) => c.group === g && c.label.toLowerCase().includes(q.toLowerCase()));
          return l.length ? (
            <div key={g}>
              <h4>{g}</h4>
              {l.map((c) => (
                <div key={c.id} className="kr">
                  <span>{c.label}</span>
                  <button
                    type="button"
                    className={cap === c.id ? 'on' : ''}
                    title="Click, then press the new keys"
                    onClick={() => sc(c.id)}
                  >
                    {cap === c.id ? 'Press keys…' : C.bindings[c.id].join('  or  ') || 'None'}
                  </button>
                </div>
              ))}
            </div>
          ) : null;
        })}
      </div>
    </Box>
  );
}
function Prefs() {
  const [i, si] = useState<any>(null),
    [en, se] = useState<Record<string, boolean>>({}),
    u = useStore((s) => s.ui),
    ld = () => call('cache:info').then(si);
  useEffect(() => {
    void ld();
    void call('sys:encoders').then(se);
  }, []);
  const hw = Object.keys(en).filter((k) => en[k] && /(nvenc|amf|qsv)$/.test(k));
  return (
    <Box t="Preferences" cancel="Close" w={520}>
      <Row l="Proxies">
        <Tog
          v={u.useProxies}
          on={(v) => {
            setUI({ useProxies: v });
            void call('settings:set', { useProxies: v });
          }}
          l="Play smooth stand-ins for heavy clips"
        />
      </Row>
      <Row l="Media cache">
        <span className="path">{i ? `${size(i.bytes)} in ${i.dir}` : ''}</span>
      </Row>
      <div className="btns">
        <button
          type="button"
          className="btn"
          onClick={async () => {
            const r = await call('cache:set');
            if (r) {
              toast('Cache folder changed. Clips are prepared again the next time a project opens.', 'ok');
              void ld();
            }
          }}
        >
          Move cache…
        </button>
        <button
          type="button"
          className="btn"
          onClick={async () => {
            await call('cache:clear');
            void ld();
            toast('Cache cleared. Reopen the project to rebuild sound and proxies.', 'ok');
          }}
        >
          Clear cache
        </button>
      </div>
      <h4>Performance</h4>
      <PerfSettings />
      <Row l="Fast export">
        <span>
          {hw.length
            ? hw.map((h) => h.replace('_', ' ').toUpperCase()).join(', ')
            : 'No hardware encoder found; exports use the processor'}
        </span>
      </Row>
    </Box>
  );
}
function About() {
  const [i, s] = useState<any>(null);
  useEffect(() => {
    void call('sys:info').then(s);
  }, []);
  return (
    <Box t="Motion Picture Pro" cancel="Close">
      <p>Version {i?.version}. A free, open source video editor, licensed under GPL 3.0.</p>
      <p className="note">
        Built with Electron, FFmpeg, Mediabunny, sherpa-onnx and React. Speech recognition uses NVIDIA Parakeet and OpenAI Whisper
        models. See THIRD-PARTY.md for licenses.
      </p>
    </Box>
  );
}
export function Welcome() {
  const [rec, sr] = useState<string[]>([]);
  useEffect(() => {
    void call('settings:get').then(async (g) => {
      const l: string[] = g.recent || [],
        ok: boolean[] = l.length ? await call('fs:exists', l) : [];
      sr(l.filter((_, i) => ok[i]).slice(0, 7));
    });
  }, []);
  const mk = (w: number, h: number, f: any) => {
    edit('Set up sequence', (p) => {
      const s = p.sequences[p.active];
      s.width = w;
      s.height = h;
      s.fps = f;
    });
    useStore.setState({ dirty: false, past: [] });
    close();
  };
  const F30 = { num: 30, den: 1 },
    F60 = { num: 60, den: 1 },
    F24 = { num: 24000, den: 1001 };
  return (
    <div className="modal">
      <div className="dlg welcome" role="dialog" aria-label="Start">
        <div className="wl">
          <h2>Start a project</h2>
          <div className="wgrid">
            {(
              [
                ['YouTube', '1920 × 1080, 30 fps', 1920, 1080, F30],
                ['Shorts and Reels', '1080 × 1920, 30 fps', 1080, 1920, F30],
                ['Gameplay', '1920 × 1080, 60 fps', 1920, 1080, F60],
                ['Film', '3840 × 2160, 23.976 fps', 3840, 2160, F24],
              ] as const
            ).map(([n, t, w, h, f]) => (
              <button key={n} onClick={() => mk(w, h, f)}>
                <i style={{ aspectRatio: `${w}/${h}` }} />
                <b>{n}</b>
                <span>{t}</span>
              </button>
            ))}
          </div>
          <p className="note">Sizes can change at any time. The first clip you add can also set them for you.</p>
        </div>
        <div className="wr">
          <h2>Recent projects</h2>
          {rec.length ? (
            rec.map((r) => (
              <button
                key={r}
                className="li"
                title={r}
                onClick={() => {
                  close();
                  void C.openFile(r);
                }}
              >
                <Icon n="film" s={12} />
                <span>
                  {r
                    .split(/[\\/]/)
                    .pop()!
                    .replace(/\.(mppro|rwproj)$/, '')}
                </span>
              </button>
            ))
          ) : (
            <p className="note">Projects you save appear here</p>
          )}
          <span className="grow" />
          <button
            className="btn"
            onClick={() => {
              close();
              void C.openProject();
            }}
          >
            Open project…
          </button>
        </div>
      </div>
    </div>
  );
}
void importFiles;
void Num;
void usePlay;
