import path from 'node:path';
import fs from 'node:fs';
import { Readable } from 'node:stream';
// @ts-ignore untyped
import bz2 from 'unbzip2-stream';
import tar from 'tar-stream';
const REL = 'https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/';
export const MODELS = [
  // id, label, size and address of each speech model
  { id: 'parakeet-en', name: 'English', note: 'Fast. Included with the app.', size: 0, url: '' },
  {
    id: 'parakeet-v3',
    name: '25 European languages',
    note: 'Most accurate, detects the language by itself',
    size: 488e6,
    url: REL + 'sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2',
  },
  {
    id: 'whisper-small',
    name: '99 languages',
    note: 'Widest coverage. Word timing is estimated.',
    size: 640e6,
    url: REL + 'sherpa-onnx-whisper-small.tar.bz2',
  },
];
const bundled = () => [path.join((process as any).resourcesPath || '', 'models'), path.join(__dirname, '../vendor/models')];
export function modelDir(id: string, userData: string): string | null {
  for (const d of [...bundled(), path.join(userData, 'models')]) {
    const p = path.join(d, id);
    if (fs.existsSync(p) && fs.readdirSync(p).some((f) => f.endsWith('.onnx'))) return p;
  }
  return null;
}
export async function downloadModel(id: string, userData: string, get: (u: string) => Promise<any>, prog: (p: number) => void) {
  const m = MODELS.find((x) => x.id === id)!;
  const dir = path.join(userData, 'models', id),
    tmp = dir + '.part';
  fs.rmSync(tmp, { recursive: true, force: true });
  fs.mkdirSync(tmp, { recursive: true });
  const r = await get(m.url);
  if (!r.ok || !r.body) throw new Error(`Download failed (${r.status}). Check your internet connection and try again.`);
  const total = +(r.headers.get('content-length') || m.size);
  let got = 0,
    last = 0;
  const src = Readable.fromWeb(r.body as any);
  src.on('data', (b: Buffer) => {
    got += b.length;
    if (Date.now() - last > 200) {
      last = Date.now();
      prog(Math.min(0.99, got / total));
    }
  });
  const ex = tar.extract();
  await new Promise<void>((res, rej) => {
    ex.on('entry', (h: any, s: any, next: any) => {
      const n = path.basename(h.name),
        want = h.type === 'file' && /\.(onnx|txt)$/.test(n) && !(id === 'whisper-small' && /\.onnx$/.test(n) && !/int8/.test(n));
      if (!want) {
        s.on('end', next);
        s.resume();
        return;
      }
      const w = fs.createWriteStream(path.join(tmp, n));
      w.on('error', rej);
      w.on('finish', next);
      s.pipe(w);
    });
    ex.on('finish', () => res());
    ex.on('error', rej);
    src.on('error', rej);
    src.pipe(bz2()).on('error', rej).pipe(ex);
  });
  fs.rmSync(dir, { recursive: true, force: true });
  fs.renameSync(tmp, dir);
  return dir;
}
