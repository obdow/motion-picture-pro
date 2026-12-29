import { spawn, ChildProcess } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
const exe = process.platform === 'win32' ? '.exe' : '';
export function binDir(): string {
  const c = [
    process.env.RW_FFMPEG_DIR,
    path.join((process as any).resourcesPath || '', 'ffmpeg'),
    path.join(__dirname, '../vendor/win/ffmpeg'),
    path.join(__dirname, '../vendor/ffmpeg'),
  ].filter(Boolean) as string[];
  return c.find((d) => fs.existsSync(path.join(d, 'ffmpeg' + exe))) || '';
}
export const FFMPEG = () => {
  const d = binDir();
  return d ? path.join(d, 'ffmpeg' + exe) : 'ffmpeg';
};
export const FFPROBE = () => {
  const d = binDir();
  return d ? path.join(d, 'ffprobe' + exe) : 'ffprobe';
};
const live = new Set<ChildProcess>();
export function run(bin: string, args: string[], stdin: 'ignore' | 'pipe' = 'ignore') {
  const p = spawn(bin, args, { stdio: [stdin, 'pipe', 'pipe'], windowsHide: true });
  live.add(p);
  p.on('close', () => live.delete(p));
  p.on('error', () => live.delete(p));
  return p;
}
export const low = (p: ChildProcess) => {
  try {
    if (p.pid) os.setPriority(p.pid, os.constants.priority.PRIORITY_BELOW_NORMAL);
  } catch {
    /* not permitted */
  }
};
export const killAll = () =>
  live.forEach((p) => {
    try {
      p.kill('SIGKILL');
    } catch {
      /* gone */
    }
  });
