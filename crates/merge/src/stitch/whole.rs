// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Where a merged picture is whole: Tonalité for iPhone's `Whole.swift` (Packages/TonaliteKit/Sources/Stitch),
//! written again. The phone's merge keeps all it drew, the parts no frame saw black around it; its file says the
//! largest rectangle every pixel of which some frame saw as the crop an editor starts with (DNG's
//! `DefaultUserCrop`), so that the picture opens whole and a person who wants the rest undoes the crop (the owner,
//! 2026-12-23). The same rectangle of the same picture here, held to the phone's by the contract.
//!
//! Found a row at a time, as the phone draws its picture in bands and never holds it: for each column, how many
//! rows up from this one were seen; under that skyline the largest rectangle standing on this row, by a stack of
//! the columns still rising (the largest rectangle in a histogram). Of several as large the first met is kept:
//! the one that ends highest, and of those ending on one row the first the stack gives up. The phone's is the
//! same loop, so the two keep the same one (the tests on both sides sum what they find of the same masks).

/// A rectangle of a picture in its pixels; `x1` and `y1` are past its last ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rectangle {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Rectangle {
    pub fn width(&self) -> usize {
        self.x1 - self.x0
    }

    pub fn height(&self) -> usize {
        self.y1 - self.y0
    }

    /// As `[x0, y0, x1, y1]`, the order the contract and the file's writer take it in.
    pub fn corners(&self) -> [u32; 4] {
        [self.x0, self.y0, self.x1, self.y1].map(|v| v as u32)
    }
}

/// The largest rectangle of seen pixels, given the picture's rows from the top.
pub struct Whole {
    width: usize,
    heights: Vec<usize>,
    stack: Vec<usize>,
    rows: usize,
    area: usize,
    best: Rectangle,
}

impl Whole {
    pub fn new(width: usize) -> Self {
        Self {
            width,
            heights: vec![0; width],
            stack: Vec::with_capacity(width + 1),
            rows: 0,
            area: 0,
            best: Rectangle {
                x0: 0,
                y0: 0,
                x1: 0,
                y1: 0,
            },
        }
    }

    /// The next row down: for each of its pixels, whether a frame saw it (not 0).
    pub fn add(&mut self, seen: &[u8]) {
        assert!(seen.len() >= self.width, "a row of the picture's width");
        let y = self.rows;
        self.rows += 1;
        for (h, s) in self.heights.iter_mut().zip(seen) {
            *h = if *s != 0 { *h + 1 } else { 0 };
        }
        self.stack.clear();
        for x in 0..=self.width {
            let here = if x < self.width { self.heights[x] } else { 0 };
            while let Some(&top) = self.stack.last() {
                if self.heights[top] <= here {
                    break;
                }
                self.stack.pop();
                let left = self.stack.last().map_or(0, |l| l + 1);
                let area = self.heights[top] * (x - left);
                if area > self.area {
                    self.area = area;
                    self.best = Rectangle {
                        x0: left,
                        y0: y + 1 - self.heights[top],
                        x1: x,
                        y1: y + 1,
                    };
                }
            }
            self.stack.push(x);
        }
    }

    /// The rectangle, once every row is given: `None` where it is all of the picture, or nothing was seen.
    pub fn rectangle(&self) -> Option<Rectangle> {
        (self.area != 0 && self.area != self.width * self.rows).then_some(self.best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the rectangles kept of the test's masks add up to, here and in the phone's `WholeTests.swift`.
    const SUM: usize = 13938;

    fn whole(mask: &[Vec<u8>]) -> Option<Rectangle> {
        let mut w = Whole::new(mask[0].len());
        for row in mask {
            w.add(row);
        }
        w.rectangle()
    }

    /// The same by trying every rectangle: one of the largest, which may be another of them than `Whole` keeps.
    fn tried(mask: &[Vec<u8>]) -> Option<Rectangle> {
        let (h, w) = (mask.len(), mask[0].len());
        let mut best: Option<(usize, Rectangle)> = None;
        for y1 in 1..=h {
            for x1 in 1..=w {
                for x0 in 0..x1 {
                    let mut y0 = y1;
                    while y0 > 0 && (x0..x1).all(|x| mask[y0 - 1][x] != 0) {
                        y0 -= 1;
                    }
                    let area = (x1 - x0) * (y1 - y0);
                    if area > best.map_or(0, |b| b.0) {
                        best = Some((area, Rectangle { x0, y0, x1, y1 }));
                    }
                }
            }
        }
        best.filter(|b| b.0 < w * h).map(|b| b.1)
    }

    /// The phone's own cases (its `WholeTests.swift`), and every rectangle tried on masks of every kind.
    #[test]
    fn the_largest_seen_rectangle_is_found_a_row_at_a_time() {
        let picture: Vec<Vec<u8>> = vec![
            vec![0, 0, 1, 1, 0, 1, 1, 0],
            vec![0, 1, 1, 1, 1, 1, 1, 1],
            vec![1, 1, 1, 1, 1, 1, 1, 1],
            vec![1, 1, 1, 1, 1, 1, 1, 0],
            vec![0, 1, 1, 1, 1, 1, 0, 0],
        ];
        let r = |x0, y0, x1, y1| Some(Rectangle { x0, y0, x1, y1 });
        assert_eq!(whole(&picture), r(1, 1, 6, 5));
        assert_eq!(whole(&[vec![1, 1], vec![1, 1]]), None);
        assert_eq!(whole(&[vec![0, 0], vec![0, 0]]), None);
        assert_eq!(
            whole(&[vec![1, 1, 0], vec![0, 0, 0], vec![0, 1, 1]]),
            r(0, 0, 2, 1)
        );
        assert_eq!(whole(&[vec![1, 0, 1]]), r(0, 0, 1, 1));
        // The phone's test draws its masks from the same numbers, so both are held to the same pictures.
        let mut seed: u64 = 20261223;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 33
        };
        let mut sum = 0usize;
        for _ in 0..400 {
            let (w, h) = (1 + (next() % 9) as usize, 1 + (next() % 9) as usize);
            let share = next() % 5;
            let mask: Vec<Vec<u8>> = (0..h)
                .map(|_| (0..w).map(|_| u8::from(next() % 5 >= share)).collect())
                .collect();
            let (found, wanted) = (whole(&mask), tried(&mask));
            let area = |r: Option<Rectangle>| r.map_or(0, |r| r.width() * r.height());
            assert_eq!(area(found), area(wanted), "{mask:?}: {found:?}, {wanted:?}");
            if let Some(f) = found {
                assert!((f.y0..f.y1).all(|y| (f.x0..f.x1).all(|x| mask[y][x] != 0)));
                sum += f.x0 + 3 * f.y0 + 5 * f.x1 + 7 * f.y1;
            }
        }
        // Which of several as large is kept: the phone's test sums the same of the same masks.
        assert_eq!(sum, SUM, "the rectangles kept are not the phone's");
    }
}
