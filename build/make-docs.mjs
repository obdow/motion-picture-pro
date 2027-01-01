// Builds the guide that ships with the app: docs/pages/*.md -> native/dist/guide. It works on any web server.
// Shortcuts, effect settings, presets and formats come from the source, and the build stops if a page names a button, menu, shortcut, link or picture that does not exist.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { marked } from 'marked';
const root = path.resolve(import.meta.dirname, '..'),
  P = (...a) => path.join(root, ...a),
  text = (...a) => fs.readFileSync(P(...a), 'utf8'),
  json = (...a) => JSON.parse(text(...a)),
  out = P('native/dist/guide'),
  errors = [],
  bad = (m) => errors.push(m);
const version = /^version = "([^"]+)"/m.exec(text('native/Cargo.toml'))[1],
  nav = json('docs/nav.json'),
  blurbs = json('docs/blurbs.json');
// ---- facts from the app ----
const read = (d) =>
    fs
      .readdirSync(P(d), { withFileTypes: true })
      .flatMap((e) => (e.isDirectory() ? read(`${d}/${e.name}`) : /\.(rs|json)$/.test(e.name) ? [text(d, e.name)] : [])),
  // line breaks and trailing commas from the formatter don't matter here
  SRC = [...read('native/src'), ...read('native/assets')]
    .join('\n')
    .replace(/\s+/g, ' ')
    .replace(/([[(]) /g, '$1')
    .replace(/,? ([\])])/g, '$1')
    .replace(/\\"/g, '"');
// Everything that a pattern finds. A pattern that finds too little means that the source looks different now.
const facts = (what, least, s, re) => {
  const l = [...s.matchAll(re)];
  if (l.length < least) bad(`${what}: only ${l.length} found in the source. Update build/make-docs.mjs`);
  return l;
};
const looks = json('native/assets/looks.json'),
  newer = json('native/assets/effects.json').effects,
  more = json('native/assets/titles.json');
const COMMANDS = facts('shortcut groups', 5, text('native/src/cmd.rs'), /^ {4}"([^"]+)": \{\n([\s\S]*?)^ {4}\}/gm).flatMap(
  ([, group, l]) =>
    facts('shortcuts of ' + group, 1, l, /^ {8}"(\w+)" "([^"]+)" (\[.*?\]) \|a\|/gm).map(([, id, label, keys]) => ({
      id,
      label,
      group,
      keys: JSON.parse(keys),
    })),
);
// Motion Graphics Pro has most commands of the editor, some with other shortcuts, and some of its own.
const RUST = (name) => text('native/src/cmd.rs').split(`const ${name}: `)[1].split('];')[0].replace(/\\\\/g, '\\'),
  OTHER = new Map(
    facts('shortcuts of Motion Graphics Pro', 30, RUST('GRAPHICS'), /\("(\w+)", &\[([^\]]*(?:"[^"]*\][^"]*")?[^\]]*)\]\)/g).map(
      ([, id, l]) => [id, [...l.matchAll(/"([^"]+)"/g)].map((m) => m[1])],
    ),
  ),
  FILM = facts('commands for films only', 20, RUST('FILM'), /"(\w+)"/g).map((m) => m[1]),
  OWN = ['Drawing', 'Layers'],
  GRAPHICS = COMMANDS.filter((c) => !FILM.includes(c.id) && c.group !== 'Graphics').map((c) => ({
    ...c,
    keys: OTHER.get(c.id) || c.keys,
  }));