export function capture(bin: string, args: string[], timeout = 60000): Promise<{ code: number; out: Buffer; err: string }> {
  return new Promise((res) => {
    const p = run(bin, args),
      o: Buffer[] = [];
    let e = '';
    const t = setTimeout(() => p.kill('SIGKILL'), timeout);
    p.stdout!.on('data', (d) => o.push(d));
    p.stderr!.on('data', (d) => {
      e = (e + d).slice(-8000);
    });
    p.on('error', (x) => {
      clearTimeout(t);
      res({ code: -1, out: Buffer.alloc(0), err: String(x) });
    });
    p.on('close', (c) => {
      clearTimeout(t);
      res({ code: c ?? -1, out: Buffer.concat(o), err: e });
    });
  });
}
const rat = (s?: string) => {
  const [a, b] = (s || '0/1').split('/').map(Number);
  return { num: a || 0, den: b || 1 };
};
const IMG = /^(png|mjpeg|jpeg|jpg|webp|bmp|tiff|gif|heic|avif|svg|psd|exr|dpx|targa|hdr|jpegxl|jpegxl_anim)$/;
export async function probe(file: string) {
  const r = await capture(FFPROBE(), ['-v', 'error', '-show_format', '-show_streams', '-of', 'json', file]);
  if (r.code !== 0) throw new Error(r.err.trim().split('\n').pop() || 'This file could not be read');
  const j = JSON.parse(r.out.toString()),
    st = fs.statSync(file),
    streams: any[] = j.streams || [];
  const v = streams.find((s) => s.codec_type === 'video' && !s.disposition?.attached_pic),
    as = streams.filter((s) => s.codec_type === 'audio'),
    a = as[0];
  if (!v && !a) throw new Error('No video or audio was found in this file');
  const fmt = j.format?.format_name || '';
  let dur = parseFloat(j.format?.duration || v?.duration || a?.duration || '0') || 0;
  const single = v && !a && (/_pipe|image2/.test(fmt) || (IMG.test(v.codec_name) && !(+v.nb_frames > 1) && dur < 0.2));
  if (!dur && !single) {
    const q = await capture(
        FFMPEG(),
        ['-hide_banner', '-nostdin', '-i', file, '-map', '0:v:0?', '-map', '0:a:0?', '-c', 'copy', '-f', 'null', '-'],
        180000,
      ),
      t = [...q.err.matchAll(/time=(\d+):(\d+):([\d.]+)/g)].pop();
    if (t) dur = +t[1] * 3600 + +t[2] * 60 + +t[3];
  }
  const isGif = v?.codec_name === 'gif' && dur > 0.1;
  let rot = 0;
  for (const s of v?.side_data_list || []) if (s.rotation != null) rot = -Math.round(s.rotation);
  if (v?.tags?.rotate) rot = +v.tags.rotate;
  rot = ((rot % 360) + 360) % 360;
  const sar =
    v?.sample_aspect_ratio && !/^0|^N/.test(v.sample_aspect_ratio) ? v.sample_aspect_ratio.split(':').map(Number) : [1, 1];
  let w = v ? Math.round((v.width * sar[0]) / sar[1]) : 0,
    h = v ? v.height : 0;
  if (rot % 180) [w, h] = [h, w];
  const af = rat(v?.avg_frame_rate),
    rf = rat(v?.r_frame_rate);
  const fps = af.num ? af : rf.num ? rf : { num: 30, den: 1 };
  const pix = v?.pix_fmt || '',
    bits =
      +(v?.bits_per_raw_sample || 0) ||
      (/(\d\d)(le|be)$/.exec(pix)?.[1] ? +/(\d\d)(le|be)$/.exec(pix)![1] : /p010|p210/.test(pix) ? 10 : 8);
  const rgb = /rgb|bgr|gbr|pal8|gray/.test(pix) && !/yuv/.test(pix),
    hd = h >= 720 || w >= 1280;
  return {
    name: path.basename(file),
    path: file,
    kind: single && !isGif ? 'image' : v ? 'video' : 'audio',
    duration: single && !isGif ? 0 : dur,
    width: w,
    height: h,
    fps,
    rotation: rot,
    codec: v?.codec_name || '',
    codecTag: v?.codec_tag_string || '',
    pixFmt: pix,
    bitDepth: bits,
    hasAlpha: /yuva|rgba|bgra|argb|abgr|gbrap|ya8|pal8/.test(pix) || v?.tags?.alpha_mode === '1',
    color: {
      trc: v?.color_transfer && v.color_transfer !== 'unknown' ? v.color_transfer : 'bt709',
      prim: v?.color_primaries && v.color_primaries !== 'unknown' ? v.color_primaries : 'bt709',
      matrix: rgb ? 'bt709' : v?.color_space && v.color_space !== 'unknown' ? v.color_space : hd ? 'bt709' : 'smpte170m',
      range: v?.color_range === 'pc' && !rgb ? 'pc' : 'tv',
    },
    container: fmt,
    hasAudio: !!a,
    audioCodec: a?.codec_name || '',
    channels: a?.channels || 0,
    audioStreams: as.length,
    startTime: Math.max(0, parseFloat(j.format?.start_time || '0') || 0),
    vfr: !!v && Math.abs(af.num / af.den - rf.num / rf.den) / (rf.num / rf.den || 1) > 0.02,
    size: st.size,
    mtime: st.mtimeMs,
  };
}
/** Try each hardware encoder for real; listing them in FFmpeg does not mean the GPU supports them. */
export async function detectEncoders(): Promise<Record<string, boolean>> {
  const names = [
    'h264_nvenc',
    'hevc_nvenc',
    'av1_nvenc',
    'h264_amf',
    'hevc_amf',
    'av1_amf',
    'h264_qsv',
    'hevc_qsv',
    'av1_qsv',
    'libx264',
    'libx265',
    'libsvtav1',
    'prores_ks',
    'dnxhd',
    'libvpx-vp9',
  ];
  const list = (await capture(FFMPEG(), ['-hide_banner', '-encoders'])).out.toString(),
    out: Record<string, boolean> = {};
  const works = async (n: string, pix: string) =>
    (
      await capture(
        FFMPEG(),
        [
          '-hide_banner',
          '-v',
          'error',
          '-f',
          'lavfi',
          '-i',
          'color=black:s=640x360:r=30',
          '-frames:v',
          '10',
          '-pix_fmt',
          pix,
          '-c:v',
          n,
          '-f',
          'null',
          '-',
        ],
        15000,
      )
    ).code === 0;
  await Promise.all(
    names.map(async (n) => {
      if (!new RegExp(`\\b${n}\\b`).test(list)) {
        out[n] = false;
        return;
      }
      if (!/nvenc|amf|qsv/.test(n)) {
        out[n] = true;
        return;
      }
      out[n] = await works(n, 'nv12');
      if (out[n] && /^(hevc|av1)/.test(n)) out[n + '10'] = await works(n, 'p010le');
    }),
  );
  return out;
}
