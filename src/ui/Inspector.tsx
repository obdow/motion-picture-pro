import { useEffect, useRef, useState } from 'react';
import type { Clip, Effect, Mask, Param, TextStyle, Track } from '../core/types';
import * as C from '../core/commands';
import * as O from '../core/ops';
import {
  editSeq,
  patchClips,
  playhead,
  proj,
  seq,
  setUI,
  toast,
  ui,
  usePlay,
  useStore,
  begin,
  live,
  commit,
} from '../core/store';
import { EFFECT, PDef, TRANSITION } from '../render/effects';
import { clamp, ev, easeAt, fpsVal, isAnim, timecode, uid } from '../core/time';
import { defTransform } from '../core/factory';
import { trackMask, attachTo } from '../media/track';
import { Color, Empty, focusKF, Icon, IB, KF, Num, PRow, Row, Section, Sel, Seg, Slider, Sld, Tog, useSel } from './kit';
import { LimitRow, MaskIns } from './Masks';
import { FxChain, VoiceTools } from './Mixer';
import { FONTS } from '../core/looks';
import { matteAt } from '../render/plan';
const tf = (c: Clip) => c.tf;
export function Inspector() {
  const s = useStore((x) => x.project.sequences[x.project.active]),
    sel = useStore((x) => x.ui.sel),
    st = useStore((x) => x.ui.selTrans),
    tab = useStore((x) => x.ui.inspectorTab),
    v = useSel('video'),
    a = useSel('audio'),
    cap = useSel('caption');
  const c = v || a || cap;
  const [kf, setKf] = useState<KF | null>(null);
  useEffect(() => {
    focusKF.set = (k) => {
      focusKF.v = k;
      setKf(k);
    };
    return () => {
      focusKF.set = () => {};
    };
  }, []);
  useEffect(() => setKf(null), [c?.id]);
  if (st) {
    for (const t of s.tracks) {
      const x = t.transitions.find((q) => q.id === st);
      if (x)
        return (
          <div className="panel insp">
            <TransIns t={t} id={x.id} />
          </div>
        );
    }
  }
  if (!c)
    return (
      <div className="panel insp">
        <Empty>Select a clip to see its settings</Empty>
      </div>
    );
  const tabs = [
    ...(v
      ? [
          ['video', 'Video'],
          ...(v.type === 'text' ? [['text', 'Text']] : v.type === 'shape' ? [['text', 'Shape']] : []),
          ['effects', 'Effects'],
          ['masks', 'Masks'],
        ]
      : []),
    ...(a ? [['audio', 'Audio']] : []),
    ...(c.type === 'media' ? [['speed', 'Speed']] : []),
  ];
  const T = tabs.some((t) => t[0] === tab) ? tab : tabs[0]?.[0];
  return (
    <div className="panel insp">
      <div className="clipname">
        <input
          value={c.name}
          onChange={(e) =>
            patchClips('Rename', [c.id], (q) => {
              q.name = e.target.value;
            })
          }
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter') e.currentTarget.blur();
          }}
        />
        {sel.length > 1 && <em>{sel.length} selected</em>}
      </div>
      {cap && !v && !a ? (
        <Empty>
          Edit captions in the Captions workspace
          <br />
          <button className="btn" onClick={() => setUI({ workspace: 'captions' })}>
            Open captions
          </button>
        </Empty>
      ) : (
        <>
          <div className="tabs sm">
            {tabs.map(([k, l]) => (
              <button key={k} className={T === k ? 'on' : ''} onClick={() => setUI({ inspectorTab: k })}>
                {l}
              </button>
            ))}
          </div>
          <div className="scroll">
            {T === 'video' && v && <VideoIns c={v} />}
            {T === 'text' && v?.type === 'text' && <TextIns c={v} />}
            {T === 'text' && v?.type === 'shape' && <ShapeIns c={v} />}
            {T === 'effects' && v && <FxIns c={v} />}
            {T === 'masks' && v && <MaskIns c={v} />}
            {T === 'audio' && a && <AudioIns c={a} />}
            {T === 'speed' && <SpeedIns c={c} />}
          </div>
        </>
      )}
      {kf && c && isAnim(kf.get(c)?.[kf.k]) && <Graph c={c} kf={kf} close={() => setKf(null)} />}
    </div>
  );
}
function VideoIns({ c }: { c: Clip }) {
  const s = seq(),
    W = s.width,
    H = s.height,
    set = (n: string, f: (c: Clip) => void) => patchClips(n, ui().sel, f, false);
  const P = (p: { l: string; k: string; min: number; max: number; step?: number; def?: number; unit?: string }) => (
    <PRow c={c} get={tf} {...p} />
  );
  return (
    <>
      {c.type !== 'adjustment' && (
        <Section
          t="Transform"
          right={
            <IB
              n="reset"
              t="Reset transform"
              s={11}
              on={() =>
                set('Reset transform', (q) => {
                  const o = q.tf.opacity;
                  q.tf = { ...defTransform(), opacity: o };
                })
              }
            />
          }
        >
          <P l="Position X" k="x" min={-W} max={W} def={0} unit="px" />
          <P l="Position Y" k="y" min={-H} max={H} def={0} unit="px" />
          <P l="Scale" k="scale" min={1} max={400} step={0.1} def={100} unit="%" />
          <P l="Width" k="scaleX" min={1} max={400} step={0.1} def={100} unit="%" />
          <P l="Height" k="scaleY" min={1} max={400} step={0.1} def={100} unit="%" />
          <P l="Rotation" k="rotation" min={-180} max={180} step={0.1} def={0} unit="°" />
          <P l="Tilt X" k="tiltX" min={-80} max={80} step={0.1} def={0} unit="°" />
          <P l="Tilt Y" k="tiltY" min={-80} max={80} step={0.1} def={0} unit="°" />
          <P l="Pivot X" k="anchorX" min={-W} max={W} def={0} unit="px" />
          <P l="Pivot Y" k="anchorY" min={-H} max={H} def={0} unit="px" />
          {c.type === 'media' && (
            <Row l="Fit">
              <Seg
                v={c.fit}
                on={(v) =>
                  set('Fit', (q) => {
                    q.fit = v;
                  })
                }
                o={[
                  ['fit', 'Fit'],
                  ['fill', 'Fill'],
                  ['stretch', 'Stretch'],
                  ['native', '1:1'],
                ]}
              />
            </Row>
          )}
          <Row l="Flip">
            <Tog
              v={c.tf.flipH}
              on={(v) =>
                set('Flip', (q) => {
                  q.tf.flipH = v;
                })
              }
              l="Horizontal"
            />
            <Tog
              v={c.tf.flipV}
              on={(v) =>
                set('Flip', (q) => {
                  q.tf.flipV = v;
                })
              }
              l="Vertical"
            />
          </Row>
          <Sld
            l="Motion blur"
            v={c.tf.motionBlur}
            on={(v) =>
              patchClips('Motion blur', ui().sel, (q) => {
                q.tf.motionBlur = v;
              })
            }
            min={0}
            max={200}
            def={0}
            unit="%"
          />
          <div className="btns">
            <button className="btn" onClick={C.kenBurns}>
              Slow zoom
            </button>
            <button className="btn" onClick={() => anims('in')}>
              Zoom in on start
            </button>
            <button className="btn" onClick={() => anims('fade')}>
              Fade in and out
            </button>
          </div>
        </Section>
      )}
      <Section t="Blending">
        <P l="Opacity" k="opacity" min={0} max={100} def={100} unit="%" />
        {c.type !== 'adjustment' && (
          <Row l="Blend mode">
            <Sel
              v={c.blend}
              on={(v) =>
                set('Blend mode', (q) => {
                  q.blend = v;
                })
              }
              o={[
                ['normal', 'Normal'],
                ['multiply', 'Multiply'],
                ['screen', 'Screen'],
                ['overlay', 'Overlay'],
                ['darken', 'Darken'],
                ['lighten', 'Lighten'],
                ['dodge', 'Color dodge'],
                ['burn', 'Color burn'],
                ['hardlight', 'Hard light'],
                ['softlight', 'Soft light'],
                ['difference', 'Difference'],
                ['exclusion', 'Exclusion'],
                ['add', 'Add'],
                ['subtract', 'Subtract'],
                ['hue', 'Hue'],
                ['saturation', 'Saturation'],
                ['color', 'Color'],
                ['luminosity', 'Luminosity'],
              ]}
            />
          </Row>
        )}
      </Section>
      {c.type !== 'adjustment' && c.type !== 'text' && (
        <Section
          t="Crop"
          open={false}
          right={
            <button className="lnk" onClick={() => setUI({ overlay: ui().overlay === 'crop' ? 'transform' : 'crop' })}>
              Drag in viewer
            </button>
          }
        >
          <P l="Left" k="cropL" min={0} max={100} step={0.1} def={0} unit="%" />
          <P l="Top" k="cropT" min={0} max={100} step={0.1} def={0} unit="%" />
          <P l="Right" k="cropR" min={0} max={100} step={0.1} def={0} unit="%" />
          <P l="Bottom" k="cropB" min={0} max={100} step={0.1} def={0} unit="%" />
          <P l="Round corners" k="radius" min={0} max={540} def={0} />
        </Section>
      )}
      {c.type === 'solid' && (
        <Section t="Color">
          <Row l="Fill">
            <Color
              v={c.color || '#000000'}
              on={(v) =>
                patchClips('Color', [c.id], (q) => {
                  q.color = v;
                })
              }
            />
          </Row>
        </Section>
      )}
      {c.type === 'media' && <Cutout c={c} />}
      <Section t="Color grade" open>
        <div className="btns">
          <button
            className="btn"
            onClick={() => {
              C.ensureGrade();
              setUI({ workspace: 'color' });
            }}
          >
            {c.grade ? 'Open color controls' : 'Grade this clip'}
          </button>
          {c.grade && (
            <Tog
              v={c.grade.enabled}
              on={(v) =>
                set('Toggle grade', (q) => {
                  if (q.grade) q.grade.enabled = v;
                })
              }
              l="On"
            />
          )}
        </div>
      </Section>
    </>
  );
}
function Cutout({ c }: { c: Clip }) {
  const m = useStore((s) => s.project.media[c.mediaId!]),
    job = useStore((s) => s.jobs.find((j) => j.kind === 'vision' && j.mediaId === c.mediaId && j.label.startsWith('Cutting')));
  if (!m || m.kind !== 'video' || !m.path) return null;
  const q = c.matte,
    up = (n: string, f: (z: NonNullable<Clip['matte']>) => void) =>
      patchClips(n, ui().sel, (z) => {
        if (z.matte) f(z.matte);
      }),
    ok = matteAt({ ...c, matte: { on: true } as any }, m, c.srcIn + 0.05);
  return (
    <Section
      t="Background"
      right={
        q &&
        ok && (
          <Tog
            v={q.on}
            on={(v) =>
              up('Background', (z) => {
                z.on = v;
              })
            }
          />
        )
      }
    >
      {job ? (
        <div className="prog">
          <i style={{ width: `${job.progress * 100}%` }} />
          <span>Working, {Math.round(job.progress * 100)}%</span>
        </div>
      ) : !q || !ok ? (
        <>
          <button className="btn" onClick={() => setUI({ dialog: { type: 'matte', data: { id: c.id } } })}>
            Remove background…
          </button>
          {q && !ok && <p className="note">This part of the clip has not been processed yet.</p>}
        </>
      ) : (
        <>
          <Row l="Show">
            <Sel
              v={q.mode}
              on={(v) =>
                up('Background mode', (z) => {
                  z.mode = v;
                })
              }
              o={[
                ['remove', 'Person only'],
                ['blur', 'Blurred background'],
                ['person', 'Background only'],
              ]}
            />
          </Row>
          {q.mode === 'blur' && (
            <Sld
              l="Blur"
              v={q.blur}
              on={(v) =>
                up('Background blur', (z) => {
                  z.blur = v;
                })
              }
              min={2}
              max={150}
              def={40}
            />
          )}
          <Sld
            l="Trim edge"
            v={q.edge}
            on={(v) =>
              up('Trim edge', (z) => {
                z.edge = v;
              })
            }
            min={-10}
            max={10}
            step={0.1}
            def={0}
          />
          <Sld
            l="Edge softness"
            v={q.feather}
            on={(v) =>
              up('Edge softness', (z) => {
                z.feather = v;
              })
            }
            min={0}
            max={100}
            def={60}
          />
        </>
      )}
    </Section>
  );
}
const anims = (k: 'in' | 'fade') => {
  const d = Math.round(fpsVal(seq().fps) * 0.5);
  patchClips(
    k === 'in' ? 'Zoom in' : 'Fade in and out',
    ui().sel,
    (c) => {
      if (k === 'in') {
        const b = ev(c.tf.scale, 0);
        c.tf.scale = {
          k: [
            { t: 0, v: b * 0.8, e: 'easeOut' },
            { t: d, v: b, e: 'linear' },
          ],
        };
      } else {
        const b = ev(c.tf.opacity, 0);
        c.tf.opacity = {
          k: [
            { t: 0, v: 0, e: 'ease' },
            { t: d, v: b, e: 'linear' },
            { t: Math.max(d + 1, c.dur - d), v: b, e: 'ease' },
            { t: c.dur, v: 0, e: 'linear' },
          ],
        };
      }
    },
    false,
  );
};
function FxIns({ c }: { c: Clip }) {
  const [dr, setDr] = useState<number | null>(null);
  return (
    <>
      {!c.effects.length && (
        <Empty>
          No effects yet.
          <br />
          Add one from the Effects tab on the left.
        </Empty>
      )}
      {c.effects.map((e, i) => {
        const d = EFFECT[e.type];
        if (!d) return null;
        const get = (q: Clip) => q.effects.find((x) => x.id === e.id)?.params,
          up = (n: string, f: (x: Effect) => void) =>
            patchClips(n, [c.id], (q) => {
              const x = q.effects.find((y) => y.id === e.id);
              if (x) f(x);
            });
        return (
          <div
            key={e.id}
            className={dr === i ? 'fxdrag' : ''}
            onDragOver={(x) => dr != null && x.preventDefault()}
            onDrop={() => {
              if (dr == null || dr === i) return;
              patchClips(
                'Reorder effects',
                [c.id],
                (q) => {
                  const [z] = q.effects.splice(dr, 1);
                  q.effects.splice(i, 0, z);
                },
                false,
              );
              setDr(null);
            }}
          >
            <Section
              t={d.name}
              right={
                <>
                  <span
                    className="grip"
                    draggable
                    onDragStart={() => setDr(i)}
                    onDragEnd={() => setDr(null)}
                    title="Drag to reorder"
                  >
                    <Icon n="dots" s={11} />
                  </span>
                  <Tog
                    v={e.enabled}
                    on={(v) =>
                      up('Toggle effect', (x) => {
                        x.enabled = v;
                      })
                    }
                  />
                  <IB
                    n="reset"
                    s={11}
                    t="Reset"
                    on={() =>
                      up('Reset effect', (x) => {
                        x.params = Object.fromEntries(d.params.map((p) => [p.k, p.def]));
                      })
                    }
                  />
                  <IB
                    n="trash"
                    s={11}
                    t="Remove effect"
                    on={() =>
                      patchClips(
                        'Remove effect',
                        [c.id],
                        (q) => {
                          q.effects = q.effects.filter((x) => x.id !== e.id);
                        },
                        false,
                      )
                    }
                  />
                </>
              }
            >
              {d.params.map((p) => (
                <FxParam
                  key={p.k}
                  p={p}
                  c={c}
                  get={get}
                  e={e}
                  up={(v: any) =>
                    up(p.label, (x) => {
                      x.params[p.k] = v;
                    })
                  }
                  chroma={d.type === 'chroma'}
                />
              ))}
              <LimitRow
                c={c}
                v={e.mask}
                inv={e.maskInvert}
                on={(v, i) =>
                  up('Limit effect', (x) => {
                    x.mask = v;
                    x.maskInvert = i || undefined;
                  })
                }
              />
            </Section>
          </div>
        );
      })}
    </>
  );
}
function FxParam({
  p,
  c,
  get,
  e,
  up,
  chroma,
}: {
  p: PDef;
  c: Clip;
  get: (c: Clip) => any;
  e: Effect;
  up: (v: any) => void;
  chroma: boolean;
}) {
  const v: any = e.params[p.k] ?? p.def;
  if (p.type === 'color')
    return (
      <Row l={p.label}>
        <Color v={v} on={up} />
        {chroma && (
          <button
            className="btn xs"
            onClick={() => {
              const id = c.id,
                was = e.enabled;
              patchClips(
                'Pick color',
                [id],
                (q) => {
                  q.effects.find((x) => x.id === e.id)!.enabled = false;
                },
                false,
              );
              setUI({
                pickColor: (_x, _y, rgb) => {
                  patchClips(
                    'Pick color',
                    [id],
                    (q) => {
                      const z = q.effects.find((x) => x.id === e.id)!;
                      z.enabled = was || true;
                      z.params.key = '#' + rgb.map((n) => Math.round(n).toString(16).padStart(2, '0')).join('');
                    },
                    true,
                  );
                },
              });
              toast('Click the screen color in the picture');
            }}
          >
            Pick
          </button>
        )}
      </Row>
    );
  if (p.type === 'bool')
    return (
      <Row l={p.label}>
        <Tog v={!!v} on={up} />
      </Row>
    );
  if (p.type === 'select')
    return (
      <Row l={p.label}>
        <Sel v={Number(v)} on={up} o={p.opts!.map((o, i) => [i, o])} />
      </Row>
    );
  return <PRow c={c} l={p.label} get={get} k={p.k} min={p.min!} max={p.max!} step={p.step} def={p.def as number} unit={p.unit} />;
}
const RAMP: [Parameters<typeof O.rampPreset>[1], string][] = [
  ['hero', 'Hero'],
  ['bullet', 'Bullet'],
  ['montage', 'Montage'],
  ['jump', 'Jump'],
  ['flashIn', 'Fast start'],
  ['flashOut', 'Fast finish'],
];
function SpeedIns({ c }: { c: Clip }) {
  const m = proj().media[c.mediaId!],
    an = isAnim(c.speed),
    v = an ? 100 : (c.speed as number) * 100,
    [rp, setRp] = useState(true);
  const both = [...O.linked(seq(), [c.id])];
  const img = m?.kind === 'image';
  if (img) return <Empty>Still images do not have a speed</Empty>;
  return (
    <>
      <Section t="Constant speed">
        {!an ? (
          <Sld
            l="Speed"
            v={v}
            on={(x) => editSeq('Change speed', (s, p) => both.forEach((id) => O.setSpeed(p, s, id, x / 100, rp)), true)}
            min={10}
            max={800}
            step={1}
            def={100}
            unit="%"
            log
          />
        ) : (
          <p className="note">This clip uses a speed ramp. Remove it to set one speed.</p>
        )}
        <div className="btns">
          {[25, 50, 100, 150, 200, 400].map((x) => (
            <button
              key={x}
              className="btn xs"
              onClick={() =>
                editSeq('Change speed', (s, p) =>
                  both.forEach((id) => {
                    const q = O.find(s, id)!.clip;
                    if (isAnim(q.speed)) q.speed = 1;
                    O.setSpeed(p, s, id, x / 100, rp);
                  }),
                )
              }
            >
              {x}%
            </button>
          ))}
        </div>
        <Row l="Length">
          <span>{timecode(c.dur, seq().fps)}</span>
        </Row>
        <Row l="Later clips">
          <Tog v={rp} on={setRp} l="Move to make room" />
        </Row>
        <Row l="Direction">
          <Tog
            v={c.reverse}
            on={(x) =>
              patchClips(
                'Reverse',
                both,
                (q) => {
                  q.reverse = x;
                },
                false,
              )
            }
            l="Play backwards"
          />
        </Row>
        <Row l="Pitch">
          <Tog
            v={c.audio.preservePitch}
            on={(x) =>
              patchClips(
                'Keep pitch',
                both,
                (q) => {
                  q.audio.preservePitch = x;
                },
                false,
              )
            }
            l="Keep voices natural"
          />
        </Row>
      </Section>
      <Section t="Speed ramp">
        <div className="btns">
          {RAMP.map(([k, l]) => (
            <button
              key={k}
              className="btn xs"
              onClick={() => {
                editSeq('Speed ramp', (s, p) =>
                  both.forEach((id) => {
                    const q = O.find(s, id)!.clip;
                    O.rampPreset(q, k);
                    const mx = O.maxDur(p, q, fpsVal(s.fps));
                    if (q.dur > mx) q.dur = mx;
                  }),
                );
                focusKF.set({ label: 'Speed', get: (q) => q, k: 'speed' });
              }}
            >
              {l}
            </button>
          ))}
        </div>
        {an ? (
          <div className="btns">
            <button className="btn" onClick={() => focusKF.set({ label: 'Speed', get: (q) => q, k: 'speed' })}>
              Edit speed graph
            </button>
            <button
              className="btn"
              onClick={() =>
                patchClips(
                  'Remove ramp',
                  both,
                  (q) => {
                    q.speed = 1;
                  },
                  false,
                )
              }
            >
              Remove ramp
            </button>
          </div>
        ) : (
          <button
            className="btn"
            onClick={() => {
              patchClips(
                'Speed ramp',
                both,
                (q) => {
                  const s = q.speed as number;
                  q.speed = {
                    k: [
                      { t: 0, v: s, e: 'ease' },
                      { t: Math.round(q.dur / 2), v: s, e: 'ease' },
                      { t: q.dur, v: s, e: 'ease' },
                    ],
                  };
                },
                false,
              );
              focusKF.set({ label: 'Speed', get: (q) => q, k: 'speed' });
            }}
          >
            Draw your own
          </button>
        )}
      </Section>
      {m?.kind === 'video' && (
        <Section t="Slow motion quality">
          <Row l="In-between">
            <Tog
              v={c.frameBlend}
              on={(x) =>
                patchClips(
                  'Frame blending',
                  both,
                  (q) => {
                    q.frameBlend = x;
                  },
                  false,
                )
              }
              l="Blend neighboring frames"
            />
          </Row>
          <p className="note">
            Smooth motion draws new frames between the real ones. It runs in the background and can take several minutes for each
            clip.
          </p>
          <button className="btn" disabled={an || v >= 100} onClick={() => void C.smoothSlow(c.id)}>
            Create smooth motion
          </button>
        </Section>
      )}
    </>
  );
}
let fontList: string[] | null = null;
export async function systemFonts(): Promise<string[]> {
  if (fontList) return fontList;
  try {
    const l = await (window as any).queryLocalFonts();
    fontList = [...new Set<string>(l.map((f: any) => f.family))].sort();
  } catch {
    fontList = [];
  }
  return fontList;
}
export function FontPick({ v, on }: { v: string; on: (v: string) => void }) {
  const [l, set] = useState<string[]>(fontList || []);
  useEffect(() => {
    void systemFonts().then(set);
  }, []);
  return (
    <select
      value={v}
      onChange={async (e) => {
        const f = e.target.value;
        try {
          await document.fonts.load(`700 40px "${f}"`);
        } catch {
          /* system font */
        }
        on(f);
      }}
    >
      <optgroup label="Included">
        {FONTS.map((f) => (
          <option key={f} style={{ fontFamily: f }}>
            {f}
          </option>
        ))}
      </optgroup>
      {!!l.length && (
        <optgroup label="Installed on this PC">
          {l
            .filter((f) => !FONTS.includes(f))
            .map((f) => (
              <option key={f}>{f}</option>
            ))}
        </optgroup>
      )}
      {!FONTS.includes(v) && !l.includes(v) && <option>{v}</option>}
    </select>
  );
}
export function StyleRows({ s, set, cap }: { s: TextStyle; set: (l: string, f: (s: TextStyle) => void) => void; cap?: boolean }) {
  const N = (l: string, k: keyof TextStyle, a: number, b: number, d: number, st = 1, u = '') => (
      <Sld
        l={l}
        v={s[k] as number}
        on={(v) =>
          set(l, (q) => {
            (q as any)[k] = v;
          })
        }
        min={a}
        max={b}
        def={d}
        step={st}
        unit={u}
      />
    ),
    K = (l: string, k: keyof TextStyle) => (
      <Row l={l}>
        <Color
          v={s[k] as string}
          on={(v) =>
            set(l, (q) => {
              (q as any)[k] = v;
            })
          }
        />
      </Row>
    );
  return (
    <>
      <Section t="Type">
        <Row l="Font">
          <FontPick
            v={s.font}
            on={(v) =>
              set('Font', (q) => {
                q.font = v;
              })
            }
          />
        </Row>
        <Row l="Weight">
          <Sel
            v={s.weight}
            on={(v) =>
              set('Weight', (q) => {
                q.weight = v;
              })
            }
            o={[
              [300, 'Light'],
              [400, 'Regular'],
              [500, 'Medium'],
              [600, 'Semibold'],
              [700, 'Bold'],
              [800, 'Extra bold'],
              [900, 'Black'],
            ]}
          />
          <Tog
            v={s.italic}
            on={(v) =>
              set('Italic', (q) => {
                q.italic = v;
              })
            }
            l="Italic"
          />
        </Row>
        {N('Size', 'size', 8, 500, 96)}
        {N('Letter spacing', 'tracking', -100, 500, 0)}
        {N('Line spacing', 'leading', 0.6, 2.5, 1.15, 0.01)}
        {N('Wrap width', 'maxWidth', 10, 100, 85, 1, '%')}
        <Row l="Align">
          <Seg
            v={s.align}
            on={(v) =>
              set('Align', (q) => {
                q.align = v;
              })
            }
            o={[
              ['left', 'Left'],
              ['center', 'Center'],
              ['right', 'Right'],
            ]}
          />
        </Row>
        {!cap && (
          <Row l="Anchor">
            <Seg
              v={s.valign}
              on={(v) =>
                set('Anchor', (q) => {
                  q.valign = v;
                })
              }
              o={[
                ['top', 'Top'],
                ['middle', 'Middle'],
                ['bottom', 'Bottom'],
              ]}
            />
          </Row>
        )}
        <Row l="Capitals">
          <Tog
            v={s.upper}
            on={(v) =>
              set('Capitals', (q) => {
                q.upper = v;
              })
            }
            l="All capitals"
          />
        </Row>
      </Section>
      <Section t="Fill and outline">
        {K('Color', 'color')}
        {!cap && (
          <Row l="Gradient">
            <Tog
              v={s.gradient}
              on={(v) =>
                set('Gradient', (q) => {
                  q.gradient = v;
                })
              }
            />
            {s.gradient && (
              <Color
                v={s.color2}
                on={(v) =>
                  set('Gradient', (q) => {
                    q.color2 = v;
                  })
                }
              />
            )}
          </Row>
        )}
        {N('Outline', 'stroke', 0, 40, 0, 0.5)}
        {s.stroke > 0 && K('Outline color', 'strokeColor')}
      </Section>
      <Section t="Shadow" open={false}>
        {N('Softness', 'shadow', 0, 100, 0)}
        {s.shadow > 0 && (
          <>
            {K('Color', 'shadowColor')}
            {N('Offset X', 'shadowX', -100, 100, 0)}
            {N('Offset Y', 'shadowY', -100, 100, 4)}
          </>
        )}
      </Section>
      <Section t="Background" open={s.box}>
        <Row l="Show">
          <Tog
            v={s.box}
            on={(v) =>
              set('Background', (q) => {
                q.box = v;
              })
            }
          />
          {s.box && !cap && (
            <Tog
              v={s.boxFull}
              on={(v) =>
                set('Background', (q) => {
                  q.boxFull = v;
                })
              }
              l="Full width"
            />
          )}
        </Row>
        {s.box && (
          <>
            {K('Color', 'boxColor')}
            {N('Opacity', 'boxOpacity', 0, 100, 80, 1, '%')}
            {N('Padding', 'boxPad', 0, 200, 24)}
            {N('Corners', 'boxRadius', 0, 100, 8)}
          </>
        )}
      </Section>
    </>
  );
}
function TextIns({ c }: { c: Clip }) {
  const t = c.text!,
    up = (n: string, f: (x: NonNullable<Clip['text']>) => void) =>
      patchClips(n, ui().sel, (q) => {
        if (q.text) f(q.text);
      });
  const A: [any, string][] = [
    ['none', 'None'],
    ['fade', 'Fade'],
    ['slideUp', 'Slide up'],
    ['slideDown', 'Slide down'],
    ['slideLeft', 'Slide sideways'],
    ['pop', 'Pop'],
    ['rise', 'Rise from line'],
    ['blur', 'Blur'],
    ['spin', 'Spin'],
    ['typewriter', 'Typewriter'],
  ];
  return (
    <>
      <textarea
        className="ttext"
        value={t.text}
        rows={3}
        spellCheck
        onKeyDown={(e) => e.stopPropagation()}
        onChange={(e) =>
          patchClips('Edit text', [c.id], (q) => {
            q.text!.text = e.target.value;
          })
        }
      />
      <StyleRows s={t.style} set={(l, f) => up(l, (x) => f(x.style))} />
      <Section t="Animation">
        <Row l="In">
          <Sel
            v={t.animIn}
            on={(v) =>
              up('Animate in', (x) => {
                x.animIn = v;
              })
            }
            o={A}
          />
        </Row>
        <Row l="Out">
          <Sel
            v={t.animOut}
            on={(v) =>
              up('Animate out', (x) => {
                x.animOut = v;
              })
            }
            o={A}
          />
        </Row>
        <Row l="Move by">
          <Seg
            v={t.animUnit}
            on={(v) =>
              up('Animate by', (x) => {
                x.animUnit = v;
              })
            }
            o={[
              ['all', 'All'],
              ['line', 'Line'],
              ['word', 'Word'],
              ['char', 'Letter'],
            ]}
          />
        </Row>
        <Sld
          l="Length"
          v={t.animDur}
          on={(v) =>
            up('Animation length', (x) => {
              x.animDur = v;
            })
          }
          min={1}
          max={90}
          def={12}
          unit="fr"
        />
        <Sld
          l="Stagger"
          v={t.stagger}
          on={(v) =>
            up('Animation stagger', (x) => {
              x.stagger = v;
            })
          }
          min={0}
          max={30}
          def={2}
          unit="fr"
        />
      </Section>
    </>
  );
}
function ShapeIns({ c }: { c: Clip }) {
  const s = c.shape!,
    up = (n: string, f: (x: NonNullable<Clip['shape']>) => void) =>
      patchClips(n, ui().sel, (q) => {
        if (q.shape) f(q.shape);
      }),
    ln = s.shape === 'line' || s.shape === 'arrow';
  return (
    <Section t="Shape">
      <Row l="Kind">
        <Sel
          v={s.shape}
          on={(v) =>
            up('Shape', (x) => {
              x.shape = v;
            })
          }
          o={[
            ['rect', 'Rectangle'],
            ['ellipse', 'Ellipse'],
            ['triangle', 'Triangle'],
            ['star', 'Star'],
            ['line', 'Line'],
            ['arrow', 'Arrow'],
          ]}
        />
      </Row>
      <Sld
        l="Width"
        v={s.w}
        on={(v) =>
          up('Width', (x) => {
            x.w = v;
          })
        }
        min={2}
        max={3840}
      />
      <Sld
        l="Height"
        v={s.h}
        on={(v) =>
          up('Height', (x) => {
            x.h = v;
          })
        }
        min={2}
        max={2160}
      />
      {s.shape === 'rect' && (
        <Sld
          l="Corners"
          v={s.radius}
          on={(v) =>
            up('Corners', (x) => {
              x.radius = v;
            })
          }
          min={0}
          max={500}
          def={0}
        />
      )}
      {!ln && (
        <Row l="Fill">
          <Tog
            v={s.fillOn}
            on={(v) =>
              up('Fill', (x) => {
                x.fillOn = v;
              })
            }
          />
          <Color
            v={s.fill}
            on={(v) =>
              up('Fill', (x) => {
                x.fill = v;
              })
            }
          />
        </Row>
      )}
      <Sld
        l={ln ? 'Thickness' : 'Outline'}
        v={s.strokeW}
        on={(v) =>
          up('Outline', (x) => {
            x.strokeW = v;
          })
        }
        min={0}
        max={100}
        def={0}
      />
      <Row l={ln ? 'Color' : 'Outline color'}>
        <Color
          v={s.stroke}
          on={(v) =>
            up('Outline color', (x) => {
              x.stroke = v;
            })
          }
        />
      </Row>
    </Section>
  );
}
export function AudioIns({ c }: { c: Clip }) {
  const au = (q: Clip) => q.audio,
    F = fpsVal(seq().fps),
    all = (n: string, f: (c: Clip) => void) =>
      patchClips(
        n,
        ui().sel.filter((id) => O.find(seq(), id)?.track.kind === 'audio'),
        f,
        false,
      );
  return (
    <>
      <Section t="Level">
        <PRow c={c} l="Volume" get={au} k="gain" min={-60} max={12} step={0.1} def={0} unit="dB" />
        <PRow c={c} l="Pan" get={au} k="pan" min={-100} max={100} def={0} />
        <Sld
          l="Fade in"
          v={c.audio.fadeIn / F}
          on={(v) =>
            patchClips('Fade in', ui().sel, (q) => {
              q.audio.fadeIn = clamp(Math.round(v * F), 0, q.dur);
            })
          }
          min={0}
          max={Math.min(10, c.dur / F)}
          step={0.05}
          def={0}
          unit="s"
        />
        <Sld
          l="Fade out"
          v={c.audio.fadeOut / F}
          on={(v) =>
            patchClips('Fade out', ui().sel, (q) => {
              q.audio.fadeOut = clamp(Math.round(v * F), 0, q.dur);
            })
          }
          min={0}
          max={Math.min(10, c.dur / F)}
          step={0.05}
          def={0}
          unit="s"
        />
        <Row l="Channels">
          <Sel
            v={c.audio.channel}
            on={(v) =>
              all('Channels', (q) => {
                q.audio.channel = v;
              })
            }
            o={[
              ['stereo', 'Stereo'],
              ['mono', 'Mix to mono'],
              ['left', 'Left only'],
              ['right', 'Right only'],
            ]}
          />
        </Row>
      </Section>
      <VoiceTools c={c} />
      <FxChain
        fx={c.audio.fx}
        set={(n, f) =>
          patchClips(n, [c.id], (q) => {
            q.audio.fx = f(q.audio.fx);
          })
        }
      />
    </>
  );
}
function TransIns({ t, id }: { t: Track; id: string }) {
  const x = t.transitions.find((q) => q.id === id)!,
    d = TRANSITION[x.type],
    F = fpsVal(seq().fps),
    up = (n: string, f: (y: typeof x) => void) =>
      editSeq(
        n,
        (s) => {
          const y = s.tracks.find((q) => q.id === t.id)!.transitions.find((q) => q.id === id)!;
          f(y);
          O.tidy(s);
        },
        true,
      );
  return (
    <>
      <div className="clipname">
        <b>{d?.name || 'Crossfade'}</b>
      </div>
      <Section t="Transition">
        <Sld
          l="Length"
          v={x.dur / F}
          on={(v) =>
            up('Transition length', (y) => {
              y.dur = Math.max(2, Math.round(v * F));
            })
          }
          min={0.05}
          max={5}
          step={0.01}
          def={0.6}
          unit="s"
        />
        {t.kind === 'video' ? (
          <Row l="Style">
            <Sel
              v={x.type}
              on={(v) =>
                up('Transition style', (y) => {
                  y.type = v;
                  y.params = {};
                })
              }
              o={Object.values(TRANSITION).map((q) => [q.type, q.name])}
            />
          </Row>
        ) : (
          <Row l="Curve">
            <Sel
              v={x.type}
              on={(v) =>
                up('Crossfade curve', (y) => {
                  y.type = v;
                })
              }
              o={[
                ['xfade', 'Constant power'],
                ['xgain', 'Constant gain'],
              ]}
            />
          </Row>
        )}
        {d?.params?.map((p) => {
          const v: any = x.params[p.k] ?? p.def;
          return p.type === 'color' ? (
            <Row key={p.k} l={p.label}>
              <Color
                v={v}
                on={(z) =>
                  up(p.label, (y) => {
                    y.params[p.k] = z;
                  })
                }
              />
            </Row>
          ) : p.type === 'select' ? (
            <Row key={p.k} l={p.label}>
              <Sel
                v={Number(v)}
                on={(z) =>
                  up(p.label, (y) => {
                    y.params[p.k] = z;
                  })
                }
                o={p.opts!.map((o, i) => [i, o])}
              />
            </Row>
          ) : p.type === 'bool' ? (
            <Row key={p.k} l={p.label}>
              <Tog
                v={!!v}
                on={(z) =>
                  up(p.label, (y) => {
                    y.params[p.k] = z ? 1 : 0;
                  })
                }
              />
            </Row>
          ) : (
            <Sld
              key={p.k}
              l={p.label}
              v={Number(v)}
              on={(z) =>
                up(p.label, (y) => {
                  y.params[p.k] = z;
                })
              }
              min={p.min!}
              max={p.max!}
              step={p.step}
              def={p.def as number}
            />
          );
        })}
        <div className="btns">
          <button className="btn" onClick={() => C.del()}>
            Remove
          </button>
        </div>
      </Section>
    </>
  );
}
/** Value graph with draggable keys and bezier handles. */
function Graph({ c, kf, close }: { c: Clip; kf: KF; close: () => void }) {
  const cv = useRef<HTMLCanvasElement>(null),
    p = kf.get(c)[kf.k] as { k: any[] },
    [si, setSi] = useState(0);
  usePlay((q) => q.frame);
  const W = 300,
    H = 130,
    pad = 14;
  const ks = p.k,
    lo0 = Math.min(...ks.map((q) => q.v)),
    hi0 = Math.max(...ks.map((q) => q.v)),
    sp = hi0 - lo0 || Math.max(1, Math.abs(hi0) * 0.2),
    lo = lo0 - sp * 0.25,
    hi = hi0 + sp * 0.25,
    X = (t: number, w = cv.current?.clientWidth || W) => pad + (t / c.dur) * (w - 2 * pad),
    Y = (v: number) => H - pad - ((v - lo) / (hi - lo)) * (H - 2 * pad),
    sel = ks[Math.min(si, ks.length - 1)];
  const EZ: Record<string, number[]> = {
    linear: [0, 0, 1, 1],
    ease: [0.42, 0, 0.58, 1],
    easeIn: [0.42, 0, 1, 1],
    easeOut: [0, 0, 0.58, 1],
  };
  const nx = ks[ks.indexOf(sel) + 1],
    bz = nx && sel.e !== 'hold' ? (Array.isArray(sel.e) ? sel.e : EZ[sel.e]) : null,
    hs = bz
      ? [
          [sel.t + (nx.t - sel.t) * bz[0], sel.v + (nx.v - sel.v) * bz[1]],
          [sel.t + (nx.t - sel.t) * bz[2], sel.v + (nx.v - sel.v) * bz[3]],
        ]
      : [];
  useEffect(() => {
    const e = cv.current!,
      d = devicePixelRatio,
      w = e.clientWidth;
    e.width = w * d;
    e.height = H * d;
    const g = e.getContext('2d')!;
    g.scale(d, d);
    g.fillStyle = '#1c1c1c';
    g.fillRect(0, 0, w, H);
    g.strokeStyle = '#333';
    g.beginPath();
    for (let i = 0; i <= 4; i++) {
      const y = pad + (i * (H - 2 * pad)) / 4;
      g.moveTo(pad, y);
      g.lineTo(w - pad, y);
    }
    g.stroke();
    const px = X(playhead() - c.start, w);
    g.strokeStyle = '#777';
    g.beginPath();
    g.moveTo(px, 0);
    g.lineTo(px, H);
    g.stroke();
    g.strokeStyle = '#d8d8d8';
    g.lineWidth = 1.5;
    g.beginPath();
    for (let i = 0; i <= w - 2 * pad; i += 1) {
      const y = Y(ev(p as Param, (i / (w - 2 * pad)) * c.dur));
      i ? g.lineTo(pad + i, y) : g.moveTo(pad, y);
    }
    g.stroke();
    if (bz) {
      g.strokeStyle = '#8f7a35';
      g.beginPath();
      g.moveTo(X(sel.t, w), Y(sel.v));
      g.lineTo(X(hs[0][0], w), Y(hs[0][1]));
      g.moveTo(X(nx.t, w), Y(nx.v));
      g.lineTo(X(hs[1][0], w), Y(hs[1][1]));
      g.stroke();
      g.fillStyle = '#c9a93b';
      for (const q of hs) {
        g.beginPath();
        g.arc(X(q[0], w), Y(q[1]), 4, 0, 7);
        g.fill();
      }
    }
    for (const q of ks) {
      g.fillStyle = q === sel ? '#f2c744' : '#e8e8e8';
      const x = X(q.t, w),
        y = Y(q.v);
      g.beginPath();
      g.moveTo(x, y - 6);
      g.lineTo(x + 6, y);
      g.lineTo(x, y + 6);
      g.lineTo(x - 6, y);
      g.fill();
    }
  });
  const set = (f: (k: any[]) => any[], label = 'Edit keyframe') => {
    const ids = kf.k === 'speed' ? [...O.linked(seq(), [c.id])] : [c.id];
    editSeq(
      label,
      (s) =>
        ids.forEach((id) => {
          const q = O.find(s, id)!.clip,
            o = kf.get(q);
          if (o && isAnim(o[kf.k])) o[kf.k] = { k: f(o[kf.k].k) };
        }),
      true,
    );
  };
  const down = (e: React.PointerEvent) => {
    const r = cv.current!.getBoundingClientRect(),
      x = e.clientX - r.left,
      y = e.clientY - r.top,
      w = r.width;
    let h = -1;
    hs.forEach((q, i) => {
      if (Math.hypot(X(q[0], w) - x, Y(q[1]) - y) < 8) h = i;
    });
    let k = ks.findIndex((q) => Math.hypot(X(q.t, w) - x, Y(q.v) - y) < 10);
    if (h < 0 && k < 0) {
      const t = Math.round(clamp((x - pad) / (w - 2 * pad), 0, 1) * c.dur);
      if (Math.abs(Y(ev(p as Param, t)) - y) < 10) {
        set((l) => [...l, { t, v: ev(p as Param, t), e: 'ease' }].sort((a, b) => a.t - b.t), 'Add keyframe');
        setSi(ks.filter((q) => q.t < t).length);
      }
      return;
    }
    if (h < 0) setSi(k);
    const T = (q: number) => ((q - pad) / (w - 2 * pad)) * c.dur,
      V = (q: number) => lo + ((H - pad - q) / (H - 2 * pad)) * (hi - lo),
      sel0 = sel;
    const ids = kf.k === 'speed' ? [...O.linked(seq(), [c.id])] : [c.id];
    begin('Edit keyframe');
    const mv = (z: PointerEvent) => {
        const mx = z.clientX - r.left,
          my = z.clientY - r.top;
        live((s) =>
          ids.forEach((id) => {
            const o = kf.get(O.find(s, id)!.clip);
            if (!isAnim(o[kf.k])) return;
            const l = ks.map((q) => ({ ...q }));
            if (h >= 0) {
              const i = ks.indexOf(sel0),
                b = [...bz!] as any,
                u = clamp((T(mx) - sel0.t) / (nx.t - sel0.t), 0, 1),
                vv = nx.v === sel0.v ? 0 : (V(my) - sel0.v) / (nx.v - sel0.v);
              b[h * 2] = u;
              b[h * 2 + 1] = clamp(vv, -2, 3);
              l[i].e = b;
            } else {
              const a = l[k - 1]?.t ?? -1e9,
                b = l[k + 1]?.t ?? 1e9;
              l[k].t = clamp(Math.round(T(mx)), a + 1, b - 1);
              if (!z.shiftKey) l[k].v = kf.k === 'speed' ? clamp(V(my), 0.05, 20) : V(my);
            }
            o[kf.k] = { k: l };
          }),
        );
      },
      up = () => {
        commit();
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', up);
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  return (
    <div className="graph">
      <header>
        <b>{kf.label}</b>
        <span className="grow" />
        <IB n="x" s={11} t="Close graph" on={close} />
      </header>
      <canvas ref={cv} style={{ width: '100%', height: H }} onPointerDown={down} />
      <div className="btns">
        {(
          [
            ['linear', 'Linear'],
            ['ease', 'Ease'],
            ['easeIn', 'Ease in'],
            ['easeOut', 'Ease out'],
            ['hold', 'Hold'],
          ] as const
        ).map(([k, l]) => (
          <button
            key={k}
            className={`btn xs ${sel?.e === k ? 'on' : ''}`}
            onClick={() => set((q) => q.map((z) => (z.t === sel.t ? { ...z, e: k } : z)), 'Keyframe easing')}
          >
            {l}
          </button>
        ))}
        <button
          className="btn xs"
          title="Delete this keyframe"
          onClick={() => {
            if (ks.length < 2) return;
            set((q) => q.filter((z) => z.t !== sel.t), 'Delete keyframe');
          }}
        >
          <Icon n="trash" s={10} />
        </button>
        <Num v={sel?.v ?? 0} step={0.01} on={(v) => set((q) => q.map((z) => (z.t === sel.t ? { ...z, v } : z)))} />
      </div>
    </div>
  );
}
void easeAt;
void Slider;
