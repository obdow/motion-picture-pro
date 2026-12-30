// Draws the same project with version 1 and version 2 and compares the pictures.
// node native/compare.mjs          runs version 1 (slow, kept in .test/compare), version 2, and the comparison
// node native/compare.mjs new      only version 2 and the comparison
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const here = path.dirname(new URL(import.meta.url).pathname),
  T = path.join(here, '../.test/compare/'),
  looks = JSON.parse(fs.readFileSync(path.join(here, 'assets/looks.json')));
const STEP = 30;
let uid = 0;
const id = () => 'q' + ++uid;
function cases(base, M, hdr) {
  // Every case is one second. The middle of it is compared.
  const out = [],
    add = (name, ...tracks) => out.push({ name, tracks }),
    clip = (m, x = {}) => ({ ...structuredClone(base), id: id(), linkId: undefined, mediaId: M[m].id, name: m, srcIn: 1, ...x }),
    tf = (x) => ({ ...base.tf, ...x }),
    kf = (...v) => ({ k: v.map(([t, v]) => ({ t, v, e: 'linear' })) }),
    other = (type, x) => ({ ...clip('camA.mp4'), mediaId: undefined, type, ...x }),
    fx = (type, params = {}, x = {}) => {
      const d = looks.effects.find((e) => e.type === type);
      return { id: id(), type, enabled: true, params: { ...Object.fromEntries(d.params.map((p) => [p.k, p.def])), ...params }, ...x };
    },
    mask = (type, x = {}) => ({
      id: id(), type, invert: false, mode: 'add', enabled: true, x: 5, y: -4, w: 45, h: 60, rotation: 20, feather: 40, opacity: 100,
      points: [[-0.4, -0.5], [0.5, -0.3], [0.3, 0.5], [-0.5, 0.2]].map(([x, y]) => ({ x, y, ix: -0.1, iy: 0.05, ox: 0.1, oy: -0.05 })),
      use: 'cut', ...x,
    });
  const A = 'camA.mp4', B = 'camB.mp4';
  if (hdr) {
    add('hdr sdr clip', [clip(A)]);
    add('hdr hlg clip', [clip('hlg.mp4')]);
    add('hdr text', [clip('hlg.mp4')], [other('text', { text: looks.looks.titles[0].text })]);
    add('hdr effects', [clip(A, { effects: [fx('glow'), fx('shadow')], tf: tf({ scale: 60 }) })]);
    add('hdr grade', [clip('hlg.mp4', { grade: looks.looks.grades[1].grade })]);
    return out;
  }
  for (const m of [A, B, 'phone_rot.mp4', 'film24.mov', 'hlg.mp4', 'green.mp4', 'alpha.mov', 'still.png']) add('source ' + m, [clip(m)]);
  for (const f of ['fit', 'fill', 'stretch', 'native']) add('fit ' + f, [clip('phone_rot.mp4', { fit: f })]);
  for (const t of ['slog3', 'vlog', 'logc3', 'clog3', 'applelog', 'dlog', 'flog', 'pq']) add('camera ' + t, [clip(t === 'pq' ? 'hlg.mp4' : A, { name: 'cam ' + t, mediaId: M[t].id })]);
  add('small', [clip(A, { tf: tf({ scale: 33 }) })]);
  add('large', [clip(A, { tf: tf({ scale: 230, x: 100 }) })]);
  add('rotate', [clip(A, { tf: tf({ scale: 60, rotation: 25, x: 50, y: -40, anchorX: 100 }) })]);
  add('tilt', [clip(A, { tf: tf({ scale: 70, tiltX: 30, tiltY: -35 }) })]);
  add('crop', [clip(A, { tf: tf({ cropL: 10, cropT: 15, cropR: 25, cropB: 5, radius: 60, flipH: true }) })]);
  add('flip v', [clip(A, { tf: tf({ flipV: true, opacity: 60, scaleX: 70 }) })]);
  add('motion blur', [clip(A, { tf: tf({ scale: 50, x: kf([0, -300], [30, 300]), motionBlur: 100 }) })]);
  add('slow blend', [clip('film24.mov', { speed: 0.3, frameBlend: true })]);
  add('reverse', [clip(A, { reverse: true })]);
  add('ramp', [clip(A, { speed: kf([0, 0.5], [30, 3]) })]);
  for (const e of looks.effects) {
    add('fx ' + e.type, [clip(A, { tf: tf({ scale: 70 }), effects: [fx(e.type)] })]);
    const more = {};
    for (const p of e.params) {
      if (p.type === 'select') more[p.k] = p.opts.length - 1;
      else if (p.type === 'bool') more[p.k] = !p.def;
      else if (p.type !== 'color') more[p.k] = p.def + (p.max - p.def) * 0.35;
    }
    add('fx+ ' + e.type, [clip(B)], [clip(A, { tf: tf({ scale: 70 }), effects: [fx(e.type, more)] })]);
  }
  add('fx bars', [clip('phone_rot.mp4', { effects: [fx('bars')] })]);
  for (const t of looks.transitions) {
    const x = { ...base, start: 0 };
    add('trans ' + t.type, { a: clip(A), b: clip(B), x: { id: id(), type: t.type, dur: 20, params: Object.fromEntries((t.params || []).map((p) => [p.k, p.def])) } });
  }
  for (const b of ['multiply', 'screen', 'overlay', 'darken', 'lighten', 'dodge', 'burn', 'hardlight', 'softlight', 'difference', 'exclusion', 'add', 'subtract', 'hue', 'saturation', 'color', 'luminosity'])
    add('blend ' + b, [clip(A)], [clip(B, { blend: b, tf: tf({ scale: 75, opacity: 80 }) })]);
  for (const g of looks.looks.grades) add('look ' + g.name, [clip(A, { grade: g.grade })]);
  const g0 = structuredClone(looks.looks.grades[0].grade),
    m1 = mask('ellipse', { use: 'limit' }),
    sec = (x) => ({ id: id(), name: 's', enabled: true, hue: 20, hueW: 50, satLo: 15, satHi: 100, lumLo: 10, lumHi: 95, soft: 12, invert: false, exposure: 0, saturation: 100, hueShift: 0, temp: 0, contrast: 0, useMask: false, ...x });
  Object.assign(g0.primary, { exposure: 0.4, temp: 30, tint: -20, hue: 15, lift: { x: 0.2, y: 0.1, l: 0.1 }, gamma: { x: -0.2, y: 0.3, l: -0.1 }, gain: { x: 0.1, y: -0.3, l: 0.1 }, offset: { x: 0.1, y: 0, l: 0.05 } });
  add('wheels', [clip(A, { grade: g0 })]);
  const g1 = structuredClone(g0);
  g1.curves = { ...g1.curves, m: [[0, 0.05], [0.3, 0.2], [0.7, 0.85], [1, 1]], r: [[0, 0], [0.5, 0.6], [1, 1]], hueSat: [[0.1, 0.9], [0.5, 0.2]], hueHue: [[0.3, 0.7]], lumSat: [[0, 0.2], [1, 0.7]] };
  add('curves', [clip(A, { grade: g1 })]);
  add('secondaries', [clip(A, { masks: [m1], grade: { ...g0, secondaries: [sec({ exposure: 1, hueShift: 90 }), sec({ useMask: true, mask: m1.id, hueW: 180, satLo: 0, saturation: 0 }), sec({ invert: true, temp: 60, contrast: 50 })] } })]);
  add('lut', [clip(A, { grade: { ...looks.looks.grades[0].grade, lut: 'L1', lutMix: 80 } })]);
  add('input lut', [clip('lut')]);
  for (const t of looks.looks.titles) add('title ' + t.name, [clip(B)], [other('text', { text: t.text })]);
  for (const a of ['fade', 'slideUp', 'slideDown', 'slideLeft', 'pop', 'blur', 'rise', 'typewriter', 'spin'])
    for (const u of ['all', 'line', 'word', 'char'])
      if (u === 'char' || a === 'rise' || a === 'spin')
        add(`anim ${a} ${u}`, [clip(B)], [other('text', { text: { ...looks.looks.titles[0].text, text: 'Moving words\nin two lines', animIn: a, animUnit: u, animDur: 20, stagger: 2 } })]);
  for (const c of looks.looks.captions) add('caption ' + c.name, { cap: c.style, under: clip(B) });
  for (const s of ['rect', 'ellipse', 'triangle', 'star', 'line', 'arrow'])
    add('shape ' + s, [clip(B)], [other('shape', { shape: { shape: s, w: 700, h: 400, radius: 40, fill: '#e04030', fillOn: s !== 'star', stroke: '#30a0ff', strokeW: 20 } })]);
  add('solid', [other('solid', { color: '#336699', tf: tf({ scale: 50 }) })]);
  for (const t of ['rect', 'ellipse', 'linear', 'path']) {
    add('mask ' + t, [clip(B)], [clip(A, { masks: [mask(t)] })]);
    add('mask+ ' + t, [clip(B)], [clip(A, { masks: [mask(t, { expand: 50, invert: true, feather: 0, radius: 40 }), mask('ellipse', { mode: 'intersect', w: 90, h: 90, opacity: 70 })] })]);
  }
  add('mask brush', [clip(B)], [clip(A, { masks: [mask('brush', { x: 0, y: 0, w: 100, h: 100, rotation: 0, feather: 0, strokes: [{ s: 20, hard: 0.5, p: [20, 20, 40, 60, 80, 30, 70, 80] }, { s: 8, hard: 1, erase: true, p: [30, 40, 70, 50] }] })] })]);
  const range = { hue: 20, hueW: 60, satLo: 10, satHi: 100, lumLo: 20, lumHi: 90, soft: 15 };
  add('mask color', [clip(B)], [clip(A, { masks: [mask('color', { range, feather: 10, expand: 8 })] })]);
  add('mask luma', [clip(B)], [clip(A, { masks: [mask('luma', { range, feather: 10, expand: -8 }), mask('rect', { mode: 'subtract' })] })]);
  add('mask magic', [clip(B)], [clip(A, { masks: [mask('magic', { feather: 8, sel: { path: M['green.mp4'].path, a: 0, b: 20, snap: 60, points: [] } })] })]);
  const m2 = mask('ellipse', { use: 'limit' });
  add('mask limits effect', [clip(A, { masks: [m2], effects: [fx('blur', { r: 40 }, { mask: m2.id, maskInvert: true })], grade: { ...g0, mask: m2.id } })]);
  add('matte remove', [clip(B)], [clip('matte', { matte: { on: true, mode: 'remove', blur: 40, edge: 0, feather: 20 } })]);
  add('matte blur', [clip('matte', { matte: { on: true, mode: 'blur', blur: 40, edge: 2, feather: 20 } })]);
  add('erase', [clip(A, { erase: { on: true, a: 0, b: 9, path: M[B].path, hole: M['green.mp4'].path } })]);
  add('adjustment', [clip(A)], [other('adjustment', { grade: looks.looks.grades[2].grade, effects: [fx('blur', { r: 12 })], masks: [mask('rect')], tf: tf({ opacity: 80 }) })]);
  add('nested', [clip('nest', { tf: tf({ scale: 80, rotation: 5 }) })]);
  add('multicam', [clip('multi', { angle: 1 })]);
  return out;
}
function project(p0, base, hdr) {
  const p = structuredClone(p0),
    M = Object.fromEntries(Object.values(p.media).map((m) => [m.name, m])),
    copy = (n, key, x) => (p.media['x' + key] = M[key] = { ...structuredClone(M[n]), id: 'x' + key, name: key, hasAudio: false, ...x });
  for (const t of ['slog3', 'vlog', 'logc3', 'clog3', 'applelog', 'dlog', 'flog']) copy('camA.mp4', t, { inputTransform: t });
  copy('hlg.mp4', 'pq', { inputTransform: 'pq' });
  copy('camA.mp4', 'lut', { inputLut: 'L1', inputTransform: 'slog3' });
  copy('camA.mp4', 'matte', { mattes: [{ a: 0, b: 20, path: M['green.mp4'].path }] });
  // a lookup table that turns colors around, with 3 steps
  const u = new Uint16Array(27 * 3);
  for (let i = 0; i < 27; i++) [((i / 3) | 0) % 3, (i / 9) | 0, i % 3].forEach((v, c) => (u[i * 3 + c] = Math.round(((Math.pow(v / 2, 1.3) + 0.5) / 2) * 65535)));
  p.luts = { L1: { id: 'L1', name: 'turn', size: 3, data: Buffer.from(u.buffer).toString('base64'), domainMin: [0, 0, 0], domainMax: [1, 1, 1] } };
  const s0 = p.sequences[p.active],
    vt = s0.tracks.find((t) => t.kind === 'video'),
    track = (kind = 'video') => ({ ...structuredClone(vt), id: id(), kind, clips: [], transitions: [], muted: false }),
    seq = (idd, tracks, x = {}) => (p.sequences[idd] = { ...structuredClone(s0), id: idd, name: idd, width: 1280, height: 720, fps: { num: 30, den: 1 }, tracks, markIn: undefined, markOut: undefined, ...x });
  const k = (m, x = {}) => ({ ...structuredClone(base), id: id(), mediaId: M[m].id, start: 0, dur: 200, srcIn: 0, ...x }),
    inner = [track(), track()];
  inner[0].clips = [k('camA.mp4')];
  inner[1].clips = [k('camB.mp4', { tf: { ...base.tf, scale: 50, x: 200 } })];
  seq('nest', inner);
  for (const [key, kind] of [['nest', 'sequence'], ['multi', 'multicam']]) copy('camA.mp4', key, { kind, path: '', sequenceId: 'nest', width: 1280, height: 720, duration: 6 });
  const list = cases(base, M, hdr),
    v = [track(), track()],
    cap = [];
  list.forEach((c, i) => {
    const start = Math.max(0, i * STEP - 15),
      dur = i ? STEP : 15,
      at = (x, y = {}) => ({ ...x, start, dur, srcIn: 1 + (i ? 0 : 0.5), ...y });
    const t = c.tracks[0];
    if (t.x) {
      const cut = i * STEP + 3;
      const a = at(t.a, { dur: cut - start }),
        b = { ...t.b, start: cut, dur: start + dur - cut, srcIn: 1.6 };
      v[0].clips.push(a, b);
      v[0].transitions.push({ ...t.x, left: a.id, right: b.id });
    } else if (t.cap) {
      v[0].clips.push(at(t.under));
      const q = track('caption');
      q.caption = t.cap;
      q.clips = [at({ ...t.under, id: id(), type: 'caption', mediaId: undefined, text: { ...looks.looks.titles[0].text, text: 'These words are spoken' }, words: ['These', 'words', 'are', 'spoken'].map((w, n) => ({ w, t0: n * 0.22, t1: n * 0.22 + 0.2 })) })];
      cap.push(q);
    } else c.tracks.forEach((l, n) => v[n].clips.push(at(l[0])));
  });
  seq('main', [...v, ...cap], { hdr: hdr || undefined, bg: '#000000' });
  p.active = "main";
  p.seqOrder = ["main", "nest"];
  return { p, names: list.map((c) => c.name) };
}
const only = process.argv[2] === 'new';
fs.mkdirSync(T, { recursive: true });
if (!only) {
  const { launch, imp, jobsDone } = await import('../tests/e2e/harness.mjs');
  const { app, page, errs } = await launch();
  await imp(page, ['camA.mp4', 'camB.mp4', 'film24.mov', 'phone_rot.mp4', 'hlg.mp4', 'green.mp4', 'alpha.mov', 'still.png']);
  await jobsDone(page);
  const [p0, base] = await page.evaluate(() => {
    const r = window.__rw;
    r.setUI({ dialog: null });
    const m = Object.values(r.proj().media).find((x) => x.name === 'camA.mp4');
    r.C.addAtPlayhead([m.id], 0, r.seq().tracks.find((t) => t.kind === 'video').id, undefined, 'overwrite');
    if (r.ui().dialog) {
      const g = r.ui().dialog.data.go;
      r.setUI({ dialog: null });
      g(false);
    }
    const c = r.seq().tracks.flatMap((t) => t.clips).find((c) => c.mediaId === m.id);
    return [JSON.parse(JSON.stringify(r.proj())), JSON.parse(JSON.stringify(c))];
  });
  for (const hdr of [false, true]) {
    const n = hdr ? 'hdr' : 'sdr',
      { p, names } = project(p0, base, hdr);
    fs.writeFileSync(T + n + '.mppro', JSON.stringify(p));
    fs.writeFileSync(T + n + '.names.json', JSON.stringify(names));
    fs.rmSync(T + 'old-' + n, { recursive: true, force: true });
    fs.mkdirSync(T + 'old-' + n);
    const r = await page.evaluate(
      async ([p, out]) => {
        const r = window.__rw;
        r.store.setState({ project: p });
        await new Promise((z) => setTimeout(z, 500));
        const s = { ...r.PRESETS.find((p) => p.id === 'png').s, fps: { num: 1, den: 1 } };
        const id = await r.queueExport(s, out);
        if (!id) return { state: 'refused', toast: r.ui().toast?.text, d: r.ui().dialog?.type };
        return new Promise((res) => {
          const look = () => {
            const q = r.useQ.getState().q.find((x) => x.id === id);
            if (q.state === 'done' || q.state === 'error') res(q);
            else setTimeout(look, 300);
          };
          look();
        });
      },
      [p, T + 'old-' + n + '/f.png'],
    );
    console.log(n, names.length, 'cases:', JSON.stringify({ ...r, spec: undefined }).slice(0, 400));
  }
  errs.slice(0, 10).forEach((e) => console.log(e));
  await app.close2();
}
for (const n of ['sdr', 'hdr']) {
  const bin = path.join(here, 'target/release/motion-picture-pro');
  fs.rmSync(T + 'new-' + n, { recursive: true, force: true });
  console.log(String(execFileSync(bin, ['--frames', T + n + '.mppro', T + 'new-' + n, STEP])));
}
console.log(String(execFileSync('python3', [path.join(here, 'compare.py'), T])));
