// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `ProfileGainTableMap` (DNG tag 52525): a grid of gain tables the camera made for one shot, applied in linear
//! light as the starting point for the rendering. Apple's ProRAW carries one: it is the local tone map Photos
//! applies, which lifts a backlit frame's shadows and holds its sky. Without it a ProRAW develops far darker than
//! the iPhone shows it (the owner's report, 2026-12-07: a backlit frame's median at 0.04 against Photos' 0.25).
//!
//! Written from the Digital Negative Specification 1.6.0.0 (December 2021), pages 69–71, and nothing else:
//!
//! - The tag holds MapPointsV and MapPointsH (LONG), MapSpacingV and MapSpacingH, MapOriginV and MapOriginH
//!   (DOUBLE), MapPointsN (LONG), MapInputWeights (5 FLOAT), then a FLOAT gain for each V, each H, each N, N
//!   fastest: 64 + 4·V·H·N bytes.
//! - Origin and spacing are relative: 1.0 is the height or width of the image being modified (its ActiveArea).
//!   Positions are pixel centres. Inside the map the tables are interpolated bilinearly; outside it the edge
//!   tables are replicated.
//! - The table input is `clamp((R, G, B, min, max) · weights, 0, 1)`, in RIMM (linear ProPhoto RGB, D50) after
//!   BaselineExposure; it times MapPointsN is the index, looked up with linear interpolation. The gain multiplies
//!   the camera RGB, and the result may exceed 1.
//!
//! The specification leaves the byte order of the tag's contents unsaid. Apple writes it in the file's own order,
//! which is big-endian there; a reader that finds the sizes don't add up in the file's order tries big-endian, as
//! the specification's opcode lists always are.

use tonality_color::mat::{self, M3};

#[derive(Clone, Debug, PartialEq)]
pub struct GainTableMap {
    /// Tables down and across.
    pub points: [usize; 2],
    /// Spacing and origin, vertical then horizontal, relative to the image's height and width.
    pub spacing: [f64; 2],
    pub origin: [f64; 2],
    /// Entries in each table.
    pub n: usize,
    pub weights: [f32; 5],
    /// `points[0] · points[1] · n` gains, N fastest, then across, then down.
    pub gains: Vec<f32>,
}

impl GainTableMap {
    /// The tag's bytes, read in the file's byte order (`little_endian`), or in big-endian where that doesn't
    /// describe a map of the tag's size. `None` for anything that isn't a usable map.
    pub fn parse(bytes: &[u8], little_endian: bool) -> Option<Self> {
        Self::parse_as(bytes, little_endian).or_else(|| {
            little_endian
                .then(|| Self::parse_as(bytes, false))
                .flatten()
        })
    }

    fn parse_as(b: &[u8], le: bool) -> Option<Self> {
        let u32_at = |o: usize| -> Option<u32> {
            let a: [u8; 4] = b.get(o..o + 4)?.try_into().ok()?;
            Some(if le {
                u32::from_le_bytes(a)
            } else {
                u32::from_be_bytes(a)
            })
        };
        let f64_at = |o: usize| -> Option<f64> {
            let a: [u8; 8] = b.get(o..o + 8)?.try_into().ok()?;
            Some(if le {
                f64::from_le_bytes(a)
            } else {
                f64::from_be_bytes(a)
            })
        };
        let f32_at = |o: usize| u32_at(o).map(f32::from_bits);
        let (v, h) = (u32_at(0)? as usize, u32_at(4)? as usize);
        let spacing = [f64_at(8)?, f64_at(16)?];
        let origin = [f64_at(24)?, f64_at(32)?];
        let n = u32_at(40)? as usize;
        let weights = [0, 1, 2, 3, 4].map(|k| f32_at(44 + 4 * k).unwrap_or(f32::NAN));
        // A table needs two entries to interpolate along; a grid needs one point. The bound keeps a damaged
        // count from asking for gigabytes before the size check below can refuse it.
        if v == 0 || h == 0 || n < 2 || v.saturating_mul(h).saturating_mul(n) > 1 << 26 {
            return None;
        }
        let count = v * h * n;
        if b.len() < 64 + 4 * count {
            return None;
        }
        let finite = |x: f64| x.is_finite();
        if !spacing.iter().all(|&s| finite(s) && s > 0.0)
            || !origin.iter().copied().all(finite)
            || !weights.iter().all(|w| w.is_finite())
        {
            return None;
        }
        let gains: Vec<f32> = (0..count)
            .map(|k| f32_at(64 + 4 * k).unwrap_or(0.0))
            .collect();
        // "The gain values must be non-negative."
        if !gains.iter().all(|g| g.is_finite() && *g >= 0.0) {
            return None;
        }
        Some(Self {
            points: [v, h],
            spacing,
            origin,
            n,
            weights,
            gains,
        })
    }

