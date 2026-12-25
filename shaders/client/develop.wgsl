// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/develop_params.wgsl develop/negative.wgsl develop/wb.wgsl develop/exposure.wgsl develop/gamut.wgsl develop/tone.wgsl develop/light.wgsl develop/masks.wgsl develop/mixer.wgsl develop/look.wgsl develop/mono.wgsl develop/developer.wgsl develop/grain.wgsl develop/stock.wgsl develop/film.wgsl develop/slide.wgsl develop/process.wgsl develop/grading.wgsl develop/local.wgsl develop/haze.wgsl develop/channels.wgsl develop/output.wgsl
// Develop pass: full-screen triangle into developedTex (rgba16float, proxy size). Output is display-linear.
//
// The same pass as a compute kernel, `cs`: one thread per pixel of `developed_tex`, a storage texture in a group of
// its own (2), so that groups 0 and 1 are the fragment pass's to the binding. The phone runs it as Metal, translated
// by naga (`crates/capture-shaders`, `tonality-capture-msl`, which writes `develop.metal` and the uniforms' Swift
// mirror); the engine's `DevelopPass::render_kernel` runs it under wgpu, and a test holds its picture to `fs`'s.
// Both call `develop`, so there is one set of maths.

// An HDR render (a video's): the develop reads the screen's headroom from `P.pipeline` w. Off, as every photo is
// rendered, the headroom is the constant 1, which the compiler folds away: SDR compiles to the same code, and renders
// to the same bits, as before there was an HDR one. A separate pipeline sets it (`tonality_engine::develop`).
override HDR: bool = false;

@group(0) @binding(0) var<uniform> P: DevelopParams;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var tone_lut: texture_1d<f32>;
// Black and white's table over the colour cube; 1×1×1 in colour.
@group(0) @binding(3) var mono_lut: texture_3d<f32>;
// The whole-frame maps at low resolution, rgba32float (not filterable everywhere, so `map_texel` interpolates by
// hand), one array to stay well inside the fragment stage's sixteen textures: layer 0 Texture and Clarity's two
// bands' guided-filter coefficients (`develop/local.wgsl`), layer 1 Dehaze's transmission coefficients, the
// airlight in texel (0, 0) of layer 2 (`develop/haze.wgsl`, working space before exposure), and layer 3 Clarity's
// wide band's coefficients (process version 14). 1×1 when unused.
@group(0) @binding(4) var maps: texture_2d_array<f32>;
// Black and white's adjacency map (`tonality_color::developer`): the film's log exposure around each place, over
// the whole frame at the maps' size; 1×1 when there is none.
@group(0) @binding(5) var density_map: texture_2d<f32>;
// A colour stock's two tables (module `film`; `develop/slide.wgsl`): each colour's layer responses over the colour
// cube, and the slide's colour over the layers' log H. 1×1×1 without a stock.
@group(0) @binding(6) var slide_exposures: texture_3d<f32>;
@group(0) @binding(7) var slide_responses: texture_3d<f32>;

// Layer `layer` of the whole-frame maps at frame position `at` of a frame `frame` pixels across: the maps cover the
// whole frame, one texel per `ceil(long edge / 1024)` pixels square (`tonality_engine::maps::map_scale`).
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
// The kernel's output (`cs` only; the fragment pass writes its colour attachment instead).
@group(2) @binding(0) var developed_tex: texture_storage_2d<rgba16float, write>;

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

