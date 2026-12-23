// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Sync audio (docs/AUDIO-SYNC.md; docs/VIDEO.md, "Sync audio"): two clips of the library run through the series of
//! checks that finds one's sound in the other's (`tonality_video::sync::check`). Each clip's sound is read once by
//! ffmpeg, in mono at 8 kHz, and the last few kept while the server runs, so every clip of a shoot is matched
//! against the one long recording without reading it again.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path as FilePath;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tonality_video::media::Clip;
use tonality_video::sync::{self, About, RATE};

use crate::App;

/// The longest sound read: four hours, 230 MB while it is matched. A longer one is refused, in a sentence.
const LONGEST: f64 = 4.0 * 3600.0;
/// Sounds kept, and the samples they may hold together (an hour is 29 million).
const KEPT: usize = 4;
const KEPT_SAMPLES: usize = 120_000_000;

/// A clip's first sound in mono at `RATE`, 16-bit. Unlike the peaks, a read that fails is an error: half a sound
/// would be matched as if it were whole.
fn read(path: &FilePath) -> anyhow::Result<Vec<i16>> {
    let mut child = Command::new(tonality_video::ffmpeg::program())
        .args(["-hide_banner", "-v", "error", "-nostdin"])
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0", "-vn", "-ac", "1"])
        .args(["-ar", &RATE.to_string()])
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    let read = child.stdout.take().expect("piped").read_to_end(&mut bytes);
    let out = child.wait_with_output()?;
    read?;
    if !out.status.success() {
        anyhow::bail!(
            "{}",
            String::from_utf8_lossy(&out.stderr).trim().to_string()
        );
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p))
        .collect())
}

type Kept = VecDeque<(String, Arc<Vec<i16>>)>;

fn kept() -> &'static Mutex<Kept> {
    static KEEP: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEEP.get_or_init(Default::default)
}

/// The clip's sound, from those kept or read now. `None`: it has none.
fn sound(app: &App, clip: &Clip) -> anyhow::Result<Option<Arc<Vec<i16>>>> {
    if !clip.has_audio {
        return Ok(None);
    }
    if let Some((_, s)) = kept().lock().unwrap().iter().find(|(k, _)| *k == clip.key) {
        return Ok(Some(s.clone()));
    }
    let s = Arc::new(read(&app.video.source_path(clip))?);
    let mut keep = kept().lock().unwrap();
    keep.retain(|(k, _)| *k != clip.key);
    keep.push_front((clip.key.clone(), s.clone()));
    while keep.len() > KEPT
        || keep.iter().map(|(_, s)| s.len()).sum::<usize>() > KEPT_SAMPLES && keep.len() > 1
    {
        keep.pop_back();
    }
    Ok(Some(s))
}

/// A date as films carry it (`2026-12-14T21:04:32.000000Z`, or with `+01:00`) in seconds since 1970. One without a
/// zone is read as UTC, as ffprobe writes QuickTime's.
pub(crate) fn seconds_of_date(s: &str) -> Option<f64> {
    let (date, time) = s.trim().split_once(['T', ' '])?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (time, zone) = match time.find(['Z', '+', '-']) {
        Some(i) => (&time[..i], &time[i..]),
        None => (time, ""),
    };
    let mut t = time.split(':').map(|p| p.parse::<f64>().ok());
    let (h, min, sec) = (t.next()??, t.next()??, t.next().flatten().unwrap_or(0.0));
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // Days since 1970 of a date of the Gregorian calendar, the year begun in March so the leap day ends it.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    let off = match zone.as_bytes().first() {
        Some(b'+' | b'-') => {
            let digits: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
            let (zh, zm) = (
                digits.get(..2)?.parse::<f64>().ok()?,
                digits
                    .get(2..4)
                    .and_then(|m| m.parse::<f64>().ok())
                    .unwrap_or(0.0),
            );
            (zh * 3600.0 + zm * 60.0) * if zone.starts_with('-') { -1.0 } else { 1.0 }
        }
        _ => 0.0,
    };
    Some(days as f64 * 86_400.0 + h * 3600.0 + min * 60.0 + sec - off)
}

/// What a clip says of itself, for the checks.
fn about(clip: &Clip, sound: Option<&[i16]>) -> About {
    About {
        seconds: sound.map_or(0.0, |s| s.len() as f64 / f64::from(RATE)),
        timecode_s: clip.time_of_day.or_else(|| {
            clip.timecode
                .as_deref()
                .and_then(|t| sync::timecode_seconds(t, clip.fps_num, clip.fps_den))
        }),
        created_s: clip.created.as_deref().and_then(seconds_of_date),
    }
}

#[derive(Deserialize)]
pub struct Ask {
    /// The clip whose picture is kept, by key.
    video: String,
    /// The clip whose sound is to go with it, by key.
    audio: String,
}

fn refuse(status: StatusCode, why: impl Into<String>) -> Response {
    (status, why.into()).into_response()
}

