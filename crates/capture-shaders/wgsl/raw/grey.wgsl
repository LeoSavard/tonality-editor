// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: raw/half.wgsl
// The grey map and the combined picture (tonality-nle's docs/research/OPEN-GATE.md, "A grey map at full size"). Every sensel is
// read as grey: its value times its colour's correction, so that a grey subject reads the same through red, green
// and blue. Each pixel of the map is then one measurement, at the sensor's full size, with nothing interpolated.
// The frames arrive white-balanced, so the corrections are close to 1; they are estimated from the subject, from
// the blocks that look grey (`grey_counts`), and kept beside the take. Where the subject has colour, the map shows
// the mosaic's 2 × 2 pattern: the colour shows where.
//
// The combined picture gives the map the half size's colour (raw/half.wgsl): each sensel's grey, times the ratio of
// the half size's camera RGB to its grey where the sensel lies, from the four nearest blocks (weighted 9, 3, 3 and
// 1 over 16). Where the subject is grey, the ratio is 1 and the picture is the map; detail is the map's, colour the
// half size's, as video keeps brightness finer than colour. With local corrections (`grey_pixels`), a patch of
// colour reads as grey too.
//
// The including file says what a block holds, as for raw/half.wgsl (half_red, half_green, half_blue), and:
//   fn block_sensels(b: vec2i) -> vec4f   block `b`'s four sensels, normalised as those, in the order they lie in
//                                         a BGGR block: blue, the even row's green, the odd row's green, red
// A sensel at (x, y) is number x % 2 + 2 * (y % 2) of its block. `gains` are the corrections, in the same order.

// Block `b`'s four sensels, each times its colour's correction.
fn grey_block(b: vec2i, gains: vec4f) -> vec4f {
  return block_sensels(b) * gains;
}

// Whether a block's sensels (uncorrected) count towards the corrections: none clipped or near black (all within
// `low` and `high`), and red and blue within `ratio` of the greens' mean either way, as a grey subject's are.
fn grey_counts(s: vec4f, low: f32, high: f32, ratio: f32) -> bool {
  if (any(s < vec4f(low)) || any(s > vec4f(high))) { return false; }
  let g = 0.5 * (s.y + s.z);
  let rb = vec2f(s.w, s.x) / g;
  return all(rb >= vec2f(1.0 / ratio)) && all(rb <= vec2f(ratio));
}

// Block `b`'s colour at the half size: its camera RGB and its grey, the mean of its corrected sensels (`rgb`); and
// its corrected sensels' colours, each brought to the block's middle as raw/half.wgsl brings red and blue, in the
// order of `block_sensels` (`sites`).
struct GreyColour {
  rgb: vec4f,
  sites: vec4f,
}

fn grey_colour(b: vec2i, gains: vec4f, aligned: bool) -> GreyColour {
  let g = grey_block(b, gains);
  let rgb = half_rgb(b, aligned);
  let green = 0.5 * (g.y + g.z);
  return GreyColour(vec4f(rgb, 0.25 * (g.x + g.y + g.z + g.w)), vec4f(rgb.b * gains.x, green, green, rgb.r * gains.w));
}

// Block `b`'s four pixels, in its sensels' order: each one's grey (`w`), and its camera RGB (`xyz`) for a picture.
//
// The grey is the sensel times its colour's correction; with `local`, also times the ratio of the half size's grey
// where it lies to its own colour's there (both from the four nearest blocks, weighted 9, 3, 3 and 1 over 16, as
// raw/half.wgsl brings red and blue to a block's middle): a patch of colour then reads as grey, without the mosaic's
// pattern, as a grey one does with the corrections alone. The ratio is the half size's, smooth: the detail is still
// the sensel's own.
//
// With `colour`, the RGB is the grey times the colour where it lies, the ratio of the half size's RGB to its grey;
// else the grey alone. `floor` is added to both sides of each ratio, so that in the noise near black it holds still.
fn grey_pixels(b: vec2i, gains: vec4f, aligned: bool, colour: bool, local: bool, floor: f32) -> array<vec4f, 4> {
  let g = grey_block(b, gains);
  var out: array<vec4f, 4>;
  if (!colour && !local) {
    for (var k = 0; k < 4; k++) { out[k] = vec4f(vec3f(g[k]), g[k]); }
    return out;
  }
  // The colours of the block and its eight neighbours, row by row: the block itself is number 4.
  var c: array<GreyColour, 9>;
  for (var j = 0; j < 9; j++) {
    c[j] = grey_colour(b + vec2i(j % 3 - 1, j / 3 - 1), gains, aligned);
  }
  for (var k = 0; k < 4; k++) {
    // A sensel in the block's left column lies a quarter of a block left of its middle: the block to the left is
    // the nearer neighbour. Likewise up and down.
    let dx = select(1, -1, k % 2 == 0);
    let dy = select(3, -3, k / 2 == 0);
    let rgb = (9.0 * c[4].rgb + 3.0 * (c[4 + dx].rgb + c[4 + dy].rgb) + c[4 + dx + dy].rgb) / 16.0;
    var grey = g[k];
    if (local) {
      let sites = (9.0 * c[4].sites + 3.0 * (c[4 + dx].sites + c[4 + dy].sites) + c[4 + dx + dy].sites) / 16.0;
      grey = (grey + floor) * (rgb.w + floor) / (sites[k] + floor) - floor;
    }
    var picture = vec3f(grey);
    if (colour) {
      picture = (grey + floor) * (rgb.xyz + vec3f(floor)) / (rgb.w + floor) - vec3f(floor);
    }
    out[k] = vec4f(picture, grey);
  }
  return out;
}

// One invocation for each block of a 16 × 16 tile: the sums of the four sensels of the tile's blocks that count
// (`grey_counts`), and how many there are, for the corrections (the totals are only the first invocation's, `li`
// 0). Every invocation of the workgroup calls it, inside the frame or not.
var<workgroup> grey_tile_sums: array<vec4f, 256>;
var<workgroup> grey_tile_counts: array<f32, 256>;

fn grey_tile(s: vec4f, counts: bool, li: u32) -> vec4f {
  grey_tile_sums[li] = select(vec4f(0.0), s, counts);
  grey_tile_counts[li] = select(0.0, 1.0, counts);
  workgroupBarrier();
  for (var step = 128u; step > 0u; step = step >> 1u) {
    if (li < step) {
      grey_tile_sums[li] += grey_tile_sums[li + step];
      grey_tile_counts[li] += grey_tile_counts[li + step];
    }
    workgroupBarrier();
  }
  return grey_tile_sums[0];
}

fn grey_tile_count() -> f32 {
  return grey_tile_counts[0];
}
