# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
"""An exported, simplified graph made ready for burn-onnx, and checked against what the pinned burn-onnx imports.

    python onnxfix.py IN.onnx OUT.onnx [--precision half|full] [--skip FIX[,FIX]] [--only FIX[,FIX]] [--also FIX]
    python onnxfix.py IN.onnx --check [--precision half|full]

After the export and simplify.py, before the Rust build. Every fix keeps the graph's values, says what it changed, and
changes nothing when run again; addons/onnxfix_test.py tries each on a tiny graph. Then the check lists what would
stop the import, the build or the first run, with the node it is at, and the command fails if there is any.

Fixes, in this order:

  casts        Cast and CastLike of a constant become the constant in that type. Left in, burn-onnx makes it an f32
               tensor by name, which in a model run in f16 meets f16 values and gives wrong numbers without an error.
  parameters   A layer's weight that a subgraph of constants computes (a bias written as Expand(0, shape)) becomes an
               initializer. burn-onnx declares such a weight and writes none: "Missing tensors" when it loads.
  clip         Min and Max against a constant scalar become Clip, and a Max then a Min one Clip. burn-onnx
               0.22.0-pre.4 imports them either way: this is one node where there were two.
  reshapes     A Reshape's target with -1 in it (or 0, a dimension copied) becomes the shape its output has, where the
               graph knows it. burn-onnx 0.22.0-pre.4 worked one such -1 out wrongly in SAM 2.1 Small's and Tiny's
               encoders (a 1024 x 2 x 2 x 384 query where 1024 x 4 x 4 x 96 was meant, after a MaxPool), and the
               build passed: the first run stopped at the next MatMul. Given explicitly, all 113 and 85 compute right.
  unused       Nodes and initializers nothing reads any more are dropped.

And one applied only with --also layernorm:

  layernorm    Layer normalisation written out (mean, difference, mean of squares, root, division, and its scale and
               shift) becomes one LayerNormalization, which burn-onnx runs in f32 inside an f16 model. On a tiny
               graph that is 2.6 times closer to ONNX Runtime in f16; on ViTMatte's twelve it changed nothing that
               could be measured (2026-12-02), so it waits for a model that needs it.

The check, from addons/burn-onnx-support.json (read from burn-onnx's source by dev/ml/burn_onnx_support.py) and from
what the tiny graphs showed on the GPU:

  - an input no node, initializer or graph input provides (burn-onnx imports it as if it were optional);
  - an operator burn-onnx has no code for, an opset or a number of inputs or outputs it refuses;
  - a weight (Conv's, a normalisation's) still fed by a node after the fixes;
  - with --precision half (a model run in f16 where the GPU has it, the default): a float tensor made at run time
    (Cast and CastLike from another type, ConstantOfShape, Range), f32 by name in the generated code;
  - a graph input whose shape isn't fixed, and control flow left in the graph.

--precision full is for a model kept in f32 on every GPU (ViTMatte): there an f32 made by name is right.
"""
import argparse
import collections
import json
import pathlib
import shutil
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

FLOATS = {TensorProto.FLOAT, TensorProto.FLOAT16, TensorProto.DOUBLE}
SUPPORT = pathlib.Path(__file__).with_name("burn-onnx-support.json")
# Past this, a folded constant that isn't a weight is left to be computed: it would only make the file larger.
FOLD_LIMIT = 1 << 20
# Operators whose result isn't a function of their inputs alone.
NEVER_FOLDED = {"RandomNormal", "RandomUniform", "RandomNormalLike", "RandomUniformLike", "Bernoulli", "Multinomial",
                "If", "Loop", "Scan"}


