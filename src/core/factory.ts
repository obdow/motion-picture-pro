import type {
  AudioFx,
  CaptionStyle,
  Clip,
  ClipAudio,
  Fps,
  Grade,
  Media,
  Param,
  Project,
  Secondary,
  Sequence,
  TextProps,
  TextStyle,
  Track,
  Transform,
} from './types';
import { fpsVal, uid } from './time';
export const defTransform = (): Transform => ({
  x: 0,
  y: 0,
  scale: 100,
  scaleX: 100,
  scaleY: 100,
  rotation: 0,
  tiltX: 0,
  tiltY: 0,
  anchorX: 0,
  anchorY: 0,
  opacity: 100,
  cropL: 0,
  cropT: 0,
  cropR: 0,
  cropB: 0,
  radius: 0,
  flipH: false,
  flipV: false,
  motionBlur: 0,
});
export const defAudio = (): ClipAudio => ({
  gain: 0,
  pan: 0,
  fadeIn: 0,
  fadeOut: 0,
  fx: [],
  preservePitch: true,
  useClean: false,
  channel: 'stereo',
});
const w0 = () => ({ x: 0, y: 0, l: 0 });
export const defGrade = (): Grade => ({
  enabled: true,
  primary: {
    exposure: 0,
    contrast: 0,
    pivot: 0.435,
    temp: 0,
    tint: 0,
    saturation: 100,
    vibrance: 0,
    highlights: 0,
    shadows: 0,
    whites: 0,
    blacks: 0,
    hue: 0,
    lift: w0(),
    gamma: w0(),
    gain: w0(),
    offset: w0(),
  },
  curves: {
    m: [
      [0, 0],
      [1, 1],
    ],
    r: [
      [0, 0],
      [1, 1],
    ],
    g: [
      [0, 0],
      [1, 1],
    ],
    b: [
      [0, 0],
      [1, 1],
    ],
    hueSat: [],
    hueHue: [],
    lumSat: [],
  },
  secondaries: [],
  lutMix: 100,
});
export const defSecondary = (n: number): Secondary => ({
  id: uid(),
  name: `Selection ${n}`,
  enabled: true,
  hue: 20,
  hueW: 30,
  satLo: 15,
  satHi: 100,
  lumLo: 10,
  lumHi: 95,
  soft: 12,
  invert: false,
  exposure: 0,
  saturation: 100,
  hueShift: 0,
  temp: 0,
  contrast: 0,
  useMask: false,
});
export const defTextStyle = (): TextStyle => ({
  font: 'Archivo',
  size: 96,
  weight: 700,
  italic: false,
  color: '#ffffff',
  color2: '#ffd34d',
  gradient: false,
  align: 'center',
  valign: 'middle',
  tracking: 0,
  leading: 1.15,
  upper: false,
  stroke: 0,
  strokeColor: '#000000',
  shadow: 0,
  shadowColor: '#000000',
  shadowX: 0,
  shadowY: 4,
  box: false,
  boxColor: '#000000',
  boxOpacity: 80,
  boxPad: 24,
  boxRadius: 8,
  boxFull: false,
  maxWidth: 85,
});
export const defText = (text = 'Title'): TextProps => ({
  text,
  style: defTextStyle(),
  animIn: 'none',
  animOut: 'none',
  animUnit: 'all',
  animDur: 12,
  stagger: 2,
  posX: 0,
  posY: 0,
});
export const defCaptionStyle = (): CaptionStyle => ({
  ...defTextStyle(),
  size: 64,
  weight: 800,
  stroke: 8,
  maxWidth: 78,
  posY: 84,
  highlight: 'color',
  highlightColor: '#ffd34d',
  anim: 'none',
  wordByWord: false,
});
export function newClip(type: Clip['type'], start: number, dur: number, extra: Partial<Clip> = {}): Clip {
  return {
    id: uid(),
    type,
    name: type,
    start,
    dur,
    srcIn: 0,
    speed: 1,
    reverse: false,
    frameBlend: false,
    enabled: true,
    tf: defTransform(),
    fit: 'fit',
    blend: 'normal',
    effects: [],
    grade: null,
    masks: [],
    audio: defAudio(),
    ...extra,
  };
}
export function newTrack(kind: Track['kind'], name: string): Track {
  return {
    id: uid(),
    kind,
    name,
    muted: false,
    solo: false,
    locked: false,
    target: true,
    height: kind === 'caption' ? 34 : kind === 'video' ? 54 : 48,
    gain: 0,
    pan: 0,
    fx: [],
    duck: { on: false, source: '', amount: 12, threshold: -36, attack: 80, release: 500 },
    clips: [],
    transitions: [],
    ...(kind === 'caption' ? { caption: defCaptionStyle() } : {}),
  };
}
export function newSequence(name: string, width = 1920, height = 1080, fps: Fps = { num: 30, den: 1 }, v = 3, a = 3): Sequence {
  const tracks: Track[] = [];
  for (let i = 1; i <= v; i++) tracks.push(newTrack('video', `V${i}`));
  for (let i = 1; i <= a; i++) tracks.push(newTrack('audio', `A${i}`));
  return {
    id: uid(),
    name,
    width,
    height,
    fps,
    bg: '#000000',
    tracks,
    markers: [],
    masterGain: 0,
    masterFx: [{ id: uid(), type: 'limiter', enabled: true, params: { ceiling: -1, release: 80, drive: 0 } }],
  };
}
export function newProject(name = 'Untitled'): Project {
  const s = newSequence('Sequence 1');
  return {
    app: 'motion-picture-pro',
    version: 1,
    id: uid(),
    name,
    media: {},
    bins: [],
    sequences: { [s.id]: s },
    seqOrder: [s.id],
    active: s.id,
    luts: {},
    colorPresets: [],
  };
}
export const seqDuration = (s: Sequence) =>
  s.tracks.reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.start + c.dur), m), 0);
