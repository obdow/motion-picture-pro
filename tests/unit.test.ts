import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => {
  const g = globalThis as any;
  g.Worker ??= class {
    postMessage() {
      /* no worker in tests */
    }
    addEventListener() {
      /* none */
    }
  };
  g.window ??= g;
  g.addEventListener ??= () => 0;
});
import { findBeats } from '../src/audio/worker';
import { cameraPath } from '../src/core/reframe';
import { fromUrl, toUrl } from '../src/core/xmeml';
import { matchCurves } from '../src/core/smart';
import * as O from '../src/core/ops';
import { newProject, newClip, defText } from '../src/core/factory';
import { ev, fpsVal, parseTimecode, setKey, sourceSpan, sourceTime, speedIntegral, timecode } from '../src/core/time';
import { group, nameSpeakers, parseSrt } from '../src/core/captions';
import { parseCube, lutFloats, curveFn } from '../src/render/lut';
import { Limiter, Loudness, Denoise, noisePrint, Eq } from '../src/audio/dsp';
import { toWords } from '../electron/speech';
import type { Media, Project, Sequence } from '../src/core/types';
let seed = Number(process.env.SEED) || 1;
const rnd = () => {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  },
  ri = (a: number, b: number) => a + Math.floor(rnd() * (b - a + 1)),
  pick = <T>(l: T[]) => l[ri(0, l.length - 1)];
