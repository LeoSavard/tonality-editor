# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# The add-on subject-hr: BiRefNet HR-matting (Zheng Peng et al., MIT; ZhengPeng7/BiRefNet_HR-matting) exported to
# ONNX for burn-onnx at a fixed square input (docs/research/matting.md). One picture in, (1, 3, S, S),
# ImageNet-normalised; the alpha out, (1, 1, S, S): the sigmoid of the last prediction.
# Also what addons/subject-small exports BiRefNet lite with (the same publisher's code), at 768.
# torchvision's deform_conv2d has no ONNX operator: addons/patterns.py's version takes its place, checked against
# torchvision's on this model's own layers first.
#
#   python export.py MODEL_DIR OUT.onnx [SIZE]     MODEL_DIR holds the publisher's config.json, BiRefNet_config.py,
#                                                  birefnet.py and model.safetensors
import sys

import torch
from transformers import AutoModelForImageSegmentation

import patterns

model_dir, out = sys.argv[1:3]
S = int(sys.argv[3]) if len(sys.argv) > 3 else 2048

# The publisher's weights are stored in half precision; exported in full, and cast where the model runs.
net = AutoModelForImageSegmentation.from_pretrained(model_dir, trust_remote_code=True, local_files_only=True).float().eval()

deformables = [m for m in net.modules() if type(m).__name__ == "DeformableConv2d"]
if not deformables:
    sys.exit("no DeformableConv2d in the model: the publisher's code changed")
worst = patterns.check_deform_conv2d(deformables)
print(f"{len(deformables)} deformable convolutions; the plain version against torchvision's: {worst:.1e} of the largest value")


def forward(self, x):
    offset = self.offset_conv(x)
    modulator = 2.0 * torch.sigmoid(self.modulator_conv(x))
    return patterns.deform_conv2d(x, offset, self.regular_conv.weight, self.regular_conv.bias, self.padding, modulator, self.stride)


type(deformables[0]).forward = forward


class Alpha(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, x):
        return self.net(x)[-1].sigmoid()


patterns.export(Alpha(net), (1, 3, S, S), out, "image", ["alpha"])
