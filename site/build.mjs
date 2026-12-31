// Builds the website into native/dist/site: node site/build.mjs
//   index.html and compare.html from this folder, and the guide from docs/, which is the same one as in the app.
// The download button leads to the newest published version with an installer. Drafts don't count.
// The build stops if a link or picture goes nowhere.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const root = path.resolve(import.meta.dirname, '..'),
  P = (...a) => path.join(root, ...a),
  text = (...a) => fs.readFileSync(P(...a), 'utf8'),
  json = (...a) => JSON.parse(text(...a)),
  out = P('native/dist/site'),
  SLUG = 'obdow/motion-picture-pro',
  REPO = `https://github.com/${SLUG}`,
  HOME = 'https://obdow.github.io/motion-picture-pro/',
  esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
execFileSync('node', [P('build/make-docs.mjs')], { stdio: 'inherit' });
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(path.join(out, 'img'), { recursive: true });
fs.cpSync(P('native/dist/guide'), path.join(out, 'guide'), { recursive: true });

// ---- the newest version ----
const found = JSON.parse(execFileSync('gh', ['api', `repos/${SLUG}/releases?per_page=30`], { encoding: 'utf8' }))
  .filter((r) => !r.draft)
  .map((r) => ({ r, file: r.assets.find((a) => a.name.endsWith('.exe')) }))
  .find((x) => x.file);
const name = found && found.r.tag_name.replace(/^v/, '').replace(/-beta\.(\d+)$/, ' beta $1'),
  button = (light) =>
    found
      ? `<a class="go${light}" href="${esc(found.file.browser_download_url)}">Download for Windows<small>Version ${esc(name)}, ${Math.round(found.file.size / 1e6)} MB</small></a>`
      : `<a class="go${light}" href="${REPO}/releases">See the versions on GitHub<small>The first version isn’t published yet</small></a>`;

// ---- parts of both pages ----
const effects = [...json('native/assets/looks.json').effects, ...json('native/assets/effects.json').effects],
  reel =
    'lensblur rays flare halation oil neon crt film8 glitch rain snow holo comic heat kaleido duotone tiltshift bokeh night embers leak ascii planet fog'
      .split(' ')
      .map((k) => effects.find((e) => e.type === k))
      .filter(Boolean)
      .map(
        (e) =>
          `<li><img src="guide/img/fx-${e.type}.webp" width="480" height="270" loading="lazy" alt=""><span>${esc(e.name)}</span></li>`,
      )
      .join('');
const c = json('site/compare.json'),
  table = `<table><thead><tr><td></td>${c.editors.map(([n, v]) => `<th scope="col">${esc(n)}<small>${esc(v)}</small></th>`).join('')}</tr></thead><tbody>${c.rows
    .map(
      ([what, ...l]) =>
        `<tr><th scope="row">${esc(what)}</th>${l.map((x, i) => `<td data-l="${esc(c.editors[i][0])}"${/^(No|Not listed)$/.test(x) ? ' class="off"' : ''}>${esc(x)}</td>`).join('')}</tr>`,
    )
    .join('')}</tbody></table>`;
if (c.rows.some((r) => r.length !== c.editors.length + 1)) throw new Error('A row in compare.json is too short or too long');
const parts = (file) => ({
  HEAD: `<meta name="viewport" content="width=device-width,initial-scale=1">
<link rel="icon" href="guide/icon.svg"><link rel="stylesheet" href="style.css"><link rel="canonical" href="${HOME}${file === 'index.html' ? '' : file}">
<meta property="og:title" content="Motion Picture Pro"><meta property="og:description" content="A free, open source video editor for Windows"><meta property="og:image" content="${HOME}share.jpg"><meta name="twitter:card" content="summary_large_image">`,
  TOP: `<header><nav aria-label="Main"><a class="home" href="index.html" aria-label="Motion Picture Pro, start page"><img src="guide/icon.svg" alt=""><span>Motion Picture Pro</span></a><a href="compare.html">Compare</a><a href="guide/index.html">Guide</a><a href="index.html#download">Download</a></nav></header>`,
  FOOT: `<footer class="band"><nav aria-label="More"><a href="guide/index.html">Guide</a><a href="compare.html">Compare</a><a href="guide/index.html#troubleshooting">Troubleshooting</a><a href="guide/index.html#privacy">Privacy</a><a href="${REPO}/issues">Report a problem</a><a href="${REPO}">Source code</a></nav><p>Motion Picture Pro is free software under the GNU General Public License, version 3 or later. It comes without any warranty.</p></footer>`,
  BUTTON: button(file === 'compare.html' ? ' light' : ''),
  REPO,
  EFFECTS: effects.length,
  TRANSITIONS: json('native/assets/looks.json').transitions.length,
  REEL: reel,
  TABLE: table,
  CHECKED: c.checked,
  SOURCES: c.sources.map(([n, u]) => `<li><a href="${esc(u)}">${esc(n)}</a></li>`).join(''),
});
for (const f of ['index.html', 'compare.html']) {
  const p = parts(f);
  fs.writeFileSync(
    path.join(out, f),
    text('site', f).replace(/%([A-Z]+)%/g, (m, k) => p[k] ?? bad(`${f}: ${m} is unknown`)),
  );
}
for (const f of ['style.css', 'share.jpg']) fs.copyFileSync(P('site', f), path.join(out, f));
// In the app the guide stands alone. Here it leads back to the website.
const guide = path.join(out, 'guide/index.html'),
  before = fs.readFileSync(guide, 'utf8'),
  after = before.replace(
    '</header>',
    '<a href="../index.html" style="font:400 16px IBM Plex Sans,sans-serif">Website</a></header>',
  );
if (after === before) bad('The guide has no place for the link to the website');
fs.writeFileSync(guide, after);

// ---- checks ----
function bad(m) {
  console.error('The website has a problem: ' + m);
  process.exit(1);
}
for (const f of ['index.html', 'compare.html']) {
  const h = fs.readFileSync(path.join(out, f), 'utf8');
  for (const [, u] of h.matchAll(/(?:href|src)="([^"]+)"/g)) {
    if (/^https:/.test(u)) continue;
    const [file, id] = u.split('#'),
      to = path.join(out, file);
    if (file.startsWith('img/')) {
      if (!fs.existsSync(P('docs/images', path.basename(file)))) bad(`${f}: no picture ${file}`);
      fs.copyFileSync(P('docs/images', path.basename(file)), to);
    } else if (!fs.existsSync(to)) bad(`${f}: ${u} goes nowhere`);
    if (id && !fs.readFileSync(to, 'utf8').includes(`id="${id}"`)) bad(`${f}: ${u} goes nowhere`);
  }
}
console.log(`Website: ${found ? 'download of ' + found.file.name : 'no published version yet, so the button leads to GitHub'}`);