    /// Where a relative position falls along one axis of the grid: the table below it, and how far toward the
    /// next. Outside the map the edge table is used alone (the specification's replication).
    fn along(&self, axis: usize, pos: f64) -> (usize, usize, f32) {
        let last = self.points[axis] - 1;
        let g = ((pos - self.origin[axis]) / self.spacing[axis]).clamp(0.0, last as f64);
        let i = (g.floor() as usize).min(last);
        (i, (i + 1).min(last), (g - i as f64) as f32)
    }

    /// One table's gain at index `x` (input × N), linearly interpolated and held at the last entry.
    fn table(&self, row: usize, col: usize, x: f32) -> f32 {
        let base = (row * self.points[1] + col) * self.n;
        let last = self.n - 1;
        let x = x.clamp(0.0, last as f32);
        let i = (x as usize).min(last);
        let (a, b) = (self.gains[base + i], self.gains[base + (i + 1).min(last)]);
        a + (b - a) * (x - i as f32)
    }

    /// The gain at relative position (`u` across, `v` down: pixel centres over the image's width and height),
    /// for a colour already in RIMM after BaselineExposure.
    pub fn gain(&self, u: f64, v: f64, rimm: [f32; 3]) -> f32 {
        self.gain_at(self.along(0, v), self.along(1, u), rimm)
    }

