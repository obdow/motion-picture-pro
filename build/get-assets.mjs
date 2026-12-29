// Downloads the big files that don't belong in git from this project's own GitHub releases.
//   node build/get-assets.mjs            AI models and test media
//   node build/get-assets.mjs models     only the AI models, into vendor/models
//   node build/get-assets.mjs media      only the test media, into .test
// The release is made by .github/workflows/assets.yml. Its name is in build/assets.json.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync as run } from 'node:child_process';
const root = path.resolve(import.meta.dirname, '..'),
  { release } = JSON.parse(fs.readFileSync(path.join(root, 'build/assets.json'), 'utf8')),
  test = process.env.MPP_TEST || path.join(root, '.test'),
  all = { models: path.join(root, 'vendor/models'), media: test };
const repo = () => {
  if (process.env.GITHUB_REPOSITORY) return process.env.GITHUB_REPOSITORY;
  const url = run('git', ['remote', 'get-url', 'origin'], { cwd: root }).toString().trim();
  return /([^/:]+\/[^/]+?)(?:\.git)?\/?$/.exec(url)[1];
};
const get = (name, out) => {
  const R = repo(),
    part = out + '.part';
  try {
    run('curl', ['-fL', '--retry', '3', '-sS', '-o', part, `https://github.com/${R}/releases/download/${release}/${name}`], {
      stdio: ['ignore', 'inherit', 'pipe'],
    });
  } catch {
    // A private repository needs a sign-in, which the GitHub command line tool has.
    const list = JSON.parse(run('gh', ['api', `repos/${R}/releases/tags/${release}`]).toString()).assets,
      id = list.find((a) => a.name === name)?.id;
    if (!id) throw new Error(`${name} is not in the release ${release} of ${R}`);
    const f = fs.openSync(part, 'w');
    run('gh', ['api', '-H', 'Accept: application/octet-stream', `repos/${R}/releases/assets/${id}`], {
      stdio: ['ignore', f, 'inherit'],
    });
    fs.closeSync(f);
  }
  fs.renameSync(part, out);
};
const want = process.argv.slice(2).filter((a) => a in all);
for (const k of want.length ? want : Object.keys(all)) {
  const dir = all[k],
    mark = path.join(k === 'models' ? path.join(root, 'vendor') : dir, `.${k}-${release}`);
  if (fs.existsSync(mark)) continue;
  fs.mkdirSync(dir, { recursive: true });
  const name = k === 'models' ? 'models.tar' : 'test-media.tar',
    file = path.join(dir, name);
  console.log('Downloading', name);
  try {
    get(name, file);
    run('tar', ['-xf', name], { cwd: dir, stdio: 'inherit' });
    fs.writeFileSync(mark, '');
  } catch (e) {
    console.error(`Could not get ${name}: ${String(e.message).split('\n')[0]}`);
    process.exitCode = 1;
  } finally {
    fs.rmSync(file, { force: true });
    fs.rmSync(file + '.part', { force: true });
  }
}
