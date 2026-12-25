// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Panoramas: frames taken by turning the camera about one point, joined on a sphere into one linear image
//! (docs/research/multi-frame-and-denoise.md, "Panoramas").
//!
//! Written from the papers, nothing ported. The pipeline is Brown and Lowe's ("Automatic panoramic image
//! stitching using invariant features", IJCV 2007):
//!
//! 1. **Matches** between every pair of frames (`align`'s features and RANSAC homographies, on proxies), kept
//!    when the inliers pass Brown and Lowe's test; the reference is the frame with the most.
//! 2. **A camera that only turns:** each frame is a rotation of one pinhole lens. Focal length starts from the
//!    homographies (Shum and Szeliski, "Construction of panoramic mosaics with global and local alignment",
//!    IJCV 2000 — the two conditions a rotation's columns and rows must meet), rotations from a spanning tree
//!    of the strongest pairs (Horn's absolute orientation on the matched rays), then **bundle adjustment** —
//!    Levenberg–Marquardt over every rotation and the focal length, minimising the distance between matched
//!    rays, with a Huber loss. The lens's distortion is the file's or lensfun's profile when there is one;
//!    otherwise the adjustment fits one radial term.
//! 3. **Wave correction:** the horizon is level when the cameras' horizontal axes lie in one plane, whose
//!    normal is up (Brown and Lowe, §5).
//! 4. **Exposure:** raw is linear, so each frame differs from the reference by one gain, exactly — solved by
//!    least squares on log luminance sampled across every overlap, together with the lens's vignetting when no
//!    profile gives it (Goldman and Chen, "Vignette and exposure calibration and compensation", ICCV 2005,
//!    with the falloff as an even polynomial in radius). The light itself may change between two frames, in
//!    colour as in brightness: so each frame has a colour besides, one more gain for each of red, green and
//!    blue (`colours`; a gain an image and no image the reference, as Brown and Lowe's §6), and a frame no
//!    matches join takes its gain from what it shares with its neighbours where the device put it
//!    (`unmatched`).
//! 5. **Seams and blending:** each direction is taken from the frame whose optical axis is nearest it — the
//!    least lens aberration — and the seams are hidden by multi-band blending (Burt and Adelson, "A
//!    multiresolution spline with application to image mosaics", ACM ToG 1983): every frequency band blended
//!    over a width proportional to its wavelength. Blending is in linear light, which keeps the noise
//!    unbiased; with gains and vignetting removed the frames agree, and where they agree a multi-band blend
//!    returns them unchanged in any domain. Where they do not agree, because something moved between two
//!    frames, a seam through it would show a piece of it: so the seams are first cut where the frames agree
//!    (`Canvas::cut`: Kwatra et al., "Graphcut Textures", SIGGRAPH 2003, on a coarse grid of the proxies, by
//!    `stitch`'s `seams::laid`, the cut Tonalité for iPhone's merge makes), and the blend hides those.
//!
//! With what the device that took the frames said of them (`Priors`: a phone's motion and lens, read by
//! `package`), `solve_primed` looks for matches where the device puts the frames over each other, matches two
//! frames that hold no corner by their places instead (`places`: corners and edges, each match weighed in the
//! adjustment by how surely it is known each way), lets a frame that matches nothing stand where it said, holds
//! the others loosely to it, and levels the horizon by the gravity it measured, or faces a view straight down or
//! up (docs/research/multi-frame-and-denoise.md, "A phone's panorama").
//!
//! Coordinates: camera space has x right, y down, z forward along the optical axis, in the sensor's own
//! orientation; a frame's rotation `R` takes world directions to its camera's. Sensor positions are measured
//! from the optical centre in half-diagonals, so one lens serves the proxies and the full frames alike.

use crate::align::{self, Grey, H};
use crate::blend::{self, Bands, Plane};
use crate::linalg::{self, M3, V3};
use crate::places;
use crate::stitch::seams::{self, Look};
use rayon::prelude::*;

/// This solve's name and number, said in what it makes: a phone's package merged by the phone's own method says
/// `stitch::METHOD` instead. 2: the seams are cut around what moved (`Canvas::cut`). 3 (2026-12-24): a frame no
/// matches join has its gain from what it shares with its neighbours, each frame has a colour, and a package's
/// gains are levelled on the middle one (`unmatched`, `colours`, `Solution::level`).
pub const METHOD: &str = "Tonalité pano 3";

/// The most cells the seams are cut on (`Canvas::cut`): as many as Tonalité for iPhone's merge cuts its own on.
pub const SEAM_CELLS: usize = 2_000_000;

/// Curves are sampled evenly over `0 ..= R_MAX` half-diagonals (as `tonality_color::lens` samples them).
pub const R_MAX: f64 = 1.5;

/// What is known about the lens before stitching: from the file's own correction or lensfun's.
#[derive(Clone, Debug, Default)]
pub struct Optics {
    /// The optical centre, 0…1 of the frame's width and height. `[0.5, 0.5]` when nothing says otherwise.
    pub center: [f64; 2],
    /// Source radius ÷ corrected radius (below 1 corrects barrel), sampled over `0 ..= R_MAX`; empty when
    /// nothing is known, and the bundle adjustment fits one radial term instead.
    pub distortion: Vec<f64>,
    /// The red and the blue channel's source radius ÷ green's, likewise; empty for none.
    pub ca: [Vec<f64>; 2],
    /// The gain that flattens vignetting, by the radius a pixel is read from; empty, and the exposure solve
    /// fits it.
    pub vignetting: Vec<f64>,
}

fn curve(s: &[f64], r: f64) -> f64 {
    if s.is_empty() {
        return 1.0;
    }
    let x = (r / R_MAX * (s.len() - 1) as f64).clamp(0.0, (s.len() - 1) as f64);
    let i = (x.floor() as usize).min(s.len().saturating_sub(2));
    let t = x - i as f64;
    if s.len() == 1 {
        s[0]
    } else {
        s[i] + (s[i + 1] - s[i]) * t
    }
}

/// The lens as solved: the optics plus a focal length (in half-diagonals), the fitted radial term, and the
/// fitted vignetting (log₂ of the flattening gain, as a polynomial in r², r⁴, r⁶).
#[derive(Clone, Debug)]
pub struct Lens {
    pub optics: Optics,
    pub focal: f64,
    pub k1: f64,
    pub vignette: [f64; 3],
}

impl Lens {
    /// Source radius ÷ corrected radius for channel `ch` (0 red, 1 green, 2 blue).
    fn factor(&self, r: f64, ch: usize) -> f64 {
        let mut s = curve(&self.optics.distortion, r) * (1.0 + self.k1 * r * r);
        if ch != 1 {
            s *= curve(&self.optics.ca[ch / 2], r);
        }
        s
    }

    /// A corrected position to where channel `ch` reads it on the sensor.
    pub fn distort(&self, uc: [f64; 2], ch: usize) -> [f64; 2] {
        let s = self.factor(uc[0].hypot(uc[1]), ch);
        [uc[0] * s, uc[1] * s]
    }

    /// A sensor position (green) to its corrected position: the radius by bisection, since `r · factor(r)`
    /// rises with `r` for any usable lens.
    pub fn undistort(&self, us: [f64; 2]) -> [f64; 2] {
        let rs = us[0].hypot(us[1]);
        if rs < 1e-12 {
            return us;
        }
        let (mut lo, mut hi) = (0.0, 2.0 * R_MAX);
        for _ in 0..48 {
            let mid = 0.5 * (lo + hi);
            if mid * self.factor(mid, 1) < rs {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let rc = 0.5 * (lo + hi);
        [us[0] * rc / rs, us[1] * rc / rs]
    }

    /// The unit direction, in camera space, that a sensor position sees.
    pub fn ray(&self, us: [f64; 2]) -> V3 {
        let c = self.undistort(us);
        linalg::normalize([c[0], c[1], self.focal])
    }

    /// Where on the sensor channel `ch` sees the camera-space direction `d`; `None` behind the camera or far
    /// outside any frame.
    pub fn project(&self, d: V3, ch: usize) -> Option<[f64; 2]> {
        if d[2] <= 1e-9 {
            return None;
        }
        let uc = [d[0] / d[2] * self.focal, d[1] / d[2] * self.focal];
        (uc[0].hypot(uc[1]) < 2.0 * R_MAX).then(|| self.distort(uc, ch))
    }

    /// The gain that flattens vignetting at sensor radius `rs`.
    pub fn flatten(&self, rs: f64) -> f64 {
        let r2 = rs * rs;
        let [a, b, c] = self.vignette;
        curve(&self.optics.vignetting, rs) * (a * r2 + b * r2 * r2 + c * r2 * r2 * r2).exp2()
    }
}

/// Pixel geometry of one frame at one resolution: the map between pixel indices and sensor positions.
#[derive(Clone, Copy, Debug)]
pub struct Sensor {
    pub w: usize,
    pub h: usize,
    pub center: [f64; 2],
    pub half_diag: f64,
}

impl Sensor {
    pub fn new(w: usize, h: usize, optics: &Optics) -> Self {
        Self {
            w,
            h,
            center: [optics.center[0] * w as f64, optics.center[1] * h as f64],
            half_diag: 0.5 * (w as f64).hypot(h as f64),
        }
    }

    /// Pixel index (centres at integers) to sensor position.
    pub fn to_unit(&self, p: [f64; 2]) -> [f64; 2] {
        [
            (p[0] + 0.5 - self.center[0]) / self.half_diag,
            (p[1] + 0.5 - self.center[1]) / self.half_diag,
        ]
    }

    pub fn to_pixel(&self, u: [f64; 2]) -> [f64; 2] {
        [
            self.center[0] + u[0] * self.half_diag - 0.5,
            self.center[1] + u[1] * self.half_diag - 0.5,
        ]
    }

    pub fn inside(&self, p: [f64; 2], margin: f64) -> bool {
        p[0] >= margin
            && p[1] >= margin
            && p[0] <= self.w as f64 - 1.0 - margin
            && p[1] <= self.h as f64 - 1.0 - margin
    }
}

/// How the sphere of directions is laid flat. World space after wave correction: y down, z the panorama's
/// centre direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    /// A pinhole's own: straight lines stay straight; only for fields under about 100°.
    Rectilinear,
    /// Longitude across, height on a cylinder down: a single row of any width.
    Cylindrical,
    /// Longitude and latitude (equirectangular): any coverage, to the full sphere — what an HDRI is.
    Spherical,
}

impl Projection {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "rectilinear" => Self::Rectilinear,
            "cylindrical" => Self::Cylindrical,
            "spherical" | "equirectangular" => Self::Spherical,
            _ => return None,
        })
    }

    /// Direction to plane position (radians or tangents).
    pub fn forward(self, d: V3) -> Option<[f64; 2]> {
        let [x, y, z] = d;
        match self {
            Self::Rectilinear => (z > 1e-6).then_some([x / z, y / z]),
            Self::Cylindrical => {
                let r = x.hypot(z);
                (r > 1e-9).then(|| [x.atan2(z), y / r])
            }
            Self::Spherical => Some([x.atan2(z), y.atan2(x.hypot(z))]),
        }
    }

    pub fn inverse(self, p: [f64; 2]) -> V3 {
        match self {
            Self::Rectilinear => linalg::normalize([p[0], p[1], 1.0]),
            Self::Cylindrical => linalg::normalize([p[0].sin(), p[1], p[0].cos()]),
            Self::Spherical => {
                let c = p[1].cos();
                [c * p[0].sin(), p[1].sin(), c * p[0].cos()]
            }
        }
    }

    fn wraps(self) -> bool {
        self != Self::Rectilinear
    }
}

/// One frame as the solver sees it.
pub struct Input {
    /// Full-resolution size, sensor orientation.
    pub w: usize,
    pub h: usize,
    /// Log₂ luminance at proxy size, sensor orientation, every frame white-balanced alike.
    pub proxy: Grey,
    /// Which way is up in the displayed picture, as a direction on the sensor (from the EXIF orientation).
    pub up: [f64; 2],
    /// What the frame let in by its EXIF (shutter × ISO ÷ f²): the exposure solve's prior.
    pub light: f64,
    /// The linear level above which the proxy is no longer trusted for the exposure solve: near the sensor's
    /// saturation for a single raw (0.6), the merged range's top for an HDR merge.
    pub ceiling: f32,
    /// Its colours, small, every frame white-balanced alike: what each frame's colour is found on (`exposure`);
    /// `None`, and no frame is given one.
    pub colour: Option<Small>,
}

/// A frame's colours, small: linear red, green and blue a pixel, row-major. A pixel is the mean of a block of the
/// frame's, which two frames a few pixels apart still share.
#[derive(Clone, Debug)]
pub struct Small {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<f32>,
}

impl Small {
    /// The longest side of one.
    pub const LONG: usize = 400;

    /// Of a picture `w` × `h` whose pixel `k`, row-major, is `at(k)`: each block of it averaged into one pixel,
    /// the block the smallest that leaves at most `LONG` on the long side (what is left over at the right and the
    /// bottom is left out).
    pub fn averaged(w: usize, h: usize, at: impl Fn(usize) -> [f32; 3] + Sync) -> Small {
        let block = w.max(h).div_ceil(Self::LONG).max(1);
        let (sw, sh) = ((w / block).max(1), (h / block).max(1));
        let mut rgb = vec![0f32; sw * sh * 3];
        rgb.par_chunks_mut(sw * 3)
            .enumerate()
            .for_each(|(by, row)| {
                for bx in 0..sw {
                    let (mut sum, mut n) = ([0f32; 3], 0f32);
                    for y in (by * block..(by + 1) * block).take_while(|y| *y < h) {
                        for x in (bx * block..(bx + 1) * block).take_while(|x| *x < w) {
                            let c = at(y * w + x);
                            sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                            n += 1.0;
                        }
                    }
                    let n = n.max(1.0);
                    row[bx * 3..bx * 3 + 3].copy_from_slice(&[sum[0] / n, sum[1] / n, sum[2] / n]);
                }
            });
        Small { w: sw, h: sh, rgb }
    }

    /// Bilinear at `p`, in its own pixels, held within it.
    fn at(&self, p: [f64; 2]) -> [f32; 3] {
        let x = p[0].clamp(0.0, (self.w - 1) as f64);
        let y = p[1].clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (
            (x as usize).min(self.w.saturating_sub(2)),
            (y as usize).min(self.h.saturating_sub(2)),
        );
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        std::array::from_fn(|c| {
            let v = |xx: usize, yy: usize| self.rgb[(yy * self.w + xx) * 3 + c];
            let top = v(x0, y0) + (v(x1, y0) - v(x0, y0)) * fx;
            let bot = v(x0, y1) + (v(x1, y1) - v(x0, y1)) * fx;
            top + (bot - top) * fy
        })
    }
}

/// Matched sensor positions between two frames.
#[derive(Clone, Debug)]
pub struct Link {
    pub i: usize,
    pub j: usize,
    pub a: Vec<[f64; 2]>,
    pub b: Vec<[f64; 2]>,
    pub inliers: usize,
    /// How surely each match is known, for a pair matched by its places (`places`: corners and edges, where the
    /// frames have no corners `align` can hold); empty for a pair matched by `align`'s corners, each worth a pixel
    /// every way.
    pub known: Vec<Known>,
}

/// How surely a match is known in the second frame: two directions of its picture, each of length one and as its
/// camera sees them (x right, y down, z out of the lens), and what a pixel's distance along each counts for, 1 at
/// most. An edge says where it is across itself and nothing of where along: one of its two counts for nothing.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub ways: [V3; 2],
    pub weight: [f64; 2],
}

/// The solved panorama.
#[derive(Clone, Debug)]
pub struct Solution {
    pub lens: Lens,
    /// World → camera, per input; `None` for a frame that joined nothing.
    pub rotations: Vec<Option<M3>>,
    /// What multiplies each frame into the reference's radiance (`level`: into the middle frame's).
    pub gains: Vec<f64>,
    /// What multiplies each frame's red, green and blue besides: 1 each where no colour was found.
    pub colours: Vec<[f64; 3]>,
    pub reference: usize,
    pub links: Vec<Link>,
    /// Root-mean-square distance between matched rays after adjustment, in proxy pixels.
    pub rms: f64,
    /// Focal length from the homographies, before adjustment, in half-diagonals.
    pub focal_initial: f64,
    /// The frames no chain of matches joins to the reference: each stands where the device that took them said
    /// (`Priors`), a frame of a bare wall alone or a group that matches only within itself.
    pub placed: Vec<usize>,
}

impl Solution {
    /// The gains over the middle one of them (the median of the frames that are placed), so that the picture is
    /// as bright as most of its frames and not as the reference alone: for frames of one exposure, where a frame
    /// that differs was taken when the light had changed, and the reference is no more the right one than its
    /// neighbours.
    pub fn level(&mut self) {
        let logs: Vec<f64> = self
            .gains
            .iter()
            .zip(&self.rotations)
            .filter(|(_, r)| r.is_some())
            .map(|(g, _)| g.log2())
            .collect();
        if let Some(m) = middle(logs) {
            let k = (-m).exp2();
            self.gains.iter_mut().for_each(|g| *g *= k);
        }
    }
}

/// What the device that took the frames said of them (a phone's motion and lens, `package`), to go with what
/// their content says. Matches are worth a pixel each and there are hundreds a frame, so where frames match these
/// hardly weigh, but for the one thing a row of frames leaves nearly open: a longer focal length with smaller
/// turns between the frames fits their overlaps almost as well, and there the device's word counts (the seams
/// are as good either way). Where a frame shows a bare wall or the sky and matches nothing, the device's word is
/// all there is, and the frame stands where it said rather than being left out. And the matches themselves are
/// looked for where the device puts the frames over each other (`guided`), which is what finds them among things
/// that repeat.
#[derive(Clone, Debug)]
pub struct Priors {
    /// World → camera for each input in the device's own world, z up against gravity; `None` where it said
    /// nothing. A frame the solver cannot join to the others any other way starts and stays near this.
    pub rotations: Vec<Option<M3>>,
    /// How far a frame may stand from where the device said, radians: one standard deviation, weighed against
    /// a match one pixel of the full frame off (as Tonalité for iPhone's own adjustment weighs it, so a package
    /// is balanced the same on either side whatever the size of the proxies matched here).
    pub sigma: f64,
    /// How far the turn between two frames taken one after the other may stand from the device's, radians: a
    /// gyroscope drifts slowly, so what it says of a few seconds is worth more than what it says of the whole.
    pub relative: f64,
    /// The focal length the device gives, in half-diagonals, and how far it may be off, as a share.
    pub focal: Option<(f64, f64)>,
}

impl Priors {
    /// A degree for a frame, three tenths between neighbours: what Tonalité for iPhone holds its own to.
    pub fn new(rotations: Vec<Option<M3>>) -> Self {
        Self {
            rotations,
            sigma: 1f64.to_radians(),
            relative: 0.3f64.to_radians(),
            focal: None,
        }
    }
}

