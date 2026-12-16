// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A whole take through ffmpeg (`TONALITY_FFMPEG`, or the one on the path; skipped where there is none): a drawn take
//! is written with a lossless mosaic, developed into a lossless movie, and every code of that movie is the code the
//! develop gives the same frame with no ffmpeg between. So the pipes change nothing, the frames come in order, and
//! each is paired with its own gain and matrix.

use std::path::{Path, PathBuf};
use std::process::Command;
use tonality_capture::develop::{Chroma, Developer, Mosaic, Size};
use tonality_capture::ffmpeg::{Codec, Tools};
use tonality_capture::movie::{self, Options};
use tonality_capture::synth::{self, Rate, Scene};
use tonality_capture::take::{self, MosaicLayout, Take, btp2_pack};
use tonality_capture::{analysis, gpu};
use tonality_engine::Gpu;

fn ready() -> Option<(Gpu, Tools)> {
    let tools = match Tools::find(None) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("skipped, with no ffmpeg: {e:#}");
            return None;
        }
    };
    match gpu::open(std::env::var("TONALITY_CAPTURE_GPU").ok().as_deref()) {
        Ok(g) => Some((g, tools)),
        Err(e) => {
            eprintln!("skipped, with no GPU: {e:#}");
            None
        }
    }
}

