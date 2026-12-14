// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/monitor_params.wgsl
//! requires: raw/btp2.wgsl
//! requires: video/hlg.wgsl
//! requires: video/waveform.wgsl
// The camera screen's monitor while the mosaic records (tonality-nle's docs/research/OPEN-GATE.md, "Exposing by the sensor"): a
// 'btp2' frame as the camera gives it (BGGR; its rows bound as 32-bit words, as in btp2_mosaic.wgsl), shown small with
// what an operator exposes by. Each pixel of the picture covers `P.scale` × `P.scale` of the frame's 2 × 2 blocks,
// every sensel of them read once: their reds, greens and blues averaged (0 at black, 1 at the sensor's white; the
// frames arrive white-balanced) and turned into scene-linear BT.2020 at HLG's scale as the develop turns them
// (`to_output`). Then the pixel is
//
// - shown in a look (`P.look`): 0 HLG, as the develop records it; 1 a standard-range picture, BT.709 with its
//   highlights rolled off so that the sensor's clip reaches white, put into HLG at reference white (75 % signal,
//   ITU-R BT.2408) for the same Metal layer; 2 "final", the screen's approximation of a finished rendering, with
//   fixed values (the recording keeps the sensor's; a workstation's develop adapts to the scene): middle grey
//   raised to 45 % of diffuse white, contrast 1.5 under it and 1.2 over it, a toe that deepens the blacks, the
//   highlights rolled off to HLG's peak, and the colour 1.25 times as saturated, each channel on its own as film
//   does. Set by the owner's take beside Final Cut Camera's of the same room (OPEN-GATE.md, "A look for the
//   screen");
// - covered by zebras or false colour (`P.overlay`), judged by the sensels themselves: clipped when any of them is
//   at the clip (`P.clip`), near it within half a stop of that. False colour places the rest by their luma in stops
//   from middle grey as the develop will show it, 18 % of diffuse white, which the camera's gain sets;
// - counted, unless `P.waves` is 0, into the waveforms (video/waveform.wgsl) in stops under the clip, from 0 at the
//   top to `WAVE_STOPS` at the bottom: red, green and blue as the sensor holds them, and the luma on the sensels'
//   scale.
//
// Its sensels are counted into `counts`, four counters for each slot: those at the clip, those within half a stop of
// it, and those of pixels whose luma is in the noise (under 1/512 of white, nine stops down: about 8 levels of 4079
// over black). Each workgroup sums its own, then adds them once.

// Half a stop under the clip, and the noise's level.
const NEAR: f32 = 0.70710678;
const DARK: f32 = 0.001953125;
// Middle grey as the develop shows it: 18 % of diffuse white, which `to_output` puts at 0.2647.
const GREY: f32 = 0.0476460;
// Where the standard-range look's shoulder begins, in diffuse whites (a stop under).
const SHOULDER: f32 = 0.5;

@group(0) @binding(0) var<uniform> P: MonitorParams;
@group(0) @binding(1) var words: texture_2d<u32>;
@group(0) @binding(2) var picture: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<storage, read_write> bins: array<atomic<u32>, WAVE_BINS>;
@group(0) @binding(4) var<storage, read_write> counts: array<atomic<u32>, 16>;

var<workgroup> sums: array<atomic<u32>, 3>;

fn level(raw: u32) -> f32 {
  return max((f32(raw) - P.black) / (P.white - P.black), 0.0);
}

// A level on the sensels' scale → its row of the waveform: the clip at the top, `WAVE_STOPS` under it at the bottom.
fn stops_level(v: f32) -> u32 {
  return wave_level((log2(max(v, exp2(-WAVE_STOPS))) + WAVE_STOPS) / WAVE_STOPS);
}

fn luma_2020(c: vec3f) -> f32 {
  return dot(c, vec3f(0.2627, 0.6780, 0.0593));
}

