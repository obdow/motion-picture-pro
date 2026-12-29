"""Collects the license texts of every library that is part of the Windows program. Prints them, and fails on a license that has not been checked."""
import glob, json, os, re, subprocess, sys
ok = {'MIT', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', 'Zlib', 'Unicode-3.0', 'CC0-1.0', 'Unlicense', 'BSL-1.0', '0BSD', 'OFL-1.1', 'Ubuntu-font-1.0', 'LicenseRef-UFL-1.0', 'MIT-0', 'MPL-2.0', 'bzip2-1.0.6', 'CDLA-Permissive-2.0', 'Apache-2.0 WITH LLVM-exception'}
here = os.path.dirname(os.path.abspath(__file__))
m = json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu', '--manifest-path', here + '/Cargo.toml']))
used = set(); todo = [m['resolve']['root']]; node = {n['id']: n for n in m['resolve']['nodes']}
while todo:  # what is built in, without the tools used for building
    i = todo.pop()
    if i in used: continue
    used.add(i)
    todo += [d['pkg'] for d in node[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
bad = []; texts = {}
print('Motion Picture Pro 2 is licensed under GPL-3.0-or-later.\nFFmpeg (GPL-3.0) comes from https://github.com/BtbN/FFmpeg-Builds and https://ffmpeg.org\nIt also contains these libraries:\n')
for p in sorted((p for p in m['packages'] if p['id'] in used and p['source']), key=lambda p: p['name']):
    l = p['license'] or '?'
    # "A OR B" is fine when one of them is. "A AND B" needs both.
    if not all(any(x.strip(' ()') in ok for x in re.split(r' OR |/', part)) for part in l.split(' AND ')): bad.append(f"{p['name']}: {l}")
    print(f"{p['name']} {p['version']}: {l}. {p['repository'] or ''}")
    for f in sorted(glob.glob(os.path.join(os.path.dirname(p['manifest_path']), '[Ll][Ii][Cc][Ee][Nn][SsCc][Ee]*')) + glob.glob(os.path.join(os.path.dirname(p['manifest_path']), 'COPYING*'))):
        if os.path.isfile(f): texts.setdefault(open(f, encoding='utf8', errors='replace').read().strip(), []).append(p['name'])
for t, n in texts.items(): print('\n' + '=' * 80 + '\n' + ', '.join(sorted(set(n))) + '\n' + '=' * 80 + '\n' + t)
if bad: sys.exit('Check these licenses: ' + '; '.join(bad))
