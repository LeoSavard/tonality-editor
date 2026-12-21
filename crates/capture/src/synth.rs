// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A take with no phone: a drawn scene as the sensor's sensels, packed by the phone's own capture kernel and encoded
//! by ffmpeg. It is what the tests develop, and what `tonality-capture synth` writes for trying the tool on a machine
//! before a real take reaches it. The scene is made to exercise the develop, not to look like anything: smooth
//! colour, fine dark lines, a patch clipped to white, and noise that grows with the light as a sensor's does.

use crate::develop::Mosaic;
use crate::ffmpeg::{self, Codec, Encoder, Output, Tools};
use crate::take::{self, MosaicFrame, MosaicLayout};
use anyhow::Result;
use std::path::Path;
use tonality_engine::Gpu;

/// The scene and the sensor it falls on.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    /// The camera's levels: 16 and 4095 for the iPhone's main camera.
    pub black: f32,
    pub white: f32,
    /// Sensor noise, of variance 4 + (sensel − black) / 4 in sensels: about the main camera's at its lowest gain.
    pub noise: bool,
    /// A patch well past the sensor's white, for the highlight reconstruction to work on.
    pub clipped: bool,
    /// Fine dark lines and hard edges.
    pub detail: bool,
    /// One colour all over (`FLAT`), for a develop whose answer is known.
    pub flat: bool,
}

impl Scene {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            black: 16.0,
            white: 4095.0,
            noise: true,
            clipped: true,
            detail: true,
            flat: false,
        }
    }

    /// The scene's slow changes of colour alone: nothing a demosaic can get wrong, nothing clipped, no noise.
    pub fn smooth(width: u32, height: u32) -> Self {
        Self {
            noise: false,
            clipped: false,
            detail: false,
            ..Self::new(width, height)
        }
    }

    /// A scene of one colour.
    pub fn flat(width: u32, height: u32) -> Self {
        Self {
            flat: true,
            ..Self::smooth(width, height)
        }
    }

    /// Linear, white-balanced camera RGB at sensel (`x`, `y`) of frame `n`: 1 is the sensor's white.
    pub fn rgb(&self, x: f32, y: f32, n: u32) -> [f32; 3] {
        let (w, h) = (self.width as f32, self.height as f32);
        // The scene drifts four sensels a frame, so that no two frames are the same to the encoder.
        let (u, v) = ((x + 4.0 * n as f32) / w, y / h);
        let mut c = [
            0.08 + 0.50 * u.fract(),
            0.10 + 0.35 * (0.5 + 0.5 * (6.3 * v).sin()),
            0.06 + 0.45 * (1.0 - v),
        ];
        if self.detail {
            // Lines one and two sensels wide, at a slant, as a crack is.
            let d = (x + 4.0 * n as f32 + 0.37 * y).rem_euclid(61.0);
            if d < 1.0 || (20.0..22.0).contains(&d) {
                c = c.map(|k| 0.25 * k);
            }
            // A hard edge to a darker field.
            if v > 0.7 && (u.fract() > 0.5) {
                c = c.map(|k| 0.4 * k);
            }
        }
        if self.clipped {
            let (dx, dy) = (u.fract() - 0.3, v - 0.35);
            let r2 = dx * dx * (w / h) * (w / h) + dy * dy;
            if r2 < 0.012 {
                // Twice the sensor's white at the middle, falling to the scene around it.
                let k = 1.0 - r2 / 0.012;
                c = [c[0] + 2.0 * k, c[1] + 1.6 * k, c[2] + 1.1 * k];
            }
        }
        c
    }

    /// The colour of a flat scene.
    pub const FLAT: [f32; 3] = [0.30, 0.42, 0.24];

    /// Frame `n` as the sensor's sensels, BGGR, row after row.
    pub fn sensels(&self, n: u32) -> Vec<u16> {
        let flat = self.flat;
        let mut state = 0x9E37_79B9u32 ^ n.wrapping_mul(0x85EB_CA6B);
        let mut uniform = move || {
            // xorshift: the same noise on every machine.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32
        };
        let mut out = Vec::with_capacity((self.width * self.height) as usize);
        for y in 0..self.height {
            for x in 0..self.width {
                let rgb = if flat {
                    Self::FLAT
                } else {
                    self.rgb(x as f32, y as f32, n)
                };
                // BGGR: blue first, red last.
                let channel = match (x % 2, y % 2) {
                    (0, 0) => 2,
                    (1, 1) => 0,
                    _ => 1,
                };
                let mut s = self.black + (self.white - self.black) * rgb[channel];
                if self.noise {
                    // The sum of four uniforms is near enough a Gaussian of variance 1/3.
                    let g = (uniform() + uniform() + uniform() + uniform() - 2.0) * 3f32.sqrt();
                    s += g * (4.0 + (s - self.black).max(0.0) / 4.0).sqrt();
                }
                out.push(s.round().clamp(0.0, self.white) as u16);
            }
        }
        out
    }

    /// The layout the phone would write for this sensor, the mosaic as a picture.
    pub fn picture_layout(&self, fps: u32) -> MosaicLayout {
        MosaicLayout::picture_of([self.width, self.height], self.black, self.white, fps)
    }

    /// The layout the phone would write for this sensor.
    pub fn layout(&self, fps: u32, differences: bool) -> MosaicLayout {
        MosaicLayout::new(
            [self.width, self.height],
            self.black,
            self.white,
            fps,
            differences,
        )
    }
}

