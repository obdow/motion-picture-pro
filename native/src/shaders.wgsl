// Everything the graphics chip does. The formulas are the ones of the current app, so pictures match.
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn full(@builtin(vertex_index) i: u32) -> V {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return V(vec4f(p.x * 2. - 1., 1. - p.y * 2., 0., 1.), p);
}

// ---- a decoded picture, straight to the size it is needed at ----
struct Src {
  size: vec2f,       // of the stored picture
  sub: vec2f,        // color resolution
  k: vec2f,          // weights of red and blue
  foot: vec2f,       // how many stored pixels one output pixel covers
  unit: f32,         // turns a sample into 8-bit steps
  full: f32,         // 0, or the largest value of full range
  rot: u32,
  hdr: u32,
  paired: u32,
  pad0: u32, pad1: u32, pad2: u32,
}
@group(0) @binding(0) var<uniform> s: Src;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var ty: texture_2d<f32>;
@group(0) @binding(3) var tu: texture_2d<f32>;
@group(0) @binding(4) var tv: texture_2d<f32>;

fn hlg(x: f32) -> f32 { return select((exp((x - .55991073) / .17883277) + .28466892) / 12., x * x / 3., x <= .5); }
fn pq(x: f32) -> f32 { let p = pow(max(x, 0.), 1. / 78.84375); return pow(max(p - .8359375, 0.) / (18.8515625 - 18.6875 * p), 1. / .1593017578125); }
const M27 = mat3x3f(1.660491, -.124550, -.018151, -.587641, 1.132900, -.100579, -.072850, -.008349, 1.118730);
fn knee(c: vec3f) -> vec3f {
  let m = max(c.r, max(c.g, c.b)); let k = .6;
  if (m <= k) { return max(c, vec3f(0.)); }
  let t = k + (1. - k) * (1. - exp(-(m - k) / (1. - k))); let r = c * (t / m);
  let w = clamp((m - 1.) / 6., 0., .7);
  return max(mix(r, vec3f(t), w), vec3f(0.));
}
/// HDR footage in a standard project.
fn to_sdr(c0: vec3f) -> vec3f {
  var l: vec3f;
  if (s.hdr == 1u) {
    let c = clamp(c0, vec3f(0.), vec3f(1.));
    l = vec3f(hlg(c.r), hlg(c.g), hlg(c.b));
    l = l * pow(max(dot(l, vec3f(.2627, .678, .0593)), 1e-5), .2) * 1000. / 203.;
  } else { l = vec3f(pq(c0.r), pq(c0.g), pq(c0.b)) * 10000. / 203.; }
  return pow(knee(M27 * l), vec3f(1. / 2.2));
}
@fragment fn source(i: V) -> @location(0) vec4f {
  var q = i.uv;
  if (s.rot == 90u) { q = vec2f(i.uv.y, 1. - i.uv.x); }
  else if (s.rot == 180u) { q = 1. - i.uv; }
  else if (s.rot == 270u) { q = vec2f(1. - i.uv.y, i.uv.x); }
  let p = q * s.size;
  // Shrinking looks at every pixel it covers. Each sample already averages two, so half as many are enough.
  let n = vec2i(clamp(ceil(s.foot * .75), vec2f(1.), vec2f(8.)));
  var y = 0.;
  for (var b = 0; b < n.y; b++) { for (var a = 0; a < n.x; a++) {
    let o = ((vec2f(f32(a), f32(b)) + .5) / vec2f(n) - .5) * s.foot;
    y += textureSampleLevel(ty, smp, (p + o) / s.size, 0.).r;
  } }
  y /= f32(n.x * n.y);
  let m = max((n + 1) / 2, vec2i(1));
  let cs = ceil(s.size / s.sub);
  var c = vec2f(0.);
  for (var b = 0; b < m.y; b++) { for (var a = 0; a < m.x; a++) {
    let o = ((vec2f(f32(a), f32(b)) + .5) / vec2f(m) - .5) * s.foot;
    var t = p + o;
    // Color samples sit on the left pixel of each pair, and halfway between two rows.
    t = vec2f(select(t.x, (t.x - .5) / 2. + .5, s.sub.x > 1.), t.y / s.sub.y) / cs;
    let u = textureSampleLevel(tu, smp, t, 0.);
    c += select(vec2f(u.r, textureSampleLevel(tv, smp, t, 0.).r), u.rg, s.paired == 1u);
  } }
  c /= f32(m.x * m.y);
  y *= s.unit; c *= s.unit;
  if (s.full > 0.) { y /= s.full; c = (c - 128.) / s.full; } else { y = (y - 16.) / 219.; c = (c - 128.) / 224.; }
  let kr = s.k.x; let kb = s.k.y; let kg = 1. - kr - kb;
  var rgb = vec3f(y + 2. * (1. - kr) * c.y, y - 2. * kb * (1. - kb) / kg * c.x - 2. * kr * (1. - kr) / kg * c.y, y + 2. * (1. - kb) * c.x);
  if (s.hdr > 0u) { rgb = to_sdr(rgb); }
  return vec4f(rgb, 1.);
}

