import { TEST } from '../env.mjs';
import { launch } from './harness.mjs';
import fs from 'node:fs';
const { app, page } = await launch();
const d = await page.evaluate(async () => {
  const r = window.__rw;
  return {
    cmds: r.C.COMMANDS.map((c) => [c.group, c.label, c.keys]),
    presets: r.PRESETS,
    keys: Object.keys(r),
    models: await window.rw.call('speech:models'),
  };
});
fs.writeFileSync(TEST + 'out/facts.json', JSON.stringify(d));
console.log(JSON.stringify(d));
await app.close2();
process.exit(0);
