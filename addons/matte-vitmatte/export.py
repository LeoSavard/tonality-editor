# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# The add-on matte-vitmatte: ViTMatte-B (Hust Vision Lab; code MIT, weights marked Apache-2.0, trained on Composition-1k)
# exported to ONNX for burn-onnx at a fixed square input (docs/research/matting.md). In: (1, 4, S, S), RGB at mean
# and std 0.5 and the trimap (0, 128/255, 1) as the fourth channel; out: the alpha, (1, 1, S, S).
#
#   python export.py MODEL_DIR OUT.onnx [SIZE]       MODEL_DIR holds config.json and pytorch_model.bin
import sys

import torch
import transformers.models.vitdet.modeling_vitdet as vitdet
from transformers import VitMatteForImageMatting

import patterns

model_dir, out = sys.argv[1:3]
S = int(sys.argv[3]) if len(sys.argv) > 3 else 1024

net = VitMatteForImageMatting.from_pretrained(model_dir).float().eval()

# The library's own get_rel_pos without its @torch.jit.script_if_tracing (addons/patterns.py): scripted, it puts an
# If into the graph that onnxsim can't resolve; traced as plain Python at a fixed size, it is constants. Checked
# first against the library's on this model's own tables, at the size each was trained for and at this export's.
tables = [t for m in net.modules() if hasattr(m, "rel_pos_h") for t in (m.rel_pos_h, m.rel_pos_w)]
if not tables:
    sys.exit("no relative-position table in the model: the library changed")
sizes = [((t.shape[0] + 1) // 2,) * 2 for t in tables] + [(S // 16,) * 2 for _ in tables]
worst = patterns.check_get_rel_pos(vitdet.get_rel_pos, tables + tables, sizes)
print(f"{len(tables)} relative-position tables; the plain get_rel_pos against the library's: {worst:.1e}")
vitdet.get_rel_pos = patterns.get_rel_pos


class Alpha(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, x):
        return self.net(pixel_values=x).alphas


m = Alpha(net).eval()
x = torch.zeros(1, 4, S, S)
with torch.no_grad():
    torch.onnx.export(m, x, out, input_names=["pixels"], output_names=["alpha"], opset_version=17, dynamo=False)
print(f"exported {out} at {S}x{S}")
