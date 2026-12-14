// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The iPhone's 'btp2' Bayer frames (`kCVPixelFormatType_96VersatileBayerPacked12`), as measured on the owner's
// iPhone and confirmed against Apple's ProRes RAW encoder (tonality-nle's docs/research/OPEN-GATE.md, "The frames:
// format"): 12-bit sensels, two in three bytes — the first's bits 11–4, the second's bits 11–4, then their bits
// 3–0, the first's in the low half — so a group of eight sensels in three little-endian 32-bit words.

fn btp2_byte(w: vec3u, i: u32) -> u32 {
  return (w[i / 4u] >> (8u * (i % 4u))) & 0xffu;
}

// Sensel `k` (0 to 7) of the group held in `w`.
fn btp2_sensel(w: vec3u, k: u32) -> u32 {
  let pair = 3u * (k / 2u);
  let low = btp2_byte(w, pair + 2u);
  if ((k & 1u) == 0u) {
    return (btp2_byte(w, pair) << 4u) | (low & 0xfu);
  }
  return (btp2_byte(w, pair + 1u) << 4u) | (low >> 4u);
}