/// `Priors` as the adjustment holds them: in the solver's world, where the reference is the identity.
struct Held {
    absolute: Vec<Option<M3>>,
    sigma: f64,
    /// Two frames taken one after the other, and the turn the device said between them.
    pairs: Vec<(usize, usize, M3)>,
    relative: f64,
    focal: Option<(f64, f64)>,
    /// A pixel of the full frame in the pixels the matches' residuals are in (the proxy's): what turns a term
    /// counted in standard deviations into the matches' unit.
    unit: f64,
}

impl Held {
    /// The device's rotations carried into the solver's world: `reference` looks where the device said, so a frame
    /// is at Pᵢ · P_refᵀ.
    fn new(p: &Priors, reference: usize, unit: f64) -> Option<Self> {
        let back = linalg::transpose(&p.rotations.get(reference).copied().flatten()?);
        let absolute: Vec<Option<M3>> = p
            .rotations
            .iter()
            .map(|r| r.map(|r| linalg::mul(&r, &back)))
            .collect();
        let said: Vec<usize> = (0..absolute.len())
            .filter(|&i| absolute[i].is_some())
            .collect();
        let pairs = said
            .windows(2)
            .map(|w| {
                let (a, b) = (absolute[w[0]].unwrap(), absolute[w[1]].unwrap());
                (w[0], w[1], linalg::mul(&b, &linalg::transpose(&a)))
            })
            .collect();
        Some(Self {
            absolute,
            sigma: p.sigma.max(1e-9),
            pairs,
            relative: p.relative.max(1e-9),
            focal: p.focal.filter(|f| f.0 > 0.0 && f.1 > 0.0),
            unit,
        })
    }

    /// What the device's word adds to the matches' residuals, three values a term: each frame against where it
    /// said, each pair's turn against the turn it said, the focal length against its own.
    fn residuals(&self, rot: &[Option<M3>], lens: &Lens) -> Vec<f64> {
        let mut out = vec![];
        for (r, q) in rot.iter().zip(&self.absolute) {
            if let (Some(r), Some(q)) = (r, q) {
                let v = linalg::rotation_vector(&linalg::mul(r, &linalg::transpose(q)));
                out.extend(v.map(|c| c / self.sigma * self.unit));
            }
        }
        for (i, j, turn) in &self.pairs {
            if let (Some(ri), Some(rj)) = (&rot[*i], &rot[*j]) {
                let now = linalg::mul(rj, &linalg::transpose(ri));
                let v = linalg::rotation_vector(&linalg::mul(&now, &linalg::transpose(turn)));
                out.extend(v.map(|c| c / self.relative * self.unit));
            }
        }
        if let Some((focal, share)) = self.focal {
            out.extend([(lens.focal / focal).ln() / share * self.unit, 0.0, 0.0]);
        }
        out
    }
}

/// Brown and Lowe's test that a pair's inliers are not chance: more than 8 + 0.3 of its matches.
fn trusted(inliers: usize, matches: usize) -> bool {
    inliers >= 20 && inliers as f64 > 8.0 + 0.3 * matches as f64
}

/// Focal length in half-diagonals from a homography between sensor positions of two frames of one lens that
/// turned about its centre: `H ∝ K₁ R K₀⁻¹`, so `K₁⁻¹ H K₀` must have orthogonal columns of equal length (giving
/// f₁) and orthogonal rows of equal length (giving f₀). Each pair of conditions gives an estimate; the better
/// conditioned is kept. `None` when neither is positive.
pub fn focal_from_homography(h: &H) -> Option<f64> {
    let pick = |(n1, d1): (f64, f64), (n2, d2): (f64, f64)| -> Option<f64> {
        let (v1, v2) = (n1 / d1, n2 / d2);
        let ok1 = d1.abs() > 1e-12 && v1 > 0.0;
        let ok2 = d2.abs() > 1e-12 && v2 > 0.0;
        match (ok1, ok2) {
            (true, true) => Some(if d1.abs() > d2.abs() { v1 } else { v2 }.sqrt()),
            (true, false) => Some(v1.sqrt()),
            (false, true) => Some(v2.sqrt()),
            _ => None,
        }
    };
    let [[a, b, c], [d, e, f], [g, k, _]] = *h;
    // Columns: orthogonal, and of equal length.
    let f1 = pick(
        (-(a * b + d * e), g * k),
        (a * a + d * d - b * b - e * e, k * k - g * g),
    );
    // Rows: orthogonal, and of equal length.
    let f0 = pick(
        (-c * f, a * d + b * e),
        (f * f - c * c, a * a + b * b - d * d - e * e),
    );
    match (f0, f1) {
        (Some(x), Some(y)) => Some((x * y).sqrt()),
        (x, y) => x.or(y),
    }
}

/// How far off the device may be between two frames for its word still to guide their matching, radians (3°: a
/// gyroscope's drift over a long capture, with room).
const REACH: f64 = 0.052;

/// What the device said of where the frames looked, for finding their matches: its rotations, and its lens with
/// no distortion.
struct Guide<'a> {
    rotations: &'a [Option<M3>],
    lens: Lens,
}

/// One-to-one matches from candidate pairs `(a, b, descriptor distance)`: each `a`'s closest, then each `b`'s.
fn one_to_one(mut pairs: Vec<(usize, usize, u32)>) -> Vec<(usize, usize)> {
    pairs.sort_by_key(|&(a, b, d)| (d, a, b));
    let (mut used_a, mut used_b) = (
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    let mut out = vec![];
    for (a, b, _) in pairs {
        if !used_a.contains(&a) && !used_b.contains(&b) {
            used_a.insert(a);
            used_b.insert(b);
            out.push((a, b));
        }
    }
    out.sort_unstable();
    out
}

/// Matches between two frames, looked for where the device said they are. Each feature of `fa` is looked for
/// within `window` pixels of where `predict` puts it in the other frame; the pairs whose descriptors agree vote
/// for how far off the device was (to a first order one shift for the whole frame, and the nearer nothing the
/// likelier); the homography of the pairs that agree with the vote is fitted, and the matches are those near it.
/// Things that repeat (tiles, windows, a lattice) match each other blind as well as they match themselves, and
/// Lowe's ratio test then drops them all; near where the device says, a thing matches only itself.
fn guided(
    fa: &[align::Feature],
    fb: &[align::Feature],
    predict: &(dyn Fn([f64; 2]) -> Option<[f64; 2]> + Sync),
    window: f64,
    scale: f64,
) -> Option<(align::Alignment, Vec<(usize, usize)>)> {
    const FAR: u32 = 80;
    // The second frame's features by cell, to find those near a point.
    let cell = window.max(8.0);
    let key = |p: [f64; 2]| ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
    let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
    for (k, f) in fb.iter().enumerate() {
        cells
            .entry(key([f.x as f64, f.y as f64]))
            .or_default()
            .push(k);
    }
    // The features of `fb` within `reach` of `q` whose descriptors are near `f`'s: (index, distance).
    let near = |f: &align::Feature, q: [f64; 2], reach: f64| -> Vec<(usize, u32)> {
        let (cx, cy) = key(q);
        let mut out = vec![];
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                for &k in cells.get(&(x, y)).map_or(&[][..], |v| &v[..]) {
                    let g = &fb[k];
                    if (g.x as f64 - q[0]).hypot(g.y as f64 - q[1]) <= reach {
                        let d = (0..4).map(|i| (f.desc[i] ^ g.desc[i]).count_ones()).sum();
                        if d <= FAR {
                            out.push((k, d));
                        }
                    }
                }
            }
        }
        out.sort_by_key(|&(k, d)| (d, k));
        out
    };
    // Where the device puts each feature, and the few most alike near there: (a, b, how far off, distance).
    let candidates: Vec<(usize, usize, [f64; 2], u32)> = fa
        .par_iter()
        .enumerate()
        .flat_map_iter(|(i, f)| {
            let q = predict([f.x as f64, f.y as f64]);
            let found = q.map_or(vec![], |q| near(f, q, window));
            found.into_iter().take(3).map(move |(k, d)| {
                let q = q.unwrap();
                (i, k, [fb[k].x as f64 - q[0], fb[k].y as f64 - q[1]], d)
            })
        })
        .collect();
    // The vote: how far off, in bins; the fullest 2 × 2 block of bins, weighed towards the device being right.
    let bin = (6.0 * scale).max(3.0);
    let slot = |o: [f64; 2]| ((o[0] / bin).floor() as i64, (o[1] / bin).floor() as i64);
    let mut votes: std::collections::HashMap<(i64, i64), f64> = Default::default();
    for c in &candidates {
        *votes.entry(slot(c.2)).or_default() += 1.0;
    }
    let block = |&(x, y): &(i64, i64)| -> f64 {
        let n: f64 = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .iter()
            .filter_map(|(dx, dy)| votes.get(&(x + dx, y + dy)))
            .sum();
        let off = ((x + 1) as f64 * bin).hypot((y + 1) as f64 * bin) / (window / 2.0);
        n * (-0.5 * off * off).exp()
    };
    let mut keys: Vec<(i64, i64)> = votes
        .keys()
        .flat_map(|&(x, y)| [(x, y), (x - 1, y), (x, y - 1), (x - 1, y - 1)])
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let best = keys
        .iter()
        .max_by(|a, b| block(a).total_cmp(&block(b)).then(b.cmp(a)))?;
    let middle = [(best.0 + 1) as f64 * bin, (best.1 + 1) as f64 * bin];
    let agreeing: Vec<(usize, usize, u32)> = candidates
        .iter()
        .filter(|c| (c.2[0] - middle[0]).hypot(c.2[1] - middle[1]) <= 1.5 * bin)
        .map(|c| (c.0, c.1, c.3))
        .collect();
    let first = align::homography(fa, fb, &one_to_one(agreeing), 3.0 * scale)?;
    // The matches near that homography, over the whole frame.
    let fine: Vec<(usize, usize, u32)> = fa
        .par_iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let q = align::apply(&first.h, [f.x as f64, f.y as f64]);
            let (k, d) = *near(f, q, (4.0 * scale).min(cell)).first()?;
            Some((i, k, d))
        })
        .collect();
    let m = one_to_one(fine);
    Some((align::homography(fa, fb, &m, 3.0 * scale)?, m))
}

/// Every pair's matches, as sensor positions.
pub fn link(inputs: &[Input], optics: &Optics) -> (Vec<Link>, Vec<f64>) {
    link_guided(inputs, optics, None)
}

/// `link`, with the device's word where it spoke: two frames it puts apart are not compared; two it puts over each
/// other are matched near where it says (`guided`), blind if that finds nothing, and by their places if that finds
/// nothing either (`places`: a room's edges, where the proxies hold no corner).
fn link_guided(inputs: &[Input], optics: &Optics, guide: Option<&Guide>) -> (Vec<Link>, Vec<f64>) {
    let feats: Vec<Vec<align::Feature>> = inputs
        .par_iter()
        .map(|f| align::features(&f.proxy, 2000))
        .collect();
    // Each frame's smaller pictures and its places, for the pairs that have no corners to hold.
    let placed: Vec<(places::Levels, Vec<[f64; 2]>)> = match guide {
        Some(_) => inputs
            .par_iter()
            .map(|f| (places::Levels::new(&f.proxy), places::corners(&f.proxy, 24)))
            .collect(),
        None => vec![],
    };
    let pairs: Vec<(usize, usize)> = (0..inputs.len())
        .flat_map(|i| (i + 1..inputs.len()).map(move |j| (i, j)))
        .collect();
    let found: Vec<Option<(Link, Option<f64>)>> = pairs
        .par_iter()
        .map(|&(i, j)| {
            let (pa, pb) = (&inputs[i].proxy, &inputs[j].proxy);
            let scale = (pa.w.max(pa.h) as f64 / 1600.0).max(0.5);
            let (si, sj) = (
                Sensor::new(pa.w, pa.h, optics),
                Sensor::new(pb.w, pb.h, optics),
            );
            let blind = || {
                let m = align::matches(&feats[i], &feats[j], 0.8);
                let a = align::homography(&feats[i], &feats[j], &m, 3.0 * scale)?;
                trusted(a.inliers, a.matches).then_some((a, m))
            };
            let said = guide.and_then(|g| Some((g, g.rotations[i]?, g.rotations[j]?)));
            let (a, m) = match said {
                Some((g, ri, rj)) => {
                    let turn = linalg::mul(&rj, &linalg::transpose(&ri));
                    let predict = |p: [f64; 2]| -> Option<[f64; 2]> {
                        let d = linalg::mulv(&turn, g.lens.ray(si.to_unit(p)));
                        Some(sj.to_pixel(g.lens.project(d, 1)?))
                    };
                    let window = REACH * g.lens.focal * sj.half_diag;
                    // Do they share anything, by the device? A grid of the first frame's points, put in the second.
                    let shared = (0..25).any(|k| {
                        let p = [
                            (k % 5) as f64 / 4.0 * (pa.w - 1) as f64,
                            (k / 5) as f64 / 4.0 * (pa.h - 1) as f64,
                        ];
                        predict(p).is_some_and(|q| sj.inside(q, -window))
                    });
                    if !shared {
                        return None;
                    }
                    let corners = guided(&feats[i], &feats[j], &predict, window, scale)
                        .filter(|(a, _)| trusted(a.inliers, a.matches))
                        .or_else(blind);
                    match corners {
                        Some(found) => found,
                        None => {
                            // No corners to hold: the frames' places, each as surely as it is known.
                            let ((la, at), (lb, _)) = (&placed[i], &placed[j]);
                            let found = places::pair(la, lb, at, &predict, window);
                            let kept = places::agreeing(&found, pa.w, pa.h);
                            if kept.len() < 12
                                || (kept.len() as f64) < 6.0 + 0.2 * found.len() as f64
                            {
                                return None;
                            }
                            let ray = |q: [f64; 2]| g.lens.ray(sj.to_unit(q));
                            let mut link = Link {
                                i,
                                j,
                                a: vec![],
                                b: vec![],
                                inliers: kept.len(),
                                known: vec![],
                            };
                            for p in &kept {
                                let here = ray(p.b);
                                let way = |d: [f64; 2]| {
                                    let to = ray([p.b[0] + d[0], p.b[1] + d[1]]);
                                    linalg::normalize(std::array::from_fn(|k| to[k] - here[k]))
                                };
                                link.a.push(si.to_unit(p.a));
                                link.b.push(sj.to_unit(p.b));
                                link.known.push(Known {
                                    ways: [way(p.axis), way(p.across())],
                                    weight: p.weight(),
                                });
                            }
                            return Some((link, None));
                        }
                    }
                }
                None => blind()?,
            };
            let mut link = Link {
                i,
                j,
                a: vec![],
                b: vec![],
                inliers: a.inliers,
                known: vec![],
            };
            for &(x, y) in &m {
                let (p, q) = (&feats[i][x], &feats[j][y]);
                let pp = align::apply(&a.h, [p.x as f64, p.y as f64]);
                if (pp[0] - q.x as f64).hypot(pp[1] - q.y as f64) >= 3.0 * scale {
                    continue;
                }
                let pa_ = [p.x as f64, p.y as f64];
                if let Some(qb) = align::refine(pa, pb, &a.h, pa_) {
                    link.a.push(si.to_unit(pa_));
                    link.b.push(sj.to_unit(qb));
                }
            }
            // The homography between sensor positions: Tⱼ · H · Tᵢ⁻¹.
            let t = |s: &Sensor| -> H {
                let k = 1.0 / s.half_diag;
                [
                    [k, 0.0, (0.5 - s.center[0]) * k],
                    [0.0, k, (0.5 - s.center[1]) * k],
                    [0.0, 0.0, 1.0],
                ]
            };
            let ti_inv: H = [
                [si.half_diag, 0.0, si.center[0] - 0.5],
                [0.0, si.half_diag, si.center[1] - 0.5],
                [0.0, 0.0, 1.0],
            ];
            let hn = linalg::mul(&t(&sj), &linalg::mul(&a.h, &ti_inv));
            Some((link, focal_from_homography(&hn)))
        })
        .collect();
    let mut links = vec![];
    let mut focals = vec![];
    for (l, f) in found.into_iter().flatten() {
        links.push(l);
        focals.extend(f);
    }
    (links, focals)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

/// The middle one of `v`: of an even number, the mean of the two in the middle.
fn middle(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    })
}

/// The frames that join the reference through trusted links, and a first rotation for each: a maximum
/// spanning tree by inlier count, grown from the reference, each new frame placed by Horn's absolute
/// orientation on the rays it shares with the frame it joins through. A frame that joins through its places
/// starts instead the device's turn (`said`, its rotations) from that frame: an edge's match says nothing of where
/// it is along the edge, which Horn's method would take for a place.
fn spanning(
    n: usize,
    reference: usize,
    links: &[Link],
    lens: &Lens,
    said: Option<&[Option<M3>]>,
) -> Vec<Option<M3>> {
    let mut rot: Vec<Option<M3>> = vec![None; n];
    rot[reference] = Some(linalg::I3);
    loop {
        let best = links
            .iter()
            .filter(|l| rot[l.i].is_some() != rot[l.j].is_some())
            .max_by_key(|l| l.inliers);
        let Some(l) = best else { break };
        let (known, new, pk, pn) = if rot[l.i].is_some() {
            (l.i, l.j, &l.a, &l.b)
        } else {
            (l.j, l.i, &l.b, &l.a)
        };
        let device = said.and_then(|s| Some((s[known]?, s[new]?)));
        if let (false, Some((sk, sn))) = (l.known.is_empty(), device) {
            let turn = linalg::mul(&sn, &linalg::transpose(&sk));
            rot[new] = Some(linalg::mul(&turn, &rot[known].unwrap()));
            continue;
        }
        let rk = linalg::transpose(&rot[known].unwrap());
        let w: Vec<V3> = pk.iter().map(|&u| linalg::mulv(&rk, lens.ray(u))).collect();
        let v: Vec<V3> = pn.iter().map(|&u| lens.ray(u)).collect();
        rot[new] = Some(linalg::absolute_orientation(&w, &v));
    }
    rot
}

/// The bundle adjustment's free parameters, laid out flat: three per frame other than the reference (a
/// rotation vector applied before the frame's starting rotation), log focal length, and k₁ when fitted.
struct Params<'a> {
    free: Vec<usize>,
    start: &'a [Option<M3>],
    fit_k1: bool,
    base: Lens,
}

impl Params<'_> {
    fn len(&self) -> usize {
        3 * self.free.len() + 1 + self.fit_k1 as usize
    }

    fn unpack(&self, x: &[f64]) -> (Vec<Option<M3>>, Lens) {
        let mut rot = self.start.to_vec();
        for (k, &i) in self.free.iter().enumerate() {
            let w = [x[3 * k], x[3 * k + 1], x[3 * k + 2]];
            rot[i] = Some(linalg::mul(&linalg::rodrigues(w), &self.start[i].unwrap()));
        }
        let mut lens = self.base.clone();
        let o = 3 * self.free.len();
        lens.focal = self.base.focal * x[o].exp();
        if self.fit_k1 {
            lens.k1 = x[o + 1];
        }
        (rot, lens)
    }
}

