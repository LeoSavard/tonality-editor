# High-resolution matting for fine hair: the options (2026-12-01)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

No depth model resolves single strands of hair (docs/research/depth-anything-3.md): a strand takes the depth of what
is behind it. Strands come from **matting**, a soft alpha at the photo's own resolution, which the depth map is then
snapped to (`tonality_color::mask_refine`, the sky's alpha solve in `tonality_engine::sky`). Tonalité runs BiRefNet
lite at 1024² for the subject mask today: good outlines, no strands.

What a model needs, for Tonalité: automatic (a trimap is fine, since the subject mask and depth can make one; a
click is not, for a whole-photo mask), high resolution, convertible by burn-onnx, and a licence that allows either
shipping (built in) or a person's own use (an add-on, `addons/`).

## The candidates

Licences read from each project's LICENSE file and model card on 2026-12-01; "not stated" means the pages read don't
say.

| Model | Input | Resolution | Size | Code | Weights | Training data, as stated | Fit |
|---|---|---|---|---|---|---|---|
| [BiRefNet_HR-matting](https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting) | automatic | trained at 2048² | 0.2 B | MIT | MIT (card) | not stated on the card | **Best fit.** The same architecture Tonalité already converts (BiRefNet lite), at 4× the pixels, trained for matting with transparency |
| [BiRefNet-matting](https://huggingface.co/ZhengPeng7/BiRefNet-matting) | automatic | evaluated at 1024² and 2048² | 0.2 B | MIT | MIT (card) | P3M-10k, AM-2k, AIM-500, Human-2k, Distinctions-646, HIM2K, PPM-100 and others | Portrait-heavy training; several of those sets are, as far as recalled, research-only (unverified) |
| [BEN2 Base](https://huggingface.co/PramaLLC/BEN2) | automatic | not stated (the closed full model is "4K") | 95 M | MIT | the Base model "open source"; the full model commercial and closed | DIS5K and "our 22K proprietary segmentation dataset" | Advertised for hair; ONNX offered; the open model is the lesser one |
| [ViTMatte](https://github.com/hustvl/ViTMatte) | **trimap** | not stated | S and B | MIT | apache-2.0 on the HF card | Composition-1k (Adobe's Deep Image Matting set, whose licence restricts models to non-commercial use, per a secondary source) | Top-tier quality where a trimap exists: the subject mask and depth could make it. As an add-on, given the dataset |
| [MODNet](https://github.com/ZHKKKe/MODNet) | automatic | the released weights' not stated | small | Apache-2.0 (code, models, demos) | Apache-2.0 | "the datasets mentioned in our paper" | Portraits, real time; weaker on fine hair in later comparisons |
| [InSPyReNet](https://github.com/plemeri/InSPyReNet) | automatic | not stated | not stated | MIT | not stated on the README | DIS5K | Saliency segmentation more than matting |
| [SDMatte](https://github.com/vivoCameraResearch/SDMatte) | point, box or mask prompt | not stated | large (Stable Diffusion 2 based) | MIT | MIT (HF metadata) | Composition-1K, AM-2K, RefMatte, BG-20K and others | Diffusion: heavy; a mask prompt could come from the subject mask; Stable Diffusion 2's own licence applies |
| [ZIM](https://github.com/naver-ai/ZIM) (NAVER, ICCV 2025) | point or box prompt, or automatic masks | not stated | ViT-B, ViT-L | **CC BY-NC 4.0** | not stated separately | SA1B-Matte (its own) | Non-commercial: an add-on at most |
| [MatAnyone](https://github.com/pq-yang/MatAnyone) | first-frame mask, video | any | not stated | **S-Lab 1.0, non-commercial** | — | — | Video matting; not for stills |
| RMBG-2.0 (BRIA) | automatic | 1024² | — | — | **CC BY-NC 4.0**, commercial by agreement | — | A BiRefNet retrained by BRIA; non-commercial |

## Recommendation

1. **BiRefNet_HR-matting as the first matting add-on** (or built in, since its card says MIT): the architecture
   burn-onnx already converts for Tonalité, trained at 2048² for transparency. The cost to measure, as for DA3: its
   graph at 2048² is 4× BiRefNet lite's pixels, so time and GPU memory first (likely seconds and several GB).
2. **ViTMatte as the quality ceiling** where a trimap can be made (the subject mask's edge widened, as the sky's
   alpha solve already does): an add-on, given its training data.
3. Then the same step as for depth: the matte replaces the subject mask's edge, and depth is snapped to it, so lens
   blur keeps hair sharp in front of a blurred background.

Open: the training-data terms behind the MIT and Apache weights (P3M, AM-2k, Composition-1k), which the cards don't
state. Whether that matters for a person building a model for their own photos is the owner's call; for shipping it
in an image it would.
