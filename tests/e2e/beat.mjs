const REF = {
  'beat.wav': [128, 0.37],
  'bt_house.wav': [124, 0.21],
  'bt_rock.wav': [96, 0.55],
  'bt_hiphop.wav': [84, 0.1],
  'bt_dnb.wav': [172, 0.3],
};
import { launch, imp, jobsDone } from './harness.mjs';
const { app, page } = await launch();
await imp(page, process.argv.slice(2));
await jobsDone(page);
for (const n of process.argv.slice(2)) {
  const b = await page.evaluate(async (n) => {
    const r = window.__rw,
      id = Object.values(r.proj().media).find((x) => x.name === n).id;
    await r.Smart.findBeatsFor(id);
    return r.proj().media[id].beats;
  }, n);
  const [g, o] = REF[n],
    q = (b?.t || []).map((t) => ((t - o) * g) / 60),
    e = q.map((v) => v - Math.round(v));
  console.log(
    n,
    'true',
    g,
    'found',
    b?.bpm,
    'beats',
    q.length,
    'mean phase',
    (e.reduce((a, v) => a + v, 0) / e.length).toFixed(3),
    'worst',
    Math.max(...e.map(Math.abs)).toFixed(3),
    'first',
    q
      .slice(0, 4)
      .map((v) => v.toFixed(2))
      .join(' '),
  );
}
await app.close2();
process.exit(0);
