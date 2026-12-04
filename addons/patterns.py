# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""PyTorch operations that ONNX or burn-onnx can't take, written in operations they can.

An export script swaps one of these in for the original, after checking it against the original on the model's own
layers and weights (`check_…` here): a pattern is only as good as that check, so an export that uses one runs it
every time and stops when the two disagree. What each must respect, learnt the hard way (addons/README.md, "Adding a
model"):

- no float made from integers or booleans at run time (`mask.to(x.dtype)`, `torch.arange(n, dtype=x.dtype)` on a
  value the graph computes): burn-onnx gives such a tensor the type f32 by name, and a model run in f16 then mixes
  the two and computes wrong numbers without an error. `torch.where` selects without making one;
- nothing large kept as a float: f16 counts whole numbers only up to 2048, and near 500 its steps are a quarter. A
  position or an index is kept as an integer, and only its fraction as a float;
- no `@torch.jit.script_if_tracing` function: it leaves an `If` in the graph. The plain Python version, traced at
  the export's fixed size, leaves constants.
"""
import torch


def deform_conv2d(x, offset, weight, bias, padding, mask, stride):
    """torchvision.ops.deform_conv2d for one picture, one group, one offset group and dilation 1, with gathers.

    Each kernel tap reads the input at its own place moved by a learnt offset, between pixels: four gathers weighted
    by where it falls among them, then one matrix product with the kernel. The place a tap starts from is an integer
    and stays one; only the offset's fraction is a float, so f16 keeps it (a position in the hundreds would lose it).
    Taps outside the picture read zero, by selection, not by a mask multiplied in.
    """
    n, c, h, w = x.shape
    co, ci, kh, kw = weight.shape
    k = kh * kw
    sh, sw = stride
    ph, pw = (padding, padding) if isinstance(padding, int) else padding
    ho, wo = offset.shape[-2:]
    assert n == 1 and ci == c and offset.shape[1] == 2 * k, "one picture, one group, one offset group"
    base_y = (torch.arange(ho) * sh - ph).view(1, 1, ho, 1) + torch.arange(kh).repeat_interleave(kw).view(1, k, 1, 1)
    base_x = (torch.arange(wo) * sw - pw).view(1, 1, 1, wo) + torch.arange(kw).repeat(kh).view(1, k, 1, 1)
    moved = offset.view(1, k, 2, ho, wo)
    dy, dx = moved[:, :, 0], moved[:, :, 1]
    whole_y, whole_x = torch.floor(dy), torch.floor(dx)
    wy1, wx1 = dy - whole_y, dx - whole_x
    wy0, wx0 = 1 - wy1, 1 - wx1
    y0, x0 = base_y + whole_y.long(), base_x + whole_x.long()
    flat = x.reshape(c, h * w)

    def tap(yi, xi):
        inside = (yi >= 0) & (yi <= h - 1) & (xi >= 0) & (xi <= w - 1)
        index = (yi.clamp(0, h - 1) * w + xi.clamp(0, w - 1)).reshape(-1)
        read = torch.index_select(flat, 1, index).view(c, k, ho, wo)
        return torch.where(inside.view(1, k, ho, wo), read, read.new_zeros(()))

    value = (tap(y0, x0) * (wy0 * wx0).view(1, k, ho, wo) + tap(y0, x0 + 1) * (wy0 * wx1).view(1, k, ho, wo)
             + tap(y0 + 1, x0) * (wy1 * wx0).view(1, k, ho, wo) + tap(y0 + 1, x0 + 1) * (wy1 * wx1).view(1, k, ho, wo))
    if mask is not None:
        value = value * mask.view(1, k, ho, wo)
    out = torch.matmul(weight.view(co, c * k), value.reshape(c * k, ho * wo)).view(1, co, ho, wo)
    return out if bias is None else out + bias.view(1, co, 1, 1)


def check_deform_conv2d(layers, size=(23, 31), tolerance=1e-4):
    """`deform_conv2d` against torchvision's on `layers`: (weight, bias, padding, stride, offsets, mask) makers.

    Each layer is an object with `regular_conv`, `offset_conv`, `modulator_conv`, `padding` and `stride`, as
    BiRefNet's DeformableConv2d is. The offsets are the layer's own plus noise wide enough to cross pixels and the
    picture's edge. Returns the largest difference over the largest value; raises past `tolerance`.
    """
    import torchvision

    worst = 0.0
    generator = torch.Generator().manual_seed(0)
    for layer in layers:
        channels = layer.regular_conv.weight.shape[1]
        x = torch.randn(1, channels, *size, generator=generator)
        with torch.no_grad():
            offset = layer.offset_conv(x) + 3 * torch.randn(1, layer.offset_conv.out_channels, *size, generator=generator)
            mask = 2.0 * torch.sigmoid(layer.modulator_conv(x))
            theirs = torchvision.ops.deform_conv2d(x, offset, layer.regular_conv.weight, layer.regular_conv.bias,
                                                   padding=layer.padding, mask=mask, stride=layer.stride)
            ours = deform_conv2d(x, offset, layer.regular_conv.weight, layer.regular_conv.bias, layer.padding, mask,
                                 layer.stride)
        worst = max(worst, float((theirs - ours).abs().max() / theirs.abs().max()))
    if not worst <= tolerance:
        raise SystemExit(f"deform_conv2d: differs from torchvision's by {worst:.2e} of the largest value, over {tolerance:g}")
    return worst


def get_rel_pos(q_size, k_size, rel_pos):
    """transformers' ViTDet `get_rel_pos` without its `@torch.jit.script_if_tracing`: the same lines, traced."""
    max_rel_dist = int(2 * max(q_size, k_size) - 1)
    if rel_pos.shape[0] != max_rel_dist:
        resized = torch.nn.functional.interpolate(
            rel_pos.reshape(1, rel_pos.shape[0], -1).permute(0, 2, 1), size=max_rel_dist, mode="linear")
        resized = resized.reshape(-1, max_rel_dist).permute(1, 0)
    else:
        resized = rel_pos
    q_coords = torch.arange(q_size)[:, None] * max(k_size / q_size, 1.0)
    k_coords = torch.arange(k_size)[None, :] * max(q_size / k_size, 1.0)
    relative = (q_coords - k_coords) + (k_size - 1) * max(q_size / k_size, 1.0)
    return resized[relative.long()]


def check_get_rel_pos(original, tables, sizes, tolerance=1e-6):
    """`get_rel_pos` against the library's `original` for each (table, (q_size, k_size)); raises past `tolerance`."""
    worst = 0.0
    for table, (q, k) in zip(tables, sizes):
        with torch.no_grad():
            worst = max(worst, float((original(q, k, table) - get_rel_pos(q, k, table)).abs().max()))
    if not worst <= tolerance:
        raise SystemExit(f"get_rel_pos: differs from the library's by {worst:.2e}, over {tolerance:g}")
    return worst


def export(net, shape, out, input_name, output_names, opset=18):
    """`net` to ONNX at the fixed input `shape`, the way that fits in memory and loses nothing.

    The dynamo exporter traces with stand-in tensors: the network never runs at full size, where the TorchScript
    exporter ran BiRefNet HR twice at 2048 x 2048 and needed about 60 GB. `optimize=False`: its optimiser dropped a
    constant the graph still read (2026-12-01, torch 2.7.1); simplify.py does the folding instead. Weights go
    beside the graph (`out` + ".data"), which a file past 2 GB needs and a smaller one doesn't mind.
    """
    net = net.eval()
    with torch.no_grad():
        torch.onnx.export(net, torch.zeros(shape), out, input_names=[input_name], output_names=list(output_names),
                          opset_version=opset, dynamo=True, optimize=False, external_data=True)
    print(f"exported {out} at {'x'.join(str(d) for d in shape)}")