class Graph:
    """A model's graph with the look-ups the fixes need, rebuilt after each change."""

    def __init__(self, model):
        self.model = model
        self.g = model.graph
        self.opset = next((o.version for o in model.opset_import if o.domain in ("", "ai.onnx")), 0)
        self.index()

    def index(self):
        g = self.g
        self.inits = {i.name: i for i in g.initializer}
        self.producer = {o: n for n in g.node for o in n.output if o}
        self.readers = collections.defaultdict(list)
        for n in g.node:
            for i in n.input:
                if i:
                    self.readers[i].append(n)
        self.outputs = {o.name for o in g.output}
        self.inputs = {i.name for i in g.input}
        self.types = {}
        for v in list(g.value_info) + list(g.input) + list(g.output):
            t = v.type.tensor_type
            shape = [d.dim_value if d.HasField("dim_value") else None for d in t.shape.dim] if t.HasField("shape") else None
            self.types[v.name] = (t.elem_type, shape)
        for i in g.initializer:
            self.types[i.name] = (i.data_type, list(i.dims))
        self._values = {}

    def constant(self, name):
        """The value of an initializer or of a Constant node's output; None for anything else."""
        if name not in self._values:
            value = None
            if name in self.inits:
                value = numpy_helper.to_array(self.inits[name])
            elif name in self.producer and self.producer[name].op_type == "Constant":
                attribute = self.producer[name].attribute[0]
                if attribute.name == "value":
                    value = numpy_helper.to_array(attribute.t)
                elif attribute.name in ("value_float", "value_int"):
                    value = np.array(helper.get_attribute_value(attribute), np.float32 if attribute.name == "value_float" else np.int64)
                elif attribute.name in ("value_floats", "value_ints"):
                    value = np.array(helper.get_attribute_value(attribute), np.float32 if attribute.name == "value_floats" else np.int64)
            self._values[name] = value
        return self._values[name]

    def static(self, name):
        return name in self.inits or (name in self.producer and self.producer[name].op_type == "Constant")

    def elem_type(self, name):
        return self.types.get(name, (0, None))[0]

    def shape(self, name):
        return self.types.get(name, (0, None))[1]

    def only_reader(self, name, op_types):
        """The one node reading `name`, if it is of one of `op_types` and `name` isn't a graph output."""
        readers = {id(n): n for n in self.readers.get(name, [])}
        if len(readers) != 1 or name in self.outputs:
            return None
        node = next(iter(readers.values()))
        return node if node.op_type in op_types else None

    def add_initializer(self, name, value):
        self.g.initializer.append(numpy_helper.from_array(np.ascontiguousarray(value), name))

    def fresh(self, base):
        taken = set(self.inits) | set(self.producer) | self.inputs
        name, n = base, 1
        while name in taken:
            n += 1
            name = f"{base}_{n}"
        return name

    def replace_nodes(self, drop, put=()):
        """Removes the nodes in `drop` and, for each (node, new nodes) in `put`, places the new ones where it was.

        In one pass: the graph's nodes are copied when the list is rebuilt, so the nodes held before it are no
        longer the graph's."""
        dropped = {id(n) for n in drop}
        placed = {id(node): new for node, new in put}
        kept = []
        for n in self.g.node:
            kept.extend(placed.get(id(n), ()))
            if id(n) not in dropped:
                kept.append(n)
        del self.g.node[:]
        self.g.node.extend(kept)
        self.index()


def attribute(node, name, default=None):
    for a in node.attribute:
        if a.name == name:
            return helper.get_attribute_value(a)
    return default


def axes_of(graph, node):
    """A reduction's axes: an attribute before opset 18, a constant input from it on."""
    axes = attribute(node, "axes")
    if axes is None and len(node.input) > 1 and node.input[1]:
        value = graph.constant(node.input[1])
        axes = None if value is None else [int(a) for a in value.ravel()]
    return axes


# ---------------------------------------------------------------------------------------------------------- fixes


