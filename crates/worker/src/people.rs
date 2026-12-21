// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A mask for each person (module `masks`, the add-on `segment-sam21`): `person-1`, `person-2`… beside the other
//! model masks (`model_masks.rs`), made with them from the same picture.
//!
//! Each person is found by a face (YuNet) and drawn by SAM 2.1, prompted with a point on the face and a box grown from
//! the face to the person's extent in the subject mask (BiRefNet); the other faces are points outside, so SAM keeps
//! a neighbour out. People without a face in view (seen from behind, turned away) are what is left of the subject once
//! the people with faces are taken out, where the parts model sees hair, skin or clothes there: each such piece large
//! enough is prompted with its box and a point inside it, and kept where SAM is sure of it. Where two people's masks
//! overlap, each pixel goes to the one more sure of it. They are named by size, the largest first.
//!
//! What a person's parts would be ("Person 1's skin", "Person 1's hair") isn't made here. It would be the person's
//! mask multiplied by the part's (`skin`, `hair`…), both in the proxy's frame: the parts model already finds every
//! person's skin together, and the person's mask says whose it is. Nothing new would be computed, and a layer could
//! name the pair (`person-1:skin`) once the editor offers it.

use crate::ml::Face;

/// The most people a photo is given masks for: the largest faces first. A crowd past it is a texture, not people.
pub const MOST: usize = 16;

/// A person's mask covers at least this share of the photo, or it isn't kept (as `model_masks::PRESENT`).
const SMALLEST: f32 = 0.002;

/// A piece of the subject without a face is prompted as a person when it covers this share of the photo.
const FACELESS_AREA: f32 = 0.01;
/// …and the parts model sees a person (hair, skin or clothes) over this share of it.
const FACELESS_PERSON: f32 = 0.5;
/// …and SAM is at least this sure of the mask it gives.
const FACELESS_SCORE: f32 = 0.8;

/// A grey mask, one byte a pixel.
#[derive(Clone, Debug)]
pub struct Grey {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Grey {
    fn at(&self, x: f32, y: f32) -> u8 {
        let px = ((x * self.width as f32) as u32).min(self.width - 1);
        let py = ((y * self.height as f32) as u32).min(self.height - 1);
        self.data[(py * self.width + px) as usize]
    }
}

/// Where a prompt came from: a face, by its index in the photo's faces, or a piece of the subject without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Face(usize),
    Faceless,
}

/// A prompt for SAM 2.1 (`tonality_ml::Prompt`): points inside, points outside and a box, as fractions of the photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub found: Found,
    pub points: Vec<[f32; 2]>,
    pub outside: Vec<[f32; 2]>,
    /// Left, top, right, bottom.
    pub bounds: Option<[f32; 4]>,
}

impl Prompt {
    pub fn json(&self) -> serde_json::Value {
        let mut v = serde_json::json!({ "points": self.points });
        if !self.outside.is_empty() {
            v["outside"] = serde_json::json!(self.outside);
        }
        if let Some(b) = self.bounds {
            v["box"] = serde_json::json!(b);
        }
        v
    }
}

/// How each face is prompted. `Box` is what the worker uses; the others are kept for measuring against it
///.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompting {
    /// A point on the face alone.
    Point,
    /// A point on the face, and the box grown from it to the person's extent in the subject mask.
    PointAndBox,
    /// As `PointAndBox`, with the other faces as points outside.
    PointBoxAndOthers,
}

/// The point a face is prompted at: its nose tip, the middle of the face, where YuNet put it inside the box.
fn nose(face: &Face) -> [f32; 2] {
    let [x, y] = face.landmarks[2];
    let [bx, by, bw, bh] = face.bounds;
    [x.clamp(bx, bx + bw), y.clamp(by, by + bh)]
}

/// The prompts for the photo's faces, largest face first, at most [`MOST`].
pub fn face_prompts(faces: &[Face], subject: &Grey, prompting: Prompting) -> Vec<Prompt> {
    let mut order: Vec<usize> = (0..faces.len()).collect();
    order.sort_by(|a, b| {
        let area = |f: &Face| f.bounds[2] * f.bounds[3];
        area(&faces[*b]).total_cmp(&area(&faces[*a]))
    });
    order.truncate(MOST);
    order
        .iter()
        .map(|&i| {
            let face = &faces[i];
            let bounds = (prompting != Prompting::Point).then(|| reach(faces, i, subject));
            let outside = if prompting == Prompting::PointBoxAndOthers {
                // Only a face inside this one's box: the others are outside it already.
                order
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| nose(&faces[j]))
                    .filter(|[x, y]| {
                        bounds
                            .is_some_and(|[l, t, r, b]| (l..=r).contains(x) && (t..=b).contains(y))
                    })
                    .take(POINTS - 3)
                    .collect()
            } else {
                Vec::new()
            };
            Prompt {
                found: Found::Face(i),
                points: vec![nose(face)],
                outside,
                bounds,
            }
        })
        .collect()
}

