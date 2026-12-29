// Takes every picture in the guide from the real app. Footage is the procedural demo set (tests/docs/scene.c).
import { TEST } from '../env.mjs';
import { launch, jobsDone, at } from '../e2e/harness.mjs';
import fs from 'node:fs';
import { execFileSync as X } from 'node:child_process';
const D = TEST + 'demo/',
  RAW = TEST + 'docshots/',
  part = process.argv[2] || 'all';
fs.mkdirSync(RAW, { recursive: true });
const { app, page, errs } = await launch({ w: 1600, h: 940 });
const R = (f, a) => page.evaluate(f, a),
  wait = (t) => page.waitForTimeout(t);
const snap = async (n, sel, pad = 0) => {
  let clip;
  if (sel) {
    const b = await page.locator(sel).first().boundingBox();
    clip = {
      x: Math.max(0, b.x - pad),
      y: Math.max(0, b.y - pad),
      width: Math.min(1600 - Math.max(0, b.x - pad), b.width + 2 * pad),
      height: Math.min(940 - Math.max(0, b.y - pad), b.height + 2 * pad),
    };
  }
  await page.screenshot({ path: RAW + n + '.png', clip });
};
const frame = async (n) =>
  fs.writeFileSync(
    RAW + n + '.png',
    Buffer.from((await R(() => window.__rw.views.program.canvas.toDataURL('image/png'))).split(',')[1], 'base64'),
  );
await R(() => {
  const r = window.__rw;
  r.id = (n) => Object.values(r.proj().media).find((x) => x.name === n)?.id;
  r.blank = () => {
    r.setUI({ focus: 'timeline', dialog: null, sel: [], selTrans: null });
    r.C.selectAll();
    r.C.del();
  };
  r.mod = (f) => {
    const p = structuredClone(r.proj());
    const o = f(p, p.sequences[p.active]);
    r.store.setState({ project: p });
    return o;
  };
  r.put = (n, at, a, b, v) => {
    const ids = r.mod((p, s) => r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[r.id(n)], at, a, b), 'overwrite', v));
    r.setUI({ sel: ids });
    return ids;
  };
  r.clip = (id) => r.O.find(r.seq(), id).clip;
  r.vt = (i) => r.seq().tracks.filter((t) => t.kind === 'video')[i].id;
});
const imp = (l) =>
  R(
    (l) => window.__rw.importFiles(l),
    l.map((n) => D + n),
  );
