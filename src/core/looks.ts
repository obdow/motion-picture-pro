import type { CaptionStyle, Clip, Grade } from './types';
import { defCaptionStyle, defGrade, defText, defTextStyle } from './factory';
type DP<T> = { [K in keyof T]?: any };
export const TITLES: { name: string; cat: string; make: () => Partial<Clip> }[] = (() => {
  const t = (name: string, cat: string, text: string, st: DP<ReturnType<typeof defTextStyle>>, x: any = {}) => ({
    name,
    cat,
    make: (): Partial<Clip> => ({ name, text: { ...defText(text), ...x, style: { ...defTextStyle(), ...st } } }),
  });
  return [
    t('Plain title', 'Titles', 'Title', {}),
    t(
      'Bold headline',
      'Titles',
      'BIG HEADLINE',
      { font: 'Anton', weight: 400, size: 190, leading: 1.05, upper: true },
      { animIn: 'rise', animOut: 'rise', animUnit: 'line', animDur: 14, stagger: 4 },
    ),
    t(
      'Cinematic',
      'Titles',
      'The Long Way Home',
      { font: 'Cormorant Garamond', weight: 500, size: 128, tracking: 120, upper: true },
      { animIn: 'blur', animOut: 'fade', animUnit: 'char', animDur: 24, stagger: 2 },
    ),
    t(
      'Pop words',
      'Titles',
      'Watch this next',
      { font: 'Archivo', weight: 900, size: 150, stroke: 10, color: '#ffd34d' },
      { animIn: 'pop', animUnit: 'word', animDur: 10, stagger: 4 },
    ),
    t(
      'Typewriter',
      'Titles',
      'It started with a message…',
      { font: 'IBM Plex Mono', weight: 500, size: 72, align: 'left' },
      { animIn: 'typewriter', stagger: 2, animDur: 1 },
    ),
    t(
      'Gradient',
      'Titles',
      'Season Two',
      { font: 'Archivo', weight: 900, size: 180, gradient: true, color: '#ffffff', color2: '#6fc3df' },
      { animIn: 'slideUp', animOut: 'fade', animUnit: 'char', animDur: 14, stagger: 1 },
    ),
    t(
      'Handwritten',
      'Titles',
      'a little note',
      { font: 'Caveat', weight: 700, size: 170 },
      { animIn: 'fade', animUnit: 'char', animDur: 6, stagger: 2 },
    ),
    t(
      'Name and role',
      'Lower thirds',
      'Jordan Ellis\nField producer',
      {
        size: 54,
        weight: 700,
        align: 'left',
        valign: 'bottom',
        box: true,
        boxColor: '#141414',
        boxOpacity: 86,
        boxPad: 26,
        boxRadius: 4,
        maxWidth: 84,
        leading: 1.25,
      },
      { animIn: 'slideLeft', animOut: 'fade', animUnit: 'line', animDur: 14, stagger: 4, posY: -40 },
    ),
    t(
      'Yellow label',
      'Lower thirds',
      'Lisbon, Portugal',
      {
        size: 50,
        weight: 800,
        color: '#161616',
        align: 'left',
        valign: 'bottom',
        box: true,
        boxColor: '#ffd34d',
        boxOpacity: 100,
        boxPad: 20,
        boxRadius: 0,
        maxWidth: 84,
      },
      { animIn: 'slideUp', animOut: 'fade', animDur: 12, posY: -50 },
    ),
    t(
      'News strip',
      'Lower thirds',
      'Breaking: the update everyone was waiting for',
      {
        size: 46,
        weight: 700,
        align: 'left',
        valign: 'bottom',
        box: true,
        boxFull: true,
        boxColor: '#a3271e',
        boxOpacity: 96,
        boxPad: 26,
        maxWidth: 88,
      },
      { animIn: 'slideUp', animOut: 'slideDown', animDur: 12, posY: 20 },
    ),
    t(
      'Chapter card',
      'Cards',
      'Part one\nGetting started',
      { font: 'Cormorant Garamond', weight: 600, size: 120, leading: 1.2 },
      { animIn: 'fade', animOut: 'fade', animUnit: 'line', animDur: 20, stagger: 10 },
    ),
    t(
      'Quote',
      'Cards',
      '“Say less, show more.”',
      { font: 'Cormorant Garamond', weight: 500, italic: true, size: 110, maxWidth: 70 },
      { animIn: 'fade', animUnit: 'word', animDur: 14, stagger: 3 },
    ),
    t(
      'End card',
      'Cards',
      'Thanks for watching',
      { font: 'Archivo', weight: 800, size: 120, shadow: 30, shadowY: 8 },
      { animIn: 'pop', animDur: 14 },
    ),
  ];
})();
const g = (p: DP<Grade['primary']>, c: DP<Grade['curves']> = {}): Grade => {
  const d = defGrade();
  return { ...d, primary: { ...d.primary, ...p }, curves: { ...d.curves, ...c } };
};
const w = (deg: number, m: number, l = 0) => ({
  x: Math.cos((deg * Math.PI) / 180) * m,
  y: Math.sin((deg * Math.PI) / 180) * m,
  l,
});
export const LOOKS: { name: string; grade: Grade }[] = [
  { name: 'Clean pop', grade: g({ contrast: 14, vibrance: 28, saturation: 104, shadows: 12, whites: 8 }) },
  {
    name: 'Teal and orange',
    grade: g({ contrast: 16, saturation: 112, lift: w(195, 0.22, -0.02), gain: w(28, 0.16), gamma: w(30, 0.06) }),
  },
  {
    name: 'Warm film',
    grade: g(
      { temp: 14, contrast: 10, saturation: 90, highlights: -22, lift: w(20, 0.08, 0.03) },
      {
        m: [
          [0, 0.045],
          [0.25, 0.23],
          [0.75, 0.79],
          [1, 0.965],
        ],
      },
    ),
  },
  {
    name: 'Cool night',
    grade: g({ exposure: -0.55, temp: -30, contrast: 18, saturation: 76, shadows: -14, lift: w(225, 0.16) }),
  },
  {
    name: 'Faded print',
    grade: g(
      { contrast: -12, saturation: 74, lift: w(200, 0.05, 0.12), highlights: -28 },
      {
        m: [
          [0, 0.09],
          [0.5, 0.52],
          [1, 0.93],
        ],
      },
    ),
  },
  { name: 'Bleach bypass', grade: g({ contrast: 42, saturation: 42, highlights: 12, blacks: -10 }) },
  { name: 'Golden hour', grade: g({ temp: 34, tint: 4, exposure: 0.12, vibrance: 24, highlights: -18, gain: w(40, 0.14) }) },
  { name: 'Silver mono', grade: g({ saturation: 0, contrast: 26, shadows: 10, whites: 12 }) },
  { name: 'Forest', grade: g({ temp: -4, tint: -16, saturation: 86, contrast: 12, lift: w(150, 0.1), gain: w(48, 0.08) }) },
  { name: 'Neon', grade: g({ contrast: 24, saturation: 138, lift: w(255, 0.24, -0.02), gain: w(318, 0.12) }) },
];
const cs = (o: DP<CaptionStyle>): CaptionStyle => ({ ...defCaptionStyle(), ...o });
export const CAPTION_LOOKS: { name: string; style: CaptionStyle }[] = [
  {
    name: 'Creator yellow',
    style: cs({ font: 'Archivo', weight: 900, size: 72, stroke: 10, highlight: 'color', anim: 'pop', posY: 72, maxWidth: 70 }),
  },
  {
    name: 'Boxed word',
    style: cs({
      font: 'Archivo',
      weight: 800,
      size: 68,
      stroke: 6,
      highlight: 'box',
      highlightColor: '#d6483c',
      posY: 72,
      maxWidth: 70,
    }),
  },
  {
    name: 'Clean subtitle',
    style: cs({
      font: 'IBM Plex Sans',
      weight: 500,
      size: 46,
      stroke: 0,
      box: true,
      boxColor: '#000000',
      boxOpacity: 65,
      boxPad: 14,
      boxRadius: 4,
      highlight: 'none',
      posY: 90,
    }),
  },
  {
    name: 'Film subtitle',
    style: cs({ font: 'IBM Plex Sans', weight: 500, size: 48, stroke: 3, highlight: 'none', posY: 90, shadow: 6, shadowY: 2 }),
  },
  {
    name: 'Impact',
    style: cs({
      font: 'Anton',
      weight: 400,
      size: 96,
      upper: true,
      stroke: 12,
      highlight: 'scale',
      highlightColor: '#7be07b',
      posY: 68,
      maxWidth: 74,
    }),
  },
  {
    name: 'Word by word',
    style: cs({
      font: 'Archivo',
      weight: 900,
      size: 80,
      stroke: 9,
      wordByWord: true,
      highlight: 'color',
      highlightColor: '#6fc3df',
      posY: 70,
      maxWidth: 66,
    }),
  },
];
export const FONTS = [
  'Archivo',
  'IBM Plex Sans',
  'IBM Plex Mono',
  'Anton',
  'Cormorant Garamond',
  'Caveat',
  'Bebas Neue',
  'Playfair Display',
  'Oswald',
  'Poppins',
  'Roboto Slab',
  'Permanent Marker',
];
