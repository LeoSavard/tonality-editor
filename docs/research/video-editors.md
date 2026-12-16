# Research: is there already a free editor that does this?

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub; begun in Tonalité NLE. Surveyed 2026-12-05.*

*Brought from tonality-nle with its history on 2026-12-16 (ONE-SERVER.md, step 1); tonality-nle is archived. Its PLAN.md, HANDOFF.md, MODULES.md and INSTALL.md, named below, stayed there: the video plan is now [VIDEO.md](../VIDEO.md) and [ONE-SERVER.md](../ONE-SERVER.md); the app's documents (APP.md) are tonalite-ios's; the ProRes RAW decoder's clean room and specification are its own, private (VIDEO.md, "ProRes RAW").*

## What was asked for

A non-linear video editor that:

1. runs on a **phone** (Android, ideally iPhone too) **and** a **Linux desktop**;
2. is **free**, ideally **open source**;
3. does **proxy editing** of footage kept on a **home server**: the phone or desktop edits light copies, and the
   originals never have to leave the server;
4. can **upload** files from the device's own storage into a project.

## The answer: nothing does all four

No editor found meets requirements 1 and 3 together. The desktop editors with good proxy workflows have no phone
version. The phone editors have no proxies and no server. The browser editors that run on both keep the media in the
browser, not on a server.

| Editor | Licence | Linux | Android | iPhone | Proxies | Server-hosted media | Upload from device |
|---|---|---|---|---|---|---|---|
| **Kdenlive** 26.04 | GPL-3.0 | yes | no (Termux hack only) | no | yes, mature | only via a mounted share | n/a |
| **Shotcut** 26.x | GPL-3.0 | yes | no | no | yes | only via a mounted share | n/a |
| **OpenShot** 3.5.1 | GPL-3.0 | yes | no | no | yes (new in 3.5.1, "Optimize Preview") | only via a mounted share | n/a |
| **Blender VSE** | GPL | yes | no | no | yes | only via a mounted share | n/a |
| **Videomator** 0.6.4 | AGPL-3.0 | no | yes (F-Droid), multitrack | no | no | no | local only |
| **LibreCuts**, **Open Video Editor** | open source | no | yes (F-Droid), simple | no | no | no | local only |
| **OpenCut** 0.3 (classic) | MIT | browser | browser; native apps on the roadmap for Q2 2027 | browser | not documented | no: media stays in the browser | yes, into the browser |
| **FreeCut** | MIT | browser (Chromium) | mobile not documented | no | yes, made **in the browser** (960×540, stored in OPFS) | no; has a headless render server | yes, into the browser |
| **Omniclip**, **Kimu**, **Klippy** | open source | browser | not documented | not documented | no | no | into the browser |
| **FilmCraft** (Unraid app) | — | a desktop app streamed through a Selkies web desktop | through a browser, as a remote desktop | same | not documented | yes, but it is a remote desktop, not a touch UI | — |
| **DaVinci Resolve** | proprietary, free tier | yes | no | **iPad only** | yes | Blackmagic Cloud (paid storage) | — |
| **CapCut** | proprietary, free tier | web only | yes | yes | no | its own cloud | yes |

Notes from the survey:

- **OpenCut** has the best claim to "web, desktop and mobile", but its classic editor is an early beta, a Rust
  rewrite is in design with outside contributions paused, and sources disagree on whether the repository is still
  active. Its roadmap puts a desktop alpha in Q4 2026 and phone apps in Q2 2027.
- **FreeCut** is the most technically interesting open browser editor (WebGPU, WebCodecs, OPFS, File System Access,
  exports in H.264, H.265 and AV1). Its proxies are generated *by the browser from a local file*, which is the
  opposite of what is wanted here: a phone would have to download the original first. It requires a desktop Chromium.
- **Kdenlive** with its proxy folder on an SMB or NFS share is the best interim answer on the Linux desktop, but it
  does nothing for the phone.
- **Clapshot** (self-hosted review and annotation) and **Cliparr** (clips from a personal media server, streamed
  through its own media proxy, decoded with WebCodecs) are not editors, but each shows a piece of the wanted design
  working.

## The owner's reference points

The owner edits on an iPhone with **LumaFusion** (for its depth: many tracks, keyframes, colour, audio) and finds
**CapCut**'s interface easier. Both are proprietary, keep the media on the device or in their own cloud, and have no
Linux version and no server-side proxies. They are the bar for the interface, not candidates (PLAN.md §6).

## RAW and HDR video, as of 2026-12

- **ProRes RAW** is recorded by the iPhone 17 Pro (Final Cut Camera 2.0, September 2025), which also brought Apple
  Log 2 and a genlock API. **ffmpeg** has a ProRes RAW decoder, with a Vulkan hardware path, reverse-engineered and
  merged in 2025; it gives the Bayer mosaic, which Tonalité's RAW ingest can take.