/// Matched rays' differences in world space, scaled by the focal length into (proxy) pixels: three values a
/// match. A match known more surely one way than the other (`Known`) gives its difference along each of its two
/// ways instead, as seen from the second frame and weighed by how surely it is known that way, and a zero.
fn residuals(links: &[Link], rot: &[Option<M3>], lens: &Lens, px: f64) -> Vec<f64> {
    links
        .par_iter()
        .flat_map_iter(|l| {
            let (ri, rj) = (
                linalg::transpose(&rot[l.i].unwrap()),
                linalg::transpose(&rot[l.j].unwrap()),
            );
            let s = lens.focal * px;
            let turn = linalg::mul(&rot[l.j].unwrap(), &ri);
            l.a.iter()
                .zip(&l.b)
                .enumerate()
                .flat_map(move |(k, (&a, &b))| {
                    if let Some(known) = l.known.get(k) {
                        let (p, q) = (linalg::mulv(&turn, lens.ray(a)), lens.ray(b));
                        let d: V3 = std::array::from_fn(|c| (p[c] - q[c]) * s);
                        return [
                            known.weight[0] * linalg::dot(d, known.ways[0]),
                            known.weight[1] * linalg::dot(d, known.ways[1]),
                            0.0,
                        ];
                    }
                    let (p, q) = (
                        linalg::mulv(&ri, lens.ray(a)),
                        linalg::mulv(&rj, lens.ray(b)),
                    );
                    [(p[0] - q[0]) * s, (p[1] - q[1]) * s, (p[2] - q[2]) * s]
                })
        })
        .collect()
}

/// Levenberg–Marquardt with a Huber loss (`delta` pixels) and a numerical Jacobian; returns the solved
/// rotations and lens. What the device said (`held`) follows the matches in the residuals, squared as it is:
/// Huber's loss is for matches that may be wrong.
fn adjust(
    links: &[Link],
    start: &[Option<M3>],
    reference: usize,
    lens: &Lens,
    px: f64,
    delta: f64,
    held: Option<&Held>,
) -> (Vec<Option<M3>>, Lens) {
    let p = Params {
        free: (0..start.len())
            .filter(|&i| i != reference && start[i].is_some())
            .collect(),
        start,
        fit_k1: lens.optics.distortion.is_empty(),
        base: lens.clone(),
    };
    let n = p.len();
    let mut x = vec![0.0; n];
    let matched: usize = links.iter().map(|l| l.a.len()).sum();
    let weights = |r: &[f64]| -> Vec<f64> {
        r.chunks(3)
            .enumerate()
            .map(|(k, c)| {
                let e = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
                if k >= matched || e < delta {
                    1.0
                } else {
                    delta / e
                }
            })
            .collect()
    };
    let cost = |r: &[f64], w: &[f64]| -> f64 {
        r.chunks(3)
            .zip(w)
            .map(|(c, w)| w * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]))
            .sum()
    };
    let eval = |x: &[f64]| {
        let (rot, lens) = p.unpack(x);
        let mut r = residuals(links, &rot, &lens, px);
        if let Some(h) = held {
            r.extend(h.residuals(&rot, &lens));
        }
        r
    };
    let mut lambda = 1e-3;
    let mut r = eval(&x);
    for _ in 0..60 {
        let w = weights(&r);
        let c0 = cost(&r, &w);
        let eps = 1e-6;
        let cols: Vec<Vec<f64>> = (0..n)
            .into_par_iter()
            .map(|k| {
                let mut xp = x.clone();
                xp[k] += eps;
                let rp = eval(&xp);
                rp.iter().zip(&r).map(|(a, b)| (a - b) / eps).collect()
            })
            .collect();
        let mut a = vec![vec![0.0; n]; n];
        let mut g = vec![0.0; n];
        for i in 0..n {
            for j in i..n {
                let s: f64 = cols[i]
                    .iter()
                    .zip(&cols[j])
                    .enumerate()
                    .map(|(m, (u, v))| w[m / 3] * u * v)
                    .sum();
                a[i][j] = s;
                a[j][i] = s;
            }
            g[i] = cols[i]
                .iter()
                .zip(&r)
                .enumerate()
                .map(|(m, (u, v))| w[m / 3] * u * v)
                .sum();
        }
        let mut improved = false;
        while lambda < 1e10 {
            let mut damped = a.clone();
            for i in 0..n {
                damped[i][i] += lambda * a[i][i].max(1e-9);
            }
            let Some(step) = linalg::solve(damped, g.iter().map(|v| -v).collect()) else {
                lambda *= 4.0;
                continue;
            };
            let xn: Vec<f64> = x.iter().zip(&step).map(|(a, b)| a + b).collect();
            let rn = eval(&xn);
            let c1 = cost(&rn, &w);
            if c1 < c0 {
                let gain = (c0 - c1) / c0.max(1e-30);
                x = xn;
                r = rn;
                lambda = (lambda / 3.0).max(1e-9);
                improved = gain > 1e-9;
                break;
            }
            lambda *= 4.0;
        }
        if !improved {
            break;
        }
    }
    p.unpack(&x)
}

/// Level the horizon: world rotated so that y is down — the normal of the plane the cameras' horizontal axes
/// lie in, signed by the cameras' own up — and z is the cameras' mean direction across it. `gravity` is down as
/// the device that took the frames measured it, when it did: then nothing is guessed from how they were held.
///
/// A view the device says is steeply down or up (a table from above, a ceiling) has no horizon in it, and laid
/// out about the vertical it is a ring around the pole, a full turn wide. It is faced instead (`faced`).
fn level(inputs: &[Input], rot: &[Option<M3>], reference: usize, gravity: Option<V3>) -> M3 {
    let mut s = vec![vec![0.0; 3]; 3];
    let (mut up_sum, mut fwd) = ([0.0; 3], [0.0; 3]);
    let mut count = 0;
    for (f, r) in inputs.iter().zip(rot) {
        let Some(r) = r else { continue };
        let rt = linalg::transpose(r);
        let up = [f.up[0], f.up[1], 0.0];
        let across = [-f.up[1], f.up[0], 0.0];
        let x = linalg::mulv(&rt, across);
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += x[i] * x[j];
            }
        }
        let u = linalg::mulv(&rt, up);
        let z = linalg::mulv(&rt, [0.0, 0.0, 1.0]);
        for k in 0..3 {
            up_sum[k] += u[k];
            fwd[k] += z[k];
        }
        count += 1;
    }
    if let Some(world) = gravity.and_then(|down| faced(rot, down, fwd, up_sum, count)) {
        return world;
    }
    let (vals, vecs) = linalg::symmetric_eigen(s);
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
    let spread = vals[order[1]] / vals[order[2]].max(1e-30);
    let mut up = if count >= 2 && spread > 0.01 {
        let k = order[0];
        [vecs[0][k], vecs[1][k], vecs[2][k]]
    } else {
        linalg::normalize(up_sum)
    };
    if linalg::dot(up, up_sum) < 0.0 {
        up = up.map(|v| -v);
    }
    let down = gravity.unwrap_or(up.map(|v| -v));
    let mut z = fwd;
    if linalg::norm(z) < 0.1 * count as f64 {
        z = linalg::mulv(
            &linalg::transpose(&rot[reference].unwrap()),
            [0.0, 0.0, 1.0],
        );
    }
    let along = linalg::dot(z, down);
    let mut z: V3 = std::array::from_fn(|k| z[k] - along * down[k]);
    if linalg::norm(z) < 1e-6 {
        // Every frame looks straight up or down: any level direction will do.
        let k = (0..3)
            .min_by(|&a, &b| down[a].abs().total_cmp(&down[b].abs()))
            .unwrap();
        let e: V3 = std::array::from_fn(|i| (i == k) as u8 as f64);
        let along = linalg::dot(e, down);
        z = std::array::from_fn(|i| e[i] - along * down[i]);
    }
    let z = linalg::normalize(z);
    let x = linalg::cross(down, z);
    [x, down, z]
}

/// The world for a view steeply down or up: z the frames' mean direction, y down in the pictures as they are
/// shown, along the frames' own rows or columns. None when the view is not steep (its middle within 60° of
/// level by `down`, the device's gravity), when it is wide (a frame looks more than 55° from the middle: a
/// sphere's worth of frames keeps its poles), or when the frames were held every which way about it.
///
/// Which way is up in such a picture is the device's guess (pointed at the floor it cannot tell, and its flag
/// may flip between frames): the frames' sensors say where the rows are, their flags only which of the four
/// ways round.
fn faced(rot: &[Option<M3>], down: V3, fwd: V3, up_sum: V3, count: usize) -> Option<M3> {
    if linalg::norm(fwd) < 0.5 * count as f64 {
        return None;
    }
    let z = linalg::normalize(fwd);
    if linalg::dot(z, down).abs() < 60f64.to_radians().sin() {
        return None;
    }
    let across = |v: V3| -> V3 {
        let along = linalg::dot(v, z);
        std::array::from_fn(|k| v[k] - along * z[k])
    };
    let mut rows = [0.0; 3];
    for r in rot.iter().flatten() {
        let rt = linalg::transpose(r);
        if linalg::dot(linalg::mulv(&rt, [0.0, 0.0, 1.0]), z) < 55f64.to_radians().cos() {
            return None;
        }
        let x = linalg::mulv(&rt, [1.0, 0.0, 0.0]);
        rows = std::array::from_fn(|k| rows[k] + x[k]);
    }
    let rows = across(rows);
    if linalg::norm(rows) < 0.5 * count as f64 {
        return None;
    }
    let e = linalg::normalize(rows);
    let f = linalg::cross(z, e);
    // Down in the picture: opposite the frames' own up, or the first of the four when they cancel.
    let want = across(up_sum).map(|v| -v);
    let y = [e, f, e.map(|v| -v), f.map(|v| -v)]
        .into_iter()
        .max_by(|a, b| linalg::dot(*a, want).total_cmp(&linalg::dot(*b, want)))
        .unwrap();
    Some([linalg::cross(y, z), y, z])
}

/// Sample a log-luminance proxy bilinearly at pixel position `p`.
fn sample_grey(g: &Grey, p: [f64; 2]) -> f32 {
    let (x0, y0) = (p[0].floor(), p[1].floor());
    let (fx, fy) = ((p[0] - x0) as f32, (p[1] - y0) as f32);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let top = g.at(x0, y0) * (1.0 - fx) + g.at(x0 + 1, y0) * fx;
    let bot = g.at(x0, y0 + 1) * (1.0 - fx) + g.at(x0 + 1, y0 + 1) * fx;
    top * (1.0 - fy) + bot * fy
}

/// Gains per frame and, when no profile gives it, the vignetting: log luminance sampled on a grid across every
/// trusted overlap, where both frames are well exposed and smooth, solved by iteratively reweighted least
/// squares. The reference's gain is 1; EXIF's exposure difference is a weak prior, so a frame whose overlaps
/// are all sky still lands near it.
fn exposure(inputs: &[Input], sol: &mut Solution) {
    let optics = &sol.lens.optics;
    let fit_vignette = optics.vignetting.is_empty();
    let free: Vec<usize> = (0..inputs.len())
        .filter(|&i| i != sol.reference && sol.rotations[i].is_some())
        .collect();
    let col = |i: usize| free.iter().position(|&k| k == i);
    let n = free.len() + if fit_vignette { 3 } else { 0 };
    if n == 0 {
        return;
    }
    // Rows: (coefficients, right-hand side).
    let mut rows: Vec<(Vec<f64>, f64)> = vec![];
    let lens = &sol.lens;
    let lo = (1.0f32 / 500.0).log2();
    let smooth = |g: &Grey, p: [f64; 2]| {
        let d = |a: [f64; 2], b: [f64; 2]| (sample_grey(g, a) - sample_grey(g, b)).abs();
        d([p[0] + 1.0, p[1]], [p[0] - 1.0, p[1]]) + d([p[0], p[1] + 1.0], [p[0], p[1] - 1.0]) < 0.15
    };
    for l in &sol.links {
        let (fi, fj) = (&inputs[l.i], &inputs[l.j]);
        let hi = fi.ceiling.min(fj.ceiling).log2();
        let (si, sj) = (
            Sensor::new(fi.proxy.w, fi.proxy.h, optics),
            Sensor::new(fj.proxy.w, fj.proxy.h, optics),
        );
        let (ri, rj) = (sol.rotations[l.i].unwrap(), sol.rotations[l.j].unwrap());
        let rit = linalg::transpose(&ri);
        let step = 6;
        for y in (3..fi.proxy.h - 3).step_by(step) {
            for x in (3..fi.proxy.w - 3).step_by(step) {
                let p = [x as f64, y as f64];
                let ua = si.to_unit(p);
                let d = linalg::mulv(&rit, lens.ray(ua));
                let Some(ub) = lens.project(linalg::mulv(&rj, d), 1) else {
                    continue;
                };
                let q = sj.to_pixel(ub);
                if !sj.inside(q, 3.0) {
                    continue;
                }
                let (ya, yb) = (sample_grey(&fi.proxy, p), sample_grey(&fj.proxy, q));
                if ya > hi || yb > hi || ya < lo || yb < lo {
                    continue;
                }
                if !smooth(&fi.proxy, p) || !smooth(&fj.proxy, q) {
                    continue;
                }
                let (ra, rb) = (ua[0].hypot(ua[1]), ub[0].hypot(ub[1]));
                // ya + gᵢ + v(ra) = yb + gⱼ + v(rb)
                let mut c = vec![0.0; n];
                if let Some(k) = col(l.i) {
                    c[k] += 1.0;
                }
                if let Some(k) = col(l.j) {
                    c[k] -= 1.0;
                }
                let mut rhs = (yb - ya) as f64;
                if fit_vignette {
                    let o = free.len();
                    let (a2, b2) = (ra * ra, rb * rb);
                    c[o] += a2 - b2;
                    c[o + 1] += a2 * a2 - b2 * b2;
                    c[o + 2] += a2 * a2 * a2 - b2 * b2 * b2;
                } else {
                    rhs -= lens.flatten(ra).log2() - lens.flatten(rb).log2();
                }
                rows.push((c, rhs));
            }
        }
    }
    let ref_light = inputs[sol.reference].light;
    let prior = |k: usize, i: usize| {
        let mut c = vec![0.0; n];
        c[k] = 1.0;
        (c, (ref_light / inputs[i].light).log2())
    };
    let priors: Vec<(Vec<f64>, f64)> = free.iter().enumerate().map(|(k, &i)| prior(k, i)).collect();
    let mut x = priors.iter().map(|p| p.1).collect::<Vec<_>>();
    x.resize(n, 0.0);
    for _ in 0..6 {
        let mut a = vec![vec![0.0; n]; n];
        let mut b = vec![0.0; n];
        let mut add = |c: &[f64], rhs: f64, w: f64| {
            for i in 0..n {
                if c[i] == 0.0 {
                    continue;
                }
                for j in 0..n {
                    a[i][j] += w * c[i] * c[j];
                }
                b[i] += w * c[i] * rhs;
            }
        };
        for (c, rhs) in &rows {
            let e = c.iter().zip(&x).map(|(u, v)| u * v).sum::<f64>() - rhs;
            let w = if e.abs() < 0.05 { 1.0 } else { 0.05 / e.abs() };
            add(c, *rhs, w);
        }
        for (c, rhs) in &priors {
            add(c, *rhs, 1.0);
        }
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += 1e-6;
        }
        match linalg::solve(a, b) {
            Some(v) => x = v,
            None => break,
        }
    }
    for (k, &i) in free.iter().enumerate() {
        sol.gains[i] = x[k].exp2();
    }
    if fit_vignette {
        let o = free.len();
        sol.lens.vignette = [x[o], x[o + 1], x[o + 2]];
    }
}

/// One place two frames both see, on their small pictures: the frames, where the place is in each (its small
/// picture's pixels), and how far from the lens's middle (the vignetting's radius).
struct Shared {
    i: usize,
    j: usize,
    p: [f64; 2],
    q: [f64; 2],
    ra: f64,
    rb: f64,
}

/// The places frames share, by where the solve put them: for every two placed frames `pair` wants, about `each`
/// points over the first's small picture (`dims`, each frame's), kept where the second sees them too. In the
/// frames' order, then row by row.
fn shared(
    sol: &Solution,
    dims: &[(usize, usize)],
    pair: &(dyn Fn(usize, usize) -> bool + Sync),
    each: usize,
) -> Vec<Shared> {
    let (lens, optics) = (&sol.lens, &sol.lens.optics);
    let pairs: Vec<(usize, usize)> = (0..dims.len())
        .flat_map(|i| (i + 1..dims.len()).map(move |j| (i, j)))
        .filter(|&(i, j)| sol.rotations[i].is_some() && sol.rotations[j].is_some() && pair(i, j))
        .collect();
    pairs
        .into_par_iter()
        .flat_map_iter(|(i, j)| {
            let (si, sj) = (
                Sensor::new(dims[i].0, dims[i].1, optics),
                Sensor::new(dims[j].0, dims[j].1, optics),
            );
            let (ri, rj) = (sol.rotations[i].unwrap(), sol.rotations[j].unwrap());
            let rit = linalg::transpose(&ri);
            let step = (((si.w * si.h) as f64 / each as f64).sqrt() as usize).max(1);
            let mut out = vec![];
            for y in (step / 2..si.h).step_by(step) {
                for x in (step / 2..si.w).step_by(step) {
                    let p = [x as f64, y as f64];
                    let ua = si.to_unit(p);
                    let d = linalg::mulv(&rit, lens.ray(ua));
                    let Some(ub) = lens.project(linalg::mulv(&rj, d), 1) else {
                        continue;
                    };
                    let q = sj.to_pixel(ub);
                    if !sj.inside(q, 0.0) {
                        continue;
                    }
                    out.push(Shared {
                        i,
                        j,
                        p,
                        q,
                        ra: ua[0].hypot(ua[1]),
                        rb: ub[0].hypot(ub[1]),
                    });
                }
            }
            out
        })
        .collect()
}

