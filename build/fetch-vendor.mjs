// Downloads the Windows components that ship inside the app: FFmpeg, the speech and vision engines, and the AI models.
//   node build/fetch-vendor.mjs            everything the installer needs
//   node build/fetch-vendor.mjs models     only the models, from their original sources (used to make the assets release)
import fs from 'node:fs';
import { createHash } from 'node:crypto';
import path from 'node:path';
import { execFileSync as run } from 'node:child_process';
const root = path.resolve(import.meta.dirname, '..'),
  V = path.join(root, 'vendor'),
  tmp = path.join(V, 'tmp');
fs.mkdirSync(tmp, { recursive: true });
const get = async (url, out) => {
  const f = path.join(tmp, out);
  if (!fs.existsSync(f)) {
    console.log('Downloading', out);
    run('curl', ['-fL', '--retry', '3', '-o', f + '.part', url], { stdio: 'inherit' });
    fs.renameSync(f + '.part', f);
  }
  return f;
};
const done = (...p) => fs.existsSync(path.join(V, ...p));
const only = process.argv[2] === 'models';
// The quickest source for the models is the project's own release. Whatever is missing after that comes from the original sources.
if (!only && !done('models/select/weights.bin'))
  try {
    run(process.execPath, [path.join(root, 'build/get-assets.mjs'), 'models'], { stdio: 'inherit' });
  } catch {
    console.log('No ready-made models. Fetching them one by one.');
  }
const REL = 'https://github.com/k2-fsa/sherpa-onnx/releases/download/',
  SHERPA = '2.0.4';
if (!only && !done('win/ffmpeg/ffmpeg.exe')) {
  const z = await get(
      'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-n8.1-latest-win64-gpl-shared-8.1.zip',
      'ffmpeg.zip',
    ),
    d = path.join(tmp, 'ff');
  fs.mkdirSync(d, { recursive: true });
  run('tar', process.platform === 'win32' ? ['-xf', z, '-C', d] : ['--version']);
  if (process.platform !== 'win32') run('unzip', ['-qo', z, '-d', d]);
  const top = path.join(d, fs.readdirSync(d)[0]),
    out = path.join(V, 'win/ffmpeg');
  fs.mkdirSync(out, { recursive: true });
  for (const f of fs.readdirSync(path.join(top, 'bin')))
    if (f !== 'ffplay.exe') fs.copyFileSync(path.join(top, 'bin', f), path.join(out, f));
  fs.copyFileSync(path.join(top, 'LICENSE.txt'), path.join(out, 'LICENSE.txt'));
}
if (!only && !done('win/speech/sherpa-onnx-win-x64'))
  for (const p of ['sherpa-onnx-node', 'sherpa-onnx-win-x64']) {
    const t = await get(`https://registry.npmjs.org/${p}/-/${p}-${SHERPA}.tgz`, p + '.tgz'),
      d = path.join(V, 'win/speech', p);
    fs.mkdirSync(d, { recursive: true });
    run('tar', ['-xzf', path.basename(t), '-C', path.relative(tmp, d).split(path.sep).join('/'), '--strip-components=1'], {
      cwd: tmp,
    });
  }
if (!done('models/parakeet-en/model.int8.onnx')) {
  const n = 'sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8',
    t = await get(`${REL}asr-models/${n}.tar.bz2`, 'asr.tar.bz2');
  run('tar', ['-xjf', path.basename(t)], { cwd: tmp });
  fs.mkdirSync(path.join(V, 'models/parakeet-en'), { recursive: true });
  for (const f of ['model.int8.onnx', 'tokens.txt']) fs.copyFileSync(path.join(tmp, n, f), path.join(V, 'models/parakeet-en', f));
}
for (const [dir, url] of [
  ['vad', REL + 'asr-models/silero_vad.onnx'],
  ['denoise', REL + 'speech-enhancement-models/dpdfnet2_48khz_hr.onnx'],
]) {
  const n = path.basename(url);
  if (!done('models', dir, n)) {
    fs.mkdirSync(path.join(V, 'models', dir), { recursive: true });
    fs.copyFileSync(await get(url, n), path.join(V, 'models', dir, n));
  }
}
const ORT = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).devDependencies['onnxruntime-node'].replace(
  /[^\d.]/g,
  '',
);
if (!only && !done('win/vision/onnxruntime-node/bin/napi-v6/win32/x64/onnxruntime.dll'))
  for (const p of ['onnxruntime-node', 'onnxruntime-common']) {
    const t = await get(`https://registry.npmjs.org/${p}/-/${p}-${ORT}.tgz`, p + '.tgz'),
      d = path.join(V, 'win/vision', p);
    fs.mkdirSync(d, { recursive: true });
    run('tar', ['-xzf', path.basename(t), '-C', path.relative(tmp, d).split(path.sep).join('/'), '--strip-components=1'], {
      cwd: tmp,
    });
    if (p === 'onnxruntime-node') {
      const b = path.join(d, 'bin/napi-v6');
      for (const o of fs.readdirSync(b)) if (o !== 'win32') fs.rmSync(path.join(b, o), { recursive: true });
      fs.rmSync(path.join(b, 'win32/arm64'), { recursive: true, force: true });
    }
    for (const x of ['script', 'lib', 'dist/esm']) fs.rmSync(path.join(d, x), { recursive: true, force: true });
  }
