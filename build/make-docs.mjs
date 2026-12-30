// Builds the guide: docs/pages/*.md -> public/help. The app ships the result, and it works on any web server.
// With the word native it builds the guide of version 2 (folder native) into native/dist/guide, and compares it with that app.
// Shortcuts, effect settings, presets and formats come from the source, and the build stops if a page names a button, menu, shortcut, link or picture that does not exist.
import fs from 'node:fs';
import path from 'node:path';
import { marked } from 'marked';
import { build } from 'esbuild';
import { pathToFileURL } from 'node:url';
const root = path.resolve(import.meta.dirname, '..'),
  P = (...a) => path.join(root, ...a),
  native = process.argv[2] === 'native',
  out = P(native ? 'native/dist/guide' : 'public/help'),
  errors = [],
  bad = (m) => errors.push(m);
const version = native
    ? /^version = "([^"]+)"/m.exec(fs.readFileSync(P('native/Cargo.toml'), 'utf8'))[1]
    : JSON.parse(fs.readFileSync(P('package.json'), 'utf8')).version,
  nav = JSON.parse(fs.readFileSync(P('docs/nav.json'), 'utf8')),
  blurbs = JSON.parse(fs.readFileSync(P('docs/blurbs.json'), 'utf8'));
// ---- facts from the app ----
globalThis.Worker ??= class {
  postMessage() {
    /* not needed here */
  }
  addEventListener() {
    /* not needed here */
  }
};
globalThis.window ??= globalThis;
globalThis.addEventListener ??= () => 0;
const tmp = P('node_modules/.docs-facts.mjs');
await build({
  stdin: {
    contents: `export { COMMANDS } from './src/core/commands'; export { PRESETS } from './src/export/settings'; export { EFFECTS, TRANSITIONS } from './src/render/effects'; export { LOOKS, TITLES, FONTS } from './src/core/looks'; export { AUDIO_FX, COMMON_FPS } from './src/core/factory';`,
    resolveDir: root,
    loader: 'ts',
  },
  bundle: true,
  platform: 'node',
  format: 'esm',
  outfile: tmp,
  logLevel: 'error',
  plugins: [
    {
      name: 'worker',
      setup(b) {
        b.onResolve({ filter: /\?worker$/ }, (a) => ({ path: a.path, namespace: 'worker' }));
        b.onLoad({ filter: /.*/, namespace: 'worker' }, () => ({ contents: 'export default globalThis.Worker' }));
      },
    },
  ],
  define: { 'import.meta.url': '"file:///x"' },
});
const A = { ...(await import(pathToFileURL(tmp).href)) };
// Version 2 has more titles and shortcuts.
if (native) {
  A.TITLES = [...A.TITLES, ...JSON.parse(fs.readFileSync(P('native/assets/titles.json'), 'utf8')).titles];
  const all = [];
  let group = '';
  for (const l of fs.readFileSync(P('native/src/cmd.rs'), 'utf8').split('\n')) {
    const g = /^ {4}"([^"]+)": \{$/.exec(l),
      c = /^ {8}"(\w+)" "([^"]+)" (\[.*?\]) \|a\|/.exec(l);
    if (g) group = g[1];
    if (c && !A.COMMANDS.some((x) => x.id === c[1])) all.push({ id: c[1], label: c[2], group, keys: JSON.parse(c[3]) });
  }
  A.COMMANDS = [...A.COMMANDS, ...all];
}
fs.rmSync(tmp);
const read = (d) =>
    fs
      .readdirSync(P(d), { withFileTypes: true })
      .flatMap((e) =>
        e.isDirectory()
          ? read(`${d}/${e.name}`)
          : /\.(tsx?|rs|json)$/.test(e.name)
            ? [fs.readFileSync(P(d, e.name), 'utf8')]
            : [],
      ),
  // line breaks and trailing commas from the formatter don't matter here
  flat = (l) =>
    l
      .join('\n')
      .replace(/\s+/g, ' ')
      .replace(/([[(]) /g, '$1')
      .replace(/,? ([\])])/g, '$1'),
  SRC = flat([...read('src'), ...read('electron')]),
  NAMES = native ? flat([...read('native/src'), ...read('native/assets')]).replace(/\\"/g, '"') : SRC;
if (native)
  for (const c of A.COMMANDS)
    if (!NAMES.includes(`"${c.id}" "${c.label}" [${c.keys.map((k) => JSON.stringify(k).replace(/\\"/g, '"')).join(', ')}]`))
      bad(`shortcut ${c.id} differs: ${c.label} ${c.keys.join(', ')}`);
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
const cmd = (id) => {
  const c = A.COMMANDS.find((x) => x.id === id);
  if (!c) {
    bad(`unknown shortcut {k:${id}}`);
    return '?';
  }
  return `<span class="k">${kbd(c.keys[0])}</span>`;
};
const label = (s, where) => {
  if (!NAMES.includes(s)) bad(`${where}: nothing in the app is called "${s}"`);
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
            const t = blurbs[kind][e.type];
            if (!t) bad(`docs/blurbs.json has no description for ${kind} "${e.type}"`);
            return `<div>${pic(pre + e.type, `${e.name} example`)}<h3 class="q">${esc(e.name)}</h3><p>${esc(t)}</p>${set(e.params)}</div>`;
          })
          .join('')}</div>\n`,
    )
    .join('');
const codec = (s) => (s.vc === 'none' ? s.ext.toUpperCase() : s.ext.toUpperCase());
const GEN = {
  shortcuts: () =>
    [...new Set(A.COMMANDS.map((c) => c.group))]
      .map(
        (g) =>
          `\n## ${g}\n\n<div class="keys">${A.COMMANDS.filter((c) => c.group === g)
            .map((c) => `<div><span>${esc(c.label)}</span><span class="k">${c.keys.map(kbd).join(' or ')}</span></div>`)
            .join('')}</div>\n`,
      )
      .join(''),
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
    `<div class="scroll"><table><thead><tr><th>Preset</th><th>What it makes</th><th>File</th></tr></thead><tbody>${A.PRESETS.map((p) => `<tr><td><b>${esc(p.name)}</b></td><td>${esc(p.note)}${p.s.hdr ? (/\.$/.test(p.note) ? '' : '.') + ' Shown for HDR sequences' : ''}</td><td>${codec(p.s)}</td></tr>`).join('')}</tbody></table></div>`,
  fps: () => A.COMMON_FPS.map((f) => f.label).join(', '),
  transforms: () => {
    const m = /const XF[^=]*= (\[\[.*?\]\]);/.exec(SRC);
    return [...m[1].matchAll(/\['(\w+)', '([^']+)'\]/g)]
      .filter((x) => x[1] !== 'auto')
      .map((x) => {
        if (!blurbs.transforms[x[1]]) bad(`no description for camera color ${x[1]}`);
        return `| ${x[2]} | ${blurbs.transforms[x[1]]} |`;
      })
      .join('\n');
  },
};
const EXT = [.../name: 'Media', extensions: \[([^\]]+)\]/.exec(SRC)[1].matchAll(/'(\w+)'/g)].map((m) => m[1]),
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
  const own = P('native/guide', id + '.md');
  let md = fs.readFileSync(native && fs.existsSync(own) ? own : P('docs/pages', id + '.md'), 'utf8');
  if (native)
    md = md
      .replace(/%APPDATA%\\Motion Picture Pro(?=[\\`])/g, id === 'install' ? '$&' : '$& 2')
      .replace(
        '"This computer does not offer WebGL 2", or the picture stays black.',
        "The app doesn't start, or the picture stays black.",
      );
  const title = /^# (.+)/.exec(md)[1];
  md = md.replace(/^# .+\n/, '');
  md = md
    .replace(/\{\{ext:(\w+)\}\}/g, (_, k) => ext(k))
    .replace(/\{\{(\w+)\}\}/g, (_, k) => (GEN[k] ? GEN[k]() : bad(`${id}: unknown block ${k}`)));
  const code = [];
  md = md.replace(/```[\s\S]*?```|`[^`\n]+`/g, (m) => `\u0001${code.push(m) - 1}\u0002`);
  md = md
    .replace(/\{k:(\w+)\}/g, (_, k) => cmd(k))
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
  if (/\{[kum]:|\{\{|shot:/.test(html.replace(/<code[\s\S]*?<\/code>/g, ''))) bad(`${id}: something was not filled in`);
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
fs.copyFileSync(P(native ? 'native/assets/icon.svg' : 'public/icon.svg'), path.join(out, 'icon.svg'));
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
const t = fs.readFileSync(P('docs/template.html'), 'utf8'),
  html = t.replace(/%(VERSION|SIDE|HOME|BODY)%/g, (_, k) => ({ VERSION: version, SIDE: side, HOME: home, BODY: body })[k]);
fs.writeFileSync(path.join(out, 'index.html'), html);
// Windows drops what follows # when a program opens a file, so version 2 opens these.
if (native)
  for (const i of ids)
    fs.writeFileSync(path.join(out, `${i}.html`), `<!doctype html><meta http-equiv="refresh" content="0;url=index.html#${i}">\n`);
console.log(`Guide: ${ids.length} pages, ${used.size} pictures, ${(html.length / 1024).toFixed(0)} KB of HTML`);
