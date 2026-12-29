import { launch, imp, jobsDone, at, SH } from './harness.mjs';
import fs from 'node:fs';
const { app, page, errs, shot } = await launch();
await imp(page, ['camA.mp4', 'camB.mp4', 'film24.mov', 'phone_rot.mp4', 'hlg.mp4', 'green.mp4', 'alpha.mov', 'still.png']);
await jobsDone(page);
const out = await page.evaluate(async () => {
  const r = window.__rw,
    L = [],
    id = (n) => Object.values(r.proj().media).find((x) => x.name === n).id;
  const S = new OffscreenCanvas(320 * 6, 200 * 6),
    g = S.getContext('2d');
  let n = 0;
  const blank = () => {
    r.C.selectAll();
    r.setUI({ focus: 'timeline' });
    r.C.del();
  };
  const add = (nm, a, v) => {
    r.C.addAtPlayhead([id(nm)], a, r.seq().tracks.filter((t) => t.kind === 'video')[v].id, undefined, 'overwrite');
    if (r.ui().dialog) {
      const q = r.ui().dialog.data.go;
      r.setUI({ dialog: null });
      q(false);
    }
    return r.ui().sel.find((i) => r.O.find(r.seq(), i).track.kind === 'video');
  };
  const mod = (i, f) => {
    const p = structuredClone(r.proj());
    f(r.O.find(p.sequences[p.active], i).clip, p);
    r.store.setState({ project: p });
  };
  const snap = async (nm, f = 30) => {
    r.setUI({ sel: [] });
    r.seek(f);
    r.views.program.drawn = -1;
    r.views.program.refresh();
    const t = performance.now();
    while ((r.views.program.drawn !== f || r.views.program.busy) && performance.now() - t < 8000)
      await new Promise((z) => setTimeout(z, 20));
    const c = r.views.program.canvas;
    g.drawImage(c, (n % 6) * 320, Math.floor(n / 6) * 200, 320, 180);
    g.fillStyle = '#fff';
    g.font = '13px sans-serif';
    g.fillText(nm, (n % 6) * 320 + 4, Math.floor(n / 6) * 200 + 194);
    n++;
  };
  const grade = async (nm, f) => {
    blank();
    const c = add('camA.mp4', 0, 0);
    r.setUI({ sel: [c] });
    r.C.ensureGrade();
    mod(c, (k) => f(k.grade, k));
    await snap(nm);
  };
  blank();
  add('hlg.mp4', 0, 0);
  await snap('hlg proxy');
  r.setUI({ useProxies: false });
  await snap('hlg direct');
  r.setUI({ useProxies: true });
  blank();
  add('film24.mov', 0, 0);
  await snap('prores');
  blank();
  add('phone_rot.mp4', 0, 0);
  await snap('phone rotated');
  {
    const i = r.seq().tracks[0].clips[0].id;
    r.setUI({ sel: [i] });
    r.C.addEffect('bars');
    await snap('phone + blur fill');
  }
  blank();
  add('still.png', 0, 0);
  add('alpha.mov', 0, 1);
  await snap('alpha over still');
  blank();
  add('still.png', 0, 0);
  let gg = add('green.mp4', 0, 1);
  r.setUI({ sel: [gg] });
  r.C.addEffect('chroma');
  mod(gg, (k) => {
    k.effects[0].params.key = '#14be3c';
  });
  await snap('green key');
  mod(gg, (k) => {
    k.effects[0].params.view = 1;
  });
  await snap('key matte');
  await grade('no change', () => 0);
  await grade('exposure+1', (q) => {
    q.primary.exposure = 1;
  });
  await grade('contrast 60', (q) => {
    q.primary.contrast = 60;
  });
  await grade('temp 60', (q) => {
    q.primary.temp = 60;
  });
  await grade('sat 0', (q) => {
    q.primary.saturation = 0;
  });
  await grade('lift blue', (q) => {
    q.primary.lift = { x: -0.5, y: -0.8, l: 0 };
  });
  await grade('gain +.5', (q) => {
    q.primary.gain.l = 0.5;
  });
  await grade('hi -80 sh +80', (q) => {
    q.primary.highlights = -80;
    q.primary.shadows = 80;
  });
  await grade('s-curve', (q) => {
    q.curves.m = [
      [0, 0],
      [0.25, 0.1],
      [0.75, 0.9],
      [1, 1],
    ];
  });
  await grade('hue/sat curve', (q) => {
    q.curves.hueSat = [
      [0.3, 0.5],
      [0.4, 0],
      [0.5, 0.5],
    ];
  });
  await grade('secondary sel', (q) => {
    q.secondaries = [
      {
        id: 'a',
        name: 'x',
        enabled: true,
        hue: 145,
        hueW: 40,
        satLo: 20,
        satHi: 100,
        lumLo: 0,
        lumHi: 100,
        soft: 10,
        invert: false,
        exposure: 0,
        saturation: 100,
        hueShift: 0,
        temp: 0,
        contrast: 0,
        useMask: false,
      },
    ];
    q.showMask = 'a';
  });
  await grade('secondary hue', (q) => {
    q.secondaries = [
      {
        id: 'a',
        name: 'x',
        enabled: true,
        hue: 145,
        hueW: 40,
        satLo: 20,
        satHi: 100,
        lumLo: 0,
        lumHi: 100,
        soft: 10,
        invert: false,
        exposure: 0,
        saturation: 100,
        hueShift: 120,
        temp: 0,
        contrast: 0,
        useMask: false,
      },
    ];
  });
  const m0 = {
    id: 'm',
    type: 'ellipse',
    invert: false,
    mode: 'add',
    enabled: true,
    x: 35,
    y: 45,
    w: 40,
    h: 60,
    rotation: 20,
    feather: 40,
    opacity: 100,
    points: [],
  };
  await grade('ellipse mask', (q, k) => {
    k.masks = [m0];
  });
  await grade('2 masks subtract', (q, k) => {
    k.masks = [
      { ...m0, type: 'rect', w: 80, h: 80, x: 50, y: 50, rotation: 0 },
      { ...m0, id: 'b', mode: 'subtract' },
    ];
  });
  blank();
  {
    add('still.png', 0, 0);
    const c = add('camA.mp4', 0, 1);
    r.setUI({ sel: [c] });
    r.C.addEffect('shadow');
    mod(c, (k) => {
      k.tf.scale = 55;
      k.tf.rotation = 12;
      k.tf.tiltY = 35;
      k.tf.radius = 60;
      k.effects[0].params.r = 60;
      k.effects[0].params.dist = 40;
    });
    await snap('PiP shadow tilt');
    mod(c, (k) => {
      k.effects[0].type = 'outline';
      k.effects[0].params = { color: '#ffffff', w: 14 };
      k.tf.tiltY = 0;
    });
    await snap('PiP outline');
    mod(c, (k) => {
      k.effects = [];
      k.blend = 'screen';
      k.tf.scale = 100;
      k.tf.radius = 0;
      k.tf.rotation = 0;
    });
    await snap('screen');
    mod(c, (k) => {
      k.blend = 'luminosity';
    });
    await snap('luminosity');
  }
  blank();
  add('camA.mp4', 0, 0);
  r.C.addGenerated('adjustment', {}, 0, r.seq().tracks.filter((t) => t.kind === 'video')[1].id);
  r.C.addEffect('bw');
  mod(r.ui().sel[0], (k) => {
    k.masks = [{ ...m0, type: 'rect', x: 75, y: 50, w: 50, h: 100, rotation: 0, feather: 0 }];
  });
  await snap('adjustment half');
  for (const nm of ['mix']) {
    blank();
    const c = add('camA.mp4', 0, 0);
    r.setUI({ sel: [c] });
    mod(c, (k) => {
      k.speed = 0.5;
      k.frameBlend = true;
    });
    await snap('blend 50%', 31);
    mod(c, (k) => {
      k.speed = 1;
      k.reverse = true;
    });
    await snap('reversed f30');
  }
  const b = await S.convertToBlob({ type: 'image/jpeg', quality: 0.88 });
  return Array.from(new Uint8Array(await b.arrayBuffer()));
});
fs.writeFileSync(SH + 'look.jpg', Buffer.from(out));
console.log(errs.join('\n'));
console.log(await page.evaluate(() => window.__rw.views.program.comp.error));
await app.close2();
process.exit(0);