/// A folder of this test's own, emptied.
fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A movie's frames as ffmpeg decodes them, in `pix_fmt`, one after another, and not turned as its track says.
fn decoded(tools: &Tools, movie: &Path, pix_fmt: &str) -> Vec<u8> {
    let out = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-noautorotate", "-i"])
        .arg(movie)
        .args([
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            pix_fmt,
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn probe(tools: &Tools, movie: &Path, entries: &str) -> String {
    let out = Command::new(&tools.ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            entries,
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(movie)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

const SENSOR: [u32; 2] = [256, 192];
const FRAMES: u32 = 8;

/// What the develop gives frame `n` of the scene with no ffmpeg between.
fn direct(
    gpu: &Gpu,
    scene: &Scene,
    layout: &MosaicLayout,
    developer: &Developer,
    n: u32,
) -> Vec<u8> {
    let btp2 = btp2_pack(&scene.sensels(n), scene.width as usize);
    let planes = Mosaic::new(gpu, layout).unwrap().pack(&btp2).unwrap();
    let mut out = Vec::new();
    developer
        .develop(
            &planes,
            &synth::frame(f64::from(n) / f64::from(layout.fps)),
            &mut out,
        )
        .unwrap();
    out
}

#[test]
fn a_take_develops_to_the_codes_the_kernels_write() {
    let Some((gpu, tools)) = ready() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    for (differences, size, chroma) in [
        (false, Size::Full, Chroma::C420),
        (
            true,
            Size::Half {
                highlights: false,
                aligned: true,
            },
            Chroma::C422,
        ),
        (
            false,
            Size::Half {
                highlights: true,
                aligned: true,
            },
            Chroma::C444,
        ),
    ] {
        let dir = folder(&format!("take-{differences}-{chroma:?}"));
        let mut layout = scene.layout(30, differences);
        layout.rotation = 90;
        synth::write_take(
            &gpu,
            &tools,
            &dir,
            &scene,
            &layout,
            FRAMES,
            Rate::Lossless,
            0,
        )
        .unwrap();
        assert_eq!(Take::open(&dir).unwrap().frames.len(), FRAMES as usize);

        let options = Options {
            size,
            chroma,
            crf: Some(0.0),
            ..Options::default()
        };
        let report = movie::develop_take(&gpu, &tools, &dir, &options).unwrap();
        assert_eq!((report.frames, report.filled), (u64::from(FRAMES), 0));
        let out = movie::default_output(&dir, size);
        assert_eq!(report.movie, out.display().to_string());
        assert!(dir.join("develop-linux.json").is_file());

        let developer = Developer::new(&gpu, &layout, size, chroma).unwrap();
        let got = decoded(&tools, &out, chroma.pix_fmt());
        let frame = developer.output_bytes();
        assert_eq!(
            got.len(),
            frame * FRAMES as usize,
            "{size:?}: the movie has another number of frames"
        );
        for n in 0..FRAMES {
            let want = direct(&gpu, &scene, &layout, &developer, n);
            assert!(
                got[n as usize * frame..][..frame] == want[..],
                "{size:?} {chroma:?}: frame {n} of the movie is not the develop of frame {n}"
            );
        }

        // The movie says what it is: HLG in BT.2020, and which way up.
        let marks = probe(
            &tools,
            &out,
            "stream=width,height,color_transfer,color_primaries,color_space,codec_tag_string:stream_side_data=rotation",
        );
        for wanted in [
            format!("width={}", developer.output[0]),
            format!("height={}", developer.output[1]),
            "color_transfer=arib-std-b67".to_string(),
            "color_primaries=bt2020".to_string(),
            "color_space=bt2020nc".to_string(),
            "codec_tag_string=hvc1".to_string(),
            "rotation=-90".to_string(),
        ] {
            assert!(
                marks.contains(&wanted),
                "{size:?}: the movie lacks {wanted}:\n{marks}"
            );
        }

        // A second run leaves the movie alone, unless told to write it again.
        assert!(
            movie::develop_take(&gpu, &tools, &dir, &options)
                .unwrap()
                .skipped
        );
    }
}

#[test]
fn a_missing_frame_is_filled_and_part_of_a_take_can_be_asked_for() {
    let Some((gpu, tools)) = ready() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let whole = folder("take-whole");
    synth::write_take(
        &gpu,
        &tools,
        &whole,
        &scene,
        &layout,
        FRAMES,
        Rate::Lossless,
        0,
    )
    .unwrap();

    // The same take with its fourth frame lost, as a recorder that fell behind leaves it.
    let gap = folder("take-gap");
    for name in [take::LAYOUT_NAME, take::FRAMES_NAME] {
        std::fs::copy(whole.join(name), gap.join(name)).unwrap();
    }
    let status = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(whole.join(take::MOVIE_NAME))
        .args([
            "-vf",
            "select=not(eq(n\\,3))",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "libx265",
            "-pix_fmt",
            "yuv422p10le",
        ])
        .args([
            "-x265-params",
            "log-level=error:lossless=1",
            "-tag:v",
            "hvc1",
        ])
        .arg(gap.join(take::MOVIE_NAME))
        .status()
        .unwrap();
    assert!(status.success());

    let size = Size::Half {
        highlights: false,
        aligned: true,
    };
    let options = Options {
        size,
        crf: Some(0.0),
        ..Options::default()
    };
    let report = movie::develop_take(&gpu, &tools, &gap, &options).unwrap();
    assert_eq!((report.frames, report.filled), (u64::from(FRAMES) - 1, 1));
    let developer = Developer::new(&gpu, &layout, size, Chroma::C420).unwrap();
    let frame = developer.output_bytes();
    let got = decoded(&tools, &movie::default_output(&gap, size), "yuv420p10le");
    assert_eq!(
        got.len(),
        frame * FRAMES as usize,
        "the movie is not as long as the take"
    );
    // Each frame stays at its own time, with its own gain and matrix; the lost one's place holds the frame before.
    for n in 0..FRAMES {
        let source = if n == 3 { 2 } else { n };
        assert!(
            got[n as usize * frame..][..frame]
                == direct(&gpu, &scene, &layout, &developer, source)[..],
            "frame {n} of the movie is not frame {source} of the take"
        );
    }

    // Part of a take: frames 2, 3 and 4.
    let part = whole.join("part.mov");
    let options = Options {
        size,
        crf: Some(0.0),
        skip: 2,
        frames: Some(3),
        out: Some(part.clone()),
        ..Options::default()
    };
    let report = movie::develop_take(&gpu, &tools, &whole, &options).unwrap();
    assert_eq!(report.frames, 3);
    let got = decoded(&tools, &part, "yuv420p10le");
    assert_eq!(got.len(), 3 * frame);
    for n in 0..3u32 {
        assert!(
            got[n as usize * frame..][..frame]
                == direct(&gpu, &scene, &layout, &developer, n + 2)[..]
        );
    }
}

#[test]
fn what_a_rate_costs_is_measured_against_the_reference_frames() {
    let Some((gpu, tools)) = ready() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let mut errors = Vec::new();
    for (name, rate) in [("lossless", Rate::Lossless), ("starved", Rate::Mbit(0.15))] {
        let dir = folder(&format!("take-ref-{name}"));
        synth::write_take(&gpu, &tools, &dir, &scene, &layout, FRAMES, rate, 4).unwrap();
        let refs = analysis::references(&dir);
        assert_eq!(refs.iter().map(|r| r.n).collect::<Vec<_>>(), [0, 4]);
        assert_eq!(refs[1].sensels().unwrap(), scene.sensels(4));

        // The reference's own frame of the movie, unpacked, against the reference.
        let take = Take::open(&dir).unwrap();
        let mosaic = Mosaic::new(&gpu, &layout).unwrap();
        let mut decoder =
            tonality_capture::ffmpeg::Decoder::open(&tools, &take.movie(), &layout).unwrap();
        let mut planes = Vec::new();
        for _ in 0..=4 {
            assert!(decoder.read(&mut planes).unwrap());
        }
        decoder.close(true).unwrap();
        let c = analysis::compare(
            &refs[1].sensels().unwrap(),
            &mosaic.sensels(&planes).unwrap(),
            layout.develop_scale,
            layout.black,
            layout.white,
        );
        eprintln!("{name}: {:.2} sensels RMS, {:.1} dB", c.rms, c.psnr);
        errors.push(c.rms);
    }
    // Lossless keeps all but the curve's rounding (a code is nine sensels wide at white); a starved encoder loses more.
    assert!(
        errors[0] < 2.5,
        "the curve alone costs {} sensels",
        errors[0]
    );
    assert!(
        errors[1] > 2.0 * errors[0],
        "a starved encoder lost no more than a lossless one"
    );
}

#[test]
fn another_encoder_can_be_asked_for() {
    let Some((gpu, tools)) = ready() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let dir = folder("take-codecs");
    synth::write_take(
        &gpu,
        &tools,
        &dir,
        &scene,
        &layout,
        FRAMES,
        Rate::Lossless,
        0,
    )
    .unwrap();
    let size = Size::Half {
        highlights: false,
        aligned: true,
    };
    for (name, codec, chroma, wanted) in [
        ("rate.mov", Codec::X265, Chroma::C420, "codec_name=hevc"),
        (
            "prores.mov",
            Codec::ProRes,
            Chroma::C422,
            "codec_name=prores",
        ),
        (
            "custom.mkv",
            Codec::Custom(["-c:v", "ffv1"].map(String::from).to_vec()),
            Chroma::C444,
            "codec_name=ffv1",
        ),
    ] {
        let out = dir.join(name);
        let options = Options {
            size,
            chroma,
            codec,
            out: Some(out.clone()),
            ..Options::default()
        };
        let report = movie::develop_take(&gpu, &tools, &dir, &options).unwrap();
        assert_eq!(report.frames, u64::from(FRAMES));
        assert!(
            probe(&tools, &out, "stream=codec_name").contains(wanted),
            "{name}"
        );
    }
}

/// A stand-in for the ProRes RAW decoder program (`prores::Program`): a Python script that says a movie of `frames`
/// frames of one colour on a BGGR sensor, and writes them as the program does, the third one undecodable.
fn fake_decoder(dir: &Path, sensor: [u32; 2], frames: u32) -> Option<PathBuf> {
    fake_decoder_dying(dir, sensor, frames, frames)
}

/// `fake_decoder`, whose decode fails (exit 3) at frame `dies_at`, though its probe says `frames`.
fn fake_decoder_dying(dir: &Path, sensor: [u32; 2], frames: u32, dies_at: u32) -> Option<PathBuf> {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("skipped, with no python3");
        return None;
    }
    let [w, h] = sensor;
    let [r, g, b] = Scene::FLAT;
    let script = format!(
        r#"#!/usr/bin/env python3
import json, struct, sys
W, H, N = {w}, {h}, {frames}
DIES_AT = {dies_at}
header = {{"version": 1, "vendor": "test", "width": W, "height": H, "pattern": "BGGR", "black": 256, "white": 65520,
          "crop": {{"left": 0, "right": 0, "top": 0, "bottom": 0}}, "wbRed": 1, "wbBlue": 1,
          "matrix": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "gain": 1, "colourTemperature": 6500}}
if sys.argv[1] == "probe":
    print(json.dumps({{"tracks": [{{"id": 1, "codec": "aprn", "width": W, "height": H, "timeScale": 600, "frames": N,
        "duration": 20 * N, "frameDuration": 20, "matrix": [65536, 0, 0, 0, 65536, 0, 0, 0, 1073741824], "first": header}}]}}))
    sys.exit(0)
level = lambda v: int(round(256 + v * (65520 - 256)))
# BGGR: blue at (0, 0), red at (1, 1).
rows = [b"".join(struct.pack("<H", level([{b}, {g}][x % 2] if y % 2 == 0 else [{g}, {r}][x % 2])) for x in range(W)) for y in range(2)]
picture = b"".join(rows[y % 2] for y in range(H))
out = sys.stdout.buffer
option = lambda name: int(sys.argv[sys.argv.index(name) + 1]) if name in sys.argv else None
for i in range(option("--from") or 0, N, option("--step") or 1):
    if i >= DIES_AT:
        sys.exit(3)
    if i == 2:
        info = {{"index": i, "width": 0, "height": 0, "error": "a damaged frame"}}
        body = b""
    else:
        info = {{"index": i, "width": W, "height": H, "damaged": 0, "header": header}}
        body = picture
    j = json.dumps(info).encode()
    out.write(b"PRRF" + struct.pack("<I", len(j)) + j + body)
"#
    );
    let path = dir.join("tonality-prores-raw");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    Some(path)
}

/// A ProRes RAW movie, its frames from the decoder program, developed into a lossless film: every frame there (the
/// undecodable one as the frame before it), each the colour it was, at the movie's rate.
#[test]
fn a_prores_raw_movie_develops_from_the_decoders_frames() {
    use tonality_capture::prores::{self, Program};
    let Some((gpu, tools)) = ready() else { return };
    let dir = folder("prores-raw-develop");
    let sensor = [96, 64];
    let Some(path) = fake_decoder(&dir, sensor, 5) else {
        return;
    };
    let movie = dir.join("A001_C001.mov");
    std::fs::write(&movie, b"a movie only the stand-in reads").unwrap();
    let out = dir.join("developed.mov");
    let options = Options {
        chroma: Chroma::C444,
        codec: Codec::X265,
        crf: Some(0.0),
        ..Options::default()
    };
    let report =
        prores::develop_movie(&gpu, &tools, &Program { path }, &movie, &out, &options).unwrap();
    assert_eq!((report.frames, report.filled), (4, 1));
    assert_eq!(
        [report.width, report.height],
        [96 - 1 - 6, 64 - 1 - 6].map(|v| v / 2 * 2)
    );
    assert_eq!(
        probe(&tools, &out, "stream=r_frame_rate,color_transfer"),
        "color_transfer=arib-std-b67\nr_frame_rate=30/1\n"
    );
    let codes: Vec<u16> = decoded(&tools, &out, Chroma::C444.pix_fmt())
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    let per_frame = 3 * (report.width * report.height) as usize;
    assert_eq!(codes.len(), 5 * per_frame, "five frames");
    let first = &codes[..per_frame];
    assert!(
        codes.chunks(per_frame).all(|f| f == first),
        "every frame the same colour"
    );
    let luma = &first[..(report.width * report.height) as usize];
    let (lo, hi) = (luma.iter().min().unwrap(), luma.iter().max().unwrap());
    assert!(hi - lo <= 1, "one colour: luma from {lo} to {hi}");
    // Developed before: kept, not developed again.
    let again = prores::develop_movie(
        &gpu,
        &tools,
        &Program {
            path: dir.join("tonality-prores-raw"),
        },
        &movie,
        &out,
        &options,
    )
    .unwrap();
    assert!(again.skipped);
}

/// A decoder program that stops partway fails the develop: no film shorter than its movie is left behind.
#[test]
fn a_decoder_that_stops_partway_fails_the_develop() {
    use tonality_capture::prores::{self, Program};
    let Some((gpu, tools)) = ready() else { return };
    let dir = folder("prores-raw-dies");
    let Some(path) = fake_decoder_dying(&dir, [96, 64], 12, 7) else {
        return;
    };
    let movie = dir.join("A001_C002.mov");
    std::fs::write(&movie, b"a movie only the stand-in reads").unwrap();
    let out = dir.join("developed.mov");
    let options = Options {
        chroma: Chroma::C444,
        codec: Codec::X265,
        crf: Some(0.0),
        ..Options::default()
    };
    let failed = prores::develop_movie(&gpu, &tools, &Program { path }, &movie, &out, &options);
    assert!(failed.is_err(), "a short film was kept: {failed:?}");
    assert!(!out.exists(), "nothing filed");
}