const media = (id: string, d: number, kind: any = 'video'): Media => ({
  id,
  name: id,
  kind,
  path: '/' + id,
  bin: '',
  duration: d,
  width: 1920,
  height: 1080,
  fps: { num: 30, den: 1 },
  rotation: 0,
  codec: 'h264',
  pixFmt: 'yuv420p',
  bitDepth: 8,
  hasAlpha: false,
  color: { trc: 'bt709', prim: 'bt709', matrix: 'bt709', range: 'tv' },
  container: 'mov,mp4',
  hasAudio: true,
  audioCodec: 'aac',
  channels: 2,
  audioStreams: 1,
  audioStream: 0,
  startTime: 0,
  vfr: false,
  size: 1,
  mtime: 1,
  inputTransform: 'auto',
});
function check(p: Project, s: Sequence, tag: string) {
  const F = fpsVal(s.fps);
  const ids = new Set<string>();
  for (const t of s.tracks) {
    let e = 0;
    for (const c of t.clips) {
      expect(ids.has(c.id), tag + ' dup id').toBe(false);
      ids.add(c.id);
      expect(Number.isInteger(c.start) && Number.isInteger(c.dur), `${tag} integer ${c.start} ${c.dur}`).toBe(true);
      expect(c.dur, tag + ' dur').toBeGreaterThan(0);
      expect(c.start, `${tag} overlap on ${t.name}`).toBeGreaterThanOrEqual(e);
      e = c.start + c.dur;
      if (c.type === 'media') {
        const m = p.media[c.mediaId!];
        expect(c.srcIn, tag + ' srcIn').toBeGreaterThan(-0.04);
        expect(c.srcIn + sourceSpan(c, F), tag + ' past end').toBeLessThan(m.duration + 0.2);
      }
    }
    for (const x of t.transitions) {
      const l = x.left && t.clips.find((c) => c.id === x.left),
        r = x.right && t.clips.find((c) => c.id === x.right);
      if (x.left) expect(l, tag).toBeTruthy();
      if (x.right) expect(r, tag).toBeTruthy();
      if (l && r) expect(O.end(l), tag).toBe(r.start);
    }
  }
}
describe('smart tools', () => {
  it('finds tempo and beats of a click track', () => {
    const R = 100,
      P = 50,
      on = new Float32Array(3000),
      hit = new Float32Array(3000);
    for (let i = 20; i < 3000; i += P) {
      on[i] = 5;
      hit[i] = 4;
      if (i + 25 < 3000) on[i + 25] = 5;
    }
    const b = findBeats(on, hit, R);
    expect(b.bpm).toBeCloseTo(120, 0);
    for (const t of b.t) expect(Math.abs((t - 0.2) / 0.5 - Math.round((t - 0.2) / 0.5))).toBeLessThan(0.05);
    expect(b.t.length).toBeGreaterThan(55);
  });
  it('camera path follows, stays in range and jumps at cuts', () => {
    const s = Array.from({ length: 51 }, (_, i) => {
      const x = i <= 25 ? 0.2 + i * 0.02 : 0.15;
      return { t: i / 5, f: [[x, 0.3, 0.1, 0.2, 0.9]], m: [0.5, 0.5, 0], cut: 0 } as any;
    });
    const segs = cameraPath(s, [5.1], [0.3, 1], 'auto', 'normal');
    expect(segs.length).toBe(2);
    for (const g of segs)
      for (let t = Math.max(0, g.t0); t < Math.min(10, g.t1); t += 0.1) {
        const [x] = g.at(t);
        expect(x).toBeGreaterThanOrEqual(0.15 - 1e-6);
        expect(x).toBeLessThanOrEqual(0.85 + 1e-6);
      }
    expect(Math.abs(segs[0].at(4.8)[0] - 0.68)).toBeLessThan(0.13);
    expect(Math.abs(segs[1].at(5.4)[0] - 0.15)).toBeLessThan(0.05);
  });
  it('writes and reads Windows paths in timeline files', () => {
    for (const p of ['C:\\Users\\Sam Lee\\Videos\\clip #1 & 50%.mp4', 'D:\\é\\ü.mov', '/home/a b/c.mp4'])
      expect(fromUrl(toUrl(p))).toBe(p);
  });
  it('color matching leaves equal pictures alone', () => {
    const d = new Uint8Array(4 * 4096).map(() => ri(10, 245));
    const k = matchCurves(d, d);
    for (const c of [k.r, k.g, k.b]) for (const [x, y] of c) expect(Math.abs(x - y)).toBeLessThan(0.012);
  });
});
describe('edit operations', () => {
  it('keeps every timeline valid through 12,000 random edits', () => {
    for (let run = 0; run < 60; run++) {
      const p = newProject(),
        s = p.sequences[p.active];
      if (run % 3 === 1) s.fps = { num: 30000, den: 1001 };
      p.media.a = media('a', 20);
      p.media.b = media('b', 7.3);
      p.media.m = media('m', 40, 'audio');
      for (let i = 0; i < 200; i++) {
        const all = O.allClips(s),
          c = all.length ? pick(all) : null,
          L = c ? O.linked(s, [c.id]) : new Set<string>();
        const op = ri(0, 17);
        const T = c ? s.tracks.find((t) => t.clips.includes(c))! : null;
        switch (op) {
          case 0:
          case 1:
            O.placeClips(
              s,
              O.clipsFromMedia(p, s, p.media[pick(['a', 'b', 'm'])], ri(0, 900), rnd() * 3, 3 + rnd() * 4),
              pick(['insert', 'overwrite', 'top'] as const),
            );
            break;
          case 2:
            O.split(s, ri(0, 900));
            break;
          case 3:
            c && O.trimEdge(p, s, c.id, 'in', ri(-90, 90), pick(['normal', 'roll'] as const));
            break;
          case 4:
            c && O.trimEdge(p, s, c.id, 'out', ri(-90, 90), pick(['normal', 'roll'] as const));
            break;
          case 5:
            c && O.rippleTrim(p, s, L, pick(['in', 'out'] as const), ri(-60, 60));
            break;
          case 6:
            c && O.moveClips(s, L, ri(-200, 200), { video: ri(-2, 2), audio: ri(-2, 2) }, rnd() < 0.2);
            break;
          case 7:
            c && O.slip(p, s, c.id, ri(-90, 90));
            break;
          case 8:
            c && O.slide(p, s, c.id, ri(-60, 60));
            break;
          case 9:
            c && O.removeClips(s, L, rnd() < 0.5);
            break;
          case 10: {
            const a = ri(0, 800);
            O.extract(s, a, a + ri(1, 60));
            break;
          }
          case 11:
            c && c.type === 'media' && L.forEach((id) => O.setSpeed(p, s, id, 0.3 + rnd() * 2.5, rnd() < 0.5));
            break;
          case 12: {
            if (!c || !T) break;
            const n = T.clips[T.clips.indexOf(c) + 1];
            O.addTransition(s, T.id, 'dissolve', ri(4, 60), c.id, n && n.start === O.end(c) ? n.id : undefined);
            break;
          }
          case 13: {
            const a = ri(0, 800);
            O.lift(s, a, a + 40);
            break;
          }
          case 14:
            c && T && O.closeGap(s, T.id, ri(0, 900));
            break;
          case 15:
            O.placeClips(s, { v: newClip('text', ri(0, 900), 90, { text: defText('x') }) }, 'top');
            break;
          case 16:
            c && c.type === 'media' && (c.reverse = !c.reverse);
            break;
          case 17: {
            const f = ri(0, 800);
            O.insertGap(s, f, ri(1, 50));
            break;
          }
        }
        check(p, s, `run ${run} step ${i} op ${op}`);
      }
    }
  }, 90000);
  it('splitting never changes which source frame is shown', () => {
    const F = 30;
    for (const speed of [
      1,
      0.5,
      2,
      {
        k: [
          { t: 0, v: 1, e: 'ease' as const },
          { t: 60, v: 3, e: 'ease' as const },
          { t: 120, v: 0.5, e: 'ease' as const },
        ],
      },
    ])
      for (const reverse of [false, true]) {
        const c = newClip('media', 10, 120, { srcIn: 2, speed, reverse }),
          want = Array.from({ length: 120 }, (_, i) => sourceTime(c, i, F)),
          r = O.cutClip(c, 55, F)!;
        for (let i = 0; i < 120; i++) {
          const g = i < 45 ? sourceTime(c, i, F) : sourceTime(r, i - 45, F);
          expect(Math.abs(g - want[i]), `speed ${JSON.stringify(speed)} rev ${reverse} f${i}`).toBeLessThan(0.02);
        }
      }
  });
  it('keyframes stay put on the picture when the start is trimmed', () => {
    const c = newClip('text', 0, 100);
    c.tf.x = setKey(setKey(0, 10, 5), 50, 80);
    const v = ev(c.tf.x, 40);
    O.trimHead(c, 20, 30);
    expect(ev(c.tf.x, 20)).toBeCloseTo(v, 6);
  });
  it('shortens titles around a removed range', () => {
    const p = newProject(),
      s = p.sequences[p.active];
    O.placeClips(s, { v: newClip('text', 0, 100, { text: defText('x') }) }, 'top');
    O.extract(s, 40, 60);
    expect(s.tracks[0].clips.length).toBe(1);
    expect(s.tracks[0].clips[0].dur).toBe(80);
  });
  it('nests and reports recursion', () => {
    const p = newProject(),
      s = p.sequences[p.active];
    p.media.a = media('a', 10);
    const ids = O.placeClips(s, O.clipsFromMedia(p, s, p.media.a, 30), 'overwrite');
    const q = O.nest(p, s, new Set(ids), 'N')!;
    expect(p.sequences[q].tracks[0].clips[0].start).toBe(0);
    expect(O.contains(p, s.id, q)).toBe(true);
    expect(O.contains(p, q, s.id)).toBe(false);
  });
});
describe('time', () => {
  it('handles drop-frame timecode both ways', () => {
    const f = { num: 30000, den: 1001 };
    for (const n of [0, 1799, 1800, 17981, 17982, 107892, 215784]) expect(parseTimecode(timecode(n, f), f)).toBe(n);
    expect(timecode(1800, f)).toBe('00:01:00;02');
    expect(timecode(107892, f)).toBe('01:00:00;00');
  });
  it('reads relative and short timecodes', () => {
    const f = { num: 30, den: 1 };
    expect(parseTimecode('+24', f, 100)).toBe(124);
    expect(parseTimecode('-10', f, 100)).toBe(90);
    expect(parseTimecode('1:10:00', f)).toBe(2100);
    expect(parseTimecode('215', f)).toBe(75);
    expect(parseTimecode('2.5s', f)).toBe(75);
  });
  it('integrates speed ramps', () => {
    expect(
      speedIntegral(
        {
          k: [
            { t: 0, v: 1, e: 'linear' },
            { t: 100, v: 3, e: 'linear' },
          ],
        },
        100,
      ),
    ).toBeCloseTo(200, 1);
  });
});
describe('captions and LUTs', () => {
  it('breaks captions at pauses and sentence ends', () => {
    const w = (t: string, a: number, b: number) => ({ w: t, t0: 0, t1: 0, clip: 'x', f0: a, f1: b });
    const g = group([w('Hello', 0, 8), w('there.', 9, 16), w('Next', 18, 24), w('one', 60, 66)], 30, {
      maxChars: 20,
      maxWords: 8,
      gap: 0.7,
      minDur: 0.5,
    });
    expect(g.map((x) => x.map((y) => y.w).join(' '))).toEqual(['Hello there.', 'Next', 'one']);
  });
  it('starts a new caption when the speaker changes and names them', () => {
    const w = (t: string, a: number, k: number) => ({ w: t, t0: k, t1: k, clip: 'x', f0: a, f1: a + 5 });
    const who = (q: any) => q.t0;
    const g = nameSpeakers(
      group(
        [w('Are', 0, 0), w('you', 6, 0), w('Yes', 12, 1), w('I', 18, 1)],
        30,
        { maxChars: 40, maxWords: 9, gap: 0.7, minDur: 0.5 },
        who,
      ),
      who,
      (q) => ['Ann', 'Speaker 2'][q.t0],
    );
    expect(g.map((x) => x.map((y) => y.w).join(' '))).toEqual(['Ann: Are you', 'Speaker 2: Yes I']);
  });
  it('reads SRT and VTT', () => {
    const r = parseSrt('1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hi</i>\r\nthere\r\n\r\n2\n00:01:00.000 --> 00:01:02.250\nBye\n');
    expect(r).toEqual([
      { a: 1.5, b: 3, t: 'Hi\nthere' },
      { a: 60, b: 62.25, t: 'Bye' },
    ]);
  });
  it('round-trips a cube LUT', () => {
    let t = 'LUT_3D_SIZE 3\n';
    const v: number[] = [];
    for (let b = 0; b < 3; b++)
      for (let g = 0; g < 3; g++)
        for (let r = 0; r < 3; r++) {
          t += `${r / 2} ${g / 2} ${(b / 2) * 0.9}\n`;
          v.push(r / 2, g / 2, (b / 2) * 0.9);
        }
    const f = lutFloats(parseCube(t, 'x.cube'));
    for (let i = 0; i < 27; i++) for (let c = 0; c < 3; c++) expect(f[i * 4 + c]).toBeCloseTo(v[i * 3 + c], 4);
    expect(() => parseCube('nope', 'x')).toThrow();
  });
  it('curves pass through their points', () => {
    const f = curveFn([
      [0, 0],
      [0.3, 0.6],
      [1, 1],
    ]);
    expect(f(0.3)).toBeCloseTo(0.6, 6);
    expect(f(0)).toBe(0);
    for (let i = 1; i <= 100; i++) expect(f(i / 100)).toBeGreaterThanOrEqual(f((i - 1) / 100));
  });
  it('joins speech tokens into words', () => {
    expect(
      toWords({ tokens: [' He', 'llo', ',', ' wor', 'ld'], timestamps: [0.1, 0.2, 0.3, 0.5, 0.6] }, 10, 1).map((x) => x.w),
    ).toEqual(['Hello,', 'world']);
  });
});
describe('audio', () => {
  it('measures loudness to the broadcast standard', () => {
    const l = new Loudness(),
      n = 48000,
      L = new Float32Array(n),
      R = new Float32Array(n);
    for (let s = 0; s < 6; s++) {
      for (let i = 0; i < n; i++) L[i] = R[i] = 0.0707945784 * Math.sin((2 * Math.PI * 997 * (s * n + i)) / 48000);
      l.push(L, R, n);
    }
    expect(l.integrated()).toBeGreaterThan(-23.2);
    expect(l.integrated()).toBeLessThan(-22.8);
  });
  it('limiter never exceeds its ceiling', () => {
    const p = new Limiter();
    p.set({ ceiling: -1, release: 80, drive: 12 });
    let m = 0;
    for (let k = 0; k < 60; k++) {
      const L = Float32Array.from({ length: 1024 }, () => (rnd() * 2 - 1) * (rnd() < 0.01 ? 3 : 0.8)),
        R = L.slice();
      p.run(L, R, 1024);
      for (const v of L) m = Math.max(m, Math.abs(v));
    }
    expect(m).toBeLessThanOrEqual(10 ** (-1 / 20) + 1e-4);
  });
  it('noise reduction lowers hiss and keeps the tone', () => {
    const N = 48000 * 4,
      x = Float32Array.from(
        { length: N },
        (_, i) => (i > 96000 ? 0.3 * Math.sin((2 * Math.PI * 440 * i) / 48000) : 0) + (rnd() - 0.5) * 0.02,
      );
    const fr = [];
    for (let i = 0; i + 2048 < 90000; i += 2048) fr.push(x.slice(i, i + 2048));
    const d = new Denoise(noisePrint(fr));
    d.set({ amount: 20, sens: 1.6 });
    const y = x.slice(),
      r = x.slice();
    for (let i = 0; i < N; i += 1000) d.run(y.subarray(i, i + 1000), r.subarray(i, i + 1000), 1000);
    const rms = (a: Float32Array, s: number, e: number) => Math.sqrt(a.subarray(s, e).reduce((q, v) => q + v * v, 0) / (e - s));
    expect(rms(y, 40000, 90000)).toBeLessThan(rms(x, 40000, 90000) * 0.3);
    expect(rms(y, 130000, 180000) / rms(x, 130000, 180000)).toBeGreaterThan(0.95);
  });
  it('equalizer boosts where asked', () => {
    const e = new Eq();
    e.set({ hp: 10, lp: 22000, lsf: 120, lsg: 0, p1f: 1000, p1g: 6, p1q: 1, p2f: 3000, p2g: 0, p2q: 1, hsf: 9000, hsg: 0 });
    expect(20 * Math.log10(e.response(1000))).toBeCloseTo(6, 1);
    expect(Math.abs(20 * Math.log10(e.response(60)))).toBeLessThan(0.2);
  });
});
describe('export settings', async () => {
  const { PRESETS, videoArgs, audioArgs, pickEncoder, pixFor } = await import('../src/export/settings');
  const P = (id: string, o: any = {}) => ({ ...PRESETS.find((p) => p.id === id)!.s, ...o }),
    crf = (s: any, e: string) => {
      const a = videoArgs(s, e, 30);
      return +a[a.findIndex((x) => /^-(crf|cq|qp_i|global_quality)$/.test(x)) + 1];
    };
  it('more quality never means a coarser file, for every encoder', () => {
    for (const [vc, e] of [
      ['h264', 'libx264'],
      ['hevc', 'libx265'],
      ['av1', 'libsvtav1'],
      ['vp9', 'libvpx-vp9'],
      ['h264', 'h264_amf'],
      ['hevc', 'hevc_amf'],
      ['av1', 'av1_amf'],
      ['hevc', 'hevc_nvenc'],
      ['av1', 'av1_nvenc'],
      ['h264', 'h264_qsv'],
    ] as any) {
      let last = 999;
      for (let q = 0; q <= 100; q++) {
        const v = crf(P('master', { vc, quality: q }), e);
        expect(v).toBeGreaterThanOrEqual(1);
        expect(v).toBeLessThanOrEqual(last);
        last = v;
      }
    }
  });
  it('uses the processor whenever the graphics chip cannot do the job', () => {
    const amd = { h264_amf: true, hevc_amf: true };
    expect(pickEncoder(P('master'), amd)).toBe('h264_amf');
    expect(pickEncoder(P('yt4k'), amd)).toBe('libx265');
    expect(pickEncoder(P('yt4k'), { ...amd, hevc_amf10: true } as any)).toBe('hevc_amf');
    expect(pickEncoder(P('master', { effort: 'best' }), amd)).toBe('libx264');
    expect(pickEncoder(P('master', { chroma: '422', encoder: 'amf' }), amd)).toBe('libx264');
    expect(pickEncoder(P('small'), amd)).toBe('hevc_amf');
  });
  it('tags sound options as sound only', () => {
    for (const p of PRESETS) for (const a of audioArgs(p.s)) if (a.startsWith('-') && a !== '-an') expect(a).toMatch(/:a$/);
  });
  it('frame sizes match the pixel format', () => {
    const n = 1920 * 1080;
    for (const p of PRESETS) {
      if (/gif|png|none/.test(p.s.vc)) continue;
      const f = pixFor(p.s, 1920, 1080),
        c = n / f.sub[0] / f.sub[1];
      expect(f.bytes).toBe((n + 2 * c + (f.alpha ? n : 0)) * (f.hi ? 2 : 1));
    }
  });
});
describe('masks', async () => {
  const { shapeAt } = await import('../src/render/text'),
    { faceTracks, newMask, editShape } = await import('../src/core/masks'),
    { simplify, pathMask, rangeFrom } = await import('../src/ui/Masks'),
    S = await import('../electron/select'),
    E = await import('../electron/erase'),
    O2 = await import('../src/core/ops'),
    { newClip } = await import('../src/core/factory');
  const P = (x: number) => ({ x, y: 0, ix: 0, iy: 0, ox: 0, oy: 0 });
  it('animated shapes blend between their versions and survive trims', () => {
    const m = newMask('path', {
      shapes: [
        { t: 0, p: [P(0), P(1)] },
        { t: 10, p: [P(10), P(21)] },
      ],
    });
    expect(shapeAt(m, 5).map((p) => p.x)).toEqual([5, 11]);
    expect(shapeAt(m, -4)[0].x).toBe(0);
    expect(shapeAt(m, 99)[0].x).toBe(10);
    editShape(m, 4)[0].x = 50;
    expect(m.shapes!.map((s) => s.t)).toEqual([0, 4, 10]);
    expect(shapeAt(m, 4)[0].x).toBe(50);
    const c = newClip('media', 0, 100, { masks: [m] });
    O2.shiftKeys(c, -3);
    expect(c.masks[0].shapes!.map((s) => s.t)).toEqual([-3, 1, 7]);
  });
  it('selection shapes pack and unpack exactly', () => {
    const a = Array.from({ length: 1003 }, () => rnd() - 0.5),
      b = S.unpackBits(S.packBits(a), a.length);
    a.forEach((v, i) => expect(b[i]).toBe(v > 0 ? 1 : 0));
  });
  it('resizing keeps a picture in place', () => {
    const w = 40,
      h = 30,
      a = Float32Array.from({ length: w * h }, (_, i) => i % w),
      b = S.plane(a, w, h, 80, 60);
    for (let x = 4; x < 76; x++) expect(Math.abs(b[30 * 80 + x] - ((x + 0.5) / 2 - 0.5))).toBeLessThan(0.02);
  });
  it('background motion is measured to a fraction of a pixel', () => {
    const w = 160,
      h = 96,
      tx = (x: number, y: number) => 120 + 50 * Math.sin(x * 0.19) * Math.cos(y * 0.13) + 30 * Math.sin(x * 0.07 + y * 0.11),
      mk = (dx: number, dy: number) => Float32Array.from({ length: w * h }, (_, i) => tx((i % w) - dx, Math.floor(i / w) - dy)),
      v = new Float32Array(w * h).fill(1),
      r = E.align(E.pyramid(mk(0, 0), v, w, h), E.pyramid(mk(3.4, -2.2), v, w, h), Float64Array.of(1, 0, 0, 0, 1, 0, 0, 0, 1));
    expect(Math.abs((r.H[0] * 0.5 + r.H[1] * 0.5 + r.H[2] - 0.5) * w - 3.4)).toBeLessThan(0.15);
    expect(Math.abs((r.H[3] * 0.5 + r.H[4] * 0.5 + r.H[5] - 0.5) * h + 2.2)).toBeLessThan(0.15);
  });
  it('motion can be reversed', () => {
    const H = Float64Array.of(1.02, 0.01, 0.03, -0.01, 0.98, -0.02, 0.001, 0.002, 1),
      I = E.mulH(H, E.invH(H));
    [1, 0, 0, 0, 1, 0, 0, 0, 1].forEach((v, i) => expect(I[i]).toBeCloseTo(v, 9));
  });
  it('faces stay with the same person when they cross a gap', () => {
    const f = (x: number): any => [x, 0.4, 0.1, 0.15, 0.9],
      fr = Array.from({ length: 20 }, (_, i) => ({ t: i / 10, cut: 0, f: i === 7 ? [f(0.8)] : [f(0.2 + i * 0.01), f(0.8)] }));
    const t = faceTracks(fr);
    expect(t.length).toBe(2);
    expect(t.map((x) => x.t.length).sort()).toEqual([19, 20]);
    expect(faceTracks([...fr.slice(0, 10), { ...fr[10], cut: 1 }, ...fr.slice(11)]).length).toBe(4);
  });
  it('a picked color is inside its own range, and adding widens it', () => {
    for (let n = 0; n < 60; n++) {
      const c = [rnd(), rnd(), rnd()],
        r = rangeFrom(c, null, false),
        l = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) * 100;
      expect(l).toBeGreaterThanOrEqual(r.lumLo - 0.6);
      expect(l).toBeLessThanOrEqual(r.lumHi + 0.6);
      const q = rangeFrom([rnd(), rnd(), rnd()], r, false);
      expect(q.lumLo).toBeLessThanOrEqual(r.lumLo);
      expect(q.lumHi).toBeGreaterThanOrEqual(r.lumHi);
      expect(q.hueW).toBeGreaterThanOrEqual(r.hueW);
    }
  });
  it('outlines simplify without drifting', () => {
    const c = Array.from({ length: 200 }, (_, i) => [50 + 30 * Math.cos(i / 32), 50 + 30 * Math.sin(i / 32)] as [number, number]),
      s = simplify(c, 0.45);
    expect(s.length).toBeLessThan(40);
    s.forEach((p) => expect(Math.abs(Math.hypot(p[0] - 50, p[1] - 50) - 30)).toBeLessThan(0.01));
    const m = pathMask(s.map(([x, y]) => ({ x, y, ox: 0, oy: 0, ix: 0, iy: 0 })));
    expect(Math.max(...m.points!.map((p) => Math.abs(p.x)))).toBeCloseTo(0.5, 6);
  });
});
describe('graphics check', async () => {
  const { trusted, resetTrust } = await import('../electron/select');
  const mk = (off: number, ms: number, log: string[], n: string, bad = false) => ({
    run: async () => {
      log.push(n);
      await new Promise((r) => setTimeout(r, ms));
      if (bad) throw new Error('driver');
      return { o: { data: Float32Array.from({ length: 50 }, (_, i) => i + off) } };
    },
  });
  const go = async (off: number, gms: number, cms: number, bad = false) => {
    resetTrust();
    const log: string[] = [],
      G = mk(off, gms, log, 'g', bad),
      C = mk(0, cms, log, 'c'),
      env: any = { session: async (_f: string, cpu: boolean) => (cpu ? { s: C, ep: 'cpu' } : { s: G, ep: 'dml' }) };
    const a = await trusted(env, 'm', {});
    log.length = 0;
    const b = await trusted(env, 'm', {});
    return { a: a.o.data[1], b: b.o.data[1], used: log.join('') };
  };
  it('uses the graphics chip when it is right and faster', async () => {
    expect(await go(0.0005, 1, 30)).toMatchObject({ a: 1, used: 'g' });
  });
  it('never uses a wrong, slower or failing one', async () => {
    expect(await go(3, 1, 30)).toEqual({ a: 1, b: 1, used: 'c' });
    expect((await go(0, 40, 1)).used).toBe('c');
    expect(await go(0, 1, 5, true)).toEqual({ a: 1, b: 1, used: 'c' });
  });
});
describe('Windows performance counters', async () => {
  const vi2 = (await import('vitest')).vi;
  vi2.mock('electron', () => ({ app: { on: () => 0, getAppMetrics: () => [] } }));
  const { csv, parseCounters } = await import('../electron/perf');
  const head = csv(
    String.raw`"(PDH-CSV 4.0)","\\PC\GPU Engine(pid_1200_luid_0x00000000_0x0000C5A1_phys_0_eng_0_engtype_3D)\Utilization Percentage","\\PC\GPU Engine(pid_77_luid_0x00000000_0x0000C5A1_phys_0_eng_0_engtype_3D)\Utilization Percentage","\\PC\GPU Engine(pid_77_luid_0x00000000_0x0000C5A1_phys_0_eng_3_engtype_VideoDecode)\Utilization Percentage","\\PC\GPU Adapter Memory(luid_0x00000000_0x0000C5A1_phys_0)\Dedicated Usage","\\PC\GPU Adapter Memory(luid_0x00000000_0x0000C5A1_phys_0)\Shared Usage","\\PC\PhysicalDisk(_Total)\% Idle Time","\\PC\PhysicalDisk(_Total)\Disk Bytes/sec"`,
  );
  it('adds up graphics engines the way Task Manager does', () => {
    const r = parseCounters(
      head,
      csv('"12/28/2026 16:00:01.002","22.5","31.0","12.0","400000000","600000000","93.0","5000000"'),
      [77],
    );
    expect(r.gpu).toBeCloseTo(53.5);
    expect(r.gpuApp).toBeCloseTo(31);
    expect(r.dec).toBeCloseTo(12);
    expect(r.vram).toBe(1e9);
    expect(r.disk).toBeCloseTo(7);
    expect(r.diskRate).toBe(5e6);
  });
  it('copes with missing values and decimal commas', () => {
    const r = parseCounters(head, csv('"x"," ","31,5","-1"'), [77]);
    expect(r.gpu).toBeCloseTo(31.5);
    expect(r.disk).toBeNull();
    expect(parseCounters(['t'], ['x'], []).gpu).toBeNull();
  });
});
