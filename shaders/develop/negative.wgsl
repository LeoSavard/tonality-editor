// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Module 0 — a film negative (`tonality_color::params::Negative`): the scene's light from the film's density above
// its base, before anything else, so the stages after it treat it as any photo's light.

// `tonality_color::params::NEGATIVE_SCALE`: an inverted negative's grey to about 0.18.
const NEGATIVE_SCALE = 0.0018;

// `n`: the base's camera RGB and 1/γ; w 0 for a positive, which passes through untouched. The clip flag (alpha)
// means nothing on a negative's dense end, so it is cleared.
fn negative_invert(src: vec4f, n: vec4f) -> vec4f {
  if (n.w <= 0.0) { return src; }
  let t = max(src.rgb, n.rgb * 1e-6);
  return vec4f(max(pow(n.rgb / t, vec3f(n.w)) - 1.0, vec3f(0.0)) * NEGATIVE_SCALE, 0.0);
}
