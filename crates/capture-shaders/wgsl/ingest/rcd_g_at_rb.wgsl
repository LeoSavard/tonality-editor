// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp ("g@rb") @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_common.wgsl
// The first step of RCD's fill: green at every pixel. It reads its neighbourhood through functions the including
// file defines, relative to the pixel at hand and clamped to the frame as `clamp_px` clamps, so that one pass
// (rcd_green.wgsl) and one workgroup tile (rcd_tile.wgsl) run the same arithmetic:
//   fn cfa(x: i32, y: i32) -> f32   the mosaic, after highlight reconstruction
//   fn vh(x: i32, y: i32) -> f32    rcd_conv's vertical/horizontal discriminator
//   fn lp(x: i32, y: i32) -> f32    rcd_conv's low-pass green, at red and blue pixels

// White-balanced green at a pixel of colour `c` (`rgGB`): its own sample at a green pixel; at red and blue ones,
// the vertical and horizontal estimates blended by the discriminator.
fn rcd_green(c: i32, wb_g: f32) -> f32 {
  if (c == 1) {
    return cfa(0, 0) * wb_g;
  }
  let eps = 1e-5;
  let vhc = vh(0, 0);
  let vhn = 0.25 * (vh(-1, -1) + vh(1, -1) + vh(-1, 1) + vh(1, 1));
  let vh_discr = discriminator(vhc, vhn);

  let N_grad = eps + abs(cfa(0, -1) - cfa(0, 1)) + abs(cfa(0, 0) - cfa(0, -2)) + abs(cfa(0, -1) - cfa(0, -3)) + abs(cfa(0, -2) - cfa(0, -4));
  let S_grad = eps + abs(cfa(0, -1) - cfa(0, 1)) + abs(cfa(0, 0) - cfa(0, 2)) + abs(cfa(0, 1) - cfa(0, 3)) + abs(cfa(0, 2) - cfa(0, 4));
  let W_grad = eps + abs(cfa(-1, 0) - cfa(1, 0)) + abs(cfa(0, 0) - cfa(-2, 0)) + abs(cfa(-1, 0) - cfa(-3, 0)) + abs(cfa(-2, 0) - cfa(-4, 0));
  let E_grad = eps + abs(cfa(-1, 0) - cfa(1, 0)) + abs(cfa(0, 0) - cfa(2, 0)) + abs(cfa(1, 0) - cfa(3, 0)) + abs(cfa(2, 0) - cfa(4, 0));

  let N_est = cfa(0, -1) * 2.0 * lp(0, 0) / (eps + lp(0, 0) + lp(0, -2));
  let S_est = cfa(0, 1) * 2.0 * lp(0, 0) / (eps + lp(0, 0) + lp(0, 2));
  let W_est = cfa(-1, 0) * 2.0 * lp(0, 0) / (eps + lp(0, 0) + lp(-2, 0));
  let E_est = cfa(1, 0) * 2.0 * lp(0, 0) / (eps + lp(0, 0) + lp(2, 0));

  let v_est = clamp((S_grad * N_est + N_grad * S_est) / (N_grad + S_grad), 0.0, 65534.0);
  let h_est = clamp((W_grad * E_est + E_grad * W_est) / (E_grad + W_grad), 0.0, 65534.0);
  return mix(v_est, h_est, vh_discr) * wb_g;
}
