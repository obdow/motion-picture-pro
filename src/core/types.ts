export type ID = string;
export type Ease = 'linear' | 'hold' | 'ease' | 'easeIn' | 'easeOut' | [number, number, number, number];
export interface Keyframe {
  t: number;
  v: number;
  e: Ease;
}
/** A number, or a list of keyframes. Keyframe times are frames relative to the clip start. */
export type Param = number | { k: Keyframe[] };
export interface Fps {
  num: number;
  den: number;
}

export interface ColorInfo {
  trc: string;
  prim: string;
  matrix: string;
  range: 'tv' | 'pc';
}
export type InputTransform = 'auto' | 'none' | 'hlg' | 'pq' | 'slog3' | 'vlog' | 'logc3' | 'clog3' | 'applelog' | 'dlog' | 'flog';

export interface Media {
  id: ID;
  name: string;
  kind: 'video' | 'audio' | 'image' | 'sequence' | 'multicam';
  path: string;
  bin: string;
  duration: number;
  width: number;
  height: number;
  fps: Fps;
  rotation: number;
  codec: string;
  pixFmt: string;
  bitDepth: number;
  hasAlpha: boolean;
  color: ColorInfo;
  container: string;
  hasAudio: boolean;
  audioCodec: string;
  channels: number;
  audioStreams: number;
  audioStream: number;
  startTime: number;
  vfr: boolean;
  size: number;
  mtime: number;
  sequenceId?: ID;
  inputTransform: InputTransform;
  inputLut?: ID;
  markIn?: number;
  markOut?: number;
  transcript?: Transcript;
  derivedFrom?: ID;
  offline?: boolean;
  /** Multicam angle labels, in track order */ angles?: string[];
  /** Beats of a song, in seconds */ beats?: { t: number[]; bpm: number };
  /** Who speaks when: start, end, speaker index */ speakers?: { segs: [number, number, number][]; names: string[] };
  /** Finished person cut-outs, by source range */ mattes?: { a: number; b: number; path: string }[];
}
export interface Word {
  t0: number;
  t1: number;
  w: string;
}
export interface Transcript {
  model: string;
  words: Word[];
}

export interface Transform {
  x: Param;
  y: Param;
  scale: Param;
  scaleX: Param;
  scaleY: Param;
  rotation: Param;
  tiltX: Param;
  tiltY: Param;
  anchorX: Param;
  anchorY: Param;
  opacity: Param;
  cropL: Param;
  cropT: Param;
  cropR: Param;
  cropB: Param;
  radius: Param;
  flipH: boolean;
  flipV: boolean;
  motionBlur: number;
}
export type Fit = 'fit' | 'fill' | 'stretch' | 'native';
export type Blend =
  | 'normal'
  | 'multiply'
  | 'screen'
  | 'overlay'
  | 'darken'
  | 'lighten'
  | 'dodge'
  | 'burn'
  | 'hardlight'
  | 'softlight'
  | 'difference'
  | 'exclusion'
  | 'add'
  | 'subtract'
  | 'hue'
  | 'saturation'
  | 'color'
  | 'luminosity';

export interface Effect {
  /** Only change what is inside this mask, or 'all' */ mask?: ID | 'all';
  maskInvert?: boolean;
  id: ID;
  type: string;
  enabled: boolean;
  params: Record<string, Param | string | boolean>;
}
export interface MaskPoint {
  x: number;
  y: number;
  ix: number;
  iy: number;
  ox: number;
  oy: number;
}
export type MaskType = 'rect' | 'ellipse' | 'path' | 'linear' | 'brush' | 'magic' | 'color' | 'luma';
/** One brush stroke. Size and points are percentages of the picture, hard is 0 to 1. */
export interface Stroke {
  s: number;
  hard: number;
  erase?: boolean;
  p: number[];
}
/** Clicks on one frame of the source. m is the resulting shape, 256 x 256 bits. */
export interface Prompt {
  t: number;
  pts: { x: number; y: number; l: 0 | 1 | 2 | 3 }[];
  level?: number;
  base?: string;
  m?: string;
}
export interface Selection {
  prompts: Prompt[];
  quality: 'fast' | 'best';
  path?: string;
  a: number;
  b: number;
  /** Only one frame has been selected so far */ still?: boolean;
  /** Clicks changed since it last followed */ stale?: boolean;
  /** How closely the edge follows the picture */ snap: number;
}
export interface Range {
  hue: number;
  hueW: number;
  satLo: number;
  satHi: number;
  lumLo: number;
  lumHi: number;
  soft: number;
}
export interface Mask {
  name?: string;
  /** cut: hides everything outside it. limit: only used by effects and color. Older projects leave this out. */ use?:
    'cut' | 'limit';
  expand?: Param;
  radius?: Param;
  shapes?: { t: number; p: MaskPoint[] }[];
  strokes?: Stroke[];
  sel?: Selection;
  range?: Range;
  id: ID;
  type: MaskType;
  invert: boolean;
  mode: 'add' | 'subtract' | 'intersect';
  enabled: boolean;
  x: Param;
  y: Param;
  w: Param;
  h: Param;
  rotation: Param;
  feather: Param;
  opacity: Param;
  points: MaskPoint[];
}
export interface Wheel {
  x: number;
  y: number;
  l: number;
}
export type CurvePts = [number, number][];
export interface Primary {
  exposure: Param;
  contrast: Param;
  pivot: Param;
  temp: Param;
  tint: Param;
  saturation: Param;
  vibrance: Param;
  highlights: Param;
  shadows: Param;
  whites: Param;
  blacks: Param;
  hue: Param;
  lift: Wheel;
  gamma: Wheel;
  gain: Wheel;
  offset: Wheel;
}
export interface Secondary {
  id: ID;
  name: string;
  enabled: boolean;
  hue: number;
  hueW: number;
  satLo: number;
  satHi: number;
  lumLo: number;
  lumHi: number;
  soft: number;
  invert: boolean;
  exposure: number;
  saturation: number;
  hueShift: number;
  temp: number;
  contrast: number;
  useMask: boolean;
  /** Which mask, or every one that limits */ mask?: ID | 'all';
}
export interface Grade {
  enabled: boolean;
  primary: Primary;
  curves: { m: CurvePts; r: CurvePts; g: CurvePts; b: CurvePts; hueSat: CurvePts; hueHue: CurvePts; lumSat: CurvePts };
  secondaries: Secondary[];
  lut?: ID;
  lutMix: number;
  showMask?: ID;
  /** Limit the whole grade */ mask?: ID | 'all';
  maskInvert?: boolean;
}
export type TextAnim = 'none' | 'fade' | 'slideUp' | 'slideDown' | 'slideLeft' | 'pop' | 'typewriter' | 'blur' | 'rise' | 'spin';
export interface TextStyle {
  font: string;
  size: number;
  weight: number;
  italic: boolean;
  color: string;
  color2: string;
  gradient: boolean;
  align: 'left' | 'center' | 'right';
  valign: 'top' | 'middle' | 'bottom';
  tracking: number;
  leading: number;
  upper: boolean;
  stroke: number;
  strokeColor: string;
  shadow: number;
  shadowColor: string;
  shadowX: number;
  shadowY: number;
  box: boolean;
  boxColor: string;
  boxOpacity: number;
  boxPad: number;
  boxRadius: number;
  boxFull: boolean;
  maxWidth: number;
}
export interface TextProps {
  text: string;
  style: TextStyle;
  animIn: TextAnim;
  animOut: TextAnim;
  animUnit: 'all' | 'line' | 'word' | 'char';
  animDur: number;
  stagger: number;
  posX: number;
  posY: number;
}
export interface ShapeProps {
  shape: 'rect' | 'ellipse' | 'line' | 'arrow' | 'star' | 'triangle';
  fill: string;
  stroke: string;
  strokeW: number;
  w: number;
  h: number;
  radius: number;
  fillOn: boolean;
}
export interface AudioFx {
  id: ID;
  type: string;
  enabled: boolean;
  params: Record<string, number>;
}
export interface ClipAudio {
  gain: Param;
  pan: Param;
  fadeIn: number;
  fadeOut: number;
  fx: AudioFx[];
  preservePitch: boolean;
  useClean: boolean;
  channel: 'stereo' | 'left' | 'right' | 'mono';
}