def fix_casts(graph):
    """Cast(constant) and CastLike(constant, anything) as the constant, cast."""
    log, drop = [], []
    for node in graph.g.node:
        if node.op_type not in ("Cast", "CastLike"):
            continue
        value = graph.constant(node.input[0])
        target = attribute(node, "to") if node.op_type == "Cast" else graph.elem_type(node.input[1])
        if value is None:
            continue
        if not target:
            log.append(f"  left: {node.name or node.output[0]}: the type of {node.input[1]} isn't known (no shape inference?)")
            continue
        graph.add_initializer(node.output[0], value.astype(helper.tensor_dtype_to_np_dtype(target)))
        drop.append(node)
    if drop:
        graph.replace_nodes(drop)
        counts = collections.Counter(n.op_type for n in drop)
        log.insert(0, "casts: " + " and ".join(f"{n} {op}" for op, n in counts.items())
                   + " of a constant became the constant in its new type")
    return log


def constant_subgraph(graph, name, seen=None):
    """The nodes that compute `name` from constants alone, in order, or None if it depends on the graph's input."""
    seen = {} if seen is None else seen
    if graph.static(name):
        return []
    node = graph.producer.get(name)
    if node is None or node.op_type in NEVER_FOLDED or node.domain not in ("", "ai.onnx"):
        return None
    if id(node) in seen:
        return []
    seen[id(node)] = node
    nodes = []
    if node.op_type == "Shape":
        shape = graph.shape(node.input[0])
        if shape is None or any(d is None for d in shape):
            return None
    else:
        # Only the type of CastLike's second input matters, and that is known without computing it.
        needed = node.input[:1] if node.op_type == "CastLike" else node.input
        if node.op_type == "CastLike" and not graph.elem_type(node.input[1]):
            return None
        for i in needed:
            if i:
                above = constant_subgraph(graph, i, seen)
                if above is None:
                    return None
                nodes += above
    return nodes + [node]


def evaluate(graph, nodes, name):
    """What `nodes` (from constant_subgraph) make of `name`, by onnx's reference implementation."""
    from onnx.reference import ReferenceEvaluator

    copies, initializers = [], {}
    for node in nodes:
        if node.op_type == "CastLike":
            copies.append(helper.make_node("Cast", [node.input[0]], list(node.output), to=graph.elem_type(node.input[1])))
        elif node.op_type == "Shape":
            start, end = attribute(node, "start", 0), attribute(node, "end")
            shape = np.array(graph.shape(node.input[0])[start:end], np.int64)
            copies.append(helper.make_node("Constant", [], list(node.output), value=numpy_helper.from_array(shape)))
        else:
            copies.append(node)
            for i in node.input:
                if i in graph.inits:
                    initializers[i] = graph.inits[i]
    mini = helper.make_model(
        helper.make_graph(copies, "folded", [], [helper.make_empty_tensor_value_info(name)], list(initializers.values())),
        opset_imports=list(graph.model.opset_import))
    mini.ir_version = graph.model.ir_version
    return np.asarray(ReferenceEvaluator(mini).run(None, {})[0])


def fix_parameters(graph, support):
    """A layer's weight computed by constants alone, as an initializer."""
    log, folded = [], {}
    for node in graph.g.node:
        for index, label in support["parameters"].get(node.op_type, {}).items():
            index = int(index)
            name = node.input[index] if index < len(node.input) else ""
            if not name or graph.static(name):
                continue
            if name not in folded:
                nodes = constant_subgraph(graph, name)
                if nodes is None:
                    continue
                value = evaluate(graph, nodes, name)
                folded[name] = graph.fresh(f"{name}_folded")
                graph.add_initializer(folded[name], value)
                log.append(f"  {node.op_type} {node.name or node.output[0]}: its {label}, computed by "
                           f"{' > '.join(n.op_type for n in nodes)}, is now an initializer {list(value.shape)}")
            node.input[index] = folded[name]
    if log:
        graph.index()
        log.insert(0, f"parameters: {len(folded)} weights computed by constants became initializers")
    return log


def scalar(graph, name):
    """`name` as a number if it is a constant of one value."""
    value = graph.constant(name) if name else None
    return None if value is None or value.size != 1 else value.reshape(())


