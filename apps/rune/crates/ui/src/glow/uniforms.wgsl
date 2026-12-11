struct Uniforms {
  resolution: vec2f,
  time: f32,
  pixelRatio: f32,
  ink: vec3f,
  opacity: f32,
  sceneSize: vec2f,
}
@group(0) @binding(0) var<uniform> u: Uniforms;
@vertex fn vertexMain(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
  let position = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
  return vec4f(position * 2.0 - 1.0, 0.0, 1.0);
}