/// A picture that already has red, green, blue and transparency.
@fragment fn plain(i: V) -> @location(0) vec4f {
  var q = i.uv;
  if (s.rot == 90u) { q = vec2f(i.uv.y, 1. - i.uv.x); }
  else if (s.rot == 180u) { q = 1. - i.uv; }
  else if (s.rot == 270u) { q = vec2f(1. - i.uv.y, i.uv.x); }
  let p = q * s.size;
  let n = vec2i(clamp(ceil(s.foot * .75), vec2f(1.), vec2f(8.)));
  var c = vec4f(0.);
  for (var b = 0; b < n.y; b++) { for (var a = 0; a < n.x; a++) {
    let o = ((vec2f(f32(a), f32(b)) + .5) / vec2f(n) - .5) * s.foot;
    let t = textureSampleLevel(ty, smp, (p + o) / s.size, 0.);
    c += vec4f(t.rgb * t.a, t.a);
  } }
  return c / f32(n.x * n.y);
}

// ---- a finished frame as bytes for the encoder ----
struct Pk {
  bg: vec4f,
  w: u32, h: u32,
  stride: u32,       // samples per row
  sx: u32, sy: u32,  // color resolution
  kind: u32,         // 0 three planes, 1 color in pairs, 2 red green blue alpha side by side
  bits: u32,         // 8, 10, 11 (10 at the upper end of 16) or 16 with the bytes the other way round
  alpha: u32,        // keeps transparency
  seed: u32,
  map: u32,          // 0 as it is, 1 HLG to standard, 2 HLG, 3 HLG to PQ
  pad0: u32, pad1: u32,
}
@group(0) @binding(0) var<uniform> k: Pk;
@group(0) @binding(1) var ps: sampler;
@group(0) @binding(2) var pt: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> bytes: array<u32>;
const Y20 = vec3f(.2627, .678, .0593);
fn hash(p: vec2f) -> f32 { var q = fract(vec3f(p.x, p.y, p.x) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
fn light(c0: vec3f) -> vec3f {
  let c = clamp(c0, vec3f(0.), vec3f(1.)); let e = vec3f(hlg(c.r), hlg(c.g), hlg(c.b));
  return e * pow(max(dot(e, Y20), 1e-5), .2);
}
fn pq_code(y: f32) -> f32 { let p = pow(clamp(y, 0., 1.), .1593017578125); return pow((.8359375 + 18.8515625 * p) / (1. + 18.6875 * p), 78.84375); }
fn mapped(c: vec3f) -> vec3f {
  if (k.map == 1u) { return pow(knee(M27 * (light(c) * 1000. / 203.)), vec3f(1. / 2.2)); }
  if (k.map == 3u) { let n = light(c) * .1; return vec3f(pq_code(n.r), pq_code(n.g), pq_code(n.b)); }
  return c;
}
fn at(p: vec2f) -> vec4f {
  let c = textureSampleLevel(pt, ps, p / vec2f(f32(k.w), f32(k.h)), 0.);
  if (k.alpha == 1u) { return vec4f(clamp(mapped(select(vec3f(0.), c.rgb / max(c.a, 1e-6), c.a > 0.)), vec3f(0.), vec3f(1.)), c.a); }
  return vec4f(clamp(mapped(c.rgb + k.bg.rgb * (1. - c.a)), vec3f(0.), vec3f(1.)), 1.);
}
fn luma(c: vec3f) -> f32 { return dot(c, select(vec3f(.2126, .7152, .0722), Y20, k.map >= 2u)); }
/// The value at sample number `n` of the whole picture: brightness first, then color, then transparency.
fn value(n: u32) -> u32 {
  if (k.kind == 2u) {
    let row = k.stride / 4u; let i = n / 4u; let p = vec2u(i % row, i / row);
    if (p.x >= k.w) { return 0u; }
    let v = clamp(at(vec2f(p) + .5)[n % 4u], 0., 1.);
    if (k.bits == 16u) { let t = u32(v * 65535. + .5); return ((t & 255u) << 8u) | (t >> 8u); }
    return u32(v * 255. + .5);
  }
  let row = k.stride; var v: f32; var id: vec2f;
  let full = row * k.h; let cr = row / k.sx; let ch = k.h / k.sy; let color = 2u * cr * ch;
  if (n < full) {
    let p = vec2u(n % row, n / row); id = vec2f(p);
    if (p.x >= k.w) { return 0u; }
    v = 16. + 219. * luma(at(id + .5).rgb);
  } else if (n < full + color) {
    let c = n - full; var p: vec2u; var red: bool;
    if (k.kind == 0u) { let sz = cr * ch; red = c >= sz; let e = c % sz; p = vec2u(e % cr, e / cr); }
    else { p = vec2u((c % row) / 2u, c / row); red = (c & 1u) == 1u; }
    if (p.x >= k.w / k.sx) { return 0u; }
    id = vec2f(p) + vec2f(select(0., 4096., red), 8192.);
    let q = vec2f(f32(p.x * k.sx) + .5, (f32(p.y) + .5) * f32(k.sy));
    var r = at(q).rgb;
    if (k.sx == 2u) { r = (at(q - vec2f(.5, 0.)).rgb + at(q + vec2f(.5, 0.)).rgb) * .5; }
    let y = luma(r); let wide = k.map >= 2u;
    v = 128. + 224. * select((r.b - y) / select(1.8556, 1.8814, wide), (r.r - y) / select(1.5748, 1.4746, wide), red);
  } else {
    let c = n - full - color; let p = vec2u(c % row, c / row);
    if (p.x >= k.w) { return 0u; }
    let a = clamp(at(vec2f(p) + .5).a, 0., 1.);
    return u32(a * select(255., 1023., k.bits >= 10u) + .5);
  }
  // A little noise hides steps in smooth areas.
  let d = hash(id + f32(k.seed) * vec2f(17., 31.)) - .5;
  if (k.bits >= 10u) { let t = u32(clamp(floor(v * 4. + d + .5), 0., 1023.)); return select(t, t << 6u, k.bits == 11u); }
  return u32(clamp(floor(v + d * .9 + .5), 0., 255.));
}
@compute @workgroup_size(8, 8) fn pack(@builtin(global_invocation_id) g: vec3u) {
  let per = select(4u, 2u, k.bits > 8u); let words = k.stride / per;
  let w = g.y * words + g.x; let n = w * per;
  if (g.x >= words || w >= arrayLength(&bytes)) { return; }
  if (per == 2u) { bytes[w] = value(n) | (value(n + 1u) << 16u); }
  else { bytes[w] = value(n) | (value(n + 1u) << 8u) | (value(n + 2u) << 16u) | (value(n + 3u) << 24u); }
}
