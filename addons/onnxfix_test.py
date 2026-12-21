# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
"""Each fix of onnxfix.py and each line of its check, on a tiny graph.

    python -m unittest onnxfix_test              in a Python with onnx and numpy (the export images have both)
    python onnxfix_test.py --graphs DIR          the same graphs as files, before and after the fixes, with ONNX
                                                 Runtime's answers, for the real importer and the GPU (below)

The tests here say that a fix keeps the graph's values (onnx's reference implementation, before against after), that
it changes nothing a second time, and what the check says before and after. What the pinned burn-onnx itself does
with each graph can only be seen by running it, and is written beside each case (`burn`), as measured on 2026-12-02
with burn-onnx 0.22.0-pre.4 on an RTX 4000 Ada (f16). To measure it again after a bump of burn's pin:

    python addons/onnxfix_test.py --graphs exports/tiny
    cargo run --release -p tonality-ml --features import --bin tonality-ml-import -- check exports/tiny/*.onnx
    TONALITY_PROBE_ONNX=exports/tiny TONALITY_PROBE_ONLY=<those that import> \\
      cargo build --release -p tonality-ml --features probe
    tonality-ml --models <weights> --cache <cache> probe exports/tiny

A graph the fixes exist for should fail before and pass after; when one passes before too, burn-onnx has caught up
and the fix can go.
"""
import io
import pathlib
import sys
import unittest

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper as h
from onnx import numpy_helper as nh

import onnxfix

F = np.float32
SHAPE = [1, 4, 8, 8]
RNG = np.random.default_rng(3)
W = RNG.standard_normal((4, 4, 3, 3)).astype(F)


def init(name, value, dtype=F):
    return nh.from_array(np.array(value, dtype), name)


def model(nodes, inits=(), opset=17, check=True):
    x = h.make_tensor_value_info("x", T.FLOAT, SHAPE)
    y = h.make_tensor_value_info("y", T.FLOAT, SHAPE)
    m = h.make_model(h.make_graph(list(nodes), "tiny", [x], [y], list(inits)), opset_imports=[h.make_opsetid("", opset)])
    m.ir_version = 9
    if check:
        onnx.checker.check_model(m)
        m = onnx.shape_inference.infer_shapes(m, data_prop=True)
    return m


def written_out_layernorm(axis, scaled):
    """Layer normalisation as an exporter writes it without the operator, over `axis` of the 1 x 4 x 8 x 8 input."""
    size = SHAPE[axis]
    shape = [size] + [1] * (len(SHAPE) - 1 - axis % len(SHAPE))
    nodes = [
        h.make_node("ReduceMean", ["x"], ["mean"], axes=[axis], keepdims=1),
        h.make_node("Sub", ["x", "mean"], ["d"]),
        h.make_node("Pow", ["d", "two"], ["sq"]),
        h.make_node("ReduceMean", ["sq"], ["var"], axes=[axis], keepdims=1),
        h.make_node("Add", ["var", "eps"], ["ve"]),
        h.make_node("Sqrt", ["ve"], ["sd"]),
        h.make_node("Div", ["d", "sd"], ["n" if scaled else "y"]),
    ]
    inits = [init("two", 2.0), init("eps", 1e-6)]
    if scaled:
        nodes += [h.make_node("Mul", ["n", "w"], ["nw"]), h.make_node("Add", ["nw", "b"], ["y"])]
        inits += [init("w", RNG.uniform(0.5, 1.5, shape)), init("b", RNG.uniform(-0.5, 0.5, shape))]
    return model(nodes, inits)


