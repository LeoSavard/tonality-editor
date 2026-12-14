// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: video/hlg.wgsl
// A 2 × 2 block of HLG BT.2020 Y′CbCr, 10 bits in the top ten of sixteen as the iPhone's biplanar buffers hold
// them, in any of their three chroma layouts. The entry says where the block's camera RGB comes from,
// `block_rgb(p)` for output pixel `p`, and where its samples go: `put_luma(p, code)`, `put_chroma(c, codes)` at the
// chroma plane's texel `c`.
//
// | `chroma` | Layout | Buffer | Chroma samples of the block |
// |---|---|---|---|
// | 0 | 4:2:0 | `x420` (P010) | one, the mean of four |
// | 1 | 4:2:2 | `x422` (P210) | one for each row, the mean of two |
// | 2 | 4:4:4 | `x444` (P410) | one for each pixel |

fn hlg_chroma_codes(c: vec2f) -> vec2u {
  return vec2u(narrow_10_chroma(c.x) << 6u, narrow_10_chroma(c.y) << 6u);
}

// The block whose first pixel is `2 * b`.
fn hlg_block(b: vec2u, to_output: mat3x3f, chroma: u32) {
  var c = vec2f(0.0);
  for (var k = 0u; k < 4u; k++) {
    let p = 2u * b + vec2u(k % 2u, k / 2u);
    let ycc = hlg_ycc(block_rgb(p), to_output);
    put_luma(p, narrow_10_luma(ycc.x) << 6u);
    if (chroma == 2u) {
      put_chroma(p, hlg_chroma_codes(ycc.yz));
    } else if (chroma == 1u) {
      c += 0.5 * ycc.yz;
      if (k % 2u == 1u) {
        put_chroma(vec2u(b.x, p.y), hlg_chroma_codes(c));
        c = vec2f(0.0);
      }
    } else {
      c += 0.25 * ycc.yz;
    }
  }
  if (chroma == 0u) {
    put_chroma(b, hlg_chroma_codes(c));
  }
}
