import { useEffect, useRef, useState } from 'react';
import type { Clip, CurvePts, Grade, Secondary, Wheel } from '../core/types';
import * as C from '../core/commands';
import { edit, patchClips, proj, setUI, toast, ui, useStore } from '../core/store';
import { clamp, uid } from '../core/time';
import { defGrade, defSecondary } from '../core/factory';
import { LOOKS } from '../core/looks';
import { curveFn, parseCube } from '../render/lut';
import { views } from '../render/engine';
import { matchShots } from '../core/smart';
import { sdrToHlg } from '../render/compositor';
import { seq } from '../core/store';
import { call } from '../media/library';
import { LimitRow } from './Masks';
import { Empty, Icon, IB, Num, PRow, Row, Sld, Slider, Tog, useSel, useDrag, Sel } from './kit';
const pg = (c: Clip) => c.grade?.primary;
const deep = <T,>(x: T): T => JSON.parse(JSON.stringify(x));
const up = (n: string, f: (g: Grade) => void, merge = true) => {
  C.ensureGrade();
  patchClips(
    n,
    ui().sel,
    (c) => {
      if (c.grade) f(c.grade);
    },
    merge,
  );
};
function WheelUI({ n, l, w }: { n: 'lift' | 'gamma' | 'gain' | 'offset'; l: string; w: Wheel }) {
  const R = 52,
    cv = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = cv.current!,
      d = 2,
      g = c.getContext('2d')!;
    c.width = c.height = R * 2 * d;
    g.scale(d, d);
    const im = g.createConicGradient(0, R, R);
    for (let i = 0; i <= 12; i++) im.addColorStop(i / 12, `hsl(${i * 30} 62% 46%)`);
    g.fillStyle = im;
    g.beginPath();
    g.arc(R, R, R - 1, 0, 7);
    g.fill();
    const r = g.createRadialGradient(R, R, 0, R, R, R - 7);
    r.addColorStop(0, '#2c2c2c');
    r.addColorStop(0.86, '#2c2c2c');
    r.addColorStop(1, '#2c2c2c00');
    g.fillStyle = r;
    g.beginPath();
    g.arc(R, R, R - 7, 0, 7);
    g.fill();
    g.strokeStyle = '#4a4a4a';
    g.lineWidth = 0.7;
    g.beginPath();
    g.moveTo(R, 9);
    g.lineTo(R, 2 * R - 9);
    g.moveTo(9, R);
    g.lineTo(2 * R - 9, R);
    g.stroke();
  }, []);
  const s0 = useRef(w);
  const dr = useDrag((e, s) => {
    const k = e.shiftKey ? 260 : 90;
    let x = s0.current.x + (e.clientX - s.x) / k,
      y = s0.current.y + (e.clientY - s.y) / k;
    const m = Math.hypot(x, y);
    if (m > 1) {
      x /= m;
      y /= m;
    }
    up(l, (g) => {
      g.primary[n].x = x;
      g.primary[n].y = y;
    });
  });
  const zero = !w.x && !w.y && !w.l;
  return (
    <div className="wheel">
      <header>
        <b>{l}</b>
        {!zero && (
          <IB
            n="reset"
            s={10}
            t={`Reset ${l.toLowerCase()}`}
            on={() =>
              up(`Reset ${l}`, (g) => {
                g.primary[n] = { x: 0, y: 0, l: 0 };
              })
            }
          />
        )}
      </header>
      <div
        className="wd"
        style={{ width: R * 2, height: R * 2 }}
        onPointerDown={(e) => {
          s0.current = w;
          dr(e);
        }}
        onDoubleClick={() =>
          up(l, (g) => {
            g.primary[n].x = 0;
            g.primary[n].y = 0;
          })
        }
      >
        <canvas ref={cv} style={{ width: R * 2, height: R * 2 }} />
        <i style={{ left: R + w.x * (R - 10), top: R + w.y * (R - 10) }} />
      </div>
      <Slider
        v={w.l}
        on={(v) =>
          up(l, (g) => {
            g.primary[n].l = v;
          })
        }
        min={-1}
        max={1}
        step={0.005}
        def={0}
      />
      <Num
        v={w.l}
        on={(v) =>
          up(l, (g) => {
            g.primary[n].l = v;
          })
        }
        min={-1}
        max={1}
        step={0.01}
        def={0}
      />
    </div>
  );
}
const CV: [keyof Grade['curves'], string, string][] = [
  ['m', 'All', '#dddddd'],
  ['r', 'Red', '#e0665c'],
  ['g', 'Green', '#6cbf74'],
  ['b', 'Blue', '#6a9be0'],
  ['hueSat', 'Hue / saturation', ''],
  ['hueHue', 'Hue / hue', ''],
  ['lumSat', 'Brightness / saturation', ''],
];
function Curves({ g }: { g: Grade }) {
  const [k, setK] = useState<keyof Grade['curves']>('m'),
    r = useRef<HTMLCanvasElement>(null),
    box = useRef<HTMLDivElement>(null),
    [, tick] = useState(0);
  const flat = k === 'hueSat' || k === 'hueHue' || k === 'lumSat',
    wrap = k === 'hueSat' || k === 'hueHue',
    pts = g.curves[k],
    col = CV.find((x) => x[0] === k)![2] || '#ddd';
  useEffect(() => {
    const o = new ResizeObserver(() => tick((x) => x + 1));
    o.observe(box.current!);
    return () => o.disconnect();
  }, []);
  useEffect(() => {
    const c = r.current!,
      w = c.clientWidth,
      h = c.clientHeight,
      d = devicePixelRatio;
    if (!w) return;
    c.width = w * d;
    c.height = h * d;
    const q = c.getContext('2d')!;
    q.scale(d, d);
    q.fillStyle = '#1a1a1a';
    q.fillRect(0, 0, w, h);
    if (wrap) {
      const l = q.createLinearGradient(0, 0, w, 0);
      for (let i = 0; i <= 12; i++) l.addColorStop(i / 12, `hsl(${i * 30} 60% 45%)`);
      q.fillStyle = l;
      q.fillRect(0, h - 8, w, 8);
    } else {
      const l = q.createLinearGradient(0, 0, w, 0);
      l.addColorStop(0, '#000');
      l.addColorStop(1, '#fff');
      q.fillStyle = l;
      q.fillRect(0, h - 5, w, 5);
    }
    q.strokeStyle = '#333';
    q.beginPath();
    for (let i = 1; i < 4; i++) {
      q.moveTo((w * i) / 4, 0);
      q.lineTo((w * i) / 4, h);
      q.moveTo(0, (h * i) / 4);
      q.lineTo(w, (h * i) / 4);
    }
    if (!flat) {
      q.moveTo(0, h);
      q.lineTo(w, 0);
    }
    q.stroke();
    const dr = (p: CurvePts, cl: string, a: number) => {
      const f = curveFn(p, 0.5, wrap);
      q.strokeStyle = cl;
      q.globalAlpha = a;
      q.lineWidth = 1.6;
      q.beginPath();
      for (let x = 0; x <= w; x += 1) {
        const y = h - f(x / w) * h;
        x ? q.lineTo(x, y) : q.moveTo(x, y);
      }
      q.stroke();
      q.globalAlpha = 1;
    };
    if (!flat) for (const [z, , cl] of CV.slice(0, 4)) if (z !== k) dr(g.curves[z], cl, 0.28);
    dr(pts, col, 1);
    q.fillStyle = '#f2c744';
    for (const [x, y] of pts) {
      q.beginPath();
      q.arc(x * w, h - y * h, 4.5, 0, 7);
      q.fill();
    }
  });
  const down = (e: React.PointerEvent) => {
    const b = r.current!.getBoundingClientRect(),
      P = (z: { clientX: number; clientY: number }): [number, number] => [
        clamp((z.clientX - b.left) / b.width, 0, 1),
        clamp(1 - (z.clientY - b.top) / b.height, 0, 1),
      ];
    const p = P(e);
    let i = pts.findIndex((q) => Math.hypot((q[0] - p[0]) * b.width, (q[1] - p[1]) * b.height) < 10);
    if (e.button === 2 || e.altKey) {
      if (i >= 0 && (flat || (i > 0 && i < pts.length - 1)))
        up('Curve', (q) => {
          q.curves = { ...q.curves, [k]: pts.filter((_, j) => j !== i) };
        });
      return;
    }
    let base = pts.map((q) => [...q] as [number, number]);
    if (i < 0) {
      base = [...base, p].sort((a, c) => a[0] - c[0]);
      i = base.findIndex((q) => q[0] === p[0] && q[1] === p[1]);
      up('Curve', (q) => {
        q.curves = { ...q.curves, [k]: base };
      });
    }
    const end = !flat && (i === 0 || i === base.length - 1);
    const mv = (z: PointerEvent) => {
        const m = P(z),
          l = base.map((q) => [...q] as [number, number]);
        const lo = i > 0 ? base[i - 1][0] + 0.01 : 0,
          hi = i < base.length - 1 ? base[i + 1][0] - 0.01 : 1;
        l[i] = [end ? clamp(m[0], lo, hi) : clamp(m[0], lo, hi), m[1]];
        up('Curve', (q) => {
          q.curves = { ...q.curves, [k]: l };
        });
      },
      u = () => {
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', u);
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', u);
  };
  return (
    <div className="curves" ref={box}>
      <header>
        <Sel v={k} on={setK} o={CV.map((x) => [x[0], x[1]])} />
        <button
          className="btn xs"
          onClick={() =>
            up('Reset curve', (q) => {
              q.curves = {
                ...q.curves,
                [k]: flat
                  ? []
                  : [
                      [0, 0],
                      [1, 1],
                    ],
              };
            })
          }
        >
          Reset
        </button>
      </header>
      <canvas
        ref={r}
        onPointerDown={down}
        onContextMenu={(e) => e.preventDefault()}
        title="Click to add a point. Right-click a point to remove it."
      />
    </div>
  );
}
function Sec({ c, g }: { c: Clip; g: Grade }) {
  const id = useStore((s) => s.ui.selSecondary),
    s = g.secondaries.find((x) => x.id === id) || g.secondaries[0];
  const us = (n: string, f: (s: Secondary) => void) =>
    up(n, (q) => {
      const x = q.secondaries.find((y) => y.id === s!.id);
      if (x) f(x);
    });
  const pick = () => {
    up('Show selection', (q) => {
      delete q.showMask;
    });
    setUI({
      pickColor: (_x, _y, [r, g2, b]) => {
        const w = [r / 255, g2 / 255, b / 255],
          [R, G, B] = seq().hdr ? sdrToHlg(w) : w,
          a = Math.max(R, G, B),
          i = Math.min(R, G, B),
          d = a - i;
        let h = 0;
        if (d) h = a === R ? ((G - B) / d + 6) % 6 : a === G ? (B - R) / d + 2 : (R - G) / d + 4;
        const st = (d / Math.max(a, 1e-4)) * 100,
          l = (0.2126 * R + 0.7152 * G + 0.0722 * B) * 100;
        up('Pick color range', (q) => {
          const x = q.secondaries.find((y) => y.id === s?.id);
          if (!x) return;
          x.hue = h * 60;
          x.hueW = 24;
          x.satLo = Math.max(0, st - 28);
          x.satHi = Math.min(100, st + 40);
          x.lumLo = Math.max(0, l - 32);
          x.lumHi = Math.min(100, l + 32);
        });
      },
    });
    toast('Click a color in the picture');
  };
  return (
    <div className="secs">
      <header>
        <b>Color selections</b>
        <button
          className="btn xs"
          disabled={g.secondaries.length >= 4}
          onClick={() => {
            const n = defSecondary(g.secondaries.length + 1);
            up(
              'Add color selection',
              (q) => {
                q.secondaries.push(n);
              },
              false,
            );
            setUI({ selSecondary: n.id });
          }}
        >
          Add
        </button>
      </header>
      {!s ? (
        <Empty>Change one color, such as a sky or skin tone, without touching the rest</Empty>
      ) : (
        <>
          <div className="secl">
            {g.secondaries.map((x) => (
              <button key={x.id} className={x.id === s.id ? 'on' : ''} onClick={() => setUI({ selSecondary: x.id })}>
                {x.name}
              </button>
            ))}
          </div>
          <div className="scroll">
            <div className="btns">
              <button className="btn xs" onClick={pick}>
                Pick from picture
              </button>
              <button
                className={`btn xs ${g.showMask === s.id ? 'on' : ''}`}
                onClick={() =>
                  up('Show selection', (q) => {
                    if (q.showMask) delete q.showMask;
                    else q.showMask = s.id;
                  })
                }
              >
                Show selection
              </button>
              <Tog
                v={s.enabled}
                on={(v) =>
                  us('Toggle selection', (x) => {
                    x.enabled = v;
                  })
                }
              />
              <IB
                n="trash"
                s={11}
                t="Delete selection"
                on={() =>
                  up(
                    'Delete selection',
                    (q) => {
                      q.secondaries = q.secondaries.filter((x) => x.id !== s.id);
                      delete q.showMask;
                    },
                    false,
                  )
                }
              />
            </div>
            <div className="huebar" />
            <Sld
              l="Hue"
              v={s.hue}
              on={(v) =>
                us('Hue', (x) => {
                  x.hue = v;
                })
              }
              min={0}
              max={360}
              def={20}
              unit="°"
            />
            <Sld
              l="Hue width"
              v={s.hueW}
              on={(v) =>
                us('Hue width', (x) => {
                  x.hueW = v;
                })
              }
              min={1}
              max={180}
              def={30}
              unit="°"
            />
            <Sld
              l="Saturation from"
              v={s.satLo}
              on={(v) =>
                us('Saturation from', (x) => {
                  x.satLo = v;
                })
              }
              min={0}
              max={100}
              def={15}
            />
            <Sld
              l="Saturation to"
              v={s.satHi}
              on={(v) =>
                us('Saturation to', (x) => {
                  x.satHi = v;
                })
              }
              min={0}
              max={100}
              def={100}
            />
            <Sld
              l="Brightness from"
              v={s.lumLo}
              on={(v) =>
                us('Brightness from', (x) => {
                  x.lumLo = v;
                })
              }
              min={0}
              max={100}
              def={10}
            />
            <Sld
              l="Brightness to"
              v={s.lumHi}
              on={(v) =>
                us('Brightness to', (x) => {
                  x.lumHi = v;
                })
              }
              min={0}
              max={100}
              def={95}
            />
            <Sld
              l="Softness"
              v={s.soft}
              on={(v) =>
                us('Softness', (x) => {
                  x.soft = v;
                })
              }
              min={0}
              max={60}
              def={12}
            />
            <Row l="Area">
              <Tog
                v={s.invert}
                on={(v) =>
                  us('Invert', (x) => {
                    x.invert = v;
                  })
                }
                l="Everything else"
              />
            </Row>
            {c.masks.length ? (
              <LimitRow
                c={c}
                plain
                v={s.useMask ? s.mask || 'all' : ''}
                on={(v) =>
                  us('Limit to mask', (x) => {
                    x.useMask = !!v;
                    x.mask = v;
                  })
                }
              />
            ) : (
              <p className="note">To affect only one area, add a mask in the Edit workspace, Masks tab.</p>
            )}
            <h5>Change it</h5>
            <Sld
              l="Hue shift"
              v={s.hueShift}
              on={(v) =>
                us('Hue shift', (x) => {
                  x.hueShift = v;
                })
              }
              min={-180}
              max={180}
              def={0}
              unit="°"
            />
            <Sld
              l="Saturation"
              v={s.saturation}
              on={(v) =>
                us('Saturation', (x) => {
                  x.saturation = v;
                })
              }
              min={0}
              max={300}
              def={100}
            />
            <Sld
              l="Exposure"
              v={s.exposure}
              on={(v) =>
                us('Exposure', (x) => {
                  x.exposure = v;
                })
              }
              min={-3}
              max={3}
              step={0.01}
              def={0}
            />
            <Sld
              l="Warmth"
              v={s.temp}
              on={(v) =>
                us('Warmth', (x) => {
                  x.temp = v;
                })
              }
              min={-100}
              max={100}
              def={0}
            />
            <Sld
              l="Contrast"
              v={s.contrast}
              on={(v) =>
                us('Contrast', (x) => {
                  x.contrast = v;
                })
              }
              min={-90}
              max={100}
              def={0}
            />
          </div>
        </>
      )}
    </div>
  );
}
export async function loadLut(): Promise<string | null> {
  const f = await call('dlg:open', {
    title: 'Load LUT',
    properties: ['openFile'],
    filters: [{ name: 'Cube LUT', extensions: ['cube'] }],
  });
  if (!f[0]) return null;
  try {
    const l = parseCube(await call('fs:read', f[0]), f[0].split(/[\\/]/).pop()!);
    edit('Load LUT', (p) => {
      p.luts[l.id] = l;
    });
    return l.id;
  } catch (e: any) {
    toast(e.message, 'error');
    return null;
  }
}
let copied: Grade | null = null;
function MatchBtn({ c }: { c: Clip }) {
  const r = useStore((s) => s.ui.matchRef);
  return (
    <button
      className="btn xs"
      title="Copy the look of one shot to others"
      onClick={(e) =>
        setUI({
          menu: {
            x: e.clientX,
            y: e.clientY,
            items: [
              {
                label: 'Use this shot as the reference',
                checked: r === c.id,
                on: () => {
                  setUI({ matchRef: c.id });
                  toast('Reference set. Select other shots, then choose Match again.', 'ok');
                },
              },
              {
                label: 'Match selected shots to the reference',
                disabled: !r || (ui().sel.length < 2 && r === c.id),
                on: () => void matchShots(ui().sel, r!),
              },
              {
                label: 'Match gently (half strength)',
                disabled: !r || (ui().sel.length < 2 && r === c.id),
                on: () => void matchShots(ui().sel, r!, 0.5),
              },
            ],
          },
        })
      }
    >
      Match
    </button>
  );
}
export function ColorPanel() {
  const c = useSel('video'),
    luts = useStore((s) => s.project.luts);
  if (!c)
    return (
      <div className="colorp">
        <Empty>Select a clip on the timeline to grade it</Empty>
      </div>
    );
  const g = c.grade || defGrade(),
    P = (p: any) => <PRow c={{ ...c, grade: g }} get={pg} {...p} />;
  return (
    <div
      className="colorp"
      onPointerDownCapture={() => {
        if (!c.grade) C.ensureGrade();
      }}
    >
      <div className="cprim scroll">
        <header>
          <b>Adjust</b>
          <Tog
            v={g.enabled}
            on={(v) =>
              up('Toggle grade', (q) => {
                q.enabled = v;
              })
            }
            l="On"
          />
          <button
            className="btn xs"
            onClick={() => {
              copied = deep(g);
              toast('Grade copied', 'ok');
            }}
          >
            Copy
          </button>
          <button
            className="btn xs"
            disabled={!copied}
            onClick={() =>
              copied &&
              patchClips(
                'Paste grade',
                ui().sel,
                (q) => {
                  q.grade = deep(copied!);
                },
                false,
              )
            }
          >
            Paste
          </button>
          <MatchBtn c={c} />
          <button
            className="btn xs"
            onClick={() =>
              patchClips(
                'Reset grade',
                ui().sel,
                (q) => {
                  q.grade = defGrade();
                },
                false,
              )
            }
          >
            Reset
          </button>
        </header>
        <LimitRow
          c={c}
          v={g.mask}
          inv={g.maskInvert}
          on={(v, i) =>
            up(
              'Limit grade',
              (q) => {
                q.mask = v;
                q.maskInvert = i || undefined;
              },
              false,
            )
          }
        />
        <P l="Exposure" k="exposure" min={-4} max={4} step={0.01} def={0} />
        <P l="Contrast" k="contrast" min={-100} max={100} def={0} />
        <P l="Highlights" k="highlights" min={-100} max={100} def={0} />
        <P l="Shadows" k="shadows" min={-100} max={100} def={0} />
        <P l="Whites" k="whites" min={-100} max={100} def={0} />
        <P l="Blacks" k="blacks" min={-100} max={100} def={0} />
        <P l="Temperature" k="temp" min={-100} max={100} def={0} />
        <P l="Tint" k="tint" min={-100} max={100} def={0} />
        <P l="Saturation" k="saturation" min={0} max={200} def={100} />
        <P l="Vibrance" k="vibrance" min={-100} max={100} def={0} />
        <P l="Hue" k="hue" min={-180} max={180} def={0} unit="°" />
        <Row l="LUT">
          <select
            value={g.lut || ''}
            onChange={async (e) => {
              let v: string | null = e.target.value;
              if (v === '+') v = await loadLut();
              if (v === null) return;
              up(
                'LUT',
                (q) => {
                  if (v) q.lut = v;
                  else delete q.lut;
                },
                false,
              );
            }}
          >
            <option value="">None</option>
            {Object.values(luts).map((l) => (
              <option key={l.id} value={l.id}>
                {l.name}
              </option>
            ))}
            <option value="+">Load .cube file…</option>
          </select>
        </Row>
        {g.lut && (
          <Sld
            l="LUT strength"
            v={g.lutMix}
            on={(v) =>
              up('LUT strength', (q) => {
                q.lutMix = v;
              })
            }
            min={0}
            max={100}
            def={100}
            unit="%"
          />
        )}
      </div>
      <div className="wheels">
        <WheelUI n="lift" l="Shadows" w={g.primary.lift} />
        <WheelUI n="gamma" l="Midtones" w={g.primary.gamma} />
        <WheelUI n="gain" l="Highlights" w={g.primary.gain} />
        <WheelUI n="offset" l="Offset" w={g.primary.offset} />
      </div>
      <Curves g={g} />
      <Sec c={c} g={g} />
    </div>
  );
}
export function Looks() {
  const c = useSel('video'),
    cp = useStore((s) => s.project.colorPresets);
  const app = (g: Grade) => {
    if (!ui().sel.length) return toast('Select a clip first');
    patchClips(
      'Apply look',
      ui().sel,
      (q) => {
        q.grade = deep(g);
      },
      false,
    );
  };
  const sw = (g: Grade) => {
    const p = g.primary,
      h = (w: Wheel, l: number) => {
        const a = (Math.atan2(w.y, w.x) * 180) / Math.PI,
          m = Math.hypot(w.x, w.y),
          t = Number(p.temp) / 100;
        return `hsl(${m > 0.03 ? a : t > 0 ? 34 : 215} ${Math.min(70, ((m * 180 + Math.abs(t) * 90) * Number(p.saturation)) / 100)}% ${l}%)`;
      };
    return `linear-gradient(100deg, ${h(p.lift, 16)}, ${h(p.gamma, 45)}, ${h(p.gain, 78)})`;
  };
  return (
    <div className="panel lib">
      <div className="tabs">
        <button className="on">Looks</button>
      </div>
      <div className="scroll pad">
        <div className="cat">
          <h4>Included</h4>
          <div className="tgrid">
            {LOOKS.map((l) => (
              <button key={l.name} className="tcard look" onClick={() => app(l.grade)}>
                <div style={{ background: sw(l.grade) }} />
                <span>{l.name}</span>
              </button>
            ))}
          </div>
        </div>
        <div className="cat">
          <h4>Saved in this project</h4>
          <div className="tgrid">
            {cp.map((l) => (
              <button
                key={l.id}
                className="tcard look"
                onClick={() => app(l.grade)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setUI({
                    menu: {
                      x: e.clientX,
                      y: e.clientY,
                      items: [
                        {
                          label: 'Delete look',
                          danger: true,
                          on: () =>
                            edit('Delete look', (p) => {
                              p.colorPresets = p.colorPresets.filter((x) => x.id !== l.id);
                            }),
                        },
                      ],
                    },
                  });
                }}
              >
                <div style={{ background: sw(l.grade) }} />
                <span>{l.name}</span>
              </button>
            ))}
          </div>
          <button
            className="btn"
            disabled={!c?.grade}
            onClick={() =>
              setUI({
                dialog: {
                  type: 'rename',
                  data: {
                    title: 'Save look',
                    value: 'My look',
                    go: (v: string) => {
                      const g = deep(c!.grade!);
                      edit('Save look', (p) => {
                        p.colorPresets.push({ id: uid(), name: v, grade: g });
                      });
                    },
                  },
                },
              })
            }
          >
            Save current grade
          </button>
        </div>
      </div>
    </div>
  );
}

