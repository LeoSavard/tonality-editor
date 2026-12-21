// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The light a video frame holds (module `video`, docs/VIDEO.md): its R'G'B' to linear light, display-referred, 1 the
// reference white (203 cd/m² for HLG and PQ, ITU-R BT.2408; the picture's own white for SDR), and back to HLG.
// ITU-R BT.2100's HLG (OETF and OOTF, for a 1000 cd/m² display) and PQ, BT.1886 for SDR, and Apple Log. Mirrors
// `tonality_video::transfer`, whose tests hold the two together.

const VIDEO_REFERENCE_WHITE = 203.0;
const VIDEO_HLG_PEAK = 1000.0;
// The OOTF's system gamma at 1000 cd/m² (BT.2100: 1.2 + 0.42 log10(Lw / 1000)).
const VIDEO_HLG_GAMMA = 1.2;
const VIDEO_HLG_A = 0.17883277;
const VIDEO_HLG_B = 0.28466892;
const VIDEO_HLG_C = 0.55991073;
const VIDEO_LUMA_2020 = vec3f(0.2627, 0.6780, 0.0593);

fn hlg_inverse_oetf1(e: f32) -> f32 {
  if (e <= 0.5) { return e * e / 3.0; }
  return (exp((e - VIDEO_HLG_C) / VIDEO_HLG_A) + VIDEO_HLG_B) / 12.0;
}

fn hlg_oetf1(l: f32) -> f32 {
  let v = max(l, 0.0);
  if (v <= 1.0 / 12.0) { return sqrt(3.0 * v); }
  return VIDEO_HLG_A * log(12.0 * v - VIDEO_HLG_B) + VIDEO_HLG_C;
}

// HLG R'G'B' → display light over reference white, on the 1000 cd/m² display.
fn hlg_to_linear(rgb: vec3f) -> vec3f {
  let e = vec3f(hlg_inverse_oetf1(rgb.r), hlg_inverse_oetf1(rgb.g), hlg_inverse_oetf1(rgb.b));
  let ys = max(dot(e, VIDEO_LUMA_2020), 0.0);
  return e * (VIDEO_HLG_PEAK * pow(ys, VIDEO_HLG_GAMMA - 1.0) / VIDEO_REFERENCE_WHITE);
}

// Display light over reference white → HLG R'G'B' for the 1000 cd/m² display: the inverse OOTF, then the OETF.
fn linear_to_hlg(c: vec3f) -> vec3f {
  let f = max(c * (VIDEO_REFERENCE_WHITE / VIDEO_HLG_PEAK), vec3f(0.0));
  let yd = dot(f, VIDEO_LUMA_2020);
  if (yd <= 0.0) { return vec3f(0.0); }
  let ys = pow(yd, 1.0 / VIDEO_HLG_GAMMA);
  let e = min(f * pow(ys, 1.0 - VIDEO_HLG_GAMMA), vec3f(1.0));
  return vec3f(hlg_oetf1(e.r), hlg_oetf1(e.g), hlg_oetf1(e.b));
}

fn pq_to_linear1(e: f32) -> f32 {
  let m1 = 2610.0 / 16384.0;
  let m2 = 2523.0 / 4096.0 * 128.0;
  let c1 = 3424.0 / 4096.0;
  let c2 = 2413.0 / 4096.0 * 32.0;
  let c3 = 2392.0 / 4096.0 * 32.0;
  let p = pow(max(e, 0.0), 1.0 / m2);
  return 10000.0 * pow(max(p - c1, 0.0) / (c2 - c3 * p), 1.0 / m1) / VIDEO_REFERENCE_WHITE;
}

// Apple Log (and Apple Log 2's, the same curve): the signal → scene light, 1 a white of 100 % reflectance, which is
// taken as reference white (module `video-formats`).
const VIDEO_LOG_R0 = -0.05641088;
const VIDEO_LOG_RT = 0.01;
const VIDEO_LOG_C = 47.28711236;
const VIDEO_LOG_B = 0.00964052;
const VIDEO_LOG_GAMMA = 0.08550479;
const VIDEO_LOG_BETA = 0.69336945;

fn apple_log_to_linear1(p: f32) -> f32 {
  let pt = VIDEO_LOG_C * (VIDEO_LOG_RT - VIDEO_LOG_R0) * (VIDEO_LOG_RT - VIDEO_LOG_R0);
  if (p >= pt) { return exp2((p - VIDEO_LOG_BETA) / VIDEO_LOG_GAMMA) - VIDEO_LOG_B; }
  return sqrt(max(p, 0.0) / VIDEO_LOG_C) + VIDEO_LOG_R0;
}

// `transfer`: 1 SDR (BT.1886, a power of 2.4), 2 HLG, 3 PQ, 4 Apple Log (`tonality_video::transfer::code`).
fn video_to_linear(rgb: vec3f, transfer: u32) -> vec3f {
  switch transfer {
    case 2u: { return hlg_to_linear(rgb); }
    case 3u: { return vec3f(pq_to_linear1(rgb.r), pq_to_linear1(rgb.g), pq_to_linear1(rgb.b)); }
    case 4u: { return vec3f(apple_log_to_linear1(rgb.r), apple_log_to_linear1(rgb.g), apple_log_to_linear1(rgb.b)); }
    default: { return pow(max(rgb, vec3f(0.0)), vec3f(2.4)); }
  }
}
