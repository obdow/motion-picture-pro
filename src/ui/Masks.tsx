import { useEffect, useRef, useState } from 'react';
import type { Clip, Mask, MaskPoint, MaskType } from '../core/types';
import * as K from '../core/masks';
import * as O from '../core/ops';
import { begin, commit, live, patchClips, playhead, proj, seq, setUI, toast, ui, usePlay, useStore, cancel } from '../core/store';
import { clamp, ev, isAnim } from '../core/time';
import { call } from '../media/library';
import { attachTo, trackMask } from '../media/track';
import { views } from '../render/engine';
import { Empty, Icon, IB, PRow, Row, Section, Seg, Sel, Sld, Tog } from './kit';
const TOOLS: [string, string, MaskType | 'pen' | 'lasso', string][] = [
  ['Rectangle', 'M2 4h12v8H2zm1.500 1.500v5h9v-5z', 'rect', 'A box, with round corners if you like'],
  [
    'Ellipse',
    'M8 3.500c3.600 0 6.500 2 6.500 4.500S11.600 12.500 8 12.500 1.500 10.500 1.500 8 4.400 3.500 8 3.500zM8 5C5.200 5 3 6.300 3 8s2.200 3 5 3 5-1.300 5-3-2.200-3-5-3z',
    'ellipse',
    'A circle or oval',
  ],
  [
    'Pen',
    'M3 13l1-4 6.500-6.500 3 3L7 12zM5.300 9.700l1 1L11.300 5.500l-1-1z',
    'pen',
    'Click points around something. Drag to make curves',
  ],
  [
    'Lasso',
    'M8 2.500c3.600 0 6.500 1.900 6.500 4.300S11.600 11 8 11c-.6 0-1.200 0-1.700-.1C6 12.300 5 13.500 3.400 14l-.5-1.300c1-.3 1.700-1 1.900-2.200C2.800 9.800 1.500 8.400 1.500 6.800c0-2.400 2.900-4.300 6.500-4.300zM8 4C5.200 4 3 5.300 3 6.800s2.200 2.800 5 2.800 5-1.300 5-2.800S10.800 4 8 4z',
    'lasso',
    'Draw around something freehand',
  ],
  [
    'Brush',
    'M13.500 2.500c.9.900-3.700 6.300-5 7.500L7 8.500c1.200-1.300 5.600-6.900 6.500-6zM6 9.400l1.600 1.600c0 1.800-2.600 3-5.600 2.500 1.600-.8 1.200-4 4-4.100z',
    'brush',
    'Paint an area. Hold Alt to erase',
  ],
  [
    'Gradient',
    'M2 3h12v2H2zm0 3.500h12v1.300H2zm0 3h12v.8H2zm0 2.500h12v.4H2z',
    'linear',
    'Fades from one side to the other. Good for skies',
  ],
  [
    'Color range',
    'M8 2c3.300 0 6 2.700 6 6 0 1.700-1.300 2.300-2.700 2.300H10c-1 0-1.200.8-.7 1.500.6.900.2 2.200-1.300 2.200-3.300 0-6-2.700-6-6s2.700-6 6-6zM5 6.300a1.200 1.200 0 1 0 0 2.400 1.200 1.200 0 0 0 0-2.400zm3-2.500a1.200 1.200 0 1 0 0 2.400 1.200 1.200 0 0 0 0-2.400zm3 2.500a1.200 1.200 0 1 0 0 2.400 1.200 1.200 0 0 0 0-2.400z',
    'color',
    'Everything with a similar color',
  ],
  [
    'Brightness',
    'M8 2a6 6 0 1 1 0 12A6 6 0 0 1 8 2zm0 1.500v9a4.500 4.500 0 0 0 0-9z',
    'luma',
    'Only the bright parts, or only the dark ones',
  ],
];
const G = ({ d }: { d: string }) => (
  <svg width={15} height={15} viewBox="0 0 16 16" fill="currentColor" fillRule="evenodd" aria-hidden>
    <path d={d} />
  </svg>
);
const WAND =
  'M9.500 5.500l1 1L3.500 13.500l-1-1zM12 1l.6 1.900L14.500 3.500l-1.900.6L12 6l-.6-1.900L9.500 3.500l1.900-.6zM5 2l.4 1.300 1.300.4-1.300.4L5 5.400l-.4-1.300-1.300-.4 1.300-.4zM13 9l.4 1.300 1.300.4-1.300.4-.4 1.300-.4-1.300-1.300-.4 1.300-.4z';
