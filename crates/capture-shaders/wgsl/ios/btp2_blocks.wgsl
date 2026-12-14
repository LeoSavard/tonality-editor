// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: raw/btp2.wgsl
// A 'btp2' frame as the camera gives it (BGGR: blue at a block's (0, 0), red at its (1, 1)), read a 2 × 2 block at a
// time, as raw/half.wgsl and raw/grey.wgsl read a mosaic: each sensel normalised, 0 at black and 1 at the sensor's
// white, a block outside the frame taken from its edge. The frames arrive white-balanced.
//
// The including entry binds the frame's rows as 32-bit words, `words` (as btp2_mosaic.wgsl), and says:
//   fn levels() -> vec2f   black and white on the sensels' scale (the camera's: 16 and 4095)
//   fn blocks() -> vec2u   the frame's size in blocks, half the sensor's

fn sample(x: u32, y: u32) -> f32 {
  let g = 3u * (x / 8u);
  let w = vec3u(
    textureLoad(words, vec2u(g, y), 0).r,
    textureLoad(words, vec2u(g + 1u, y), 0).r,
    textureLoad(words, vec2u(g + 2u, y), 0).r,
  );
  let l = levels();
  return max((f32(btp2_sensel(w, x % 8u)) - l.x) / (l.y - l.x), 0.0);
}

// The first sensel of block `b`, clamped to the frame.
fn first(b: vec2i) -> vec2u {
  return 2u * vec2u(clamp(b, vec2i(0), vec2i(blocks()) - vec2i(1)));
}
fn half_blue(b: vec2i) -> f32 {
  let p = first(b);
  return sample(p.x, p.y);
}
fn half_red(b: vec2i) -> f32 {
  let p = first(b);
  return sample(p.x + 1u, p.y + 1u);
}
fn half_green(b: vec2i) -> f32 {
  let p = first(b);
  return 0.5 * (sample(p.x + 1u, p.y) + sample(p.x, p.y + 1u));
}

// The block's four sensels in the order they lie: blue, the even row's green, the odd row's green, red.
fn block_sensels(b: vec2i) -> vec4f {
  let p = first(b);
  return vec4f(sample(p.x, p.y), sample(p.x + 1u, p.y), sample(p.x, p.y + 1u), sample(p.x + 1u, p.y + 1u));
}
