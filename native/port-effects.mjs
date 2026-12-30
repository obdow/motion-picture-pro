// Copies the effects, transitions and graphics programs of the current app into assets/looks.json, so both versions use the same formulas.
// Run it after a change in src/render:   node native/port-effects.mjs
import { build } from 'esbuild';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
const here = path.dirname(new URL(import.meta.url).pathname),
  tmp = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'mpp-')), 'x.mjs');
await build({
  stdin: {
    contents: `export * as G from './src/render/glsl'; export * as E from './src/render/effects'; export * as F from './src/core/factory'; export * as L from './src/core/looks';`,
    resolveDir: path.join(here, '..'),
    loader: 'ts',
  },
  bundle: true,
  format: 'esm',
  platform: 'node',
  outfile: tmp,
  logLevel: 'error',
});
const { G, E, F, L } = await import(tmp);
const probe = (fn, d) => {
  if (!fn) return 0;
  // Every effect that works on a smaller picture does so by half its radius. Checked here, so a new kind cannot slip through.
  const at = (r, px) => fn(Object.fromEntries(d.params.map((q) => [q.k, q.k === 'r' ? r : 0])), px);
  for (const [r, px, w] of [[18, 1, 1], [22, 1, 2], [50, 1, 4], [98, 1, 8], [50, 0.5, 2]])
    if (at(r, px) !== w) throw new Error('New way to shrink the picture in ' + d.type);
  return 1;
};
const effects = E.EFFECTS.map((d) => ({
  type: d.type,
  name: d.name,
  cat: d.cat,
  params: d.params,
  passes: d.passes.map((p) => ({ frag: p.frag, dir: p.dir || [0, 0], down: probe(p.down, d) })),
  pads: !!d.pad,
  time: !!d.time,
  first: !!d.first,
}));
const shaders = Object.fromEntries(Object.entries(G).filter(([k, v]) => typeof v === 'string' && k !== 'VERT'));
const looks = {
  titles: L.TITLES.map(({ name, cat, make }) => ({ name, cat, text: make().text })),
  grades: L.LOOKS,
  captions: L.CAPTION_LOOKS,
  fonts: L.FONTS,
};
const voices = F.VOICE_PRESETS.map((v) => ({ name: v.name, fx: v.fx().map(({ type, params }) => ({ type, params })) }));
fs.writeFileSync(
  path.join(here, 'assets/looks.json'),
  JSON.stringify({ shaders, effects, transitions: E.TRANSITIONS, audioTransitions: E.AUDIO_TRANSITIONS, audioFx: F.AUDIO_FX, voices, looks }, null, 1) + '\n',
);
console.log(effects.length, 'effects,', E.TRANSITIONS.length, 'transitions,', Object.keys(shaders).length, 'shaders;', looks.titles.length, 'titles');
