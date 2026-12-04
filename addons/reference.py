# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""What ONNX Runtime answers for a graph on fixed inputs, recorded when the graph is exported.

burn's outputs for the same inputs are compared with these (crates/ml/src/parity.rs: the parity tests, and
`tonality-ml probe`). For each set of inputs, NAME.parity.json names the graph and lists its inputs and outputs, each
a file of little-endian f32 beside it.

    python reference.py GRAPH.onnx OUT_DIR --graph ID --like imagenet|unit-nhwc|bgr255|matte [--photo PICTURE]...

The inputs are pictures at the graph's own input size, prepared as tonality-ml prepares them for that model
(--like): a synthetic one, always (recorded as ID-synthetic), and each --photo (ID-<its file name>). The synthetic
picture is a lit shape with a fringed edge on a graded background, so a subject model finds a subject and a matting
model has an edge to decide. A photo says more: use one you have the rights to, and keep it and what is recorded
from it out of anything published.

    imagenet    RGB, ImageNet's mean and deviation, 1 x 3 x S x S: BiRefNet, the depth models
    unit-nhwc   RGB at -1..1, 1 x S x S x 3: MediaPipe's multi-class model
    bgr255      BGR at 0..255, 1 x 3 x S x S: YuNet
    matte       RGB at mean and deviation 0.5 and a trimap, 1 x 4 x S x S: ViTMatte. The trimap is the subject's
                alpha with a band of 10 pixels either side of its edge left unknown, as tonality-ml makes it: the
                synthetic picture's own alpha, and for a photo --alpha FILE.f32: BiRefNet's recorded output for it
                at the same size (birefnet-<photo>.out0.f32, logits: the subject is where they are positive)
"""
import argparse
import json
import pathlib

import numpy as np


def record(graph, out_dir, name, graph_id, feeds):
    """Runs `graph` (a path) on `feeds`, arrays in the graph's input order, and writes NAME.parity.json with them."""
    import onnxruntime as ort

    out_dir = pathlib.Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    # Without its arena and its planned reuse of buffers, ONNX Runtime gives memory back as it goes: slower, and
    # what lets a large graph (BiRefNet HR at 2048 x 2048) be run under the export's memory cap at all.
    options = ort.SessionOptions()
    options.enable_cpu_mem_arena = False
    options.enable_mem_pattern = False
    session = ort.InferenceSession(str(graph), options, providers=["CPUExecutionProvider"])
    inputs = session.get_inputs()
    if len(inputs) != len(feeds):
        raise SystemExit(f"{graph} takes {len(inputs)} inputs, {len(feeds)} were given")
    outputs = session.run(None, {i.name: f for i, f in zip(inputs, feeds)})

    def write(kind, arrays):
        entries = []
        for n, array in enumerate(arrays):
            array = np.asarray(array)
            file = f"{name}.{kind}{n}.f32"
            array.astype("<f4").tofile(out_dir / file)
            entries.append({"file": file, "shape": list(array.shape)})
        return entries

    entry = {
        "graph": graph_id,
        "made_by": f"onnxruntime {ort.__version__}",
        "inputs": write("in", feeds),
        "outputs": write("out", outputs),
    }
    (out_dir / f"{name}.parity.json").write_text(json.dumps(entry, indent=1) + "\n")
    return outputs


def synthetic(size):
    """A picture no one took: RGB in 0..1 (size x size x 3, rounded to 8 bits) and its subject's alpha."""
    y, x = (np.mgrid[0:size, 0:size] / size).astype(np.float32)
    dx, dy = x - 0.58, y - 0.52
    r, theta = np.hypot(dx, dy), np.arctan2(dy, dx)
    # A fringe on the upper half of the outline, as hair against a sky is.
    edge = 0.27 + 0.02 * np.sin(36 * theta) * (dy < 0)
    alpha = np.clip((edge - r) / 0.01 + 0.5, 0, 1).astype(np.float32)
    grain = 1 + 0.05 * np.sin(90 * x) * np.sin(70 * y)
    subject = np.stack([0.85 - 0.5 * r, 0.68 - 0.4 * r, 0.52 - 0.3 * r], -1) * grain[..., None]
    background = np.stack([0.16 + 0.3 * y, 0.24 + 0.25 * y, 0.35 + 0.25 * x], -1)
    rgb = alpha[..., None] * subject + (1 - alpha[..., None]) * background
    return (np.round(np.clip(rgb, 0, 1) * 255) / 255).astype(np.float32), alpha