/// Each frame an offset, from what pairs of frames differ by. A row `(a, b, d)` says x[a] − x[b] = d; `free` are
/// the frames whose offset is looked for, the others keep theirs. Least squares twelve times over, each row
/// weighed by how near the fit before it is (Cauchy's weight; its scale the middle error's size, 1.4826 times
/// the median, held between 0.04 and 0.15 of a natural log), so that the fit settles on what most places say and
/// a thing that moved, or a place two frames do not quite share, pulls it little (Holland and Welsch, "Robust
/// regression using iteratively reweighted least-squares", Communications in Statistics 6, 1977). Each offset is
/// held faintly where it was: a frame with no row keeps it.
fn settle(x: &mut [f64], free: &[usize], rows: &[(usize, usize, f64)]) {
    let n = free.len();
    if n == 0 || rows.is_empty() {
        return;
    }
    let mut col = vec![usize::MAX; x.len()];
    for (k, &i) in free.iter().enumerate() {
        col[i] = k;
    }
    let (lo, hi) = (0.04 / std::f64::consts::LN_2, 0.15 / std::f64::consts::LN_2);
    for _ in 0..12 {
        let errors: Vec<f64> = rows.iter().map(|&(a, b, d)| x[a] - x[b] - d).collect();
        let scale = middle(errors.iter().map(|e| e.abs()).collect())
            .map_or(lo, |m| (1.4826 * m).clamp(lo, hi));
        let mut m = vec![vec![0.0; n]; n];
        let mut v = vec![0.0; n];
        for (&(a, b, d), e) in rows.iter().zip(&errors) {
            let w = 1.0 / (1.0 + (e / scale) * (e / scale));
            let (ca, cb) = (col[a], col[b]);
            // What a frame that keeps its offset says goes to the right-hand side.
            let rhs = d - if ca == usize::MAX { x[a] } else { 0.0 }
                + if cb == usize::MAX { x[b] } else { 0.0 };
            if ca != usize::MAX {
                m[ca][ca] += w;
                v[ca] += w * rhs;
            }
            if cb != usize::MAX {
                m[cb][cb] += w;
                v[cb] -= w * rhs;
            }
            if ca != usize::MAX && cb != usize::MAX {
                m[ca][cb] -= w;
                m[cb][ca] -= w;
            }
        }
        for (k, &i) in free.iter().enumerate() {
            m[k][k] += 1e-6;
            v[k] += 1e-6 * x[i];
        }
        match linalg::solve(m, v) {
            Some(found) => free.iter().zip(found).for_each(|(&i, f)| x[i] = f),
            None => break,
        }
    }
}

/// The gains of the frames no matches join (`placed`). `exposure`'s rows are of matched pairs, so such a frame
/// had none and kept the gain its settings give it; but the settings do not say that the light changed, and a
/// frame taken when a lamp had dimmed stayed a darker patch in the picture. It stands where the device said, so
/// what it shares with its neighbours is known to a degree or two: its gain is found there, on the proxies
/// averaged to `Small::LONG` across (a pixel a sixth of a degree for a phone's main camera), by `settle`, which
/// looks for what most of those places say. The other frames' gains and the vignetting stay as `exposure` found
/// them.
fn unmatched(inputs: &[Input], sol: &mut Solution) {
    let free: Vec<usize> = sol
        .placed
        .iter()
        .copied()
        .filter(|&i| sol.rotations[i].is_some() && i != sol.reference)
        .collect();
    if free.is_empty() {
        return;
    }
    let is_free = |i: usize| free.contains(&i);
    let smalls: Vec<Grey> = inputs
        .iter()
        .map(|f| {
            averaged(
                &f.proxy,
                f.proxy.w.max(f.proxy.h).div_ceil(Small::LONG).max(1),
            )
        })
        .collect();
    let dims: Vec<(usize, usize)> = smalls.iter().map(|g| (g.w, g.h)).collect();
    let lens = &sol.lens;
    let lo = (1.0f32 / 500.0).log2();
    let rows: Vec<(usize, usize, f64)> = shared(sol, &dims, &|i, j| is_free(i) || is_free(j), 2500)
        .iter()
        .filter_map(|s| {
            let hi = inputs[s.i].ceiling.min(inputs[s.j].ceiling).log2();
            let (ya, yb) = (
                sample_grey(&smalls[s.i], s.p),
                sample_grey(&smalls[s.j], s.q),
            );
            if ya > hi || yb > hi || ya < lo || yb < lo {
                return None;
            }
            // ya + gᵢ + v(ra) = yb + gⱼ + v(rb)
            Some((
                s.i,
                s.j,
                (yb as f64 + lens.flatten(s.rb).log2()) - (ya as f64 + lens.flatten(s.ra).log2()),
            ))
        })
        .collect();
    let mut x: Vec<f64> = sol.gains.iter().map(|g| g.log2()).collect();
    // A first word for each, twice over (two such frames may share most of what they see with each other): the
    // middle one of what its places say, the others as they stand. `settle` starts near, however far the light
    // went.
    for _ in 0..2 {
        for &k in &free {
            let said: Vec<f64> = rows
                .iter()
                .filter_map(|&(a, b, d)| match (a == k, b == k) {
                    (true, false) => Some(d + x[b]),
                    (false, true) => Some(x[a] - d),
                    _ => None,
                })
                .collect();
            if let Some(m) = middle(said) {
                x[k] = m;
            }
        }
    }
    settle(&mut x, &free, &rows);
    for &i in &free {
        sol.gains[i] = x[i].exp2();
    }
}

/// Each frame's colour: one more gain for each of red, green and blue, where every placed frame came with its
/// small picture (`Input::colour`). A gain is one number for the three; the light that changed between two
/// frames (a screen lighting a room, the sun behind a cloud) changed colour too, and the frame taken then was
/// left a patch of another colour. Fitted on what the gains and the vignetting leave at the places frames share,
/// for each of the three by `settle`, from no colour at all; the middle one of each keeps none. (A gain an
/// image, no image the reference: Brown and Lowe, §6.)
fn colours(inputs: &[Input], sol: &mut Solution) {
    let placed = |i: usize| sol.rotations[i].is_some();
    let all: Vec<usize> = (0..inputs.len()).filter(|&i| placed(i)).collect();
    if all.len() < 2 || all.iter().any(|&i| inputs[i].colour.is_none()) {
        return;
    }
    let small = |i: usize| inputs[i].colour.as_ref().unwrap();
    let dims: Vec<(usize, usize)> = inputs
        .iter()
        .map(|f| f.colour.as_ref().map_or((0, 0), |c| (c.w, c.h)))
        .collect();
    let lens = &sol.lens;
    let lo = 1.0f32 / 500.0;
    // For each place, what the two frames' gains and vignetting leave between them, red, green and blue.
    let left: Vec<(usize, usize, [f64; 3])> = shared(sol, &dims, &|_, _| true, 2500)
        .iter()
        .filter_map(|s| {
            let hi = inputs[s.i].ceiling.min(inputs[s.j].ceiling);
            let (a, b) = (small(s.i).at(s.p), small(s.j).at(s.q));
            let dark = |c: [f32; 3]| c[0].min(c[1]).min(c[2]) < lo;
            let bright = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0 > hi;
            if dark(a) || dark(b) || bright(a) || bright(b) {
                return None;
            }
            let model = (sol.gains[s.j].log2() + lens.flatten(s.rb).log2())
                - (sol.gains[s.i].log2() + lens.flatten(s.ra).log2());
            Some((
                s.i,
                s.j,
                std::array::from_fn(|c| (b[c] as f64).log2() - (a[c] as f64).log2() + model),
            ))
        })
        .collect();
    for c in 0..3 {
        let rows: Vec<(usize, usize, f64)> = left.iter().map(|&(i, j, d)| (i, j, d[c])).collect();
        let mut x = vec![0.0; inputs.len()];
        settle(&mut x, &all, &rows);
        let m = middle(all.iter().map(|&i| x[i]).collect()).unwrap_or(0.0);
        for &i in &all {
            sol.colours[i][c] = (x[i] - m).exp2();
        }
    }
}

/// Solve a panorama: matches, focal length, rotations, the level horizon, the exposure. `focal` is a starting
/// focal length in half-diagonals for when the homographies give none (from EXIF, say).
pub fn solve(inputs: &[Input], optics: &Optics, focal: Option<f64>) -> Result<Solution, String> {
    solve_primed(inputs, optics, focal, None)
}

/// `solve`, with what the device that took the frames said of them: matches are looked for where it puts the
/// frames over each other (`guided`), a frame that matches nothing stands where it said, the others are held
/// loosely to it, the focal length starts from its own, and the horizon is level by the gravity it measured.
pub fn solve_primed(
    inputs: &[Input],
    optics: &Optics,
    focal: Option<f64>,
    priors: Option<&Priors>,
) -> Result<Solution, String> {
    if inputs.len() < 2 {
        return Err("a panorama needs two frames".into());
    }
    if priors.is_some_and(|p| p.rotations.len() != inputs.len()) {
        return Err("the device's rotations are not one a frame".into());
    }
    let said = |i: usize| priors.is_some_and(|p| p.rotations[i].is_some());
    // The device's rotations guide the matching where it also says what its lens is (or the caller does).
    let guide = priors.and_then(|p| {
        let known = p.focal.map(|f| f.0).or(focal).filter(|f| *f > 0.0)?;
        Some(Guide {
            rotations: &p.rotations,
            lens: Lens {
                optics: optics.clone(),
                focal: known,
                k1: 0.0,
                vignette: [0.0; 3],
            },
        })
    });
    let (links, focals) = link_guided(inputs, optics, guide.as_ref());
    if links.is_empty() && (0..inputs.len()).filter(|&i| said(i)).count() < 2 {
        return Err("no two frames overlap".into());
    }
    let mut score = vec![0usize; inputs.len()];
    for l in &links {
        score[l.i] += l.inliers;
        score[l.j] += l.inliers;
    }
    // The reference is the best joined frame; with a device's word, the best joined of those it placed, since
    // the others are placed against it.
    let best = |among: &dyn Fn(usize) -> bool| {
        (0..inputs.len())
            .filter(|&i| among(i))
            .max_by_key(|&i| score[i])
    };
    let reference = best(&|i| said(i) && (score[i] > 0 || links.is_empty()))
        .or(best(&|_| true))
        .unwrap();
    // Residuals in the reference proxy's pixels.
    let half = |w: usize, h: usize| Sensor::new(w, h, optics).half_diag;
    let px = half(inputs[reference].proxy.w, inputs[reference].proxy.h);
    let full = half(inputs[reference].w, inputs[reference].h);
    let held = priors.and_then(|p| Held::new(p, reference, px / full));
    let focal0 = held
        .as_ref()
        .and_then(|h| h.focal)
        .map(|f| f.0)
        .or(median(focals))
        .or(focal)
        .unwrap_or(1.5);
    let lens = Lens {
        optics: optics.clone(),
        focal: focal0,
        k1: 0.0,
        vignette: [0.0; 3],
    };
    let mut start = spanning(
        inputs.len(),
        reference,
        &links,
        &lens,
        priors.map(|p| &p.rotations[..]),
    );
    // What joins nothing stands where the device said.
    let mut placed = vec![];
    if let Some(h) = &held {
        for (i, s) in start.iter_mut().enumerate() {
            if s.is_none() && h.absolute[i].is_some() {
                *s = h.absolute[i];
                placed.push(i);
            }
        }
    }
    let links: Vec<Link> = links
        .into_iter()
        .filter(|l| start[l.i].is_some() && start[l.j].is_some())
        .collect();
    let (rot, lens) = adjust(&links, &start, reference, &lens, px, 2.0, held.as_ref());
    // Drop what the first adjustment shows to be wrong, then adjust again on the rest.
    let mut kept = links.clone();
    for l in kept.iter_mut() {
        let r = residuals(std::slice::from_ref(l), &rot, &lens, px);
        let keep: Vec<bool> = r
            .chunks(3)
            .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() < 3.0)
            .collect();
        let mut k = keep.iter();
        l.a.retain(|_| *k.next().unwrap());
        let mut k = keep.iter();
        l.b.retain(|_| *k.next().unwrap());
        let mut k = keep.iter();
        l.known.retain(|_| *k.next().unwrap());
    }
    kept.retain(|l| l.a.len() >= 8);
    let (rot, lens) = adjust(&kept, &rot, reference, &lens, px, 1.0, held.as_ref());
    let r = residuals(&kept, &rot, &lens, px);
    let rms = (r.iter().map(|v| v * v).sum::<f64>() / (r.len() / 3).max(1) as f64).sqrt();
    // Down as the device measured it, seen from each frame it placed and brought back to the solver's world.
    let gravity = priors.filter(|_| held.is_some()).and_then(|p| {
        let mut sum = [0.0; 3];
        for (r, q) in rot.iter().zip(&p.rotations) {
            if let (Some(r), Some(q)) = (r, q) {
                let d = linalg::mulv(&linalg::transpose(r), linalg::mulv(q, [0.0, 0.0, -1.0]));
                sum = std::array::from_fn(|k| sum[k] + d[k]);
            }
        }
        (linalg::norm(sum) > 1e-9).then(|| linalg::normalize(sum))
    });
    let w = level(inputs, &rot, reference, gravity);
    let wt = linalg::transpose(&w);
    let rotations = rot
        .iter()
        .map(|r| r.map(|r| linalg::mul(&r, &wt)))
        .collect();
    let mut sol = Solution {
        lens,
        rotations,
        gains: vec![1.0; inputs.len()],
        colours: vec![[1.0; 3]; inputs.len()],
        reference,
        links: kept,
        rms,
        focal_initial: focal0,
        placed,
    };
    exposure(inputs, &mut sol);
    unmatched(inputs, &mut sol);
    colours(inputs, &mut sol);
    Ok(sol)
}

/// Where the panorama lies on its projection's plane, and at what resolution.
#[derive(Clone, Debug)]
pub struct Layout {
    pub projection: Projection,
    /// Canvas pixels per plane unit (radian, or tangent).
    pub scale: f64,
    /// The plane position of the canvas's top-left corner.
    pub origin: [f64; 2],
    pub w: usize,
    pub h: usize,
    /// The canvas is a full turn: its left and right edges meet.
    pub wrap: bool,
    /// Bands of the multi-band blend; the canvas's sizes are multiples of 2^levels.
    pub levels: usize,
}

impl Layout {
    fn direction(&self, x: f64, y: f64) -> V3 {
        self.projection.inverse([
            self.origin[0] + (x + 0.5) / self.scale,
            self.origin[1] + (y + 0.5) / self.scale,
        ])
    }
}

/// World directions a frame sees on an `n × n` grid that includes its edges.
fn frame_directions(lens: &Lens, r: &M3, s: &Sensor, n: usize) -> Vec<V3> {
    let rt = linalg::transpose(r);
    (0..n * n)
        .map(|k| {
            let (i, j) = (
                (k % n) as f64 / (n - 1) as f64,
                (k / n) as f64 / (n - 1) as f64,
            );
            let p = [i * (s.w as f64 - 1.0) - 0.0, j * (s.h as f64 - 1.0) - 0.0];
            linalg::mulv(&rt, lens.ray(s.to_unit(p)))
        })
        .collect()
}

/// Whether a frame sees the world direction `d`.
/// A frame's outermost pixels are left out of a stitch: a demosaic has no neighbours there to make their colour
/// from, and a row of them inside the panorama shows as a line.
const EDGE: f64 = 2.0;

fn sees(lens: &Lens, r: &M3, s: &Sensor, d: V3) -> bool {
    lens.project(linalg::mulv(r, d), 1)
        .is_some_and(|u| s.inside(s.to_pixel(u), EDGE))
}

fn round_up(v: usize, m: usize) -> usize {
    v.div_ceil(m) * m
}

/// How far from the picture's middle, across and up, a frame may reach for the picture to be drawn flat when that
/// is asked for (`flat_reach`, `own::Shape::straight`), in degrees: what Tonalité for iPhone's own merge allows
/// (`stitch::projections`; beyond it, only with the far edges cut), so a capture the phone draws with its straight lines straight can be drawn so here. A
/// flat picture stretches by 1 / cos² of that angle at its edge: three times at 55°.
pub const FLAT_REACH: f64 = 55.0;

/// The furthest any frame reaches from the picture's middle (the world's z), across or up, in degrees: what a flat
/// picture of them stretches by. Infinite where a frame sees behind the middle, which no flat picture holds.
pub fn flat_reach(sol: &Solution, sizes: &[(usize, usize)]) -> f64 {
    let lens = &sol.lens;
    let mut reach = 0.0f64;
    for (i, r) in sol.rotations.iter().enumerate() {
        let Some(r) = r else { continue };
        let (w, h) = sizes[i];
        for d in frame_directions(lens, r, &Sensor::new(w, h, &lens.optics), 33) {
            if d[2] <= 0.0 {
                return f64::INFINITY;
            }
            reach = reach.max((d[0].abs().max(d[1].abs()) / d[2]).atan());
        }
    }
    reach.to_degrees()
}

