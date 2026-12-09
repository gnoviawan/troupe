@group(0) @binding(1) var sceneSampler: sampler;
@group(0) @binding(2) var tScene: texture_2d<f32>;
@group(0) @binding(3) var glyphSampler: sampler;
@group(0) @binding(4) var tGlyphs: texture_2d<f32>;
const STRENGTH: f32 = 1.24888599;
const SCALE: f32 = 0.964551747;
const GLYPH_COUNT: f32 = 10.0;
const LUMA = vec3f(0.2126, 0.7152, 0.0722);
fn sceneLuma(uv: vec2f) -> f32 {
  let c = clamp(uv, vec2f(0.0), vec2f(1.0));
  return dot(textureSample(tScene, sceneSampler, vec2f(c.x, 1.0 - c.y)).rgb, LUMA);
}
@fragment fn fragmentMain(@builtin(position) position: vec4f) -> @location(0) vec4f {
  let frag = vec2f(position.x, u.resolution.y - position.y);
  let cellPx = vec2f(0.62, 1.0) * floor(SCALE * 9.0 * u.pixelRatio + 0.5);
  let cell = floor(frag / cellPx);
  let centre = (cell + 0.5) * cellPx;
  var ink = sceneLuma(centre / u.resolution) * 2.0;
  ink += sceneLuma((centre + cellPx * vec2f(0.3, 0.3)) / u.resolution);
  ink += sceneLuma((centre + cellPx * vec2f(-0.3, 0.3)) / u.resolution);
  ink += sceneLuma((centre + cellPx * vec2f(0.3, -0.3)) / u.resolution);
  ink += sceneLuma((centre + cellPx * vec2f(-0.3, -0.3)) / u.resolution);
  ink /= 6.0;
  let level = pow(clamp(ink * (0.9 + 0.3 * STRENGTH), 0.0, 1.0), 0.9);
  let glyph = floor(level * (GLYPH_COUNT - 1.0) + 0.5);
  let local = (frag - cell * cellPx) / cellPx;
  let atlas = vec2f((glyph + local.x) / GLYPH_COUNT, 1.0 - local.y);
  let mask = textureSample(tGlyphs, glyphSampler, atlas).r;
  // Glyph 0 is a space and glyph 1 the "." haze: both stay empty.
  let alpha = select(0.0, mask * u.opacity, glyph >= 2.0);
  return vec4f(u.ink * alpha, alpha);
}
