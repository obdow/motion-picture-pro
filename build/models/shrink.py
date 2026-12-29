"""Stores a model's weights at half precision to make the installer smaller. They run at full precision, and results are compared before anything is replaced.
   python build/models/shrink.py model.onnx [more.onnx]     Needs onnx and onnxruntime. Optional: the app works with the original files too."""
import sys, os, numpy as np, onnx, onnxruntime as ort; from onnx import numpy_helper as N, helper as H
for f in sys.argv[1:]:
    m = onnx.load(f); g = m.graph; new, cast = [], []
    for t in g.initializer:
        v = N.to_array(t)
        if v.dtype == np.float32 and v.size > 256 and np.abs(v).max() < 6e4: new.append(N.from_array(v.astype(np.float16), t.name + '_h')); cast.append(H.make_node('Cast', [t.name + '_h'], [t.name], to=1))
        else: new.append(t)
    if not cast: print(f, 'nothing to do'); continue
    n = list(g.node); del g.initializer[:]; del g.node[:]; g.initializer.extend(new); g.node.extend(cast + n); tmp = f + '.new'; onnx.save(m, tmp); o = ort.SessionOptions(); o.log_severity_level = 3
    a, b = [ort.InferenceSession(x, o, providers=['CPUExecutionProvider']) for x in (f, tmp)]; r = np.random.default_rng(1); feed, worst = {}, 0
    for i in a.get_inputs(): d = [x if isinstance(x, int) else {0: 1}.get(k, 0) for k, x in enumerate(i.shape)]; d = [x or {'src': 256}.get(i.name, 160 if len(d) == 3 else 1) for x in d]; feed[i.name] = (np.array([0.5], np.float32) if i.name == 'downsample_ratio' else r.random(d).astype(np.float32) if 'float' in i.type else np.full(d, d[-1] if d else 1, np.int64))
    if 'src' in feed: feed['src'] = r.random((1, 3, 256, 256)).astype(np.float32)
    try:
        for x, y in zip(a.run(None, feed), b.run(None, feed)):
            if x.dtype.kind == 'f': worst = max(worst, float(np.sqrt(((x - y) ** 2).sum() / max(1e-9, (x ** 2).sum()))))
    except Exception as e: print(f, 'could not be compared, left alone:', str(e)[:160], [(i.name, i.shape) for i in a.get_inputs()]); os.remove(tmp); continue
    if worst > 0.01: print(f, f'differs by {worst:.4f}, left alone'); os.remove(tmp); continue
    print(f, f'{os.path.getsize(f) / 1e6:.1f} -> {os.path.getsize(tmp) / 1e6:.1f} MB, largest difference {worst * 100:.3f}%'); os.replace(tmp, f)