type Kind = 'wave' | 'parade' | 'vector' | 'hist';
export function Scopes() {
  return (
    <div className="panel scopes">
      <Scope init="parade" id="1" />
      <Scope init="vector" id="2" />
    </div>
  );
}
function Scope({ init, id }: { init: Kind; id: string }) {
  const [k, set] = useState<Kind>(() => (localStorage.getItem('scope' + id) as Kind) || init),
    r = useRef<HTMLCanvasElement>(null),
    kr = useRef(k);
  kr.current = k;
  useEffect(() => {
    let last = 0,
      buf: Uint8Array | null = null,
      dead = false;
    const W = 256,
      H = 144;
    const draw = () => {
      const c = r.current;
      if (!c || !buf) return;
      const cw = c.clientWidth,
        chh = c.clientHeight;
      if (!cw || !chh) return;
      if (c.width !== cw || c.height !== chh) {
        c.width = cw;
        c.height = chh;
      }
      const g = c.getContext('2d')!,
        d = buf,
        K = kr.current;
      g.globalCompositeOperation = 'source-over';
      g.fillStyle = '#161616';
      g.fillRect(0, 0, cw, chh);
      const im = g.createImageData(cw, chh),
        px = im.data;
      for (let i = 0; i < px.length; i += 4) {
        px[i] = px[i + 1] = px[i + 2] = 22;
        px[i + 3] = 255;
      }
      const add = (x: number, y: number, a: number, b: number, z: number) => {
        x |= 0;
        y |= 0;
        if (x < 0 || y < 0 || x >= cw || y >= chh) return;
        const i = (y * cw + x) * 4;
        px[i] = Math.min(255, px[i] + a);
        px[i + 1] = Math.min(255, px[i + 1] + b);
        px[i + 2] = Math.min(255, px[i + 2] + z);
      };
      const M = 13,
        HH = chh - 2 * M;
      if (K === 'wave') {
        const sc = cw / W,
          n = Math.max(1, Math.ceil(sc)),
          v = 46 / n + 10;
        for (let y = 0; y < H; y++)
          for (let x = 0; x < W; x++) {
            const i = (y * W + x) * 4,
              l = 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
            for (let q = 0; q < n; q++) add(x * sc + q, M + HH - (l / 255) * HH, v * 0.8, v, v * 0.8);
          }
      } else if (K === 'parade') {
        const w3 = (cw - 8) / 3;
        for (let ch = 0; ch < 3; ch++) {
          const n = Math.max(1, Math.ceil(w3 / W)),
            v = 60;
          for (let y = 0; y < H; y++)
            for (let x = 0; x < W; x++) {
              const l = d[(y * W + x) * 4 + ch];
              for (let q = 0; q < n; q++)
                add(
                  ch * (w3 + 4) + (x * w3) / W + q,
                  M + HH - (l / 255) * HH,
                  ch === 0 ? v : 10,
                  ch === 1 ? v : 10,
                  ch === 2 ? v * 1.3 : 10,
                );
            }
        }
      } else if (K === 'vector') {
        const R = Math.min(cw, chh) / 2 - M,
          cx = cw / 2,
          cy = chh / 2;
        for (let i = 0; i < d.length; i += 4) {
          const a = d[i] / 255,
            b = d[i + 1] / 255,
            z = d[i + 2] / 255,
            y = 0.2126 * a + 0.7152 * b + 0.0722 * z,
            u = (z - y) / 1.8556,
            v = (a - y) / 1.5748;
          add(cx + u * 2 * R, cy - v * 2 * R, 14 + a * 50, 14 + b * 50, 14 + z * 50);
        }
      } else {
        const h = [new Float32Array(256), new Float32Array(256), new Float32Array(256)];
        for (let i = 0; i < d.length; i += 4) for (let q = 0; q < 3; q++) h[q][d[i + q]]++;
        let mx = 1;
        for (const q of h) for (let i = 2; i < 254; i++) mx = Math.max(mx, q[i]);
        for (let x = 0; x < cw; x++) {
          const b = Math.min(255, Math.floor((x / cw) * 256));
          for (let q = 0; q < 3; q++) {
            const t = Math.sqrt(Math.min(1, h[q][b] / mx)) * HH;
            for (let y = 0; y < t; y++) add(x, M + HH - y, q === 0 ? 120 : 8, q === 1 ? 110 : 8, q === 2 ? 140 : 8);
          }
        }
      }
      g.putImageData(im, 0, 0);
      g.strokeStyle = 'rgba(255,255,255,.13)';
      g.fillStyle = '#8a8a8a';
      g.font = '10px "IBM Plex Sans"';
      g.beginPath();
      if (K === 'vector') {
        const R = Math.min(cw, chh) / 2 - M,
          cx = cw / 2,
          cy = chh / 2;
        g.arc(cx, cy, R, 0, 7);
        g.moveTo(cx - R, cy);
        g.lineTo(cx + R, cy);
        g.moveTo(cx, cy - R);
        g.lineTo(cx, cy + R);
        g.moveTo(cx, cy);
        g.lineTo(cx - R * 0.55, cy - R * 0.78);
        g.stroke();
        for (const [n, a, b, z] of [
          ['R', 1, 0, 0],
          ['Y', 1, 1, 0],
          ['G', 0, 1, 0],
          ['C', 0, 1, 1],
          ['B', 0, 0, 1],
          ['M', 1, 0, 1],
        ] as const) {
          const y = 0.2126 * a + 0.7152 * b + 0.0722 * z,
            u = ((z - y) / 1.8556) * 0.75,
            v = ((a - y) / 1.5748) * 0.75;
          g.strokeRect(cx + u * 2 * R - 4, cy - v * 2 * R - 4, 8, 8);
          g.fillText(n, cx + u * 2 * R + 6, cy - v * 2 * R - 5);
        }
      } else {
        if (K !== 'hist')
          for (const v of [0, 25, 50, 75, 100]) {
            const y = M + HH - (v / 100) * HH;
            g.moveTo(0, y);
            g.lineTo(cw, y);
            g.fillText(String(v), 2, y - 2);
          }
        g.stroke();
      }
    };
    const hook = (rt: any, c: any) => {
      const n = performance.now();
      if (n - last < 70) {
        clearTimeout((hook as any).t);
        (hook as any).t = setTimeout(() => views.program?.refresh(), 90);
        return;
      }
      last = n;
      buf = c.read(rt, W, H, '#000000');
      draw();
    };
    let v: any = null;
    const at = () => {
      if (dead) return;
      if (views.program && views.program !== v) {
        v?.hooks.delete(hook);
        v = views.program;
        v.hooks.add(hook);
        v.refresh();
      }
    };
    at();
    const iv = setInterval(at, 500),
      ro = new ResizeObserver(draw);
    ro.observe(r.current!);
    return () => {
      dead = true;
      clearInterval(iv);
      ro.disconnect();
      v?.hooks.delete(hook);
    };
  }, []);
  useEffect(() => {
    try {
      localStorage.setItem('scope' + id, k);
    } catch {
      /* private */
    }
    views.program?.refresh();
  }, [k]);
  return (
    <div className="scope">
      <header>
        <Sel
          v={k}
          on={set}
          o={[
            ['wave', 'Waveform'],
            ['parade', 'RGB parade'],
            ['vector', 'Vectorscope'],
            ['hist', 'Histogram'],
          ]}
        />
      </header>
      <canvas ref={r} />
    </div>
  );
}
void proj;
void Icon;
