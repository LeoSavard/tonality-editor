# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""What the pinned burn-onnx imports, read from its source into addons/burn-onnx-support.json.

addons/onnxfix.py checks an exported graph against that table before a build finds out. Run it again whenever
burn-onnx's pin moves (crates/ml/Cargo.toml), with the folder cargo unpacked the crates into:

    python3 dev/ml/burn_onnx_support.py ~/.cargo/registry/src/index.crates.io-*/ 0.22.0-pre.4 > addons/burn-onnx-support.json

It reads, and stops if one of them no longer looks as it did:

    onnx-ir/src/ir/node.rs                        the operators it knows, and the placeholders among them
    onnx-ir/src/registry.rs                       which have a processor
    onnx-ir/src/node/<op>.rs, `fn spec`           the opsets and the numbers of inputs and outputs each accepts
    onnx-ir/src/phases/node_conversion.rs         Conv, pools: how many spatial dimensions
    burn-onnx/src/import/burn/node_codegen.rs     which get code generated
    burn-onnx/src/import/burn/node/<op>.rs        which inputs are stored as weights (`collect_tensors`), and which
                                                  generated code names a float type instead of following its input
"""
import json
import pathlib
import re
import sys


def uncommented(text):
    return re.sub(r"//[^\n]*", "", text)


def before_tests(text):
    at = text.find("#[cfg(test)]")
    return text if at < 0 else text[:at]


def count_spec(text):
    """`InputSpec::Exact(2)` and its kin as {"exact": 2} | {"at_least": n} | {"range": [a, b]} | {"by_opset": [...]}."""
    text = text.strip()
    if m := re.fullmatch(r"\w+Spec::Exact\((\d+)\)", text):
        return {"exact": int(m[1])}
    if m := re.fullmatch(r"\w+Spec::AtLeast\((\d+)\)", text):
        return {"at_least": int(m[1])}
    if m := re.fullmatch(r"\w+Spec::Range\((\d+),\s*(\d+|usize::MAX)\)", text):
        return {"at_least": int(m[1])} if not m[2].isdigit() or int(m[2]) >= 2**31 - 1 else {"range": [int(m[1]), int(m[2])]}
    if m := re.fullmatch(r"\w+Spec::OpsetDependent\(vec!\[(.*)\]\)", text, re.S):
        steps = re.findall(r"\((\d+),\s*(\w+Spec::\w+\([^()]*\))\s*\)", m[1])
        if steps:
            return {"by_opset": [[int(opset), count_spec(spec)] for opset, spec in steps]}
    raise SystemExit(f"a count this script doesn't read: {text!r}")


def node_spec(source, processor):
    """The NodeSpec `processor` declares in `source`, or the default one (any opset, any counts)."""
    default = {"min_opset": 1, "inputs": {"at_least": 0}, "outputs": {"at_least": 0}}
    m = re.search(r"impl\s+NodeProcessor\s+for\s+%s\s*\{" % processor, source)
    if not m:
        raise SystemExit(f"no `impl NodeProcessor for {processor}`")
    rest = source[m.end():]
    end = re.search(r"\nimpl ", rest)
    spec = re.search(r"fn spec\(&self\) -> NodeSpec \{(.*?)\n    \}", rest, re.S)
    if not spec or (end and spec.start() > end.start()):
        return default
    body = uncommented(spec[1])
    if "NodeSpec::default()" in body:
        return default
    fields = dict(re.findall(r"(min_opset|max_opset|inputs|outputs):\s*(.*?),\s*(?=min_opset:|max_opset:|inputs:|outputs:|\}\s*$)", body + " ", re.S))
    if set(fields) != {"min_opset", "max_opset", "inputs", "outputs"}:
        raise SystemExit(f"{processor}: a NodeSpec this script doesn't read: {body!r}")
    out = {"min_opset": int(fields["min_opset"]), "inputs": count_spec(fields["inputs"]), "outputs": count_spec(fields["outputs"])}
    if m := re.fullmatch(r"Some\((\d+)\)", fields["max_opset"].strip()):
        out["max_opset"] = int(m[1])
    return out


def main():
    registry, version = pathlib.Path(sys.argv[1]), sys.argv[2]
    ir, onnx = registry / f"onnx-ir-{version}" / "src", registry / f"burn-onnx-{version}" / "src" / "import" / "burn"

    # Every operator name the parser resolves (case-insensitively), and the type of its node.
    text = (ir / "ir" / "node.rs").read_text()
    table = text[text.index("define_node_enum! {"):]
    table = table[: table.index("\n}\n")]
    variants = dict((name, module) for name, module, _ in re.findall(r"^\s*(\w+) => (\w+)::(\w+),", table, re.M))
    if len(variants) < 150:
        raise SystemExit("ir/node.rs: the list of operators wasn't found")

    text = (ir / "registry.rs").read_text()
    processors = dict((name, (module, processor)) for name, module, processor in
                      re.findall(r"NodeType::(\w+),\s*Box::new\(crate::node::(\w+)::(\w+)\)", text))
    if len(processors) < 150:
        raise SystemExit("registry.rs: the processors weren't found")

    text = (onnx / "node_codegen.rs").read_text()
    table = text[text.index("impl_node_codegen_dispatch! {"):]
    generated = set(re.findall(r"^\s*(\w+),", table[: table.index("\n}")], re.M))
    if len(generated) < 150:
        raise SystemExit("node_codegen.rs: the operators with code generation weren't found")

    # Conv and the pools are renamed by how many spatial dimensions their kernel has; other counts stop the import.
    text = (ir / "phases" / "node_conversion.rs").read_text()
    text = text[text.index("fn remap_node_type"):]
    by_rank = {}
    for name, arms in re.findall(r"NodeType::(\w+) =>\s*\{?\s*remap_node_with_kernel_shape\(node, \|spatial_dims\| match spatial_dims \{(.*?)\}\)", text, re.S):
        by_rank[name] = {int(rank): target for rank, target in re.findall(r"(\d+) => NodeType::(\w+)", arms)}
    if set(by_rank) != {"Conv", "ConvTranspose", "MaxPool", "AveragePool", "LpPool"}:
        raise SystemExit(f"node_conversion.rs: the renamed operators are now {sorted(by_rank)}")

    def support(name):
        """What an import does with the node type `name`."""
        if name not in processors:
            return {"unsupported": "no processor (onnx-ir/src/registry.rs)"}
        module, processor = processors[name]
        if module == "unsupported":
            return {"unsupported": "a placeholder (onnx-ir/src/node/unsupported.rs)"}
        if name not in generated:
            return {"unsupported": "no code generation (burn-onnx/src/import/burn/node_codegen.rs)"}
        return node_spec((ir / "node" / f"{module}.rs").read_text(), processor)

    ops = {}
    for name in sorted(variants):
        if name in by_rank:
            ops[name] = {"by_kernel_rank": {str(rank): support(target) for rank, target in sorted(by_rank[name].items())}}
        elif not any(name in targets.values() for targets in by_rank.values()) and name != "Linear":
            # Conv2d and its kin, and Linear, are burn-onnx's own names, not operators a graph can hold.
            ops[name] = support(name)

    # Which inputs become a layer's stored weights: burn-onnx declares the weight whether or not the input is a
    # constant, and writes it only when it is.
    struct_to_names = {}
    text = (ir / "ir" / "node.rs").read_text()
    for name, _, struct in re.findall(r"^\s*(\w+) => (\w+)::(\w+),", text, re.M):
        struct_to_names.setdefault(struct, []).append(name)
    rank_source = {target: name for name, targets in by_rank.items() for target in targets.values()}
    parameters, names_float = {}, {}
    for path in sorted((onnx / "node").glob("*.rs")):
        code = before_tests(path.read_text())
        owners = re.findall(r"impl NodeCodegen for (?:\w+::)*(\w+)", code)
        names = sorted({rank_source.get(n, n) for o in owners for n in struct_to_names.get(o, []) if n != "Linear"})
        collect = re.search(r"fn collect_tensors\(.*?\n    \}\n", code, re.S)
        if collect and names:
            weights = dict((index, label) for label, index in
                           re.findall(r"Some\((\w+?)(?:_input)?\) = self\s*\.inputs\s*\.get\((\d+)\)", collect[0]))
            for name in names if weights else []:
                parameters.setdefault(name, {}).update(weights)
        # Generated code that names the float type it makes (the graph's f32) where it could follow its input.
        how = [label for label, pattern in (
            ("converts to a float type by name", r"\.(float\(\)|#kind_fn)\s*\.cast\(#"),
            ("makes a tensor of a float type by name", r"\(&self\.device, #\w*dtype\w*\)"),
            ("casts to a FloatDType by name", r"FloatDType::F(32|64)"),
        ) if re.search(pattern, code)]
        for name in names if how else []:
            names_float[name] = how
    if not {"Conv", "BatchNormalization", "PRelu"} <= set(parameters) or not {"Cast", "Range"} <= set(names_float):
        raise SystemExit("burn-onnx's node files: the weights or the float types weren't found")

    json.dump({
        "burn_onnx": version,
        "read_by": "dev/ml/burn_onnx_support.py, from the crates' source",
        "ops": ops,
        "parameters": {k: dict(sorted(v.items())) for k, v in sorted(parameters.items())},
        "names_float_type": dict(sorted(names_float.items())),
    }, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main()