# name: (graph, the fix that should change it or None, what the check says before, what it says after,
#        what burn-onnx 0.22.0-pre.4 did with the graph as it is before the fixes)
CASES = {
    "castlike_int": (
        lambda: model([h.make_node("CastLike", ["c", "x"], ["cc"]), h.make_node("Mul", ["x", "cc"], ["y"])],
                      [init("c", 3, np.int64)], opset=19),
        "casts", "makes a float tensor at run time", None,
        "f16: wrong numbers (mean |Δ| 4.3 on values of that size); f32: right"),
    "castlike_double": (
        lambda: model([h.make_node("CastLike", ["c", "x"], ["cc"]), h.make_node("Add", ["x", "cc"], ["y"])],
                      [init("c", 0.5, np.float64)], opset=19),
        "casts", "makes a float tensor at run time", None,
        "f16: every value off by the constant (mean |Δ| 0.50); f32: right"),
    "cast_constant": (
        lambda: model([h.make_node("Cast", ["c"], ["cc"], to=T.FLOAT), h.make_node("Mul", ["x", "cc"], ["y"])],
                      [init("c", [[[[1]], [[2]], [[3]], [[4]]]], np.int64)]),
        "casts", "makes a float tensor at run time", None,
        "right in f16 and f32: burn-onnx folds this one itself"),
    "conv_bias_expand": (
        lambda: model([h.make_node("CastLike", ["zero", "x"], ["z"]), h.make_node("Expand", ["z", "shape"], ["b"]),
                       h.make_node("Conv", ["x", "w", "b"], ["y"], pads=[1, 1, 1, 1])],
                      [nh.from_array(W, "w"), init("zero", 0.25), init("shape", [4], np.int64)], opset=19),
        "parameters", "its bias comes from a node", None,
        "imports and compiles; loading its weights fails: Missing tensors: conv2d1.bias"),
    "conv_weight_node": (
        lambda: model([h.make_node("Mul", ["w", "two"], ["w2"]), h.make_node("Conv", ["x", "w2"], ["y"], pads=[1, 1, 1, 1])],
                      [nh.from_array(W, "w"), init("two", 2.0)]),
        "parameters", "its weight comes from a node", None,
        "right when the graph says the weight's shape (burn-onnx folds the product itself); without it the import "
        "stops: Only conv 1d, 2d and 3d are supported"),
    "layernorm_scale_node": (
        lambda: model([h.make_node("Mul", ["s", "one"], ["s2"]),
                       h.make_node("LayerNormalization", ["x", "s2", "b"], ["y"], axis=-1)],
                      [init("s", RNG.uniform(0.5, 1.5, 8)), init("b", RNG.uniform(-0.5, 0.5, 8)), init("one", 1.0)]),
        "parameters", "its gamma comes from a node", None,
        "its import stops: LayerNorm: weight tensor must be present"),
    "instancenorm_scale_node": (
        lambda: model([h.make_node("Mul", ["s", "one"], ["s2"]),
                       h.make_node("InstanceNormalization", ["x", "s2", "b"], ["y"])],
                      [init("s", RNG.uniform(0.5, 1.5, 4)), init("b", RNG.uniform(-0.5, 0.5, 4)), init("one", 1.0)]),
        "parameters", "its gamma comes from a node", None,
        "its import stops: an optional input was read without an is_optional() guard"),
    "max_scalar": (
        lambda: model([h.make_node("Max", ["x", "c"], ["y"])], [init("c", 0.25)]),
        "clip", None, None,
        "right in f16 and f32: this version doesn't need the fix"),
    "min_scalar_first": (
        lambda: model([h.make_node("Min", ["c", "x"], ["y"])], [init("c", 0.25)]),
        "clip", None, None,
        "right in f16 and f32"),
    "max_then_min": (
        lambda: model([h.make_node("Max", ["x", "lo"], ["t"]), h.make_node("Min", ["t", "hi"], ["y"])],
                      [init("lo", -0.5), init("hi", 0.5)]),
        "clip", None, None,
        "right in f16 and f32"),
    "min_then_max_crossed": (  # the bounds the wrong way round: Max(Min(x, hi), lo) isn't Clip(x, lo, hi), and stays two
        lambda: model([h.make_node("Min", ["x", "hi"], ["t"]), h.make_node("Max", ["t", "lo"], ["y"])],
                      [init("lo", 0.5), init("hi", -0.5)]),
        "clip", None, None,
        "not run"),
    "max_two_tensors": (
        lambda: model([h.make_node("Neg", ["x"], ["n"]), h.make_node("Max", ["x", "n"], ["y"])]),
        None, None, None,
        "right in f16 and f32"),
    "layernorm_channels": (
        lambda: written_out_layernorm(1, True), "layernorm", None, None,
        "f32: right; f16: mean |Δ| 0.00052, and 0.00020 once it is one LayerNormalization"),
    "layernorm_last_plain": (
        lambda: written_out_layernorm(-1, False), "layernorm", None, None,
        "f32: right; f16: mean |Δ| 0.00050, and 0.00019 once it is one LayerNormalization"),
    "cast_bool_mul": (
        lambda: model([h.make_node("Greater", ["x", "zero"], ["m"]), h.make_node("Cast", ["m"], ["mf"], to=T.FLOAT),
                       h.make_node("Mul", ["x", "mf"], ["y"])], [init("zero", 0.0)]),
        None, "makes a float tensor at run time (from bool)", "makes a float tensor at run time (from bool)",
        "f16: wrong numbers (correlation 0.48); f32: right"),
    "where_mask": (  # the same mask, written so that no float is made
        lambda: model([h.make_node("Greater", ["x", "zero"], ["m"]), h.make_node("Where", ["m", "x", "zero"], ["y"])],
                      [init("zero", 0.0)]),
        None, None, None,
        "right in f16 and f32"),
    "cast_int_back": (
        lambda: model([h.make_node("Cast", ["x"], ["xi"], to=T.INT64), h.make_node("Cast", ["xi"], ["xf"], to=T.FLOAT),
                       h.make_node("Sub", ["x", "xf"], ["y"])]),
        None, "makes a float tensor at run time (from int64)", "makes a float tensor at run time (from int64)",
        "f16: wrong numbers (correlation 0.60); f32: right"),
    "constant_of_shape_add": (
        lambda: model([h.make_node("Shape", ["x"], ["s"]),
                       h.make_node("ConstantOfShape", ["s"], ["z"], value=nh.from_array(np.array([0.5], F))),
                       h.make_node("Add", ["x", "z"], ["y"])]),
        None, "makes a float tensor at run time (of a float constant)", "makes a float tensor at run time",
        "f16: every value off by the constant (mean |Δ| 0.50); f32: right"),
    "range_add": (
        lambda: model([h.make_node("Range", ["start", "limit", "delta"], ["r"]), h.make_node("Add", ["x", "r"], ["y"])],
                      [init("start", 0.0), init("limit", 8.0), init("delta", 1.0)]),
        None, "makes a float tensor at run time (of floats)", "makes a float tensor at run time",
        "f16: wrong numbers (correlation 0.76); f32: right"),
    "max_three": (
        lambda: model([h.make_node("Max", ["x", "c", "d"], ["y"])], [init("c", 0.25), init("d", 0.5)]),
        None, "3 inputs; burn-onnx", "3 inputs; burn-onnx",
        "its import stops: Invalid input count: expected 2, got 3"),
    "global_max_pool": (
        lambda: model([h.make_node("GlobalMaxPool", ["x"], ["p"]), h.make_node("Add", ["x", "p"], ["y"])]),
        None, "can't import GlobalMaxPool", "can't import GlobalMaxPool",
        "its import stops (with a message about a rank-0 tensor)"),
    "center_crop_pad": (
        lambda: model([h.make_node("CenterCropPad", ["x", "shape"], ["y"])], [init("shape", SHAPE, np.int64)], opset=18),
        None, "can't import CenterCropPad", "can't import CenterCropPad",
        "its import stops: Unsupported ONNX operation(s): CenterCropPad"),
    "dangling": (
        lambda: model([h.make_node("Add", ["x", "nowhere"], ["y"])], check=False),
        None, "reads nowhere, which no node", "reads nowhere, which no node",
        "imports, as if the input had been left out"),
    # A -1 worked out from the input's size: SAM 2.1 Small's query after its pooling, made small.
    # Two of them reading one target, to two shapes: each gets its own.
    "reshape_minus_one": (
        lambda: model([h.make_node("Transpose", ["x"], ["t"], perm=[0, 2, 3, 1]),
                       h.make_node("Reshape", ["t", "s"], ["r"]),
                       h.make_node("Reshape", ["x", "s2"], ["q"]),
                       h.make_node("Reshape", ["q", "s"], ["q2"]),
                       h.make_node("Reshape", ["r", "back"], ["r2"]),
                       h.make_node("Reshape", ["q2", "back"], ["q3"]),
                       h.make_node("Add", ["r2", "q3"], ["y"])],
                      [init("s", [1, 4, 4, -1], np.int64), init("s2", [1, 2, -1], np.int64),
                       init("back", SHAPE, np.int64)]),
        "reshapes", None, None,
        "imports and computes right here; in SAM 2.1 Small's encoder such a -1 came out wrong"),
}