/// The points a prompt may hold in all (`tonality_ml::SAM_POINTS`), a box counting two.
const POINTS: usize = 8;

/// The box a person with face `i` is likely within: from the face, out to where the subject mask reaches below and
/// beside it. Sideways it reaches at most two face widths either side, and stops halfway to a face of a neighbour at
/// the same height; downwards, to the lowest row the subject has in that span; upwards, a little above the face, or
/// where the subject's top is over the face (hair, a hat).
fn reach(faces: &[Face], i: usize, subject: &Grey) -> [f32; 4] {
    let [fx, fy, fw, fh] = faces[i].bounds;
    let cx = fx + fw / 2.0;
    let (mut left, mut right) = (cx - 2.0 * fw, cx + 2.0 * fw);
    for (j, other) in faces.iter().enumerate() {
        let [ox, oy, ow, oh] = other.bounds;
        // A neighbour: beside this face, not far above or below it.
        if j == i || (oy + oh / 2.0 - (fy + fh / 2.0)).abs() > 2.0 * fh.max(oh) {
            continue;
        }
        let ocx = ox + ow / 2.0;
        if ocx < cx {
            left = left.max((ocx + cx) / 2.0);
        } else if ocx > cx {
            right = right.min((ocx + cx) / 2.0);
        }
    }
    let (w, h) = (subject.width as usize, subject.height as usize);
    let col = |x: f32| ((x * w as f32) as isize).clamp(0, w as isize - 1) as usize;
    let row = |y: f32| ((y * h as f32) as isize).clamp(0, h as isize - 1) as usize;
    let (c0, c1) = (col(left.max(0.0)), col(right.min(1.0)));
    let inside = |x: usize, y: usize| subject.data[y * w + x] >= 128;
    // Downwards from the face, the lowest row with enough of the subject in the span: the body below the face.
    let least = ((c1 - c0 + 1) / 20).max(1);
    let mut bottom = row(fy + fh);
    let mut gap = 0;
    for y in row(fy + fh / 2.0)..h {
        if (c0..=c1).filter(|&x| inside(x, y)).count() >= least {
            bottom = y;
            gap = 0;
        } else {
            gap += 1;
            // A gap as tall as the face: what is below isn't this person.
            if gap as f32 > fh * h as f32 {
                break;
            }
        }
    }
    // Sideways, the subject's own extent between the face's top and that row, within the span.
    let (mut l, mut r) = (col(fx), col(fx + fw));
    let top_row = row(fy);
    for y in top_row..=bottom {
        for x in c0..=c1 {
            if inside(x, y) {
                l = l.min(x);
                r = r.max(x);
            }
        }
    }
    // Upwards, hair or a hat over the face: the subject's top within the face's own columns.
    let mut top = row(fy - fh * 0.25);
    for y in (row(fy - fh)..top_row).rev() {
        if (col(fx)..=col(fx + fw)).any(|x| inside(x, y)) {
            top = top.min(y);
        }
    }
    [
        l as f32 / w as f32,
        top as f32 / h as f32,
        (r + 1) as f32 / w as f32,
        (bottom + 1) as f32 / h as f32,
    ]
}

