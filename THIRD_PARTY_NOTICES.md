# Third-party notices

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Generated sections (Rust crates via `cargo about`, npm packages via a licence report) are added by CI at release.
This hand-kept section covers code and data that Tonalité ports or embeds directly.

## LibRaw — CDDL-1.0 (LibRaw also offers LGPL-2.1; Tonalité uses CDDL-1.0)
Copyright LibRaw LLC. Source: https://github.com/LibRaw/LibRaw, tag 0.22.2, vendored at `third_party/libraw`.
LibRaw uses code from dcraw.c by Dave Coffin; LibRaw does not use dcraw's restricted code.
The full CDDL-1.0 text is in `third_party/libraw/LICENSE.CDDL`.
`web/libraw/build.sh` compiles the same sources, unmodified, to WebAssembly for developing in the browser alone;
images built with `BROWSER_RAW=1` (the default) carry it in the web app, under the same licence.

## Emscripten and the runtime it compiles in — MIT OR NCSA; MIT; Apache-2.0 WITH LLVM-exception
The browser's LibRaw build (`web/libraw/build.sh`) is made with Emscripten (the Emscripten authors;
MIT or the University of Illinois/NCSA licence), whose generated JavaScript loads it. Compiled into that
WebAssembly: musl libc (Rich Felker et al., MIT) and LLVM's libc++, libc++abi and compiler-rt (the LLVM
project, Apache-2.0 WITH LLVM-exception, whose exception waives the attribution requirement for compiled
binaries). Licence texts: Emscripten's `LICENSE`, `system/lib/libc/musl/COPYRIGHT`, `system/lib/libcxx/LICENSE.TXT`.

## vkdt — BSD-2-Clause
First published by hanatos on GitHub: https://github.com/hanatos/vkdt. Ported shaders:
`shaders/ingest/hilite_*.wgsl`, `shaders/ingest/rcd_*.wgsl` (from vkdt @ 13756b3e).

Copyright 2019 Johannes Hanika

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
   disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
   disclaimer in the documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## Compact-ICC-Profiles — CC0-1.0
Clinton Ingram. `assets/icc/sRGB-v4.icc`, `assets/icc/DisplayP3-v4.icc`, `assets/icc/AdobeCompat-v4.icc`.

## Inter — SIL Open Font License 1.1
Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter), release 4.1.
`assets/fonts/InterDisplay-Regular.ttf` and `assets/fonts/InterDisplay-Bold.ttf`, unchanged, compiled into the
worker (module `video-editor`), which draws a timeline's titles with them. The licence's full text is in
`assets/fonts/LICENSE` (in the image, /usr/share/doc/tonality/Inter-LICENSE).

## LittleCMS — MIT
Soft proofing (`crates/api/src/proof.rs`) composes its transforms with LittleCMS 2, whose C sources the lcms2-sys
crate vendors and compiles in (builds with the `proof` module only); the lcms2 crate (Kornel Lesiński, MIT) wraps them. Source: https://github.com/mm2/Little-CMS.

MIT License

Copyright (c) 2023 Marti Maria Saguer

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## QR Code generator library — MIT
The pairing code a phone scans (`crates/api/src/devices.rs`, builds with the `devices` module only) is drawn by the
`qrcodegen` crate. Source: https://www.nayuki.io/page/qr-code-generator-library.

Copyright (c) Project Nayuki. (MIT License)

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:
- The above copyright notice and this permission notice shall be included in all copies or substantial portions of
  the Software.
- The Software is provided "as is", without warranty of any kind, express or implied, including but not limited to
  the warranties of merchantability, fitness for a particular purpose and noninfringement. In no event shall the
  authors or copyright holders be liable for any claim, damages or other liability, whether in an action of
  contract, tort or otherwise, arising from, out of or in connection with the Software or the use or other dealings
  in the Software.

## jpeg-encoder — (MIT OR Apache-2.0) AND IJG
This software is based in part on the work of the Independent JPEG Group.

