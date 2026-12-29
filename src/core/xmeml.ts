// Final Cut Pro 7 XML, the timeline format that Premiere Pro and DaVinci Resolve both read and write.
import type { Clip, Fps, ID, Keyframe, Media, Param, Project, Sequence, Track } from './types';
import * as O from './ops';
import { clamp, ev, fpsVal, isAnim, sourceSpan, uid } from './time';
import { mediaDuration, newClip, newSequence, newTrack, snapFps } from './factory';
import { transRange } from '../render/plan';
const esc = (s: any) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
export const toUrl = (p: string) => {
  const u = p.replace(/\\/g, '/');
  return (
    'file://localhost/' +
    u
      .replace(/^\//, '')
      .split('/')
      .map((x, i) => (i === 0 && /^[A-Za-z]:$/.test(x) ? x[0] + '%3a' : encodeURIComponent(x)))
      .join('/')
  );
};
export const fromUrl = (u: string) => {
  let p = u.trim().replace(/^file:\/\/(localhost)?/i, '');
  try {
    p = decodeURIComponent(p);
  } catch {
    /* literal percent signs */
  }
  if (/^\/[A-Za-z]:/.test(p)) return p.slice(1).replace(/\//g, '\\');
  if (/^\/\/?[^/]/.test(p) && /^file:\/\/(?!localhost|\/)/i.test(u)) return '\\\\' + p.replace(/^\/+/, '').replace(/\//g, '\\');
  return p;
};
const rate = (f: Fps) =>
  `<rate><timebase>${Math.round(fpsVal(f))}</timebase><ntsc>${f.den === 1001 ? 'TRUE' : 'FALSE'}</ntsc></rate>`;
export interface XReport {
  clips: number;
  skipped: string[];
}
export function toXmeml(p: Project, top: Sequence): { xml: string; report: XReport } {
  const rep: XReport = { clips: 0, skipped: [] },
    lost = new Map<string, number>(),
    miss = (k: string) => lost.set(k, (lost.get(k) || 0) + 1),
    files = new Set<string>(),
    seqs = new Set<ID>();
  const kf = (v: Param, f: (v: number, t: number) => string, t0: number) =>
    isAnim(v)
      ? v.k.map((k) => `<keyframe><when>${Math.round(k.t + t0)}</when><value>${f(k.v, k.t)}</value></keyframe>`).join('')
      : '';
  const filt = (id: string, name: string, cat: string, type: string, params: string) =>
    `<filter><effect><name>${name}</name><effectid>${id}</effectid><effectcategory>${cat}</effectcategory><effecttype>${type}</effecttype><mediatype>${type === 'audiolevels' ? 'audio' : 'video'}</mediatype>${params}</effect></filter>`;
  const par = (id: string, lo: number, hi: number, v: string, k = '') =>
    `<parameter><parameterid>${id}</parameterid><name>${id}</name><valuemin>${lo}</valuemin><valuemax>${hi}</valuemax><value>${v}</value>${k}</parameter>`;
  const n4 = (x: number) => String(+x.toFixed(4));
  const file = (m: Media, F: Fps): string => {
    const id = 'file-' + m.id;
    if (files.has(id)) return `<file id="${id}"/>`;
    files.add(id);
    const fr = m.kind === 'video' ? snapFps(m.fps) : F,
      d = Math.max(1, Math.round((m.kind === 'image' ? 10 : m.duration) * fpsVal(fr)));
    return `<file id="${id}"><name>${esc(m.path.split(/[\\/]/).pop())}</name><pathurl>${esc(toUrl(m.path))}</pathurl>${rate(fr)}<duration>${d}</duration><timecode>${rate(fr)}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode><media>${m.width ? `<video><samplecharacteristics>${rate(fr)}<width>${m.width}</width><height>${m.height}</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio><fielddominance>none</fielddominance></samplecharacteristics></video>` : ''}${m.hasAudio ? `<audio><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics><channelcount>${Math.min(2, m.channels || 2)}</channelcount></audio>` : ''}</media></file>`;
  };
  const seqXml = (s: Sequence, depth: number): string => {
    if (seqs.has(s.id)) return `<sequence id="seq-${s.id}"/>`;
    seqs.add(s.id);
    const F = fpsVal(s.fps),
      dur = O.allClips(s).reduce((a, c) => Math.max(a, O.end(c)), 0),
      byLink = new Map<ID, { id: string; kind: string; ti: number; ci: number }[]>();
    const vt = s.tracks.filter((t) => t.kind === 'video'),
      at = s.tracks.filter((t) => t.kind === 'audio');
    const usable = (c: Clip, kind: string) => {
      if (c.type !== 'media') {
        if (kind === 'video')
          miss(
            c.type === 'text'
              ? 'title'
              : c.type === 'adjustment'
                ? 'adjustment layer'
                : c.type === 'solid'
                  ? 'solid color'
                  : c.type,
          );
        return false;
      }
      const m = p.media[c.mediaId!];
      if (!m) return false;
      return !!(m.path || m.sequenceId) && depth < 6;
    };
    const lay = (ts: Track[], kind: string) => ts.map((t) => t.clips.filter((c) => usable(c, kind)));
    const L = { video: lay(vt, 'video'), audio: lay(at, 'audio') };
    for (const k of ['video', 'audio'] as const)
      L[k].forEach((l, ti) =>
        l.forEach((c, ci) => {
          if (!c.linkId) return;
          const n = k === 'audio' ? [2 * ti + 1, 2 * ti + 2] : [ti + 1];
          n.forEach((tn, z) => {
            const a = byLink.get(c.linkId!) || [];
            a.push({ id: `clip-${c.id}${k === 'audio' ? '-' + (z + 1) : ''}`, kind: k, ti: tn, ci: ci + 1 });
            byLink.set(c.linkId!, a);
          });
        }),
      );
    const item = (t: Track, c: Clip, kind: 'video' | 'audio', ch = 0): string => {
      const m = p.media[c.mediaId!],
        sp = isAnim(c.speed) ? (sourceSpan(c, F) * F) / c.dur : (c.speed as number),
        k = sp > 0.001 ? sp : 1,
        in0 = c.reverse ? ((mediaDuration(p, m) - c.srcIn - sourceSpan(c, F)) * F) / k : (c.srcIn * F) / k;
      let a = Math.round(in0),
        b = a + c.dur,
        st = c.start,
        en = O.end(c);
      if (kind === 'video')
        for (const x of t.transitions) {
          const r = transRange(t, x);
          if (!r || !x.left || !x.right) continue;
          if (x.left === c.id) {
            b += r[1] - en;
            en = -1;
          }
          if (x.right === c.id) {
            a -= c.start - r[0];
            st = -1;
          }
        }
      a = Math.max(0, a);
      if (isAnim(c.speed) && kind === 'video') miss('speed ramp (sent as its average speed)');
      if (kind === 'video') {
        if (c.effects.some((e) => e.enabled)) miss('clip with effects');
        if (c.grade?.enabled) miss('color grade');
        if (c.masks.length) miss('masked clip');
        if (c.matte?.on) miss('background removal');
      }
      const total = Math.max(1, Math.round(((m.kind === 'image' ? c.dur / F + 10 : mediaDuration(p, m)) * F) / k));
      let fx = '';
      if (k !== 1 || c.reverse)
        fx += filt(
          'timeremap',
          'Time Remap',
          'motion',
          'motion',
          `<parameter><parameterid>variablespeed</parameterid><name>variablespeed</name><valuemin>0</valuemin><valuemax>1</valuemax><value>0</value></parameter>${par('speed', -100000, 100000, n4((c.reverse ? -1 : 1) * k * 100))}<parameter><parameterid>reverse</parameterid><name>reverse</name><value>${c.reverse ? 'TRUE' : 'FALSE'}</value></parameter><parameter><parameterid>frameblending</parameterid><name>frameblending</name><value>${c.frameBlend ? 'TRUE' : 'FALSE'}</value></parameter>`,
        );
      if (kind === 'video') {
        const w = m.width || s.width,
          h = m.height || s.height,
          base =
            c.fit === 'fill'
              ? Math.max(s.width / w, s.height / h)
              : c.fit === 'native' || c.fit === 'stretch'
                ? 1
                : Math.min(s.width / w, s.height / h),
          tf = c.tf,
          ctr = (t0: number) => `<horiz>${n4(ev(tf.x, t0) / w)}</horiz><vert>${n4(ev(tf.y, t0) / h)}</vert>`;
        const xs = [
          ...new Set([...(isAnim(tf.x) ? tf.x.k.map((q) => q.t) : []), ...(isAnim(tf.y) ? tf.y.k.map((q) => q.t) : [])]),
        ].sort((q, r) => q - r);
        if (Math.abs(base - 1) > 1e-3 || isAnim(tf.scale) || tf.scale !== 100 || xs.length || tf.x || tf.y || tf.rotation)
          fx += filt(
            'basic',
            'Basic Motion',
            'motion',
            'motion',
            par(
              'scale',
              0,
              1000,
              n4(ev(tf.scale, 0) * base),
              kf(tf.scale, (v) => n4(v * base), a),
            ) +
              par('rotation', -8640, 8640, n4(ev(tf.rotation, 0)), kf(tf.rotation, n4, a)) +
              `<parameter><parameterid>center</parameterid><name>Center</name><value>${ctr(0)}</value>${xs.map((q) => `<keyframe><when>${Math.round(q + a)}</when><value>${ctr(q)}</value></keyframe>`).join('')}</parameter>`,
          );
        if (isAnim(tf.opacity) || tf.opacity !== 100)
          fx += filt(
            'opacity',
            'Opacity',
            'motion',
            'motion',
            par('opacity', 0, 100, n4(ev(tf.opacity, 0)), kf(tf.opacity, n4, a)),
          );
      } else {
        const g = (v: number) => n4(10 ** (v / 20));
        if (isAnim(c.audio.gain) || c.audio.gain !== 0)
          fx += filt(
            'audiolevels',
            'Audio Levels',
            'audiolevels',
            'audiolevels',
            par('level', 0, 3.98107, g(ev(c.audio.gain, 0)), kf(c.audio.gain, g, a)),
          );
        if (!ch && c.audio.fx.length) miss('clip with audio effects');
      }
      if (!ch) rep.clips++;
      const links = c.linkId
        ? (byLink.get(c.linkId) || [])
            .map(
              (l) =>
                `<link><linkclipref>${l.id}</linkclipref><mediatype>${l.kind}</mediatype><trackindex>${l.ti}</trackindex><clipindex>${l.ci}</clipindex></link>`,
            )
            .join('')
        : '';
      const body = m.sequenceId ? seqXml(p.sequences[m.sequenceId], depth + 1) : file(m, s.fps);
      if (m.kind === 'multicam' && kind === 'video') miss('multicam clip (sent as a nested sequence)');
      return `<clipitem id="clip-${c.id}${kind === 'audio' ? '-' + (ch + 1) : ''}"${kind === 'audio' ? ' premiereChannelType="stereo"' : ''}><masterclipid>master-${m.id}</masterclipid><name>${esc(c.name)}</name><enabled>${c.enabled ? 'TRUE' : 'FALSE'}</enabled><duration>${total}</duration>${rate(s.fps)}<start>${st}</start><end>${en}</end><in>${a}</in><out>${b}</out>${body}${kind === 'audio' ? `<sourcetrack><mediatype>audio</mediatype><trackindex>${ch + 1}</trackindex></sourcetrack>` : ''}${fx}${links}</clipitem>`;
    };
    const trans = (t: Track, c: Clip) =>
      t.transitions
        .filter((x) => x.left === c.id && x.right && t.clips.some((q) => q.id === x.right))
        .map((x) => {
          const r = transRange(t, x)!;
          if (!/^(dissolve|dipblack)$/.test(x.type)) miss('styled transition (sent as a dissolve)');
          return `<transitionitem>${rate(s.fps)}<start>${r[0]}</start><end>${r[1]}</end><alignment>center</alignment><effect><name>${x.type === 'dipblack' ? 'Dip to Black' : 'Cross Dissolve'}</name><effectid>${x.type === 'dipblack' ? 'Dip to Color Dissolve' : 'Cross Dissolve'}</effectid><effectcategory>Dissolve</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype></effect></transitionitem>`;
        })
        .join('');
    const vx = vt
        .map(
          (t, i) =>
            `<track>${L.video[i].map((c) => item(t, c, 'video') + trans(t, c)).join('')}<enabled>${t.muted ? 'FALSE' : 'TRUE'}</enabled><locked>${t.locked ? 'TRUE' : 'FALSE'}</locked></track>`,
        )
        .join(''),
      ax = at
        .map((t, i) =>
          [0, 1]
            .map(
              (ch) =>
                `<track currentExplodedTrackIndex="${ch}" totalExplodedTrackCount="2" premiereTrackType="Stereo">${L.audio[i].map((c) => item(t, c, 'audio', ch)).join('')}<enabled>${t.muted ? 'FALSE' : 'TRUE'}</enabled><locked>${t.locked ? 'TRUE' : 'FALSE'}</locked><outputchannelindex>${ch + 1}</outputchannelindex></track>`,
            )
            .join(''),
        )
        .join('');
    const mk = s.markers
      .map(
        (m) =>
          `<marker><comment>${esc(m.note)}</comment><name>${esc(m.name)}</name><in>${m.t}</in><out>${m.dur ? m.t + m.dur : -1}</out></marker>`,
      )
      .join('');
    if (s.tracks.some((t) => t.kind === 'caption' && t.clips.length)) miss('caption track (export it as SRT)');
    return `<sequence id="seq-${s.id}"><name>${esc(s.name)}</name><duration>${dur}</duration>${rate(s.fps)}<timecode>${rate(s.fps)}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode>${s.markIn != null ? `<in>${s.markIn}</in>` : ''}${s.markOut != null ? `<out>${s.markOut}</out>` : ''}<media><video><format><samplecharacteristics>${rate(s.fps)}<width>${s.width}</width><height>${s.height}</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio><fielddominance>none</fielddominance></samplecharacteristics></format>${vx}</video><audio><numOutputChannels>2</numOutputChannels><format><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics></format>${ax}</audio></media>${mk}</sequence>`;
  };
  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE xmeml>\n<xmeml version="4">${seqXml(top, 0)}</xmeml>\n`;
  rep.skipped = [...lost].map(([k, n]) => `${n} ${k}${n > 1 && !/\)$/.test(k) ? 's' : ''}`);
  return { xml, report: rep };
}
export interface XImport {
  sequences: Sequence[];
  files: Map<string, { path: string; name: string; w: number; h: number; dur: number; fps: Fps; video: boolean; audio: boolean }>;
  notes: string[];
}
const kids = (e: Element, n: string) => [...e.children].filter((c) => c.tagName.toLowerCase() === n),
  kid = (e: Element | undefined, n: string) => (e ? (kids(e, n)[0] as Element | undefined) : undefined),
  txt = (e: Element | undefined, n: string) => kid(e, n)?.textContent?.trim() ?? '',
  num = (e: Element | undefined, n: string, d = 0) => {
    const v = parseFloat(txt(e, n));
    return isFinite(v) ? v : d;
  };
const readRate = (e: Element | undefined, d: Fps): Fps => {
  const r = kid(e, 'rate');
  if (!r) return d;
  const b = num(r, 'timebase', 30) || 30;
  return /true/i.test(txt(r, 'ntsc')) ? { num: b * 1000, den: 1001 } : { num: b, den: 1 };
};
/** Media ids in the result are `file:<id>`; the caller swaps in real media after importing the files. */
export function fromXmeml(xml: string): XImport {
  const doc = new DOMParser().parseFromString(xml, 'text/xml'),
    root = doc.documentElement;
  if (doc.querySelector('parsererror') || root.tagName !== 'xmeml')
    throw new Error(
      'This is not a Final Cut Pro 7 XML file. In Premiere use File, Export, Final Cut Pro XML. In Resolve use File, Export, Timeline, FCP 7 XML.',
    );
  const files: XImport['files'] = new Map(),
    notes = new Set<string>(),
    out: Sequence[] = [],
    seen = new Map<string, ID>(),
    defs = new Map<string, Element>();
  for (const f of root.querySelectorAll('file[id]')) if (f.children.length) defs.set('f' + f.getAttribute('id'), f);
  for (const f of root.querySelectorAll('sequence[id]')) if (f.children.length) defs.set('s' + f.getAttribute('id'), f);
  const file = (e: Element): string | null => {
    const id = e.getAttribute('id') || '';
    if (files.has(id)) return id;
    const d = defs.get('f' + id) || e,
      u = txt(d, 'pathurl');
    if (!u) return null;
    const md = kid(d, 'media'),
      v = kid(md, 'video'),
      sc = kid(v, 'samplecharacteristics'),
      f = readRate(d, { num: 30, den: 1 });
    files.set(id, {
      path: fromUrl(u),
      name: txt(d, 'name') || fromUrl(u).split(/[\\/]/).pop()!,
      w: num(sc, 'width'),
      h: num(sc, 'height'),
      dur: num(d, 'duration') / fpsVal(f),
      fps: f,
      video: !!v || !kid(md, 'audio'),
      audio: !!kid(md, 'audio'),
    });
    return id;
  };
  const read = (e: Element): ID => {
    const sid = e.getAttribute('id') || uid();
    if (seen.has(sid)) return seen.get(sid)!;
    e = defs.get('s' + sid) || e;
    const f = readRate(e, { num: 30, den: 1 }),
      md = kid(e, 'media'),
      vm = kid(md, 'video'),
      am = kid(md, 'audio'),
      sc = kid(kid(vm, 'format'), 'samplecharacteristics'),
      s = newSequence(
        txt(e, 'name') || 'Imported sequence',
        num(sc, 'width', 1920) || 1920,
        num(sc, 'height', 1080) || 1080,
        f,
        0,
        0,
      ),
      F = fpsVal(f),
      links = new Map<string, ID>();
    seen.set(sid, s.id);
    s.tracks = [];
    const track = (te: Element, kind: 'video' | 'audio') => {
      const t = newTrack(kind, '');
      t.muted = /false/i.test(txt(te, 'enabled'));
      t.locked = /true/i.test(txt(te, 'locked'));
      const it = [...te.children].filter((c) => /^(clipitem|transitionitem|generatoritem)$/i.test(c.tagName)),
        trs: { a: number; b: number; name: string }[] = [],
        ends: { c: Clip; x: Element }[] = [];
      it.forEach((x, i) => {
        const tag = x.tagName.toLowerCase();
        if (tag === 'transitionitem') {
          trs.push({ a: num(x, 'start'), b: num(x, 'end'), name: txt(kid(x, 'effect'), 'name') });
          return;
        }
        if (tag === 'generatoritem') {
          notes.add('Titles and generators from the other editor were skipped');
          return;
        }
        let st = num(x, 'start', -1),
          en = num(x, 'end', -1),
          a = num(x, 'in'),
          b = num(x, 'out');
        if (st < 0) {
          const q = it[i - 1];
          if (q?.tagName.toLowerCase() === 'transitionitem') {
            const ts = num(q, 'start'),
              te2 = num(q, 'end'),
              mid = /start/i.test(txt(q, 'alignment')) ? ts : /end/i.test(txt(q, 'alignment')) ? te2 : Math.round((ts + te2) / 2);
            a += mid - ts;
            st = mid;
          }
        }
        if (en < 0) {
          const q = it[i + 1];
          if (q?.tagName.toLowerCase() === 'transitionitem') {
            const ts = num(q, 'start'),
              te2 = num(q, 'end'),
              mid = /start/i.test(txt(q, 'alignment')) ? ts : /end/i.test(txt(q, 'alignment')) ? te2 : Math.round((ts + te2) / 2);
            b -= te2 - mid;
            en = mid;
          }
        }
        if (st < 0) st = Math.max(0, en - (b - a));
        if (en < 0) en = st + (b - a);
        if (en <= st) return;
        const sq = kid(x, 'sequence'),
          fe = kid(x, 'file');
        let mid = '';
        if (sq) mid = 'seq:' + read(sq);
        else if (fe) {
          const id = file(fe);
          if (!id) {
            notes.add('Some clips had no file and were skipped');
            return;
          }
          mid = 'file:' + id;
        } else return;
        const c = newClip('media', Math.round(st), Math.round(en - st), {
          mediaId: mid,
          name: txt(x, 'name'),
          enabled: !/false/i.test(txt(x, 'enabled')),
        });
        let sp = 1;
        const cr = fpsVal(readRate(x, f));
        for (const fl of kids(x, 'filter')) {
          const ef = kid(fl, 'effect'),
            id = txt(ef, 'effectid').toLowerCase(),
            P = new Map(kids(ef!, 'parameter').map((q) => [txt(q, 'parameterid').toLowerCase(), q])),
            val = (k: string, m = (v: number) => v): Param | null => {
              const q = P.get(k);
              if (!q) return null;
              const ks = kids(q, 'keyframe').map((z) => ({
                t: Math.round(num(z, 'when') - a),
                v: m(num(z, 'value')),
                e: 'linear' as const,
              })) as Keyframe[];
              return ks.length > 1 ? { k: ks.sort((m1, m2) => m1.t - m2.t) } : m(ks.length ? ks[0].v : num(q, 'value'));
            };
          if (id === 'timeremap') {
            const v = num(P.get('speed'), 'value', 100);
            sp = Math.abs(v) / 100 || 1;
            c.reverse = v < 0 || /true/i.test(txt(P.get('reverse'), 'value'));
            if (kids(P.get('graphdict') || ef!, 'keyframe').length > 2) notes.add('Speed ramps were read as constant speed');
          } else if (id === 'basic') {
            (c as any)._scale = val('scale');
            const r = val('rotation');
            if (r != null) c.tf.rotation = r;
            const q = P.get('center');
            if (q) {
              const rd = (z: Element | undefined) => [num(kid(z, 'value'), 'horiz'), num(kid(z, 'value'), 'vert')],
                ks = kids(q, 'keyframe');
              (c as any)._ctr =
                ks.length > 1 ? ks.map((z) => [Math.round(num(z, 'when') - a), ...rd(z)]) : [[0, ...rd(ks[0] || q)]];
            }
          } else if (id === 'opacity') {
            const o = val('opacity');
            if (o != null) c.tf.opacity = o;
          } else if (id === 'audiolevels') {
            const g = val('level', (v) => Math.max(-96, 20 * Math.log10(Math.max(1e-5, v))));
            if (g != null) c.audio.gain = g;
          } else if (id) notes.add('Effects from the other editor were not carried over');
        }
        c.speed = sp;
        c.srcIn = (a / cr) * sp;
        (c as any)._rev = c.reverse;
        const lk = kids(x, 'link')
          .map((l) => txt(l, 'linkclipref'))
          .filter(Boolean);
        if (lk.length > 1) {
          const key = [...lk].sort()[0];
          if (!links.has(key)) links.set(key, uid());
          c.linkId = links.get(key);
        }
        ends.push({ c, x });
      });
      ends.sort((p, q) => p.c.start - q.c.start);
      for (const { c } of ends) {
        const l = t.clips[t.clips.length - 1];
        if (l && O.end(l) > c.start) {
          const d = O.end(l) - c.start;
          if (d >= c.dur) continue;
          O.trimHead(c, d, F);
        }
        t.clips.push(c);
      }
      if (kind === 'video')
        for (const r of trs) {
          const m = (r.a + r.b) / 2,
            l = t.clips.find((c) => Math.abs(O.end(c) - m) <= (r.b - r.a) / 2 + 1),
            n = l && t.clips.find((c) => c.start === O.end(l));
          if (l && n)
            t.transitions.push({
              id: uid(),
              type: /dip|black/i.test(r.name)
                ? 'dipblack'
                : /wipe/i.test(r.name)
                  ? 'wipe'
                  : /push/i.test(r.name)
                    ? 'push'
                    : 'dissolve',
              dur: Math.max(2, Math.round(r.b - r.a)),
              left: l.id,
              right: n.id,
              params: {},
            });
        }
      return t;
    };
    for (const te of vm ? kids(vm, 'track') : []) s.tracks.push(track(te, 'video'));
    const at = am ? kids(am, 'track') : [],
      sig = (e: Element) =>
        kids(e, 'clipitem')
          .map((c) =>
            [
              txt(c, 'start'),
              txt(c, 'end'),
              txt(c, 'in'),
              kid(c, 'file')?.getAttribute('id') || kid(c, 'sequence')?.getAttribute('id'),
            ].join(),
          )
          .join('|');
    let prev = '';
    for (const te of at) {
      const g = sig(te);
      if (+(te.getAttribute('currentExplodedTrackIndex') || 0) > 0) continue;
      const ch = txt(kid(kids(te, 'clipitem')[0], 'sourcetrack'), 'trackindex');
      if (g && g === prev && ch !== '1') {
        prev = '';
        continue;
      }
      prev = g;
      s.tracks.push(track(te, 'audio'));
    }
    if (!s.tracks.some((t) => t.kind === 'video')) s.tracks.unshift(newTrack('video', 'V1'));
    if (!s.tracks.some((t) => t.kind === 'audio')) s.tracks.push(newTrack('audio', 'A1'));
    O.normalizeTracks(s);
    for (const m of kids(e, 'marker'))
      s.markers.push({
        id: uid(),
        t: num(m, 'in'),
        dur: Math.max(0, num(m, 'out', -1) - num(m, 'in')),
        name: txt(m, 'name'),
        note: txt(m, 'comment'),
        color: '#f2c744',
      });
    O.tidy(s);
    out.push(s);
    return s.id;
  };
  const tops = [...root.querySelectorAll('sequence')].filter((q) => q.children.length && !q.parentElement?.closest('sequence'));
  if (!tops.length) throw new Error('No timeline was found in this file');
  tops.forEach(read);
  return { sequences: out.reverse(), files, notes: [...notes] };
}
/** Fill in what depends on the real media: fit, scale, position and reversed in points. */
export function settle(p: Project, s: Sequence) {
  const F = fpsVal(s.fps);
  for (const t of s.tracks)
    for (const c of t.clips as any[]) {
      const m = p.media[c.mediaId];
      if (!m) continue;
      if (t.kind === 'video') {
        const w = m.width || s.width,
          h = m.height || s.height,
          base = Math.min(s.width / w, s.height / h),
          k = (v: number) => v / base;
        const sc: Param | null = c._scale ?? 100;
        c.fit = 'fit';
        c.tf.scale = isAnim(sc!) ? { k: sc.k.map((q) => ({ ...q, v: +k(q.v).toFixed(2) })) } : +k(sc as number).toFixed(2);
        const q = c._ctr as number[][] | undefined;
        if (q)
          for (const [key, i, z] of [
            ['x', 1, w],
            ['y', 2, h],
          ] as const)
            c.tf[key] =
              q.length > 1
                ? { k: q.map((v) => ({ t: v[0], v: +(v[i] * z).toFixed(1), e: 'linear' })) }
                : +(q[0][i] * z).toFixed(1);
      }
      if (m.kind === 'image') c.srcIn = 0;
      else {
        if (c._rev) c.srcIn = Math.max(0, mediaDuration(p, m) - c.srcIn - sourceSpan(c, F));
        c.srcIn = clamp(c.srcIn, 0, Math.max(0, mediaDuration(p, m) - 1 / F));
        if (m.duration > 0 || m.sequenceId) c.dur = Math.max(1, Math.min(c.dur, O.maxDur(p, c, F) + 1));
      }
      delete c._scale;
      delete c._ctr;
      delete c._rev;
    }
  O.tidy(s);
}
