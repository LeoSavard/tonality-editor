# SPDX-License-Identifier: Apache-2.0
# The add-on matte-vitmatte: ViTMatte-B (Hust Vision Lab; code MIT, weights marked Apache-2.0, trained on Composition-1k)
# exported to ONNX for burn-onnx at a fixed square input (docs/research/matting.md). In: (1, 4, S, S), RGB at mean
# and std 0.5 and the trimap (0, 128/255, 1) as the fourth channel; out: the alpha, (1, 1, S, S).
#
#   python export.py MODEL_DIR OUT.onnx [SIZE]       MODEL_DIR holds config.json and pytorch_model.bin
import sys

import torch
import transformers.models.vitdet.modeling_vitdet as vitdet
from transformers import VitMatteForImageMatting

model_dir, out = sys.argv[1:3]
S = int(sys.argv[3]) if len(sys.argv) > 3 else 1024


# The library's own get_rel_pos without its @torch.jit.script_if_tracing: scripted, it puts an If into the graph that
# onnxsim can't resolve; traced as plain Python at a fixed size, it is constants.
def get_rel_pos(q_size, k_size, rel_pos):
    max_rel_dist = int(2 * max(q_size, k_size) - 1)
    if rel_pos.shape[0] != max_rel_dist:
        rel_pos_resized = torch.nn.functional.interpolate(
            rel_pos.reshape(1, rel_pos.shape[0], -1).permute(0, 2, 1), size=max_rel_dist, mode="linear")
        rel_pos_resized = rel_pos_resized.reshape(-1, max_rel_dist).permute(1, 0)
    else:
        rel_pos_resized = rel_pos
    q_coords = torch.arange(q_size)[:, None] * max(k_size / q_size, 1.0)
    k_coords = torch.arange(k_size)[None, :] * max(q_size / k_size, 1.0)
    relative_coords = (q_coords - k_coords) + (k_size - 1) * max(q_size / k_size, 1.0)
    return rel_pos_resized[relative_coords.long()]


vitdet.get_rel_pos = get_rel_pos
net = VitMatteForImageMatting.from_pretrained(model_dir).float().eval()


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