- **CinemaDNG** is a sequence of DNGs, which LibRaw (and so Tonalité) already reads.
- **MotionCam's MCRAW** (Android RAW video) is open for decoding; a Rust decoder is Apache-2.0.
- **Blackmagic RAW**'s SDK is free and runs on Linux, but its licence forbids redistribution.
- **HDR**: the iPhone records HLG (with Dolby Vision 8.4 metadata) by default, and Apple Log / Apple Log 2 in ProRes
  or HEVC.

## The owner's cameras (2026-12-06)

- **iPhone 17 Pro:** by default HEVC with HDR (HLG, with Dolby Vision metadata), 4K at 24 to 60 fps.
- **Sony ZV-1, AVCHD:** H.264 at 1920×1080, **60i** (24 Mbps FX or 17 Mbps FH), with Dolby Digital (AC-3) stereo;
  its 60p is in XAVC S, not AVCHD.
- **Nikon D5:** H.264 in MOV with stereo linear PCM; 4K UHD at 30, 25 or 24 fps (144 Mbps; three minutes at launch,
  29 min 59 s after a firmware update), 1080p at up to 59.94 fps (48 Mbps); a take is written across up to eight
  files of up to 4 GB.

## Why the gap exists

Desktop NLEs assume the media is on a local disk (or a share that looks like one); proxies are a cache beside it.
Browser NLEs assume the media is a file the user picked; proxies, if any, are made on the device. The wanted design
is a third shape: **the server owns the media and makes the proxies, the device only streams and edits them, and the
server renders the final export from the originals.** That is exactly the shape Tonalité already has for photos.

## Interim options, while this is built

- **Desktop:** Kdenlive, with the footage and its proxy folder on the home server's share.
- **Phone:** Videomator (F-Droid) for quick cuts, on footage synced to the phone.
- Neither shares a project with the other.

## Sources

- Sony ZV-1 specifications: <https://www.sony.co.uk/electronics/cyber-shot-compact-cameras/zv-1a/specifications>, <https://partners.sony.com.my/blogs/4659690766415_32296690974799/4659690766415_specifications>
- Nikon D5 movie specifications: <https://www.manualslib.com/manual/1275619/Nikon-D5.html?page=42>, <https://dslrbodies.com/cameras/older-camera-database/nikon-d5-specifications.html>
- iPhone 17 Pro video: <https://support.apple.com/109041>, <https://www.androidauthority.com/iphone-17-pro-camera-features-3596244/>

- ProRes RAW in ffmpeg: <https://phoronix.com/news/ffmpeg-prores-raw-vulkan>, <https://ffmpeg.org/doxygen/8.0/vulkan__prores__raw_8c_source.html>
- iPhone 17 Pro, ProRes RAW, Apple Log 2, genlock: <https://www.apple.com/newsroom/2025/09/apple-announces-final-cut-camera-2-0/>
- MotionCam decoder: <https://github.com/mirsadm/motioncam-decoder>, <https://docs.rs/crate/mcraw-tui/0.2.4>
- Blackmagic RAW SDK: <https://www.blackmagicdesign.com/developer/products/braw>

- Kdenlive 26.04: <https://kdenlive.org/news/releases/26.04.0/>, <https://planet.kde.org/kdenlive-2026-04-18-state-of-kdenlive-2026/>
- Kdenlive on Android, unofficially: <https://ivonblog.com/en-us/posts/termux-kdenlive>, <https://alternativeto.net/software/kdenlive/?platform=android>
- Shotcut: <https://shotcut.org/features/>, <https://shotcut.org/blog/new-release-26.01.30/>
- OpenShot 3.5.1 proxies: <https://www.linuxtoday.com/blog/openshot-3-5-1-video-editor-adds-new-optimize-preview-built-in-proxy-workflow/>
- Videomator: <https://f-droid.org/packages/org.videomator/>; LibreCuts: <https://f-droid.org/en/packages/com.tharunbirla.librecuts/>; Open Video Editor: <https://f-droid.org/en/packages/io.github.devhyper.openvideoeditor/>
- OpenCut: <https://github.com/opencutvideo/Opencut>, <https://pireel.com/en/blog/opencut-open-source-video-editor>, <https://donkeycut.com/blog/opencut-alternative>
- FreeCut: <https://www.greptile.com/grepository/walterlow/freecut/docs/media-processing-services>, <https://www.greptile.com/grepository/walterlow/freecut/docs/headless-server-and-rendering>
- FilmCraft: <https://selfhostedworld.com/software/filmcraft>
- Kimu: <https://github.com/trykimu/videoeditor>; Clapshot: <https://github.com/elonen/clapshot>; Cliparr: <https://awesome.ecosyste.ms/projects/github.com%2Ftechsquidtv%2Fcliparr>
- DaVinci Resolve for iPad: <https://apps.apple.com/app/id1581363826>
