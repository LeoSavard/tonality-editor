# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# The add-on depth-da3: Depth Anything 3 Metric-Large (ByteDance Seed, Apache-2.0) exported to ONNX for burn-onnx,
# at a fixed square input (docs/research/depth-anything-3.md). One picture in, (1, 3, S, S), ImageNet-normalised;
# the head's depth (after its exp) and sky map (after its relu) out, (1, 1, S, S) each. Multi-view, camera and sky
# post-processing stay outside the graph: tonality-ml does the sky (`depth_da3`).
#
#   python export.py WEIGHTS.safetensors DA3_SOURCE OUT.onnx [SIZE]
import sys

import torch
from safetensors.torch import load_file

weights, source, out = sys.argv[1:4]
S = int(sys.argv[4]) if len(sys.argv) > 4 else 504
sys.path.insert(0, f"{source}/src")
from depth_anything_3.cfg import create_object, load_config  # noqa: E402
from depth_anything_3.utils.model_loading import convert_general_state_dict  # noqa: E402

net = create_object(load_config(f"{source}/src/depth_anything_3/configs/da3metric-large.yaml"))
state = convert_general_state_dict(load_file(weights))
# The checkpoint's keys start with "model.", the publisher's API wrapper: the network is that attribute.
state = {k[len("model.") :]: v for k, v in state.items() if k.startswith("model.")}
missing, unexpected = net.load_state_dict(state, strict=False)
if missing or unexpected:
    sys.exit(f"the weights don't fit the network: {len(missing)} missing, {len(unexpected)} unexpected")
net.eval()


class Mono(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, x):
        feats, _ = self.net.backbone(x[:, None], cam_token=None, export_feat_layers=[])
        out = self.net.head(feats, x.shape[-2], x.shape[-1], patch_start_idx=0)
        return out["depth"], out["sky"]


m = Mono(net).eval()
x = torch.zeros(1, 3, S, S)
with torch.no_grad():
    torch.onnx.export(m, x, out, input_names=["image"], output_names=["depth", "sky"], opset_version=17, dynamo=False)
print(f"exported {out} at {S}x{S}")
