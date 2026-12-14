// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/waveform_params.wgsl
//! requires: video/waveform.wgsl
// The waveforms ios/preview.wgsl or ios/monitor.wgsl counted, drawn into an image `WAVE_COLUMNS` × `WAVE_LEVELS` for a
// layer in linear extended sRGB: Y′ in white (`P.mode` 0), or R′, G′ and B′ in their colours, over one another (1) or
// side by side (2). A cell is as bright as `1 - exp(-P.gain * count)`. The scale (`P.lines`): 0, HLG signal, 0 % at
// the bottom and 100 % at the top, faint lines at 0, 25, 50 and 100 % and a brighter one at 75 %, HLG's reference
// white (ITU-R BT.2408); 1, stops under the sensor's clip, a faint line at each stop, a brighter one at the clip
// (the top), and middle grey in green, over the traces, where `P.marker` says.

@group(0) @binding(0) var<uniform> P: WaveformParams;
@group(0) @binding(1) var<storage, read> bins: array<u32, WAVE_BINS>;
@group(0) @binding(2) var image: texture_storage_2d<rgba16float, write>;

fn trace(n: u32, gain: f32) -> f32 {
  return 1.0 - exp(-gain * f32(n));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= WAVE_COLUMNS || id.y >= WAVE_LEVELS) { return; }
  let level = WAVE_LEVELS - 1u - id.y;
  var rgb = vec3f(0.0);
  if (P.mode == 0u) {
    rgb = vec3f(trace(bins[wave_bin(3u, level, id.x)], P.gain));
  } else if (P.mode == 1u) {
    rgb = vec3f(trace(bins[wave_bin(0u, level, id.x)], P.gain), trace(bins[wave_bin(1u, level, id.x)], P.gain),
                trace(bins[wave_bin(2u, level, id.x)], P.gain));
  } else {
    // Three panels a third as wide, each of their columns three of the counts' columns.
    let width = (WAVE_COLUMNS + 2u) / 3u;
    let channel = min(id.x / width, 2u);
    let x = id.x - channel * width;
    var n = 0u;
    for (var k = 0u; k < 3u; k++) {
      n += bins[wave_bin(channel, level, min(3u * x + k, WAVE_COLUMNS - 1u))];
    }
    let colour = vec3f(f32(channel == 0u), f32(channel == 1u), f32(channel == 2u));
    rgb = colour * trace(n, P.gain / 3.0);
    if (x == 0u && channel > 0u) {
      rgb = max(rgb, vec3f(0.08));
    }
  }
  var line = vec3f(0.0);
  if (P.lines == 1u) {
    for (var k = 1.0; k <= WAVE_STOPS; k += 1.0) {
      if (level == wave_level((WAVE_STOPS - k) / WAVE_STOPS)) { line = vec3f(0.05); }
    }
    if (level == WAVE_LEVELS - 1u) { line = vec3f(0.2); }
    // Middle grey over the traces, so that it shows where they are thickest.
    if (P.marker >= 0.0 && (level == wave_level(P.marker) || level + 1u == wave_level(P.marker))) {
      rgb = 0.4 * rgb;
      line = vec3f(0.05, 0.6, 0.12);
    }
  } else {
    if (level == wave_level(0.0) || level == wave_level(0.25) || level == wave_level(0.5) || level == wave_level(1.0)) {
      line = vec3f(0.05);
    }
    if (level == wave_level(0.75)) {
      line = vec3f(0.12);
    }
  }
  textureStore(image, id.xy, vec4f(max(rgb, line), 1.0));
}
