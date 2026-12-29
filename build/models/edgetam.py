"""Converts EdgeTAM (Meta, Apache 2.0) into the four ONNX files that magic select uses.
   python build/models/edgetam.py <clone of facebookresearch/EdgeTAM> <output folder>
   Needs: torch torchvision timm hydra-core omegaconf iopath onnx onnxruntime onnxsim"""
import sys, os, math, types, torch, torch.nn as nn, torch.nn.functional as F
repo, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]); sys.path.insert(0, repo); os.makedirs(out, exist_ok=True)
import timm; _c = timm.create_model; timm.create_model = lambda *a, **k: _c(*a, **{**k, 'pretrained': False})
import sam2.modeling.backbones.timm as T
if hasattr(T, 'create_model'): _d = T.create_model; T.create_model = lambda *a, **k: _d(*a, **{**k, 'pretrained': False})
from sam2.build_sam import build_sam2_video_predictor
SLOTS, PTRS = 7, 16  # remembered frames, remembered object summaries

def rope(x, c, s):  # rotate pairs without complex numbers
    b, h, n, d = x.shape; x = x.reshape(b, h, n, d // 2, 2); a, i = x[..., 0], x[..., 1]
    return torch.stack((a * c - i * s, a * s + i * c), -1).reshape(b, h, n, d)
def attend(q, k, v, bias=None):
    a = q @ k.transpose(-1, -2) * (q.shape[-1] ** -0.5)
    if bias is not None: a = a + bias
    return torch.softmax(a, -1) @ v

class Encoder(nn.Module):
    def __init__(s, m): super().__init__(); s.m = m; s.register_buffer('mean', torch.tensor([.485, .456, .406]).view(1, 3, 1, 1)); s.register_buffer('std', torch.tensor([.229, .224, .225]).view(1, 3, 1, 1))
    def forward(s, image): return tuple(s.m.forward_image((image - s.mean) / s.std)['backbone_fpn'])
class Decoder(nn.Module):
    """No points: label -1. blank=1 means no earlier mask is given."""
    def __init__(s, m, G): super().__init__(); s.m = m; s.G = G; s.register_buffer('pe', m.sam_prompt_encoder.pe_layer((G, G)).unsqueeze(0))
    def forward(s, feat, f0, f1, points, labels, mask, blank):
        P, D = s.m.sam_prompt_encoder, s.m.sam_mask_decoder
        p = torch.cat([points + .5, torch.zeros(1, 1, 2)], 1); l = torch.cat([labels, -torch.ones(1, 1)], 1)
        e = P.pe_layer.forward_with_coords(p, (s.G * 16, s.G * 16)) * (l != -1).float()[..., None]
        for k, w in [(-1, P.not_a_point_embed)] + [(i, P.point_embeddings[i]) for i in range(4)]: e = e + (l == k).float()[..., None] * w.weight[None]
        dense = P.mask_downscaling(mask) * (1 - blank) + P.no_mask_embed.weight.reshape(1, -1, 1, 1) * blank
        masks, iou, tok, obj = D.predict_masks(image_embeddings=feat, image_pe=s.pe, sparse_prompt_embeddings=e, dense_prompt_embeddings=dense, repeat_image=False, high_res_features=[f0, f1])
        on = (obj > 0).float(); return masks, iou, s.m.obj_ptr_proj(tok) * on + (1 - on) * s.m.no_obj_ptr, obj
class Remember(nn.Module):
    """mask holds 0..1 at a quarter of the encoder size."""
    def __init__(s, m, G): super().__init__(); s.m = m; s.G = G
    def forward(s, f2, mask):
        m = s.m; assert m.no_obj_embed_spatial is None; r = m.memory_encoder(f2, F.interpolate(mask, size=(s.G * 16, s.G * 16), mode='bilinear', align_corners=False) * 20 - 10, skip_mask_sigmoid=True); x = r['vision_features']
        return m.spatial_perceiver(x, r['vision_pos_enc'][0])[0]
class Recall(nn.Module):
    """memory [1,7,512,64], when [7,7] one-hot row of the time code, pointers [1,16,256], bias 0 or -1e4 for each key (used / empty)."""
    def __init__(s, m, G):
        super().__init__(); s.G = G; s.a = m.memory_attention; s.register_buffer('tpos', m.maskmem_tpos_enc.detach().reshape(7, 64).clone()); L = s.a.layers[0]; g = lambda n, z: s.register_buffer(n, z[None, None].clone())
        c = L.self_attn.compute_cis(end_x=G, end_y=G); g('c0', c.real); g('s0', c.imag); c = L.cross_attn_image.compute_cis(end_x=G, end_y=G); g('cq', c.real); g('sq', c.imag); c = L.cross_attn_image.freqs_cis_k; g('ck', c.real.repeat(SLOTS, 1)); g('sk', c.imag.repeat(SLOTS, 1))
        pos = m.image_encoder.neck.position_encoding(torch.zeros(1, 256, G, G)).flatten(2).transpose(1, 2); s.register_buffer('pos', pos.clone())
        p2 = m.spatial_perceiver.position_encoding(torch.zeros(1, 64, 16, 16)).permute(0, 2, 3, 1).flatten(1, 2); s.register_buffer('mpos', torch.cat([torch.zeros(1, 256, 64), p2], 1)[None].clone())
    def forward(s, f2, memory, when, pointers, bias):
        x = f2.flatten(2).transpose(1, 2) + .1 * s.pos; mp = memory + s.mpos + (when @ s.tpos)[None, :, None]; pt = pointers.reshape(1, PTRS * 4, 64)
        v0 = torch.cat([memory.reshape(1, SLOTS * 512, 64), pt], 1); k0 = torch.cat([mp.reshape(1, SLOTS * 512, 64), pt], 1)
        for L in s.a.layers:
            t = L.norm1(x); A = L.self_attn; q = rope(A.q_proj(t)[:, None], s.c0, s.s0); k = rope(A.k_proj(t)[:, None], s.c0, s.s0); x = x + A.out_proj(attend(q, k, A.v_proj(t)[:, None])[:, 0])
            t = L.norm2(x); A = L.cross_attn_image; q = rope(A.q_proj(t)[:, None], s.cq, s.sq); k = A.k_proj(k0); ks, kp = k[:, :SLOTS * 512].reshape(1, SLOTS, 512, 256), k[:, SLOTS * 512:]
            r = rope(ks[:, :, 256:].reshape(1, 1, SLOTS * 256, 256), s.ck, s.sk).reshape(1, SLOTS, 256, 256); k = torch.cat([torch.cat([ks[:, :, :256], r], 2).reshape(1, SLOTS * 512, 256), kp], 1)
            x = x + A.out_proj(attend(q, k[:, None], A.v_proj(v0)[:, None], bias.reshape(1, 1, 1, -1))[:, 0]); t = L.norm3(x); x = x + L.linear2(L.activation(L.linear1(t)))
        return s.a.norm(x).transpose(1, 2).reshape(1, 256, s.G, s.G)

def load():
    os.chdir(repo); return build_sam2_video_predictor('configs/edgetam.yaml', 'checkpoints/edgetam.pt', device='cpu').eval()
if __name__ == '__main__':
    m = load(); import onnx, onnxsim
    import hashlib, numpy as np
    from onnx import numpy_helper as N
    z = lambda *a: torch.zeros(*a); blob, seen = open(os.path.join(out, 'weights.bin'), 'wb'), {}
    # Best looks at 1024 x 1024 and Fast at 512 x 512. Both use the same weights, so those are stored once.
    for tag, G in (('best', 64), ('fast', 32)):
        for c in m.modules():
            if hasattr(c, 'cache'): c.cache = {}
        f = [z(1, 32, G * 4, G * 4), z(1, 64, G * 2, G * 2), z(1, 256, G, G)]
        J = [('encoder', Encoder(m), (torch.rand(1, 3, G * 16, G * 16),), ['image'], ['f0', 'f1', 'f2'], {}),
             ('decoder', Decoder(m, G), (f[2], f[0], f[1], z(1, 3, 2), torch.ones(1, 3), z(1, 1, G * 4, G * 4), torch.ones(1)), ['feat', 'f0', 'f1', 'points', 'labels', 'mask', 'blank'], ['masks', 'iou', 'ptr', 'obj'], {'points': {1: 'n'}, 'labels': {1: 'n'}}),
             ('remember', Remember(m, G), (f[2], z(1, 1, G * 4, G * 4)), ['f2', 'mask'], ['memory'], {}),
             ('recall', Recall(m, G), (f[2], torch.rand(1, 7, 512, 64), torch.eye(7), torch.rand(1, 16, 256), z(1, 7 * 512 + 64)), ['f2', 'memory', 'when', 'pointers', 'bias'], ['feat'], {})]
        for n, mod, a, i, o, d in J:
            p = os.path.join(out, f'{n}-{tag}.onnx')
            with torch.no_grad(): torch.onnx.export(mod.eval(), a, p, input_names=i, output_names=o, dynamic_axes=d or None, opset_version=17, dynamo=False)
            g, ok = onnxsim.simplify(onnx.load(p)); assert ok, n
            # constants become ordinary weights, and weights are stored at half precision (they run at full precision)
            keep = []
            for q in g.graph.node:
                if q.op_type == 'Constant' and q.attribute[0].name == 'value' and len(N.to_array(q.attribute[0].t).tobytes()) >= 1024: t = q.attribute[0].t; t.name = q.output[0]; g.graph.initializer.append(t)
                else: keep.append(q)
            cast = []
            for t in g.graph.initializer:
                v = N.to_array(t); half = v.dtype == np.float32 and v.nbytes >= 1024 and np.abs(v).max() < 6e4
                if half: v = v.astype(np.float16); cast.append(onnx.helper.make_node('Cast', [t.name + '_h'], [t.name], to=1)); t.CopyFrom(N.from_array(v, t.name + '_h'))
                b = v.tobytes()
                if len(b) < 1024: continue
                h = hashlib.sha256(b).digest()
                if h not in seen: blob.write(b'\0' * (-blob.tell() % 4096)); seen[h] = blob.tell(); blob.write(b)
                t.ClearField('raw_data'); t.ClearField('float_data'); t.data_location = onnx.TensorProto.EXTERNAL; del t.external_data[:]
                for k, x in (('location', 'weights.bin'), ('offset', seen[h]), ('length', len(b))): e = t.external_data.add(); e.key = k; e.value = str(x)
            del g.graph.node[:]; g.graph.node.extend(cast + keep)
            onnx.save(g, p); print(p, os.path.getsize(p) // 1024, 'KB')
    m.no_mem_embed.detach().numpy().astype('<f4').tofile(os.path.join(out, 'nomem.bin')); blob.close(); print('weights', round(os.path.getsize(blob.name) / 1e6, 1), 'MB')