def fix_layernorm(graph):
    """mean, difference, mean of squares, root and division, with the scale and shift that follow: LayerNormalization."""
    found = []
    for mean in graph.g.node:
        if mean.op_type != "ReduceMean" or attribute(mean, "keepdims", 1) != 1:
            continue
        axes = axes_of(graph, mean)
        x = mean.input[0]
        shape = graph.shape(x)
        if axes is None or len(axes) != 1 or shape is None or graph.elem_type(x) != TensorProto.FLOAT:
            continue
        rank = len(shape)
        axis = axes[0] % rank
        channels = shape[axis]
        sub = graph.only_reader(mean.output[0], {"Sub"})
        if sub is None or list(sub.input) != [x, mean.output[0]] or not channels:
            continue
        d = sub.output[0]
        readers = {id(n): n for n in graph.readers.get(d, [])}
        square = next((n for n in readers.values() if (n.op_type == "Pow" and n.input[0] == d and scalar(graph, n.input[1]) == 2)
                       or (n.op_type == "Mul" and list(n.input) == [d, d])), None)
        div = next((n for n in readers.values() if n.op_type == "Div" and n.input[0] == d), None)
        if square is None or div is None or len(readers) != 2 or d in graph.outputs:
            continue
        variance = graph.only_reader(square.output[0], {"ReduceMean"})
        if variance is None or attribute(variance, "keepdims", 1) != 1 or [a % rank for a in axes_of(graph, variance) or []] != [axis]:
            continue
        add = graph.only_reader(variance.output[0], {"Add"})
        epsilon = None if add is None else scalar(graph, next((i for i in add.input if i != variance.output[0]), ""))
        root = None if add is None else graph.only_reader(add.output[0], {"Sqrt"})
        if epsilon is None or root is None or graph.only_reader(root.output[0], {"Div"}) is not div or div.input[1] != root.output[0]:
            continue
        nodes, out = [mean, sub, square, variance, add, root, div], div.output[0]
        scale, shift = np.ones(channels, np.float32), np.zeros(channels, np.float32)

        def per_channel(node, value):
            """`value` as one number a channel, if `node` applies it along the normalised axis."""
            other = next((i for i in node.input if i != value), "")
            constant = graph.constant(other)
            if constant is None or constant.size != channels:
                return None
            # Broadcast from the right: the channel must land on `axis`, every other dimension be 1.
            padded = (1,) * (rank - constant.ndim) + tuple(constant.shape)
            return constant.reshape(channels).astype(np.float32) if constant.ndim <= rank and padded[axis] == channels else None

        mul = graph.only_reader(out, {"Mul"})
        if mul is not None and (weights := per_channel(mul, out)) is not None:
            nodes.append(mul)
            scale, out = weights, mul.output[0]
            plus = graph.only_reader(out, {"Add"})
            if plus is not None and (bias := per_channel(plus, out)) is not None:
                nodes.append(plus)
                shift, out = bias, plus.output[0]
        found.append((x, out, axis, rank, float(epsilon), scale, shift, nodes))

    if not found:
        return []
    if graph.opset < 17:
        return [f"layernorm: {len(found)} layer normalisations are written out, and opset {graph.opset} has no "
                "LayerNormalization to make of them (it came with 17): left as they are"]
    drop, put = [], []
    for x, out, axis, rank, epsilon, scale, shift, nodes in found:
        base = graph.fresh(f"{out}_layernorm")
        graph.add_initializer(f"{base}_scale", scale)
        graph.add_initializer(f"{base}_shift", shift)
        new, source, target = [], x, out
        last = axis == rank - 1
        if not last:
            # The normalised axis moved to the end, where LayerNormalization (and burn's) wants it, and back after.
            there = [a for a in range(rank) if a != axis] + [axis]
            back = [there.index(a) for a in range(rank)]
            new.append(helper.make_node("Transpose", [x], [f"{base}_last"], perm=there, name=f"{base}_to_last"))
            source, target = f"{base}_last", f"{base}_normalised"
        new.append(helper.make_node("LayerNormalization", [source, f"{base}_scale", f"{base}_shift"], [target],
                                    axis=-1, epsilon=epsilon, name=base))
        if not last:
            new.append(helper.make_node("Transpose", [target], [out], perm=back, name=f"{base}_back"))
        drop += nodes
        put.append((nodes[0], new))
    graph.replace_nodes(drop, put)
    return [f"layernorm: {len(found)} layer normalisations written out ({len(found[0][-1])} nodes each) became "
            f"LayerNormalization, {sum(1 for f in found if f[2] != f[3] - 1)} of them between two Transpose"]