/** Person cut-out settings. The cut-out itself is stored on the media. */
export interface Matte {
  on: boolean;
  mode: 'remove' | 'blur' | 'person';
  blur: number;
  edge: number;
  feather: number;
}
/** An object taken out of the picture: a video of what goes in its place, and where. */
export interface Erase {
  on: boolean;
  a: number;
  b: number;
  path: string;
  hole: string;
  from?: ID[];
}
export interface Clip {
  erase?: Erase;
  id: ID;
  type: 'media' | 'text' | 'solid' | 'adjustment' | 'shape' | 'caption';
  mediaId?: ID;
  name: string;
  start: number;
  dur: number;
  srcIn: number;
  speed: Param;
  reverse: boolean;
  frameBlend: boolean;
  linkId?: ID;
  enabled: boolean;
  label?: string;
  tf: Transform;
  fit: Fit;
  blend: Blend;
  effects: Effect[];
  grade: Grade | null;
  masks: Mask[];
  text?: TextProps;
  shape?: ShapeProps;
  color?: string;
  audio: ClipAudio;
  angle?: number;
  words?: Word[];
  matte?: Matte;
}
export interface Transition {
  id: ID;
  type: string;
  dur: number;
  left?: ID;
  right?: ID;
  params: Record<string, number | string>;
}
export interface Ducking {
  on: boolean;
  source: ID | '';
  amount: number;
  threshold: number;
  attack: number;
  release: number;
}
export interface CaptionStyle extends TextStyle {
  highlight: 'none' | 'color' | 'box' | 'scale';
  highlightColor: string;
  anim: 'none' | 'pop' | 'fade';
  posY: number;
  wordByWord: boolean;
}
export interface Track {
  id: ID;
  kind: 'video' | 'audio' | 'caption';
  name: string;
  muted: boolean;
  solo: boolean;
  locked: boolean;
  target: boolean;
  height: number;
  gain: Param;
  pan: number;
  fx: AudioFx[];
  duck: Ducking;
  clips: Clip[];
  transitions: Transition[];
  caption?: CaptionStyle;
}
export interface Marker {
  id: ID;
  t: number;
  dur: number;
  name: string;
  color: string;
  note: string;
}
export interface Sequence {
  id: ID;
  name: string;
  width: number;
  height: number;
  fps: Fps;
  bg: string;
  /** video tracks bottom-to-top, then audio top-to-bottom, captions */
  tracks: Track[];
  markers: Marker[];
  markIn?: number;
  markOut?: number;
  masterGain: number;
  masterFx: AudioFx[];
  multicam?: boolean;
  /** Work in Rec. 2020 HLG so highlights above standard white survive to export. */ hdr?: boolean;
}
export interface Lut {
  id: ID;
  name: string;
  size: number;
  data: string;
  domainMin: [number, number, number];
  domainMax: [number, number, number];
}
export interface Project {
  app: 'motion-picture-pro';
  version: 1;
  id: ID;
  name: string;
  media: Record<ID, Media>;
  bins: string[];
  sequences: Record<ID, Sequence>;
  seqOrder: ID[];
  active: ID;
  luts: Record<ID, Lut>;
  colorPresets: { id: ID; name: string; grade: Grade }[];
}
