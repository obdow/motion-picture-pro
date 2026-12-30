"""Compares the pictures that compare.mjs made, and puts the most different ones into sheet.png: version 1, version 2, difference."""
import json, sys, glob
import numpy as np
from PIL import Image, ImageDraw
T = sys.argv[1]
rows = []
for n in ("sdr", "hdr"):
    names = json.load(open(f"{T}{n}.names.json"))
    old = sorted(glob.glob(f"{T}old-{n}/*.png")); new = sorted(glob.glob(f"{T}new-{n}/*.png"))
    if not (len(old) == len(new) == len(names)): print(n, len(names), "cases,", len(old), "old and", len(new), "new pictures")
    for name, a, b in zip(names, old, new):
        def load(f):
            v = np.asarray(Image.open(f).convert("RGBA")).astype(np.float32)
            return np.dstack([v[..., :3] * v[..., 3:] / 255, v[..., 3]])
        x, y = load(a), load(b)
        if x.shape != y.shape: print(name, x.shape, y.shape); continue
        d = np.abs(x - y)
        if n == 'hdr': d = d[..., :3]
        rows.append((float(d.mean()), float((d.max(2) > 16).mean() * 100), name, x, y))
rows.sort(key=lambda r: -r[0])
print("average difference of 255, share of clearly different pixels")
for m, s, name, *_ in rows[:45]: print(f"{m:7.2f} {s:6.2f}%  {name}")
print("under 0.5:", sum(r[0] < .5 for r in rows), "of", len(rows))
W, H, k = 426, 240, 14
im = Image.new("RGB", (W * 3, (H + k) * min(len(rows), 14)))
for i, (m, s, name, x, y) in enumerate(rows[:14]):
    dif = np.clip(np.abs(x - y)[..., :3] * 4, 0, 255)
    for j, v in enumerate((x[..., :3], y[..., :3], dif)): im.paste(Image.fromarray(v.astype(np.uint8)).resize((W, H)), (j * W, i * (H + k) + k))
    ImageDraw.Draw(im).text((4, i * (H + k) + 1), f"{name}  {m:.2f}", fill="white")
im.save(T + "sheet.png")
