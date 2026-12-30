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

fn pq(x: f32) -> f32 { let p = pow(max(x, 0.), 1. / 78.84375); return pow(max(p - .8359375, 0.) / (18.8515625 - 18.6875 * p), 1. / .1593017578125); }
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
