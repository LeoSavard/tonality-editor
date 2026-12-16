// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/ingest_params.wgsl
// What the ingest passes share. Their uniform, IngestParams, is generated from crates/engine/src/ingest.rs.

// Where pixel p's colour index sits in IngestParams::pattern (6 × 6 indices, row-major, packed four to a vec4u):
// read it as `P.pattern[k.x][k.y]` where the uniform is bound. Handing the array to a function by value
// instead makes a private copy that is indexed at run time, which spills: on Metal it made the normalisation pass
// seven times slower.
fn pattern_slot(p: vec2u) -> vec2u {
  let i = (p.y % 6u) * 6u + (p.x % 6u);
  return vec2u(i / 4u, i % 4u);
}

fn clamp_px(p: vec2i, size: vec2u) -> vec2i {
  return clamp(p, vec2i(0), vec2i(size) - vec2i(1));
}

// Highlight reconstruction never draws a value more than this many times the clip level, four stops past it,
// whatever the estimate's ratios say. Unbounded, a coarse estimate with a channel near zero multiplies into
// the thousands and overflows (D14 in docs/research/pipeline-review-2026-10.md). Measured against ground
// truth, the result doesn't move from 16 up and gets worse below 4 (`tonality-dev hilite-truth`).
const HILITE_HEADROOM = 16.0;

// How much a measured pixel says about what clipped beside it: what clips is the continuation of the brightest
// things measured, so a pixel near the clip level counts in full and one four stops under it for nothing. `m`
// is its largest channel over the clip level.
fn hilite_weight(m: f32) -> f32 {
  let x = clamp(m, 0.0, 1.0);
  let x2 = x * x;
  return x2 * x2;
}

// The surface and source light, (a, b), that best fit a·u + b to `t` over the channels weighted in `k`, with
// 0 ≤ a ≤ 1 and b ≥ 0. Everything is white-balanced, so the source's light is the same in every channel. One
// channel cannot tell surface from source, nor can two the estimate holds equal: there the surface is taken
// as far as it goes and the source makes up the rest, and the answer moves smoothly to that as the channels
// lose their difference.
fn hilite_solve(u: vec3f, t: vec3f, k: vec3f) -> vec2f {
  let kn = k / (k.r + k.g + k.b);
  let mu = dot(kn, u);
  let mt = dot(kn, t);
  let du = u - vec3f(mu);
  let dt = t - vec3f(mt);
  let e = 0.05 * mu;
  let a0 = min(mt / max(mu, 1e-9), 1.0);
  let a = clamp((dot(kn * du, dt) + e * e * a0) / (dot(kn * du, du) + e * e), 0.0, 1.0);
  let b = mt - a * mu;
  if (b < 0.0) { return vec2f(min(dot(kn * u, t) / max(dot(kn * u, u), 1e-9), 1.0), 0.0); }
  return vec2f(a, b);
}

// What a pixel's clipped samples held, from the estimate `u` — the colour of the brightest measured pixels
// around it, one value per channel — and what the pixel did record: `sum` and `n` are its measured (unclipped)
// samples per channel, added up and counted; `top` is the largest sample of each channel, clipped or not, a
// lower bound on the light that reached it. `wb` is the as-shot white balance, so 1/wb is the sensor's
// response to the light source's own colour.
//
// The pixel is taken to be the estimate's surface under no more light than it was measured in, plus light of
// the source's own colour: a·u + b/wb, 0 ≤ a ≤ 1, b ≥ 0 (the dichromatic reflection model, Shafer 1985 — what
// takes a surface past the brightest tone measured on it is the source's reflection in it or glare over it; a
// sky whitens toward the sun). The pixel's measured channels fix a and b. A clipped channel is a floor, not
// a value: what it recorded is the least it held. Where the fit leaves one below its floor, the furthest
// below joins the fit at the value it recorded — which is where the fit already stood when it had only just
// fallen short, so nothing steps there — and no channel is left below its floor. A pixel with nothing
// measured is the estimate with as much source light added as takes every channel to what it recorded: the
// light source's colour, where the estimate has none of its own.
fn hilite_fill(u: vec3f, sum: vec3f, n: vec3f, top: vec3f, wb: vec3f, clip: f32) -> vec3f {
  let uw = u * wb;
  let umax = max(uw.r, max(uw.g, uw.b));
  if (!(umax > 1e-6)) { return vec3f(0.0); }
  let got = n > vec3f(0.0);
  let v = sum / max(n, vec3f(1.0));
  var k = select(vec3f(0.0), vec3f(1.0), got);
  var t = select(top, v, got) * wb;
  var est = uw;
  if (any(got)) {
    let ab = hilite_solve(uw, t, k);
    est = ab.x * uw + vec3f(ab.y);
  }
  var short = select(t - est, vec3f(0.0), got);
  var c = 0u;
  if (short.g > short[c]) { c = 1u; }
  if (short.b > short[c]) { c = 2u; }
  if (any(got) && short[c] > 0.0) {
    // Component `c` set by a choice, not a store by a computed index (see rcd_rb_green.wgsl).
    k = select(k, vec3f(1.0), vec3u(0u, 1u, 2u) == vec3u(c));
    let ab = hilite_solve(uw, t, k);
    est = ab.x * uw + vec3f(ab.y);
  }
  if (any(got)) {
    est = max(est, t);
  } else {
    short = t - est;
    est += vec3f(max(max(short.r, max(short.g, short.b)), 0.0));
  }
  return min(est / wb, vec3f(HILITE_HEADROOM * clip));
}

// The white balance the fill reads, with a file that declares none taken as neutral.
fn hilite_wb(wb: vec3f) -> vec3f {
  if (!(dot(wb, wb) > 1e-3)) { return vec3f(1.0); }
  return wb;
}
