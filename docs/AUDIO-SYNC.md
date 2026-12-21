# Audio sync — an external microphone and the camera's scratch audio

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub; begun in Tonalité NLE. A plan; nothing is built yet.*

*Brought from tonality-nle with its history on 2026-12-16 (ONE-SERVER.md, step 1); tonality-nle is archived. Its PLAN.md, HANDOFF.md, MODULES.md and INSTALL.md, named below, stayed there: the video plan is now [VIDEO.md](VIDEO.md) and [ONE-SERVER.md](ONE-SERVER.md); the app's documents (APP.md) are tonalite-ios's; the ProRes RAW decoder's clean room and specification are its own, private (VIDEO.md, "ProRes RAW").*

The owner's most important feature. A camera or phone records picture with **scratch audio** from its own
microphone; a separate **external recorder** (a wireless lavalier's internal recording, a field recorder, a second
phone) records the good audio. The editor has to line them up, keep them lined up for the whole clip, and use the good
audio in place of the scratch, without hand work.

## 1. What it must handle

- **One long recording, many short clips.** A recorder runs for an hour; the camera starts and stops thirty times.
  Each clip finds its place inside the long file.
- **Split files.** Recorders split at 2 or 4 GB, or at a set length; consecutive files are one recording.
- **Several microphones.** Two lavaliers in an interview, plus a room recorder: each finds its own offset.
- **Clock drift.** Two devices' clocks disagree by tens of parts per million. At 50 ppm, a 30-minute take drifts by
  90 ms, well past the point where lips visibly lead or lag (about 45 ms). A single offset is not enough for long
  takes.
- **Different sample rates and formats:** 48 kHz video audio against 48 or 96 kHz recorder files; 16-bit, 24-bit and
  **32-bit float** WAV (which the recorders the owner is likely to use write); mono and polyphonic WAVs.
- **The owner's cameras' scratch audio:** 48 kHz stereo everywhere, as 16-bit PCM from the iPhone's Final Cut
  Camera, the ZV-1 (XAVC S) and the D5, and as AAC from Blackmagic Camera (Dolby Digital from the ZV-1 in AVCHD).
  All are decoded on the server; the iPhone decodes its own.
- **Different frame rates:** the iPhone's 60.00 fps against the ZV-1's 59.94. A sync is kept in audio samples, never
  in frames. When a clip is conformed by speed (PLAN.md §4.4), the conform is one more rate ratio (1000/1001),
  multiplied into the group's measured drift and applied to every member alike, so the external recording stays
  where the sync put it. Multicam angles are retimed by timestamps instead, and keep real time.
- **Cameras synced to each other.** The iPhone, the ZV-1 and the D5 filming one event line up by their scratch audio
  with the same method, recorder or not, and become angles of one multicam clip.
- **Weak or missing scratch audio.** A camera far from the speaker, wind, a muted phone: the sync must say when it
  isn't sure, not guess.

## 2. Three ways to find the offset, best first

1. **Timecode**, when both have it (whether the ZV-1 in AVCHD and the D5 write it is to be checked on real files): a BWF WAV's `TimeReference` (samples since midnight) and its `iXML`; a
   QuickTime file's timecode track; an LTC signal recorded on an audio channel (decoded by `nle-sync`). Exact, and
   free of drift where the devices were jammed or genlocked. The iPhone 17 Pro's genlock support makes this possible
   with the right accessory.
   **What the owner's files have** (2026-12-06): the iPhone writes **time-of-day** timecode (both Final Cut Camera
   and Blackmagic Camera); the ZV-1 writes **record-run** timecode (it counts only while recording, so it says
   nothing about the time of day); the D5's samples had no timecode track. So timecode lines up iPhone clips with each
   other, but not with the ZV-1 or the D5, unless the ZV-1 is set to free-run timecode preset to the time of day.
2. **The waveforms**, always available when both recorded sound: cross-correlation of the scratch audio with the
   external recording (§3).
3. **The recording times** in the files' metadata, used only to **narrow the search** for (2), since camera and
   recorder clocks are rarely set to the second. They can be off by more than seconds: in the samples the ZV-1
   wrote UTC−05:00 when the iPhone, at the same place, wrote UTC−04:00. So the window is widened by whole hours
   when nothing matches inside it, and a camera's offset, once found, is remembered for the rest of its clips.

