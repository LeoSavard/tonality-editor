# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The two exported graphs, run by ONNX Runtime, against the publisher's network in PyTorch on the same inputs: a
# synthetic picture and prompts of each kind. Stops when an output is past its limit.
#
#   python parity.py MODEL_DIR ENCODER.onnx DECODER.onnx [POINTS]
import sys

import numpy as np
import onnxruntime as ort
import torch
from transformers import Sam2Model

model_dir, enc_path, dec_path = sys.argv[1:4]
N = int(sys.argv[4]) if len(sys.argv) > 4 else 8
net = Sam2Model.from_pretrained(model_dir, local_files_only=True).float().eval()

# A lit disc with a soft edge on a graded background, then ImageNet's normalisation: something to segment.
y, x = np.mgrid[0:1024, 0:1024].astype(np.float32)
disc = 1 / (1 + np.exp((np.hypot(x - 520, y - 480) - 260) / 6))
rgb = np.stack([0.2 + 0.5 * disc + 0.1 * x / 1024, 0.25 + 0.4 * disc, 0.3 + 0.3 * disc + 0.1 * y / 1024])
rng = np.random.default_rng(0)
rgb = np.clip(rgb + 0.02 * rng.standard_normal(rgb.shape), 0, 1).astype(np.float32)
image = ((rgb - np.array([0.485, 0.456, 0.406], np.float32)[:, None, None])
         / np.array([0.229, 0.224, 0.225], np.float32)[:, None, None])[None]

def prompts(points, labels):
    p = np.zeros((1, 1, N, 2), np.float32); l = np.full((1, 1, N), -1, np.int64)
    p[0, 0, :len(points)] = points; l[0, 0, :len(labels)] = labels
    return p, l

CASES = {"one point inside": prompts([[520, 480]], [1]),
         "inside and outside": prompts([[520, 480], [120, 900]], [1, 0]),
         "a box": prompts([[240, 200], [800, 760]], [2, 3]),
         "a box and a point": prompts([[240, 200], [800, 760], [520, 480]], [2, 3, 1]),
         "a point on the background": prompts([[80, 80]], [1])}

so = ort.SessionOptions(); so.enable_cpu_mem_arena = False
enc = ort.InferenceSession(enc_path, so, providers=["CPUExecutionProvider"])
dec = ort.InferenceSession(dec_path, so, providers=["CPUExecutionProvider"])
high0, high1, emb = enc.run(None, {"image": image})
with torch.no_grad():
    t0, t1, te = net.get_image_embeddings(torch.from_numpy(image))
worst = 0.0
for name, ours, theirs in (("high0", high0, t0), ("high1", high1, t1), ("embedding", emb, te)):
    d = float(np.abs(ours - theirs.numpy()).max()); rel = d / float(theirs.abs().max()); worst = max(worst, rel)
    print(f"encoder {name:9s} largest difference {d:.2e} ({rel:.1e} of the largest value)")
bad = worst > 1e-3
for case, (p, l) in CASES.items():
    m, s = dec.run(None, {"embedding": emb, "high0": high0, "high1": high1, "points": p, "labels": l})
    with torch.no_grad():
        o = net(image_embeddings=[t0, t1, te], input_points=torch.from_numpy(p), input_labels=torch.from_numpy(l), multimask_output=True)
    tm, ts = o.pred_masks.numpy(), o.iou_scores.numpy()
    k = int(ts[0, 0].argmax())
    a, b = m[0, 0, k] > 0, tm[0, 0, k] > 0
    iou = float((a & b).sum() / max(1, (a | b).sum()))
    print(f"decoder {case:26s} logits {np.abs(m - tm).max():.2e}  scores {np.abs(s - ts).max():.2e}  "
          f"best candidate {k} (same: {int(s[0, 0].argmax()) == k})  mask IoU {iou:.5f}  area {int(b.sum())} px  score {ts[0,0,k]:.3f}")
    bad |= iou < 0.999 or int(s[0, 0].argmax()) != k
sys.exit("parity: past the limits" if bad else 0)
