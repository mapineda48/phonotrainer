# SPDX-License-Identifier: GPL-3.0-or-later
"""Half-precision variants of the exported graphs.

    python convert_fp16.py phones | separation

<model>.fp16.onnx          float16 weights AND arithmetic, for GPU providers. Inputs and
                           outputs stay float32.
phones.fp16-weights.onnx   float16 weights, float32 arithmetic, for the CPU provider.
                           The separator needs none: its original safetensors file is
                           float16 already, and separation.linked.onnx reads it as is.
"""

from __future__ import annotations

import argparse

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper
from onnxruntime.transformers.float16 import DEFAULT_OP_BLOCK_LIST, convert_float_to_float16

from common import MODELS
from graph_tools import EXTERNAL_THRESHOLD_BYTES, save

# Operators kept in float32, on top of onnxruntime's own list:
#   LogSoftmax             float16 has steps of 1/64 at the -16..-32 of unlikely labels
#   InstanceNormalization  the export of GroupNorm(1, C): it adds up to 8 million values
#                          (one 7.8 s segment), and float16 ends at 65504
FLOAT32_OPS = [*DEFAULT_OP_BLOCK_LIST, "LogSoftmax", "InstanceNormalization"]


def constant_nodes(graph: onnx.GraphProto) -> set[str]:
    """Nodes that depend on no input: weight normalization, positional embeddings. They
    run once, at load time, so float32 costs nothing and keeps their full precision."""
    known = {tensor.name for tensor in graph.initializer} | {""}
    names = set()
    for node in graph.node:
        if all(name in known for name in node.input):
            known.update(node.output)
            names.add(node.name)
    return names


def edge_nodes(graph: onnx.GraphProto) -> set[str]:
    """Everything before the first convolutions and after the last transposed ones: the
    separator's mean/std normalization of a segment and its inverse. The statistics are
    sums over millions of samples, and the outputs should not be rounded to float16."""
    names, before = set(), {value.name for value in graph.input}
    for node in graph.node:
        if node.op_type != "Conv" and before.intersection(node.input):
            before.update(node.output)
            names.add(node.name)
    after = {value.name for value in graph.output}
    for node in reversed(graph.node):
        if node.op_type != "ConvTranspose" and after.intersection(node.output):
            after.update(node.input)
            names.add(node.name)
    return names


def drop_lossy_round_trips(graph: onnx.GraphProto) -> None:
    """The converter casts every edge on its own, so a tensor between two float32 nodes
    goes float32 → float16 → float32 and loses its precision. Connect those directly."""
    casts = {node.output[0]: node for node in graph.node if node.op_type == "Cast"}
    target = {name: node.attribute[0].i for name, node in casts.items()}
    replacement = {}
    for name, node in casts.items():
        inner = casts.get(node.input[0])
        if (target[name] == TensorProto.FLOAT and inner is not None
                and target[inner.output[0]] == TensorProto.FLOAT16):
            replacement[name] = inner.input[0]
    outputs = {value.name for value in graph.output}
    for node in graph.node:
        for k, name in enumerate(node.input):
            node.input[k] = replacement.get(name, name)
    for name in outputs & replacement.keys():       # a graph output keeps its name
        casts[name].op_type = "Identity"
        del casts[name].attribute[:]
        casts[name].input[0] = replacement[name]
    used = outputs | {name for node in graph.node for name in node.input}
    while dead := [n for n in graph.node if not used.intersection(n.output)]:
        for node in dead:
            graph.node.remove(node)
        used = outputs | {name for node in graph.node for name in node.input}


def sort_nodes(graph: onnx.GraphProto) -> None:
    """The converter appends its casts at the end; ONNX wants topological order."""
    known = {t.name for t in graph.initializer} | {v.name for v in graph.input} | {""}
    waiting, ordered = list(graph.node), []
    while waiting:
        ready = [n for n in waiting if known.issuperset(n.input)]
        assert ready, "the graph has a cycle or a missing tensor"
        for node in ready:
            known.update(node.output)
        ordered += ready
        done = {id(node) for node in ready}
        waiting = [n for n in waiting if id(n) not in done]
    ordered = [onnx.NodeProto.FromString(n.SerializeToString()) for n in ordered]
    del graph.node[:]
    graph.node.extend(ordered)


def to_float16(model: onnx.ModelProto, normalized_inside: bool) -> onnx.ModelProto:
    for k, node in enumerate(model.graph.node):
        node.name = node.name or f"node_{k}"
    float32_nodes = constant_nodes(model.graph)
    if normalized_inside:
        float32_nodes |= edge_nodes(model.graph)
    model = convert_float_to_float16(model, keep_io_types=True, op_block_list=FLOAT32_OPS,
                                     node_block_list=sorted(float32_nodes))
    drop_lossy_round_trips(model.graph)
    sort_nodes(model.graph)
    del model.graph.value_info[:]
    return model


def store_float16(model: onnx.ModelProto) -> onnx.ModelProto:
    """Float16 initializers behind a Cast to float32, folded when the model loads."""
    casts = []
    for tensor in model.graph.initializer:
        values = numpy_helper.to_array(tensor)
        if values.dtype != np.float32 or values.nbytes < EXTERNAL_THRESHOLD_BYTES:
            continue
        assert np.abs(values).max() <= np.finfo(np.float16).max
        name = tensor.name
        tensor.CopyFrom(numpy_helper.from_array(values.astype(np.float16), f"{name}.fp16"))
        casts.append(helper.make_node("Cast", [f"{name}.fp16"], [name],
                                      name=f"load.{name}", to=TensorProto.FLOAT))
    nodes = list(model.graph.node)
    del model.graph.node[:]
    model.graph.node.extend(casts + nodes)
    return model


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("model", choices=("phones", "separation"))
    name = parser.parse_args().model
    source = MODELS / f"{name}.onnx"
    save(to_float16(onnx.load(source), normalized_inside=name == "separation"),
         MODELS / f"{name}.fp16.onnx")
    if name == "phones":
        save(store_float16(onnx.load(source)), MODELS / f"{name}.fp16-weights.onnx")


if __name__ == "__main__":
    main()
