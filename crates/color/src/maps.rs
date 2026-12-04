// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The whole-frame maps' size. Texture, Clarity and Dehaze read maps made from the whole frame averaged down
//! by a whole number, so a tile and the browser's proxy read the same picture of it.

/// The long edge of a whole-frame map, at most.
pub const MAP_LONG: u32 = 1024;

/// How many of the frame's pixels a map texel averages in each direction, for a frame `frame` pixels across.
pub fn map_scale(frame: [u32; 2]) -> u32 {
    frame[0].max(frame[1]).div_ceil(MAP_LONG).max(1)
}

/// The maps' size for a frame `frame` pixels across.
pub fn map_size(frame: [u32; 2]) -> [u32; 2] {
    let k = map_scale(frame);
    frame.map(|v| v.div_ceil(k).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_the_frame_averaged_down_by_a_whole_number() {
        assert_eq!(map_scale([800, 600]), 1);
        assert_eq!(map_size([800, 600]), [800, 600]);
        assert_eq!(map_scale([6000, 4000]), 6);
        assert_eq!(map_size([6000, 4000]), [1000, 667]);
    }
}