// Linear BT.2020 → linear BT.709, and back (D65 both).
fn bt709_of_2020(c: vec3f) -> vec3f {
  return vec3f(1.6605 * c.r - 0.5876 * c.g - 0.0728 * c.b,
               -0.1246 * c.r + 1.1329 * c.g - 0.0083 * c.b,
               -0.0182 * c.r - 0.1006 * c.g + 1.1187 * c.b);
}
fn bt2020_of_709(c: vec3f) -> vec3f {
  return vec3f(0.6274 * c.r + 0.3293 * c.g + 0.0433 * c.b,
               0.0691 * c.r + 0.9195 * c.g + 0.0114 * c.b,
               0.0164 * c.r + 0.0880 * c.g + 0.8956 * c.b);
}

// The standard-range look's curve, in diffuse whites: as it is up to the shoulder, then the rest up to the clip
// (`w`) rolled off into what is left up to 1, its slope unbroken (the extended Reinhard curve on the excess).
fn shoulder(x: f32, w: f32) -> f32 {
  if (x <= SHOULDER) { return x; }
  let room = 1.0 - SHOULDER;
  let u = (x - SHOULDER) / room;
  let top = max(w - SHOULDER, room) / room;
  return SHOULDER + room * min(u * (1.0 + u / (top * top)) / (1.0 + u), 1.0);
}

// The final look's curve, of diffuse white in and out (grey 0.18 in).
const FINAL_GREY: f32 = 0.45;
const FINAL_UNDER: f32 = 1.5;
const FINAL_OVER: f32 = 1.2;
const FINAL_TOE: f32 = 0.02;
const FINAL_SATURATION: f32 = 1.25;
fn final_curve(v: f32) -> f32 {
  let t = log2(max(v, 1e-6) / 0.18);
  var y = FINAL_GREY * exp2(select(FINAL_OVER, FINAL_UNDER, t < 0.0) * t);
  y = y * y / (y + FINAL_TOE);
  // From diffuse white up, rolled off to HLG's peak (1 / 0.2647 of diffuse white), its slope kept at diffuse white.
  let peak = 1.0 / 0.2647;
  if (y > 1.0) { y = 1.0 + (peak - 1.0) * (1.0 - exp(-(y - 1.0) / (peak - 1.0))); }
  return y;
}
fn look(lin: vec3f) -> vec3f {
  if (P.look == 2u) {
    let d = max(lin / 0.2647, vec3f(0.0));
    let l = luma_2020(d);
    let s = max(vec3f(l) + (d - vec3f(l)) * FINAL_SATURATION, vec3f(0.0));
    let y = vec3f(final_curve(s.r), final_curve(s.g), final_curve(s.b));
    return hlg_oetf3(clamp(y * 0.2647, vec3f(0.0), vec3f(1.0)));
  }
  if (P.look == 1u) {
    let d = max(bt709_of_2020(lin / 0.2647), vec3f(0.0));
    let w = P.clip_white;
    let s = vec3f(shoulder(d.r, w), shoulder(d.g, w), shoulder(d.b, w));
    return hlg_oetf3(max(bt2020_of_709(s), vec3f(0.0)) * 0.2647);
  }
  return hlg_oetf3(clamp(lin, vec3f(0.0), vec3f(1.0)));
}

