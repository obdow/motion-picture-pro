// A finished frame as bytes for the encoder. pack.rs has the same formulas for the processor, and compares the two.
// Each format gets programs of its own, made with these constants. One program for everything had 6,500 steps on Windows.
override PART: u32 = 0u;   // 0 brightness, 1 color in two planes, 2 color in pairs, 3 transparency, 4 red green blue alpha
override BITS: u32 = 8u;   // 8, 10, 11 (10 at the upper end of 16) or 16 with the bytes the other way round
override SX: u32 = 2u;     // color resolution
override SY: u32 = 2u;
override ALPHA: u32 = 0u;  // keeps transparency
override MAP: u32 = 0u;    // 0 as it is, 1 HLG to standard, 2 HLG, 3 HLG to PQ
struct Pk {
  bg: vec4f,
  w: u32, h: u32,
  words: u32,        // four bytes each, in a row of this part
  start: u32,        // where this part starts, in words
  second: u32,       // where its second plane starts, in words
  seed: u32,
  rows: u32, pad: u32,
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
  if (MAP == 1u) { return pow(knee(M27 * (light(c) * 1000. / 203.)), vec3f(1. / 2.2)); }
  if (MAP == 3u) { let n = light(c) * .1; return vec3f(pq_code(n.r), pq_code(n.g), pq_code(n.b)); }
  return c;
}
fn at(p: vec2f) -> vec4f {
  let c = textureSampleLevel(pt, ps, p / vec2f(f32(k.w), f32(k.h)), 0.);
  if (ALPHA == 1u) { return vec4f(clamp(mapped(select(vec3f(0.), c.rgb / max(c.a, 1e-6), c.a > 0.)), vec3f(0.), vec3f(1.)), clamp(c.a, 0., 1.)); }
  return vec4f(clamp(mapped(c.rgb + k.bg.rgb * (1. - c.a)), vec3f(0.), vec3f(1.)), 1.);
}
fn luma(c: vec3f) -> f32 { return dot(c, select(vec3f(.2126, .7152, .0722), Y20, MAP >= 2u)); }
/// A little noise hides steps in smooth areas.
fn whole(v: f32, id: vec2f) -> u32 {
  let d = hash(id + f32(k.seed) * vec2f(17., 31.)) - .5;
  if (BITS >= 10u) { let t = u32(clamp(floor(v * 4. + d + .5), 0., 1023.)); return select(t, t << 6u, BITS == 11u); }
  return u32(clamp(floor(v + d * .9 + .5), 0., 255.));
}
/// Brightness or transparency of one pixel.
fn one(x: u32, y: u32) -> u32 {
  if (x >= k.w) { return 0u; }
  let id = vec2f(f32(x), f32(y)); let c = at(id + .5);
  if (PART == 3u) { return u32(c.a * select(255., 1023., BITS >= 10u) + .5); }
  return whole(16. + 219. * luma(c.rgb), id);
}
/// Blue and red difference.
fn two(x: u32, y: u32) -> vec2u {
  if (x * SX >= k.w) { return vec2u(0u); }
  let q = vec2f(f32(x * SX) + .5, (f32(y) + .5) * f32(SY)); var r: vec3f;
  if (SX == 2u) { r = (at(q - vec2f(.5, 0.)).rgb + at(q + vec2f(.5, 0.)).rgb) * .5; } else { r = at(q).rgb; }
  let l = luma(r); let id = vec2f(f32(x), f32(y) + 8192.);
  return vec2u(whole(128. + 224. * (r.b - l) / select(1.8556, 1.8814, MAP >= 2u), id),
    whole(128. + 224. * (r.r - l) / select(1.5748, 1.4746, MAP >= 2u), id + vec2f(4096., 0.)));
}
@compute @workgroup_size(8, 8) fn pack(@builtin(global_invocation_id) g: vec3u) {
  if (g.x >= k.words || g.y >= k.rows) { return; }
  let to = k.start + g.y * k.words + g.x;
  if (PART == 4u) {
    if (BITS == 16u) {
      let p = vec2u(g.x / 2u, g.y); if (p.x >= k.w) { bytes[to] = 0u; return; }
      let c = at(vec2f(p) + .5); let d = vec2u(select(c.rg, c.ba, (g.x & 1u) == 1u) * 65535. + .5);
      let s = ((d & vec2u(255u)) << vec2u(8u)) | (d >> vec2u(8u));
      bytes[to] = s.x | (s.y << 16u);
    } else {
      if (g.x >= k.w) { bytes[to] = 0u; return; }
      let d = vec4u(at(vec2f(g.xy) + .5) * 255. + .5);
      bytes[to] = d.x | (d.y << 8u) | (d.z << 16u) | (d.w << 24u);
    }
  } else if (PART == 1u) {
    let up = k.second + g.y * k.words + g.x;
    if (BITS >= 10u) {
      let a = two(g.x * 2u, g.y); let b = two(g.x * 2u + 1u, g.y);
      bytes[to] = a.x | (b.x << 16u); bytes[up] = a.y | (b.y << 16u);
    } else {
      let a = two(g.x * 4u, g.y); let b = two(g.x * 4u + 1u, g.y); let c = two(g.x * 4u + 2u, g.y); let d = two(g.x * 4u + 3u, g.y);
      bytes[to] = a.x | (b.x << 8u) | (c.x << 16u) | (d.x << 24u); bytes[up] = a.y | (b.y << 8u) | (c.y << 16u) | (d.y << 24u);
    }
  } else if (PART == 2u) {
    if (BITS >= 10u) { let a = two(g.x, g.y); bytes[to] = a.x | (a.y << 16u); }
    else { let a = two(g.x * 2u, g.y); let b = two(g.x * 2u + 1u, g.y); bytes[to] = a.x | (a.y << 8u) | (b.x << 16u) | (b.y << 24u); }
  } else {
    if (BITS >= 10u) { bytes[to] = one(g.x * 2u, g.y) | (one(g.x * 2u + 1u, g.y) << 16u); }
    else { let x = g.x * 4u; bytes[to] = one(x, g.y) | (one(x + 1u, g.y) << 8u) | (one(x + 2u, g.y) << 16u) | (one(x + 3u, g.y) << 24u); }
  }
}
