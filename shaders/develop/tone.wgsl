// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: common/transfer.wgsl common/color.wgsl common/jmh.wgsl
// Module 4 — tone map. Below middle grey, luminance is log-encoded between black and white EV and shaped by a
// normalized logistic; above it, a straight segment in log-log meets a shoulder that reaches white at the white
// point. Then the user's monotone curve (a 4,096-entry LUT over display-encoded values). RGB is scaled by the
// luminance ratio, which keeps channel ratios and therefore hue. Highlights, Shadows and Contrast are not here:
// they act on the scene's light before this (`develop/light.wgsl`).
//
// For a screen brighter than SDR white (HDR, `DevelopParams::pipeline` w): with headroom `h` above white, the
// shoulder reaches `h` instead of 1 and the white point moves up by the extra stops, so the light past SDR white is
// shown instead of compressed; the user's curve continues past 1 at slope 1. At `h` = 1 every step is the SDR one,
// to the bit. A placeholder until the owner chooses by eye; Tonalité for iPhone develops for its screen the same way.

// The ceiling the tone stage works to, encoded: white, or the HDR screen's brightest.
fn tone_top(h: f32) -> f32 {
  if (h <= 1.0) { return 1.0; }
  return 1.055 * pow(h, 1.0 / 2.4) - 0.055;
}