def evaluate(m, x):
    from onnx.reference import ReferenceEvaluator

    return ReferenceEvaluator(m).run(None, {"x": x})[0]


def fixed(m, precision="half", also=()):
    """A copy of `m` after onnxfix, what it logged, and the problems the check then found."""
    copy = onnx.ModelProto()
    copy.CopyFrom(m)
    lines = []
    onnxfix.run(copy, precision, also=also, out=lines.append)
    return copy, [line for line in lines if not line.startswith(("problem:", "note:"))], [line for line in lines if line.startswith("problem:")]


class Fixes(unittest.TestCase):
    def test_every_case(self):
        x = (2 * np.random.default_rng(1).standard_normal(SHAPE)).astype(F)
        for name, (build, fix, before, after, _) in CASES.items():
            with self.subTest(name):
                m = build()
                found = []
                onnxfix.run(m.__class__.FromString(m.SerializeToString()), fix=False, out=found.append)
                problems = [line for line in found if line.startswith("problem:")]
                if before is None:
                    self.assertEqual(problems, [], "the check, before the fixes")
                else:
                    self.assertTrue(any(before in p for p in problems), f"the check should say {before!r}: {problems}")

                also = [fix] if fix in onnxfix.OPTIONAL else []
                once, log, problems = fixed(m, also=also)
                if fix is None:
                    self.assertEqual(log[:-1], ["nothing to fix"], "no fix should apply")
                else:
                    self.assertTrue(any(line.startswith(f"{fix}:") for line in log), f"the fix {fix} should apply: {log}")
                if after is None:
                    self.assertEqual(problems, [], "the check, after the fixes")
                else:
                    self.assertTrue(any(after in p for p in problems), f"the check should still say {after!r}: {problems}")

                twice, log, _ = fixed(once, also=also)
                self.assertEqual(log[:-1], ["nothing to fix"], "a second run changes nothing")
                self.assertEqual(twice.SerializeToString(), once.SerializeToString(), "a second run changes nothing")

                if name not in ("dangling", "center_crop_pad"):  # nothing can compute those
                    onnx.checker.check_model(once)
                    np.testing.assert_allclose(evaluate(once, x), evaluate(m, x), rtol=1e-5, atol=1e-6,
                                               err_msg="the fixed graph computes something else")

    def test_what_each_fix_leaves(self):
        ops = lambda m: [n.op_type for n in m.graph.node]  # noqa: E731
        self.assertEqual(ops(fixed(CASES["castlike_int"][0]())[0]), ["Mul"])
        self.assertEqual(ops(fixed(CASES["conv_bias_expand"][0]())[0]), ["Conv"])
        self.assertEqual(ops(fixed(CASES["max_scalar"][0]())[0]), ["Clip"])
        self.assertEqual(ops(fixed(CASES["max_then_min"][0]())[0]), ["Clip"])
        self.assertEqual(ops(fixed(CASES["min_then_max_crossed"][0]())[0]), ["Clip", "Clip"])
        self.assertEqual(ops(fixed(CASES["max_two_tensors"][0]())[0]), ["Neg", "Max"])
        reshaped = fixed(CASES["reshape_minus_one"][0]())[0]
        targets = {i.name: nh.to_array(i).tolist() for i in reshaped.graph.initializer}
        self.assertEqual([targets[n.input[1]] for n in reshaped.graph.node[:4] if n.op_type == "Reshape"],
                         [[1, 4, 4, 16], [1, 2, 128], [1, 4, 4, 16]])
        self.assertEqual(len(reshaped.graph.initializer), len({i.name for i in reshaped.graph.initializer}), "no name twice")
        also = ["layernorm"]
        self.assertEqual(ops(fixed(CASES["layernorm_channels"][0](), also=also)[0]), ["Transpose", "LayerNormalization", "Transpose"])
        self.assertEqual(ops(fixed(CASES["layernorm_last_plain"][0](), also=also)[0]), ["LayerNormalization"])
        self.assertEqual(len(fixed(CASES["layernorm_last_plain"][0]())[0].graph.node), 7, "only when asked for")

    def test_full_precision_allows_floats_made_at_run_time(self):
        _, _, problems = fixed(CASES["cast_bool_mul"][0](), precision="full")
        self.assertEqual(problems, [])

    def test_only_and_skip(self):
        m = CASES["max_scalar"][0]()
        copy = m.__class__.FromString(m.SerializeToString())
        onnxfix.run(copy, skip=["clip"], out=lambda line: None)
        self.assertEqual([n.op_type for n in copy.graph.node], ["Max"])

    def test_layernorm_needs_opset_17(self):
        m = written_out_layernorm(1, True)
        m.opset_import[0].version = 14
        log = []
        onnxfix.run(m, also=["layernorm"], out=log.append)
        self.assertTrue(any("opset 14 has no" in line for line in log), log)
        self.assertNotIn("LayerNormalization", [n.op_type for n in m.graph.node])

    def test_counts(self):
        self.assertTrue(onnxfix.allowed({"range": [2, 3]}, 3))
        self.assertFalse(onnxfix.allowed({"exact": 2}, 3))
        self.assertEqual(onnxfix.count_spec({"by_opset": [[1, {"exact": 1}], [12, {"range": [1, 3]}]]}, 11), {"exact": 1})
        self.assertEqual(onnxfix.count_spec({"by_opset": [[1, {"exact": 1}], [12, {"range": [1, 3]}]]}, 17), {"range": [1, 3]})

    def test_table_is_the_pinned_version(self):
        import json
        import re

        table = json.loads(onnxfix.SUPPORT.read_text())
        cargo = pathlib.Path(__file__).parent.parent / "crates" / "ml" / "Cargo.toml"
        if cargo.is_file():
            pinned = re.search(r'^burn-onnx = \{ version = "=([^"]+)"', cargo.read_text(), re.M)[1]
            self.assertEqual(table["burn_onnx"], pinned, "burn-onnx's pin moved: run dev/ml/burn_onnx_support.py again")
        self.assertIn("unsupported", table["ops"]["GlobalMaxPool"])
        self.assertEqual(table["ops"]["Max"]["inputs"], {"exact": 2})
        self.assertEqual(table["parameters"]["Conv"], {"1": "weight", "2": "bias"})


def write_graphs(directory):
    """Every case as NAME.onnx and, where a fix changed it, NAME_fixed.onnx, each with ONNX Runtime's answers."""
    from reference import record

    directory = pathlib.Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    x = (2 * np.random.default_rng(1).standard_normal(SHAPE)).astype(F)
    for name, (build, fix, _, _, burn) in CASES.items():
        m = build()
        variants = [(name, m)]
        once, log, _ = fixed(m, also=[fix] if fix in onnxfix.OPTIONAL else [])
        if once.SerializeToString() != m.SerializeToString():
            variants.append((f"{name}_fixed", once))
        for stem, graph in variants:
            onnx.save(graph, directory / f"{stem}.onnx")
            try:
                record(directory / f"{stem}.onnx", directory, stem, stem, [x])
            except Exception as error:  # ONNX Runtime refuses the graphs made to be refused
                print(f"{stem}: no reference: {str(error).splitlines()[0][:120]}")
        print(f"{name}: as it is, burn-onnx 0.22.0-pre.4: {burn}")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--graphs":
        write_graphs(sys.argv[2])
    else:
        unittest.main()
