// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp ("rb@g") @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_common.wgsl
// The last step of RCD's fill: red and blue at green pixels, and so the pixel's colour. It reads its
// neighbourhood through functions the including file defines, as rcd_g_at_rb.wgsl does, and the pixel at hand
// from the including file's `ipos`:
//   fn vh(x: i32, y: i32) -> f32       rcd_conv's vertical/horizontal discriminator
//   fn sg(x: i32, y: i32) -> f32       white-balanced green at every pixel (the first step)
//   fn rb(c: i32, x: i32, y: i32) -> f32   white-balanced red (c = 0) or blue (c = 2) at red and blue pixels, 0 at
//                                          green ones (the second step, beside each pixel's own sample)

// The white-balanced colour of the pixel at `ipos`.
fn rcd_rgb() -> vec3f {
  if (rgGB(ipos) != 1) {
    return vec3f(rb(0, 0, 0), sg(0, 0), rb(2, 0, 0));
  }
  let eps = 1e-5;
  let vhc = vh(0, 0);
  let vhn = 0.25 * (vh(-1, -1) + vh(1, -1) + vh(-1, 1) + vh(1, 1));
  let vh_discr = discriminator(vhc, vhn);
  let N1 = eps + abs(sg(0, 0) - sg(0, -2));
  let S1 = eps + abs(sg(0, 0) - sg(0, 2));
  let W1 = eps + abs(sg(0, 0) - sg(-2, 0));
  let E1 = eps + abs(sg(0, 0) - sg(2, 0));
  // An array, not a vec2f: `out[k] = …` on a vector is a store to one of its components by a computed index, which
  // a desktop Vulkan driver compiles to a store to the other component in rcd_tile.wgsl's kernels: red and blue
  // swapped at every green pixel. Valid WGSL either way; this way every driver gets it right.
  var out: array<f32, 2>;
  for (var k = 0; k < 2; k++) {
    let c = select(2, 0, k == 0);
    let SNabs = abs(rb(c, 0, -1) - rb(c, 0, 1));
    let EWabs = abs(rb(c, -1, 0) - rb(c, 1, 0));
    let N_grad = N1 + SNabs + abs(rb(c, 0, -1) - rb(c, 0, -3));
    let S_grad = S1 + SNabs + abs(rb(c, 0, 1) - rb(c, 0, 3));
    let W_grad = W1 + EWabs + abs(rb(c, -1, 0) - rb(c, -3, 0));
    let E_grad = E1 + EWabs + abs(rb(c, 1, 0) - rb(c, 3, 0));
    let N_est = rb(c, 0, -1) - sg(0, -1);
    let S_est = rb(c, 0, 1) - sg(0, 1);
    let W_est = rb(c, -1, 0) - sg(-1, 0);
    let E_est = rb(c, 1, 0) - sg(1, 0);
    let v_est = (N_grad * S_est + S_grad * N_est) / (N_grad + S_grad);
    let h_est = (E_grad * W_est + W_grad * E_est) / (E_grad + W_grad);
    out[k] = clamp(sg(0, 0) + mix(v_est, h_est, vh_discr), 0.0, 65535.0);
  }
  return vec3f(out[0], sg(0, 0), out[1]);
}