// False colour, by the pixel's sensels for the top and by its luma's stops from middle grey for the rest; the picture
// in grey, a little dimmed, where none applies. In HLG signal, BT.2020.
fn false_colour(peak: f32, stops: f32, grey: f32) -> vec3f {
  if (peak >= P.clip) { return vec3f(0.9, 0.1, 0.1); }          // clipped
  if (peak >= P.clip * NEAR) { return vec3f(0.9, 0.85, 0.15); } // within half a stop of the clip
  if (abs(stops - 1.0) <= 1.0 / 3.0) { return vec3f(0.9, 0.5, 0.7); } // a stop over middle grey: skin
  if (abs(stops) <= 1.0 / 3.0) { return vec3f(0.25, 0.8, 0.3); }      // middle grey
  if (stops < -5.0) { return vec3f(0.5, 0.2, 0.7); }                  // in the noise
  if (stops <= -3.0) { return vec3f(0.2, 0.4, 0.9); }                 // dark: three to five stops under grey
  return vec3f(0.8 * grey);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u, @builtin(local_invocation_index) li: u32) {
  if (li == 0u) {
    atomicStore(&sums[0], 0u);
    atomicStore(&sums[1], 0u);
    atomicStore(&sums[2], 0u);
  }
  workgroupBarrier();

  if (id.x < P.size.x && id.y < P.size.y) {
    let side = 2u * P.scale;
    let p0 = side * id.xy;
    var sum = vec3f(0.0);
    var peak = 0.0;
    var clipped = 0u;
    var near = 0u;
    for (var j = 0u; j < side; j++) {
      let y = p0.y + j;
      var group = 0xffffffffu;
      var w = vec3u(0u);
      for (var i = 0u; i < side; i++) {
        let x = p0.x + i;
        // Eight sensels in three words: loaded once for the sensels of the row that share them.
        if (x / 8u != group) {
          group = x / 8u;
          w = vec3u(textureLoad(words, vec2u(3u * group, y), 0).r, textureLoad(words, vec2u(3u * group + 1u, y), 0).r,
                    textureLoad(words, vec2u(3u * group + 2u, y), 0).r);
        }
        let v = level(btp2_sensel(w, x % 8u));
        // BGGR: blue on even rows and columns, red on odd ones, green between.
        let odd = vec2u(x & 1u, y & 1u);
        if (odd.x == 0u && odd.y == 0u) {
          sum.b += v;
        } else if (odd.x == 1u && odd.y == 1u) {
          sum.r += v;
        } else {
          sum.g += v;
        }
        peak = max(peak, v);
        if (v >= P.clip) {
          clipped += 1u;
        } else if (v >= P.clip * NEAR) {
          near += 1u;
        }
      }
    }
    let n = f32(P.scale * P.scale);
    let cam = vec3f(sum.r / n, sum.g / (2.0 * n), sum.b / n);
    let lin = P.to_output * cam;
    let y_lin = luma_2020(max(lin, vec3f(0.0)));
    // The luma on the sensels' scale, and in stops from middle grey as the develop shows it.
    let y_sensel = y_lin / P.exposure_scale;
    let stops = log2(max(y_lin, 1e-7) / GREY);

    var rgb = look(lin);
    if (P.overlay == 1u) {
      // Clipped: black stripes that crawl; near the clip: thin grey ones the other way.
      if (peak >= P.clip) {
        if (((id.x + id.y + P.phase / 2u) / 4u) % 2u == 0u) { rgb = vec3f(0.0); }
      } else if (peak >= P.clip * NEAR) {
        if ((id.x + P.size.y - id.y + P.phase / 2u) % 8u < 2u) { rgb = vec3f(0.45); }
      }
    } else if (P.overlay == 2u) {
      rgb = false_colour(peak, stops, luma_2020(rgb));
    }
    textureStore(picture, id.xy, vec4f(rgb, 1.0));

    if (P.waves != 0u) {
      let column = id.x * WAVE_COLUMNS / P.size.x;
      atomicAdd(&bins[wave_bin(0u, stops_level(cam.r), column)], 1u);
      atomicAdd(&bins[wave_bin(1u, stops_level(cam.g), column)], 1u);
      atomicAdd(&bins[wave_bin(2u, stops_level(cam.b), column)], 1u);
      atomicAdd(&bins[wave_bin(3u, stops_level(y_sensel), column)], 1u);
    }
    if (clipped > 0u) { atomicAdd(&sums[0], clipped); }
    if (near > 0u) { atomicAdd(&sums[1], near); }
    if (y_sensel < DARK) { atomicAdd(&sums[2], side * side); }
  }

  workgroupBarrier();
  if (li == 0u) {
    let base = 4u * P.slot;
    let c = atomicLoad(&sums[0]);
    let m = atomicLoad(&sums[1]);
    let d = atomicLoad(&sums[2]);
    if (c > 0u) { atomicAdd(&counts[base], c); }
    if (m > 0u) { atomicAdd(&counts[base + 1u], m); }
    if (d > 0u) { atomicAdd(&counts[base + 2u], d); }
  }
}