await imp([
  'Coast.mp4',
  'Mountains.mp4',
  'City.mp4',
  'Road.mp4',
  'Music.m4a',
  'Narration.wav',
  'Vertical.png',
  'Balloon green screen.png',
]);
await jobsDone(page);
await wait(1200);
const ws = async (n) => {
  await R((n) => window.__rw.setUI({ workspace: n }), n);
  await wait(700);
};
if (part === 'all' || part === 'app') {
  await R(() => {
    const r = window.__rw;
    r.mod((p, s) => {
      p.name = 'Weekend trip';
      s.name = 'Main edit';
    });
    r.setUI({ dialog: { type: 'welcome' } });
  });
  await wait(400);
  await snap('start', '.dlg', 0);
  await R(() => window.__rw.setUI({ dialog: null }));
  const ids = await R(() => {
    const r = window.__rw,
      o = {};
    o.a = r.put('Coast.mp4', 0, 0, 5)[0];
    o.b = r.put('Mountains.mp4', 150, 0, 4.5)[0];
    o.c = r.put('Road.mp4', 285, 0, 5)[0];
    o.d = r.put('City.mp4', 435, 0, 5)[0];
    o.n = r.put('Narration.wav', 60, 0, 16)[0];
    o.m = r.mod((p, s) => {
      if (s.tracks.filter((t) => t.kind === 'audio').length < 2) r.O;
      return null;
    });
    return o;
  });
  await R((o) => {
    const r = window.__rw;
    r.C.addTrack('audio');
    const a = r.seq().tracks.filter((t) => t.kind === 'audio');
    const free = a.find((t) => !t.clips.length);
    r.mod((p, s) =>
      r.O.placeClips(s, r.O.clipsFromMedia(p, s, p.media[r.id('Music.m4a')], 0, 0, 19.5), 'overwrite', undefined, free.id),
    );
    const tr = (l, rr, type) =>
      r.mod((p, s) => r.O.addTransition(s, s.tracks.find((t) => t.clips.some((c) => c.id === l)).id, type, 20, l, rr));
    tr(o.a, o.b, 'dissolve');
    tr(o.c, o.d, 'whip');
    r.seek(18);
    r.setUI({ sel: [] });
    r.C.addGenerated('text', { text: { ...{} } }.x || {}, 12);
  }, ids);
  await R(() => {
    const r = window.__rw;
    r.mod((p, s) => {
      for (const t of s.tracks)
        for (const c of t.clips)
          if (c.type === 'text') {
            c.text.text = 'Weekend trip';
            Object.assign(c.text.style, { font: 'Archivo', weight: 900, size: 190, shadow: 30 });
            c.text.animIn = 'rise';
            c.text.animUnit = 'line';
            c.name = 'Title';
            c.start = 15;
            c.dur = 105;
          }
      s.markers.push(
        { id: 'k1', t: 0, dur: 0, name: 'Intro', color: '#f2c744', note: '' },
        { id: 'k2', t: 285, dur: 0, name: 'On the road', color: '#5a8fd6', note: '' },
      );
    });
  });
  await wait(400);
  const title = await R(
    () =>
      window.__rw
        .seq()
        .tracks.flatMap((t) => t.clips)
        .find((c) => c.type === 'text').id,
  );
  await R((id) => window.__rw.setUI({ sel: [id], inspectorTab: 'text' }), title);
  await R(() => window.__rw.C.fit());
  await at(page, 72);
  await wait(900);
  await snap('edit');
  await snap('timeline', '.a-bot');
  await snap('panel-media', '.a-left');
  for (const [n, t] of [
    ['panel-effects', 'Effects'],
    ['panel-titles', 'Titles'],
    ['panel-transitions', 'Transitions'],
  ]) {
    await page.click(`.a-left .tabs >> text="${t}"`);
    await wait(400);
    await snap(n, '.a-left');
  }
  await page.click('.a-left .tabs >> text="Media"');
  // keyframes
  await R((b) => {
    const r = window.__rw;
    r.mod((p, s) => {
      const c = r.O.find(s, b).clip;
      c.tf.scale = {
        k: [
          { t: 0, v: 100, e: 'ease' },
          { t: 60, v: 128, e: 'ease' },
          { t: 125, v: 108, e: 'linear' },
        ],
      };
    });
    r.setUI({ sel: [b], inspectorTab: 'video' });
  }, ids.b);
  await at(page, 210);
  await wait(300);
  await page.locator('.prow', { hasText: 'Scale' }).locator('label').click({ button: 'right' });
  await page.click('text="Show keyframe graph"');
  await wait(400);
  await snap('keyframes', '.a-right');
  // beats
  await R(() => window.__rw.Smart.findBeatsFor(window.__rw.id('Music.m4a')));
  await wait(300);
  await R(() => {
    const r = window.__rw;
    r.setUI({ zoom: 6, scrollX: 0, sel: [] });
    r.mod((p, s) => {
      s.tracks.forEach((t) => {
        t.height = t.kind === 'video' ? 34 : t.clips.some((c) => c.name === 'Music.m4a') ? 110 : 40;
      });
    });
    r.setUI({ toast: null });
    r.seek(118);
  });
  await wait(500);
  await snap('beats', '.a-bot');
  await R(() => {
    const r = window.__rw;
    r.mod((p, s) => {
      s.tracks.forEach((t) => {
        t.height = 56;
      });
    });
    r.C.fit();
  });
  // color
  await R((o) => {
    const r = window.__rw;
    r.mod((p, s) => {
      const c = r.O.find(s, o.b).clip;
      r.setUI({ sel: [o.b] });
    });
    r.C.ensureGrade([o.b]);
    r.mod((p, s) => {
      const g = r.O.find(s, o.b).clip.grade;
      g.primary.contrast = 16;
      g.primary.temp = 12;
      g.primary.vibrance = 26;
      g.primary.lift = { x: -0.16, y: 0.06, l: 0 };
      g.primary.gain = { x: 0.13, y: 0.05, l: 0 };
      g.curves.m = [
        [0, 0],
        [0.27, 0.21],
        [0.74, 0.8],
        [1, 1],
      ];
    });
    r.setUI({ sel: [o.b] });
  }, ids);
  await at(page, 215);
  await ws('color');
  await wait(900);
  await snap('color');
  // audio
  await R((o) => {
    const r = window.__rw;
    r.setUI({ sel: [o.n] });
    r.mod((p, s) => {
      const a = s.tracks.filter((t) => t.kind === 'audio');
      const n = a.find((t) => t.clips.some((c) => c.id === o.n)),
        m = a.find((t) => t !== n);
      m.duck.on = true;
      m.duck.source = n.id;
      m.name = 'Music';
      n.name = 'Voice';
      m.gain = -6;
    });
  }, ids);
  await ws('audio');
  await page.locator('.strip', { hasText: 'Music' }).locator('.sname').click();
  await page.locator('.a-right >> text="Clear voice"').click();
  await wait(500);
  await snap('audio');
  // captions
  await ws('captions');
  await R(async () => {
    const r = window.__rw;
    await r.Cap.transcribe([r.id('Narration.wav')], 'parakeet-en');
  });
  await jobsDone(page);
  await wait(500);
  await page.click('text="Create captions" >> nth=-1');
  await wait(600);
  await page.locator('.tcard', { hasText: 'Creator yellow' }).click();
  await R(() => {
    const r = window.__rw,
      c = r.seq().tracks.find((t) => t.kind === 'caption').clips[1];
    r.seek(c.start + 18);
  });
  await wait(900);
  await snap('captions');
  // deliver
  await R(() => window.__rw.setUI({ toast: null }));
  await ws('deliver');
  await page.locator('.presets button', { hasText: 'YouTube' }).first().click();
  await wait(500);
  await snap('deliver');
  await ws('edit');
  // masks
  await R((o) => {
    const r = window.__rw;
    r.setUI({ sel: [o.c], inspectorTab: 'masks' });
  }, ids);
  await at(page, 340);
  await page.click('.a-right >> text="Ellipse"');
  await wait(500);
  await snap('mask', '.a-mid');
  await page.click('.a-right >> [title="Delete mask"]');
  // dialogs
  for (const [n, d] of [
    ['dlg-reframe', { type: 'reframe', data: {} }],
    ['dlg-matte', { type: 'matte', data: { id: ids.a } }],
    ['dlg-prefs', { type: 'prefs' }],
    ['dlg-interpret', { type: 'interpret', data: { ids: [await R(() => window.__rw.id('Coast.mp4'))] } }],
    ['dlg-sequence', { type: 'sequence', data: { id: await R(() => window.__rw.seq().id) } }],
  ]) {
    await R((d) => window.__rw.setUI({ dialog: d }), d);
    await wait(400);
    await snap(n, '.dlg');
  }
  await R(() => window.__rw.setUI({ dialog: null }));
  await R((o) => {
    window.__rw.setUI({ sel: [o.n], dialog: { type: 'silence', data: { id: o.n } } });
  }, ids);
  await wait(1500);
  await snap('silence', '.a-bot');
  await page.screenshot({ path: RAW + 'silence-full.png' });
  await R(() => window.__rw.setUI({ dialog: null }));
  await R(() => window.__rw.setUI({ dialog: { type: 'record' } }));
  await wait(2500);
  await snap('dlg-record', '.dlg');
  await R(() => window.__rw.setUI({ dialog: null }));
  // vertical
  await R(() => window.__rw.C.dupSeq(1080, 1920, '9x16'));
  await R(() => {
    const r = window.__rw;
    r.setUI({ sel: [], safe: true });
    r.seek(200);
  });
  await wait(900);
  await snap('vertical', '.a-mid');
  await R(() => window.__rw.setUI({ safe: false }));
  // multicam
  await imp(['CamA.mp4', 'CamB.mp4']);
  await jobsDone(page);
  await R(() => window.__rw.C.newSeq({ name: 'Interview', width: 1920, height: 1080, fps: { num: 30, den: 1 } }));
  await R(() => window.__rw.C.makeMulticam([window.__rw.id('CamA.mp4'), window.__rw.id('CamB.mp4')], 'Interview cams'));
  await jobsDone(page);
  await R(() => {
    const r = window.__rw;
    r.put('Interview cams', 0);
    r.seek(90);
    r.C.switchAngle(1);
    r.seek(200);
    r.C.switchAngle(0);
    r.seek(310);
    r.C.switchAngle(1);
    r.setUI({ multiview: true, sel: [] });
    r.C.fit();
    r.seek(150);
  });
  await wait(1500);
  await snap('multicam');
}
if (part === 'all' || part === 'masks') {
  // Balloon.mp4 is the demo balloon keyed over Mountains.mp4 with ffmpeg
  await imp(['Balloon.mp4']);
  await jobsDone(page);
  const id = await R(() => {
    const r = window.__rw;
    r.blank();
    r.mod((p, s) => {
      p.name = 'Weekend trip';
      s.name = 'Main edit';
    });
    const i = r.put('Balloon.mp4', 0)[0];
    r.setUI({ sel: [i], inspectorTab: 'masks', workspace: 'edit', previewScale: 1 });
    r.C.fit();
    return i;
  });
  await at(page, 40);
  await wait(500);
  await page.locator('.magic').click();
  const b = await page.locator('[data-testid=program]').boundingBox();
  await page.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.3);
  await page.waitForTimeout(500);
  const idle = () =>
    page.waitForFunction(() => !window.__rw.store.getState().jobs.some((j) => j.kind === 'select' || j.kind === 'vision'), null, {
      timeout: 300000,
    });
  await idle();
  await page.locator('.a-right button', { hasText: 'Whole' }).click();
  await idle();
  await wait(500);
  await R(() => window.__rw.setUI({ toast: null }));
  await snap('magic');
  await R(async (id) => {
    const r = window.__rw;
    r.C.addGenerated;
    r.mod((p, s) => {
      const c = r.O.find(s, id).clip;
      c.masks = [];
      c.effects = [
        { id: 'a', type: 'denoisev', enabled: true, params: {} },
        { id: 'b', type: 'glow', enabled: true, params: {} },
      ];
    });
    await r.Perf.setPerf({ readout: true });
    r.setUI({ sel: [], maskTool: 'edit', maskView: 'off', overlay: 'transform' });
  }, id);
  await wait(3500);
  await R(() => window.__rw.setUI({ dialog: { type: 'perf' } }));
  await wait(600);
  await R(() => window.rw.call('perf:stop'));
  await wait(1300);
  await R(() => {
    const r = window.__rw,
      P = r.Perf.usePerf,
      n = 120,
      h = P.getState().hist.at(-1);
    /* sample numbers for the picture: a laptop with integrated graphics while playing */ const s = Array.from(
      { length: n },
      (_, i) => {
        const w = i > 40 ? 1 : 0.3,
          q = (a) => a + 6 * Math.sin(i * 0.7) + 4 * Math.sin(i * 1.9);
        return {
          ...h,
          cpu: q(26 + 30 * w),
          app: q(12 + 24 * w),
          gpu: q(18 + 58 * w),
          gpuApp: q(8 + 52 * w),
          dec: 22,
          enc: 0,
          mem: (8.1 + i * 0.006) * 2 ** 30,
          memTotal: 15.4 * 2 ** 30,
          memApp: (1.7 + i * 0.004) * 2 ** 30,
          disk: q(9),
          diskRate: 21e6,
          fps: i > 40 ? 24 + 3 * Math.sin(i) : null,
          want: 30,
        };
      },
    );
    P.setState({
      hist: s,
      at: 40,
      finding: [
        {
          title: 'Reduce grain on Balloon.mp4',
          ms: 27,
          detail: 'This effect takes a large share of the time for each frame.',
          fix: { label: 'Turn the effect off', run() {} },
        },
        {
          title: 'Drawing the picture',
          ms: 39,
          detail: 'All the layers together take 39 ms for each frame. At 30 fps there are 33 ms.',
          bad: true,
          fix: { label: 'Render this section', run() {} },
        },
      ],
    });
  });
  await wait(250);
  await snap('perf', '.perfp', 0);
}
if (part === 'all' || part === 'gallery') {
  const L = await R(async () => {
    const e = await import('/x').catch(() => null);
    void e;
    return null;
  }).catch(() => null);
  void L;
  const defs = JSON.parse(fs.readFileSync(TEST + 'out/facts.json', 'utf8'));
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.setUI({ previewScale: 0.25, overlay: 'none' });
  });
  const base = {
      lumakey: 'City.mp4',
      glow: 'City.mp4',
      leak: 'Mountains.mp4',
      bars: 'Vertical.png',
      halftone: 'Coast.mp4',
      edges: 'City.mp4',
      rgb: 'City.mp4',
      glitch: 'City.mp4',
      vhs: 'City.mp4',
      chroma: 'Balloon green screen.png',
      duotone: 'Mountains.mp4',
      gradmap: 'Mountains.mp4',
      zoomblur: 'Road.mp4',
      pixel: 'City.mp4',
      posterize: 'Coast.mp4',
      scan: 'City.mp4',
      shake: 'Road.mp4',
    },
    over = {
      corner: { x0: 14, y0: 6, x1: -8, y1: 20, x2: -14, y2: -8, x3: 6, y3: -18 },
      lens: { k: 70, z: 80, ca: 60 },
      chroma: { key: '#00b840' },
      lumakey: { lo: 22 },
      wave: { a: 40 },
      blur: { r: 40 },
      dirblur: { r: 90 },
      sharpen: { amt: 250 },
      denoisev: { amt: 80 },
      grain: { amt: 90, sz: 3 },
      shake: { a: 60, rot: 6 },
      vignette: { amt: 90 },
      rgb: { r: 26 },
      outline: { w: 18 },
      border: { w: 40 },
      shadow: { r: 60, dist: 40, op: 85 },
      pixel: { s: 44 },
      vhs: { amt: 100, noiseAmt: 70 },
      glitch: { amt: 85 },
      zoomblur: { r: 55 },
      halftone: { s: 22 },
      letterbox: {},
      leak: { amt: 95 },
      glow: { amt: 260, th: 35, r: 60 },
    };
  const pickd = process.argv[3]?.split(',');
  if (pickd) {
    defs.effects = defs.effects.filter((e) => pickd.includes(e.type));
    defs.transitions = defs.transitions.filter((e) => pickd.includes(e.type));
    defs.looks = [];
    defs.titles = [];
  }
  for (const e of defs.effects) {
    await R(
      ([e, b, o]) => {
        const r = window.__rw;
        r.blank();
        if (['chroma', 'lumakey', 'shadow', 'outline'].includes(e.type))
          r.put(e.type === 'lumakey' ? 'Coast.mp4' : e.type === 'chroma' ? 'Coast.mp4' : 'Mountains.mp4', 0, 0, 3, r.vt(0));
        const ids = r.put(b, 0, 0, 3, ['chroma', 'lumakey', 'shadow', 'outline'].includes(e.type) ? r.vt(1) : r.vt(0));
        r.mod((p, s) => {
          const c = r.O.find(s, ids[0]).clip;
          if (['shadow', 'outline', 'border', 'corner'].includes(e.type)) c.tf.scale = 72;
          c.effects = [
            { id: 'e', type: e.type, enabled: true, params: { ...Object.fromEntries(e.params.map((q) => [q.k, q.def])), ...o } },
          ];
        });
        r.setUI({ sel: [] });
      },
      [e, base[e.type] || 'Coast.mp4', over[e.type] || {}],
    );
    await at(page, 41);
    await wait(80);
    await at(page, 40);
    await frame('fx-' + e.type);
  }
  for (const t of defs.transitions) {
    await R((t) => {
      const r = window.__rw;
      r.blank();
      const a = r.put('Coast.mp4', 0, 0, 2, r.vt(0))[0],
        b = r.put('City.mp4', 60, 1, 3, r.vt(0))[0];
      r.mod((p, s) => {
        const x = r.O.addTransition(s, s.tracks.find((q) => q.clips.some((c) => c.id === a)).id, t.type, 30, a, b);
        if (x && t.params) for (const q of t.params) x.params[q.k] = q.def;
      });
      r.setUI({ sel: [] });
    }, t);
    const f = { dissolve: 60, dipblack: 55, iris: 60, burn: 58, whip: 60, spin: 56, zoom: 56, flash: 53 }[t.type] ?? 59;
    await at(page, f + 1);
    await wait(60);
    await at(page, f);
    await frame('tr-' + t.type);
  }
  for (const l of defs.looks) {
    await R((l) => {
      const r = window.__rw;
      r.blank();
      const a = r.put('Mountains.mp4', 0, 0, 2, r.vt(0))[0];
      r.mod((p, s) => {
        r.O.find(s, a).clip.grade = l.grade;
      });
      r.setUI({ sel: [] });
    }, l);
    await at(page, 21);
    await at(page, 20);
    await frame('look-' + l.name.toLowerCase().replace(/ /g, '-'));
  }
  await R(() => {
    const r = window.__rw;
    r.blank();
    r.put('Mountains.mp4', 0, 0, 2, r.vt(0));
    r.setUI({ sel: [] });
  });
  await at(page, 20);
  await frame('look-none');
  for (const t of defs.titles) {
    await R((t) => {
      const r = window.__rw;
      r.blank();
      r.put('Coast.mp4', 0, 0, 5, r.vt(0));
      r.setUI({ sel: [] });
      r.C.addGenerated('text', t.clip, 0);
      r.setUI({ sel: [] });
    }, t);
    await at(page, 71);
    await at(page, 70);
    await frame('title-' + t.name.toLowerCase().replace(/ /g, '-'));
  }
}
console.log(errs.slice(0, 5).join('\n') || 'clean');
await app.close2();
process.exit(0);
