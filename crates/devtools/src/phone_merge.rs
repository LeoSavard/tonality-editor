// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `pano-package` as Tonalité for iPhone merges a panorama (`tonality_merge::stitch`, with the editor's ingest and
//! DNG writer through `stitch::editor`, which is all a server's own job needs: `editor::merge_package`), and what
//! a developer checks it with: the phone's developed frames merged in place of its own, what was decided written
//! out, and `same`, which says how far two merged files are from each other.

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use tonality_merge::stitch::{self, editor, mosaic, picture::Picture};

/// What `pano-package` takes when it merges as the phone does.
#[derive(Default)]
pub struct Options {
    pub merge: stitch::Options,
    /// The frames as developed elsewhere, one `<frame's file>.rgb16` each (the phone's `panorama-merge
    /// --pictures` writes them), merged instead of the package's mosaics developed here.
    pub pictures: Option<PathBuf>,
    /// Where to write the frames developed here, in that form.
    pub keep_pictures: Option<PathBuf>,
    /// Where to write what the merge decided, as the phone's `panorama-merge --solution` writes it and as a
    /// package's `merge.json` holds it.
    pub solution: Option<PathBuf>,
    /// What a merge decided already, to draw the picture from in place of the folder's own `merge.json`.
    pub decided: Option<PathBuf>,
    /// What was decided drawn larger: at the frames' own scale, or as near it as `edge` allows
    /// (`stitch::drawn_larger`).
    pub larger: bool,
    /// The longest side a picture drawn larger may have (`--max-edge`); the editor's own limit when not given.
    pub edge: Option<usize>,
    pub png: Option<PathBuf>,
}