/// Choose the projection (when not given), the plane's extent and the canvas's size. `scale` 1 keeps the
/// reference frame's full resolution at the panorama's centre. `sphere` asks for the whole sphere whatever the
/// frames cover — an HDRI's 2 : 1 equirectangular canvas, uncovered directions black.
///
/// The projection chosen is flat (straight lines stay straight) while the frames cover under 100° across and
/// under 100° up; wider, a cylinder (verticals stay straight, other lines bow) up to 65° above and below level; a
/// sphere beyond. A wider picture is drawn flat where that is asked for (`Some(Projection::Rectilinear)`; the
/// owner, 2026-12-23: "Keep straight lines, more memory, more storage", as a choice), which `flat_reach` says the
/// cost of.
pub fn layout(
    sol: &Solution,
    sizes: &[(usize, usize)],
    projection: Option<Projection>,
    scale: f64,
    max_pixels: usize,
    sphere: bool,
) -> Result<Layout, String> {
    let lens = &sol.lens;
    let frames: Vec<(usize, Sensor, M3)> = sol
        .rotations
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (w, h) = sizes[i];
            r.map(|r| (i, Sensor::new(w, h, &lens.optics), r))
        })
        .collect();
    // Longitude coverage in 5° bins, latitude range, and whether a pole is in view.
    let mut bins = [false; 72];
    let (mut lat0, mut lat1) = (f64::MAX, f64::MIN);
    let mut poles = [false; 2];
    for (_, s, r) in &frames {
        let dirs = frame_directions(lens, r, s, 33);
        for row in dirs.chunks(33) {
            let lons: Vec<f64> = row.iter().map(|d| d[0].atan2(d[2])).collect();
            for w in lons.windows(2) {
                let (mut a, mut b) = (w[0], w[1]);
                if (b - a).abs() > std::f64::consts::PI {
                    // The row crosses ±180°: mark both ends.
                    if a > b {
                        std::mem::swap(&mut a, &mut b);
                    }
                    for (lo, hi) in [(-std::f64::consts::PI, a), (b, std::f64::consts::PI)] {
                        mark(&mut bins, lo, hi);
                    }
                } else {
                    mark(&mut bins, a.min(b), a.max(b));
                }
            }
        }
        for d in &dirs {
            let lat = d[1].atan2(d[0].hypot(d[2]));
            lat0 = lat0.min(lat);
            lat1 = lat1.max(lat);
        }
        for (k, pole) in [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0]].into_iter().enumerate() {
            if sees(lens, r, s, pole) {
                poles[k] = true;
            }
        }
    }
    if poles[0] {
        lat0 = -std::f64::consts::FRAC_PI_2;
    }
    if poles[1] {
        lat1 = std::f64::consts::FRAC_PI_2;
    }
    if sphere {
        poles = [true, true];
        lat0 = -std::f64::consts::FRAC_PI_2;
        lat1 = std::f64::consts::FRAC_PI_2;
    }
    let full_turn = sphere || bins.iter().all(|&b| b) || poles.iter().any(|&p| p);
    // The longitude range: everything but the widest uncovered gap.
    let (lon0, lon1) = if full_turn {
        (-std::f64::consts::PI, std::f64::consts::PI)
    } else {
        let mut best = (0, 0);
        for start in 0..72 {
            if bins[start] || !bins[(start + 71) % 72] {
                continue;
            }
            let len = (0..72).take_while(|k| !bins[(start + k) % 72]).count();
            if len > best.1 {
                best = (start, len);
            }
        }
        let bin = std::f64::consts::TAU / 72.0;
        let first = (best.0 + best.1) % 72;
        let lo = -std::f64::consts::PI + first as f64 * bin;
        (lo, lo + (72 - best.1) as f64 * bin)
    };
    let span = lon1 - lon0;
    let projection = if sphere {
        Some(Projection::Spherical)
    } else {
        projection
    };
    let projection = projection.unwrap_or(
        if span < 100f64.to_radians() && (lat1 - lat0) < 100f64.to_radians() && !full_turn {
            Projection::Rectilinear
        } else if !poles[0] && !poles[1] && lat0 > -65f64.to_radians() && lat1 < 65f64.to_radians()
        {
            Projection::Cylindrical
        } else {
            Projection::Spherical
        },
    );
    let unwrap = |a: f64| {
        let mut a = a;
        while a < lon0 {
            a += std::f64::consts::TAU;
        }
        while a >= lon0 + std::f64::consts::TAU {
            a -= std::f64::consts::TAU;
        }
        a
    };
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (_, s, r) in &frames {
        for d in frame_directions(lens, r, s, 33) {
            let Some(p) = projection.forward(d) else {
                return Err(format!(
                    "the frames cover too wide a field for a {projection:?} projection"
                ));
            };
            let px = if projection.wraps() {
                unwrap(p[0])
            } else {
                p[0]
            };
            x0 = x0.min(px);
            x1 = x1.max(px);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
    }
    if projection == Projection::Spherical {
        if poles[0] {
            y0 = -std::f64::consts::FRAC_PI_2;
        }
        if poles[1] {
            y1 = std::f64::consts::FRAC_PI_2;
        }
    }
    if projection.wraps() {
        x0 = x0.max(lon0);
        x1 = x1.min(lon0 + std::f64::consts::TAU);
    }
    let reference = sizes[sol.reference];
    let mut s = lens.focal * Sensor::new(reference.0, reference.1, &lens.optics).half_diag * scale;
    let small = frames
        .iter()
        .map(|(_, f, _)| f.w.min(f.h))
        .min()
        .unwrap_or(1) as f64
        * scale;
    let levels = ((small / 8.0).log2().floor() as usize).clamp(1, 7);
    let step = 1usize << levels;
    let wrap = projection.wraps() && full_turn;
    let (w, origin_x) = if wrap {
        // A sphere's canvas is exactly twice as wide as it is high, both multiples of the bands' step.
        let w = round_up(
            (std::f64::consts::TAU * s).round() as usize,
            if sphere { 2 * step } else { step },
        );
        s = w as f64 / std::f64::consts::TAU;
        (w, lon0)
    } else {
        let w = round_up(((x1 - x0) * s).ceil() as usize, step);
        (w, 0.5 * (x0 + x1) - 0.5 * w as f64 / s)
    };
    let h = if sphere {
        w / 2
    } else {
        round_up(((y1 - y0) * s).ceil() as usize, step)
    };
    let origin = [origin_x, 0.5 * (y0 + y1) - 0.5 * h as f64 / s];
    if w * h > max_pixels {
        return Err(format!(
            "the panorama would be {w} × {h} ({:.0} MP); a smaller scale would fit",
            (w * h) as f64 / 1e6
        ));
    }
    Ok(Layout {
        projection,
        scale: s,
        origin,
        w,
        h,
        wrap,
        levels,
    })
}

fn mark(bins: &mut [bool; 72], lo: f64, hi: f64) {
    let bin = std::f64::consts::TAU / 72.0;
    let a = (((lo + std::f64::consts::PI) / bin).floor() as usize).min(71);
    let b = (((hi + std::f64::consts::PI) / bin).floor() as usize).min(71);
    for v in &mut bins[a..=b] {
        *v = true;
    }
}

/// A frame's footprint on the canvas: pixels `x0..x1` (unwrapped: may run past the right edge of a full turn)
/// and `y0..y1`, multiples of 2^levels, padded so the blend's coarsest band sees past the frame's edge.
#[derive(Clone, Copy, Debug)]
struct Footprint {
    x0: isize,
    x1: isize,
    y0: usize,
    y1: usize,
    /// The footprint is the whole turn.
    ring: bool,
}

/// What a frame its cells were given to counts for over the others that see a pixel (`Canvas::assign`): more than
/// any difference between two frames' nearness, a cosine each.
const GIVEN: f32 = 8.0;

/// How far a frame's luminance may be outside what the frame a cell was given to shows about that cell, in
/// natural log units, before the frame is kept out of the blend there (`Canvas::cut`): several times what the
/// exposure solve leaves between frames that agree, and less than what moved shows.
const APART: f32 = 0.05;

/// Where a frame is kept out of the blend, on the seams' grid: the cells of its own rectangle (`x0`, `y0`, `w`
/// across) given to another frame from which it differs, something having moved between the two.
#[derive(Clone, Default)]
struct Apart {
    x0: usize,
    y0: usize,
    w: usize,
    cell: usize,
    cells: Vec<bool>,
}

impl Apart {
    /// Whether the canvas pixel (x, y) is in a cell the frame is kept out of.
    #[inline(always)]
    fn at(&self, x: usize, y: usize) -> bool {
        if self.cells.is_empty() {
            return false;
        }
        let (cx, cy) = (x / self.cell, y / self.cell);
        cx >= self.x0
            && cy >= self.y0
            && cx - self.x0 < self.w
            && self
                .cells
                .get((cy - self.y0) * self.w + cx - self.x0)
                .copied()
                .unwrap_or(false)
    }
}

/// Seams cut on a grid over the canvas (`Canvas::cut`): the frame each cell of `cell` pixels was given, -1 none.
struct Grid {
    cell: usize,
    w: usize,
    h: usize,
    labels: Vec<i16>,
}

impl Grid {
    /// How much of the canvas pixel (x, y) was given to frame `i`: of the four cells whose middles are around
    /// it, those given to `i`, bilinear. So a seam between two cells' frames runs between the cells' middles,
    /// straight or slanted, not in steps a cell wide.
    #[inline(always)]
    fn share(&self, i: usize, x: usize, y: usize) -> f32 {
        let (fx, fy) = (
            (x as f64 + 0.5) / self.cell as f64 - 0.5,
            (y as f64 + 0.5) / self.cell as f64 - 0.5,
        );
        let (x0, y0) = (
            (fx.floor() as i64).clamp(0, self.w as i64 - 1) as usize,
            (fy.floor() as i64).clamp(0, self.h as i64 - 1) as usize,
        );
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (
            (fx - x0 as f64).clamp(0.0, 1.0) as f32,
            (fy - y0 as f64).clamp(0.0, 1.0) as f32,
        );
        let at = |cx: usize, cy: usize| -> f32 {
            if self.labels[cy * self.w + cx] == i as i16 {
                1.0
            } else {
                0.0
            }
        };
        (at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx) * (1.0 - ty)
            + (at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx) * ty
    }
}

/// `g` with each `block` × `block` pixels averaged into one (what is left over at the right and the bottom is
/// left out).
fn averaged(g: &Grey, block: usize) -> Grey {
    if block <= 1 {
        return Grey {
            w: g.w,
            h: g.h,
            data: g.data.clone(),
        };
    }
    let (w, h) = ((g.w / block).max(1), (g.h / block).max(1));
    let data = (0..w * h)
        .map(|k| {
            let (bx, by) = (k % w, k / w);
            let (mut sum, mut n) = (0.0f32, 0.0f32);
            for y in (by * block..(by + 1) * block).take_while(|y| *y < g.h) {
                for x in (bx * block..(bx + 1) * block).take_while(|x| *x < g.w) {
                    sum += g.data[y * g.w + x];
                    n += 1.0;
                }
            }
            sum / n.max(1.0)
        })
        .collect();
    Grey { w, h, data }
}

/// Accumulates frames into a multi-band blend.
pub struct Canvas {
    pub layout: Layout,
    lens: Lens,
    rotations: Vec<Option<M3>>,
    gains: Vec<f64>,
    colours: Vec<[f64; 3]>,
    sizes: Vec<(usize, usize)>,
    feet: Vec<Option<Footprint>>,
    /// Per canvas pixel, the frame it comes from: the one whose optical axis is nearest, or the one the seams'
    /// cut gave it (`cut`); `u16::MAX` for none.
    best: Vec<u16>,
    /// Per frame, where the seams' cut keeps it out of the blend; empty before `cut`.
    apart: Vec<Apart>,
    bands: Bands,
}

