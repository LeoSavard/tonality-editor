// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp ("rb@br") @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_common.wgsl
// The second step of RCD's fill: blue at red pixels and red at blue ones. It reads its neighbourhood through
// functions the including file defines, as rcd_g_at_rb.wgsl does:
//   fn pq(x: i32, y: i32) -> f32         rcd_conv's diagonal discriminator, at red and blue pixels
//   fn sg(x: i32, y: i32) -> f32         white-balanced green at every pixel (the first step)
//   fn opposite(x: i32, y: i32) -> f32   the white-balanced samples of the colour the pixel at hand lacks: blue
//                                        around a red pixel, red around a blue one, 0 at the other pixels

// The colour a red or blue pixel lacks, white-balanced, from the diagonal discriminator.
fn rcd_other() -> f32 {
  let eps = 1e-5;
  let pqc = pq(0, 0);
  let pqn = 0.25 * (pq(-1, -1) + pq(1, -1) + pq(-1, 1) + pq(1, 1));
  let pq_discr = discriminator(pqc, pqn);
  let NW_grad = eps + abs(opposite(-1, -1) - opposite(1, 1)) + abs(opposite(-1, -1) - opposite(-3, -3)) + abs(sg(0, 0) - sg(-2, -2));
  let NE_grad = eps + abs(opposite(1, -1) - opposite(-1, 1)) + abs(opposite(1, -1) - opposite(3, -3)) + abs(sg(0, 0) - sg(2, -2));
  let SW_grad = eps + abs(opposite(1, -1) - opposite(-1, 1)) + abs(opposite(-1, 1) - opposite(-3, 3)) + abs(sg(0, 0) - sg(-2, 2));
  let SE_grad = eps + abs(opposite(-1, -1) - opposite(1, 1)) + abs(opposite(1, 1) - opposite(3, 3)) + abs(sg(0, 0) - sg(2, 2));
  let NW_est = opposite(-1, -1) - sg(-1, -1);
  let NE_est = opposite(1, -1) - sg(1, -1);
  let SW_est = opposite(-1, 1) - sg(-1, 1);
  let SE_est = opposite(1, 1) - sg(1, 1);
  let p_est = (NW_grad * SE_est + SE_grad * NW_est) / (NW_grad + SE_grad);
  let q_est = (NE_grad * SW_est + SW_grad * NE_est) / (NE_grad + SW_grad);
  return clamp(sg(0, 0) + mix(p_est, q_est, pq_discr), 0.0, 65535.0);
}