def fix_clip(graph):
    """Min and Max against a constant scalar as Clip; Clip(Clip(x, lo), , hi) and its mirror as one."""
    log, rewritten = [], 0
    bounds = {}

    def bound(name):
        if name not in bounds:
            bounds[name] = graph.fresh(f"{name}_scalar")
            graph.add_initializer(bounds[name], graph.constant(name).reshape(()))
        return bounds[name]

    nodes = []
    for node in graph.g.node:
        if node.op_type in ("Min", "Max") and len(node.input) == 2:
            a, b = node.input
            constant = next((i for i in (b, a) if scalar(graph, i) is not None), None)
            value = a if constant == b else b
            if constant is not None and scalar(graph, value) is None:
                limit = constant if graph.constant(constant).ndim == 0 and constant in graph.inits else bound(constant)
                inputs = [value, limit] if node.op_type == "Max" else [value, "", limit]
                nodes.append(helper.make_node("Clip", inputs, list(node.output), name=f"{node.name}_clip" if node.name else ""))
                rewritten += 1
                continue
        nodes.append(node)
    if rewritten:
        del graph.g.node[:]
        graph.g.node.extend(nodes)
        graph.index()
        log.append(f"clip: {rewritten} Min and Max against a constant scalar became Clip")

    merged, drop = 0, []
    for outer in graph.g.node:
        if outer.op_type != "Clip":
            continue
        inner = graph.producer.get(outer.input[0])
        if inner is None or inner.op_type != "Clip" or graph.only_reader(inner.output[0], {"Clip"}) is not outer:
            continue

        def limits(node):
            lo = node.input[1] if len(node.input) > 1 else ""
            hi = node.input[2] if len(node.input) > 2 else ""
            return lo, hi

        (ilo, ihi), (olo, ohi) = limits(inner), limits(outer)
        if ilo and not ihi and ohi and not olo:  # max then min: what Clip itself computes
            lo, hi = ilo, ohi
        elif ihi and not ilo and olo and not ohi:  # min then max: the same only while lo <= hi
            lo, hi = olo, ihi
            if scalar(graph, lo) is None or scalar(graph, hi) is None or scalar(graph, lo) > scalar(graph, hi):
                continue
        else:
            continue
        del outer.input[:]
        outer.input.extend([inner.input[0], lo, hi])
        drop.append(inner)
        merged += 1
    if merged:
        graph.replace_nodes(drop)
        log.append(f"clip: {merged} pairs of them became one Clip with both bounds")
    return log


def fix_reshapes(graph):
    """A Reshape's -1 and 0 written as the dimensions its output has, where those are all known."""
    made, shapes = 0, {}
    for node in graph.g.node:
        if node.op_type != "Reshape" or len(node.input) < 2:
            continue
        target = graph.constant(node.input[1])
        out = graph.shape(node.output[0])
        if target is None or out is None or None in out or len(out) != target.size:
            continue
        flat = target.reshape(-1).tolist()
        if -1 not in flat and (0 not in flat or attribute(node, "allowzero", 0)):
            continue
        # One initializer a shape, however many Reshapes end in it; named before any other is added.
        if tuple(out) not in shapes:
            name = graph.fresh(f"{node.input[1]}_explicit")
            graph.add_initializer(name, np.array(out, np.int64))
            graph.inits[name] = graph.g.initializer[-1]
            shapes[tuple(out)] = name
        node.input[1] = shapes[tuple(out)]
        made += 1
    if not made:
        return []
    graph.index()
    return [f"reshapes: {made} Reshape targets with -1 or 0 given as their output's shape"]