    fn gain_at(
        &self,
        (r0, r1, fy): (usize, usize, f32),
        (c0, c1, fx): (usize, usize, f32),
        [r, g, b]: [f32; 3],
    ) -> f32 {
        let w = self.weights;
        let input =
            (w[0] * r + w[1] * g + w[2] * b + w[3] * r.min(g).min(b) + w[4] * r.max(g).max(b))
                .clamp(0.0, 1.0);
        let x = input * self.n as f32;
        let top = self.table(r0, c0, x) * (1.0 - fx) + self.table(r0, c1, x) * fx;
        let bottom = self.table(r1, c0, x) * (1.0 - fx) + self.table(r1, c1, x) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// A map ready for one image: what carries its camera RGB into the space the gains are looked up in, and the
/// area its relative positions measure.
pub struct Applier {
    map: GainTableMap,
    /// Camera RGB (normalized to white = 1) → RIMM, BaselineExposure included.
    to_rimm: [[f32; 3]; 3],
    /// The image being modified, in the stored image's pixels: left, top, width, height (its ActiveArea).
    area: [f64; 4],
}

impl Applier {
    /// `camera_to_xyz_d50`: the camera's matrix under the shot's white (`CameraColor::camera_to_xyz_d50`).
    /// `baseline_ev`: BaselineExposure (and BaselineExposureOffset), in stops. `area`: the ActiveArea as left,
    /// top, width, height.
    pub fn new(
        map: GainTableMap,
        camera_to_xyz_d50: &M3,
        baseline_ev: f64,
        area: [f64; 4],
    ) -> Self {
        let xyz_to_rimm = mat::inverse(&mat::rgb_to_xyz(
            tonality_color::dcp::PROPHOTO_PRIMARIES,
            tonality_color::dcp::D50,
        ));
        let m = mat::mul(&xyz_to_rimm, camera_to_xyz_d50);
        let scale = 2f64.powf(baseline_ev);
        Self {
            map,
            to_rimm: m.map(|row| row.map(|v| (v * scale) as f32)),
            area,
        }
    }

    /// Multiplies `rgb` (camera RGB, white = 1) at the stored image's pixel (`x`, `y`) by its gain.
    pub fn apply(&self, x: usize, y: usize, rgb: &mut [f32; 3]) {
        let [left, top, w, h] = self.area;
        let u = (x as f64 + 0.5 - left) / w;
        let v = (y as f64 + 0.5 - top) / h;
        let m = &self.to_rimm;
        let c = *rgb;
        let rimm = [0, 1, 2].map(|r| m[r][0] * c[0] + m[r][1] * c[1] + m[r][2] * c[2]);
        let gain = self.map.gain(u, v, rimm);
        rgb.iter_mut().for_each(|c| *c *= gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag's bytes, big- or little-endian.
    fn tag(
        le: bool,
        points: [u32; 2],
        spacing: [f64; 2],
        origin: [f64; 2],
        n: u32,
        weights: [f32; 5],
        gains: &[f32],
    ) -> Vec<u8> {
        let mut b = Vec::new();
        let u =
            |b: &mut Vec<u8>, v: u32| b.extend(if le { v.to_le_bytes() } else { v.to_be_bytes() });
        let d =
            |b: &mut Vec<u8>, v: f64| b.extend(if le { v.to_le_bytes() } else { v.to_be_bytes() });
        u(&mut b, points[0]);
        u(&mut b, points[1]);
        d(&mut b, spacing[0]);
        d(&mut b, spacing[1]);
        d(&mut b, origin[0]);
        d(&mut b, origin[1]);
        u(&mut b, n);
        for w in weights.iter().chain(gains) {
            u(&mut b, w.to_bits());
        }
        b
    }

    /// The specification's own example of a size: 6 × 8 tables of 256 entries is 49,216 bytes.
    #[test]
    fn reads_the_layout_the_specification_gives() {
        let gains: Vec<f32> = (0..6 * 8 * 256).map(|k| k as f32).collect();
        let w = [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0, 0.0];
        let b = tag(false, [6, 8], [0.2, 1.0 / 7.0], [0.0, 0.0], 256, w, &gains);
        assert_eq!(b.len(), 49_216);
        let m = GainTableMap::parse(&b, false).expect("parses");
        assert_eq!((m.points, m.n, m.weights), ([6, 8], 256, w));
        assert_eq!(
            m.gains[(2 * 8 + 3) * 256 + 7],
            ((2 * 8 + 3) * 256 + 7) as f32
        );
        // Big-endian contents in a little-endian file are still read; little-endian ones read as such.
        assert_eq!(GainTableMap::parse(&b, true), Some(m.clone()));
        let le = tag(true, [6, 8], [0.2, 1.0 / 7.0], [0.0, 0.0], 256, w, &gains);
        assert_eq!(GainTableMap::parse(&le, true), Some(m));
        // Short, empty, negative: refused.
        assert_eq!(GainTableMap::parse(&b[..b.len() - 4], false), None);
        let mut negative = gains.clone();
        negative[5] = -1.0;
        let bad = tag(false, [6, 8], [0.2, 0.1], [0.0, 0.0], 256, w, &negative);
        assert_eq!(GainTableMap::parse(&bad, false), None);
        assert_eq!(GainTableMap::parse(&[], false), None);
    }

    /// One table, a ramp: the index is the input times N, interpolated, and held at the last entry.
    #[test]
    fn looks_a_gain_up_by_the_weighted_input() {
        // Entry k holds k: the gain *is* the index, so the input reads straight back.
        let gains: Vec<f32> = (0..5).map(|k| k as f32).collect();
        let grey = [0.25, 0.25, 0.25];
        let m = GainTableMap::parse(
            &tag(
                false,
                [1, 1],
                [1.0, 1.0],
                [0.0, 0.0],
                5,
                [1.0, 0.0, 0.0, 0.0, 0.0],
                &gains,
            ),
            false,
        )
        .unwrap();
        assert_eq!(m.gain(0.5, 0.5, grey), 0.25 * 5.0);
        assert_eq!(
            m.gain(0.5, 0.5, [0.3, 0.9, 0.0]),
            0.3 * 5.0,
            "red alone weighs"
        );
        assert_eq!(
            m.gain(0.5, 0.5, [2.0, 0.0, 0.0]),
            4.0,
            "input held at 1, index at the last entry"
        );
        assert_eq!(m.gain(0.5, 0.5, [-1.0, 0.0, 0.0]), 0.0, "input held at 0");
        // min and max weigh as the specification lists them: (R, G, B, min, max).
        let by_max = GainTableMap::parse(
            &tag(
                false,
                [1, 1],
                [1.0, 1.0],
                [0.0, 0.0],
                5,
                [0.0, 0.0, 0.0, 0.0, 1.0],
                &gains,
            ),
            false,
        )
        .unwrap();
        assert_eq!(by_max.gain(0.5, 0.5, [0.1, 0.6, 0.2]), 0.6 * 5.0);
        let by_min = GainTableMap {
            weights: [0.0, 0.0, 0.0, 1.0, 0.0],
            ..by_max
        };
        assert_eq!(by_min.gain(0.5, 0.5, [0.1, 0.6, 0.2]), 0.1 * 5.0);
    }

    /// Four constant tables at the corners of a 2 × 2 grid set a quarter in from each edge: bilinear between
    /// them, and the edge tables replicated outside.
    #[test]
    fn interpolates_between_tables_and_holds_the_edges() {
        // Rows: top (1, 2), bottom (3, 4); each table constant.
        let gains: Vec<f32> = [1.0, 2.0, 3.0, 4.0].iter().flat_map(|&g| [g, g]).collect();
        let m = GainTableMap::parse(
            &tag(false, [2, 2], [0.5, 0.5], [0.25, 0.25], 2, [0.0; 5], &gains),
            false,
        )
        .unwrap();
        let at = |u, v| m.gain(u, v, [0.5; 3]);
        assert_eq!(at(0.25, 0.25), 1.0);
        assert_eq!(at(0.75, 0.25), 2.0);
        assert_eq!(at(0.25, 0.75), 3.0);
        assert_eq!(at(0.75, 0.75), 4.0);
        assert_eq!(at(0.5, 0.5), 2.5, "the centre averages all four");
        assert_eq!(at(0.5, 0.25), 1.5);
        assert_eq!(at(0.0, 0.0), 1.0, "outside: the corner table");
        assert_eq!(
            at(1.0, 0.5),
            3.0,
            "outside on the right: the right column, between its rows"
        );
    }

    /// The image area: the specification's example. ActiveArea T 10, L 8, B 3010, R 4008: the top-left pixel
    /// (8, 10) samples the map at (0.5 / 4000, 0.5 / 3000).
    #[test]
    fn positions_are_pixel_centres_in_the_active_area() {
        // A 1 × 2 grid across the full width, gains 0 and 1: the gain at u is u.
        let m = GainTableMap::parse(
            &tag(
                false,
                [1, 2],
                [1.0, 1.0],
                [0.0, 0.0],
                2,
                [0.0; 5],
                &[0.0, 0.0, 1.0, 1.0],
            ),
            false,
        )
        .unwrap();
        let a = Applier::new(m, &mat::IDENTITY, 0.0, [8.0, 10.0, 4000.0, 3000.0]);
        let mut rgb = [1.0f32; 3];
        a.apply(8, 10, &mut rgb);
        assert!((rgb[0] - 0.5 / 4000.0).abs() < 1e-7, "{rgb:?}");
        let mut rgb = [1.0f32; 3];
        a.apply(4007, 3009, &mut rgb);
        assert!((rgb[0] - 3999.5 / 4000.0).abs() < 1e-6, "{rgb:?}");
    }

    /// The input is read in RIMM after BaselineExposure: a camera whose matrix is XYZ's sees RIMM through the
    /// ProPhoto matrix, and one stop of baseline doubles the input.
    #[test]
    fn input_is_rimm_after_baseline_exposure() {
        // A ramp table on max(R, G, B): entry k holds k / N, so the gain reads back the input (index = input × N).
        let gains: Vec<f32> = (0..9).map(|k| k as f32 / 9.0).collect();
        let m = GainTableMap::parse(
            &tag(
                false,
                [1, 1],
                [1.0, 1.0],
                [0.0, 0.0],
                9,
                [0.0, 0.0, 0.0, 0.0, 1.0],
                &gains,
            ),
            false,
        )
        .unwrap();
        // Camera RGB = XYZ (D50): D50 white is RIMM (1, 1, 1).
        let white = mat::xy_to_xyz(tonality_color::dcp::D50).map(|v| v as f32 * 0.1);
        for (ev, expected) in [(0.0, 0.1), (1.0, 0.2), (2.0, 0.4)] {
            let a = Applier::new(m.clone(), &mat::IDENTITY, ev, [0.0, 0.0, 1.0, 1.0]);
            let mut rgb = white;
            a.apply(0, 0, &mut rgb);
            let gain = rgb[1] / white[1];
            assert!((gain - expected).abs() < 1e-4, "{ev} EV: gain {gain}");
        }
    }
}
