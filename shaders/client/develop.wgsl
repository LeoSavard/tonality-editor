// SPDX-License-Identifier: Apache-2.0
// Copyright Sidecar contributors
//! requires: uniforms/develop_params.wgsl develop/wb.wgsl develop/exposure.wgsl develop/gamut.wgsl develop/tone.wgsl develop/light.wgsl develop/masks.wgsl develop/mixer.wgsl develop/mono.wgsl develop/grain.wgsl develop/grading.wgsl develop/local.wgsl develop/haze.wgsl develop/output.wgsl
// Develop pass: full-screen triangle into developedTex (rgba16float, proxy size). Output is display-linear.

@group(0) @binding(0) var<uniform> P: DevelopParams;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var tone_lut: texture_1d<f32>;
// Black and white's table over the colour cube; 1×1×1 in colour.
@group(0) @binding(3) var mono_lut: texture_3d<f32>;
// The whole-frame maps at low resolution, rgba32float (not filterable everywhere, so `map_texel` interpolates by
// hand), one array to stay well inside the fragment stage's sixteen textures: layer 0 Texture and Clarity's two
// bands' guided-filter coefficients (`develop/local.wgsl`), layer 1 Dehaze's transmission coefficients, and the
// airlight in texel (0, 0) of layer 2 (`develop/haze.wgsl`, working space before exposure). 1×1 when unused.
@group(0) @binding(4) var maps: texture_2d_array<f32>;

// Layer `layer` of the whole-frame maps at frame position `at` of a frame `frame` pixels across: the maps cover the
// whole frame, one texel per `ceil(long edge / 1024)` pixels square (`sidecar_engine::maps::map_scale`).
fn map_texel(layer: i32, at: vec2f, frame: vec2f) -> vec4f {
  let k = max(ceil(max(frame.x, frame.y) / 1024.0), 1.0);
  let size = vec2i(textureDimensions(maps));
  let f = at / k - 0.5;
  let base = vec2i(floor(f));
  let t = f - floor(f);
  let last = size - 1;
  let c00 = textureLoad(maps, clamp(base, vec2i(0), last), layer, 0);
  let c10 = textureLoad(maps, clamp(base + vec2i(1, 0), vec2i(0), last), layer, 0);
  let c01 = textureLoad(maps, clamp(base + vec2i(0, 1), vec2i(0), last), layer, 0);
  let c11 = textureLoad(maps, clamp(base + vec2i(1, 1), vec2i(0), last), layer, 0);
  return mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y);
}

// Masks: one texture per adjustment, in the frame `M.frame` describes. Unused slots hold a 1×1 texture.
@group(1) @binding(0) var<uniform> M: MaskParams;
@group(1) @binding(1) var mask_sampler: sampler;
@group(1) @binding(2) var mask0: texture_2d<f32>;
@group(1) @binding(3) var mask1: texture_2d<f32>;
@group(1) @binding(4) var mask2: texture_2d<f32>;
@group(1) @binding(5) var mask3: texture_2d<f32>;
@group(1) @binding(6) var mask4: texture_2d<f32>;
@group(1) @binding(7) var mask5: texture_2d<f32>;
@group(1) @binding(8) var mask6: texture_2d<f32>;
@group(1) @binding(9) var mask7: texture_2d<f32>;
// Each layer's own curve, a row of 4,096 entries per layer (r32float), the identity for a layer without one.
@group(1) @binding(10) var layer_curves_tex: texture_2d<f32>;