// `srgb_encode1` up to the headroom `h` rather than white.
fn tone_encode(x: f32, h: f32) -> f32 {
  let v = clamp(x, 0.0, max(h, 1.0));
  if (v <= 0.0031308) { return 12.92 * v; }
  return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

// `srgb_decode1`, past white when there is headroom (`h` > 1).
fn tone_decode(e: f32, h: f32) -> f32 {
  if (h <= 1.0) { return srgb_decode1(e); }
  let v = max(e, 0.0);
  if (v <= 0.04045) { return v / 12.92; }
  return pow((v + 0.055) / 1.055, 2.4);
}

fn lut_sample(lut: texture_1d<f32>, v: f32) -> f32 {
  let last = textureDimensions(lut) - 1u;
  let f = clamp(v, 0.0, 1.0) * f32(last);
  let i0 = min(u32(floor(f)), last);
  let i1 = min(i0 + 1u, last);
  return mix(textureLoad(lut, i0, 0).r, textureLoad(lut, i1, 0).r, f - floor(f));
}

// The user's curve with headroom `h`: past 1, on an HDR screen, it continues from its last value at slope 1.
fn user_curve(lut: texture_1d<f32>, v: f32, h: f32) -> f32 {
  if (v > 1.0 && h > 1.0) { return textureLoad(lut, textureDimensions(lut) - 1u, 0).r + (v - 1.0); }
  return lut_sample(lut, v);
}

fn logistic(x: f32, k: f32, p: f32) -> f32 {
  return 1.0 / (1.0 + exp(-k * (x - p)));
}

/// Middle grey, sRGB-encoded: where a mask layer's Contrast pivots (`develop/masks.wgsl`).
const GREY_ENC = 0.4613561295;
/// How far Blacks and Whites at ±100 move a developed file's black and white points, in encoded units.
const BLACKS_RANGE = 0.1;
const WHITES_RANGE = 0.2;

// Module 4, for a developed file (JPEG, HEIC, PNG, TIFF): its luminance is already display-linear — the camera
// or app that wrote it chose the tone curve — so nothing here re-renders it, and at default settings every
// step is the identity. Worked on sRGB-encoded luminance, the space the file's own tones were chosen in; RGB
// is scaled by the luminance ratio, as for a RAW, so hue is kept. This returns the encoded value the user's
// curve then takes; `tone_apply` finishes.
fn tone_display_curve_in(c: vec3f, tone: vec4f, h: f32) -> f32 {
  let y = max(dot(c, LUMA_2020), 0.0);
  // Not `srgb_encode1`, which clamps at white: exposure can take values past it, and the shoulder below is
  // what brings them back.
  var e = select(12.92 * y, 1.055 * pow(y, 1.0 / 2.4) - 0.055, y > 0.0031308);
  // Shoulder: raising exposure rolls highlights off instead of clipping them flat. The knee sits at white
  // (no shoulder) until exposure is positive; nothing brighter than white exists in the file to recover.
  // On an HDR screen the shoulder rolls off toward its brightest instead, from white if not lower.
  let knee = tone.w;
  let top = tone_top(h);
  if (e > knee && h > 1.0) {
    e = select(top, knee + (top - knee) * (1.0 - exp((knee - e) / (top - knee))), knee < top);
  } else if (e > knee) {
    e = select(1.0, knee + (1.0 - knee) * (1.0 - exp((knee - e) / (1.0 - knee))), knee < 1.0);
  }
  // Blacks and Whites, as levels: positive lifts the black point or clips toward white, negative crushes
  // blacks or dims white. Neither reaches past what the file holds.
  let in_lo = max(-tone.x, 0.0) * BLACKS_RANGE;
  let out_lo = max(tone.x, 0.0) * BLACKS_RANGE;
  let in_hi = 1.0 - max(tone.y, 0.0) * WHITES_RANGE;
  let out_hi = 1.0 + min(tone.y, 0.0) * WHITES_RANGE;
  // Past SDR white on an HDR screen: what the file holds above it, at its own slope, up to the screen's brightest.
  if (h > 1.0) {
    let x = (e - in_lo) / (in_hi - in_lo);
    if (x > 1.0) { return min(out_hi + (x - 1.0) * (in_hi - in_lo), top); }
  }
  e = out_lo + (out_hi - out_lo) * clamp((e - in_lo) / (in_hi - in_lo), 0.0, 1.0);
  return e;
}

/// The display's headroom above middle grey, in stops: sRGB's white is 1.0 and grey 0.18, so `log2(1/0.18)`.
/// Everything between grey and `whiteEv` has to fit in it, so a shape can only choose where the compression
/// is spent. Mirrors `tonality_color::tone::HEADROOM_STOPS`.
const HEADROOM_STOPS = 2.47393118833241;

/// The candidate curve above middle grey, in stops: a straight segment in log-log — the identity in linear
/// light, so a stop of scene light is a stop of picture — meeting a shoulder `1 − (1 − t)ⁿ` that reaches
/// the display's brightest, `room` stops over grey, at `white_ev` with no slope left over. Requiring them to meet
/// without a kink fixes the knee at `(nH − W)/(n − 1)`, so the order is the whole choice. Mirrors
/// `tonality_color::tone::straight_stops_to`.
fn straight_stops(u: f32, white_ev: f32, order: f32, room: f32) -> f32 {
  let w = max(white_ev, 1e-6);
  if (w <= room) { return u; }
  let n = max(order, 1.000001);
  let k = clamp((n * room - w) / (n - 1.0), 0.0, room);
  if (u <= k) { return u; }
  if (u >= w) { return room; }
  let t = (u - k) / (w - k);
  return k + (room - k) * (1.0 - pow(1.0 - t, n));
}

/// The shoulder's order: 3 holds the straight segment to +1.5 EV at the default white point and pays for it
/// above +2.5. Mirrors `tonality_color::params::SHOULDER_ORDER`.
const SHOULDER_ORDER = 3.0;

// The base curve for a RAW: the encoded value it gives light `u` stops from middle grey.
// With headroom `h` the shoulder reaches it, and the white point moves up by as many stops.
fn tone_curve_stops(u: f32, tone: vec4f, h: f32) -> f32 {
  // SDR on a path of its own, its constants as literals, so the compiler folds them as it always has: at headroom
  // 1 the result is the SDR one to the bit, not merely to the last place.
  if (u >= 0.0 && h > 1.0) {
    let more = log2(h);
    return tone_encode(0.18 * exp2(straight_stops(u, tone.y + more, SHOULDER_ORDER, HEADROOM_STOPS + more)), h);
  }
  if (u >= 0.0) { return srgb_encode1(0.18 * exp2(straight_stops(u, tone.y, SHOULDER_ORDER, HEADROOM_STOPS))); }
  let x = clamp((u - tone.x) / (tone.y - tone.x), 0.0, 1.0);
  let s0 = logistic(0.0, tone.z, tone.w);
  let s1 = logistic(1.0, tone.z, tone.w);
  return (logistic(x, tone.z, tone.w) - s0) / (s1 - s0);
}

// Module 4 for a RAW, up to the user's curve: the encoded value the base curve gives this luminance.
fn tone_map_curve_in(c: vec3f, tone: vec4f, h: f32) -> f32 {
  let y = dot(c, LUMA_2020);
  if (y <= 1e-10) { return 0.0; }
  return tone_curve_stops(log2(y / 0.18), tone, h);
}

// Scale `c` to the luminance the curves settled on, `e` display-encoded.
fn tone_apply(c: vec3f, e: f32, developed: bool, h: f32) -> vec3f {
  let y_out = tone_decode(e, h);
  let y = dot(c, LUMA_2020);
  if (y <= 1e-10) {
    // Black has no hue to keep, and a ratio can't lift it: a developed file's Blacks + raises it to a neutral grey.
    return select(vec3f(0.0), vec3f(y_out), developed);
  }
  return c * (y_out / y);
}

// Module 4 per channel (`Tone::per_channel`): the encoded value the base curve gives each of R, G and B on its own,
// as `tone_map_curve_in` gives it the luminance. A channel at zero has no log: it is held four stops under the
// black point, where the curve is flat anyway.
fn tone_channels_in(c: vec3f, tone: vec4f, h: f32) -> vec3f {
  let lowest = 0.18 * exp2(tone.x - 4.0);
  let x = log2(max(c, vec3f(lowest)) / 0.18);
  return vec3f(tone_curve_stops(x.r, tone, h), tone_curve_stops(x.g, tone, h), tone_curve_stops(x.b, tone, h));
}

// The hue held through a per-channel curve: `o` is each channel of `c` through the same rising curve, so their
// order is kept; the largest and smallest stay as the curve put them and the middle one is placed between them
// where it was between `c`'s. The method the DNG specification gives for its RGB tone curve (Adobe, DNG 1.4,
// "ProfileToneCurve"), written from that description.
fn hue_hold(c: vec3f, o: vec3f) -> vec3f {
  let hi = max(c.r, max(c.g, c.b));
  let lo = min(c.r, min(c.g, c.b));
  if (hi - lo < 1e-7) { return o; }
  let ohi = max(o.r, max(o.g, o.b));
  let olo = min(o.r, min(o.g, o.b));
  return vec3f(olo) + (ohi - olo) * (c - vec3f(lo)) / (hi - lo);
}

// Bright colours toward white (`Tone::to_white`): colourfulness M falling as lightness J nears white, at constant J
// and hue, by `amount` — the path to white in CAM16's J, M, h, chosen over OKLab by the owner in a blind A/B
// (docs/research/rendering-pipeline.md). `tonality_color::jmh::to_white` is the reference.
fn tone_to_white(c: vec3f, amount: f32) -> vec3f {
  if (amount <= 0.0) { return c; }
  let jmh = rec2020_to_jmh(c);
  let up = smoothstep(JMH_TO_WHITE_FROM, JMH_TO_WHITE_TO, jmh.x / 100.0);
  if (up <= 0.0) { return c; }
  return jmh_to_rec2020(vec3f(jmh.x, jmh.y * (1.0 - amount * up), jmh.z));
}

fn tone_display(c: vec3f, tone: vec4f, lut: texture_1d<f32>, h: f32) -> vec3f {
  return tone_apply(c, user_curve(lut, tone_display_curve_in(c, tone, h), h), true, h);
}

fn tone_map(c: vec3f, tone: vec4f, lut: texture_1d<f32>, h: f32) -> vec3f {
  return tone_apply(c, user_curve(lut, tone_map_curve_in(c, tone, h), h), false, h);
}
