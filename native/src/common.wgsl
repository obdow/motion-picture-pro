// Colors, shared by shaders.wgsl and pack.wgsl.
fn hlg(x: f32) -> f32 { return select((exp((x - .55991073) / .17883277) + .28466892) / 12., x * x / 3., x <= .5); }
const M27 = mat3x3f(1.660491, -.124550, -.018151, -.587641, 1.132900, -.100579, -.072850, -.008349, 1.118730);
fn knee(c: vec3f) -> vec3f {
  let m = max(c.r, max(c.g, c.b)); let k = .6;
  if (m <= k) { return max(c, vec3f(0.)); }
  let t = k + (1. - k) * (1. - exp(-(m - k) / (1. - k))); let r = c * (t / m);
  let w = clamp((m - 1.) / 6., 0., .7);
  return max(mix(r, vec3f(t), w), vec3f(0.));
}
