# A mask for each person: SAM 2.1's sizes, measured (2026-12-21)

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

The add-on `segment-sam21` (addons/README.md) gives each person in a photo a mask of their own. This is how it was
built and how its size was chosen. Everything here was judged by numbers, never by looking at the photos.

## How people are found and prompted

- **With a face** (YuNet): a point on the face (the nose landmark) and a box grown from the face to the person's
  extent in the subject mask (BiRefNet): two face widths either side at most, halfway to a neighbouring face, down to
  the subject's lowest row in that span, up over hair or a hat (`people::face_prompts`). Of SAM's three candidates, the
  one it scores best is kept.
- **Without a face in view**: what is left of the subject once those people are taken out, in pieces of at least 1 % of
  the photo where the parts model (MediaPipe multi-class) sees hair, skin or clothes over half of the piece; each is
  prompted with its box and a point inside it, and kept where SAM scores it 0.8 or more and it is mostly no one else's
  (`people::faceless_prompts`).
- **Overlaps**: each pixel goes to the person whose mask is surest of it; the others keep no more than what that
  person leaves (`people::separate`). Then largest first: `person-1`, `person-2`…

Three ways of prompting a face were measured against SAM 3 (below), on the fixture photos with a face (6 faces):

| Prompt | IoU with SAM 3's "person" holding the face | IoU with SAM 3 given the same prompt |
|---|---|---|
| A point on the face | 0.27 (min 0.09): SAM keeps the face or the head | 0.61 |
| The point and the box | **0.91** (min 0.63) | **0.90** (min 0.73) |
| The point, the box and the other faces outside | the same: no fixture has two faces | |

## The sizes against SAM 3

The reference is SAM 3 (Meta; the SAM License, not Apache-2.0: a test reference only, never ported, shipped or kept),
run in PyTorch through transformers 5.27.1 in a throw-away container: `Sam3TrackerModel` given the same prompts, and
`Sam3Model` with the text "person" (score 0.5 or more) for how many people there are. SAM 3.1 is published only as a
checkpoint for Meta's own `sam3` package (`sam3.1_multiplex.pt`, a video model), with no transformers weights, so SAM 3
was used. SAM 2.1's sizes run as the add-on runs them: through burn on the GPU, the encoder in f16 and the decoder in
f32. The fixtures are the release check's 16 photos (dev/release/fixtures.tsv), 15 of which decode; 6 have a face.
SAM 3's text finds 17 people in 9 of them, 9 of those in `IMG_1768.CR2`.

| Size | IoU with SAM 3, same prompt (mean, min) | IoU with Large (mean, min) | Boundary F at 2 px, with SAM 3 | People (SAM 3's text: matched / spurious / missed) | Encoder (warm), decoder a person | GPU, f16 (f32) |
|---|---|---|---|---|---|---|
| Tiny | 0.83, 0.62 | 0.83, 0.65 | 0.42 | 14 (12 / 2 / 5) | 0.17 s, 0.04 s | 1.4 GB |
| Small | 0.62, 0.07 | 0.57, 0.10 | 0.24 | 8 (5 / 3 / 12) | 0.23 s, 0.04 s | 1.4 GB |
| **Base+** | **0.90, 0.73** | 0.86, 0.63 | 0.56 | **12 (12 / 0 / 5)** | 0.22 s, 0.04 s | 1.6 GB (6.1 GB) |
| Large | 0.85, 0.68 | 1 | 0.54 | 12 (12 / 0 / 5) | 0.31 s, 0.04 s | 1.7 GB, 2.2 GB on its first run (6.7 to 7.0 GB) |

Loading the weights adds 0.4 s (Tiny) to 1.5 s (Large) to the first photo after the models program starts. The
decoder takes 0.35 GB beside the encoder.

- **No size is within IoU 0.95 of Large.** Large in f16 is itself off: its embedding is 0.014 from ONNX Runtime's on
  average (correlation 0.9985), past the limits Base+, Small and Tiny keep (0.003, 0.9998 and better). Against SAM 3,
  Base+ agrees as well as Large does, or better.
- **Small scored far lower than Tiny**, though burn computes what ONNX Runtime does on these photos (IoU 0.90 to 0.99
  between the two) and ONNX Runtime what PyTorch does. The low scores are the transformers port of Small as it
  exports: on the synthetic picture its best candidate scores 0.000 where Base+'s scores 0.97. Worth comparing with
  Meta's own `sam2` package before Small is used.
- **Tiny** finds two people SAM 3 doesn't, and agrees with SAM 3 less (0.83, min 0.62).
- **Split**: with Tiny, Base+ and Large every face is inside its own person and no other's (the middle half of its
  box at least half covered, by the worker's test); with Small, two of the six faces are mostly outside theirs. No
  fixture has two faces, so two people touching are checked by the unit tests only (`people.rs`).

**Base+ is the default**: the smallest size whose people agree with SAM 3's as well as Large's do, with no spurious
person. Tiny, Small and Large stay in the recipe (`./install --set segment_size=…`).

## Precision

Base+'s encoder in f16: fed to the decoder in f32, its masks on the five recorded prompts are ONNX Runtime's to the
pixel on three, and within 10 pixels of 65 536 on the other two, the same candidate chosen on all. In f32 it takes 6.1
GB instead of 1.6 GB, and its first run 61 s instead of a few. The decoder in f16 is far off (logits 0.6 to 6.4 from
ONNX Runtime's on average, correlation as low as -0.27): it makes floats from the labels at run time, and a point's
position, up to 1024, is past what f16 holds exactly. It runs in f32, within 0.00001.

## Refining each person's edge

SAM draws at 256², enlarged; BiRefNet's subject is finer. Each person's mask was tried intersected with the subject
mask (grown by 3 or 6 pixels first, so SAM's edge doesn't cut inside it): 84 % to 89 % of a person's edge then lies on
the subject's, against 37 %, but IoU with SAM 3's people falls from 0.853 to 0.835 (min 0.56 to 0.38) and the boundary
F at 1 px from 0.50 to 0.42. With no reference finer than SAM 3, it doesn't clearly help, and it was left out. ViTMatte
on each person (a trimap from the person's mask) would cost about 2 s a person in f32 and wasn't tried; BiRefNet
HR-matting's matte intersected with each person is the same experiment as above, on a finer subject.

## What a person's parts would be

"Person 1's skin" or "hair" is the person's mask multiplied by the part's mask (`skin`, `hair`…), both in the
proxy's frame: the parts model already finds every person's skin together, and the person's mask says whose it is.
Nothing new to compute; a layer would name the pair once the editor offers it.