/// What every frame of a synthetic take says of itself: a gain of 2 and a mild colour matrix.
pub fn frame(t: f64) -> MosaicFrame {
    MosaicFrame {
        t,
        gain: 2.0,
        matrix: [0.60, 0.25, 0.10, 0.28, 0.66, 0.06, 0.03, 0.12, 0.94],
    }
}

/// How a synthetic take's mosaic is encoded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rate {
    /// Every code kept (x265's lossless mode): the develop of the take is the develop of the scene.
    Lossless,
    /// A mean rate in Mbit/s, as the phone's encoder is given one.
    Mbit(f64),
}

/// Writes a take of `frames` frames of `scene` in `folder`: `mosaic.mov`, `mosaic.json`, `mosaic-frames.jsonl`, and
/// each `reference_every`th frame as the camera would have given it (`ref/`), if that is not 0.
#[allow(clippy::too_many_arguments)]
pub fn write_take(
    gpu: &Gpu,
    tools: &Tools,
    folder: &Path,
    scene: &Scene,
    layout: &MosaicLayout,
    frames: u32,
    rate: Rate,
    reference_every: u32,
) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mosaic = Mosaic::new(gpu, layout)?;
    let (mw, mh) = (layout.movie_width, layout.movie_height);
    let output = Output {
        size: [mw, mh],
        chroma: layout.movie_chroma(),
        fps: layout.fps,
        fps_den: 1,
        // The mosaic's track is not turned: `mosaic.json` says which way up the picture is.
        rotation: 0,
        codec: Codec::X265,
        mbit: match rate {
            Rate::Mbit(m) => m,
            Rate::Lossless => 0.0,
        },
        crf: (rate == Rate::Lossless).then_some(0.0),
        preset: Some("fast".to_string()),
        sound: None,
        hlg: false,
    };
    let mut encoder = Encoder::open(tools, &output, &folder.join(take::MOVIE_NAME))?;
    let mut lines = String::new();
    for n in 0..frames {
        let sensels = scene.sensels(n);
        let btp2 = take::btp2_pack(&sensels, scene.width as usize);
        let planes = mosaic.pack(&btp2)?;
        encoder.write(&ffmpeg::planar_from_biplanar(
            &planes,
            mw as usize,
            mh as usize,
            layout.movie_chroma(),
        ))?;
        let t = f64::from(n) / f64::from(layout.fps);
        let f = frame(t);
        lines.push_str(&serde_json::to_string(&f)?);
        lines.push('\n');
        if reference_every != 0 && n % reference_every == 0 {
            let dir = folder.join("ref");
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(format!("frame{n:05}.bin")), &btp2)?;
            let about = serde_json::json!({
                "n": n, "t": t, "width": scene.width, "height": scene.height,
                "bytesPerRow": scene.width * 3 / 2, "pattern": 3, "black": scene.black, "white": scene.white,
                "gain": f.gain, "matrix": f.matrix,
            });
            std::fs::write(
                dir.join(format!("frame{n:05}.json")),
                serde_json::to_vec(&about)?,
            )?;
        }
    }
    encoder.finish()?;
    let mut written = layout.clone();
    written.codec = "hevc422".to_string();
    written.packing = "synthetic".to_string();
    std::fs::write(
        folder.join(take::LAYOUT_NAME),
        serde_json::to_vec_pretty(&written)?,
    )?;
    std::fs::write(folder.join(take::FRAMES_NAME), lines)?;
    Ok(())
}