export const mediaDuration = (p: Project, m: Media) =>
  m.sequenceId && p.sequences[m.sequenceId]
    ? seqDuration(p.sequences[m.sequenceId]) / fpsVal(p.sequences[m.sequenceId].fps)
    : m.duration;
export const COMMON_FPS: { label: string; fps: Fps }[] = [
  { label: '23.976', fps: { num: 24000, den: 1001 } },
  { label: '24', fps: { num: 24, den: 1 } },
  { label: '25', fps: { num: 25, den: 1 } },
  { label: '29.97', fps: { num: 30000, den: 1001 } },
  { label: '30', fps: { num: 30, den: 1 } },
  { label: '50', fps: { num: 50, den: 1 } },
  { label: '59.94', fps: { num: 60000, den: 1001 } },
  { label: '60', fps: { num: 60, den: 1 } },
  { label: '120', fps: { num: 120, den: 1 } },
];
export const snapFps = (f: Fps): Fps => {
  const v = fpsVal(f);
  let b = COMMON_FPS[4].fps,
    d = 1e9;
  for (const c of COMMON_FPS) {
    const x = Math.abs(fpsVal(c.fps) - v);
    if (x < d) {
      d = x;
      b = c.fps;
    }
  }
  return b;
};

export interface FxDef {
  type: string;
  name: string;
  hint: string;
  params: { k: string; label: string; min: number; max: number; def: number; step?: number; unit?: string; log?: boolean }[];
}
export const AUDIO_FX: FxDef[] = [
  {
    type: 'denoise',
    name: 'Noise reduction',
    hint: 'Removes steady hiss, fans and hum',
    params: [
      { k: 'amount', label: 'Amount', min: 0, max: 40, def: 14, unit: 'dB' },
      { k: 'sens', label: 'Sensitivity', min: 0.5, max: 4, def: 1.6, step: 0.05 },
    ],
  },
  {
    type: 'gate',
    name: 'Noise gate',
    hint: 'Silences audio below a level',
    params: [
      { k: 'threshold', label: 'Threshold', min: -80, max: 0, def: -45, unit: 'dB' },
      { k: 'range', label: 'Reduction', min: 0, max: 80, def: 30, unit: 'dB' },
      { k: 'attack', label: 'Attack', min: 0.1, max: 100, def: 4, unit: 'ms' },
      { k: 'release', label: 'Release', min: 5, max: 1000, def: 160, unit: 'ms' },
    ],
  },
  {
    type: 'eq',
    name: 'Equalizer',
    hint: 'Six-band parametric EQ',
    params: [
      { k: 'hp', label: 'Low cut', min: 10, max: 1000, def: 10, unit: 'Hz', log: true },
      { k: 'lsf', label: 'Low freq', min: 30, max: 600, def: 120, unit: 'Hz', log: true },
      { k: 'lsg', label: 'Low', min: -18, max: 18, def: 0, step: 0.1, unit: 'dB' },
      { k: 'p1f', label: 'Low-mid freq', min: 100, max: 4000, def: 400, unit: 'Hz', log: true },
      { k: 'p1g', label: 'Low-mid', min: -18, max: 18, def: 0, step: 0.1, unit: 'dB' },
      { k: 'p1q', label: 'Low-mid Q', min: 0.2, max: 8, def: 1, step: 0.05 },
      { k: 'p2f', label: 'High-mid freq', min: 800, max: 12000, def: 3000, unit: 'Hz', log: true },
      { k: 'p2g', label: 'High-mid', min: -18, max: 18, def: 0, step: 0.1, unit: 'dB' },
      { k: 'p2q', label: 'High-mid Q', min: 0.2, max: 8, def: 1, step: 0.05 },
      { k: 'hsf', label: 'High freq', min: 2000, max: 16000, def: 9000, unit: 'Hz', log: true },
      { k: 'hsg', label: 'High', min: -18, max: 18, def: 0, step: 0.1, unit: 'dB' },
      { k: 'lp', label: 'High cut', min: 1000, max: 22000, def: 22000, unit: 'Hz', log: true },
    ],
  },
  {
    type: 'deess',
    name: 'De-esser',
    hint: 'Softens harsh S sounds',
    params: [
      { k: 'freq', label: 'Frequency', min: 3000, max: 12000, def: 6500, unit: 'Hz', log: true },
      { k: 'threshold', label: 'Threshold', min: -60, max: 0, def: -32, unit: 'dB' },
      { k: 'amount', label: 'Max reduction', min: 0, max: 24, def: 8, unit: 'dB' },
    ],
  },
  {
    type: 'comp',
    name: 'Compressor',
    hint: 'Evens out loud and quiet parts',
    params: [
      { k: 'threshold', label: 'Threshold', min: -60, max: 0, def: -22, unit: 'dB' },
      { k: 'ratio', label: 'Ratio', min: 1, max: 20, def: 3, step: 0.1, unit: ':1' },
      { k: 'attack', label: 'Attack', min: 0.1, max: 200, def: 10, unit: 'ms' },
      { k: 'release', label: 'Release', min: 10, max: 2000, def: 150, unit: 'ms' },
      { k: 'knee', label: 'Knee', min: 0, max: 24, def: 6, unit: 'dB' },
      { k: 'makeup', label: 'Make-up gain', min: 0, max: 30, def: 4, step: 0.1, unit: 'dB' },
    ],
  },
  {
    type: 'reverb',
    name: 'Reverb',
    hint: 'Adds room or hall ambience',
    params: [
      { k: 'size', label: 'Room size', min: 0, max: 100, def: 55, unit: '%' },
      { k: 'damp', label: 'Damping', min: 0, max: 100, def: 45, unit: '%' },
      { k: 'mix', label: 'Mix', min: 0, max: 100, def: 22, unit: '%' },
    ],
  },
  {
    type: 'delay',
    name: 'Echo',
    hint: 'Repeating delay',
    params: [
      { k: 'time', label: 'Time', min: 20, max: 1500, def: 320, unit: 'ms' },
      { k: 'feedback', label: 'Feedback', min: 0, max: 90, def: 30, unit: '%' },
      { k: 'mix', label: 'Mix', min: 0, max: 100, def: 25, unit: '%' },
    ],
  },
  {
    type: 'pitch',
    name: 'Pitch shift',
    hint: 'Raises or lowers pitch',
    params: [{ k: 'semi', label: 'Semitones', min: -12, max: 12, def: 0, step: 0.1 }],
  },
  {
    type: 'limiter',
    name: 'Limiter',
    hint: 'Stops peaks from clipping',
    params: [
      { k: 'ceiling', label: 'Ceiling', min: -12, max: 0, def: -1, step: 0.1, unit: 'dB' },
      { k: 'drive', label: 'Drive', min: 0, max: 24, def: 0, step: 0.1, unit: 'dB' },
      { k: 'release', label: 'Release', min: 10, max: 500, def: 80, unit: 'ms' },
    ],
  },
];
export const newFx = (type: string, over: Record<string, number> = {}): AudioFx => ({
  id: uid(),
  type,
  enabled: true,
  params: { ...Object.fromEntries(AUDIO_FX.find((d) => d.type === type)!.params.map((p) => [p.k, p.def])), ...over },
});
export const VOICE_PRESETS: { name: string; fx: () => AudioFx[] }[] = [
  {
    name: 'Clear voice',
    fx: () => [
      newFx('denoise', { amount: 12 }),
      newFx('eq', { hp: 80, p1f: 320, p1g: -2.5, p2f: 3600, p2g: 2.5, hsg: 1.5 }),
      newFx('deess'),
      newFx('comp', { threshold: -24, ratio: 3.2, makeup: 5 }),
    ],
  },
  {
    name: 'Podcast',
    fx: () => [
      newFx('denoise', { amount: 16 }),
      newFx('eq', { hp: 70, lsg: 2, p1f: 280, p1g: -3, p2g: 2 }),
      newFx('comp', { threshold: -28, ratio: 4, makeup: 8 }),
      newFx('limiter', { ceiling: -1.5 }),
    ],
  },
  {
    name: 'Phone call',
    fx: () => [newFx('eq', { hp: 420, lp: 3200, p2f: 1800, p2g: 6 }), newFx('comp', { threshold: -30, ratio: 8, makeup: 8 })],
  },
  { name: 'Large hall', fx: () => [newFx('reverb', { size: 88, damp: 30, mix: 38 })] },
];
export const paramIsDefault = (p: Param, d: number) => typeof p === 'number' && p === d;
export const normalizeName = (s: string) => s.trim();