impl Canvas {
    pub fn new(sol: &Solution, sizes: &[(usize, usize)], layout: Layout) -> Self {
        let lens = sol.lens.clone();
        let step = 1isize << layout.levels;
        let pad = 2 * step;
        let feet: Vec<Option<Footprint>> = sol
            .rotations
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let r = r.as_ref()?;
                let s = Sensor::new(sizes[i].0, sizes[i].1, &lens.optics);
                let dirs = frame_directions(&lens, r, &s, 33);
                let centre = layout
                    .projection
                    .forward(linalg::mulv(&linalg::transpose(r), [0.0, 0.0, 1.0]))?;
                let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for d in dirs {
                    let p = layout.projection.forward(d)?;
                    let mut x = p[0];
                    if layout.projection.wraps() {
                        // Unwrapped to lie within half a turn of the frame's centre.
                        x += std::f64::consts::TAU
                            * ((centre[0] - x) / std::f64::consts::TAU).round();
                    }
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(p[1]);
                    y1 = y1.max(p[1]);
                }
                let pole = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0]]
                    .into_iter()
                    .map(|d| sees(&lens, r, &s, d))
                    .collect::<Vec<_>>();
                let to = |v: f64, o: f64| ((v - o) * layout.scale) as isize;
                let mut fx0 = to(x0, layout.origin[0]) - pad;
                let mut fx1 = to(x1, layout.origin[0]) + 1 + pad;
                let mut fy0 = to(y0, layout.origin[1]) - pad;
                let mut fy1 = to(y1, layout.origin[1]) + 1 + pad;
                if pole[0] {
                    fy0 = 0;
                }
                if pole[1] {
                    fy1 = layout.h as isize;
                }
                fx0 = fx0.div_euclid(step) * step;
                fx1 = (fx1 + step - 1).div_euclid(step) * step;
                fy0 = fy0.div_euclid(step) * step;
                fy1 = (fy1 + step - 1).div_euclid(step) * step;
                let (fy0, fy1) = (fy0.max(0) as usize, (fy1.max(0) as usize).min(layout.h));
                let ring =
                    layout.wrap && (pole.iter().any(|&p| p) || fx1 - fx0 >= layout.w as isize);
                let (fx0, fx1) = if ring {
                    (0, layout.w as isize)
                } else if layout.wrap {
                    (fx0, fx1)
                } else {
                    (fx0.max(0), fx1.min(layout.w as isize))
                };
                (fx1 > fx0 && fy1 > fy0).then_some(Footprint {
                    x0: fx0,
                    x1: fx1,
                    y0: fy0,
                    y1: fy1,
                    ring,
                })
            })
            .collect();
        let (w, h) = (layout.w, layout.h);
        let bands = Bands::new(w, h, layout.levels, layout.wrap);
        let mut canvas = Self {
            layout,
            lens,
            rotations: sol.rotations.clone(),
            gains: sol.gains.clone(),
            colours: sol.colours.clone(),
            sizes: sizes.to_vec(),
            feet,
            best: vec![u16::MAX; w * h],
            apart: vec![],
            bands,
        };
        canvas.assign(None);
        canvas
    }

    /// Gives each canvas pixel its frame: of those that see it, the one whose optical axis is nearest; or, with
    /// seams cut on a grid, the one its cells were given, wherever that frame sees the pixel.
    fn assign(&mut self, grid: Option<&Grid>) {
        let (w, h) = (self.layout.w, self.layout.h);
        let (layout, lens, rotations, sizes) =
            (&self.layout, &self.lens, &self.rotations, &self.sizes);
        let best = &mut self.best;
        best.fill(u16::MAX);
        let mut score = vec![f32::MIN; w * h];
        for (i, f) in self.feet.iter().enumerate() {
            let (Some(f), Some(r)) = (f, rotations[i]) else {
                continue;
            };
            let s = Sensor::new(sizes[i].0, sizes[i].1, &lens.optics);
            best.par_chunks_mut(w)
                .zip(score.par_chunks_mut(w))
                .enumerate()
                .filter(|(y, _)| (f.y0..f.y1).contains(y))
                .for_each(|(y, (b, sc))| {
                    for x in f.x0..f.x1 {
                        let d = layout.direction(x as f64, y as f64);
                        let c = linalg::mulv(&r, d);
                        let Some(u) = lens.project(c, 1) else {
                            continue;
                        };
                        if !s.inside(s.to_pixel(u), EDGE) {
                            continue;
                        }
                        let xx = x.rem_euclid(w as isize) as usize;
                        // The cosine of the angle from the frame's axis, 1 at most: a frame its cells were given
                        // to comes before any that is merely nearer.
                        let mut v = c[2] as f32;
                        if let Some(g) = grid {
                            v += GIVEN * g.share(i, xx, y);
                        }
                        if v > sc[xx] {
                            sc[xx] = v;
                            b[xx] = i as u16;
                        }
                    }
                });
        }
    }

    /// Cuts the seams where the frames agree, so that what moved between two frames comes whole from one of them
    /// rather than in pieces from both: call it before the first `add`. The frames are seen through their
    /// proxies (`inputs`, as the solve saw them, each with its gain and its vignetting flattened) on a grid of at
    /// most `cells` cells over the canvas, laid one after another and each cut against what is laid
    /// (`seams::laid`); a frame its cells were given to then takes every pixel of them it sees, a seam running
    /// straight between the cells' middles, and the blend hides it as it hid the nearest frame's. What it says
    /// is what was done; `None` when `progress` (told the share done) stops it, the canvas as it was.
    ///
    /// The blend spreads each frame's coarse bands far past a seam, and a seam cut around what moved passes
    /// right beside it: the frame that saw it there would still shade the other's side of the seam. So where a
    /// frame differs from the frame a cell was given to by more than `APART`, and a cell around, it is kept out
    /// of the blend (`add`): its picture there is filled from its surroundings, as past its own edges. Not
    /// in the cells beside its own, so that the filled meets the real clear of the seam.
    ///
    /// The grid does not wrap: on a full turn the seams are cut everywhere but across the column where the
    /// canvas's two edges meet, where the frames on either side are given their cells without regard to each
    /// other, as by the nearest frame.
    pub fn cut(
        &mut self,
        inputs: &[Input],
        cells: usize,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<String> {
        let (w, h) = (self.layout.w, self.layout.h);
        let cell = (((w * h) as f64 / cells.max(1) as f64).sqrt().ceil() as usize).max(1);
        let (gw, gh) = (w.div_ceil(cell), h.div_ceil(cell));
        let looks: Vec<Look> = (0..self.feet.len())
            .into_par_iter()
            .map(|i| match inputs.get(i) {
                Some(input) => self.look(i, &input.proxy, cell, gw, gh),
                None => Look::default(),
            })
            .collect();
        if !progress(0.1) {
            return None;
        }
        let (labels, cost, shared) = seams::laid(&looks, gw, gh, progress)?;
        // Where each frame differs from the frame a cell was given to: where its luminance is outside what that
        // frame shows in the cell and the cells around it, or that frame's outside what it shows itself. An edge
        // a fraction of a cell off between the two is inside both, and is not taken for something that moved;
        // what moved is outside one or the other. Then a cell around, for its rim; but not beside the frame's
        // own cells, where its picture is left whole so that what it is filled with (smooth) meets what it is
        // (sharp) clear of the seam.
        let around = |l: &Look, x: usize, y: usize| -> Option<(f32, f32)> {
            let (mut low, mut high) = (f32::MAX, f32::MIN);
            for yy in y.saturating_sub(1)..=(y + 1).min(gh - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(gw - 1) {
                    if let Some(j) = l.index(xx, yy) {
                        low = low.min(l.value[j]);
                        high = high.max(l.value[j]);
                    }
                }
            }
            (low <= high).then_some((low, high))
        };
        let apart: Vec<Apart> = looks
            .par_iter()
            .enumerate()
            .map(|(i, look)| {
                let (lw, lh) = (look.w, look.h);
                let beside = |k: usize| {
                    let (u, v) = (k % lw, k / lw);
                    (v.saturating_sub(1)..=(v + 1).min(lh - 1)).flat_map(move |b| {
                        (u.saturating_sub(1)..=(u + 1).min(lw - 1)).map(move |a| b * lw + a)
                    })
                };
                let mut own = vec![false; lw * lh];
                let differs: Vec<bool> = (0..lw * lh)
                    .map(|k| {
                        let (x, y) = (look.x0 + k % lw, look.y0 + k / lw);
                        let given = labels[y * gw + x];
                        if look.inner[k] < 0.0 || given < 0 {
                            return false;
                        }
                        if given as usize == i {
                            own[k] = true;
                            return false;
                        }
                        let other = &looks[given as usize];
                        let (Some(j), Some(theirs), Some(mine)) =
                            (other.index(x, y), around(other, x, y), around(look, x, y))
                        else {
                            return false;
                        };
                        // Outside by `APART`, and by a quarter of what the cells around span besides: the top
                        // of something smaller than a cell reads higher or lower by where the cells fall on it.
                        let outside = |v: f32, (low, high): (f32, f32)| {
                            let slack = APART + 0.25 * (high - low);
                            v < low - slack || v > high + slack
                        };
                        outside(look.value[k], theirs) || outside(other.value[j], mine)
                    })
                    .collect();
                if !differs.iter().any(|d| *d) {
                    return Apart::default();
                }
                let cells = (0..lw * lh)
                    .map(|k| {
                        !own[k]
                            && look.inner[k] >= 0.0
                            && beside(k).any(|a| differs[a])
                            && !beside(k).any(|a| own[a])
                    })
                    .collect();
                Apart {
                    x0: look.x0,
                    y0: look.y0,
                    w: lw,
                    cell,
                    cells,
                }
            })
            .collect();
        let kept_out: usize = apart
            .iter()
            .map(|a| a.cells.iter().filter(|c| **c).count())
            .sum();
        drop(looks);
        // How many cells went to another frame than the nearest, at their middles.
        let moved = (0..gw * gh)
            .filter(|&k| {
                let (x, y) = (
                    ((k % gw) * cell + cell / 2).min(w - 1),
                    ((k / gw) * cell + cell / 2).min(h - 1),
                );
                let was = self.best[y * w + x];
                labels[k] >= 0 && was != u16::MAX && was != labels[k] as u16
            })
            .count();
        self.assign(Some(&Grid {
            cell,
            w: gw,
            h: gh,
            labels,
        }));
        self.apart = apart;
        Some(format!(
            "seams cut on a grid of {gw} × {gh} ({cell} px a cell), {shared} cells seen twice or more, cost {:.1}; {moved} cells from another frame than the nearest, {kept_out} of frames kept out of the blend where they differ from the frame given",
            cost as f64 / 1000.0
        ))
    }

    /// Frame `i` as the seams' grid sees it (`seams::Look`): for each cell whose middle it sees, the natural log
    /// of its luminance in the reference's radiance (its proxy, averaged to about a cell, with its gain and its
    /// vignetting flattened) and how far in from its edges the cell is.
    fn look(&self, i: usize, proxy: &Grey, cell: usize, gw: usize, gh: usize) -> Look {
        let (Some(f), Some(r)) = (self.feet[i], self.rotations[i]) else {
            return Look::default();
        };
        let (lay, lens) = (&self.layout, &self.lens);
        let across = |v: isize| v.clamp(0, lay.w as isize) as usize;
        // A frame that reaches past an edge of a full turn is on both sides of the canvas: its cells are looked
        // for across the whole width.
        let (x0, x1) = if f.ring || f.x0 < 0 || f.x1 > lay.w as isize {
            (0, gw)
        } else {
            (across(f.x0) / cell, across(f.x1).div_ceil(cell).min(gw))
        };
        let (y0, y1) = (f.y0 / cell, f.y1.div_ceil(cell).min(gh));
        if !(x0 < x1 && y0 < y1) || proxy.w == 0 || proxy.h == 0 {
            return Look::default();
        }
        let (lw, lh) = (x1 - x0, y1 - y0);
        let s = Sensor::new(self.sizes[i].0, self.sizes[i].1, &lens.optics);
        // Proxy pixels a frame pixel, and the proxy averaged so that a pixel of it is about a cell at the frame's
        // middle: a cell is `cell` canvas pixels, and the canvas has `scale` of them where the frame has its
        // focal length.
        let per = [proxy.w as f64 / s.w as f64, proxy.h as f64 / s.h as f64];
        let block = ((cell as f64 * lens.focal * s.half_diag / lay.scale * per[0]).round()
            as usize)
            .clamp(1, 32);
        let small = averaged(proxy, block);
        // The proxy's luminance is the mean of the three: so is what the frame's colour makes of it, nearly.
        let colour = self.colours[i];
        let gain = (self.gains[i] * (colour[0] + colour[1] + colour[2]) / 3.0).ln();
        let half = 0.5 * s.w.min(s.h) as f64;
        let mut look = Look {
            x0,
            y0,
            w: lw,
            h: lh,
            value: vec![0.0; lw * lh],
            inner: vec![-1.0; lw * lh],
            detail: vec![0.0; lw * lh],
            // No detail is read here, and so none is weighed.
            light: vec![0.0; lw * lh],
            // Nor is what a frame lost (each frame's light comes from its file, `Input::light`, and is brought to the
            // reference's by the solve).
            blown: vec![0.0; lw * lh],
            exposure: 0.0,
        };
        for v in 0..lh {
            let py = ((y0 + v) * cell + cell / 2).min(lay.h - 1);
            for u in 0..lw {
                let px = ((x0 + u) * cell + cell / 2).min(lay.w - 1);
                let c = linalg::mulv(&r, lay.direction(px as f64, py as f64));
                let Some(ug) = lens.project(c, 1) else {
                    continue;
                };
                let p = s.to_pixel(ug);
                if !s.inside(p, EDGE) {
                    continue;
                }
                let edge = p[0]
                    .min(s.w as f64 - 1.0 - p[0])
                    .min(p[1])
                    .min(s.h as f64 - 1.0 - p[1])
                    - EDGE;
                let log2 = sample_grey(
                    &small,
                    [
                        (p[0] + 0.5) * per[0] / block as f64 - 0.5,
                        (p[1] + 0.5) * per[1] / block as f64 - 0.5,
                    ],
                ) as f64;
                let k = v * lw + u;
                look.value[k] = (log2 * std::f64::consts::LN_2
                    + gain
                    + lens.flatten(ug[0].hypot(ug[1])).ln()) as f32;
                look.inner[k] = (edge / half).clamp(0.0, 1.0) as f32;
            }
        }
        look
    }

    /// Blend frame `i`: three floats a pixel at its full size, sensor orientation, white-balanced as the
    /// solve's proxies were.
    pub fn add(&mut self, i: usize, rgb: &[f32]) {
        let (Some(f), Some(r)) = (self.feet[i], self.rotations[i]) else {
            return;
        };
        let lay = &self.layout;
        let lens = &self.lens;
        let s = Sensor::new(self.sizes[i].0, self.sizes[i].1, &lens.optics);
        let (bw, bh) = ((f.x1 - f.x0) as usize, f.y1 - f.y0);
        let gain: [f32; 3] = std::array::from_fn(|c| (self.gains[i] * self.colours[i][c]) as f32);
        let mut val = Plane::new(bw, bh, 3);
        let mut alpha = Plane::new(bw, bh, 1);
        let mut mask = Plane::new(bw, bh, 1);
        let best = &self.best;
        let apart = self.apart.get(i);
        let sample = |p: [f64; 2], ch: usize| -> f32 {
            let x = p[0].clamp(0.0, s.w as f64 - 1.001);
            let y = p[1].clamp(0.0, s.h as f64 - 1.001);
            let (x0, y0) = (x.floor() as usize, y.floor() as usize);
            let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
            let v = |xx: usize, yy: usize| rgb[(yy * s.w + xx) * 3 + ch];
            let top = v(x0, y0) * (1.0 - fx) + v(x0 + 1, y0) * fx;
            let bot = v(x0, y0 + 1) * (1.0 - fx) + v(x0 + 1, y0 + 1) * fx;
            top * (1.0 - fy) + bot * fy
        };
        val.data
            .par_chunks_mut(bw * 3)
            .zip(alpha.data.par_chunks_mut(bw))
            .zip(mask.data.par_chunks_mut(bw))
            .enumerate()
            .for_each(|(y, ((v, a), m))| {
                let cy = f.y0 + y;
                for x in 0..bw {
                    let cx = f.x0 + x as isize;
                    let d = lay.direction(cx as f64, cy as f64);
                    let c = linalg::mulv(&r, d);
                    let Some(ug) = lens.project(c, 1) else {
                        continue;
                    };
                    let pg = s.to_pixel(ug);
                    if !s.inside(pg, EDGE) {
                        continue;
                    }
                    let xx = cx.rem_euclid(lay.w as isize) as usize;
                    let mine = best[cy * lay.w + xx] == i as u16;
                    // Kept out where the seams' cut found it apart from the frame the place was given to: filled
                    // from its surroundings instead (`blend::fill`), as where it sees nothing.
                    if !mine && apart.is_some_and(|a| a.at(xx, cy)) {
                        continue;
                    }
                    let flat = lens.flatten(ug[0].hypot(ug[1])) as f32;
                    for ch in 0..3 {
                        let p = if ch == 1 {
                            pg
                        } else {
                            s.to_pixel(lens.project(c, ch).unwrap_or(ug))
                        };
                        v[x * 3 + ch] = sample(p, ch) * flat * gain[ch];
                    }
                    a[x] = 1.0;
                    if mine {
                        m[x] = 1.0;
                    }
                }
            });
        self.bands.add(
            f.x0,
            f.y0,
            blend::fill(val, alpha, lay.levels, f.ring),
            mask,
            f.ring,
        );
    }

    /// Collapse the bands: the panorama, three floats a pixel, and which pixels any frame saw.
    pub fn finish(self) -> (Vec<f32>, Vec<bool>) {
        let mut r = self.bands.finish();
        let seen: Vec<bool> = self.best.iter().map(|&b| b != u16::MAX).collect();
        for (p, &s) in r.data.chunks_mut(3).zip(&seen) {
            if !s {
                p.fill(0.0);
            }
        }
        (r.data, seen)
    }
}
/// The largest axis-aligned rectangle every pixel of which some frame saw: `(x0, y0, x1, y1)`, exclusive at
/// the far end. Found on blocks of `block` pixels (a block counts only when all of it was seen), by the
/// largest rectangle under each row's histogram of covered heights.
pub fn largest_rectangle(
    seen: &[bool],
    w: usize,
    h: usize,
    block: usize,
) -> (usize, usize, usize, usize) {
    let (bw, bh) = (w / block, h / block);
    let full: Vec<bool> = (0..bw * bh)
        .into_par_iter()
        .map(|k| {
            let (bx, by) = (k % bw, k / bw);
            (0..block).all(|y| (0..block).all(|x| seen[(by * block + y) * w + bx * block + x]))
        })
        .collect();
    let mut heights = vec![0usize; bw];
    let mut best = (0usize, (0, 0, 0, 0));
    for by in 0..bh {
        for bx in 0..bw {
            heights[bx] = if full[by * bw + bx] {
                heights[bx] + 1
            } else {
                0
            };
        }
        let mut stack: Vec<usize> = vec![];
        for x in 0..=bw {
            let hx = if x < bw { heights[x] } else { 0 };
            while let Some(&top) = stack.last() {
                if heights[top] <= hx {
                    break;
                }
                stack.pop();
                let left = stack.last().map_or(0, |&l| l + 1);
                let area = heights[top] * (x - left);
                if area > best.0 {
                    best = (area, (left, by + 1 - heights[top], x, by + 1));
                }
            }
            stack.push(x);
        }
    }
    let (x0, y0, x1, y1) = best.1;
    (x0 * block, y0 * block, x1 * block, y1 * block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(mut s: u64) -> u64 {
        s = s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        for _ in 0..3 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
        }
        s
    }

    /// A scene on the sphere: discs of random size and grey scattered over it (a few per 3° cell, found by
    /// hashing the cell), the topmost wins, over a slow gradient — corners many and distinct, as `align`'s
    /// test card.
    fn radiance(d: V3) -> f32 {
        let lon = d[0].atan2(d[2]);
        let lat = d[1].atan2(d[0].hypot(d[2]));
        let cell = 3f64.to_radians();
        let (ci, cj) = ((lon / cell).floor() as i64, (lat / cell).floor() as i64);
        let u = |h: u64| (h % 10_000) as f64 / 10_000.0;
        let mut top = (0u64, 0.04 * (1.0 + 0.3 * lon.cos()) as f32);
        for j in cj - 1..=cj + 1 {
            for i in ci - 1..=ci + 1 {
                for k in 0..3u64 {
                    let h = hash(
                        (i as u64).wrapping_mul(1_000_003)
                            ^ (j as u64).wrapping_mul(7_919)
                            ^ (k << 40),
                    );
                    let (clon, clat) = ((i as f64 + u(h)) * cell, (j as f64 + u(hash(h))) * cell);
                    let c = [clat.cos() * clon.sin(), clat.sin(), clat.cos() * clon.cos()];
                    let r = (0.4 + 1.6 * u(hash(h ^ 1))).to_radians();
                    if linalg::dot(c, d) > r.cos() && h > top.0 {
                        top = (h, (0.03 + 0.8 * u(hash(h ^ 2))) as f32);
                    }
                }
            }
        }
        top.1
    }

    struct Truth {
        lens: Lens,
        rot: Vec<M3>,
        exposure: Vec<f64>,
        falloff: f64,
    }

    fn rot(yaw: f64, pitch: f64, roll: f64) -> M3 {
        // World → camera: undo the camera's yaw (about y), then pitch (about x), then roll (about z).
        let r = linalg::mul(
            &linalg::rodrigues([0.0, 0.0, roll.to_radians()]),
            &linalg::mul(
                &linalg::rodrigues([pitch.to_radians(), 0.0, 0.0]),
                &linalg::rodrigues([0.0, yaw.to_radians(), 0.0]),
            ),
        );
        linalg::transpose(&linalg::transpose(&r))
    }

    /// A scene that repeats: the same cross of two bars every 4° around and up, as tiles or windows do.
    fn lattice(d: V3) -> f32 {
        let lon = d[0].atan2(d[2]).to_degrees();
        let lat = d[1].atan2(d[0].hypot(d[2])).to_degrees();
        let (u, v) = (
            (lon / 4.0).rem_euclid(1.0) * 4.0,
            (lat / 4.0).rem_euclid(1.0) * 4.0,
        );
        let bar = |a: f64, b: f64| (0.8..2.4).contains(&a) && (1.3..1.9).contains(&b);
        if bar(u, v) || bar(v, u) { 0.5 } else { 0.08 }
    }

    /// Render frame `i` of the truth: luminance, supersampled 3 × 3.
    fn render(t: &Truth, i: usize, w: usize, h: usize) -> Vec<f32> {
        render_of(t, i, w, h, radiance)
    }

    fn render_of(t: &Truth, i: usize, w: usize, h: usize, radiance: fn(V3) -> f32) -> Vec<f32> {
        let s = Sensor::new(w, h, &t.lens.optics);
        let rt = linalg::transpose(&t.rot[i]);
        (0..w * h)
            .into_par_iter()
            .map(|k| {
                let (x, y) = ((k % w) as f64, (k / w) as f64);
                let mut sum = 0.0;
                for sy in 0..3 {
                    for sx in 0..3 {
                        let p = [x + (sx as f64 - 1.0) / 3.0, y + (sy as f64 - 1.0) / 3.0];
                        let u = s.to_unit(p);
                        let d = linalg::mulv(&rt, t.lens.ray(u));
                        let r2 = u[0] * u[0] + u[1] * u[1];
                        sum += radiance(d) as f64 * t.exposure[i] * (1.0 - t.falloff * r2);
                    }
                }
                (sum / 9.0) as f32
            })
            .collect()
    }

    fn truth() -> Truth {
        Truth {
            lens: Lens {
                optics: Optics {
                    center: [0.5, 0.5],
                    ..Default::default()
                },
                focal: 1.6,
                k1: -0.04,
                vignette: [0.0; 3],
            },
            rot: vec![
                rot(-36.0, 4.0, 0.0),
                rot(-12.0, -3.0, 0.0),
                rot(12.0, 2.0, 0.0),
                rot(36.0, -1.0, 0.0),
            ],
            exposure: vec![1.0, 0.5, 1.0, 2.0],
            falloff: 0.25,
        }
    }

    fn inputs(t: &Truth, w: usize, h: usize) -> (Vec<Input>, Vec<Vec<f32>>) {
        let frames: Vec<Vec<f32>> = (0..t.rot.len()).map(|i| render(t, i, w, h)).collect();
        let inputs = frames
            .iter()
            .enumerate()
            .map(|(i, f)| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, f.iter().copied()),
                up: [0.0, -1.0],
                light: t.exposure[i],
                ceiling: 0.6,
                colour: None,
            })
            .collect();
        (inputs, frames)
    }

    #[test]
    fn focal_length_from_a_rotation_homography() {
        let f = 1.7;
        let k: M3 = [[f, 0.0, 0.0], [0.0, f, 0.0], [0.0, 0.0, 1.0]];
        let ki: M3 = [[1.0 / f, 0.0, 0.0], [0.0, 1.0 / f, 0.0], [0.0, 0.0, 1.0]];
        let h = linalg::mul(&k, &linalg::mul(&rot(20.0, 5.0, 2.0), &ki));
        let got = focal_from_homography(&h).unwrap();
        assert!((got - f).abs() < 1e-6, "{got}");
    }

    /// Four frames of a known rig — turned 24° apart, pitched a little, with barrel distortion, vignetting and
    /// exposures two stops apart — solve to their focal length, relative rotations, gains and a level horizon.
    #[test]
    fn a_known_rig_is_recovered() {
        let t = truth();
        let (inputs, _) = inputs(&t, 720, 480);
        let sol = solve(&inputs, &t.lens.optics, None).expect("solved");
        eprintln!(
            "focal {:.4} (from {:.4}) k1 {:.4} rms {:.3} px, gains {:?}, vignette {:?}, ref {}",
            sol.lens.focal,
            sol.focal_initial,
            sol.lens.k1,
            sol.rms,
            sol.gains,
            sol.lens.vignette,
            sol.reference
        );
        assert!(sol.rotations.iter().all(|r| r.is_some()));
        assert!(
            (sol.lens.focal / t.lens.focal - 1.0).abs() < 0.01,
            "focal {}",
            sol.lens.focal
        );
        assert!((sol.lens.k1 - t.lens.k1).abs() < 0.01, "k1 {}", sol.lens.k1);
        assert!(sol.rms < 0.5, "rms {}", sol.rms);
        // Relative rotations, against the truth's, to 0.05°.
        let r = |v: &[Option<M3>], i: usize, j: usize| {
            linalg::mul(&v[j].unwrap(), &linalg::transpose(&v[i].unwrap()))
        };
        let tr: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        for (i, j) in [(0, 1), (1, 2), (2, 3), (0, 3)] {
            let d = linalg::mul(&r(&sol.rotations, i, j), &linalg::transpose(&r(&tr, i, j)));
            let angle = ((d[0][0] + d[1][1] + d[2][2] - 1.0) / 2.0)
                .clamp(-1.0, 1.0)
                .acos();
            assert!(
                angle.to_degrees() < 0.05,
                "{i}→{j}: {:.4}°",
                angle.to_degrees()
            );
        }
        // Gains into the reference's radiance.
        for i in 0..4 {
            let want = t.exposure[sol.reference] / t.exposure[i];
            assert!(
                (sol.gains[i] / want - 1.0).abs() < 0.02,
                "gain {i}: {} against {want}",
                sol.gains[i]
            );
        }
        // Level: the solved world's down is the truth's down (the rig had no roll).
        let q = linalg::mul(&linalg::transpose(&sol.rotations[0].unwrap()), &t.rot[0]);
        let down = linalg::mulv(&q, [0.0, 1.0, 0.0]);
        assert!(down[1] > 0.9998, "down {down:?}");
        // The fitted falloff flattens the truth's: 1 / (1 − 0.25 r²) at r = 0.8.
        let want = 1.0 / (1.0 - t.falloff * 0.64);
        let got = sol.lens.flatten(0.8);
        assert!(
            (got / want - 1.0).abs() < 0.02,
            "vignetting at 0.8: {got} against {want}"
        );
    }

    /// Stitch the truth's frames and compare the canvas with the scene's radiance, in the reference's
    /// exposure, wherever it is covered and away from disc edges: (median, p95) relative error.
    fn stitch_error(
        t: &Truth,
        w: usize,
        h: usize,
        projection: Projection,
    ) -> (Layout, f64, f64, Vec<bool>) {
        stitch_error_with(t, w, h, projection, false)
    }

    /// The same, the seams cut first where `cut`.
    fn stitch_error_with(
        t: &Truth,
        w: usize,
        h: usize,
        projection: Projection,
        cut: bool,
    ) -> (Layout, f64, f64, Vec<bool>) {
        let (inputs, frames) = inputs(t, w, h);
        let sol = solve(&inputs, &t.lens.optics, None).expect("solved");
        let sizes = vec![(w, h); t.rot.len()];
        let lay = layout(&sol, &sizes, Some(projection), 0.5, 50_000_000, false).unwrap();
        eprintln!("{lay:?}");
        let mut canvas = Canvas::new(&sol, &sizes, lay.clone());
        if cut {
            eprintln!("{}", canvas.cut(&inputs, 20_000, &|_| true).expect("cut"));
        }
        for (i, f) in frames.iter().enumerate() {
            let rgb: Vec<f32> = f.iter().flat_map(|&v| [v, v, v]).collect();
            canvas.add(i, &rgb);
        }
        let (img, seen) = canvas.finish();
        // The solved world differs from the truth's by a turn about the vertical; find it from frame 0.
        let q = linalg::mul(&linalg::transpose(&t.rot[0]), &sol.rotations[0].unwrap());
        let mut err = vec![];
        for y in (0..lay.h).step_by(3) {
            for x in (0..lay.w).step_by(3) {
                if !seen[y * lay.w + x] {
                    continue;
                }
                let at = |dx: f64, dy: f64| {
                    radiance(linalg::mulv(
                        &q,
                        lay.direction(x as f64 + dx, y as f64 + dy),
                    ))
                };
                let v = at(0.0, 0.0);
                if [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)]
                    .iter()
                    .any(|&(a, b)| (at(a, b) - v).abs() > 1e-6)
                {
                    continue;
                }
                let want = v as f64 * t.exposure[sol.reference];
                err.push((img[(y * lay.w + x) * 3 + 1] as f64 / want - 1.0).abs());
            }
        }
        err.sort_by(f64::total_cmp);
        assert!(err.len() > 1000);
        let (median, p95) = (err[err.len() / 2], err[err.len() * 95 / 100]);
        eprintln!("{} samples: median {median:.4}, p95 {p95:.4}", err.len());
        (lay, median, p95, seen)
    }

    /// The stitched canvas shows the scene's radiance, in the reference's exposure, wherever it is covered;
    /// the crop keeps only what was covered.
    #[test]
    fn the_blend_reproduces_the_scene() {
        let (lay, median, p95, seen) = stitch_error(&truth(), 720, 480, Projection::Cylindrical);
        assert!(!lay.wrap);
        assert!(median < 0.01 && p95 < 0.04, "median {median}, p95 {p95}");
        let (x0, y0, x1, y1) = largest_rectangle(&seen, lay.w, lay.h, 4);
        assert!((x1 - x0) * (y1 - y0) > lay.w * lay.h / 2);
        assert!((y0..y1).all(|y| (x0..x1).all(|x| seen[y * lay.w + x])));
    }

    /// A frame taken when the light had changed, which no match joins: 0.4 as bright as its neighbours for the
    /// same things and redder, with settings that say nothing of it. It stands by the device's word, a degree
    /// off; its gain and its colour are found on what it shares with them. Placed where it was, the canvas then
    /// shows the scene there as elsewhere, in red, green and blue; and the gains levelled are about their middle
    /// one, whichever frame is the reference.
    #[test]
    fn a_frame_taken_when_the_light_had_changed_is_brought_to_the_others() {
        let mut t = truth();
        t.exposure = vec![1.0; 4];
        t.falloff = 0.0;
        let (w, h) = (720, 480);
        let (odd, dim, tint) = (2usize, 0.4f32, [1.2f32, 1.0, 0.7]);
        let frames: Vec<Vec<f32>> = (0..4)
            .map(|i| {
                let k = if i == odd {
                    tint.map(|c| c * dim)
                } else {
                    [1.0; 3]
                };
                render(&t, i, w, h)
                    .iter()
                    .flat_map(|&v| [v * k[0], v * k[1], v * k[2]])
                    .collect()
            })
            .collect();
        let inputs: Vec<Input> = frames
            .iter()
            .map(|c| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, c.chunks(3).map(|c| (c[0] + c[1] + c[2]) / 3.0)),
                up: [0.0, -1.0],
                light: 1.0,
                ceiling: 0.6,
                colour: Some(Small::averaged(w, h, |k| {
                    [c[k * 3], c[k * 3 + 1], c[k * 3 + 2]]
                })),
            })
            .collect();
        let solved = |off: M3, reference: usize| {
            let mut sol = Solution {
                lens: t.lens.clone(),
                rotations: (0..4)
                    .map(|i| {
                        Some(if i == odd {
                            linalg::mul(&off, &t.rot[i])
                        } else {
                            t.rot[i]
                        })
                    })
                    .collect(),
                gains: vec![1.0; 4],
                colours: vec![[1.0; 3]; 4],
                reference,
                links: vec![],
                rms: 0.0,
                focal_initial: t.lens.focal,
                placed: vec![odd],
            };
            exposure(&inputs, &mut sol);
            unmatched(&inputs, &mut sol);
            colours(&inputs, &mut sol);
            sol
        };
        // What multiplies each frame's red, green and blue, against what would undo the light's change.
        let worst = |sol: &Solution| {
            (0..4)
                .flat_map(|i| (0..3).map(move |c| (i, c)))
                .map(|(i, c)| {
                    let want = if i == odd {
                        1.0 / (dim * tint[c]) as f64
                    } else {
                        1.0
                    };
                    (sol.gains[i] * sol.colours[i][c] / want - 1.0).abs()
                })
                .fold(0.0, f64::max)
        };
        let off = solved(rot(1.0, 0.5, 0.0), 1);
        eprintln!(
            "a degree off: gains {:?}, colours {:?}",
            off.gains, off.colours
        );
        assert!(worst(&off) < 0.06, "{}", worst(&off));
        let sol = solved(rot(0.0, 0.0, 0.0), 1);
        eprintln!(
            "where it was: gains {:?}, colours {:?}",
            sol.gains, sol.colours
        );
        assert!(worst(&sol) < 0.02, "{}", worst(&sol));

        let sizes = vec![(w, h); 4];
        let lay = layout(
            &sol,
            &sizes,
            Some(Projection::Cylindrical),
            0.5,
            50_000_000,
            false,
        )
        .unwrap();
        let mut canvas = Canvas::new(&sol, &sizes, lay.clone());
        for (i, f) in frames.iter().enumerate() {
            canvas.add(i, f);
        }
        let (img, seen) = canvas.finish();
        let mut err = vec![];
        for y in (0..lay.h).step_by(3) {
            for x in (0..lay.w).step_by(3) {
                if !seen[y * lay.w + x] {
                    continue;
                }
                let at = |dx: f64, dy: f64| radiance(lay.direction(x as f64 + dx, y as f64 + dy));
                let v = at(0.0, 0.0);
                if [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)]
                    .iter()
                    .any(|&(a, b)| (at(a, b) - v).abs() > 1e-6)
                {
                    continue;
                }
                for c in 0..3 {
                    err.push((img[(y * lay.w + x) * 3 + c] as f64 / v as f64 - 1.0).abs());
                }
            }
        }
        err.sort_by(f64::total_cmp);
        assert!(err.len() > 3000);
        let (median, p95) = (err[err.len() / 2], err[err.len() * 95 / 100]);
        eprintln!("{} values: median {median:.4}, p95 {p95:.4}", err.len());
        assert!(median < 0.01 && p95 < 0.04, "median {median}, p95 {p95}");

        // With the odd frame the reference, every other frame is brought down to it; levelled, they are not.
        let mut dark = solved(rot(0.0, 0.0, 0.0), 0);
        dark.gains = vec![0.4, 0.4, 1.0, 0.4];
        dark.level();
        assert!(
            dark.gains
                .iter()
                .zip([1.0, 1.0, 2.5, 1.0])
                .all(|(g, w)| (g / w - 1.0).abs() < 1e-12)
        );
    }

    /// Frames that agree everywhere are the scene as well with their seams cut as with the nearest frame's, and
    /// what is covered is the same.
    #[test]
    fn seams_cut_where_nothing_moved_leave_the_scene_as_it_is() {
        let (lay, median, p95, seen) =
            stitch_error_with(&truth(), 720, 480, Projection::Cylindrical, true);
        assert!(median < 0.01 && p95 < 0.04, "median {median}, p95 {p95}");
        let (_, _, _, nearest) = stitch_error(&truth(), 720, 480, Projection::Cylindrical);
        assert!(seen == nearest);
        assert!(seen.iter().filter(|s| **s).count() > lay.w * lay.h / 2);
    }

    /// Something that moved: a bright disc one frame saw and the next did not, right where the nearest frame
    /// changes from the one to the other. By the nearest frame the picture has half of it; with the seams cut it
    /// comes whole from one frame, and every pixel a frame saw still has one. A cut that is stopped leaves the
    /// canvas as it was.
    #[test]
    fn the_seams_are_cut_around_what_moved() {
        let t = truth();
        let (w, h) = (720, 480);
        let (inputs, mut frames) = inputs(&t, w, h);
        let sol = solve(&inputs, &t.lens.optics, None).expect("solved");
        let sizes = vec![(w, h); t.rot.len()];
        let lay = layout(
            &sol,
            &sizes,
            Some(Projection::Cylindrical),
            0.5,
            50_000_000,
            false,
        )
        .unwrap();
        let nearest = Canvas::new(&sol, &sizes, lay.clone());
        // Where the nearest frame changes between frames 1 and 2, in the middle row.
        let y = lay.h / 2;
        let x = (1..lay.w)
            .find(|&x| {
                let (a, b) = (nearest.best[y * lay.w + x - 1], nearest.best[y * lay.w + x]);
                (a, b) == (1, 2) || (a, b) == (2, 1)
            })
            .expect("frames 1 and 2 meet in the middle row");
        let middle = lay.direction(x as f64, y as f64);
        let radius = 2f64.to_radians();
        // Frame 1 alone saw the disc.
        let s = Sensor::new(w, h, &sol.lens.optics);
        let back = linalg::transpose(&sol.rotations[1].unwrap());
        let mut painted = 0;
        for (k, value) in frames[1].iter_mut().enumerate() {
            let d = linalg::mulv(
                &back,
                sol.lens.ray(s.to_unit([(k % w) as f64, (k / w) as f64])),
            );
            if linalg::dot(d, middle) > radius.cos() {
                *value = 0.9 * t.exposure[1] as f32;
                painted += 1;
            }
        }
        assert!(painted > 200, "{painted}");
        let moved: Vec<Input> = frames
            .iter()
            .enumerate()
            .map(|(i, f)| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, f.iter().copied()),
                up: [0.0, -1.0],
                light: t.exposure[i],
                ceiling: 0.6,
                colour: None,
            })
            .collect();
        let mut cut = Canvas::new(&sol, &sizes, lay.clone());
        let note = cut.cut(&moved, 20_000, &|_| true).expect("cut");
        eprintln!("{note}");
        assert!(note.starts_with("seams cut on a grid of "), "{note}");
        // The frames the disc's pixels come from, out to `share` of its radius.
        let within = |c: &Canvas, share: f64| -> std::collections::BTreeMap<u16, usize> {
            let mut frames = std::collections::BTreeMap::new();
            for (k, frame) in c.best.iter().enumerate() {
                let d = lay.direction((k % lay.w) as f64, (k / lay.w) as f64);
                if linalg::dot(d, middle) > (share * radius).cos() {
                    *frames.entry(*frame).or_insert(0) += 1;
                }
            }
            frames
        };
        let (before, after) = (within(&nearest, 0.75), within(&cut, 0.75));
        eprintln!("the disc's pixels by frame: nearest {before:?}, cut {after:?}");
        assert!(
            before.len() == 2 && before.values().all(|n| *n > 20),
            "the nearest frame's seam goes through it: {before:?}"
        );
        assert!(after.len() == 1, "it comes whole from one frame: {after:?}");
        assert!(
            nearest
                .best
                .iter()
                .zip(&cut.best)
                .all(|(a, b)| (*a == u16::MAX) == (*b == u16::MAX)),
            "what a frame saw still has one"
        );
        // And in the picture: within it every pixel is the disc, or none is.
        let picture = |mut c: Canvas| -> Vec<f32> {
            for (i, f) in frames.iter().enumerate() {
                let rgb: Vec<f32> = f.iter().flat_map(|&v| [v, v, v]).collect();
                c.add(i, &rgb);
            }
            c.finish().0
        };
        let bright = |img: &[f32]| -> (usize, usize) {
            let (mut lit, mut all) = (0, 0);
            for k in 0..lay.w * lay.h {
                let d = lay.direction((k % lay.w) as f64, (k / lay.w) as f64);
                if linalg::dot(d, middle) > (0.6 * radius).cos() {
                    all += 1;
                    // The disc is 0.9 in frame 1's exposure, brighter than anything of the scene (0.83 at most).
                    if img[k * 3 + 1] as f64 > 0.86 * t.exposure[sol.reference] {
                        lit += 1;
                    }
                }
            }
            (lit, all)
        };
        let stopped = {
            let mut c = Canvas::new(&sol, &sizes, lay.clone());
            assert!(c.cut(&moved, 20_000, &|_| false).is_none());
            assert!(c.best == nearest.best, "stopped, it is as it was");
            c
        };
        // The seams cut, but the frame that saw the disc left in the blend beside it: what `apart` is for.
        let shading = {
            let mut c = Canvas::new(&sol, &sizes, lay.clone());
            c.cut(&moved, 20_000, &|_| true).expect("cut");
            assert!(c.apart.iter().any(|a| a.cells.iter().any(|c| *c)));
            c.apart.clear();
            c
        };
        let (by_nearest, by_cut, by_shading) = (picture(stopped), picture(cut), picture(shading));
        let (half, all) = bright(&by_nearest);
        let (whole, _) = bright(&by_cut);
        eprintln!(
            "of {all} pixels in the disc, lit: {half} by the nearest frame, {whole} with the seams cut"
        );
        // By the nearest frame a piece of it is there (dimmed: the blend spreads the dark half into it).
        assert!(half > all / 20 && half < all * 4 / 5, "{half} of {all}");
        assert_eq!(
            whole, 0,
            "the frame that did not see it was given the place"
        );
        // And little of it shades the place: there and a radius around, the picture is nearer the scene without
        // the disc than when the frame that saw it is left in the blend. (What is left: that frame, filled from
        // around the disc, does not know what was behind it.)
        let q = linalg::mul(&linalg::transpose(&t.rot[0]), &sol.rotations[0].unwrap());
        let off = |img: &[f32]| -> f64 {
            let (mut sum, mut n) = (0.0, 0.0);
            for k in 0..lay.w * lay.h {
                let (x, y) = ((k % lay.w) as f64, (k / lay.w) as f64);
                if linalg::dot(lay.direction(x, y), middle) < (2.0 * radius).cos() {
                    continue;
                }
                let at =
                    |dx: f64, dy: f64| radiance(linalg::mulv(&q, lay.direction(x + dx, y + dy)));
                let v = at(0.0, 0.0);
                if [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)]
                    .iter()
                    .any(|&(a, b)| (at(a, b) - v).abs() > 1e-6)
                {
                    continue;
                }
                sum += (img[k * 3 + 1] as f64 / (v as f64 * t.exposure[sol.reference]) - 1.0).abs();
                n += 1.0;
            }
            sum / n
        };
        let (shaded, clean) = (off(&by_shading), off(&by_cut));
        eprintln!(
            "about the disc, off the scene without it: {clean:.4}; {shaded:.4} with the frame that saw it left in the blend; {:.4} by the nearest frame",
            off(&by_nearest)
        );
        assert!(clean < 0.025, "{clean}");
        assert!(shaded > 1.5 * clean, "{shaded} against {clean}");
    }

    /// Eight frames round a full turn close into a ring: the canvas wraps, and the seam where its edges meet
    /// is as good as the rest.
    #[test]
    fn a_full_turn_wraps() {
        let mut t = truth();
        t.lens.focal = 1.2;
        t.rot = (0..8)
            .map(|k| rot(k as f64 * 45.0, if k % 2 == 0 { 3.0 } else { -3.0 }, 0.0))
            .collect();
        t.exposure = (0..8).map(|k| [1.0, 0.7, 1.4][k % 3]).collect();
        let (lay, median, p95, seen) = stitch_error(&t, 480, 320, Projection::Spherical);
        assert!(lay.wrap, "{lay:?}");
        assert!(median < 0.01 && p95 < 0.05, "median {median}, p95 {p95}");
        // Every column is covered somewhere: no gap at the join.
        assert!((0..lay.w).all(|x| (0..lay.h).any(|y| seen[y * lay.w + x])));
        // As an HDRI: the whole sphere, 2 : 1, the ring in its middle band.
        let (inputs, _) = inputs(&t, 480, 320);
        let sol = solve(&inputs, &t.lens.optics, None).unwrap();
        let sphere = layout(&sol, &[(480, 320); 8], None, 0.5, 50_000_000, true).unwrap();
        assert_eq!(sphere.projection, Projection::Spherical);
        assert!(sphere.wrap && sphere.w == 2 * sphere.h, "{sphere:?}");
        assert!((sphere.origin[1] + std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        // A full turn's seams are cut too, and the picture is as good; what is covered is the same.
        let (cut, median, p95, covered) =
            stitch_error_with(&t, 480, 320, Projection::Spherical, true);
        assert!(cut.wrap && (cut.w, cut.h) == (lay.w, lay.h));
        assert!(median < 0.01 && p95 < 0.05, "median {median}, p95 {p95}");
        assert!(covered == seen);
        // Frames reach across the join: both sides of it are given a frame, as before the cut.
        let mut ring = Canvas::new(&sol, &[(480, 320); 8], lay.clone());
        let before = ring.best.clone();
        let note = ring.cut(&inputs, 20_000, &|_| true).unwrap();
        assert!(note.starts_with("seams cut on a grid of "), "{note}");
        assert!(ring.best != before);
        for x in [0, lay.w - 1] {
            assert!(
                (0..lay.h).all(|y| (ring.best[y * lay.w + x] == u16::MAX)
                    == (before[y * lay.w + x] == u16::MAX))
            );
        }
    }

    /// The device's world (z up) to the tests' (y down): x the same, the device's y ahead.
    const DEVICE: M3 = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];

    /// What a phone would say of the truth's frames: where each looked in its own world, which drifts about the
    /// vertical by `drift` degrees a frame, as a gyroscope's does.
    fn said(t: &Truth, drift: f64) -> Vec<Option<M3>> {
        t.rot
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let turned = linalg::rodrigues([0.0, 0.0, (drift * i as f64).to_radians()]);
                Some(linalg::mul(r, &linalg::mul(&DEVICE, &turned)))
            })
            .collect()
    }

    fn degrees_apart(a: &M3, b: &M3) -> f64 {
        linalg::norm(linalg::rotation_vector(&linalg::mul(
            a,
            &linalg::transpose(b),
        )))
        .to_degrees()
    }

    fn turn(v: &[Option<M3>], i: usize, j: usize) -> M3 {
        linalg::mul(&v[j].unwrap(), &linalg::transpose(&v[i].unwrap()))
    }

    /// A frame of a bare wall matches nothing. Alone, the solver leaves it out; with the phone's motion it stands
    /// where the phone said, carried along by the frame taken before it rather than by the drift of the whole. And
    /// the horizon is level by the phone's gravity, though every frame was held rolled.
    #[test]
    fn a_frame_that_matches_nothing_stands_where_the_device_said() {
        let mut t = truth();
        t.rot = [-36.0, -12.0, 12.0, 36.0, 60.0]
            .iter()
            .zip([4.0, -3.0, 2.0, -1.0, 1.0])
            .map(|(&yaw, pitch)| rot(yaw, pitch, 8.0))
            .collect();
        t.exposure = vec![1.0; 5];
        let (w, h) = (720, 480);
        let (mut inputs, _) = inputs(&t, w, h);
        inputs[4].proxy = Grey::log_luminance(w, h, std::iter::repeat_n(0.2, w * h));

        let alone = solve(&inputs, &t.lens.optics, None).expect("solved");
        assert!(alone.rotations[4].is_none() && alone.placed.is_empty());

        let drift = 0.12;
        let priors = Priors::new(said(&t, drift));
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        assert_eq!(sol.placed, [4]);
        assert!(sol.rotations.iter().all(|r| r.is_some()));
        // The frames that match still meet where they overlap, and are off by less than the phone's drift (which
        // turns the way their matches say least about).
        assert!(sol.rms < 0.5, "rms {}", sol.rms);
        let truth: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        for (i, j) in [(0, 1), (1, 2), (2, 3)] {
            let off = degrees_apart(&turn(&sol.rotations, i, j), &turn(&truth, i, j));
            assert!(off < drift, "{i}→{j}: {off:.4}°");
        }
        // The wall is off by about the drift of one frame, not of the three or four since the reference.
        let off = degrees_apart(&turn(&sol.rotations, 3, 4), &turn(&truth, 3, 4));
        eprintln!("the wall: {off:.4}° off, reference {}", sol.reference);
        assert!(off < 1.3 * drift, "the wall: {off:.4}°");
        // Level: the solved world's down is the truth's.
        let q = linalg::mul(&linalg::transpose(&sol.rotations[0].unwrap()), &t.rot[0]);
        let down = linalg::mulv(&q, [0.0, 1.0, 0.0]);
        assert!(down[1] > 0.999_998, "down {down:?}");
    }

    /// Where frames match, what the device said hardly weighs: half a degree off for each frame, up, down and
    /// rolled, leaves the rig where the matches put it. A focal length two parts in a hundred off pulls it by a
    /// small part of that, along what the matches leave nearly open, and the frames still meet.
    #[test]
    fn the_devices_word_does_not_move_frames_that_match() {
        let t = truth();
        let (inputs, _) = inputs(&t, 720, 480);
        let mut priors = Priors::new(said(&t, 0.0));
        let off = [
            [0.5, 0.0, 0.0],
            [0.0, 0.0, -0.5],
            [-0.4, 0.0, 0.3],
            [0.3, 0.0, 0.4],
        ];
        for (p, w) in priors.rotations.iter_mut().zip(off) {
            *p = Some(linalg::mul(
                &linalg::rodrigues(w.map(f64::to_radians)),
                &p.unwrap(),
            ));
        }
        priors.focal = Some((t.lens.focal, 0.02));
        let truth: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        let worst = |sol: &Solution| {
            [(0, 1), (1, 2), (2, 3), (0, 3)]
                .iter()
                .map(|&(i, j)| degrees_apart(&turn(&sol.rotations, i, j), &turn(&truth, i, j)))
                .fold(0.0, f64::max)
        };
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        eprintln!(
            "focal {:.5}, k1 {:.5}, rms {:.4}, {:.4}° off",
            sol.lens.focal,
            sol.lens.k1,
            sol.rms,
            worst(&sol)
        );
        assert!(sol.placed.is_empty() && sol.focal_initial == t.lens.focal);
        assert!(
            (sol.lens.focal / t.lens.focal - 1.0).abs() < 0.005,
            "focal {}",
            sol.lens.focal
        );
        assert!((sol.lens.k1 - t.lens.k1).abs() < 0.01, "k1 {}", sol.lens.k1);
        assert!(
            sol.rms < 0.5 && worst(&sol) < 0.05,
            "rms {}, {}°",
            sol.rms,
            worst(&sol)
        );

        priors.focal = Some((t.lens.focal * 1.02, 0.02));
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        eprintln!(
            "focal {:.5}, k1 {:.5}, rms {:.4}, {:.4}° off",
            sol.lens.focal,
            sol.lens.k1,
            sol.rms,
            worst(&sol)
        );
        assert!(
            (sol.lens.focal / t.lens.focal - 1.0).abs() < 0.01,
            "focal {}",
            sol.lens.focal
        );
        assert!(
            sol.rms < 0.5 && worst(&sol) < 0.3,
            "rms {}, {}°",
            sol.rms,
            worst(&sol)
        );
    }

    /// A wall of the same thing over and over. Blind, a thing matches its neighbours as well as itself, and the
    /// frames join wrongly or not at all; where the phone says the frames lie over each other, each matches itself,
    /// though the phone is a third of a degree further off with every frame.
    #[test]
    fn things_that_repeat_are_matched_where_the_device_says() {
        let t = truth();
        let (w, h) = (720, 480);
        let inputs: Vec<Input> = (0..t.rot.len())
            .map(|i| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, render_of(&t, i, w, h, lattice).into_iter()),
                up: [0.0, -1.0],
                light: t.exposure[i],
                ceiling: 0.6,
                colour: None,
            })
            .collect();
        let truth: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        let worst = |sol: &Solution| {
            [(0, 1), (1, 2), (2, 3)]
                .iter()
                .map(|&(i, j)| match (sol.rotations[i], sol.rotations[j]) {
                    (Some(_), Some(_)) => {
                        degrees_apart(&turn(&sol.rotations, i, j), &turn(&truth, i, j))
                    }
                    _ => f64::INFINITY,
                })
                .fold(0.0, f64::max)
        };
        let blind = solve(&inputs, &t.lens.optics, None);
        let lost = blind.as_ref().map_or(f64::INFINITY, worst);
        eprintln!(
            "blind: {lost:.3}° off at worst ({:?})",
            blind.as_ref().map(|s| s.rms)
        );
        assert!(
            lost > 1.0,
            "blind matching was expected to lose its way: {lost}°"
        );

        let mut priors = Priors::new(said(&t, 0.33));
        priors.focal = Some((t.lens.focal, 0.02));
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        eprintln!(
            "guided: {:.4}° off at worst, rms {:.3}, {:?} matches",
            worst(&sol),
            sol.rms,
            sol.links
                .iter()
                .map(|l| (l.i, l.j, l.a.len()))
                .collect::<Vec<_>>()
        );
        assert!(
            sol.placed.is_empty() && sol.links.len() >= 3,
            "{:?}",
            sol.placed
        );
        assert!(
            sol.rms < 0.5 && worst(&sol) < 0.33,
            "rms {}, {}°",
            sol.rms,
            worst(&sol)
        );
    }

    /// A scene of soft things: light and shade that change over a few degrees, an edge here and there, and no
    /// corner anywhere, as a room's walls and shelves on a blurred proxy.
    fn soft(d: V3) -> f32 {
        let lon = d[0].atan2(d[2]).to_degrees();
        let lat = d[1].atan2(d[0].hypot(d[2])).to_degrees();
        let mut sum = 0.0;
        for (octave, size) in [11.0, 4.5, 1.8].into_iter().enumerate() {
            let (u, v) = (lon / size, lat / size);
            let (i, j) = (u.floor(), v.floor());
            let (fu, fv) = (u - i, v - j);
            let (su, sv) = (fu * fu * (3.0 - 2.0 * fu), fv * fv * (3.0 - 2.0 * fv));
            let c = |di: i64, dj: i64| {
                let h = hash(
                    ((i as i64 + di) as u64).wrapping_mul(1_000_003)
                        ^ ((j as i64 + dj) as u64).wrapping_mul(7_919)
                        ^ ((octave as u64 + 1) << 44),
                );
                (h % 10_000) as f64 / 10_000.0
            };
            sum += (c(0, 0) * (1.0 - su) + c(1, 0) * su) * (1.0 - sv)
                + (c(0, 1) * (1.0 - su) + c(1, 1) * su) * sv;
        }
        // The edge of something, soft: a degree wide, slanting across the scene.
        let edge = 1.0 / (1.0 + (-(lat - 0.3 * lon - 1.0) / 0.25).exp());
        (0.04 + 0.15 * sum + 0.15 * edge) as f32
    }

    /// Frames of soft things hold no corner: alone they join nothing, and with the device's word and corners
    /// only they stood where it said, half a degree and more from where they were. Their places join them: light
    /// and shade known both ways, the edge across itself, each weighed so.
    #[test]
    fn frames_with_no_corners_are_joined_by_their_places() {
        let t = truth();
        let (w, h) = (720, 480);
        let inputs: Vec<Input> = (0..t.rot.len())
            .map(|i| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, render_of(&t, i, w, h, soft).into_iter()),
                up: [0.0, -1.0],
                light: t.exposure[i],
                ceiling: 0.6,
                colour: None,
            })
            .collect();
        assert!(solve(&inputs, &t.lens.optics, None).is_err());

        let mut priors = Priors::new(said(&t, 0.0));
        let off = [
            [0.5, 0.0, 0.0],
            [0.0, 0.0, -0.5],
            [-0.4, 0.0, 0.3],
            [0.3, 0.5, 0.4],
        ];
        for (p, w) in priors.rotations.iter_mut().zip(off) {
            *p = Some(linalg::mul(
                &linalg::rodrigues(w.map(f64::to_radians)),
                &p.unwrap(),
            ));
        }
        priors.focal = Some((t.lens.focal, 0.02));
        let truth: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        let worst = |v: &[Option<M3>]| {
            [(0, 1), (1, 2), (2, 3)]
                .iter()
                .map(|&(i, j)| degrees_apart(&turn(v, i, j), &turn(&truth, i, j)))
                .fold(0.0, f64::max)
        };
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        let edges: usize = sol
            .links
            .iter()
            .map(|l| l.known.iter().filter(|k| k.weight[1] == 0.0).count())
            .sum();
        eprintln!(
            "the device: {:.3}° off at worst; joined by places: {:.4}°, focal {:.5}, rms {:.3}, {:?} matches, {edges} of them edges",
            worst(&priors.rotations),
            worst(&sol.rotations),
            sol.lens.focal,
            sol.rms,
            sol.links
                .iter()
                .map(|l| (l.i, l.j, l.a.len()))
                .collect::<Vec<_>>()
        );
        assert!(sol.placed.is_empty() && sol.links.len() >= 3);
        assert!(sol.links.iter().all(|l| l.known.len() == l.a.len()));
        assert!(edges > 0);
        assert!(worst(&priors.rotations) > 0.5);
        // What is left is the focal length's, which a row of frames leaves nearly open: a third of a part in a
        // hundred shorter, each turn that much longer.
        assert!(
            (sol.lens.focal / t.lens.focal - 1.0).abs() < 0.005,
            "focal {}",
            sol.lens.focal
        );
        assert!(
            sol.rms < 0.5 && worst(&sol.rotations) < 0.12,
            "rms {}, {}°",
            sol.rms,
            worst(&sol.rotations)
        );
    }

    /// A row of frames a little wider than 100° is a cylinder when nothing is asked, as it was, and says how far
    /// it reaches from its middle: within 55°, the phone's own limit, it can be asked for flat, its straight lines
    /// straight, and the flat picture holds all the frames saw.
    #[test]
    fn a_row_says_how_far_it_reaches_and_is_flat_when_asked() {
        let mut lens = truth().lens;
        lens.k1 = 0.0;
        let (w, h) = (720, 480);
        let sol = |yaws: &[f64]| Solution {
            lens: lens.clone(),
            rotations: yaws.iter().map(|y| Some(rot(*y, 0.0, 0.0))).collect(),
            gains: vec![1.0; yaws.len()],
            colours: vec![[1.0; 3]; yaws.len()],
            reference: 0,
            links: Vec::new(),
            rms: 0.0,
            focal_initial: lens.focal,
            placed: Vec::new(),
        };
        let lay = |yaws: &[f64], projection| {
            layout(
                &sol(yaws),
                &vec![(w, h); yaws.len()],
                projection,
                0.5,
                50_000_000,
                false,
            )
            .unwrap()
        };
        let reach = |yaws: &[f64]| flat_reach(&sol(yaws), &vec![(w, h); yaws.len()]);
        // A frame is 55° wide: 104° across, 52° either side of the middle.
        let wide = [-24.5, 0.0, 24.5];
        assert_eq!(lay(&wide, None).projection, Projection::Cylindrical);
        assert!((reach(&wide) - 51.97).abs() < 0.05, "{}", reach(&wide));
        assert!(reach(&wide) < FLAT_REACH);
        let flat = lay(&wide, Some(Projection::Rectilinear));
        // Twice the tangent of 52° wide, at half the frames' size.
        let across = 2.0 * 51.97f64.to_radians().tan() * lens.focal * 0.5 * (360f64.hypot(240.0));
        assert!(
            (flat.w as f64 - across).abs() < 40.0,
            "{} for {across:.0}",
            flat.w
        );
        // 113° across, 56.5° either side: past the limit.
        assert!(reach(&[-29.0, 0.0, 29.0]) > FLAT_REACH);
        // 87° across, flat without asking; a frame that looks behind the middle has no flat picture.
        assert_eq!(lay(&[-32.0, 0.0], None).projection, Projection::Rectilinear);
        assert!(reach(&[-75.0, 0.0, 75.0]).is_infinite());
    }

    /// A table from above: two frames straight down with nothing in them to match, a sixth of a radian apart
    /// along their rows, at any heading and with the middle leaning a hair any way. The device's gravity says
    /// they look down: the picture faces them, the frames' rows its own, and is no larger than what they saw.
    /// Laid out about the vertical it was a ring around the pole, a full turn wide.
    #[test]
    fn a_view_from_straight_above_is_faced() {
        let mut t = truth();
        let (w, h) = (96, 64);
        let blank = || Input {
            w,
            h,
            proxy: Grey::log_luminance(w, h, std::iter::repeat_n(0.2, w * h)),
            up: [0.0, -1.0],
            light: 1.0,
            ceiling: 0.6,
            colour: None,
        };
        for heading in [0.3f64, 1.9, 4.0] {
            for lean in [0.0f64, 1.3, 2.8, 4.6] {
                // World → camera for a camera looking down (+y), its rows at `heading`.
                let (c, s) = (heading.cos(), heading.sin());
                let down: M3 = [[c, 0.0, s], [s, 0.0, -c], [0.0, 1.0, 0.0]];
                t.rot = [-0.08, 0.08]
                    .iter()
                    .map(|along| {
                        let tilt = [0.004 * lean.cos(), 0.004 * lean.sin() + along, 0.0];
                        linalg::mul(&linalg::rodrigues(tilt), &down)
                    })
                    .collect();
                let inputs = vec![blank(), blank()];
                let mut priors = Priors::new(said(&t, 0.0));
                priors.focal = Some((t.lens.focal, 0.02));
                let sol =
                    solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
                let lay = layout(&sol, &[(w, h); 2], None, 1.0, 50_000_000, false).unwrap();
                assert_eq!(lay.projection, Projection::Rectilinear, "{heading} {lean}");
                assert!(!lay.wrap);
                // 15 px longer than a frame (0.16 rad at a focal length of 92 px), to the bands' step.
                assert!(
                    lay.w <= 128 && lay.h <= 80,
                    "{} × {} for two frames of 96 × 64 ({heading}, {lean})",
                    lay.w,
                    lay.h
                );
                // The frames' rows are the picture's, the right way up.
                for r in sol.rotations.iter().flatten() {
                    assert!(r[0][0] > 0.99 && r[1][1] > 0.99, "{r:?}");
                }
            }
        }
        // Shown turned a quarter (the flag of a phone held upright), the picture stands that way.
        let down: M3 = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        t.rot = vec![
            linalg::mul(&linalg::rodrigues([0.0, -0.08, 0.0]), &down),
            linalg::mul(&linalg::rodrigues([0.0, 0.08, 0.0]), &down),
        ];
        let mut inputs = vec![blank(), blank()];
        for i in &mut inputs {
            i.up = [1.0, 0.0];
        }
        let mut priors = Priors::new(said(&t, 0.0));
        priors.focal = Some((t.lens.focal, 0.02));
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        let lay = layout(&sol, &[(w, h); 2], None, 1.0, 50_000_000, false).unwrap();
        assert_eq!(lay.projection, Projection::Rectilinear);
        assert!(lay.h > lay.w, "{} × {}", lay.w, lay.h);
        // Level frames are levelled as before: nothing is faced.
        t.rot = vec![rot(-12.0, -3.0, 6.0), rot(12.0, 2.0, 6.0)];
        let mut priors = Priors::new(said(&t, 0.0));
        priors.focal = Some((t.lens.focal, 0.02));
        let sol =
            solve_primed(&[blank(), blank()], &t.lens.optics, None, Some(&priors)).expect("solved");
        for (r, truth) in sol.rotations.iter().flatten().zip(&t.rot) {
            // The world's down is the truth's (+y), seen from each frame.
            let seen = linalg::mulv(r, [0.0, 1.0, 0.0]);
            let real = linalg::mulv(truth, [0.0, 1.0, 0.0]);
            assert!(linalg::dot(seen, real) > 0.9999, "{seen:?} {real:?}");
        }
    }

    /// Frames with nothing in them to match: no panorama without the device, the device's own with it.
    #[test]
    fn frames_that_show_nothing_are_placed_by_the_device_alone() {
        let mut t = truth();
        t.rot.truncate(3);
        let (w, h) = (96, 64);
        let inputs: Vec<Input> = (0..3)
            .map(|_| Input {
                w,
                h,
                proxy: Grey::log_luminance(w, h, std::iter::repeat_n(0.2, w * h)),
                up: [0.0, -1.0],
                light: 1.0,
                ceiling: 0.6,
                colour: None,
            })
            .collect();
        assert!(solve(&inputs, &t.lens.optics, None).is_err());
        let mut priors = Priors::new(said(&t, 0.0));
        priors.focal = Some((t.lens.focal, 0.02));
        let sol = solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).expect("solved");
        assert_eq!(sol.placed.len(), 2);
        assert!(sol.rms == 0.0 && sol.lens.focal == t.lens.focal);
        // Their gains are measured on what they share (`unmatched`), and frames that show the same say 1.
        assert!(
            sol.gains.iter().all(|g| (g - 1.0).abs() < 1e-9),
            "{:?}",
            sol.gains
        );
        let truth: Vec<Option<M3>> = t.rot.iter().map(|r| Some(*r)).collect();
        for (i, j) in [(0, 1), (1, 2)] {
            let off = degrees_apart(&turn(&sol.rotations, i, j), &turn(&truth, i, j));
            assert!(off < 1e-6, "{i}→{j}: {off}°");
        }
        // One rotation short is refused rather than guessed at.
        priors.rotations.pop();
        assert!(solve_primed(&inputs, &t.lens.optics, None, Some(&priors)).is_err());
    }
}
