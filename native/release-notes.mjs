// Writes the text of a release: the newest part of docs/pages/whats-new.md, without the marks that only the guide understands.
import fs from 'node:fs';
const md = fs.readFileSync(new URL('../docs/pages/whats-new.md', import.meta.url), 'utf8'),
  part = md.split(/^## /m)[1];
if (!part) throw new Error('docs/pages/whats-new.md has no version');
const text = part
  .replace(/^.*\n+/, '')
  .replace(/\{[um]:([^}]+)\}/g, '**$1**')
  .replace(/\[([^\]]+)\]\(#[^)]*\)/g, '$1')
  .trim();
const left = /\{[a-z]:[^}]*\}/.exec(text);
if (left) throw new Error(`The release notes cannot show ${left[0]}. Write it as plain text in docs/pages/whats-new.md.`);
console.log(`${text}

**Install:** download the \`.exe\` file below and run it. Windows may warn you, because the installer isn't signed. Choose **More info**, then **Run anyway**.`);