const PRESETS = facts(
  'presets',
  15,
  text('native/src/settings.rs').split('pub fn presets()')[1].split('\nimpl ')[0],
  /\bp\(\s*"\w+",\s*"([^"]+)",\s*"([^"]+)",([\s\S]*?)\),\n(?=\s*(?:p\(|\]))/g,
).map(([, name, note, s]) => ({
  name,
  note,
  hdr: /hdr: Some/.test(s),
  ext: /ext\("(\w+)"/.exec(s)?.[1] || (/mov\(/.test(s) ? 'mov' : 'mp4'),
}));
const A = {
  COMMANDS,
  PRESETS,
  EFFECTS: [...looks.effects, ...newer],
  TRANSITIONS: looks.transitions,
  LOOKS: looks.looks.grades,
  TITLES: [...looks.looks.titles, ...more.titles],
  FONTS: looks.looks.fonts,
  AUDIO_FX: looks.audioFx,
};
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;'),
  slug = (s) =>
    s
      .toLowerCase()
      .replace(/<[^>]+>/g, '')
      .replace(/&#?\w+;/g, '')
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '');
const KEY = { Left: '←', Right: '→', Up: '↑', Down: '↓' },
  kbd = (k) =>
    k
      .split(/\+(?=.)/)
      .map((x) => `<kbd>${esc(KEY[x] || x).replace(/[\\`*_|]/g, (c) => `&#${c.charCodeAt(0)};`)}</kbd>`)
      .join('<i>+</i>');
const cmd = (id, l) => {
  const c = l.find((x) => x.id === id);
  if (!c?.keys.length) {
    bad(`unknown shortcut ${id}`);
    return '?';
  }
  return `<span class="k">${kbd(c.keys[0])}</span>`;
};
const label = (s, where) => {
  // The code names the program that is running.
  if (!SRC.includes(s) && !SRC.includes(s.replace('Motion Picture Pro', '{}')))
    bad(`${where}: nothing in the app is called "${s}"`);
  return esc(s);
};
const have = new Set(fs.readdirSync(P('docs/images'))),
  pic = (n, alt, cls = '') => {
    if (!have.has(n + '.webp')) bad(`missing picture ${n}`);
    return `<img class="${cls}" src="img/${n}.webp" alt="${esc(alt)}" loading="lazy">`;
  };
// ---- generated reference ----
const range = (p) =>
    p.type === 'color'
      ? 'color'
      : p.type === 'bool'
        ? 'on or off'
        : p.type === 'select'
          ? p.opts.join(', ')
          : `${p.min} to ${p.max}${p.unit || ''}`,
  dflt = (p) =>
    p.type === 'color'
      ? `<span class="sw" style="background:${p.def}"></span>${p.def}`
      : p.type === 'bool'
        ? p.def
          ? 'on'
          : 'off'
        : p.type === 'select'
          ? p.opts[p.def]
          : `${p.def}${p.unit || ''}`;
const set = (ps) =>
  ps?.length
    ? `<details><summary>${ps.length} setting${ps.length > 1 ? 's' : ''}</summary><table><thead><tr><th>Setting</th><th>Range</th><th>Starts at</th></tr></thead><tbody>${ps.map((p) => `<tr><td>${esc(p.label)}</td><td>${esc(range(p))}</td><td>${dflt(p)}</td></tr>`).join('')}</tbody></table></details>`
    : '';
const gallery = (list, kind, pre) =>
  [...new Set(list.map((e) => e.cat))]
    .map(
      (c) =>
        `\n## ${c}\n\n<div class="gal">${list
          .filter((e) => e.cat === c)
          .map((e) => {
            const t = e.about || blurbs[kind][e.type];
            if (!t) bad(`docs/blurbs.json has no description for ${kind} "${e.type}"`);
            return `<div>${pic(pre + e.type, `${e.name} example`)}<h3 class="q">${esc(e.name)}</h3><p>${esc(t)}${e.heavy ? ' <b>Heavy.</b>' : ''}</p>${e.presets?.length ? `<p>Presets: ${esc(e.presets.map((p) => p.name).join(', '))}</p>` : ''}${set(e.params)}</div>`;
          })
          .join('')}</div>\n`,
    )
    .join('');
const keys = (l) =>
  [...new Set(l.map((c) => c.group))]
    .map(
      (g) =>
        `\n## ${g}\n\n<div class="keys">${l
          .filter((c) => c.group === g)
          .map((c) => `<div><span>${esc(c.label)}</span><span class="k">${c.keys.map(kbd).join(' or ')}</span></div>`)
          .join('')}</div>\n`,
    )
    .join('');
const GEN = {
  shortcuts: () => keys(COMMANDS.filter((c) => !OWN.includes(c.group))),
  graphicskeys: () => keys(GRAPHICS.filter((c) => c.keys.length)),
  effectcount: () => String(A.EFFECTS.length),
  effects: () => gallery(A.EFFECTS, 'effects', 'fx-'),
  transitions: () => gallery(A.TRANSITIONS, 'transitions', 'tr-'),
  looks: () =>
    `<div class="gal">${[{ name: 'None' }, ...A.LOOKS].map((l) => `<div>${pic('look-' + slug(l.name), l.name)}<h3 class="q">${esc(l.name === 'None' ? 'No look' : l.name)}</h3></div>`).join('')}</div>`,
  titles: () =>
    [...new Set(A.TITLES.map((t) => t.cat))]
      .map(
        (c) =>
          `\n### ${c === 'Titles' ? 'Main titles' : c}\n\n<div class="gal">${A.TITLES.filter((t) => t.cat === c)
            .map((t) => `<div>${pic('title-' + slug(t.name), t.name)}<h3 class="q">${esc(t.name)}</h3></div>`)
            .join('')}</div>\n`,
      )
      .join(''),
  fonts: () => A.FONTS.join(', ') + '. All are free for commercial use.',
  audiofx: () =>
    A.AUDIO_FX.map(
      (f) =>
        `\n## ${f.name}\n\n${f.hint}.\n\n<div class="scroll"><table><thead><tr><th>Setting</th><th>Range</th><th>Starts at</th></tr></thead><tbody>${f.params.map((p) => `<tr><td>${esc(p.label)}</td><td>${p.min} to ${p.max}${p.unit ? ' ' + p.unit : ''}</td><td>${p.def}${p.unit ? ' ' + p.unit : ''}</td></tr>`).join('')}</tbody></table></div>\n`,
    ).join(''),
  presets: () =>
    `<div class="scroll"><table><thead><tr><th>Preset</th><th>What it makes</th><th>File</th></tr></thead><tbody>${A.PRESETS.map((p) => `<tr><td><b>${esc(p.name)}</b></td><td>${esc(p.note)}${p.hdr ? (/\.$/.test(p.note) ? '' : '.') + ' Shown for HDR sequences' : ''}</td><td>${p.ext.toUpperCase()}</td></tr>`).join('')}</tbody></table></div>`,
  fps: () =>
    facts('frame rates', 9, text('native/src/time.rs'), /\("([\d.]+)", fps\(/g)
      .map((m) => m[1])
      .join(', '),
  transforms: () =>
    facts('camera colors', 9, SRC, /\(InputTransform::(\w+), "([^"]+)"\)/g)
      .filter((x) => x[1] !== 'Auto')
      .map((x) => {
        const k = x[1].toLowerCase();
        if (!blurbs.transforms[k]) bad(`no description for camera color ${k}`);
        return `| ${x[2]} | ${blurbs.transforms[k]} |`;
      })
      .join('\n'),
};
const EXT = facts('file types', 30, SRC.split('pub const MEDIA: ')[1].split(';')[0], /"(\w+)"/g).map((m) => m[1]),
  IMG = 'png jpg jpeg webp gif bmp tif tiff heic avif psd exr dpx tga'.split(' '),
  AUD = 'mp3 wav aac m4a flac ogg opus wma aiff aif'.split(' '),
  ext = (k) =>
    EXT.filter((e) => (k === 'image' ? IMG.includes(e) : k === 'audio' ? AUD.includes(e) : !IMG.includes(e) && !AUD.includes(e)))
      .map((e) => e.toUpperCase())
      .join(', ');
// ---- pages ----
const ids = nav.flatMap((g) => g.pages),
  anchors = new Set(ids),
  links = [],
  pages = {};
for (const f of fs.readdirSync(P('docs/pages'))) if (!ids.includes(f.replace('.md', ''))) bad(`${f} is not in docs/nav.json`);
for (const id of ids) {
  let md = text('docs/pages', id + '.md');
  const title = /^# (.+)/.exec(md)[1];
  md = md.replace(/^# .+\n/, '');
  md = md
    .replace(/\{\{ext:(\w+)\}\}/g, (_, k) => ext(k))
    .replace(/\{\{(\w+)\}\}/g, (_, k) => (GEN[k] ? GEN[k]() : bad(`${id}: unknown block ${k}`)));
  const code = [];
  md = md.replace(/```[\s\S]*?```|`[^`\n]+`/g, (m) => `\u0001${code.push(m) - 1}\u0002`);
  md = md
    .replace(/\{k:(\w+)\}/g, (_, k) => cmd(k, COMMANDS))
    .replace(/\{g:(\w+)\}/g, (_, k) => cmd(k, GRAPHICS))
    .replace(/\{u:([^}]+)\}/g, (_, s) => `<b class="u">${label(s, id)}</b>`)
    .replace(
      /\{m:([^}]+)\}/g,
      (_, s) =>
        `<b class="u">${s
          .split(' > ')
          .map((x) => label(x, id))
          .join('<i> › </i>')}</b>`,
    );
  md = md.replace(
    /!\[([^\]]*)\]\(shot:([\w-]+)\)/g,
    (_, a, n) =>
      `<figure><button type="button" class="zoom" aria-label="Enlarge picture: ${esc(a)}">${pic(n, a, /^(dlg|panel|start|keyframes|v2-titles)/.test(n) ? 'small' : '')}</button></figure>`,
  );
  md = md
    .replace(
      /^:::(tip|note|warn)\n([\s\S]*?)\n:::$/gm,
      (_, k, t) => `<aside class="${k}"><b>${{ tip: 'Tip', note: 'Note', warn: 'Careful' }[k]}</b>\n\n${t}\n\n</aside>`,
    )
    .replace(/\u0001(\d+)\u0002/g, (_, i) => code[+i]);
  let html = marked.parse(md, { gfm: true }),
    h2 = [];
  html = html
    .replace(/<h([23])>([\s\S]*?)<\/h\1>/g, (_, n, t) => {
      const a = `${id}--${slug(t)}`;
      if (anchors.has(a)) bad(`${id}: two headings called ${t}`);
      anchors.add(a);
      if (n === '2') h2.push([a, t.replace(/<[^>]+>/g, '')]);
      return `<h${n} id="${a}">${t}</h${n}>`;
    })
    .replace(/<h3 class="q">([\s\S]*?)<\/h3>/g, (_, t) => {
      const a = `${id}--${slug(t)}`;
      anchors.add(a);
      return `<h3 id="${a}">${t}</h3>`;
    });
  html = html
    .replace(/<table>/g, (m, i) => (/class="scroll">$|<\/summary>$/.test(html.slice(0, i)) ? m : '<div class="scroll"><table>'))
    .replace(/<\/table>(?!<\/div>|<\/details>)/g, '</table></div>')
    .replace(/<pre>/g, '<div class="code"><button type="button" class="copy">Copy</button><pre>')
    .replace(/<\/pre>/g, '</pre></div>');
  for (const m of html.matchAll(/href="#([^"]+)"/g)) links.push([id, m[1]]);
  if (/\{[kumg]:|\{\{|shot:/.test(html.replace(/<code[\s\S]*?<\/code>/g, ''))) bad(`${id}: something was not filled in`);
  const sum = (/<p>([\s\S]*?)<\/p>/.exec(html)?.[1] || '').replace(/<[^>]+>/g, '');
  pages[id] = { title, html, h2, sum: (/^.+?[.!?](?=\s|$)/s.exec(sum)?.[0] || sum).replace(/…\.$/, '…') };
}
for (const [p, a] of links) if (!anchors.has(a)) bad(`${p}: link to #${a} goes nowhere`);
if (errors.length) {
  console.error('The guide has problems:\n- ' + [...new Set(errors)].join('\n- '));
  process.exit(1);
}
// ---- write ----
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(path.join(out, 'img'), { recursive: true });
const used = new Set(
  [
    ...Object.values(pages)
      .map((p) => p.html)
      .join('')
      .matchAll(/img\/([\w-]+\.webp)/g),
  ].map((m) => m[1]),
);
used.add('edit.webp');
for (const f of used) fs.copyFileSync(P('docs/images', f), path.join(out, 'img', f));
for (const [pkg, f] of [
  ['archivo', 'archivo-latin-800-normal'],
  ['ibm-plex-sans', 'ibm-plex-sans-latin-400-normal'],
  ['ibm-plex-sans', 'ibm-plex-sans-latin-600-normal'],
  ['ibm-plex-mono', 'ibm-plex-mono-latin-400-normal'],
])
  fs.copyFileSync(
    P(`node_modules/@fontsource/${pkg}/files/${f}.woff2`),
    path.join(out, f.replace(/-latin|-normal/g, '') + '.woff2'),
  );
fs.copyFileSync(P('native/assets/icon.svg'), path.join(out, 'icon.svg'));
const side = nav
  .map(
    (g) =>
      `<h2>${esc(g.group)}</h2><ul>${g.pages.map((i) => `<li><a href="#${i}">${esc(pages[i].title)}</a><ul>${pages[i].h2.map(([a, t]) => `<li><a href="#${a}">${t}</a></li>`).join('')}</ul></li>`).join('')}</ul>`,
  )
  .join('');
const home = nav
  .map(
    (g) =>
      `<section><h2>${esc(g.group)}</h2><ul>${g.pages.map((i) => `<li><a href="#${i}">${esc(pages[i].title)}</a><p>${pages[i].sum}</p></li>`).join('')}</ul></section>`,
  )
  .join('');
const body = ids
  .map(
    (i, n) =>
      `<article id="${i}" data-group="${esc(nav.find((g) => g.pages.includes(i)).group)}"><h1>${esc(pages[i].title)}</h1>\n${pages[i].html}<nav class="pn" aria-label="More pages">${ids[n - 1] ? `<a href="#${ids[n - 1]}"><span>Previous</span>${esc(pages[ids[n - 1]].title)}</a>` : '<i></i>'}${ids[n + 1] ? `<a href="#${ids[n + 1]}"><span>Next</span>${esc(pages[ids[n + 1]].title)}</a>` : ''}</nav></article>`,
  )
  .join('\n');
// The newest part becomes the text of the release, which understands fewer marks. This stops when it can't.
execFileSync(process.execPath, [P('native/release-notes.mjs')], { stdio: ['ignore', 'ignore', 'inherit'] });
const t = fs.readFileSync(P('docs/template.html'), 'utf8'),
  html = t.replace(/%(VERSION|SIDE|HOME|BODY)%/g, (_, k) => ({ VERSION: version, SIDE: side, HOME: home, BODY: body })[k]);
fs.writeFileSync(path.join(out, 'index.html'), html);
// Windows drops what follows # when a program opens a file, so the app opens these.
for (const i of ids)
  fs.writeFileSync(path.join(out, `${i}.html`), `<!doctype html><meta http-equiv="refresh" content="0;url=index.html#${i}">\n`);
console.log(`Guide: ${ids.length} pages, ${used.size} pictures, ${(html.length / 1024).toFixed(0)} KB of HTML`);