// The develop of one pixel, `pixel` of `source_tex`, as display-linear colour. The fragment pass's `pos.xy` is the
// pixel's centre; what read it reads `vec2f(pixel) + 0.5`, the same value to the bit.
fn develop(pixel: vec2i) -> vec4f {
  let src = negative_invert(textureLoad(source_tex, pixel, 0), P.negative);
  let developed = P.display_referred > 0.5;
  // The screen's headroom over SDR white (`DevelopParams::pipeline` w), on the HDR pipeline only.
  var hdr = 1.0;
  if (HDR) { hdr = max(P.pipeline.w, 1.0); }
  var local = mask_start(P.tone, P.mixer, P.saturation);
  let weights = mask_weights(vec2f(pixel) + 0.5);
  for (var i = 0u; i < min(M.count, 8u); i++) { mask_add(&local, M.layers[i], i, weights[i], P.tone); }
  var c = white_balance(src.rgb, P.wb_mul * local.gain);      // 1
  c = exposure(c, P.exposure * exp2(local.ev));                // 2
  c = P.cam_to_work * c;                                       // 3
  // Where this pixel is in the whole frame — `M.frame` says where a loupe's tile sits in it — so a tile's maps
  // and grain are the export's.
  let frame = select(vec2f(textureDimensions(source_tex)), M.frame.zw, M.frame.z > 0.0);
  let at = pixel + vec2i(M.frame.xy);
  // Texture and Clarity, on the scene's light: a gain from the source's own detail, so exposure, white balance and
  // the masks don't move the bands.
  var detail = 0.0;
  if (P.local.z > 0.5 && textureDimensions(maps).x > 1u) {
    let coef = map_texel(0, vec2f(at) + 0.5, frame);
    let wide = map_texel(3, vec2f(at) + 0.5, frame);
    let range = select(P.tone.xy, CLARITY_DEVELOPED_RANGE, developed);
    c = local_contrast(c, src.rgb, coef, wide, P.local, range);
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
  // The photosites' channels changed places, a RAW only: every tool after this one works on what they became.
  var alpha = 1.0;
  if (P.sites[4].x > 0.5) {
    alpha = site_alpha(c, P.sites);
    c = site_channels(c, P.sites);
  }
  // Highlights, Shadows and Contrast on the scene's light: per pixel, or on the pixel's surroundings with its
  // own detail kept (`P.light.w`).
  c = light_apply(c, P.light, detail);
  // Black and white: the film's exposure in place of the colour, before the tone map, as film is exposed; then
  // what the developer makes of it.
  if (P.mono.x > 0.5) {
    let e = mono_exposure(c, mono_lut, P.mono.y);
    // The adjacency map's own pass: the film's log exposure, nothing after it.
    if (P.mono.z > 0.5) { return vec4f(vec3f(log2(max(e, 1e-6) / 0.18)), 1.0); }
    var around = 0.0;
    var adjacency = 0.0;
    let map = vec2f(textureDimensions(density_map));
    if (P.developer.x != 0.0 && map.x > 1.0) {
      // The map averages `k` × `k` of the frame's pixels per texel (`tonality_color::maps::map_scale`).
      let k = max(ceil(max(frame.x, frame.y) / 1024.0), 1.0);
      around = textureSampleLevel(density_map, mask_sampler, (vec2f(at) + 0.5) / k / map, 0.0).r;
      adjacency = P.developer.x;
    }
    c = vec3f(developer_apply(e, around, adjacency, P.developer));
  }
  // The look stage on the scene's light, before the tone curve, in J, M, h (`develop/look.wgsl`): the mixer's bands
  // when the edit puts them here (`Mixer::scene`), and Vibrance. A RAW in colour only; a developed file's look acts
  // after its tones, below.
  if (!developed && P.mono.x < 0.5 && (P.pipeline.y > 0.5 || P.pipeline.z != 0.0)) {
    c = scene_look(c, local.mixer, P.pipeline.y > 0.5, P.pipeline.z);
  }
  // Halation (module `film`), colour film's: the red layer's exposure around this place, from the map, as light
  // before the grain. The map pass reads the red layer itself.
  if (P.mono.x < 0.5 && P.film.z > 0.0) {
    if (P.mono.z > 0.5) { return vec4f(vec3f(max(c.r, 0.0)), 1.0); }
    let map = vec2f(textureDimensions(density_map));
    if (map.x > 1.0) {
      let k = max(ceil(max(frame.x, frame.y) / 1024.0), 1.0);
      c = film_halation(c, textureSampleLevel(density_map, mask_sampler, (vec2f(at) + 0.5) / k / map, 0.0).r, P.film.z);
    }
  }
  // Grain, in the exposure the tone map is about to take, placed on the whole frame.
  if (P.grain.x > 0.0) {
    let size = P.grain.y * max(frame.x, frame.y);
    if (P.grain.w > 0.5) {
      // Colour film's (module `film`): a grain of its own in each dye layer.
      let n = vec3f(grain_noise_layer(at, size, 1u), grain_noise_layer(at, size, 2u), grain_noise_layer(at, size, 3u));
      c = grain_apply_layers(c, n, P.grain.x, P.grain.z, P.tone);
    } else {
      c = grain_apply(c, grain_noise(at, size), P.grain.x, P.grain.z, P.tone, developed);
    }
  }
  // A stock's curve: the shadows, grain and all, bent into its fog, the highlights over its shoulder.
  if (P.stock.x > 0.5) { c = vec3f(stock_print(c.r, P.stock, P.shoulder)); }
  // The light a colour stock is exposed to (module `film`): the working colour as it stands here, before the
  // neutral path compresses it into the display's gamut and tone-maps it. Grain is already in it, as a film's is.
  let scene = c;
  var e: f32;
  // Film rendering (module `film`; RAW only, `pack` leaves it at 0 for a developed file): the curve per channel,
  // blended with the neutral rendering by its amount. At 0 none of it runs, so the neutral path is unchanged.
  let film = P.film.x > 0.0;
  var ef = vec3f(0.0);
  if (developed) {
    // Already inside its own display gamut and already tone-mapped: neither step is the file's to take again.
    e = tone_display_curve_in(c, local.tone, hdr);             // 4
  } else {
    c = gamut_compress(c);
    e = tone_map_curve_in(c, local.tone, hdr);                 // 4
    if (film) { ef = film_curve_in(c, local.tone, P.film.y, hdr); }
  }
  e = layer_curves(user_curve(tone_lut, e, hdr), layer_curves_tex, local.curves, M.count);
  // Where the curves act (`Tone::per_channel`, RAW only; 0 for a developed file): R, G and B each through the
  // same curves, the hue held, blended with the luminance rendering. At 0 none of it runs.
  let before_tone = c;
  c = tone_apply(c, e, developed, hdr);
  if (P.tone_mix.x > 0.0) {
    let ec = tone_channels_in(before_tone, local.tone, hdr);
    let o = vec3f(
      tone_decode(layer_curves(user_curve(tone_lut, ec.r, hdr), layer_curves_tex, local.curves, M.count), hdr),
      tone_decode(layer_curves(user_curve(tone_lut, ec.g, hdr), layer_curves_tex, local.curves, M.count), hdr),
      tone_decode(layer_curves(user_curve(tone_lut, ec.b, hdr), layer_curves_tex, local.curves, M.count), hdr),
    );
    c = mix(c, hue_hold(before_tone, o), P.tone_mix.x);
  }
  c = tone_to_white(c, P.tone_mix.y);
  if (film) {
    let user = vec3f(
      layer_curves(user_curve(tone_lut, ef.r, hdr), layer_curves_tex, local.curves, M.count),
      layer_curves(user_curve(tone_lut, ef.g, hdr), layer_curves_tex, local.curves, M.count),
      layer_curves(user_curve(tone_lut, ef.b, hdr), layer_curves_tex, local.curves, M.count),
    );
    c = mix(c, vec3f(tone_decode(user.r, hdr), tone_decode(user.g, hdr), tone_decode(user.b, hdr)), P.film.x);
  }
  // Colour film, spectrally (module `film`): the stock's own chain in place of the neutral rendering, mixed in by
  // its amount. What comes out is a rendered picture — a slide on a light table — so Blacks, Whites and the
  // user's curve grade it the way they grade a developed file, which is the identity where they sit at their
  // defaults (`P.slide_tone` carries them in a developed file's terms).
  if (P.slide.x > 0.0) {
    let s = slide_colour(scene, slide_exposures, slide_responses, P.slide, P.slide_log_h);
    let graded = layer_curves(user_curve(tone_lut, tone_display_curve_in(s, P.slide_tone, hdr), hdr), layer_curves_tex, local.curves, M.count);
    c = mix(c, tone_apply(s, graded, true, hdr), P.slide.x);
  }
  // A pixel with clipped samples around it (the source's alpha) keeps the colour the ingest's highlight fill
  // gave it. It was once faded to neutral here, which turned a blown sky into a flat grey patch as soon as
  // Highlights brought it below white (DESIGN.md §7, "Clipped highlights keep their colour").
  c = mask_saturation(mask_contrast(c, local.contrast, hdr), local.saturation);
  // The mixer in OKLab after the tones: every edit's from before the look stage, and a developed file's.
  if (P.pipeline.y < 0.5) { c = color_mixer(c, local.mixer); } // 5
  if (developed && P.pipeline.z != 0.0) { c = scene_look(c, local.mixer, false, P.pipeline.z); }
  if (P.grade_split.x > 0.5) { c = color_grade(c, P.grade, P.grade_split); }
  c = mask_uniformity(c, local.pull, M.count);
  if (P.process.x > 0.5) { c = process_tones(c, P.process, P.process_dark, P.process_light); }
  c = output_transform(c, P.work_to_disp, developed, P.pipeline.x, hdr);
  return vec4f(c, alpha);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  return develop(vec2i(pos.xy));
}

// The same, one thread per pixel of `developed_tex`, which is `source_tex`'s size.
@compute @workgroup_size(16, 16)
fn cs(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(developed_tex);
  if (id.x >= size.x || id.y >= size.y) { return; }
  textureStore(developed_tex, vec2i(id.xy), develop(vec2i(id.xy)));
}