def fix_unused(graph):
    """Nodes and initializers nothing reads."""
    dropped_nodes = 0
    while True:
        dead = [n for n in graph.g.node
                if not any(o in graph.outputs or graph.readers.get(o) for o in n.output)]
        if not dead:
            break
        dropped_nodes += len(dead)
        graph.replace_nodes(dead)
    unused = [i for i in graph.g.initializer if not graph.readers.get(i.name) and i.name not in graph.outputs]
    for i in unused:
        graph.g.initializer.remove(i)
    names = {n for node in graph.g.node for n in list(node.input) + list(node.output)} | graph.outputs | graph.inputs
    stale = [v for v in graph.g.value_info if v.name not in names]
    for v in stale:
        graph.g.value_info.remove(v)
    graph.index()
    if dropped_nodes or unused:
        return [f"unused: {dropped_nodes} nodes and {len(unused)} initializers nothing read were dropped"]
    return []


FIXES = {
    "casts": lambda graph, support: fix_casts(graph),
    "parameters": fix_parameters,
    "layernorm": lambda graph, support: fix_layernorm(graph),
    "clip": lambda graph, support: fix_clip(graph),
    "reshapes": lambda graph, support: fix_reshapes(graph),
    "unused": lambda graph, support: fix_unused(graph),
}
# Applied only when asked for (--also): they keep the graph's values in f32 but move its f16 results, and no model
# has needed them yet.
OPTIONAL = {"layernorm"}

# ---------------------------------------------------------------------------------------------------------- check

# A weight still fed by a node, for the layers where the tiny graphs showed what happens (onnxfix_test.py).
FED_WEIGHT = {
    "Conv": "its import stops (\"Only conv 1d, 2d and 3d are supported\") or its weights are missing when it loads",
    "ConvTranspose": "its import stops or its weights are missing when it loads",
    "LayerNormalization": "its import stops (\"weight tensor must be present\")",
    "InstanceNormalization": "its import stops (\"an optional input was read without an is_optional() guard\")",
}


def allowed(spec, count):
    if "exact" in spec:
        return count == spec["exact"]
    if "range" in spec:
        return spec["range"][0] <= count <= spec["range"][1]
    if "by_opset" in spec:
        return True  # resolved by the caller
    return count >= spec.get("at_least", 0)


def count_spec(spec, opset):
    if "by_opset" in spec:
        steps = [s for o, s in spec["by_opset"] if o <= opset]
        return steps[-1] if steps else {"at_least": 0}
    return spec


def said(spec):
    if "exact" in spec:
        return str(spec["exact"])
    if "range" in spec:
        return f"{spec['range'][0]} to {spec['range'][1]}"
    return f"{spec.get('at_least', 0)} or more"