def photo(path, size):
    from PIL import Image

    picture = Image.open(path).convert("RGB").resize((size, size), Image.BICUBIC)
    return np.asarray(picture, np.float32) / 255


def trimap(alpha, band=10):
    """1 where the subject is sure, 0 where the background is, 128/255 between: `band` pixels either side of the edge."""

    def eroded(mask):
        # A square of radius `band`, the picture's own edge not eroding: padded with what is being kept.
        out = mask
        for axis in (0, 1):
            padded = np.pad(out, [(band, band) if a == axis else (0, 0) for a in (0, 1)], constant_values=True)
            out = np.logical_and.reduce(
                [np.take(padded, range(s, s + mask.shape[axis]), axis) for s in range(2 * band + 1)])
        return out

    subject = alpha >= 0.5
    sure, never = eroded(subject), eroded(~subject)
    return np.where(sure, 1.0, np.where(never, 0.0, 128 / 255)).astype(np.float32)


def prepared(like, rgb, alpha=None):
    """`rgb` (S x S x 3 in 0..1) as the graph's input, the way tonality-ml prepares it for a model `like` this."""
    if like == "imagenet":
        mean, deviation = np.array([0.485, 0.456, 0.406], np.float32), np.array([0.229, 0.224, 0.225], np.float32)
        return ((rgb - mean) / deviation).transpose(2, 0, 1)[None]
    if like == "unit-nhwc":
        return (rgb * 2 - 1)[None]
    if like == "bgr255":
        return (rgb[..., ::-1] * 255).transpose(2, 0, 1)[None]
    if like == "matte":
        if alpha is None:
            raise SystemExit("--like matte needs the subject's alpha for a photo: --alpha FILE.f32")
        return np.concatenate([((rgb - 0.5) / 0.5).transpose(2, 0, 1), trimap(alpha)[None]])[None]
    raise SystemExit(f"--like {like}: not one of imagenet, unit-nhwc, bgr255, matte")


def main():
    import onnx

    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("graph", type=pathlib.Path)
    parser.add_argument("out_dir", type=pathlib.Path)
    parser.add_argument("--graph", dest="graph_id", required=True, help="the model's id, or the probed graph's file name")
    parser.add_argument("--like", required=True)
    parser.add_argument("--photo", action="append", default=[], type=pathlib.Path)
    parser.add_argument("--alpha", action="append", default=[], type=pathlib.Path, help="for --like matte, one a photo")
    args = parser.parse_args()

    shape = [d.dim_value for d in onnx.load(args.graph, load_external_data=False).graph.input[0].type.tensor_type.shape.dim]
    size = shape[1] if args.like == "unit-nhwc" else shape[2]
    if not size or size != (shape[2] if args.like == "unit-nhwc" else shape[3]):
        raise SystemExit(f"{args.graph}: the input, {shape}, isn't a fixed square picture")

    rgb, alpha = synthetic(size)
    cases = [(f"{args.graph_id}-synthetic", rgb, alpha)]
    for n, path in enumerate(args.photo):
        given = None
        if n < len(args.alpha):
            logits = np.fromfile(args.alpha[n], "<f4").reshape(size, size).astype(np.float64)
            given = (1 / (1 + np.exp(-logits))).astype(np.float32)
        cases.append((f"{args.graph_id}-{path.stem}", photo(path, size), given))
    for name, rgb, alpha in cases:
        feed = np.ascontiguousarray(prepared(args.like, rgb, alpha), np.float32)
        outputs = record(args.graph, args.out_dir, name, args.graph_id, [feed])
        ranges = ", ".join(f"{np.asarray(o).shape} in {np.min(o):.4g}..{np.max(o):.4g}" for o in outputs)
        print(f"{name}: input {feed.shape}, outputs {ranges}")


if __name__ == "__main__":
    main()