impl Options {
    /// Takes `a` if it is one of this merge's options; `value` gives the word after it.
    pub fn option<'a>(
        &mut self,
        a: &str,
        mut value: impl FnMut() -> Result<&'a str>,
    ) -> Result<bool> {
        match a {
            // What is asked of the deciding is asked of a merge that decides here.
            "--solve" => self.merge.decide = true,
            "--no-tones" => (self.merge.smooth_tones, self.merge.decide) = (false, true),
            "--no-seams" => (self.merge.cut_seams, self.merge.decide) = (false, true),
            "--no-adjust" => (self.merge.adjust, self.merge.decide) = (false, true),
            "--max-pixels" => {
                (self.merge.max_pixels, self.merge.decide) = (value()?.parse()?, true)
            }
            "--decided" => self.decided = Some(value()?.into()),
            "--larger" => self.larger = true,
            // The longest side: of a picture drawn larger, and of one decided here.
            "--max-edge" => {
                let edge = value()?.parse()?;
                (self.edge, self.merge.max_edge) = (Some(edge), edge)
            }
            "--pictures" => self.pictures = Some(value()?.into()),
            "--keep-pictures" => self.keep_pictures = Some(value()?.into()),
            "--solution" => self.solution = Some(value()?.into()),
            "--png" => self.png = Some(value()?.into()),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// A developed frame as the phone's `panorama-merge --pictures` writes it: the width and the height, 32 bits
/// each, then the picture's 16-bit codes, three a pixel, all little-endian.
fn read_picture(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let (Some(w), Some(h)) = (size(0), size(4)) else {
        return Err(format!("{} is no developed frame", path.display()));
    };
    if w == 0
        || h == 0
        || Some(bytes.len())
            != w.checked_mul(h)
                .and_then(|n| n.checked_mul(6))
                .map(|n| n + 8)
    {
        return Err(format!(
            "{} is no developed frame of {w} × {h}",
            path.display()
        ));
    }
    let codes = bytes[8..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    Ok(Picture::new(w, h, codes))
}

fn write_picture(path: &Path, p: &Picture) -> Result<()> {
    let mut bytes = Vec::with_capacity(8 + p.pixels().len() * 2);
    bytes.extend((p.width as u32).to_le_bytes());
    bytes.extend((p.height as u32).to_le_bytes());
    bytes.extend(p.pixels().iter().flat_map(|v| v.to_le_bytes()));
    Ok(std::fs::write(path, bytes)?)
}

/// `pano-package <out.dng> <folder> --way phone|larger|server|cylinder`: the package merged one of the ways a server
/// offers (`tonality_merge::ways`), exactly as the worker's job merges it: within the editor's limits, refused
/// where this machine's free memory is under what the way needs. What each way would make is printed first.
pub fn pano_way(out: &Path, folder: &Path, way: &str) -> Result<()> {
    use tonality_merge::ways::{self, Way};
    let Some(way) = Way::parse(way) else {
        bail!("--way is phone, larger, server or cylinder; what is {way}?")
    };
    let t0 = std::time::Instant::now();
    let (limits, memory) = (ways::Limits::EDITOR, ways::free_memory());
    for o in ways::offers(folder, &limits, memory).map_err(anyhow::Error::msg)? {
        println!(
            "  {}: {}{}, needs about {:.1} GB",
            o.way.name(),
            match (o.width, o.height) {
                (Some(w), Some(h)) => format!("{w} × {h}"),
                _ => "a size its merge finds".into(),
            },
            o.times
                .map_or(String::new(), |t| format!(" ({t:.3} times the phone's)")),
            o.needs as f64 / 1e9
        );
    }
    if let Some(free) = memory {
        println!("  {:.1} GB of memory is free", free as f64 / 1e9);
    }
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let step = std::sync::Mutex::new(String::new());
    let progress = |name: &str, _: f64| {
        let mut step = step.lock().unwrap();
        if *step != name {
            println!("  {name} ({:.0} s)", t0.elapsed().as_secs_f64());
            *step = name.to_string();
        }
        true
    };
    let made = ways::merge_package(
        &gpu,
        &ingest,
        folder,
        out,
        "Tonality (tonality-dev pano-package)",
        way,
        &limits,
        memory,
        &|line| println!("{line}"),
        &progress,
    )
    .map_err(anyhow::Error::msg)?;
    for note in &made.notes {
        println!("{note}");
    }
    println!(
        "{} × {}{}{} → {} ({:.0} MB) in {:.0} s",
        made.width,
        made.height,
        if made.as_decided {
            ", as the phone decided"
        } else {
            ""
        },
        made.times
            .map_or(String::new(), |t| format!(", {t:.3} times the phone's")),
        out.display(),
        std::fs::metadata(out)?.len() as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    );
    Ok(())
}

/// `pano-package <out.dng> <folder>`: the package merged by the phone's own method, written again here.
pub fn pano_package(out: &Path, folder: &Path, o: &Options) -> Result<()> {
    let t0 = std::time::Instant::now();
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let step = std::sync::Mutex::new(String::new());
    let progress = |name: &str, _: f64| {
        let mut step = step.lock().unwrap();
        if *step != name {
            println!("  {name} ({:.0} s)", t0.elapsed().as_secs_f64());
            *step = name.to_string();
        }
        true
    };
    let given =
        |name: &str| read_picture(&o.pictures.as_ref().unwrap().join(format!("{name}.rgb16")));
    let ingested =
        |m: &mosaic::Mosaic, wb: [f32; 3], clip: f32| editor::develop(&gpu, &ingest, m, wb, clip);
    let pictures = match &o.pictures {
        Some(_) => stitch::Pictures::Given(&given),
        None => stitch::Pictures::Developed(&ingested),
    };
    let developed = stitch::develop(folder, &pictures, &progress).map_err(anyhow::Error::msg)?;
    if let Some(dir) = &o.keep_pictures {
        std::fs::create_dir_all(dir)?;
        for f in &developed.frames {
            write_picture(&dir.join(format!("{}.rgb16", f.name)), &f.picture)?;
        }
    }
    // What a merge of this panorama decided already: the file named, else the folder's own, which the phone's
    // merge writes beside its picture. With it the picture is that merge's; without, this merge decides.
    let decided = match &o.decided {
        Some(path) => {
            let decided: stitch::Decided = serde_json::from_slice(&std::fs::read(path)?)
                .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
            decided
                .fits(&developed.frames)
                .map_err(anyhow::Error::msg)?;
            Some((decided, path.display().to_string()))
        }
        None if o.merge.decide => None,
        None => match stitch::Decided::read(folder) {
            Some(decided) => match decided.fits(&developed.frames) {
                Ok(()) => Some((decided, stitch::DECIDED_NAME.to_string())),
                Err(why) => {
                    println!(
                        "  {} is left aside ({why}): decided here",
                        stitch::DECIDED_NAME
                    );
                    None
                }
            },
            None => None,
        },
    };
    let mut merged = match &decided {
        Some((decided, from)) if o.larger => {
            println!("  drawn as {from} says a merge decided, larger: nothing is searched or fitted here");
            let limits = stitch::Limits {
                max_edge: o.edge.unwrap_or(stitch::Limits::EDITOR.max_edge),
                ..stitch::Limits::EDITOR
            };
            stitch::drawn_larger(developed.frames, decided, &limits, &progress)
        }
        Some((decided, from)) => {
            println!("  drawn as {from} says a merge decided: nothing is searched or fitted here");
            stitch::drawn(developed.frames, decided, &progress)
        }
        None if o.larger => bail!(
            "--larger draws what a merge decided, larger: this folder has no {} that fits (nor --decided)",
            stitch::DECIDED_NAME
        ),
        None => stitch::panorama(developed.frames, developed.notes, &o.merge, &progress),
    }
    .map_err(anyhow::Error::msg)?;
    merged.taken = Some(developed.taken);
    for note in &merged.notes {
        println!("{note}");
    }
    editor::write(out, folder, &merged, "Tonality (tonality-dev pano-package)")?;
    if let Some(path) = &o.solution {
        std::fs::write(path, serde_json::to_string_pretty(&merged.decided())?)?;
    }
    let p = &merged.picture;
    println!(
        "{} × {} → {} ({:.0} MB) in {:.0} s",
        p.width,
        p.height,
        out.display(),
        std::fs::metadata(out)?.len() as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    );
    if let Some(png) = &o.png {
        // As the editor first shows the file: its BaselineExposure is part of its colour.
        preview(
            &gpu,
            p.width,
            p.height,
            &p.rgb,
            &editor::colour(p.baseline_exposure),
            png,
        )?;
    }
    Ok(())
}

/// A picture as the editor first shows it, at most 2400 pixels on its long edge, as a PNG.
pub fn preview(
    gpu: &tonality_engine::Gpu,
    w: usize,
    h: usize,
    rgb: &[f32],
    color: &tonality_color::camera::CameraColor,
    png: &Path,
) -> Result<()> {
    let f = w.max(h).div_ceil(2400);
    let (ow, oh) = (w.div_ceil(f), h.div_ceil(f));
    let mut sum = vec![0f32; ow * oh * 4];
    let mut n = vec![0f32; ow * oh];
    for y in 0..h {
        for x in 0..w {
            let d = (y / f) * ow + x / f;
            for k in 0..3 {
                sum[d * 4 + k] += rgb[(y * w + x) * 3 + k].max(0.0);
            }
            n[d] += 1.0;
        }
    }
    for (p, k) in sum.chunks_mut(4).zip(&n) {
        p.iter_mut().for_each(|v| *v /= k);
    }
    let small = tonality_engine::RgbaF32 {
        width: ow as u32,
        height: oh as u32,
        data: sum,
    };
    let packed = tonality_color::pack(
        &Default::default(),
        color,
        tonality_raw::SourceKind::Raw,
        tonality_color::DisplaySpace::Srgb,
    );
    let pass = tonality_engine::DevelopPass::new(gpu)?;
    crate::write_png(&pass.run(gpu, &small, &packed.uniform, &packed.lut)?, png)
}

/// `same <a.dng> <b.dng>`: how far two linear DNGs' pictures are from each other, value by value as their files
/// hold them: a merge made on the phone against the same package merged here.
pub fn same(a: &Path, b: &Path) -> Result<()> {
    let read = |path: &Path| {
        tonality_raw::linear_dng::decode_with(path, u32::MAX, false)
            .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
    };
    let (pa, pb) = (read(a)?, read(b)?);
    if (pa.width, pa.height) != (pb.width, pb.height) {
        bail!(
            "not the same picture: {} × {} and {} × {}",
            pa.width,
            pa.height,
            pb.width,
            pb.height
        );
    }
    // A half float's step is a part in 1024 to 2048 of its value: `steps` counts in the finer.
    let (mut differ, mut beyond, mut most, mut most_steps, mut at) =
        (0usize, 0usize, 0f32, 0f32, (0, 0));
    let mut sum = 0f64;
    let w = pa.width as usize;
    let (a, b) = (pa.rgba.as_chunks::<4>().0, pb.rgba.as_chunks::<4>().0);
    for (i, (p, q)) in a.iter().zip(b).enumerate() {
        for c in 0..3 {
            let apart = (p[c] - q[c]).abs();
            if apart == 0.0 {
                continue;
            }
            differ += 1;
            sum += apart as f64;
            let steps = apart / (p[c].max(q[c]).max(1e-4) / 2048.0);
            if steps > 2.5 {
                beyond += 1;
            }
            if steps > most_steps {
                (most, most_steps, at) = (apart, steps, (i % w, i / w));
            }
        }
    }
    let values = pa.rgba.len() / 4 * 3;
    println!("{} × {}, {values} values", pa.width, pa.height);
    if differ == 0 {
        println!("the same picture, every value");
    } else {
        println!(
            "{differ} values differ ({:.4} %), by {:.2e} of white on average; {beyond} ({:.5} %) by more than \
             a half float's step or two; the farthest {most:.2e} ({most_steps:.0} steps) at ({}, {})",
            differ as f64 / values as f64 * 100.0,
            sum / differ as f64,
            beyond as f64 / values as f64 * 100.0,
            at.0,
            at.1
        );
    }
    Ok(())
}