def check(graph, support, precision):
    """What would stop the import, the build or the first run: (problems, notes), each a list of lines."""
    problems, notes = [], []
    ops = {name.lower(): (name, spec) for name, spec in support["ops"].items()}
    version = support["burn_onnx"]
    provided = set(graph.inits) | set(graph.producer) | graph.inputs
    made_float, control = collections.Counter(), collections.Counter()

    for i in graph.g.input:
        shape = graph.shape(i.name)
        if i.name not in graph.inits and (shape is None or any(not d for d in shape)):
            problems.append(f"input {i.name}: its shape, {shape}, isn't fixed: simplify the graph at the size it will run at "
                            "(addons/simplify.py)")

    for node in graph.g.node:
        where = f"{node.op_type} {node.name or node.output[0]}"
        for i in node.input:
            if i and i not in provided:
                problems.append(f"{where}: reads {i}, which no node, initializer or graph input provides; burn-onnx "
                                "imports that as an input left out")
        if node.domain not in ("", "ai.onnx", "ai.onnx.ml"):
            problems.append(f"{where}: from the domain {node.domain}; burn-onnx {version} has code only for one a hook is registered for")
            continue
        known = ops.get(node.op_type.lower())
        if known is None:
            problems.append(f"{where}: burn-onnx {version} doesn't know this operator")
            continue
        name, spec = known
        if "by_kernel_rank" in spec:
            kernel = attribute(node, "kernel_shape")
            weight = graph.shape(node.input[1]) if len(node.input) > 1 else None
            rank = len(kernel) if kernel is not None else (len(weight) - 2 if weight else None)
            if rank is None:
                problems.append(f"{where}: no kernel_shape, and its weight's shape isn't known: burn-onnx can't tell its dimensions")
                continue
            if str(rank) not in spec["by_kernel_rank"]:
                problems.append(f"{where}: {rank} spatial dimensions; burn-onnx {version} has {name} for "
                                f"{', '.join(spec['by_kernel_rank'])}")
                continue
            spec = spec["by_kernel_rank"][str(rank)]
        if "unsupported" in spec:
            problems.append(f"{where}: burn-onnx {version} can't import {name}: {spec['unsupported']}")
            continue
        if graph.opset < spec["min_opset"] or graph.opset > spec.get("max_opset", graph.opset):
            wanted = f"{spec['min_opset']} or later" if graph.opset < spec["min_opset"] else f"{spec['max_opset']} at most"
            problems.append(f"{where}: the graph's opset is {graph.opset}; burn-onnx {version} takes {name} at {wanted}")
        for kind, count in (("inputs", len(node.input)), ("outputs", len(node.output))):
            wanted = count_spec(spec[kind], graph.opset)
            if not allowed(wanted, count):
                problems.append(f"{where}: {count} {kind}; burn-onnx {version} takes {said(wanted)}")

        for index, label in support["parameters"].get(name, {}).items():
            fed = node.input[int(index)] if int(index) < len(node.input) else ""
            if fed and not graph.static(fed) and fed in provided:
                made_by = graph.producer[fed].op_type
                # Left by --check or --skip parameters: the fix would make it an initializer.
                source = ("computed from constants alone (the fix `parameters` makes it an initializer)"
                          if constant_subgraph(graph, fed) is not None else "that depends on the graph's input")
                if name in FED_WEIGHT:
                    problems.append(f"{where}: its {label} comes from a node ({made_by}) {source}: {FED_WEIGHT[name]}")
                else:
                    notes.append(f"{where}: its {label} comes from a node ({made_by}) {source}; not tried with burn-onnx {version}")

        if node.op_type in ("If", "Loop", "Scan"):
            control[node.op_type] += 1
        if precision == "half":
            source = graph.elem_type(node.input[0]) if node.input else 0
            target = (attribute(node, "to") if node.op_type == "Cast"
                      else graph.elem_type(node.input[1]) if node.op_type == "CastLike" else 0)
            # A cast between the same types generates nothing; any other one to a float names its type.
            if node.op_type in ("Cast", "CastLike") and target in FLOATS and source != target:
                made_float[node.op_type] += 1
                made = f"from {TensorProto.DataType.Name(source).lower() if source else 'a type shape inference gave none for'}"
            elif node.op_type == "ConstantOfShape" and (attribute(node, "value") is None or attribute(node, "value").data_type in FLOATS):
                made_float[node.op_type] += 1
                made = "of a float constant"
            elif node.op_type == "Range" and (graph.elem_type(node.output[0]) in FLOATS or source in FLOATS):
                made_float[node.op_type] += 1
                made = "of floats"
            else:
                continue
            problems.append(f"{where}: makes a float tensor at run time ({made}). burn-onnx {version} gives it the "
                            "type f32 by name, and in a model run in f16 it meets f16 values: wrong numbers, no error")

    if made_float:
        notes.append("the floats made at run time: " + ", ".join(f"{n} {op}" for op, n in made_float.items())
                     + ". Write the export without them (torch.where in place of a mask multiplied in, positions "
                       "as constants), or run the model in f32 (--precision full here, Floats::Full in crates/ml)")
    if control:
        notes.append("control flow left in the graph (" + ", ".join(f"{n} {op}" for op, n in control.items())
                     + "): burn-onnx generates both branches; an export at a fixed size usually has none "
                       "(a @torch.jit.script_if_tracing function leaves an If: replace it for the export)")
    return problems, notes