const USES: [K.Use | 'erase', string][] = [
  ['cut', 'Cut it out'],
  ['hide', 'Hide it'],
  ['blur', 'Blur it'],
  ['mosaic', 'Pixelate it'],
  ['color', 'Change its color'],
  ['blurOut', 'Blur the rest'],
  ['colorOut', 'Change the rest'],
  ['erase', 'Erase it…'],
];
export function MaskIns({ c }: { c: Clip }) {
  const sm = useStore((x) => x.ui.selMask),
    tool = useStore((x) => x.ui.maskTool),
    view = useStore((x) => x.ui.maskView),
    jl = useStore((s) => s.jobs),
    jobs = jl.filter((j) => (j.kind === 'vision' || j.kind === 'select') && j.mediaId === c.mediaId),
    m = c.masks.find((x) => x.id === sm) || c.masks[0],
    md = c.mediaId ? proj().media[c.mediaId] : undefined,
    real = !!md?.path && !md.sequenceId && (md.kind === 'video' || md.kind === 'image'),
    [ren, setRen] = useState<string | null>(null),
    [dr, setDr] = useState<number | null>(null);
  useEffect(() => {
    setUI({ overlay: 'mask', selMask: m?.id || null });
  }, [c.id, c.masks.length]);
  useEffect(
    () => () => {
      if (ui().overlay === 'mask') setUI({ overlay: 'transform' });
      setUI({ maskTool: 'edit', maskView: 'off' });
    },
    [],
  );
  const make = (t: MaskType | 'pen' | 'lasso') => {
      if (t === 'pen' || t === 'lasso') {
        setUI({ overlay: 'mask', maskTool: tool === t ? 'edit' : t });
        return;
      }
      K.addMask(c.id, t);
    },
    big = jobs.find((j) => j.kind === 'vision');
  return (
    <>
      <div className="mtools">
        {real && (
          <button
            className={`magic ${tool === 'magic' && m?.type === 'magic' ? 'on' : ''}`}
            onClick={() => {
              const e = c.masks.find((x) => x.type === 'magic' && !x.sel?.prompts.length);
              if (e) setUI({ selMask: e.id, maskTool: 'magic', overlay: 'mask', maskView: 'tint' });
              else K.addMask(c.id, 'magic');
            }}
          >
            <G d={WAND} />
            <b>Magic select</b>
            <span>Click anything in the picture</span>
          </button>
        )}
        <div className="mgrid">
          {TOOLS.filter((t) => real || (t[2] !== 'color' && t[2] !== 'luma') || c.type === 'adjustment').map(([l, d, t, h]) => (
            <button key={l} title={h} className={tool === t ? 'on' : ''} onClick={() => make(t)}>
              <G d={d} />
              <span>{l}</span>
            </button>
          ))}
        </div>
        {md?.kind === 'video' && real && (
          <div className="btns">
            <button
              className="btn"
              title="Finds every face and follows it"
              onClick={() => setUI({ dialog: { type: 'faces', data: { id: c.id } } })}
            >
              Find faces…
            </button>
            <button className="btn" onClick={() => setUI({ dialog: { type: 'matte', data: { id: c.id } } })}>
              Remove background…
            </button>
          </div>
        )}
      </div>
      {big && (
        <div className="pad" style={{ paddingTop: 0 }}>
          <div className="prog">
            <i style={{ width: `${big.progress * 100}%` }} />
            <span>
              {big.label.split(' in ')[0]}, {Math.round(big.progress * 100)}%
            </span>
            <button className="lnk" onClick={() => void call('vision:stop', big.id)}>
              Cancel
            </button>
          </div>
          {big.note && (
            <p className="note" style={{ margin: 0 }}>
              {big.note}
            </p>
          )}
        </div>
      )}
      {!m && <Empty>A mask picks out part of the picture, so you can cut it out, hide it, or change only that part</Empty>}
      {c.erase && (
        <Section
          t="Erased object"
          right={
            <>
              <Tog
                v={c.erase.on}
                on={(v) =>
                  patchClips(
                    'Erased object',
                    [c.id],
                    (q) => {
                      if (q.erase) q.erase.on = v;
                    },
                    false,
                  )
                }
              />
              <IB
                n="trash"
                s={11}
                t="Bring the object back"
                on={() =>
                  patchClips(
                    'Bring object back',
                    [c.id],
                    (q) => {
                      q.erase = undefined;
                    },
                    false,
                  )
                }
              />
            </>
          }
        >
          <p className="note">
            {c.erase.on ? 'The object is filled in.' : 'The original picture is showing.'} The original file is never changed.
          </p>
        </Section>
      )}
      {c.masks.length > 0 && (
        <div className="mlist">
          {c.masks.map((x, i) => (
            <div
              key={x.id}
              className={`mrow ${x.id === m.id ? 'on' : ''} ${dr === i ? 'fxdrag' : ''}`}
              draggable={ren !== x.id}
              onDragStart={() => setDr(i)}
              onDragEnd={() => setDr(null)}
              onDragOver={(e) => dr != null && e.preventDefault()}
              onDrop={() => {
                if (dr == null || dr === i) return;
                patchClips(
                  'Reorder masks',
                  [c.id],
                  (q) => {
                    const [z] = q.masks.splice(dr, 1);
                    q.masks.splice(i, 0, z);
                  },
                  false,
                );
                setDr(null);
              }}
              onClick={() =>
                setUI({ selMask: x.id, maskTool: x.type === 'magic' ? 'magic' : x.type === 'brush' ? 'brush' : 'edit' })
              }
            >
              <button
                className="ib"
                title={x.enabled ? 'Turn off' : 'Turn on'}
                aria-label={x.enabled ? 'Turn off' : 'Turn on'}
                onClick={(e) => {
                  e.stopPropagation();
                  patchClips(
                    'Toggle mask',
                    [c.id],
                    (q) => {
                      const z = q.masks.find((y) => y.id === x.id)!;
                      z.enabled = !z.enabled;
                    },
                    false,
                  );
                }}
              >
                <Icon n={x.enabled ? 'eye' : 'eyeoff'} s={12} />
              </button>
              {ren === x.id ? (
                <input
                  className="inp"
                  autoFocus
                  defaultValue={K.maskName(c, x)}
                  onFocus={(e) => e.target.select()}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (e.key === 'Enter') (e.target as HTMLElement).blur();
                    if (e.key === 'Escape') setRen(null);
                  }}
                  onBlur={(e) => {
                    const v = e.target.value.trim();
                    setRen(null);
                    if (v)
                      patchClips(
                        'Rename mask',
                        [c.id],
                        (q) => {
                          q.masks.find((y) => y.id === x.id)!.name = v;
                        },
                        false,
                      );
                  }}
                />
              ) : (
                <span onDoubleClick={() => setRen(x.id)} title="Double-click to rename, drag to reorder">
                  {K.maskName(c, x)}
                </span>
              )}
              <em>{usedBy(c, x)}</em>
              <IB n="trash" s={11} t="Delete mask" on={() => K.removeMask(c.id, x.id)} />
            </div>
          ))}
          <Row l="Show mask">
            <Seg
              v={view}
              on={(v) => setUI({ maskView: v, overlay: 'mask' })}
              o={[
                ['off', 'Off'],
                ['tint', 'Tint'],
                ['bw', 'Black and white'],
              ]}
            />
          </Row>
        </div>
      )}
      {m && <One key={m.id} c={c} m={m} />}
    </>
  );
}
const usedBy = (c: Clip, m: Mask) => {
  const l: string[] = [];
  if ((m.use || 'cut') === 'cut') l.push(m.invert ? 'hides' : 'cuts out');
  if (c.effects.some((e) => e.mask === m.id || (e.mask === 'all' && m.use === 'limit'))) l.push('effect');
  if (c.grade?.mask === m.id || c.grade?.secondaries.some((s) => s.useMask && (!s.mask || s.mask === 'all' || s.mask === m.id)))
    l.push('color');
  if (c.erase?.from?.includes(m.id)) l.push('erase');
  return l.join(', ') || 'not used';
};
function One({ c, m }: { c: Clip; m: Mask }) {
  const [sc, setSc] = useState(false),
    get = (q: Clip) => q.masks.find((x) => x.id === m.id),
    up = (n: string, f: (m: Mask) => void, merge = false) =>
      patchClips(
        n,
        [c.id],
        (q) => {
          const x = q.masks.find((y) => y.id === m.id);
          if (x) f(x);
        },
        merge,
      ),
    md = c.mediaId ? proj().media[c.mediaId] : undefined,
    shape = m.type === 'rect' || m.type === 'ellipse' || m.type === 'path',
    geo = shape || m.type === 'linear' || m.type === 'brush',
    br = useStore((s) => s.ui.brush),
    tool = useStore((s) => s.ui.maskTool),
    f = usePlay((p) => (p.playing ? -1 : p.frame));
  const others = seq()
      .tracks.filter((t) => t.kind === 'video' && !t.locked)
      .flatMap((t) => t.clips.filter((x) => x.id !== c.id && x.start < O.end(c) && O.end(x) > c.start)),
    P = (l: string, k: string, a: number, b: number, d: number, u = '%', st = 0.1) => (
      <PRow key={k} c={c} l={l} get={get} k={k} min={a} max={b} step={st} def={d} unit={u} />
    ),
    R = m.range,
    rg = (l: string, k: keyof NonNullable<Mask['range']>, a: number, b: number, d: number, u = '%') => (
      <Sld
        key={k}
        l={l}
        v={R![k]}
        on={(v) =>
          up(
            l,
            (x) => {
              x.range![k] = v;
            },
            true,
          )
        }
        min={a}
        max={b}
        def={d}
        unit={u}
      />
    );
  return (
    <>
      <Section t="Use it to">
        <div className="uses">
          {USES.filter((u) => u[0] !== 'erase' || (md?.kind === 'video' && m.type !== 'color' && m.type !== 'luma'))
            .filter((u) => c.type !== 'adjustment' || u[0] === 'cut')
            .map(([k, l]) => (
              <button
                key={k}
                className="btn xs"
                onClick={() =>
                  k === 'erase'
                    ? setUI({ dialog: { type: 'erase', data: { id: c.id, mask: m.id } } })
                    : K.useMaskFor(c.id, m.id, k)
                }
              >
                {c.type === 'adjustment' ? 'Limit the whole layer' : l}
              </button>
            ))}
        </div>
      </Section>
      {m.type === 'magic' && md && <Magic c={c} m={m} f={f} />}
      <Section t="Mask">
        {m.type === 'brush' && (
          <>
            <Row l="Tool">
              <Seg
                v={tool === 'erase' ? 'erase' : tool === 'brush' ? 'brush' : 'edit'}
                on={(v) => setUI({ maskTool: v, overlay: 'mask' })}
                o={[
                  ['brush', 'Paint'],
                  ['erase', 'Erase'],
                  ['edit', 'Off'],
                ]}
              />
            </Row>
            <Sld
              l="Brush size"
              v={br.s}
              on={(s) => setUI({ brush: { ...br, s } })}
              min={0.3}
              max={60}
              step={0.1}
              def={6}
              unit="%"
              log
            />
            <Sld
              l="Hardness"
              v={br.hard * 100}
              on={(v) => setUI({ brush: { ...br, hard: v / 100 } })}
              min={0}
              max={100}
              def={70}
              unit="%"
            />
            <p className="note">Hold Alt to erase. Press [ and ] to change the size.</p>
          </>
        )}
        {R && (
          <>
            <div className="btns">
              <button
                className={`btn ${tool === 'drop' ? 'on' : ''}`}
                onClick={() => setUI({ maskTool: tool === 'drop' ? 'edit' : 'drop', overlay: 'mask' })}
              >
                Pick from picture
              </button>
            </div>
            <p className="note">Click a color in the picture. Shift+click adds more of it.</p>
            {m.type === 'color' && (
              <>
                <div className="huebar" />
                {rg('Hue', 'hue', 0, 360, 210, '°')}
                {rg('Hue width', 'hueW', 2, 180, 30, '°')}
                {rg('Least color', 'satLo', 0, 100, 15)}
                {rg('Most color', 'satHi', 0, 100, 100)}
              </>
            )}
            {rg('Darkest', 'lumLo', 0, 100, 0)}
            {rg('Brightest', 'lumHi', 0, 100, 100)}
            {rg('Softness', 'soft', 0, 60, 12)}
          </>
        )}
        <Row l="Combine">
          <Sel
            v={m.mode}
            on={(v) =>
              up('Mask mode', (x) => {
                x.mode = v;
              })
            }
            o={[
              ['add', 'Add'],
              ['subtract', 'Subtract'],
              ['intersect', 'Intersect'],
            ]}
          />
          <Tog
            v={m.invert}
            on={(v) =>
              up('Invert mask', (x) => {
                x.invert = v;
              })
            }
            l="Invert"
          />
        </Row>
        {P('Feather', 'feather', 0, 400, shape ? 20 : 0, '')}
        {m.type !== 'linear' &&
          P('Expand', 'expand', m.type === 'magic' || R ? -48 : -200, m.type === 'magic' || R ? 48 : 200, 0, '')}
        {P('Opacity', 'opacity', 0, 100, 100)}
        {m.type === 'rect' && P('Round corners', 'radius', 0, 100, 0)}
        {geo && (
          <>
            {P('Center X', 'x', -50, 150, 50)}
            {P('Center Y', 'y', -50, 150, 50)}
            {m.type !== 'linear' && P('Width', 'w', 1, 200, m.type === 'brush' ? 100 : 40)}
            {P(m.type === 'linear' ? 'Fade length' : 'Height', 'h', 1, 200, m.type === 'brush' ? 100 : 50)}
            {P('Rotation', 'rotation', -180, 180, 0, '°')}
          </>
        )}
        {m.type === 'path' && (
          <>
            <Row l="Animate">
              <Tog v={!!m.shapes} on={(v) => K.animateShape(c.id, m.id, v)} l="Change the shape over time" />
            </Row>
            {m.shapes ? (
              <p className="note">
                {m.shapes.length} shape{m.shapes.length > 1 ? 's' : ''} saved. Move the playhead, then drag the points. The shape
                changes smoothly in between.
                {m.shapes.some((x) => x.t === playhead() - c.start) && m.shapes.length > 1 && (
                  <>
                    {' '}
                    <button
                      className="lnk"
                      onClick={() =>
                        up('Remove shape', (x) => {
                          x.shapes = x.shapes!.filter((q) => q.t !== playhead() - c.start);
                        })
                      }
                    >
                      Remove this one
                    </button>
                  </>
                )}
              </p>
            ) : (
              <p className="note">Double-click an edge to add a point. Alt-click a point to remove it.</p>
            )}
          </>
        )}
      </Section>
      {geo && c.type === 'media' && md?.kind === 'video' && m.type !== 'linear' && (
        <Section t="Motion tracking">
          <p className="note">
            Follows a flat, detailed surface such as a sign or a screen. For people and objects that change shape, use Magic
            select.
          </p>
          <div className="btns">
            <button className="btn" onClick={() => void trackMask(c.id, m.id, clamp(playhead() - c.start, 0, c.dur - 1), -1, sc)}>
              Track backward
            </button>
            <button
              className="btn pri"
              onClick={() => void trackMask(c.id, m.id, clamp(playhead() - c.start, 0, c.dur - 1), 1, sc)}
            >
              Track forward
            </button>
          </div>
          <Row l="Follow size">
            <Tog v={sc} on={setSc} l="Also track size changes" />
          </Row>
          {isAnim(m.x) && others.length > 0 && (
            <Row l="Make follow">
              <Sel
                v=""
                on={(v) => {
                  if (v) {
                    attachTo(c.id, m.id, v);
                    toast('That clip now follows the tracked motion', 'ok');
                  }
                }}
                o={[
                  ['', 'Choose a clip'],
                  ...others.map((x) => [x.id, x.text?.text.split('\n')[0] || x.name] as [string, string]),
                ]}
              />
            </Row>
          )}
        </Section>
      )}
    </>
  );
}
function Magic({ c, m, f }: { c: Clip; m: Mask; f: number }) {
  const tool = useStore((s) => s.ui.maskTool),
    md = proj().media[c.mediaId!],
    s = m.sel!,
    here = K.promptHere(c, md, m),
    full = K.covers(m, c, md),
    busy = useStore((x) => x.jobs.some((j) => j.kind === 'vision' && j.mediaId === c.mediaId)),
    [q, sq] = useState<'fast' | 'best'>(s.quality),
    one = here && here.pts.length === 1 && here.pts[0].l === 1;
  void f;
  return (
    <Section t="Magic select">
      <Row l="Select by">
        <Seg
          v={tool === 'box' ? 'box' : tool === 'magic' ? 'magic' : 'edit'}
          on={(v) => setUI({ maskTool: v, overlay: 'mask' })}
          o={[
            ['magic', 'Clicking'],
            ['box', 'Drawing a box'],
            ['edit', 'Off'],
          ]}
        />
      </Row>
      {!s.prompts.length ? (
        <p className="note">
          Click the thing you want in the picture. If it takes too much, Alt+click the part to leave out. If it takes too little,
          click the missing part.
        </p>
      ) : (
        <>
          {one && (
            <Row l="Selected">
              <Seg
                v={String(here!.level ?? 1)}
                on={(v) => void K.setLevel(c.id, m.id, +v)}
                o={[
                  ['0', 'Part'],
                  ['1', 'Object'],
                  ['2', 'Whole'],
                ]}
              />
            </Row>
          )}
          {here && (
            <div className="btns">
              <button className="btn xs" onClick={() => K.clearHere(c.id, m.id)}>
                Clear clicks on this frame
              </button>
            </div>
          )}
        </>
      )}
      <Sld
        l="Snap to edges"
        v={s.snap}
        on={(v) =>
          patchClips(
            'Snap to edges',
            [c.id],
            (z) => {
              const x = z.masks.find((y) => y.id === m.id);
              if (x?.sel) x.sel.snap = v;
            },
            true,
          )
        }
        min={0}
        max={100}
        def={50}
        unit="%"
      />
      {md.kind === 'video' && s.prompts.length > 0 && (
        <>
          <Row l="Follow">
            <Seg
              v={q}
              on={sq}
              o={[
                ['fast', 'Fast'],
                ['best', 'Best'],
              ]}
            />
          </Row>
          <p className="note">
            {full && !s.stale
              ? 'Done. If it goes wrong somewhere, stop on that frame, click to correct it, and follow again.'
              : s.stale
                ? 'You changed the clicks. Follow again to update the rest of the clip.'
                : 'Only this frame is selected so far. Follow it to cover the whole clip.'}
            {q === 'best' && ' Best takes about three times longer and gives finer edges.'}
          </p>
          <div className="btns">
            <button
              className={`btn ${full && !s.stale ? '' : 'pri'}`}
              disabled={busy}
              onClick={() => void K.followMask(c.id, m.id, q)}
            >
              {full && !s.stale ? 'Follow again' : 'Follow through clip'}
            </button>
          </div>
        </>
      )}
    </Section>
  );
}
/** Which part of the picture an effect or grade changes. */
export function LimitRow({
  c,
  v,
  inv,
  on,
  plain,
}: {
  c: Clip;
  plain?: boolean;
  v?: string;
  inv?: boolean;
  on: (v: string | undefined, inv: boolean) => void;
}) {
  if (!c.masks.length) return null;
  return (
    <Row l="Only change">
      <Sel
        v={v || ''}
        on={(x) => {
          if (x && x !== 'all')
            patchClips(
              'Limit to mask',
              [c.id],
              (q) => {
                const m = q.masks.find((z) => z.id === x);
                if (m && (m.use || 'cut') === 'cut') m.use = 'limit';
              },
              false,
            );
          on(x || undefined, !!inv);
        }}
        o={[
          ['', 'The whole picture'],
          ...c.masks.map((m) => [m.id, K.maskName(c, m)] as [string, string]),
          ...(c.masks.length > 1 ? [['all', 'All masks together'] as [string, string]] : []),
        ]}
      />
      {v && !plain && <Tog v={!!inv} on={(x) => on(v, x)} l="Outside" />}
    </Row>
  );
}

