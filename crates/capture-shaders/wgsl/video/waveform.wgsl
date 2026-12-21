// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Waveforms: for each column of a picture, how many of its pixels sit at each signal level, in four channels (R′,
// G′, B′, then Y′). ios/preview.wgsl counts them into an array of `WAVE_BINS` counters, ios/waveform.wgsl draws
// them; the array is laid out channel by channel, then level by level (0 at the bottom), then column by column.

const WAVE_COLUMNS: u32 = 512u;
const WAVE_LEVELS: u32 = 256u;
const WAVE_BINS: u32 = 524288u; // 4 * WAVE_LEVELS * WAVE_COLUMNS
// On a scale of stops (ios/monitor.wgsl): this many stops under the sensor's clip at the bottom, the clip at the top.
const WAVE_STOPS: f32 = 12.0;

// A signal value's level: 0 to 1 over the levels, anything beyond clamped to the first or the last.
fn wave_level(v: f32) -> u32 {
  return u32(clamp(round(v * f32(WAVE_LEVELS - 1u)), 0.0, f32(WAVE_LEVELS - 1u)));
}

fn wave_bin(channel: u32, level: u32, column: u32) -> u32 {
  return (channel * WAVE_LEVELS + level) * WAVE_COLUMNS + column;
}
