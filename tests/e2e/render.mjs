import { launch, imp, jobsDone, code, at, SH } from './harness.mjs';
import fs from 'node:fs';
const { app, page, errs, shot } = await launch();
await imp(page, ['camA.mp4', 'camB.mp4', 'film24.mov', 'phone_rot.mp4', 'hlg.mp4', 'green.mp4', 'alpha.mov', 'still.png']);
await jobsDone(page);
await page.evaluate(() => {
  const r = window.__rw;
  r.id = (n) => Object.values(r.proj().media).find((x) => x.name === n).id;
  r.setUI({ dialog: null });
  r.add = (n, at, v) => {
    let out;
    r.C.addAtPlayhead([r.id(n)], at, r.seq().tracks.filter((t) => t.kind === 'video')[v].id, undefined, 'overwrite');
    if (r.ui().dialog) {
      const g = r.ui().dialog.data.go;
      r.setUI({ dialog: null });
      g(false);
    }
    return r.ui().sel[0];
  };
  r.px = (W = 320) => {
    const c = r.views.program.canvas,
      k = new OffscreenCanvas(W, Math.round((W * c.height) / c.width));
    k.getContext('2d').drawImage(c, 0, 0, k.width, k.height);
    return k;
  };
});
// raw-decoded formats: frame accuracy through FFmpeg and proxies, forward, back and random
for (const [n, prox, fr] of [
  ['film24.mov', true, 24000 / 1001],
  ['film24.mov', false, 24000 / 1001],
  ['hlg.mp4', true, 30],
  ['hlg.mp4', false, 30],
  ['camB.mp4', false, 30000 / 1001],
]) {
  await page.evaluate(
    ([n, p]) => {
      const r = window.__rw;
      r.setUI({ useProxies: p });
      r.editId = r.add(n, 0, 0);
      r.C.patch;
    },
    [n, prox],
  );
  const box = await page.evaluate(() => {
    const r = window.__rw,
      m = Object.values(r.proj().media).find((x) => x.id === r.C.primary('video').mediaId),
      k = Math.min(1920 / m.width, 1080 / m.height);
    return [(1920 - m.width * k) / 2 / 1920, (1080 - m.height * k) / 2 / 1080, (m.width * k) / 1920];
  });
  let bad = 0;
  const L = [0, 1, 2, 3, 10, 40, 41, 90, 30, 5, 77];
  for (const f of L) {
    await at(page, f);
    const c = await code(page, box[0], box[1], box[2]),
      w = Math.floor((f / 30) * fr + 0.05);
    if (Math.abs(c - w) > (fr === 30 ? 0 : 0)) {
      bad++;
      console.log(n, prox ? 'proxy' : 'direct', 'f', f, 'want', w, 'got', c);
    }
  }
  console.log(n, prox ? 'proxy' : 'direct', bad ? bad + ' BAD' : 'ok');
}
await page.evaluate(() => {
  const r = window.__rw;
  r.setUI({ useProxies: true });
  r.C.selectAll();
  r.C.del();
});
// contact sheets
const sheet = async (name, list, setup) => {
  const out = await page.evaluate(
    async ([list, setup]) => {
      const r = window.__rw,
        S = new OffscreenCanvas(320 * 6, 200 * Math.ceil(list.length / 6)),
        g = S.getContext('2d');
      g.fillStyle = '#222';
      g.fillRect(0, 0, S.width, S.height);
      const fn = new Function('r', 'k', 'return (' + setup + ')(r,k)');
      const slow = [];
      for (let i = 0; i < list.length; i++) {
        const f = fn(r, list[i]);
        r.seek(f);
        r.views.program.drawn = -1;
        r.views.program.refresh();
        const t0 = performance.now();
        while ((r.views.program.drawn !== f || r.views.program.busy) && performance.now() - t0 < 8000)
          await new Promise((z) => setTimeout(z, 15));
        const dt = performance.now() - t0;
        if (dt > 1500) slow.push(list[i] + ' ' + Math.round(dt));
        const c = r.px();
        g.drawImage(c, (i % 6) * 320, Math.floor(i / 6) * 200);
        g.fillStyle = '#fff';
        g.font = '13px sans-serif';
        g.fillText(list[i], (i % 6) * 320 + 4, Math.floor(i / 6) * 200 + 194);
        g.fillStyle = '#222';
      }
      const b = await S.convertToBlob({ type: 'image/jpeg', quality: 0.85 });
      return { d: Array.from(new Uint8Array(await b.arrayBuffer())), slow };
    },
    [list, setup],
  );
  fs.writeFileSync(SH + name + '.jpg', Buffer.from(out.d));
  if (out.slow.length) console.log(name, 'slow:', out.slow.join(', '));
};
const fx = [
  'blur',
  'dirblur',
  'zoomblur',
  'sharpen',
  'denoisev',
  'chroma',
  'lumakey',
  'glow',
  'shadow',
  'outline',
  'vignette',
  'leak',
  'grain',
  'vhs',
  'glitch',
  'rgb',
  'pixel',
  'scan',
  'halftone',
  'posterize',
  'edges',
  'corner',
  'lens',
  'wave',
  'shake',
  'mirror',
  'duotone',
  'bw',
  'invert',
  'gradmap',
  'letterbox',
  'border',
  'bars',
];
await page.evaluate(() => {
  const r = window.__rw;
  r.add('still.png', 0, 0);
  r.a = r.add('camA.mp4', 0, 1);
  r.C.patch = 0;
});
await sheet(
  'fx',
  fx,
  `(r,k)=>{ r.C.pick([r.a]); r.store.setState(s=>s); const P=r.O; r.setUI({sel:[r.a]}); const e={corner:{x0:12,y0:8,x1:-5,y2:-15,x3:9},chroma:{key:'#0a8f45'}}[k]||{}; const S=r.store.getState().project; r.C.addEffect; window.__rw.set=1; const pr=structuredClone(S); const c=P.find(pr.sequences[pr.active],r.a).clip; c.effects=[]; c.tf.scale=['bars','shadow','outline','border','glow','corner'].includes(k)?70:100; r.store.setState({project:pr}); r.C.addEffect(k); if(Object.keys(e).length){ const p2=structuredClone(r.store.getState().project); Object.assign(P.find(p2.sequences[p2.active],r.a).clip.effects[0].params,e); r.store.setState({project:p2}); } return 45; }`,
);
const tr = await page.evaluate(() => {
  const r = window.__rw;
  r.C.selectAll();
  r.C.del();
  r.a = r.add('camA.mp4', 0, 0);
  r.seek(60);
  r.C.splitAtPlayhead(true);
  r.setUI({ sel: [r.seq().tracks[0].clips[1].id] });
  r.C.del();
  r.b = r.add('still.png', 60, 0);
  return [
    'dissolve',
    'dipblack',
    'flash',
    'lumafade',
    'blurfade',
    'wipe',
    'iris',
    'clock',
    'blinds',
    'push',
    'slide',
    'whip',
    'zoom',
    'zoomout',
    'spin',
    'glitcht',
    'burn',
    'pixelt',
    'ripple',
    'inkmask',
  ];
});
await sheet(
  'trans',
  tr,
  `(r,k)=>{ const p=structuredClone(r.store.getState().project), s=p.sequences[p.active], t=s.tracks[0]; r.O.addTransition(s,t.id,k,30,t.clips[0].id,t.clips[1].id); r.store.setState({project:p}); return 57; }`,
);
await shot('03-trans');
console.log('comp error:', await page.evaluate(() => window.__rw.views.program.comp.error));
console.log(errs.slice(0, 20).join('\n'));
await app.close2();
process.exit(0);
