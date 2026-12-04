# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""The same part of a photo and of several masks of it, side by side at one scale: to judge an edge by eye.

    python crops.py PHOTO OUT.png X Y W H MASK.png [MASK.png...]

X, Y, W, H are fractions of the photo (0.5 0.6 0.15 0.2: a box starting at half its width and 60 % of its height).
Each mask is at the photo's shape at any size (what `tonality-ml run subject PHOTO MASK.png` writes); every crop is
shown at the size of the largest, the smaller ones enlarged without smoothing so their own pixels stay visible.
"""
import sys

from PIL import Image


def main():
    if len(sys.argv) < 8:
        sys.exit(__doc__)
    photo, out = sys.argv[1], sys.argv[2]
    x, y, w, h = (float(v) for v in sys.argv[3:7])
    pictures = [Image.open(photo).convert("RGB")] + [Image.open(m).convert("L").convert("RGB") for m in sys.argv[7:]]
    crops = [p.crop((round(x * p.width), round(y * p.height), round((x + w) * p.width), round((y + h) * p.height)))
             for p in pictures]
    size = max((c.size for c in crops[1:]), key=lambda s: s[0])
    sheet = Image.new("RGB", (size[0] * len(crops) + 8 * (len(crops) - 1), size[1]), (96, 96, 96))
    for n, crop in enumerate(crops):
        # The photo is reduced smoothly; a mask keeps its pixels.
        how = Image.LANCZOS if n == 0 else Image.NEAREST
        sheet.paste(crop.resize(size, how), (n * (size[0] + 8), 0))
    sheet.save(out)
    print(f"{out}: the photo, then {', '.join(sys.argv[7:])}; each crop {size[0]} x {size[1]}")


if __name__ == "__main__":
    main()
