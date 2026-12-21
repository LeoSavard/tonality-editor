# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on segment-sam21: SAM 2.1 (Meta; code and weights Apache-2.0) exported to ONNX for burn-onnx as two graphs
# at fixed sizes, because the two halves are used differently: the encoder runs once a picture, the decoder once a
# click.
#
#   encoder   in:  image (1, 3, 1024, 1024), RGB with ImageNet's mean and deviation
#             out: high0 (1, 32, 256, 256), high1 (1, 64, 128, 128), embedding (1, 256, 64, 64)
#   decoder   in:  embedding, high0, high1 as the encoder gave them;
#                  points (1, 1, N, 2), x then y in pixels of the 1024 x 1024 picture;
#                  labels (1, 1, N) of int64: 1 inside, 0 outside, 2 and 3 a box's top-left and bottom-right corners,
#                  -1 a slot left empty (N is fixed: unused slots are filled with -1)
#             out: masks (1, 1, 3, 256, 256), logits (positive inside), one per candidate;
#                  scores (1, 1, 3), the model's own estimate of each candidate's IoU
#
# Resizing the picture to 1024 x 1024, scaling the prompts to it, choosing a candidate and enlarging its mask are not
# in the graphs: they belong where the task is (crates/ml/src/lib.rs).
#
#   python export.py MODEL_DIR OUT_DIR [POINTS]      MODEL_DIR holds config.json and model.safetensors
import pathlib
import sys

import torch
from transformers import Sam2Model

model_dir, out_dir = sys.argv[1:3]
N = int(sys.argv[3]) if len(sys.argv) > 3 else 8
S = 1024
out_dir = pathlib.Path(out_dir)
out_dir.mkdir(parents=True, exist_ok=True)

net = Sam2Model.from_pretrained(model_dir, local_files_only=True).float().eval()


class Encoder(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, image):
        high0, high1, embedding = self.net.get_image_embeddings(image)
        return high0, high1, embedding


class Decoder(torch.nn.Module):
    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, embedding, high0, high1, points, labels):
        out = self.net(image_embeddings=[high0, high1, embedding], input_points=points, input_labels=labels,
                       multimask_output=True)
        return out.pred_masks, out.iou_scores


def export(graph, inputs, path, input_names, output_names):
    """As addons/patterns.py's `export` (the dynamo exporter, optimize=False, weights beside the graph), for a graph
    with several inputs, which that function doesn't take."""
    with torch.no_grad():
        torch.onnx.export(graph.eval(), inputs, str(path), input_names=input_names, output_names=output_names,
                          opset_version=18, dynamo=True, optimize=False, external_data=True)
    print(f"exported {path}")


export(Encoder(net), (torch.zeros(1, 3, S, S),), out_dir / "encoder.raw.onnx", ["image"], ["high0", "high1", "embedding"])

# The decoder is traced on what the encoder really gives and on a prompt of every kind (inside, outside, a box and an
# empty slot), so that no branch of the prompt encoder is traced away.
with torch.no_grad():
    high0, high1, embedding = net.get_image_embeddings(torch.zeros(1, 3, S, S))
points = torch.zeros(1, 1, N, 2)
points[0, 0, :4] = torch.tensor([[400.0, 300.0], [600.0, 700.0], [200.0, 150.0], [800.0, 900.0]])
labels = torch.full((1, 1, N), -1, dtype=torch.int64)
labels[0, 0, :4] = torch.tensor([1, 0, 2, 3])
export(Decoder(net), (embedding, high0, high1, points, labels), out_dir / "decoder.raw.onnx",
       ["embedding", "high0", "high1", "points", "labels"], ["masks", "scores"])
