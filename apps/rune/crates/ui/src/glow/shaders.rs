//! The two WGSL passes from `src/renderer/components/chat/ascii-glow/shaders.ts`.
//! The uniform block is 12 floats (48 bytes) with WGSL alignment.

/// Floats in the shared uniform block, including the two padding words.
pub const UNIFORM_FLOATS: usize = 12;

pub const FIELD: &str = concat!(include_str!("uniforms.wgsl"), include_str!("field.wgsl"));
pub const ASCII: &str = concat!(include_str!("uniforms.wgsl"), include_str!("ascii.wgsl"));

/// Blits one glow picture into its effect slot. The picture is already premultiplied
/// in the frame's working colour, so the sample is copied as it is.
pub const BLIT: &str = r#"
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;
@group(0) @binding(2) var<uniform> place: vec4<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    var out: Out;
    out.pos = vec4<f32>(mix(place.xy, place.zw, uv), 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureSample(picture, nearest, in.uv);
}
"#;
