# Open gate without ProRes RAW's size

*Part of Tonalité NLE, by LeoSavard on GitHub. Investigated 2026-12-08; the test app is written, not yet run.*

## The question

The owner shoots ProRes RAW on the iPhone 17 Pro mainly for **open gate** (the whole sensor, 4:3). ProRes RAW costs
about 2.7 Gbit/s (20 GB a minute) and an external SSD. Can an app record open gate and encode it into something far
smaller (10-bit HEVC, or ProRes) **before it is stored**?

## What is known

- **Apple's apps:** Final Cut Camera does not let the owner record ProRes RAW to an external drive on the owner's phone
  (2026-12-08); Blackmagic Camera does. Final Cut Camera's codecs there: HEVC, ProRes 422 LT, 422, 422 HQ.
- **Other apps record open gate in HEVC already**, but reportedly in Rec.709 only, or in Apple Log at 1920×1440
  (Blackmagic Camera, OpenCam). Full-resolution open gate in a log curve seems to be RAW only.
- **An app can receive the RAW frames in memory.** Apple DTS: ProRes RAW works with `AVCaptureVideoDataOutput` as
  well as `AVCaptureMovieFileOutput`, with the pixel format `kCVPixelFormatType_96VersatileBayerPacked12` (forum
  thread 814335). The iOS 26.5 SDK defines it as `'btp2'`: *"Bayer 12-bit little-endian, packed 12-bits per
  component in 96-bits; Bayer pattern (sensel ordering) and other raw conversion information is described via
  buffer attachments"*. So the frames are **uncompressed** Bayer: the phone needs no ProRes RAW decoding at all.
  `'bp16'` (16-bit Bayer) also exists in the SDK; whether the data output offers it is a survey question.
- **Reported:** 4224 × 3024 (the whole sensor's view, binned from 48 MP), 60 fps, on an iPhone 17 Pro Max (a
  developer's field notes, m-mode.cam). The packing is undocumented; one developer unpacked it with Metal.
- **The API's rules (SDK headers):** formats are found by their subtype `'btp2'`; white balance must be locked
  (`setWhiteBalanceModeLocked(with:)`) before `recommendedMovieMetadata(forVideoCodecType:assetWriterOutputFileType:)`
  may be asked for; `videoRotationAngle` must be 0 (RAW buffers are not rotated); stabilisation is only metadata
  for ProRes RAW; with a ProRes RAW format active, `deliversPreviewSizedOutputBuffers` gives Apple-processed 4:2:2
  buffers meant for proxy recording. `AVVideoCodecType.proResRAW` / `.proResRAWHQ` and `AVCaptureColorSpace_AppleLog2`
  exist from iOS 26.
- **Not known:** whether the phone's hardware HEVC encoder takes 4224 × 3024 (the HEVC standard allows 8192 × 4320;
  Apple documents no iPhone limit); whether developing and encoding 12.8 MP at 60 fps keeps up and stays cool.

## The recorder this points to

Bayer frames from the data output → developed on the GPU by Tonalité's RAW pipeline (highlight reconstruction,
demosaic, colour), its WGSL turned into Metal by naga, as PLAN.md §5 plans anyway → encoded by VideoToolbox →
written with sound. About 100–200 Mbit/s instead of 2.7 Gbit/s: 15 to 25 times smaller, internal storage enough.

What it writes is the owner's choice, later:

| | Keeps | Others can open it |
|---|---|---|
| HEVC 10-bit, Apple Log 2 | most of the range; white balance fixed at capture | yes |
| HEVC 10-bit, camera colour before white balance under our own log curve (the server's RAW-proxy form, PLAN.md §4.8) | white balance and exposure adjustable in Tonalité NLE | flat without our metadata |
| ProRes 422 HQ or LT | as Apple Log 2, intra-frame | yes; only 3 to 6 times smaller than RAW |

## The test app: `ios/OpenGateLab`

Written 2026-12-08 on the server, compiled for iOS 26.5 on the owner's Mac (unsigned; signing needs the Mac's own
session). It writes everything to a folder the user picks, on an external SSD, for analysis off the phone:

1. **Survey:** every format of every back camera (subtype, size, frame rates, colour spaces, binning, field of
   view) → `formats.json`.
2. **RAW capture:** the main camera's largest `'btp2'` format at 60 fps (or 30), white balance locked; the frames
   written to a ProRes RAW movie by Apple's encoder (`raw.mov`), and frames 0, 1, 2, 30 and 60 dumped as their raw
   buffers with every attachment (`frameNNNN.*.bin`, `.json`); arrival times, drops and refusals → `stats.json`.
   **The packing is then worked out by comparison:** the clean decoder (`tonality-nle-prores-raw`) decodes
   `raw.mov`, and the dumps of the same frames are fitted to its mosaic. That is black-box work on our own
   recordings, clean-room safe (docs/CLEAN-ROOM.md).
3. **HEVC encoder:** VideoToolbox sessions with the hardware encoder required, HEVC Main 10, at 4224 × 3024,
   4032 × 3024 and 3840 × 2160; 240 synthetic frames each, as fast as accepted → `encoder.json`.

Build and install, on the Mac (the team, bundle ID and device are the owner's, passed in, never stored):
`TEAM=… BUNDLE=… DEVICE=… ios/OpenGateLab/build-and-install`. The team is listed by
`security find-identity -v -p codesigning` and Xcode's accounts; the device by `xcrun devicectl list devices`.

## Sources

- Apple Developer Forums 814335 (ProRes RAW with `AVCaptureVideoDataOutput`, Apple DTS):
  <https://developer.apple.com/forums/thread/814335>; 825883 (Bayer RAW, ProRAW): <https://developer.apple.com/forums/thread/825883>
- M-MODE field notes (4224 × 3024, 60 fps, 12-bit packed): <https://m-mode.cam/resources/field-notes/raw-8-raw-9-proraw>
- AVFoundation API diffs, Xcode 26.0 RC and 26.1 b1: <https://github.com/dotnet/macios/wiki/AVFoundation-iOS-xcode26.0-rc>,
  <https://github.com/dotnet/macios/wiki/AVFoundation-iOS-xcode26.1-b1>
- Open gate in other apps: <https://petapixel.com/2025/09/26/you-can-actually-record-prores-raw-open-gate-internally-on-iphone-17-pro/>,
  <https://www.cined.com/blackmagic-camera-app-3-1-2-update-for-ios-released-adds-1920x1440-open-gate-and-polishes-3-1-features/>,
  <https://epictutorials.com/blogs/articles/opencam-for-iphone-open-gate-video-with-apple-log>
- The iOS 26.5 SDK's `CVPixelBuffer.h`, `AVCaptureVideoDataOutput.h`, `AVCaptureSession.h`, `AVVideoSettings.h`.