fn mask_weights(pixel: vec2f) -> array<f32, 8> {
  var w = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
  if (M.count == 0u) { return w; }
  let size = select(vec2f(textureDimensions(source_tex)), M.frame.zw, M.frame.z > 0.0);
  let uv = (pixel + M.frame.xy) / size;
  w[0] = textureSampleLevel(mask0, mask_sampler, uv, 0.0).r;
  w[1] = textureSampleLevel(mask1, mask_sampler, uv, 0.0).r;
  w[2] = textureSampleLevel(mask2, mask_sampler, uv, 0.0).r;
  w[3] = textureSampleLevel(mask3, mask_sampler, uv, 0.0).r;
  w[4] = textureSampleLevel(mask4, mask_sampler, uv, 0.0).r;
  w[5] = textureSampleLevel(mask5, mask_sampler, uv, 0.0).r;
  w[6] = textureSampleLevel(mask6, mask_sampler, uv, 0.0).r;
  w[7] = textureSampleLevel(mask7, mask_sampler, uv, 0.0).r;
  return w;
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  let src = textureLoad(source_tex, vec2i(pos.xy), 0);
  let developed = P.display_referred > 0.5;
  var local = mask_start(P.tone, P.mixer, P.saturation);
  let weights = mask_weights(pos.xy);
  for (var i = 0u; i < min(M.count, 8u); i++) { mask_add(&local, M.layers[i], i, weights[i], P.tone); }
  var c = white_balance(src.rgb, P.wb_mul * local.gain);      // 1
  c = exposure(c, P.exposure * exp2(local.ev));                // 2
  c = P.cam_to_work * c;                                       // 3
  // Where this pixel is in the whole frame — `M.frame` says where a loupe's tile sits in it — so a tile's maps
  // and grain are the export's.
  let frame = select(vec2f(textureDimensions(source_tex)), M.frame.zw, M.frame.z > 0.0);
  let at = vec2i(pos.xy) + vec2i(M.frame.xy);
  // Texture and Clarity, on the scene's light: a gain from the source's own detail, so exposure, white balance and
  // the masks don't move the bands.
  var detail = 0.0;
  if (P.local.z > 0.5 && textureDimensions(maps).x > 1u) {
    let coef = map_texel(0, vec2f(at) + 0.5, frame);
    c = local_contrast(c, src.rgb, coef, P.local);
    detail = local_detail(src.rgb, coef);
  }
  // Dehaze, on the scene's light: the airlight scaled into this pixel's exposure, the transmission at this
  // pixel's own luminance.
  if (P.local.w != 0.0 && textureDimensions(maps).x > 1u) {
    let ab = map_texel(1, vec2f(at) + 0.5, frame).xy;
    let t = clamp(ab.x * guided_guide(src.rgb, 1u) + ab.y, 0.0, 1.0);
    let air = textureLoad(maps, vec2i(0), 2, 0).rgb * P.exposure * exp2(local.ev);
    c = haze_apply(c, air, t, P.local.w);
  }
  // Highlights, Shadows and Contrast on the scene's light: per pixel, or on the pixel's surroundings with its
  // own detail kept (`P.light.w`).
  c = light_apply(c, P.light, detail);
  // Black and white: the film's exposure in place of the colour, before the tone map, as film is exposed.
  if (P.mono.x > 0.5) { c = vec3f(mono_exposure(c, mono_lut, P.mono.y)); }
  // Grain, in the exposure the tone map is about to take, placed on the whole frame.
  if (P.grain.x > 0.0) {
    c = grain_apply(c, grain_noise(at, P.grain.y * max(frame.x, frame.y)), P.grain.x, P.tone, developed);
  }
  var e: f32;
  if (developed) {
    // Already inside its own display gamut and already tone-mapped: neither step is the file's to take again.
    e = tone_display_curve_in(c, local.tone);                  // 4
  } else {
    c = gamut_compress(c);
    e = tone_map_curve_in(c, local.tone);                      // 4
  }
  e = layer_curves(lut_sample(tone_lut, e), layer_curves_tex, local.curves, M.count);
  c = tone_apply(c, e, developed);
  // The fade to neutral is keyed on what the sensor did not measure — the share of clipped samples around the
  // pixel, in the source's alpha — rather than on how bright the output is: a bright colour that was measured
  // keeps it at any level, and a reconstructed one has no colour of its own to keep. A developed file's alpha
  // carries no clipping.
  if (!developed) { c = mix(c, vec3f(dot(c, LUMA_2020)), clamp(src.a, 0.0, 1.0)); }
  c = mask_saturation(mask_contrast(c, local.contrast), local.saturation);
  c = color_mixer(c, local.mixer);                             // 5
  if (P.grade_split.x > 0.5) { c = color_grade(c, P.grade, P.grade_split); }
  c = mask_uniformity(c, local.pull, M.count);
  c = output_transform(c, P.work_to_disp, developed);
  return vec4f(c, 1.0);
}
