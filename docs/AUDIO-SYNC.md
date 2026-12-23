# Audio sync — an external microphone and the camera's scratch audio

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub; begun in Tonalité NLE. A plan, of which the first part is built (2026-12-23): "What is built", at the end.*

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

## 9. What is built (2026-12-23)

The owner's request that day: "Selecting a video and an audio and pressing a sync button runs the two files through a
series of checks to match them", on the server's timeline and the phone's.

**Built.**

- **The method** (§3), `tonality_video::sync` (`crates/video/src/sync.rs`, cargo feature `timeline`), and the same
  line for line on the phone (tonalite-ios `Cut/SoundMatch.swift`), both held to `contract/server/sound-match.json`:
  the sounds the tests make from the numbers written there must be found in the same places by both. Both sounds are
  read in mono at 8 kHz. Coarse: each sound's onsets (the rise of its loudness, a hundred a second) correlated at
  every lag at once, the six best lags kept. Fine: at each, windows of 4.1 s along what the two share, correlated
  with the phase transform (the magnitude raised to 0.8, the band 100 Hz to 3.6 kHz), each giving the lag there to a
  fraction of a sample; the candidate whose windows agree most is the match. Drift: where the windows span a minute
  or more, the median of the slopes between them (Theil–Sen) is the rate. No resampling library and no FFT library:
  the transform is forty lines, so the phone's is the same one.
- **The series of checks** (§2), `sync::check`, each with a sentence saying what it found: `sound` (both files have
  some), `waveform` (the match, and how many stretches agree), `drift` (the clocks' rate, or that the stretch is too
  short to tell), `timecode` (a film's timecode or a Broadcast Wave file's time reference: agreeing with the sounds
  makes the match sure; standing in for them, as "likely", where the sounds found nothing and the timecodes put the
  two together), `clock` (the files' dates against the match: a second opinion, which says so when a clock is a
  whole number of hours off).
- **How sure** (§3.4), in the review's words: *sure*, *likely*, *unsure*. Sure and likely matches are laid at once;
  an unsure one waits for "Use it".
- **The route.** `POST /api/video/sync` `{ video, audio }` (two clips' keys): the report. Also at
  `/api/device/library/video/sync` (docs/VIDEO.md, "Sync audio").
- **The action** (§6), on the timeline's page and on the phone's: a clip (or several) and one sound chosen, and Sync.
  What it does to the timeline is one rule on both, `syncSound` (docs/VIDEO.md, "Sync audio").

**Not built, in the order it matters.**

1. **A recorder's own files in the library: built on the server and the web, 2026-12-23** (docs/VIDEO.md,
   "Sounds in the library"). A WAV, a Broadcast Wave file, FLAC, AIFF, M4A or MP3 in a videos folder, or imported
   from the browser, is a clip of sound alone (`Clip::sound_only`): probed, previewed as AAC, shown in the library
   with a sound's mark, and laid on a timeline as a sound, to sync or to keep. The time reference of a Broadcast
   Wave file is read (`Clip::time_of_day`) and is the checks' timecode. The phone's side is its P-48.
2. **The thresholds on real recordings** (§8). They are set on synthetic sounds (noise in bursts, another
   microphone's echo and hiss, AAC at 48 kb/s through ffmpeg): `Z_MIN`, the verdict's limits, `RIVAL`. The owner's
   camera and recorder pairs are to say whether "sure" is sure.
3. **The sync group** (§4): a synced sound is a sound like any other once moved into place, whole (never cut: the
   owner, 2026-12-23). It doesn't follow its clip when the
   clip is trimmed or moved (it says what it was synced to, `sync.to`, so Sync pressed again puts it right).
4. **Drift by resampling** (§4). A drift that would move the sound more than 20 ms over the piece is played out
   through the sound's `speed`, which every player and the export already keep the pitch of (ffmpeg's `atempo`, at
   1.00008): the owner is to judge by ear whether that is clean enough on speech, against a resample by parts in a
   million. A smaller drift is split about the piece's middle.
5. Finding the pairs of a whole shoot by itself (§6), split recordings (§1), LTC on a sound channel (§2.1), the
   clocks narrowing the search (§2.3: every lag is searched, which an hour against an hour does in seconds), the
   waveforms side by side for an unsure match with a nudge (§6), multicam angles (§1), the full-rate refinement of
   §3.3 (the lag is found to a fraction of a sample at 8 kHz, a few tens of microseconds).