## libjpeg-turbo — IJG licence; BSD-3-Clause; Zlib
Copyright the libjpeg-turbo Project (D. R. Commander and contributors) and Thomas G. Lane, Guido Vollbeding and the
Independent JPEG Group. Source: https://github.com/libjpeg-turbo/libjpeg-turbo. LibRaw decodes lossy (JPEG-compressed)
DNGs through its libjpeg API; the TurboJPEG API is not used. The released single file links it in statically, from the
build machine's own package (`crates/libraw-sys/build.rs`, `TONALITY_STATIC_LIBS`); the image and other builds use
the system's shared library. For a program that links it statically, its licences ask for this sentence in the
documentation, which NOTICE also carries: this software is based in part on the work of the Independent JPEG Group.

## Svelte, SvelteKit and Tailwind CSS — MIT
The web app (`web/`) is compiled by SvelteKit and Svelte, and its pages carry their runtime, with what that runtime
brings: devalue, esm-env and clsx. Its styles are made by Tailwind CSS, whose base styles are part of them. Each is
used unmodified from npm, under the MIT licence:

- Svelte: Copyright (c) 2016-2025 Svelte Contributors (https://github.com/sveltejs/svelte).
- SvelteKit: Copyright (c) 2020 the SvelteKit contributors (https://github.com/sveltejs/kit).
- devalue: Copyright (c) 2018-19 the devalue contributors (https://github.com/rich-harris/devalue).
- esm-env: Copyright 2022 Benjamin McCann (https://github.com/benmccann/esm-env).
- clsx: Copyright (c) Luke Edwards (https://github.com/lukeed/clsx).
- Tailwind CSS: Copyright (c) Tailwind Labs, Inc. (https://github.com/tailwindlabs/tailwindcss).

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## ts-rs — MIT
Aleph Alpha GmbH and the ts-rs contributors. A build-time code generator: it writes `web/src/lib/generated/` from
`tonality-color`'s types (`--features ts`) and is not compiled into the published image.

## Temml — MIT
Ron Kok and the Temml contributors (a fork of KaTeX, MIT). A build-time converter: `web/scripts/glossary.mjs`
turns the glossary's TeX into the MathML in `web/src/lib/glossary/mathml.json`; no Temml code is shipped.

## libgomp — GPL-3.0 with the GCC Runtime Library Exception
Linked for OpenMP in LibRaw: statically in the released single file, as a shared library elsewhere. The exception
permits distributing it, linked either way, with non-GPL software compiled by GCC.

## Denoising and sharpening
À-trous wavelet shrinkage after Starck & Murtagh; Richardson (1972) and Lucy (1974) deconvolution. Implemented in
`shaders/detail/` from the published methods.

## ACES Reference Gamut Compression — formulas and constants
Academy Software Foundation, aces-core, Apache-2.0. Implemented in `shaders/develop/gamut.wgsl`.

## Spectra for black and white — colour-science (BSD-3-Clause) data; Jakob and Hanika (2019)
`crates/color/src/spectral_data.rs` holds the CIE 1931 2° colour-matching functions and the D65 illuminant at
380–730 nm in 10 nm steps, exported from colour-science 0.4.7 (Copyright 2013 Colour Developers, BSD-3-Clause,
https://github.com/colour-science/colour), which distributes the CIE's standard data; and a few of its Jakob
2019 spectra as test references, and CIE daylight's basis functions S0, S1, S2. `crates/color/src/spectral.rs` implements the spectral upsampling of W. Jakob
and J. Hanika, "A Low-Dimensional Function Space for Efficient Spectral Upsampling", Computer Graphics Forum
38(2), 2019, from the paper; no code was copied.

## OKLab
Björn Ottosson, "A perceptual color space for image processing" (2020). Constants in `shaders/common/color.wgsl`.

## PCG hash
Jarzynski & Olano, "Hash Functions for GPU Rendering", JCGT 9(3), 2020. `shaders/common/hash.wgsl`.

## Krystek's Planckian locus approximation; Fritsch–Carlson monotone interpolation
Published algorithms; implemented in `crates/color`.

## Lens correction models and data
- **lensfun database** — the lensfun contributors, CC BY-SA 3.0 (https://github.com/lensfun/lensfun, `data/db`).
  Downloaded by the api at run time into the worker's cache and never shipped in the image. The distortion
  (PTLens, poly3, poly5), lateral CA (poly3, linear) and vignetting (Pablo D'Angelo) models are implemented in
  `crates/raw/src/lensfun.rs` from lensfun's published documentation; the LGPL-3.0 library is not used.
- **PanoTools normalized radius** — the PanoTools wiki's definition of the lens correction model's radius.
- **DNG opcodes** — `WarpRectilinear`, `FixVignetteRadial`, per Adobe's DNG Specification 1.7 (`crates/raw/src/lens.rs`).

## Machine-learning models — weights are licensed separately from code
`tonality-ml` (module `masks`) runs four models, shipped only in the `-ml` image. Their Rust code in `crates/ml-models/` is
generated by burn-onnx from each model's ONNX graph; the weights are downloaded (pinned by SHA-256) and
converted by the Dockerfile's `ml-onnx` stages, for that image and for `dev/ml-models`.

- **YuNet** (face detection, `face_detection_yunet_2023mar.onnx`) — MIT. Copyright Shiqi Yu.
  Source: https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet.
- **BiRefNet lite** (subject mask) — MIT. Copyright Peng Zheng and contributors. Source:
  https://github.com/ZhengPeng7/BiRefNet; ONNX export https://huggingface.co/onnx-community/BiRefNet_lite-ONNX.
  Paper: Zheng et al., "Bilateral Reference for High-Resolution Dichotomous Image Segmentation", CAAI AIR 2024.
- **MediaPipe multi-class selfie segmentation** (hair, face skin, body skin, clothes) — Apache-2.0. Copyright
  Google LLC. Source: https://ai.google.dev/edge/mediapipe/solutions/vision/image_segmenter; converted from
  TFLite to ONNX with tf2onnx (Apache-2.0).
- **Depth Anything V2 Small** (relative depth, for depth masks) — Apache-2.0. Copyright the Depth Anything V2
  authors (Lihe Yang et al.). Source: https://github.com/DepthAnything/Depth-Anything-V2; ONNX export
  https://huggingface.co/onnx-community/depth-anything-v2-small, simplified at 518 × 518 with onnxsim
  (Apache-2.0). Only the Small model is Apache-2.0: the Base and Large weights are CC-BY-NC-4.0 and not used.
  Paper: Yang et al., "Depth Anything V2", NeurIPS 2024.

The two MIT licences among them, as their publishers give them: MIT asks for its notice with every copy of the
weights.

YuNet, https://github.com/opencv/opencv_zoo/blob/main/models/face_detection_yunet/LICENSE:

```
MIT License

Copyright (c) 2020 Shiqi Yu <shiqi.yu@gmail.com>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

BiRefNet, https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE (the licence the weights' model card names):

```
MIT License

Copyright (c) 2024 ZhengPeng

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Add-ons (`addons/`) are built by each server for itself and never distributed by Tonalité; their recipes name the
models they fetch:

- **Depth Anything 3 Metric-Large** (add-on `depth-da3`) — code and weights Apache-2.0. Copyright 2025 The Depth
  Anything 3 Team (ByteDance Seed). Source: https://github.com/ByteDance-Seed/Depth-Anything-3 (commit `3d835ec`);
  weights https://huggingface.co/depth-anything/DA3METRIC-LARGE (revision `4010e39`). The DA3 Large, Giant and
  Nested weights are CC BY-NC 4.0 and not used. Paper: Lin et al., "Depth Anything 3: Recovering the Visual Space
  from Any Views", arXiv 2511.10647, 2025.
- **ViTMatte** (add-on `matte-vitmatte`) — code MIT, Copyright (c) 2023 Hust Vision Lab. Source:
  https://github.com/hustvl/ViTMatte; weights https://huggingface.co/hustvl/vitmatte-base-composition-1k (revision
  `bf486d0`, card metadata apache-2.0), loaded and exported through Hugging Face transformers (Apache-2.0). Trained on
  Adobe's Composition-1k, whose dataset terms are understood to limit models trained on it to non-commercial use:
  the reason it is an add-on, built by each server for its own use. Paper: Yao et al., "ViTMatte: Boosting Image
  Matting with Pretrained Plain Vision Transformers", Information Fusion, 2024.
- **BiRefNet HR-matting** (add-on `subject-hr`, 2048 × 2048) — MIT by its model card, which doesn't state its
  training data. Copyright Peng Zheng and contributors. Weights and code
  https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting (revision `5d6b6f8`), exported to ONNX in the recipe.
- **BiRefNet lite** (add-on `subject-small`, 768 × 768: the shipped model's network, for a GPU the shipped graph
  doesn't fit) — MIT. Copyright Peng Zheng and contributors. Weights and code
  https://huggingface.co/ZhengPeng7/BiRefNet_lite (revision `aa62cd8`), exported to ONNX in the recipe. Paper for
  both: Zheng et al., "Bilateral Reference for High-Resolution Dichotomous Image Segmentation", CAAI AIR, 2024.
- **SAM 2.1** (add-on `segment-sam21`: a mask for each person) — code and weights Apache-2.0. Copyright (c) Meta
  Platforms, Inc. and affiliates. Source: https://github.com/facebookresearch/sam2; weights
  https://huggingface.co/facebook/sam2.1-hiera-base-plus (revision `b732075`), and, chosen in the recipe,
  `sam2.1-hiera-tiny` (`de431c4`), `sam2.1-hiera-small` (`ee5bba1`) and `sam2.1-hiera-large` (`665f8e2`), loaded
  and exported through Hugging Face transformers (Apache-2.0). Paper: Ravi et al., "SAM 2: Segment Anything in
  Images and Videos", arXiv 2408.00714, 2024.
- The recipes' build images (not shipped) use PyTorch (BSD-3-Clause), ONNX Runtime (MIT), onnxscript (MIT), timm
  (Apache-2.0), kornia (Apache-2.0) and einops (MIT).

## exrs (`exr` crate) — BSD-3-Clause
Copyright (c) 2020 Johannes Vollmer and contributors. Used unmodified from crates.io to write OpenEXR files
(`tonality_merge::hdri`). Redistributions in binary form reproduce this notice; neither the name of the
copyright holder nor the names of its contributors may be used to endorse or promote products derived from it
without specific prior written permission. Provided "as is", without warranty of any kind.

## Panorama, HDR and focus-stack methods — from the papers
Brown and Lowe (IJCV 2007), Shum and Szeliski (IJCV 2000), Horn (JOSA A 1987), Lucas and Kanade (IJCAI 1981),
Burt and Adelson (ACM ToG 1983), Goldman and Chen (ICCV 2005), Ward's RGBE (Graphics Gems II, 1991), ISO 12232.
Places matched where frames hold no corner (`tonality_merge::places`): Shi and Tomasi, "Good features to track"
(CVPR 1994), and Lucas and Kanade's structure tensor for how surely a patch says where it is.
A burst merged on the mosaic (`tonality_merge::burst`): Hasinoff, Sharlet, Geiss, Adams, Barron, Kainz, Chen and
Levoy, "Burst photography for high dynamic range and low-light imaging on mobile cameras" (SIGGRAPH Asia 2016);
Monod, Delon and Veit, "An analysis and implementation of the HDR+ burst denoising method" (IPOL 2021); Wronski,
Garcia-Dorado, Ernst, Kelly, Krainin, Liang, Levoy and Milanfar, "Handheld multi-frame super-resolution" (SIGGRAPH
2019). The adjustment's loss and method: Huber (Annals of Mathematical Statistics, 1964), Levenberg (1944),
Marquardt (1963).
The phone's own merge (`tonality_merge::stitch`, Tonalité for iPhone's `Stitch` written again; the owner's own
Apache-2.0 work, itself written from the papers its NOTICE cites): Brown and Lowe (IJCV 2007) and Szeliski, "Image
alignment and stitching: a tutorial" (2006); Shi and Tomasi (CVPR 1994) and Lucas and Kanade (IJCAI 1981) for the
corners and how surely a patch says where it is; D. C. Brown, "Decentering distortion of lenses" (Photogrammetric
Engineering, 1966), for the radial terms; Kopf, Uyttendaele, Deussen and Cohen, "Capturing and viewing gigapixel
images" (SIGGRAPH 2007), for the lens fitted with the frames; Irani and Anandan, "A unified approach to moving
object detection in 2D and 3D scenes" (IEEE PAMI, 1998), for a plane plus parallax; Zaragoza, Chin, Brown and Suter,
"As-projective-as-possible image stitching with moving DLT" (CVPR 2013), and Zhang and Liu, "Parallax-tolerant
image stitching" (CVPR 2014), for the idea of a frame warped a little; Boykov and Kolmogorov, "An experimental
comparison of min-cut/max-flow algorithms for energy minimization in vision" (IEEE PAMI, 2004), and Kwatra, Schödl,
Essa, Turk and Bobick, "Graphcut textures" (SIGGRAPH 2003), for the seams; Catmull and Rom (1974) and Keys (IEEE
TASSP, 1981) for the cubic resampling; Huber, Levenberg and Marquardt as above. Its sines, arctangents, exponentials
and logarithms are its own (`stitch::steady`), the same on every machine: the argument reductions after W. J. Cody
and W. Waite, *Software Manual for the Elementary Functions* (Prentice-Hall, 1980), and each function's power series.
Implemented from the publications; no code was copied.

## ExifTool — Perl licence (Artistic or GPL)
Copyright Phil Harvey. Runs as a separate program in the image.

## libheif — LGPL-3.0-or-later
Copyright Dirk Farin. Present only in images built with `--build-arg HEIF=1`, which is not how the published
image is built. Tonalité never links a HEIF decoder: `tonality_raw::decoded` runs whichever one it finds as a
separate program, the same boundary as ExifTool, so no LGPL code is linked into the Tonalité binary. Anyone
redistributing an image built that way also inherits HEVC patent-pool obligations, which are independent of
this copyright licence.

## FFmpeg — LGPL-2.1-or-later

Module `video` (docs/VIDEO.md) runs `ffmpeg` and `ffprobe` as separate programs: to read a film's streams, decode its
frames, and encode a render. Tonalité never links FFmpeg. An image built with `--build-arg VIDEO=1` holds FFmpeg 7.1.3,
built from its release (pinned by SHA-256) without `--enable-gpl`, `--enable-nonfree` or `--enable-version3`, so
under the LGPL 2.1 or later; its `COPYING.LGPLv2.1` and `LICENSE.md` are in `/usr/share/doc/tonality/ffmpeg/`, and its
source is the release named in the Dockerfile. Other images hold no FFmpeg. HEVC, which the iPhone records, is under
patent pools whatever the decoder's licence; decoding it is that build's consequence (docs/VIDEO.md).

## SVT-AV1 — BSD-3-Clause-Clear (with the Alliance for Open Media Patent License 1.0); dav1d — BSD-2-Clause

The AV1 encoder and decoder the module's FFmpeg is built with, Debian's packages (`libsvtav1enc2`, `libdav1d7`), only in
images built with `--build-arg VIDEO=1`. Their copyright files are in `/usr/share/doc/libsvtav1enc2/` and
`/usr/share/doc/libdav1d7/`.

## NVIDIA's codec headers (nv-codec-headers) — MIT; libva — MIT; Mesa's and Intel's VA-API drivers — MIT

Only in images built with `--build-arg FORMATS=1` (module `video-formats`, which the installer passes with it). The
module's FFmpeg is built with NVIDIA's codec headers (Debian's `libffmpeg-nvenc-dev`), which load the NVIDIA driver's
own encoder library when it runs, from the driver the container is given; and with libva (`libva2`, `libva-drm2`).
The image holds the VA-API drivers for AMD and Intel GPUs: Mesa's (`mesa-va-drivers`) and Intel's media driver
(`intel-media-va-driver`, its free build in Debian's main). The headers' copyright is in
`/usr/share/doc/tonality/ffmpeg/`; the others' in `/usr/share/doc/<package>/`. HEVC is under patent pools whatever
the encoder's licence: encoding it is that build's consequence (docs/VIDEO.md).

## MPL-2.0 crates: buildid, colored
Used unmodified from crates.io through burn and CubeCL. MPL-2.0 applies to these crates' own files; their source
is at https://crates.io/crates/buildid and https://crates.io/crates/colored.

## Independent JPEG Group
This software is based in part on the work of the Independent JPEG Group.
