// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/common.wgsl
// Final bilinear resample to the exact proxy size (the input is at most 2× larger after box reduction), written
// out in plain arithmetic so that every GPU, and the phone's CPU, compute the same values. A hardware sampler
// weighs its four texels in fixed point of the vendor's choosing (Vulkan and Metal promise no more than 8 bits):
// the same proxy came out different on an NVIDIA and a software GPU in two values of five, mean ΔE2000 0.012 to
// 0.018, while the full-size pictures agreed (docs/PEER.md, S-71; docs/DESIGN.md, "Explicit bilinear in the proxy's
// resample"). `RgbaF32::resampled` (crates/engine/src/lib.rs) is this pass on the CPU, the same expression in the
// same order, and the phone's `Picture.resampled` is to be the same.
//
// The texel-centre convention is the sampler's, with ClampToEdge: output texel `id` is centred at (id + 0.5) / out
// of the picture, which is source position (id + 0.5) · in / out − 0.5 = ((2 id + 1) in − out) / (2 out). The
// texel at its floor and the next are blended by the fraction. The floor is found in integers (the proxy is never
// enlarged, so in ≥ out and the numerator is never negative), never from a float that could round across an
// integer differently from one GPU to the next; each fraction is one division of two small integers; and each
// blend is `a + (b − a) · t`, written out rather than a builtin, whose form differs between GLSL (`a · (1 − t) +
// b · t`) and Metal (this). This form is chosen because a GPU may fuse a multiply into the add that follows it
// (one rounding in place of two) and WGSL has no way to forbid it: here the difference of two neighbouring halves
// is exact and the one product is small beside `a` on a picture, so a fused multiply-add moves the result far
// more rarely than it would with two products each as large as the result. What remains is a last bit of single
// precision, which the half-float store absorbs but where a value sits on a half's edge: one value in some
// hundred thousand of a proxy, one half step.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let two_out = 2 * vec2i(P.out_size);
  let num = (2 * vec2i(id.xy) + 1) * vec2i(P.in_size) - vec2i(P.out_size);
  let base = num / two_out;
  let t = vec2f(num - base * two_out) / vec2f(two_out);
  let p0 = clamp_px(base, P.in_size);
  let p1 = clamp_px(base + vec2i(1), P.in_size);
  let c00 = textureLoad(src, vec2i(p0.x, p0.y), 0);
  let c10 = textureLoad(src, vec2i(p1.x, p0.y), 0);
  let c01 = textureLoad(src, vec2i(p0.x, p1.y), 0);
  let c11 = textureLoad(src, vec2i(p1.x, p1.y), 0);
  let top = c00 + (c10 - c00) * t.x;
  let bottom = c01 + (c11 - c01) * t.x;
  textureStore(dst, vec2i(id.xy), top + (bottom - top) * t.y);
}
