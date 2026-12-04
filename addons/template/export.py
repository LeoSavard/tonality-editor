# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# A recipe's export script, to copy to addons/<id>/export.py and fill in (addons/README.md, "Adding a model";
# addons/subject-hr/export.py is one filled in). The add-on <id>: <MODEL> (<PUBLISHER>, <LICENCE>) exported to ONNX
# for burn-onnx at a fixed input. In: <what the input is and how it is normalised>; out: <what comes out>.
#
#   python export.py MODEL_DIR OUT.onnx [SIZE]       MODEL_DIR holds the publisher's files, pinned by the Dockerfile
import sys

import torch

import patterns

model_dir, out = sys.argv[1:3]
S = int(sys.argv[3]) if len(sys.argv) > 3 else 1024

# 1. The publisher's network, in f32 and in evaluation mode, from the pinned files only (no download here).
net = ...  # e.g. AutoModelForImageSegmentation.from_pretrained(model_dir, local_files_only=True).float().eval()

# 2. Operations ONNX or burn-onnx can't take, replaced by addons/patterns.py's versions, each checked against the
#    original on this model's own layers first (the check stops the export when they differ). A new one goes into
#    patterns.py with its check, and respects what is written at the top of that file.
# layers = [m for m in net.modules() if type(m).__name__ == "DeformableConv2d"]
# patterns.check_deform_conv2d(layers)
# type(layers[0]).forward = ...


# 3. One tensor in, the tensors tonality-ml reads out, and nothing else: pre- and post-processing that isn't
#    arithmetic on the picture (resizing to the model's size, thresholds, a sky put at the far plane) stays in
#    crates/ml/src/lib.rs, where the task is.
class Graph(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, x):
        return self.net(x)


# 4. At a fixed size, with the exporter that doesn't run the network (patterns.export says why each setting).
patterns.export(Graph(net), (1, 3, S, S), out, "image", ["output"])