/// `POST /api/video/sync` `{ video, audio }`: the checks' report (`tonality_video::sync::Report`). `404` a clip
/// this server hasn't, `422` the same clip twice or a sound too long, each in a sentence.
pub async fn sync(State(app): State<Arc<App>>, Json(ask): Json<Ask>) -> Response {
    if ask.video == ask.audio {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "These are the same clip: choose a clip and a sound from another recording.",
        );
    }
    let (Some(video), Some(audio)) = (
        super::clip_for(&app, &ask.video).await,
        super::clip_for(&app, &ask.audio).await,
    ) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "One of the two isn't on this server yet: send it, then sync.",
        );
    };
    for c in [&video, &audio] {
        if c.has_audio && c.duration > LONGEST {
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(
                    "{} is over four hours long: too long to match here.",
                    c.name
                ),
            );
        }
    }
    let made = tokio::task::spawn_blocking(move || -> anyhow::Result<sync::Report> {
        let a = sound(&app, &video)?;
        let b = sound(&app, &audio)?;
        let (sa, sb) = (
            a.as_deref().map(Vec::as_slice),
            b.as_deref().map(Vec::as_slice),
        );
        Ok(sync::check(sa, &about(&video, sa), sb, &about(&audio, sb)))
    })
    .await;
    match made {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(e)) => refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("A sound couldn't be read: {e}"),
        ),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_with_and_without_a_zone() {
        assert_eq!(seconds_of_date("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(
            seconds_of_date("2026-12-14T21:04:32.000000Z"),
            Some(1_797_282_272.0)
        );
        assert_eq!(
            seconds_of_date("2026-12-14T21:04:32"),
            Some(1_797_282_272.0)
        );
        assert_eq!(
            seconds_of_date("2026-12-14T16:04:32-05:00"),
            Some(1_797_282_272.0)
        );
        assert_eq!(
            seconds_of_date("2026-12-14 22:04:32+0100"),
            Some(1_797_282_272.0)
        );
        assert_eq!(
            seconds_of_date("2024-02-29T00:00:00Z"),
            Some(1_709_164_800.0)
        );
        assert_eq!(seconds_of_date("yesterday"), None);
    }

    /// A recorder's file and a camera's film of the same moment, as ffmpeg makes them: the camera's begun 7.25 s
    /// in, heard through a room's echoes and a small speaker's band, and packed as AAC at a low rate.
    #[test]
    fn a_cameras_film_is_found_in_a_recorders_file_read_by_ffmpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let (wav, film) = (
            tmp.path().join("recorder.wav"),
            tmp.path().join("camera.mp4"),
        );
        // 40 s of noise in bursts, 48 kHz, 16-bit, mono.
        let mut seed = 99u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f64) / (1u64 << 31) as f64 * 2.0 - 1.0
        };
        let (mut level, mut target, mut low) = (0.0f64, 0.0f64, 0.0f64);
        let mut pcm = Vec::new();
        for i in 0..40 * 48000 {
            if i % 7200 == 0 {
                let v = next();
                target = if v < -0.3 { 0.0 } else { 0.2 + 0.8 * v.abs() };
            }
            level += (target - level) * 0.002;
            low += (next() - low) * 0.1;
            pcm.extend_from_slice(
                &((level * low * 60000.0).clamp(-32767.0, 32767.0) as i16).to_le_bytes(),
            );
        }
        let mut file = Vec::new();
        file.extend_from_slice(b"RIFF");
        file.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        file.extend_from_slice(b"WAVEfmt ");
        for v in [16u32, 0x0001_0001, 48000, 96000, 0x0010_0002] {
            file.extend_from_slice(&v.to_le_bytes());
        }
        file.extend_from_slice(b"data");
        file.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        file.extend_from_slice(&pcm);
        std::fs::write(&wav, file).unwrap();
        let made = Command::new(tonality_video::ffmpeg::program())
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-ss",
                "7.25",
                "-t",
                "20",
                "-i",
            ])
            .arg(&wav)
            .args(["-f", "lavfi", "-i", "color=c=gray:s=64x64:r=30:d=20"])
            .args([
                "-af",
                "aecho=0.8:0.7:23|61:0.5|0.3,highpass=f=300,lowpass=f=3000,volume=0.3",
            ])
            .args([
                "-c:a",
                "aac",
                "-b:a",
                "48k",
                "-ac",
                "2",
                "-c:v",
                "libsvtav1",
                "-shortest",
            ])
            .arg(&film)
            .status()
            .unwrap();
        assert!(made.success());
        let a = read(&film).unwrap();
        let b = read(&wav).unwrap();
        assert_eq!(b.len(), 40 * RATE as usize);
        let about = |s: &[i16]| About {
            seconds: s.len() as f64 / f64::from(RATE),
            ..About::default()
        };
        let r = sync::check(Some(&a), &about(&a), Some(&b), &about(&b));
        // AAC's encoder delays its sound by a frame or two, which the film's own timing takes back: to 3 ms.
        let found = r.offset_s.expect("a match");
        assert!((found - 7.25).abs() < 0.003, "{r:?}");
        assert_eq!(r.verdict, Some(sync::Verdict::Sure), "{r:?}");
        // A film with no sound is an error, not silence.
        let mute = tmp.path().join("mute.mp4");
        let made = Command::new(tonality_video::ffmpeg::program())
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=gray:s=64x64:r=30:d=1",
            ])
            .args(["-c:v", "libsvtav1"])
            .arg(&mute)
            .status()
            .unwrap();
        assert!(made.success());
        assert!(read(&mute).is_err());
    }
}