# ---------------------------------------------------------------------------------------------------------- command


def load(path):
    model = onnx.load(path)
    # The types the fixes and the check go by. A graph from simplify.py has them all; another one may have none.
    described = {v.name for v in model.graph.value_info}
    outputs = [o for n in model.graph.node for o in n.output if o]
    if sum(o in described for o in outputs) < 0.9 * len(outputs) and model.ByteSize() < 2**31 - 2**20:
        model = onnx.shape_inference.infer_shapes(model, data_prop=True)
    return model


def save(model, path):
    path = pathlib.Path(path)
    if model.ByteSize() < 2**31 - 2**20:
        onnx.save(model, path)
    else:
        onnx.save(model, path, save_as_external_data=True, all_tensors_to_one_file=True, location=path.name + ".data")


def run(model, precision="half", only=None, skip=(), also=(), fix=True, out=print):
    """Fixes `model` in place and checks it. Returns the number of problems the check found, and whether a fix
    changed the graph."""
    support = json.loads(SUPPORT.read_text())
    graph = Graph(model)
    changed = False
    if fix:
        for name, apply in FIXES.items():
            if name in skip or (name not in only if only is not None else name in OPTIONAL and name not in also):
                continue
            for line in apply(graph, support):
                changed = True
                out(line)
        if not changed:
            out("nothing to fix")
    problems, notes = check(graph, support, precision)
    for line in notes:
        out(f"note: {line}")
    for line in problems:
        out(f"problem: {line}")
    counts = collections.Counter(n.op_type for n in graph.g.node)
    out(f"{len(graph.g.node)} nodes ({', '.join(f'{n} {op}' for op, n in counts.most_common(6))}, …), opset {graph.opset}; "
        f"against burn-onnx {support['burn_onnx']}, run in {'f16 where the GPU has it' if precision == 'half' else 'f32'}: "
        f"{len(problems)} problem{'' if len(problems) == 1 else 's'}")
    return len(problems), changed


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source")
    parser.add_argument("out", nargs="?")
    parser.add_argument("--check", action="store_true", help="only check: fix nothing, write nothing")
    parser.add_argument("--precision", choices=("half", "full"), default="half")
    parser.add_argument("--skip", default="", help="fixes to leave out, by name")
    parser.add_argument("--only", default=None, help="the only fixes to apply, by name")
    parser.add_argument("--also", default="", help=f"fixes applied only when named here: {', '.join(sorted(OPTIONAL))}")
    args = parser.parse_args()
    if bool(args.out) == args.check:
        parser.error("give OUT.onnx, or --check")
    chosen = [f for f in (args.skip + "," + args.also + "," + (args.only or "")).split(",") if f]
    if unknown := [f for f in chosen if f not in FIXES]:
        parser.error(f"no fix named {', '.join(unknown)}; there are {', '.join(FIXES)}")

    model = load(args.source)
    problems, changed = run(model, args.precision, None if args.only is None else args.only.split(","),
                            args.skip.split(","), args.also.split(","), fix=not args.check)
    if not args.check:
        if changed:
            save(model, args.out)
        else:
            # The same bytes, not the same graph written again: generated code and pinned hashes depend on them.
            shutil.copyfile(args.source, args.out)
            if pathlib.Path(args.source + ".data").is_file():
                shutil.copyfile(args.source + ".data", args.out + ".data")
        print(f"wrote {args.out}")
    if problems:
        sys.exit(f"{args.source}: {problems} problem{'' if problems == 1 else 's'} for burn-onnx")


if __name__ == "__main__":
    main()