// Only ONNX Runtime's WebGPU mode loads this 18 MB compiler, and the app uses DirectML.
fs.rmSync(path.join(V, 'win/vision/onnxruntime-node/bin/napi-v6/win32/x64/dxcompiler.dll'), { force: true });
// The Visual C++ runtime that ONNX Runtime needs. Windows does not always have it, so it ships next to the engine.
if (!only && !done('win/vision/onnxruntime-node/bin/napi-v6/win32/x64/msvcp140.dll')) {
  const f = await get(
    'https://files.pythonhosted.org/packages/98/33/be9ef68901200813fc174a06758b4ae48ca4eb58fa783280dd879d5fd048/msvc_runtime-14.51.36231-cp312-cp312-win_amd64.whl',
    'msvc.zip',
  );
  if (
    createHash('sha256').update(fs.readFileSync(f)).digest('hex') !==
    '89f70d1a37bb64164cdb09d02dd82d6b1400e1310be2995b4ed5a9f23efe2222'
  )
    throw new Error('The Visual C++ runtime download does not match its checksum');
  const d = path.join(tmp, 'msvc');
  fs.mkdirSync(d, { recursive: true });
  process.platform === 'win32' ? run('tar', ['-xf', f, '-C', d]) : run('unzip', ['-qo', f, '-d', d]);
  for (const n of ['msvcp140.dll', 'msvcp140_1.dll', 'msvcp140_atomic_wait.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'])
    fs.copyFileSync(
      path.join(d, 'msvc_runtime-14.51.36231.data/data/Scripts', n),
      path.join(V, 'win/vision/onnxruntime-node/bin/napi-v6/win32/x64', n),
    );
}
const put = async (dir, name, url, inTar) => {
  if (done('models', dir, name)) return;
  let f = await get(url, path.basename(url));
  if (inTar) {
    run('tar', ['-xjf', path.basename(f)], { cwd: tmp });
    f = path.join(tmp, inTar);
  }
  fs.mkdirSync(path.join(V, 'models', dir), { recursive: true });
  fs.copyFileSync(f, path.join(V, 'models', dir, name));
};
await put(
  'faces',
  'yunet.onnx',
  'https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx',
);
await put(
  'matte',
  'rvm_mobilenetv3_fp32.onnx',
  'https://github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx',
);
await put(
  'speakers',
  'segmentation.int8.onnx',
  REL + 'speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2',
  'sherpa-onnx-pyannote-segmentation-3-0/model.int8.onnx',
);
await put('speakers', 'embedding.onnx', REL + 'speaker-recongition-models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx');
// Magic select and erase use models converted by the scripts in build/models. They need Python and PyTorch once.
for (const [dir, f, how] of [
  [
    'select',
    'weights.bin',
    'git clone https://github.com/facebookresearch/EdgeTAM, then: python build/models/edgetam.py <clone> vendor/models/select',
  ],
  [
    'fill',
    'lama.onnx',
    'download https://github.com/Sanster/models/releases/download/add_big_lama/big-lama.pt, then: python build/models/lama.py big-lama.pt vendor/models/fill/lama.onnx',
  ],
])
  if (!only && !done('models', dir, f)) {
    console.error(`\nMissing vendor/models/${dir}/${f}. To make it: ${how}`);
    process.exitCode = 1;
  }
if (!process.exitCode) console.log(only ? 'Models are ready in vendor/models' : 'Windows components are ready in vendor/');
