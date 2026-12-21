// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The half-size develop (tonality-nle's docs/research/OPEN-GATE.md, "Half size, no demosaic"): one pixel of the picture for each
// 2 × 2 block of a Bayer mosaic. A block holds a red, a blue and two greens of its own, so no colour is
// interpolated across the picture and RCD, half of the full develop's time, does not run. 4224 × 3024 gives
// 2112 × 1512.
//
// A block's two greens lie either side of its middle, and their mean is there. Its red and its blue are each a
// quarter of a picture's pixel from the middle, on opposite sides: taken where they lie, every edge gets a red
// fringe on one side and a blue one on the other. With `aligned`, each is brought to the middle from the four
// nearest of its colour, weighted 9, 3, 3 and 1 over 16: the bilinear weights a quarter of the way, as chroma is
// re-sited between two 4:2:0 conventions. It is a fixed filter of four samples, not a demosaic: nothing is chosen
// by the picture's content.
//
// The including file says what a block holds. For block `b` of a BGGR mosaic (blue at the block's (0, 0), red at
// its (1, 1)), clamped by it to the frame, and normalised (0 at black, 1 at the sensor's white):
//   fn half_red(b: vec2i) -> f32
//   fn half_blue(b: vec2i) -> f32
//   fn half_green(b: vec2i) -> f32   the mean of its two greens

fn half_rgb(b: vec2i, aligned: bool) -> vec3f {
  var red = half_red(b);
  var blue = half_blue(b);
  if (aligned) {
    // Red lies below and right of the middle: the reds of the blocks to the left and above bring it back. Blue lies
    // above and left of it: the blues to the right and below do.
    red = (9.0 * red + 3.0 * (half_red(b - vec2i(1, 0)) + half_red(b - vec2i(0, 1))) + half_red(b - vec2i(1, 1))) / 16.0;
    blue = (9.0 * blue + 3.0 * (half_blue(b + vec2i(1, 0)) + half_blue(b + vec2i(0, 1))) + half_blue(b + vec2i(1, 1))) / 16.0;
  }
  return vec3f(red, half_green(b), blue);
}
