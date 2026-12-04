# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""A graph with some of its inner values made outputs too, to find where a precision loses a model's digits.

    python taps.py IN.onnx OUT.onnx PATTERN [PATTERN...] [--ops Softmax,MatMul] [--limit 40]

Every value whose name matches one of the regular expressions (and, with --ops, that one of those operators makes)
becomes an output after the graph's own, in the graph's order. Then, as for any graph: reference.py records what ONNX
Runtime gives for each, the probe (crates/ml-models/probe, `tonality-ml probe`) runs the graph in f16 and in f32,
and the first output whose difference jumps is where to look. `relative` in the probe's lines is the measure to read
down the list: the mean difference over the mean size of the values.

Each added output is the value negated (exact in any precision, and the same on both sides of the comparison):
burn-onnx 0.22.0-pre.4 generates code that doesn't compile for a value that is both read by a later node and an
output of the graph (the value is moved, then used), and it removes an Identity put in between.
"""
import argparse
import re

import onnx
from onnx import helper


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source")
    parser.add_argument("out")
    parser.add_argument("patterns", nargs="+")
    parser.add_argument("--ops", default="", help="only values these operators make")
    parser.add_argument("--limit", type=int, default=40, help="at most this many, spread evenly over the matches")
    args = parser.parse_args()

    model = onnx.load(args.source)
    graph = model.graph
    ops = {o for o in args.ops.split(",") if o}
    patterns = [re.compile(p) for p in args.patterns]
    known = {v.name: v for v in graph.value_info}
    already = {o.name for o in graph.output}
    found = [(o, n.op_type) for n in graph.node for o in n.output
             if o and o not in already and (not ops or n.op_type in ops) and any(p.search(o) for p in patterns)]
    if not found:
        raise SystemExit("no value matches")
    if len(found) > args.limit:
        step = len(found) / args.limit
        found = [found[int(i * step)] for i in range(args.limit)]
    for n, (name, op) in enumerate(found, start=len(already)):
        tap = f"tap_{n}"
        graph.node.append(helper.make_node("Neg", [name], [tap], name=f"{tap}_of_{op}"))
        if name in known:
            info = onnx.ValueInfoProto()
            info.CopyFrom(known[name])
            info.name = tap
            graph.output.append(info)
        else:
            graph.output.append(helper.make_empty_tensor_value_info(tap))
        shape = [d.dim_value for d in known[name].type.tensor_type.shape.dim] if name in known else "?"
        print(f"output {n}: -{name} ({op}) {shape}")
    if model.ByteSize() < 2**31 - 2**20:
        onnx.save(model, args.out)
    else:
        onnx.save(model, args.out, save_as_external_data=True, all_tensors_to_one_file=True, location=args.out.split("/")[-1] + ".data")
    print(f"wrote {args.out} with {len(found)} more outputs")


if __name__ == "__main__":
    main()
