// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A phone's panorama merged with the editor's own means (feature `editor`): what stands between `stitch`, which
//! has no GPU and writes no file, and the editor's ingest and its DNG writer. `merge_package` is a package's folder
//! in and the merged file out, as the phone would have written it; `develop` and `write` are its two halves, for
//! whoever does something between them (`tonality-dev pano-package`).

use super::{Merged, Options, Progress, mosaic};
use std::path::Path;
use tonality_engine::{Gpu, Ingest};

/// The editor's ingest of one of a package's mosaics, for `stitch`: the demosaic on the GPU at the clip level the
/// merge asks for, read back as the half floats it is kept in.
pub fn develop(
    gpu: &Gpu,
    ingest: &Ingest,
    m: &mosaic::Mosaic,
    wb: [f32; 3],
    clip: f32,
) -> Result<mosaic::Linear, String> {
    if m.pattern.len() != 4 {
        return Err("not a Bayer mosaic".into());
    }
    let input = tonality_engine::MosaicInput {
        width: m.width as u32,
        height: m.height as u32,
        data: &m.sensels,
        black: [m.black; 4],
        white: m.white,
        // The block's four colours, repeated.
        pattern: std::array::from_fn(|y| std::array::from_fn(|x| m.pattern[(y % 2) * 2 + x % 2])),
        period: 2,
        // The whole mosaic from its phase: the merge places the picture on the sensels itself.
        crop: None,
    };
    let texture = ingest
        .demosaic_at(gpu, &input, wb, clip)
        .map_err(|e| e.to_string())?;
    let rgba = tonality_engine::read_rgba16(gpu, &texture).map_err(|e| e.to_string())?;
    Ok(mosaic::Linear {
        width: rgba.width as usize,
        height: rgba.height as usize,
        rgba: rgba.data,
    })
}

/// The colour of a merge's picture: linear Rec. 2020 (D65), white-balanced, to be brightened by `baseline` stops.
pub fn colour(baseline: f32) -> tonality_color::camera::CameraColor {
    let to_rec2020 = mosaic::inverse(&mosaic::REC2020_TO_XYZ);
    tonality_color::camera::CameraColor {
        as_shot_mul: [1.0; 3],
        calibrations: vec![tonality_color::camera::Calibration {
            temperature_k: 6504.0,
            xyz_to_camera: std::array::from_fn(|r| {
                std::array::from_fn(|c| to_rec2020[r * 3 + c] as f64)
            }),
        }],
        baseline_exposure: Some(baseline as f64),
        profile: None,
    }
}

/// A merge of the package in `folder`, written at `out` as the phone writes its own: half floats in linear
/// Rec. 2020, named a merge, with what was done as its description (the method's name the last of it), the
/// date its first frame was taken by the phone's clock, and where the picture is whole as the crop an editor
/// starts with (`Rendered::whole`). `software` is whoever writes it.
pub fn write(out: &Path, folder: &Path, merged: &Merged, software: &str) -> std::io::Result<()> {
    use tonality_raw::dng_write::{DngMeta, DngNotes, write_with};
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let taken = merged
        .taken
        .as_deref()
        .and_then(|taken| super::taken_local(&name, taken));
    let p = &merged.picture;
    write_with(
        out,
        p.width as u32,
        p.height as u32,
        &p.rgb,
        &DngMeta {
            make: "Apple",
            model: "iPhone",
            software,
            color: &colour(p.baseline_exposure),
            orientation: merged.orientation,
            noise: None,
            linear_response_limit: None,
        },
        &DngNotes {
            unique_camera_model: Some("Tonalité merge"),
            description: Some(&merged.description),
            taken: taken
                .as_ref()
                .map(|(date, offset)| (date.as_str(), Some(offset.as_str()))),
            // Nothing is cut: the picture keeps all it drew, and says where it is whole.
            default_user_crop: p.whole.map(|r| r.corners()),
        },
    )
}

/// The panorama packaged in `folder` into one linear DNG at `out`: drawn as the phone's merge decided where the
/// folder says (`super::Decided`), else merged here by the phone's own method (`super::merge`). `progress` gets
/// each step's name and the share of it done, and stops the merge by answering false. What comes back says what
/// was done (`Merged::notes`) and whether the picture is the phone's own (`Merged::as_decided`).
pub fn merge_package(
    gpu: &Gpu,
    ingest: &Ingest,
    folder: &Path,
    out: &Path,
    software: &str,
    options: &Options,
    progress: &Progress,
) -> Result<Merged, String> {
    let merged = super::merge(
        folder,
        options,
        &|m, wb, clip| develop(gpu, ingest, m, wb, clip),
        progress,
    )?;
    write(out, folder, &merged, software).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(merged)
}