## 3. The waveform method

Written from the published methods (generalised cross-correlation with phase transform, Knapp and Carter, 1976;
robust line fitting), not from any GPL implementation.

1. **Prepare.** Decode both to mono float, resample to 8 kHz (`rubato`, MIT), and high-pass at about 100 Hz to drop
   rumble and handling noise.
2. **Coarse match.** Compute an onset envelope (the rise in short-term energy, per 10 ms) for each, and cross-correlate
   the envelopes by FFT (`rustfft`, MIT / Apache-2.0) over the candidate range: the whole recording, or the window
   the recording times allow.
3. **Fine match.** Around the best coarse lag, cross-correlate the 8 kHz signals with the phase transform (GCC-PHAT),
   which sharpens the peak and resists the two microphones' different colour and reverberation. Then refine to a
   fraction of a sample at full rate by parabolic interpolation around the peak.
4. **Confidence.** The ratio of the peak to the next-highest peak outside it. Above a threshold the sync is
   automatic; below it the clip is flagged for review (§6). The thresholds are set from the owner's real recordings
   (§8).
5. **Drift.** For clips longer than a minute, measure the offset in windows (for example 10 s, every 30 s) along the
   overlap, and fit a line through them with a robust estimator (Theil–Sen), which ignores windows where one
   microphone heard something the other didn't. The line's slope is the rate ratio between the two clocks. Windows
   far from the line are reported, since they usually mean a dropout or a mistaken match.
6. **Many clips, one recording.** Each clip is matched against the recording independently, and the results are
   checked together: clips from one camera must keep their order and roughly the camera's clock spacing. A drift rate
   learned from long clips applies to the short clips of the same pair of devices.

## 4. What sync produces

A **sync group** in the project: the picture, its scratch audio, and each external recording, with

- the offset (in samples of the external recording, at sub-sample precision),
- the rate ratio (1.0 when no drift was measured),
- the method (timecode, waveform, manual) and its confidence,
- what is heard: by default the external recording, with the scratch **kept but muted** underneath for reference.

The group behaves as one clip on the timeline: trimming, moving and splitting it keeps everything in step.

Nothing is rewritten on disk. The rate ratio is applied when the audio is played and rendered, by resampling the
external recording by a few parts per million, which changes no pitch anyone can hear.

## 5. Where it runs

- **On the server**, as a media job, for footage already there: run when a folder of a shoot is added, or on demand.
  It has every file and the most time.
- **On the iPhone**, the same Rust crate (`nle-sync`) through the shared core, for footage not yet uploaded.
- The result is the same either way: the sync group in the project, from the same code.

## 6. The interface

- **One action, *Sync audio*,** on a selection of clips and recordings, a bin, or a whole shoot. It finds the pairs
  itself; it needs no choosing of which file goes with which.
- **A review list** after it: each clip, its match, the confidence as a plain word (sure, likely, unsure), and the
  drift when there was some. Sure matches are already applied.
- **For an unsure match:** both waveforms, one above the other, aligned at the best guess, with the next candidates
  one tap away and a nudge by frame or by millisecond.
- **Per clip, later:** switch between the external, the scratch, or both; resync; unlink.

## 7. Related automation, later

- Loudness normalisation of the external recording (EBU R 128), so every clip of a shoot plays at one level.
- Auto-ducking music under speech.
- Using the external recording's speech for captions.
- Switching multicam angles while playing (the syncing itself is in phase 2, §1).

## 8. How it is tested

- **Synthetic cases** in unit tests: one recording with known offsets, a known drift (resampled by a known ratio),
  added noise and reverberation, a missing stretch, a wrong recording in the set (which must be found unsure).
- **The owner's real recordings**, copied to the scratch drive, never to the repository: camera and recorder pairs as
  the owner actually shoots them. The spike (PLAN.md, 0c) reports for each: the offset found, its confidence, the
  drift, the time taken, and whether it was right by eye and by ear.
- **The bar:** every pair from a normal shoot synced automatically to within one audio sample at the start, and
  within a millisecond at the end of a 30-minute take.
