"""Converts LaMa (Samsung AI, Apache 2.0) to ONNX for object erase. Fourier steps become plain matrix products, which every graphics driver can run.
   python build/models/lama.py big-lama.pt <output file>     Needs torch 2.8, onnx, onnxruntime, onnxsim"""
import sys, math, numpy as np, torch, torch.nn as nn, torch.nn.functional as F
def dft(n, m):
    a = -2 * math.pi * torch.outer(torch.arange(m).double(), torch.arange(n).double()) / n; return (torch.cos(a) / math.sqrt(n)).float(), (torch.sin(a) / math.sqrt(n)).float()
class Fourier(nn.Module):
    def __init__(s, i, o, N):
        super().__init__(); s.conv_layer = nn.Conv2d(i * 2, o * 2, 1, bias=False); s.bn = nn.BatchNorm2d(o * 2); M = N // 2 + 1
        for k, v in zip(('wr', 'wi'), dft(N, M)): s.register_buffer(k, v.T.clone(), False)
        for k, v in zip(('hr', 'hi'), dft(N, N)): s.register_buffer(k, v.clone(), False)
        w = torch.full((M,), 2.); w[0] = w[-1] = 1; c, d = dft(N, M); s.register_buffer('ir', (c * w[:, None]).clone(), False); s.register_buffer('ii', (d * w[:, None]).clone(), False)
    def forward(s, x):
        a, b = x @ s.wr, x @ s.wi; r, i = s.hr @ a - s.hi @ b, s.hr @ b + s.hi @ a
        B, C, H, W = r.shape; y = torch.stack((r, i), 2).reshape(B, C * 2, H, W); y = F.relu(s.bn(s.conv_layer(y))); y = y.reshape(B, -1, 2, H, W); r, i = y[:, :, 0], y[:, :, 1]
        a, b = s.hr @ r + s.hi @ i, s.hr @ i - s.hi @ r; return a @ s.ir + b @ s.ii
class Spectral(nn.Module):
    def __init__(s, i, o, N):
        super().__init__(); s.conv1 = nn.Sequential(nn.Conv2d(i, o // 2, 1, bias=False), nn.BatchNorm2d(o // 2), nn.ReLU()); s.fu = Fourier(o // 2, o // 2, N); s.conv2 = nn.Conv2d(o // 2, o, 1, bias=False)
    def forward(s, x): x = s.conv1(x); return s.conv2(x + s.fu(x))
class FFC(nn.Module):
    def __init__(s, i, o, k, gi, go, stride=1, pad=0, N=64):
        super().__init__(); ig, og = int(i * gi), int(o * go); il, ol = i - ig, o - og; c = lambda a, b: nn.Conv2d(a, b, k, stride, pad, bias=False, padding_mode='reflect') if a and b else None
        s.convl2l, s.convl2g, s.convg2l = c(il, ol), c(il, og), c(ig, ol); s.convg2g = Spectral(ig, og, N) if ig and og else None
    def forward(s, l, g):
        a = s.convl2l(l); b = None
        if g is not None: a = a + s.convg2l(g)
        if s.convl2g is not None: b = s.convl2g(l)
        if g is not None: b = b + s.convg2g(g)
        return a, b
class Act(nn.Module):
    def __init__(s, i, o, k, gi=0, go=0, **q): super().__init__(); s.ffc = FFC(i, o, k, gi, go, **q); og = int(o * go); s.bn_l = nn.BatchNorm2d(o - og); s.bn_g = nn.BatchNorm2d(og) if og else None
    def forward(s, x): a, b = s.ffc(*x); return F.relu(s.bn_l(a)), F.relu(s.bn_g(b)) if b is not None else None
class Block(nn.Module):
    def __init__(s, d): super().__init__(); s.conv1 = Act(d, d, 3, .75, .75, pad=1); s.conv2 = Act(d, d, 3, .75, .75, pad=1)
    def forward(s, x): a, b = s.conv2(s.conv1(x)); return x[0] + a, x[1] + b
class Join(nn.Module):
    def forward(s, x): return torch.cat(x, 1)
class First(nn.Module):
    def __init__(s): super().__init__(); s.p = nn.ReflectionPad2d(3)
    def forward(s, x): return s.p(x), None
class Lama(nn.Module):
    def __init__(s):
        super().__init__(); m = [First(), Act(4, 64, 7)]
        for i in range(3): m.append(Act(64 << i, 128 << i, 3, 0, .75 if i == 2 else 0, stride=2, pad=1))
        m += [Block(512) for _ in range(18)] + [Join()]
        for i in range(3): m += [nn.ConvTranspose2d(512 >> i, 256 >> i, 3, 2, 1, 1), nn.BatchNorm2d(256 >> i), nn.ReLU()]
        s.model = nn.Sequential(*m, nn.ReflectionPad2d(3), nn.Conv2d(64, 3, 7), nn.Sigmoid())
    def forward(s, image, mask): return s.model(torch.cat((image * (1 - mask), mask), 1))
if __name__ == '__main__':
    j = torch.jit.load(sys.argv[1], map_location='cpu').eval(); sd = {k[k.index('model.', k.index('generator') if 'generator' in k else 0):]: v for k, v in j.state_dict().items()}; m = Lama().eval(); r = m.load_state_dict(sd, strict=False); print('missing', r.missing_keys[:5], 'unused', r.unexpected_keys[:5]); torch.set_grad_enabled(False)
    x = F.interpolate(torch.rand(1, 3, 16, 16), size=(512, 512), mode='bicubic').clamp(0, 1); k = torch.zeros(1, 1, 512, 512); k[..., 150:330, 200:380] = 1; a = j(x, k); b = m(x, k) * k + x * (1 - k); print('largest difference from the original', float((a - b).abs().max()))
    torch.onnx.export(m, (x, k), sys.argv[2], input_names=['image', 'mask'], output_names=['fill'], opset_version=17, dynamo=False)
    import onnx, onnxsim, onnxruntime as ort; from onnx import numpy_helper as N, helper as h; g, ok = onnxsim.simplify(onnx.load(sys.argv[2])); assert ok
    # weights at half precision on disk, full precision while running. (8-bit was tried: it ruins the picture.)
    new, cast = [], []
    for t in g.graph.initializer:
        v = N.to_array(t)
        if v.dtype == np.float32 and v.size > 256: new.append(N.from_array(v.astype(np.float16), t.name + '_h')); cast.append(h.make_node('Cast', [t.name + '_h'], [t.name], to=1))
        else: new.append(t)
    n = list(g.graph.node); del g.graph.initializer[:]; del g.graph.node[:]; g.graph.initializer.extend(new); g.graph.node.extend(cast + n); onnx.checker.check_model(g); onnx.save(g, sys.argv[2])
    c = ort.InferenceSession(sys.argv[2], providers=['CPUExecutionProvider']).run(None, {'image': x.numpy(), 'mask': k.numpy()})[0]; print('after saving', float(np.abs(c * k.numpy() + (x * (1 - k)).numpy() - a.numpy()).max()))
