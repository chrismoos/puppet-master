fn output_color(color: vec4<f32>) -> vec4<f32> {
  if (!SRGB_TARGET) { return color; }
  let linear = select(color.rgb / 12.92, pow((color.rgb + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), color.rgb > vec3<f32>(0.04045));
  return vec4<f32>(linear, color.a);
}

// Chromium's Skia mask gamma, so glyphs on a gamma-space target have the
// same weight as the browser dashboard's canvas terminal.
const MASK_GAMMA: f32 = 1.2;
const MASK_CONTRAST: f32 = 0.2;

fn mask_coverage(raw: f32, color: vec3<f32>) -> f32 {
  if (SRGB_TARGET) { return raw; }
  let lin_src = dot(pow(max(color, vec3<f32>(0.0)), vec3<f32>(MASK_GAMMA)), vec3<f32>(0.2126, 0.7152, 0.0722));
  let src = pow(lin_src, 1.0 / MASK_GAMMA);
  let dst = 1.0 - src;
  let lin_dst = pow(dst, MASK_GAMMA);
  let srca = raw + (1.0 - raw) * MASK_CONTRAST * lin_dst * raw;
  if (abs(src - dst) < 1.0 / 256.0) { return srca; }
  let out = pow(lin_src * srca + (1.0 - srca) * lin_dst, 1.0 / MASK_GAMMA);
  return clamp((out - dst) / (src - dst), 0.0, 1.0);
}

struct Viewport {
  size: vec2<f32>,
  _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var color_atlas: texture_2d<f32>;

fn corner(index: u32) -> vec2<f32> {
  return vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
}

fn to_clip(pixel: vec2<f32>) -> vec4<f32> {
  let ndc = pixel / viewport.size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
  return vec4<f32>(ndc, 0.0, 1.0);
}

struct RectOut {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
};

@vertex
fn rect_vs(
  @builtin(vertex_index) vertex: u32,
  @location(0) origin: vec2<f32>,
  @location(1) size: vec2<f32>,
  @location(2) color: vec4<f32>,
) -> RectOut {
  var out: RectOut;
  out.position = to_clip(origin + corner(vertex) * size);
  out.color = color;
  return out;
}

@fragment
fn rect_fs(in: RectOut) -> @location(0) vec4<f32> {
  return output_color(in.color);
}

struct GlyphOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

@vertex
fn glyph_vs(
  @builtin(vertex_index) vertex: u32,
  @location(0) origin: vec2<f32>,
  @location(1) size: vec2<f32>,
  @location(2) uv_origin: vec2<f32>,
  @location(3) uv_size: vec2<f32>,
  @location(4) color: vec4<f32>,
) -> GlyphOut {
  var out: GlyphOut;
  let c = corner(vertex);
  out.position = to_clip(origin + c * size);
  out.uv = uv_origin + c * uv_size;
  out.color = color;
  return out;
}

@fragment
fn glyph_fs(in: GlyphOut) -> @location(0) vec4<f32> {
  let coverage = mask_coverage(textureSample(atlas, atlas_sampler, in.uv).r, in.color.rgb);
  return output_color(vec4<f32>(in.color.rgb, in.color.a * coverage));
}

@fragment
fn color_glyph_fs(in: GlyphOut) -> @location(0) vec4<f32> {
  let texel = textureSample(color_atlas, atlas_sampler, in.uv);
  return output_color(vec4<f32>(texel.rgb, texel.a * in.color.a));
}
