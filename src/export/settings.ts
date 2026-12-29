import type { Fps, Project } from '../core/types';
import { fpsVal } from '../core/time';
export type VC =
  | 'h264'
  | 'hevc'
  | 'av1'
  | 'prores'
  | 'prores4444'
  | 'proresxq'
  | 'dnxhr'
  | 'dnxhr444'
  | 'ffv1'
  | 'vp9'
  | 'gif'
  | 'png'
  | 'png16'
  | 'none';
export type AC = 'aac' | 'pcm' | 'opus' | 'mp3' | 'flac' | 'none';
export interface Settings {
  ext: string;
  vc: VC;
  ac: AC;
  encoder: string;
  height: number;
  fps: Fps | null;
  mode: 'quality' | 'bitrate';
  quality: number;
  mbps: number;
  akbps: number;
  lufs: number | null;
  captions: boolean;
  srt: boolean;
  range: boolean;
  tenBit: boolean;
  /** Color resolution. Full color needs the processor and 10-bit. */ chroma?: '420' | '422' | '444';
  /** How hard the encoder works. */ effort?: 'fast' | 'balanced' | 'best';
  /** Only for HDR sequences */ hdr?: 'hlg' | 'pq';
}
const D: Settings = {
  ext: 'mp4',
  vc: 'h264',
  ac: 'aac',
  encoder: 'auto',
  height: 0,
  fps: null,
  mode: 'quality',
  quality: 88,
  mbps: 24,
  akbps: 320,
  lufs: null,
  captions: true,
  srt: false,
  range: false,
  tenBit: false,
};
export const PRESETS: { id: string; name: string; note: string; s: Settings }[] = [
  { id: 'master', name: 'High quality MP4', note: 'H.264, plays everywhere', s: D },
  {
    id: 'max',
    name: 'Maximum quality MP4',
    note: '10-bit H.265. Slow, and very close to perfect',
    s: { ...D, vc: 'hevc', tenBit: true, quality: 97, effort: 'best' },
  },
  { id: 'yt', name: 'YouTube', note: 'H.264, evened to −14 LUFS', s: { ...D, quality: 91, lufs: -14 } },
  {
    id: 'yt4k',
    name: 'YouTube 4K',
    note: '10-bit H.265 at 2160p. Good for 1080p projects too',
    s: { ...D, vc: 'hevc', height: 2160, quality: 88, tenBit: true, lufs: -14 },
  },
  {
    id: 'short',
    name: 'Shorts, Reels, TikTok',
    note: 'H.264 1080p, burned-in captions',
    s: { ...D, height: 1080, mode: 'bitrate', mbps: 20, lufs: -14 },
  },
  {
    id: 'small',
    name: 'Small file',
    note: 'H.265 720p for sharing',
    s: { ...D, vc: 'hevc', height: 720, quality: 58, akbps: 160 },
  },
  { id: 'av1', name: 'AV1', note: 'Smallest at the same quality, 10-bit', s: { ...D, vc: 'av1', tenBit: true, quality: 78 } },
  {
    id: 'hlg',
    name: 'HDR (HLG)',
    note: 'H.265 10-bit, for YouTube HDR and phones',
    s: { ...D, vc: 'hevc', quality: 90, tenBit: true, hdr: 'hlg' },
  },
  {
    id: 'hdr10',
    name: 'HDR10',
    note: 'H.265 10-bit PQ, for TVs. Uses the processor.',
    s: { ...D, vc: 'hevc', quality: 90, tenBit: true, hdr: 'pq', encoder: 'cpu' },
  },
  { id: 'prores', name: 'ProRes 422 HQ', note: 'Editing master, 10-bit', s: { ...D, ext: 'mov', vc: 'prores', ac: 'pcm' } },
  {
    id: 'prores4',
    name: 'ProRes 4444',
    note: 'Full color, keeps transparency',
    s: { ...D, ext: 'mov', vc: 'prores4444', ac: 'pcm' },
  },
  {
    id: 'proresxq',
    name: 'ProRes 4444 XQ',
    note: 'The highest ProRes. Very large',
    s: { ...D, ext: 'mov', vc: 'proresxq', ac: 'pcm' },
  },
  { id: 'dnx', name: 'DNxHR HQX', note: '10-bit, for Avid and Resolve', s: { ...D, ext: 'mov', vc: 'dnxhr', ac: 'pcm' } },
  { id: 'dnx444', name: 'DNxHR 444', note: 'Full color, 10-bit', s: { ...D, ext: 'mov', vc: 'dnxhr444', ac: 'pcm' } },
  {
    id: 'lossless',
    name: 'Lossless archive',
    note: 'FFV1 in MKV. Nothing lost to compression',
    s: { ...D, ext: 'mkv', vc: 'ffv1', ac: 'flac' },
  },
  {
    id: 'webm',
    name: 'WebM',
    note: 'VP9 for websites',
    s: { ...D, ext: 'webm', vc: 'vp9', ac: 'opus', akbps: 160, quality: 74 },
  },
  {
    id: 'gif',
    name: 'Animated GIF',
    note: '480p, no sound',
    s: { ...D, ext: 'gif', vc: 'gif', ac: 'none', height: 480, fps: { num: 15, den: 1 } },
  },
  { id: 'png', name: 'PNG images', note: 'Numbered, with transparency', s: { ...D, ext: 'png', vc: 'png', ac: 'none' } },
  {
    id: 'png16',
    name: 'PNG images, 16-bit',
    note: 'For compositing and grading elsewhere',
    s: { ...D, ext: 'png', vc: 'png16', ac: 'none' },
  },
  { id: 'wav', name: 'WAV audio', note: 'Uncompressed 24-bit sound', s: { ...D, ext: 'wav', vc: 'none', ac: 'pcm' } },
  { id: 'mp3', name: 'MP3 audio', note: '320 kbps', s: { ...D, ext: 'mp3', vc: 'none', ac: 'mp3' } },
];
export function outSize(w: number, h: number, short: number): [number, number] {
  const k = short ? short / Math.min(w, h) : 1;
  return [Math.max(2, Math.round((w * k) / 2) * 2), Math.max(2, Math.round((h * k) / 2) * 2)];
}
/** 4:2:2 and 4:4:4 only exist for H.264 and H.265. */
export const chromaOf = (s: Settings) => (s.vc === 'h264' || s.vc === 'hevc' ? s.chroma || '420' : '420');
export interface Fmt {
  pix: string;
  sub: [number, number];
  hi: boolean;
  alpha: boolean;
  bytes: number;
}
export function pixFor(s: Settings, w: number, h: number): Fmt {
  const n = w * h,
    ch = chromaOf(s);
  if (s.vc === 'dnxhr444' || s.vc === 'ffv1' || ch === '444')
    return { pix: 'yuv444p10le', sub: [1, 1], hi: true, alpha: false, bytes: n * 6 };
  if (ch === '422') return { pix: 'yuv422p10le', sub: [2, 1], hi: true, alpha: false, bytes: n * 4 };
  if (s.vc === 'prores4444' || s.vc === 'proresxq')
    return { pix: 'yuva444p10le', sub: [1, 1], hi: true, alpha: true, bytes: n * 8 };
  if (s.vc === 'prores' || s.vc === 'dnxhr') return { pix: 'yuv422p10le', sub: [2, 1], hi: true, alpha: false, bytes: n * 4 };
  if (s.tenBit && (s.vc === 'hevc' || s.vc === 'av1'))
    return { pix: 'yuv420p10le', sub: [2, 2], hi: true, alpha: false, bytes: n * 3 };
  if (s.vc === 'gif') return { pix: 'yuv420p', sub: [2, 2], hi: false, alpha: false, bytes: n * 1.5 };
  return { pix: 'yuv420p', sub: [2, 2], hi: false, alpha: false, bytes: n * 1.5 };
}
export function pickEncoder(s: Settings, enc: Record<string, boolean>): string {
  const base = { h264: 'h264', hevc: 'hevc', av1: 'av1' }[s.vc as string];
  const cpu: Record<string, string> = {
    h264: 'libx264',
    hevc: 'libx265',
    av1: 'libsvtav1',
    prores: 'prores_ks',
    prores4444: 'prores_ks',
    proresxq: 'prores_ks',
    dnxhr: 'dnxhd',
    dnxhr444: 'dnxhd',
    ffv1: 'ffv1',
    png16: 'png',
    vp9: 'libvpx-vp9',
    gif: 'gif',
    png: 'png',
  };
  const auto = s.encoder === 'auto';
  if (!base || s.encoder === 'cpu' || chromaOf(s) !== '420' || (auto && s.effort === 'best')) return cpu[s.vc];
  const can = (e: string) => enc[e] && (!s.tenBit || s.vc === 'h264' || enc[e + '10']),
    hw = ['nvenc', 'amf', 'qsv'].map((x) => `${base}_${x}`);
  if (!auto) {
    const e = `${base}_${s.encoder}`;
    if (can(e)) return e;
  }
  return hw.find(can) || cpu[s.vc];
}
/** Color tags that players read to show the picture correctly. */
export const colorArgs = (s: Settings): string[] =>
  s.hdr
    ? [
        '-color_range',
        'tv',
        '-colorspace',
        'bt2020nc',
        '-color_primaries',
        'bt2020',
        '-color_trc',
        s.hdr === 'pq' ? 'smpte2084' : 'arib-std-b67',
      ]
    : ['-color_range', 'tv', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709'];
export const hdrOk = (s: Settings) => /hevc|av1|prores|ffv1/.test(s.vc);
/** Above 80 the slider reaches further, up to a picture that cannot be told from the original. */
const reach = (q: number) => Math.max(0, q - 80) * 0.3;
export function videoArgs(s: Settings, e: string, fps: number): string[] {
  const q = s.quality,
    crf = (lo: number, hi: number) =>
      String(Math.max(1, Math.round(hi - ((hi - lo) * q) / 100 - reach(q) * (hi > 100 ? 4 : hi > 45 ? 1.6 : 1)))),
    B = s.mode === 'bitrate',
    rate = ['-b:v', `${s.mbps}M`, '-maxrate', `${s.mbps * 1.5}M`, '-bufsize', `${s.mbps * 2}M`],
    g = ['-g', String(Math.round(fps * 2))],
    ten = s.tenBit && s.vc !== 'h264',
    ch = chromaOf(s),
    E = s.effort || 'balanced',
    by = <T>(a: T, b: T, c: T) => (E === 'fast' ? a : E === 'best' ? c : b);
  const tag = s.vc === 'hevc' && s.ext !== 'mkv' ? ['-tag:v', 'hvc1'] : [];
  if (e === 'libx264')
    return [
      '-c:v',
      e,
      '-preset',
      by('veryfast', 'medium', 'slower'),
      ...(B ? rate : ['-crf', crf(12, 34)]),
      '-profile:v',
      ch === '444' ? 'high444' : ch === '422' ? 'high422' : 'high',
      ...g,
      '-bf',
      by('2', '2', '3'),
      ...by([], [], ['-aq-mode', '3']),
    ];
  if (e === 'libx265')
    return [
      '-c:v',
      e,
      '-preset',
      by('fast', 'medium', 'slow'),
      ...(B ? rate : ['-crf', crf(14, 36)]),
      ...g,
      ...tag,
      '-x265-params',
      `log-level=error${by('', '', ':aq-mode=3')}${s.hdr ? `:colorprim=bt2020:colormatrix=bt2020nc:range=limited:transfer=${s.hdr === 'pq' ? 'smpte2084:hdr10=1:repeat-headers=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50):max-cll=1000,400' : 'arib-std-b67'}` : ''}`,
    ];
  if (e === 'libsvtav1')
    return ['-c:v', e, '-preset', by('9', '7', '4'), ...(B ? ['-b:v', `${s.mbps}M`] : ['-crf', crf(18, 55)]), ...g];
  if (e === 'libvpx-vp9')
    return [
      '-c:v',
      e,
      ...(B ? rate : ['-crf', crf(15, 50), '-b:v', '0']),
      '-row-mt',
      '1',
      '-cpu-used',
      by('5', '3', '1'),
      '-deadline',
      'good',
      ...g,
    ];
  if (/_nvenc$/.test(e))
    return [
      '-c:v',
      e,
      '-preset',
      by('p3', 'p5', 'p7'),
      '-tune',
      'hq',
      '-rc',
      'vbr',
      ...(B ? rate : ['-cq', s.vc === 'av1' ? crf(18, 50) : crf(14, 38), '-b:v', '0']),
      ...by([], [], ['-multipass', 'fullres', '-spatial-aq', '1']),
      ...(ten ? ['-pix_fmt', 'p010le'] : []),
      ...g,
      ...tag,
    ];
  if (/_amf$/.test(e)) {
    const qp = s.vc === 'av1' ? [+crf(40, 180), +crf(44, 188)] : [+crf(13, 36), +crf(15, 38)];
    return [
      '-c:v',
      e,
      '-usage',
      'transcoding',
      '-quality',
      by('speed', 'quality', 'quality'),
      ...(B
        ? ['-rc', 'vbr_peak', ...rate]
        : [
            '-rc',
            'cqp',
            '-qp_i',
            String(qp[0]),
            '-qp_p',
            String(qp[1]),
            ...(s.vc === 'h264' ? ['-qp_b', String(qp[1] + 2)] : []),
          ]),
      ...(ten ? ['-pix_fmt', 'p010le'] : ['-pix_fmt', 'nv12']),
      ...g,
      ...tag,
    ];
  }
  if (/_qsv$/.test(e))
    return [
      '-c:v',
      e,
      '-preset',
      by('fast', 'slow', 'veryslow'),
      ...(B ? rate : ['-global_quality', crf(14, 38)]),
      '-pix_fmt',
      ten ? 'p010le' : 'nv12',
      ...g,
      ...tag,
    ];
  if (e === 'prores_ks')
    return [
      '-c:v',
      e,
      '-profile:v',
      s.vc === 'proresxq' ? '5' : s.vc === 'prores4444' ? '4' : '3',
      '-vendor',
      'apl0',
      ...(s.vc !== 'prores' ? ['-alpha_bits', '16'] : []),
    ];
  if (e === 'ffv1')
    return ['-c:v', e, '-level', '3', '-g', '1', '-slices', '16', '-slicecrc', '1', '-coder', '1', '-context', '1'];
  if (e === 'dnxhd') return ['-c:v', e, '-profile:v', s.vc === 'dnxhr444' ? 'dnxhr_444' : 'dnxhr_hqx'];
  return ['-c:v', e];
}
export const audioArgs = (s: Settings): string[] =>
  ({
    aac: ['-c:a', 'aac', '-b:a', `${s.akbps}k`],
    pcm: ['-c:a', 'pcm_s24le'],
    opus: ['-c:a', 'libopus', '-b:a', `${Math.min(320, s.akbps)}k`],
    mp3: ['-c:a', 'libmp3lame', '-b:a', `${s.akbps}k`],
    flac: ['-c:a', 'flac', '-sample_fmt:a', 's32', '-bits_per_raw_sample:a', '24'],
    none: ['-an'],
  })[s.ac];
export interface ExportJob {
  id: string;
  project: Project;
  seqId: string;
  status: Record<string, { pcm?: string; clean?: string }>;
  from: number;
  to: number;
  s: Settings;
  out: string;
}
export function estimate(s: Settings, w: number, h: number, fps: number, sec: number): number {
  const px = w * h * fps,
    vb =
      s.vc === 'none'
        ? 0
        : s.mode === 'bitrate' && /h264|hevc|av1|vp9/.test(s.vc)
          ? s.mbps * 1e6
          : px *
            (
              {
                h264: 0.028,
                hevc: 0.018,
                av1: 0.014,
                vp9: 0.017,
                prores: 3.55,
                prores4444: 5.3,
                proresxq: 8,
                dnxhr: 3.55,
                dnxhr444: 7,
                ffv1: 11,
                gif: 1.6,
                png: 14,
                png16: 34,
              } as any
            )[s.vc] *
            (/h264|hevc|av1|vp9/.test(s.vc)
              ? 2 ** ((s.quality + reach(s.quality) * 2.2 - 50) / 13) * { '420': 1, '422': 1.2, '444': 1.4 }[chromaOf(s)]
              : 1);
  const ab = s.ac === 'none' ? 0 : s.ac === 'pcm' ? 2.304e6 : s.ac === 'flac' ? 1.3e6 : s.akbps * 1e3;
  return ((vb + ab) * sec) / 8;
}
void fpsVal;