// ---- tools in the picture -----------------------------------------------------------
type XY = [number, number];
const inv3 = (m: number[]) => {
    const [a, b, c, d, e, f, g, h, i] = m,
      A = e * i - f * h,
      B = f * g - d * i,
      C = d * h - e * g,
      D = a * A + b * B + c * C || 1e-9;
    return [
      A / D,
      (c * h - b * i) / D,
      (b * f - c * e) / D,
      B / D,
      (a * i - c * g) / D,
      (c * d - a * f) / D,
      C / D,
      (b * g - a * h) / D,
      (a * e - b * d) / D,
    ];
  },
  app = (m: number[], x: number, y: number): XY => {
    const z = m[6] * x + m[7] * y + m[8];
    return [(m[0] * x + m[1] * y + m[2]) / z, (m[3] * x + m[4] * y + m[5]) / z];
  };
/** Drop points that add nothing to the outline. */
export function simplify(p: XY[], e: number): XY[] {
  if (p.length < 3) return p;
  const [a, b] = [p[0], p[p.length - 1]],
    L = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1e-9;
  let k = 0,
    bd = 0;
  for (let i = 1; i < p.length - 1; i++) {
    const d =
      L < 1e-6
        ? Math.hypot(p[i][0] - a[0], p[i][1] - a[1])
        : Math.abs((b[0] - a[0]) * (a[1] - p[i][1]) - (a[0] - p[i][0]) * (b[1] - a[1])) / L;
    if (d > bd) {
      bd = d;
      k = i;
    }
  }
  return bd > e ? [...simplify(p.slice(0, k + 1), e).slice(0, -1), ...simplify(p.slice(k), e)] : [a, b];
}
/** A free-shape mask from outline points in percent. */
export function pathMask(P: { x: number; y: number; ox: number; oy: number; ix: number; iy: number }[]): Partial<Mask> {
  const X = P.map((p) => p.x),
    Y = P.map((p) => p.y),
    x0 = Math.min(...X),
    x1 = Math.max(...X),
    y0 = Math.min(...Y),
    y1 = Math.max(...Y),
    w = Math.max(0.5, x1 - x0),
    h = Math.max(0.5, y1 - y0),
    cx = (x0 + x1) / 2,
    cy = (y0 + y1) / 2;
  return {
    x: cx,
    y: cy,
    w,
    h,
    feather: 6,
    points: P.map((p) => ({
      x: (p.x - cx) / w,
      y: (p.y - cy) / h,
      ox: p.ox / w,
      oy: p.oy / h,
      ix: p.ix / w,
      iy: p.iy / h,
    })) as MaskPoint[],
  };
}
async function sample(id: string, u: number, v: number): Promise<[number, number, number]> {
  const V = views.program!,
    s = seq(),
    p0 = proj(),
    f = playhead(),
    c = O.find(s, id)!.clip,
    q = {
      ...s,
      tracks: s.tracks.map((t) => ({
        ...t,
        clips: t.clips
          .filter((x) => x.id === id)
          .map((x) => ({ ...x, masks: [], effects: [], grade: null, matte: undefined, blend: 'normal' as const })),
        transitions: [],
      })),
    },
    get = await V.feed.exact(p0, q, f, V.opts()),
    W = 640,
    H = Math.round((640 * s.height) / s.width),
    r = V.comp.sequence(p0, q, f, W, H, get),
    px = V.comp.read(r, W, H, '#000000', false, true);
  V.comp.release(r);
  void c;
  const X = clamp(Math.round(u * W), 2, W - 3),
    Y = clamp(Math.round(v * H), 2, H - 3);
  let R = 0,
    G2 = 0,
    B = 0;
  for (let y = -2; y <= 2; y++)
    for (let x = -2; x <= 2; x++) {
      const o = ((Y + y) * W + X + x) * 4;
      R += px[o];
      G2 += px[o + 1];
      B += px[o + 2];
    }
  return [R / 25 / 255, G2 / 25 / 255, B / 25 / 255];
}
export function rangeFrom([r, g, b]: number[], old: Mask['range'] | null, luma: boolean): NonNullable<Mask['range']> {
  const a = Math.max(r, g, b),
    i = Math.min(r, g, b),
    d = a - i;
  let h = 0;
  if (d > 1e-5) h = (a === r ? ((g - b) / d + 6) % 6 : a === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60;
  const s = (d / Math.max(a, 1e-4)) * 100,
    l = (0.2126 * r + 0.7152 * g + 0.0722 * b) * 100;
  if (luma) {
    const n = { lo: Math.max(0, l - 12), hi: Math.min(100, l + 12) };
    return {
      hue: 0,
      hueW: 180,
      satLo: 0,
      satHi: 100,
      soft: old?.soft ?? 12,
      lumLo: Math.round(old ? Math.min(old.lumLo, n.lo) : n.lo),
      lumHi: Math.round(old ? Math.max(old.lumHi, n.hi) : n.hi),
    };
  }
  if (!old)
    return {
      hue: Math.round(h),
      hueW: s < 12 ? 180 : 22,
      satLo: Math.round(Math.max(0, s - 35)),
      satHi: Math.round(Math.min(100, s + 35)),
      lumLo: Math.round(Math.max(0, l - 30)),
      lumHi: Math.round(Math.min(100, l + 30)),
      soft: 12,
    };
  let e = ((h - old.hue + 540) % 360) - 180,
    hue = old.hue,
    w = old.hueW;
  if (Math.abs(e) * 1 + 8 > w) {
    const lo = Math.min(-w, e - 8),
      hi = Math.max(w, e + 8);
    hue = (old.hue + (lo + hi) / 2 + 360) % 360;
    w = Math.min(180, (hi - lo) / 2);
  }
  return {
    ...old,
    hue: Math.round(hue),
    hueW: Math.round(w),
    satLo: Math.round(Math.min(old.satLo, Math.max(0, s - 12))),
    satHi: Math.round(Math.max(old.satHi, Math.min(100, s + 12))),
    lumLo: Math.round(Math.min(old.lumLo, Math.max(0, l - 10))),
    lumHi: Math.round(Math.max(old.lumHi, Math.min(100, l + 10))),
  };
}
export function MaskTools({ c, M, k, w, h, lf }: { c: Clip; M: number[]; k: number; w: number; h: number; lf: number }) {
  const tool = useStore((s) => s.ui.maskTool),
    br = useStore((s) => s.ui.brush),
    sm = useStore((s) => s.ui.selMask),
    m = c.masks.find((x) => x.id === sm),
    md = c.mediaId ? proj().media[c.mediaId] : undefined,
    [cur, setCur] = useState<XY | null>(null),
    [box, setBox] = useState<[XY, XY] | null>(null),
    [pen, setPen] = useState<{ x: number; y: number; ox: number; oy: number }[]>([]),
    [las, setLas] = useState<XY[]>([]),
    [wait, setWait] = useState<XY | null>(null),
    ref = useRef<SVGRectElement>(null),
    alt = useRef(false),
    [er, setEr] = useState(false);
  const I = inv3(M),
    at = (e: { clientX: number; clientY: number }): XY => {
      const r = ref.current!.getBoundingClientRect();
      return app(I, (e.clientX - r.left) / k, (e.clientY - r.top) / k);
    },
    pt = (x: number, y: number) => app(M, x, y).map((v) => v * k) as XY,
    src = ([x, y]: XY): XY => [clamp(c.tf.flipH ? 1 - x : x, 0, 1), clamp(c.tf.flipV ? 1 - y : y, 0, 1)],
    un = src;
  const drag = (e: React.PointerEvent, mv: (z: PointerEvent) => void, end: (ok: boolean) => void) => {
    e.preventDefault();
    e.stopPropagation();
    const done = (ok: boolean) => {
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', u);
        window.removeEventListener('keydown', x, true);
        end(ok);
      },
      u = () => done(true),
      x = (z: KeyboardEvent) => {
        if (z.key === 'Escape') {
          z.stopPropagation();
          done(false);
        }
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', u);
    window.addEventListener('keydown', x, true);
  };
  const finish = (P: typeof pen) => {
    setPen([]);
    if (P.length < 3) return;
    K.addMask(c.id, 'path', pathMask(P.map((p) => ({ ...p, ix: -p.ox, iy: -p.oy }))));
  };
  useEffect(() => {
    setPen([]);
    setBox(null);
    setLas([]);
  }, [tool, c.id]);
  useEffect(() => {
    const d = (e: KeyboardEvent) => {
        if (e.key === 'Alt') {
          setEr(true);
          if (tool === 'brush' || tool === 'magic') e.preventDefault();
        }
        if ((tool === 'brush' || tool === 'erase') && (e.key === '[' || e.key === ']')) {
          e.preventDefault();
          e.stopPropagation();
          const s = ui().brush.s * (e.key === ']' ? 1.15 : 1 / 1.15);
          setUI({ brush: { ...ui().brush, s: clamp(+s.toFixed(2), 0.3, 60) } });
        }
        if (tool === 'pen' && pen.length) {
          if (e.key === 'Enter') {
            e.preventDefault();
            e.stopPropagation();
            finish(pen);
          }
          if (e.key === 'Escape') {
            e.stopPropagation();
            setPen([]);
          }
          if (e.key === 'Backspace') {
            e.preventDefault();
            e.stopPropagation();
            setPen(pen.slice(0, -1));
          }
        } else if (e.key === 'Escape' && tool !== 'edit') {
          e.stopPropagation();
          setUI({ maskTool: 'edit' });
        }
      },
      u = (e: KeyboardEvent) => {
        if (e.key === 'Alt') {
          setEr(false);
          if (tool === 'brush' || tool === 'magic') e.preventDefault();
        }
      };
    window.addEventListener('keydown', d, true);
    window.addEventListener('keyup', u, true);
    return () => {
      window.removeEventListener('keydown', d, true);
      window.removeEventListener('keyup', u, true);
    };
  }, [tool, pen, c.id]);
  void alt;
  const target = (t: MaskType) => (m?.type === t ? m.id : null);
  const down = (e: React.PointerEvent) => {
    if (e.button) return;
    const p = at(e),
      P: XY = [p[0] * 100, p[1] * 100];
    if (tool === 'magic') {
      e.stopPropagation();
      const l = e.altKey ? 0 : 1,
        id = target('magic') || K.addMask(c.id, 'magic'),
        s = src(p);
      setWait(p);
      void Promise.resolve(K.click(c.id, id, s[0], s[1], l)).finally(() => setWait(null));
      return;
    }
    if (tool === 'box') {
      const id = target('magic') || K.addMask(c.id, 'magic', {}, 'box');
      let b: XY = p;
      drag(
        e,
        (z) => {
          b = at(z);
          setBox([p, b]);
        },
        (ok) => {
          setBox(null);
          if (!ok || Math.hypot(b[0] - p[0], b[1] - p[1]) < 0.01) return;
          const s = src(p),
            q = src(b);
          setWait([(p[0] + b[0]) / 2, (p[1] + b[1]) / 2]);
          void Promise.resolve(K.boxSelect(c.id, id, s[0], s[1], q[0], q[1])).finally(() => setWait(null));
        },
      );
      return;
    }
    if (tool === 'drop' && m?.range) {
      e.stopPropagation();
      const r = ref.current!.getBoundingClientRect(),
        add = e.shiftKey;
      void sample(c.id, (e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height).then((rgb) =>
        patchClips(
          'Pick range',
          [c.id],
          (q) => {
            const x = q.masks.find((y) => y.id === m.id)!;
            x.range = rangeFrom(rgb, add ? x.range! : null, x.type === 'luma');
          },
          false,
        ),
      );
      return;
    }
    if (tool === 'brush' || tool === 'erase') {
      const id = target('brush') || K.addMask(c.id, 'brush'),
        mk = O.find(seq(), c.id)!.clip.masks.find((x) => x.id === id)!,
        r = (ev(mk.rotation, lf) * Math.PI) / 180,
        ar = contentAr(M),
        loc = ([x, y]: XY): XY => {
          const dx = (x - 50 - (ev(mk.x, lf) - 50)) * ar,
            dy = y - 50 - (ev(mk.y, lf) - 50),
            a = (dx * Math.cos(r) + dy * Math.sin(r)) / (ev(mk.w, lf) / 100),
            b = (-dx * Math.sin(r) + dy * Math.cos(r)) / (ev(mk.h, lf) / 100);
          return [a / ar + 50, b + 50];
        },
        erase = tool === 'erase' || e.altKey,
        L = loc(P),
        pts: number[] = [L[0], L[1]],
        B = { ...ui().brush };
      begin(erase ? 'Erase mask' : 'Paint mask');
      const put = () =>
        live((s) => {
          const x = O.find(s, c.id)!.clip.masks.find((y) => y.id === id)!;
          x.strokes = [
            ...(x.strokes || []),
            { s: B.s, hard: B.hard, ...(erase ? { erase } : {}), p: pts.map((v) => +v.toFixed(2)) },
          ];
        });
      put();
      drag(
        e,
        (z) => {
          const q = at(z);
          setCur(q);
          const l = loc([q[0] * 100, q[1] * 100]),
            n = pts.length;
          if (Math.hypot(l[0] - pts[n - 2], l[1] - pts[n - 1]) < Math.max(0.12, B.s * 0.04)) return;
          pts.push(l[0], l[1]);
          put();
        },
        (ok) => (ok ? commit() : cancel()),
      );
      return;
    }
    if (tool === 'lasso') {
      const l: XY[] = [P];
      setLas(l);
      drag(
        e,
        (z) => {
          const q = at(z),
            n: XY = [q[0] * 100, q[1] * 100],
            a = l[l.length - 1];
          if (Math.hypot(n[0] - a[0], n[1] - a[1]) < 0.3) return;
          l.push(n);
          setLas([...l]);
        },
        (ok) => {
          setLas([]);
          if (!ok || l.length < 6) return;
          const mid = l.length >> 1,
            s = [...simplify(l.slice(0, mid + 1), 0.45).slice(0, -1), ...simplify([...l.slice(mid), l[0]], 0.45).slice(0, -1)];
          K.addMask(
            c.id,
            'path',
            pathMask(
              s.map((q, i) => {
                const a = s[(i + s.length - 1) % s.length],
                  b = s[(i + 1) % s.length],
                  la = Math.hypot(q[0] - a[0], q[1] - a[1]),
                  lb = Math.hypot(b[0] - q[0], b[1] - q[1]),
                  t: XY = [(b[0] - a[0]) / (la + lb || 1), (b[1] - a[1]) / (la + lb || 1)];
                return {
                  x: q[0],
                  y: q[1],
                  ox: t[0] * lb * 0.33,
                  oy: t[1] * lb * 0.33,
                  ix: -t[0] * la * 0.33,
                  iy: -t[1] * la * 0.33,
                };
              }),
            ),
          );
        },
      );
      return;
    }
    if (tool === 'pen') {
      e.stopPropagation();
      if (pen.length > 2) {
        const a = pt(pen[0].x / 100, pen[0].y / 100),
          b = pt(p[0], p[1]);
        if (Math.hypot(a[0] - b[0], a[1] - b[1]) < 10) return finish(pen);
      }
      const q = { x: P[0], y: P[1], ox: 0, oy: 0 },
        n = [...pen, q];
      setPen(n);
      drag(
        e,
        (z) => {
          const o = at(z);
          q.ox = o[0] * 100 - q.x;
          q.oy = o[1] * 100 - q.y;
          if (Math.hypot(q.ox, q.oy) < 0.8) q.ox = q.oy = 0;
          setPen([...n]);
        },
        () => 0,
      );
    }
  };
  const here = md && m?.type === 'magic' ? K.promptHere(c, md, m) : null,
    bs = ((br.s / 100) * Math.hypot(M[1], M[4]) * k) / 2,
    cp = cur && pt(cur[0], cur[1]),
    poly = (l: XY[]) =>
      l
        .map((q) =>
          pt(q[0] / 100, q[1] / 100)
            .map((v) => v.toFixed(1))
            .join(),
        )
        .join(' ');
  return (
    <g className="mt">
      {tool !== 'edit' && (
        <rect
          ref={ref}
          className={`cap t-${tool}`}
          data-testid="mask-cap"
          width={w}
          height={h}
          onPointerDown={down}
          onPointerMove={(e) => setCur(at(e))}
          onPointerLeave={() => setCur(null)}
          onDoubleClick={() => tool === 'pen' && finish(pen.slice(0, -1))}
        />
      )}
      {tool !== 'edit' &&
        here?.pts
          .filter((p) => p.l < 2)
          .map((p, i) => {
            const q = pt(...un([p.x, p.y]));
            return (
              <g key={i} className={p.l ? 'plus' : 'minus'} transform={`translate(${q[0]},${q[1]})`}>
                <circle r={7} />
                <path d={p.l ? 'M-3.500 0h7M0-3.500v7' : 'M-3.500 0h7'} />
              </g>
            );
          })}
      {wait && <circle className="wait" cx={pt(...wait)[0]} cy={pt(...wait)[1]} r={14} />}
      {box && (
        <polygon
          className="mb"
          points={[box[0], [box[1][0], box[0][1]], box[1], [box[0][0], box[1][1]]].map((q) => pt(q[0], q[1]).join()).join(' ')}
        />
      )}
      {las.length > 1 && <polyline className="mb" points={poly(las)} />}
      {pen.length > 0 && (
        <g className="penl">
          <path
            d={
              pen
                .map((p, i) => {
                  if (!i) return `M${pt(p.x / 100, p.y / 100)}`;
                  const a = pen[i - 1];
                  return `C${pt((a.x + a.ox) / 100, (a.y + a.oy) / 100)} ${pt((p.x - p.ox) / 100, (p.y - p.oy) / 100)} ${pt(p.x / 100, p.y / 100)}`;
                })
                .join('') + (cur ? `L${pt(cur[0], cur[1])}` : '')
            }
          />
          {pen.map((p, i) => {
            const q = pt(p.x / 100, p.y / 100),
              o = pt((p.x + p.ox) / 100, (p.y + p.oy) / 100),
              n = pt((p.x - p.ox) / 100, (p.y - p.oy) / 100);
            return (
              <g key={i}>
                {p.ox || p.oy ? <line x1={n[0]} y1={n[1]} x2={o[0]} y2={o[1]} /> : null}
                <rect className={i ? '' : 'first'} x={q[0] - 4} y={q[1] - 4} width={8} height={8} />
              </g>
            );
          })}
        </g>
      )}
      {(tool === 'brush' || tool === 'erase') && cp && (
        <>
          <circle className={`bc ${tool === 'erase' || er ? 'e' : ''}`} cx={cp[0]} cy={cp[1]} r={Math.max(2, bs)} />
        </>
      )}
      {m?.type === 'linear' && tool === 'edit' && <Grad c={c} m={m} M={M} k={k} lf={lf} />}
    </g>
  );
}
const contentAr = (M: number[]) => Math.hypot(M[0], M[3]) / (Math.hypot(M[1], M[4]) || 1);
function Grad({ c, m, M, k, lf }: { c: Clip; m: Mask; M: number[]; k: number; lf: number }) {
  const ar = contentAr(M),
    r = (ev(m.rotation, lf) * Math.PI) / 180,
    x = ev(m.x, lf),
    y = ev(m.y, lf),
    l = ev(m.h, lf) / 2,
    d: XY = [(-Math.sin(r) * l) / ar, Math.cos(r) * l],
    n: XY = [(Math.cos(r) * 60) / ar, Math.sin(r) * 60],
    pt = (a: number, b: number) => app(M, a / 100, b / 100).map((v) => v * k) as XY,
    C0 = pt(x, y),
    A = pt(x - d[0], y - d[1]),
    B = pt(x + d[0], y + d[1]),
    ln = (q: number) => [pt(x + d[0] * q - n[0], y + d[1] * q - n[1]), pt(x + d[0] * q + n[0], y + d[1] * q + n[1])];
  const go = (kind: 'move' | 'end') => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const svg = (e.currentTarget as SVGElement).ownerSVGElement!.getBoundingClientRect(),
      I = inv3(M),
      at = (z: { clientX: number; clientY: number }): XY =>
        app(I, (z.clientX - svg.left) / k, (z.clientY - svg.top) / k).map((v) => v * 100) as XY,
      s = at(e);
    begin('Edit gradient');
    const mv = (z: PointerEvent) =>
        live((q) => {
          const t = O.find(q, c.id)!.clip.masks.find((v) => v.id === m.id)!,
            p = at(z);
          if (kind === 'move') {
            set(t, 'x', x + p[0] - s[0], lf);
            set(t, 'y', y + p[1] - s[1], lf);
          } else {
            const dx = (p[0] - x) * ar,
              dy = p[1] - y;
            let a = (Math.atan2(-dx, dy) * 180) / Math.PI;
            if (z.shiftKey) a = Math.round(a / 15) * 15;
            set(t, 'rotation', +a.toFixed(1), lf);
            set(t, 'h', +Math.max(1, Math.hypot(dx, dy) * 2).toFixed(1), lf);
          }
        }),
      up = () => {
        commit();
        window.removeEventListener('pointermove', mv);
        window.removeEventListener('pointerup', up);
      };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  return (
    <g className="grad">
      {[-1, 1].map((q) => {
        const [a, b] = ln(q);
        return <line key={q} className={q < 0 ? 'full' : 'none'} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} />;
      })}
      <line className="ax" x1={A[0]} y1={A[1]} x2={B[0]} y2={B[1]} />
      <circle cx={C0[0]} cy={C0[1]} r={7} className="mv" onPointerDown={go('move')} />
      <circle cx={B[0]} cy={B[1]} r={5} onPointerDown={go('end')} />
    </g>
  );
}
import { setKey } from '../core/time';
const set = (o: any, k: string, v: number, f: number) => {
  o[k] = isAnim(o[k]) ? setKey(o[k], f, v) : v;
};
