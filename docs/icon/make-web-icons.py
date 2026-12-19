# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
"""
The web's icons, made from the Munsell solid's render (munsell_solid.png beside this script).

    python3 docs/icon/make-web-icons.py

Needs Pillow. Writes into web/static/icons/:
- favicon-16.png, favicon-32.png, favicon-48.png and favicon.ico (all three): the solid cropped close, for a tab;
- apple-touch-icon.png (180): opaque, the solid with a little room, as iOS rounds the corners itself;
- icon-192.png, icon-512.png: the manifest's icons ("any");
- maskable-512.png: the solid inside the middle 70 %, so a launcher's mask (a circle, a squircle) never cuts it.

The render's own background stays behind the solid. Run it again after a new render.
"""
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
RENDER = HERE / "munsell_solid.png"
OUT = HERE.parent.parent / "web" / "static" / "icons"


def solid_box(im: Image.Image, tolerance: int = 10) -> tuple[int, int, int, int]:
    """The bounding box of what differs from the background (the top-left pixel's colour)."""
    bg = im.getpixel((0, 0))
    mask = Image.eval(
        Image.merge("RGB", [Image.eval(c, lambda v, b=b: 255 if abs(v - b) > tolerance else 0) for c, b in zip(im.split(), bg)]).convert("L"),
        lambda v: 255 if v > 0 else 0,
    )
    return mask.getbbox() or (0, 0, im.width, im.height)


def square(im: Image.Image, box: tuple[int, int, int, int], room: float) -> Image.Image:
    """A square around `box`, its side the box's longer side plus `room` of it, on the background where it overflows."""
    l, t, r, b = box
    side = int(max(r - l, b - t) * (1 + room))
    cx, cy = (l + r) // 2, (t + b) // 2
    x0, y0 = cx - side // 2, cy - side // 2
    canvas = Image.new("RGB", (side, side), im.getpixel((0, 0)))
    # Only the part inside the render: past its edges the canvas keeps the background, never black.
    l2, t2 = max(x0, 0), max(y0, 0)
    r2, b2 = min(x0 + side, im.width), min(y0 + side, im.height)
    canvas.paste(im.crop((l2, t2, r2, b2)), (l2 - x0, t2 - y0))
    return canvas


def main() -> None:
    im = Image.open(RENDER).convert("RGB")
    box = solid_box(im)
    OUT.mkdir(parents=True, exist_ok=True)
    close = square(im, box, 0.02)
    roomy = square(im, box, 0.10)
    maskable = square(im, box, 1 / 0.70 - 1)
    for size in (16, 32, 48):
        close.resize((size, size), Image.LANCZOS).save(OUT / f"favicon-{size}.png", optimize=True)
    close.save(OUT / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48)])
    roomy.resize((180, 180), Image.LANCZOS).save(OUT / "apple-touch-icon.png", optimize=True)
    for size in (192, 512):
        roomy.resize((size, size), Image.LANCZOS).save(OUT / f"icon-{size}.png", optimize=True)
    maskable.resize((512, 512), Image.LANCZOS).save(OUT / "maskable-512.png", optimize=True)
    print(f"solid at {box}; icons in {OUT}")


if __name__ == "__main__":
    main()
