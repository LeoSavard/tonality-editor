// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A clip's sound as a timeline draws it under its picture (the web's `cut/Tracks.svelte`, the phone's
//! `Waveforms.swift`): its loudest sample in each fiftieth of a second, read once at 8 kHz in mono by ffmpeg and kept
//! while the server runs. A clip's key is its content's, so its peaks never change and the browser keeps them.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path as FilePath;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::App;

/// Peaks a second, as the phone's.
pub const RATE: u32 = 50;
/// The sound is read at this rate, in mono.
const SAMPLE_RATE: u32 = 8000;
/// Clips whose peaks are kept in memory; an hour of sound is 180 kB.
const KEPT: usize = 64;

/// The loudest sample of each `per` samples of 16-bit sound, 0 to 255; the last peak may cover fewer.
#[derive(Default)]
struct Reducer {
    per: usize,
    peak: u16,
    count: usize,
    /// A sample's first byte, where a read ended inside one.
    half: Option<u8>,
    out: Vec<u8>,
}

impl Reducer {
    fn new(per: usize) -> Self {
        Self {
            per: per.max(1),
            ..Self::default()
        }
    }

    /// Little-endian 16-bit samples, in whatever pieces they are read.
    fn feed(&mut self, bytes: &[u8]) {
        let mut bytes = bytes;
        if let Some(low) = self.half.take() {
            let Some((&high, rest)) = bytes.split_first() else {
                self.half = Some(low);
                return;
            };
            self.sample(i16::from_le_bytes([low, high]));
            bytes = rest;
        }
        let (pairs, rest) = bytes.as_chunks::<2>();
        for p in pairs {
            self.sample(i16::from_le_bytes(*p));
        }
        self.half = rest.first().copied();
    }

    fn sample(&mut self, s: i16) {
        self.peak = self.peak.max(s.unsigned_abs().min(i16::MAX as u16));
        self.count += 1;
        if self.count == self.per {
            self.push();
        }
    }

    fn push(&mut self) {
        // 0 to 255, rounded: silence is 0 and a full sample 255.
        self.out
            .push(((u32::from(self.peak) * 255 + 16383) / 32767) as u8);
        self.peak = 0;
        self.count = 0;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.push();
        }
        self.out
    }
}

/// The peaks of the film at `path`: empty where it has no sound.
fn read(path: &FilePath) -> anyhow::Result<Vec<u8>> {
    let mut child = Command::new(tonality_video::ffmpeg::program())
        .args(["-hide_banner", "-v", "error", "-nostdin"])
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0?", "-vn", "-ac", "1"])
        .args(["-ar", &SAMPLE_RATE.to_string()])
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut out = child.stdout.take().expect("piped");
    let mut reducer = Reducer::new((SAMPLE_RATE / RATE) as usize);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match out.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => reducer.feed(&buf[..n]),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        }
    }
    // A film with no sound has nothing to map (`0:a:0?`): ffmpeg writes nothing and ends well, which is its answer
    // here. One that ends badly was cut short or couldn't be read: an error, so that half a sound isn't kept, and
    // drawn, as the whole of it.
    let status = child.wait()?;
    if !status.success() {
        anyhow::bail!("ffmpeg ended with {status}");
    }
    Ok(reducer.finish())
}

fn kept() -> &'static Mutex<HashMap<String, Arc<Vec<u8>>>> {
    static KEEP: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    KEEP.get_or_init(Default::default)
}

/// `GET /api/video/clips/{key}/peaks`: the clip's sound as bytes, one per fiftieth of a second (`X-Peaks-Rate`), each
/// its loudest sample from 0 to 255; no bytes for a clip without sound.
pub async fn peaks(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(clip) = super::clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let known = kept().lock().unwrap().get(&key).cloned();
    let peaks = match known {
        Some(p) => p,
        None => {
            let path = app.video.source_path(&clip);
            let has_audio = clip.has_audio;
            let made = tokio::task::spawn_blocking(move || {
                if has_audio {
                    read(&path)
                } else {
                    Ok(Vec::new())
                }
            })
            .await;
            let p = match made {
                Ok(Ok(p)) => Arc::new(p),
                Ok(Err(e)) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("The clip's sound couldn't be read: {e}"),
                    )
                        .into_response();
                }
                Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            };
            let mut keep = kept().lock().unwrap();
            if keep.len() >= KEPT {
                keep.clear();
            }
            keep.insert(key, p.clone());
            p
        }
    };
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CACHE_CONTROL, "private, max-age=86400".to_string()),
            (
                header::HeaderName::from_static("x-peaks-rate"),
                RATE.to_string(),
            ),
        ],
        peaks.as_ref().clone(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(s: &[i16]) -> Vec<u8> {
        s.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn each_peak_is_its_stretch_loudest_sample() {
        let mut r = Reducer::new(4);
        r.feed(&samples(&[0, 100, -32768, 5, 0, 0, 0, 0, 16384, -1]));
        assert_eq!(r.finish(), vec![255, 0, 128]);
    }

    #[test]
    fn a_sample_split_between_two_reads_is_one_sample() {
        let bytes = samples(&[1000, -32767, 3, 4, 5]);
        let mut whole = Reducer::new(2);
        whole.feed(&bytes);
        let mut pieces = Reducer::new(2);
        for chunk in [
            &bytes[..1],
            &bytes[1..2],
            &bytes[2..7],
            &bytes[7..7],
            &bytes[7..],
        ] {
            pieces.feed(chunk);
        }
        assert_eq!(whole.finish(), pieces.finish());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_not_silence() {
        let tmp = tempfile::tempdir().unwrap();
        let broken = tmp.path().join("broken.mp4");
        std::fs::write(&broken, b"not a film").unwrap();
        assert!(read(&broken).is_err());
        assert!(read(&tmp.path().join("gone.mp4")).is_err());
    }

    #[test]
    fn no_sound_is_no_peaks() {
        assert!(Reducer::new(160).finish().is_empty());
    }
}