/// The pieces of the subject that are no one's yet, large enough and seen as a person by the parts model, each as a
/// prompt: its box, and the point inside it nearest its middle. `taken` is the union of the people found so far,
/// `person` the parts model's hair, skin and clothes together; all three in the subject's frame.
pub fn faceless_prompts(subject: &Grey, taken: &[u8], person: &Grey) -> Vec<Prompt> {
    let (w, h) = (subject.width as usize, subject.height as usize);
    let free: Vec<bool> = (0..w * h)
        .map(|i| subject.data[i] >= 128 && taken[i] < 128)
        .collect();
    let mut label = vec![0u32; w * h];
    let mut prompts = Vec::new();
    let mut next = 0;
    for start in 0..w * h {
        if !free[start] || label[start] != 0 {
            continue;
        }
        next += 1;
        // The piece, four-connected.
        let mut stack = vec![start];
        label[start] = next;
        let mut pixels = Vec::new();
        while let Some(i) = stack.pop() {
            pixels.push(i);
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if free[j] && label[j] == 0 {
                    label[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if (pixels.len() as f32) < FACELESS_AREA * (w * h) as f32 {
            continue;
        }
        let seen = pixels
            .iter()
            .filter(|&&i| person.at((i % w) as f32 / w as f32, (i / w) as f32 / h as f32) >= 128)
            .count();
        if (seen as f32) < FACELESS_PERSON * pixels.len() as f32 {
            continue;
        }
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        let (mut sx, mut sy) = (0f64, 0f64);
        for &i in &pixels {
            let (x, y) = (i % w, i / w);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
            sx += x as f64;
            sy += y as f64;
        }
        let n = pixels.len() as f64;
        let (mx, my) = (sx / n, sy / n);
        let nearest = pixels
            .iter()
            .min_by_key(|&&i| {
                let (dx, dy) = ((i % w) as f64 - mx, (i / w) as f64 - my);
                (dx * dx + dy * dy) as u64
            })
            .copied()
            .expect("a piece has pixels");
        let fx = |x: usize| x as f32 / w as f32;
        let fy = |y: usize| y as f32 / h as f32;
        prompts.push(Prompt {
            found: Found::Faceless,
            points: vec![[
                fx(nearest % w) + 0.5 / w as f32,
                fy(nearest / w) + 0.5 / h as f32,
            ]],
            outside: Vec::new(),
            bounds: Some([fx(l), fy(t), fx(r + 1), fy(b + 1)]),
        });
    }
    prompts
}

/// Whether a faceless piece's mask is kept: SAM is sure of it, and it is mostly not someone already found.
pub fn keeps_faceless(score: f32, mask: &[u8], taken: &[u8]) -> bool {
    let area = mask.iter().filter(|v| **v >= 128).count();
    let shared = mask
        .iter()
        .zip(taken)
        .filter(|(m, t)| **m >= 128 && **t >= 128)
        .count();
    score >= FACELESS_SCORE && area > 0 && (shared as f32) < 0.3 * area as f32
}

/// One person: the mask, where they were found, and how sure SAM was of them.
#[derive(Clone, Debug)]
pub struct Person {
    pub found: Found,
    pub score: f32,
    pub mask: Vec<u8>,
}

/// Each person's own mask where their masks overlap: every pixel goes to the person most sure of it, and the others
/// keep no more of it than that person leaves (255 less its value), so a pixel both are unsure of stays soft for
/// both.
pub fn separate(people: &mut [Person]) {
    if people.len() < 2 {
        return;
    }
    let n = people[0].mask.len();
    for i in 0..n {
        let (best, most) = people
            .iter()
            .enumerate()
            .map(|(p, person)| (p, person.mask[i]))
            .max_by_key(|(_, v)| *v)
            .expect("people");
        for (p, person) in people.iter_mut().enumerate() {
            if p != best {
                person.mask[i] = person.mask[i].min(255 - most);
            }
        }
    }
}

/// The people worth a mask, largest first: those covering at least [`SMALLEST`] of the photo.
pub fn by_size(mut people: Vec<Person>) -> Vec<Person> {
    let area = |p: &Person| p.mask.iter().filter(|v| **v >= 128).count();
    people.retain(|p| area(p) as f32 >= SMALLEST * p.mask.len().max(1) as f32);
    people.sort_by_key(|p| std::cmp::Reverse(area(p)));
    people
}

/// A person's mask's name: `person-1` for the largest.
pub fn name(n: usize) -> String {
    format!("person-{}", n + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, y: f32, size: f32) -> Face {
        Face {
            score: 0.9,
            bounds: [x - size / 2.0, y - size / 2.0, size, size],
            landmarks: [
                [x - 0.2 * size, y - 0.1 * size],
                [x + 0.2 * size, y - 0.1 * size],
                [x, y],
                [x - 0.15 * size, y + 0.2 * size],
                [x + 0.15 * size, y + 0.2 * size],
            ],
            person: None,
        }
    }

    /// Two people side by side, each a head over a body, as the subject mask has them: one piece.
    fn two_people() -> (Vec<Face>, Grey) {
        let (w, h) = (200u32, 100u32);
        let mut data = vec![0u8; (w * h) as usize];
        for (cx, top) in [(60u32, 20u32), (140, 25)] {
            for y in top..h {
                let half = if y < top + 16 { 8 } else { 24 };
                for x in cx - half..cx + half {
                    data[(y * w + x) as usize] = 255;
                }
            }
        }
        let faces = vec![face(0.3, 0.28, 0.07), face(0.7, 0.33, 0.07)];
        (
            faces,
            Grey {
                width: w,
                height: h,
                data,
            },
        )
    }

    /// A face's box reaches down the body below it, and not past halfway to the neighbour beside it.
    #[test]
    fn a_face_s_box_reaches_its_body_and_not_its_neighbour() {
        let (faces, subject) = two_people();
        let prompts = face_prompts(&faces, &subject, Prompting::PointAndBox);
        assert_eq!(prompts.len(), 2);
        for p in &prompts {
            let Found::Face(i) = p.found else { panic!() };
            let [l, t, r, b] = p.bounds.unwrap();
            let [fx, fy, fw, fh] = faces[i].bounds;
            assert!(l <= fx && r >= fx + fw && t <= fy && b > fy + fh, "{p:?}");
            assert!(b > 0.95, "down to the bottom, where the bodies are: {p:?}");
            assert!((r - l) < 0.42, "within the span: {p:?}");
            assert!(p.outside.is_empty());
        }
        let [_, _, r0, _] = prompts
            .iter()
            .find(|p| p.found == Found::Face(0))
            .unwrap()
            .bounds
            .unwrap();
        assert!(r0 <= 0.5 + 1e-3, "stops halfway to the neighbour: {r0}");
        // The other faces as points outside only where they fall inside the box.
        let others = face_prompts(&faces, &subject, Prompting::PointBoxAndOthers);
        assert!(others.iter().all(|p| p.outside.is_empty()));
        assert!(
            face_prompts(&faces, &subject, Prompting::Point)
                .iter()
                .all(|p| p.bounds.is_none())
        );
    }

    /// A piece of the subject no one has, large and seen as a person, is prompted; one that isn't a person, not.
    #[test]
    fn a_faceless_person_is_prompted_where_the_parts_see_one() {
        let (_, subject) = two_people();
        let taken: Vec<u8> = (0..subject.data.len())
            .map(|i| if i % 200 < 100 { subject.data[i] } else { 0 })
            .collect();
        let everywhere = Grey {
            width: 50,
            height: 25,
            data: vec![255; 50 * 25],
        };
        let prompts = faceless_prompts(&subject, &taken, &everywhere);
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        let [l, _, r, b] = prompts[0].bounds.unwrap();
        assert!(l >= 0.5 && r <= 0.85 && b == 1.0, "{prompts:?}");
        let [x, y] = prompts[0].points[0];
        assert!(subject.at(x, y) == 255, "the point is inside the piece");
        let nowhere = Grey {
            width: 50,
            height: 25,
            data: vec![0; 50 * 25],
        };
        assert!(faceless_prompts(&subject, &taken, &nowhere).is_empty());
    }

    /// Where two masks overlap the surer one has the pixel; soft where neither is sure; then largest first, the
    /// specks dropped.
    #[test]
    fn overlapping_people_are_separated_and_named_by_size() {
        let person = |mask: Vec<u8>| Person {
            found: Found::Faceless,
            score: 0.9,
            mask,
        };
        let mut people = vec![
            person(vec![250, 200, 100, 0, 0, 0, 0, 0, 0, 0]),
            person(vec![0, 240, 120, 255, 255, 255, 255, 0, 0, 0]),
        ];
        separate(&mut people);
        assert_eq!(people[0].mask[..3], [250, 15, 100]);
        assert_eq!(people[1].mask[..3], [0, 240, 120]);
        let speck = person(vec![0; 1000]);
        let ordered = by_size(vec![people[0].clone(), people[1].clone(), speck]);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].mask[3], 255, "the larger first");
        assert_eq!(
            (name(0), name(1)),
            ("person-1".to_string(), "person-2".to_string())
        );
        assert!(keeps_faceless(0.9, &[255, 255, 255, 255], &[0, 0, 0, 255]));
        assert!(!keeps_faceless(0.9, &[255, 255, 0, 0], &[255, 255, 0, 0]));
        assert!(!keeps_faceless(0.5, &[255, 0, 0, 0], &[0, 0, 0, 0]));
    }
}
