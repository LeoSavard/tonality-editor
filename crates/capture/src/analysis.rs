// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A take's frames as numbers, for study outside the develop: the reference frames the recorder keeps as the camera
//! gave them (`MosaicQuality.swift` writes them), NumPy files of sensels, and how far a frame of the mosaic is from
//! its reference, which is what a bit rate costs.

use crate::take::btp2_unpack;
use anyhow::{Context, Result};
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A frame kept raw during a take: `ref/frameNNNNN.json` beside its `.bin`.
#[derive(Clone, Debug)]
pub struct Reference {
    pub n: u64,
    /// Its time in the movie, as `mosaic-frames.jsonl` gives it.
    pub t: f64,
    pub width: usize,
    pub height: usize,
    pub bytes_per_row: usize,
    pub black: f32,
    pub white: f32,
    pub gain: f32,
    pub matrix: Vec<f32>,
    pub bin: PathBuf,
}

impl Reference {
    /// The frame's sensels in the camera's own values, row after row.
    pub fn sensels(&self) -> Result<Vec<u16>> {
        let bytes = std::fs::read(&self.bin).with_context(|| self.bin.display().to_string())?;
        btp2_unpack(&bytes, self.width, self.height, self.bytes_per_row)
            .with_context(|| self.bin.display().to_string())
    }
}

/// A take's references, in the order of their times; none if it kept none.
pub fn references(take: &Path) -> Vec<Reference> {
    let Ok(items) = std::fs::read_dir(take.join("ref")) else {
        return Vec::new();
    };
    let mut out: Vec<Reference> = items
        .flatten()
        .map(|i| i.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let d: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
            let number = |k: &str| d.get(k)?.as_f64();
            let bin = p.with_extension("bin");
            bin.is_file().then_some(())?;
            Some(Reference {
                n: d.get("n")?.as_u64()?,
                t: number("t")?,
                width: number("width")? as usize,
                height: number("height")? as usize,
                bytes_per_row: number("bytesPerRow")? as usize,
                black: number("black")? as f32,
                white: number("white")? as f32,
                gain: number("gain")? as f32,
                matrix: d
                    .get("matrix")?
                    .as_array()?
                    .iter()
                    .filter_map(|v| v.as_f64().map(|x| x as f32))
                    .collect(),
                bin,
            })
        })
        .collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// Writes `values`, `height` rows of `width`, as a NumPy file of unsigned 16-bit numbers (format 1.0).
pub fn write_npy(path: &Path, values: &[u16], width: usize, height: usize) -> Result<()> {
    assert_eq!(values.len(), width * height);
    let mut header =
        format!("{{'descr': '<u2', 'fortran_order': False, 'shape': ({height}, {width}), }}");
    // The magic, the version and the length take ten bytes; the whole header is a multiple of 64 and ends a line.
    while (10 + header.len() + 1) % 64 != 0 {
        header.push(' ');
    }
    header.push('\n');
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(path).with_context(|| path.display().to_string())?,
    );
    file.write_all(b"\x93NUMPY\x01\x00")?;
    file.write_all(&(header.len() as u16).to_le_bytes())?;
    file.write_all(header.as_bytes())?;
    file.write_all(bytemuck::cast_slice(values))?;
    file.flush()?;
    Ok(())
}

/// How far a decoded frame is from its reference, in the camera's sensel values.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// The root of the mean squared error, over the frame.
    pub rms: f64,
    /// The same in four bands of the reference's level, even on the mosaic's square-root scale: up to 6 % of white,
    /// to 25 %, to 56 %, and above.
    pub rms_by_level: [f64; 4],
    /// The share of the frame's sensels in each band.
    pub share_by_level: [f64; 4],
    /// The mean error: a shift of the whole frame.
    pub mean: f64,
    /// The largest error of any sensel.
    pub largest: f64,
    /// 20 log10((white − black) / rms).
    pub psnr: f64,
}

/// Compares `decoded`, `scale` times the camera's values (`Mosaic::sensels`), with `reference` in the camera's own.
pub fn compare(
    reference: &[u16],
    decoded: &[u16],
    scale: f32,
    black: f32,
    white: f32,
) -> Comparison {
    assert_eq!(reference.len(), decoded.len());
    let (black, white, scale) = (f64::from(black), f64::from(white), f64::from(scale));
    let mut sum = [0f64; 4];
    let mut count = [0u64; 4];
    let (mut mean, mut largest) = (0f64, 0f64);
    for (&r, &d) in reference.iter().zip(decoded) {
        let r = f64::from(r);
        let e = f64::from(d) / scale - r;
        let level = ((r - black) / (white - black)).clamp(0.0, 1.0).sqrt();
        let band = ((level * 4.0) as usize).min(3);
        sum[band] += e * e;
        count[band] += 1;
        mean += e;
        largest = largest.max(e.abs());
    }
    let n = reference.len().max(1) as f64;
    let rms = (sum.iter().sum::<f64>() / n).sqrt();
    Comparison {
        rms,
        rms_by_level: std::array::from_fn(|i| (sum[i] / count[i].max(1) as f64).sqrt()),
        share_by_level: std::array::from_fn(|i| count[i] as f64 / n),
        mean: mean / n,
        largest,
        psnr: 20.0 * ((white - black) / rms.max(1e-9)).log10(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numpy_file_has_its_header() {
        let path =
            std::env::temp_dir().join(format!("tonality-capture-{}.npy", std::process::id()));
        write_npy(&path, &[1, 2, 3, 4, 5, 6], 3, 2).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(&bytes[..8], b"\x93NUMPY\x01\x00");
        let header = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        assert_eq!((10 + header) % 64, 0);
        let text = std::str::from_utf8(&bytes[10..10 + header]).unwrap();
        assert!(
            text.starts_with("{'descr': '<u2', 'fortran_order': False, 'shape': (2, 3), }")
                && text.ends_with('\n')
        );
        assert_eq!(bytes[10 + header..], [1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0]);
    }

    #[test]
    fn an_error_is_counted_in_the_cameras_values() {
        // Four sensels, each decoded 2 too high at a scale of 16.
        let reference = [16u16, 100, 1000, 4000];
        let decoded = reference.map(|r| (r + 2) * 16);
        let c = compare(&reference, &decoded, 16.0, 16.0, 4095.0);
        assert!((c.rms - 2.0).abs() < 1e-9 && (c.mean - 2.0).abs() < 1e-9 && c.largest == 2.0);
        assert_eq!(c.share_by_level, [0.5, 0.25, 0.0, 0.25]);
    }
}
