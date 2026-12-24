# SPDX-License-Identifier: GPL-3.0-or-later
"""Make a graph read its weights from the original safetensors file.

    python link_weights.py phones        phones.onnx     → phones.linked.onnx
    python link_weights.py separation    separation.onnx → separation.linked.onnx

A safetensors file is an 8-byte header length, a JSON header and the raw little-endian
tensors. ONNX external data is "these bytes, at this offset, of that file". So an
initializer whose bytes are in the safetensors file can point there. When they are
there in another form, the initializer takes the original form and the graph gets the
nodes that convert it (Cast for float16, Transpose); onnxruntime folds those
once, while it loads the model. The rest stays inside the .onnx file.

The matching is by content, never by name: a mapping is written only after the
conversion reproduced the exported initializer bit for bit.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import struct
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

from common import (MODELS, PHONES_REPO, PHONES_WEIGHTS, SEPARATION_REPO,
                    SEPARATION_WEIGHTS, hub_file, save_result)

SOURCES = {"phones": (PHONES_REPO, PHONES_WEIGHTS),
           "separation": (SEPARATION_REPO, SEPARATION_WEIGHTS)}
DTYPES = {"F32": (np.dtype("<f4"), TensorProto.FLOAT),
          "F16": (np.dtype("<f2"), TensorProto.FLOAT16)}


@dataclass(frozen=True)
class Source:
    """Where the values of an initializer are in the safetensors file."""
    tensor: str                     # name in the safetensors file
    dtype: str                      # F32 or F16
    shape: tuple[int, ...]          # shape of the bytes that are read
    offset: int                     # absolute, in the file
    transposed: bool                # the graph wants the 2-D transpose

    @property
    def length(self) -> int:
        return int(np.prod(self.shape)) * DTYPES[self.dtype][0].itemsize


def read_header(path: Path) -> tuple[dict, int]:
    with open(path, "rb") as fh:
        size, = struct.unpack("<Q", fh.read(8))
        header = json.loads(fh.read(size))
    header.pop("__metadata__", None)
    return header, 8 + size


def key(values: np.ndarray) -> str:
    return hashlib.sha256(np.ascontiguousarray(values).tobytes()).hexdigest()


def index_weights(path: Path) -> dict[str, Source]:
    """sha256 of the float32 bytes → source, for every tensor, its transpose, and the
    three rows-blocks (query, key, value) of nn.MultiheadAttention's packed matrices."""
    header, start = read_header(path)
    raw = np.memmap(path, dtype=np.uint8, mode="r")
    index: dict[str, Source] = {}
    for name, entry in header.items():
        dtype, shape = entry["dtype"], tuple(entry["shape"])
        begin, end = (start + o for o in entry["data_offsets"])
        values = raw[begin:end].view(DTYPES[dtype][0]).reshape(shape)
        pieces = [(name, values, begin)]
        if "in_proj" in name:
            rows = shape[0] // 3
            pieces += [(f"{name}[{k}]", values[k * rows:(k + 1) * rows],
                        begin + k * (end - begin) // 3) for k in range(3)]
        for piece, part, offset in pieces:
            part32 = part.astype(np.float32)
            index.setdefault(key(part32), Source(piece, dtype, part.shape, offset, False))
            if part.ndim == 2:
                index.setdefault(key(part32.T),
                                 Source(piece, dtype, part.shape, offset, True))
    return index


def point_to(tensor: TensorProto, location: str, source: Source) -> None:
    for field in ("raw_data", "float_data", "int32_data"):
        tensor.ClearField(field)
    del tensor.external_data[:]
    tensor.data_type = DTYPES[source.dtype][1]
    tensor.data_location = TensorProto.EXTERNAL
    for name, value in (("location", location), ("offset", source.offset),
                        ("length", source.length)):
        entry = tensor.external_data.add()
        entry.key, entry.value = name, str(value)


def link(graph_path: Path, weights: Path, output: Path, location: str) -> dict:
    index = index_weights(weights)
    model = onnx.load(graph_path)                       # with its values
    graph = model.graph
    counts, bytes_inside, unmapped, new_nodes = Counter(), 0, [], []
    for tensor in graph.initializer:
        values = numpy_helper.to_array(tensor)
        source = index.get(key(values)) if tensor.data_type == TensorProto.FLOAT else None
        if source is None or values.size == 1:
            bytes_inside += values.nbytes
            counts["inside"] += 1
            if values.dtype == np.float32 and values.size > 1:
                unmapped.append({"name": tensor.name, "shape": list(values.shape),
                                 "bytes": values.nbytes})
            tensor.CopyFrom(numpy_helper.from_array(values, tensor.name))
            continue
        # The bytes are read with the file's own type and, if they need a transpose,
        # its own shape; any other shape is a free reinterpretation of the same bytes.
        final = tensor.name
        steps = [("Cast", {"to": TensorProto.FLOAT})] if source.dtype == "F16" else []
        if source.transposed:
            steps.append(("Transpose", {"perm": [1, 0]}))
            del tensor.dims[:]
            tensor.dims.extend(source.shape)
        if steps:
            tensor.name = current = f"{final}.file"
            for k, (op, attributes) in enumerate(steps):
                result = final if k == len(steps) - 1 else f"{final}.{op.lower()}"
                new_nodes.append(helper.make_node(op, [current], [result],
                                                  name=f"load.{result}", **attributes))
                current = result
        point_to(tensor, location, source)
        counts["+".join(op for op, _ in steps) or "direct"] += 1
        counts["mapped bytes"] += source.length
    nodes = list(graph.node)
    del graph.node[:]
    graph.node.extend(new_nodes + nodes)
    output.unlink(missing_ok=True)
    output.write_bytes(model.SerializeToString())
    return {"graph": output.name, "graph_bytes": output.stat().st_size,
            "weights": weights.name, "weights_bytes": weights.stat().st_size,
            "initializers": dict(counts), "bytes_inside_graph": bytes_inside,
            "unmapped_float_tensors": unmapped}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("model", choices=SOURCES)
    parser.add_argument("--copy-weights", action="store_true",
                        help="copy the safetensors file next to the graph, to load it")
    args = parser.parse_args()
    weights = hub_file(*SOURCES[args.model])
    output = MODELS / f"{args.model}.linked.onnx"
    report = link(MODELS / f"{args.model}.onnx", weights, output, weights.name)
    if args.copy_weights:
        shutil.copyfile(weights, MODELS / weights.name)
    print(json.dumps({**report, "unmapped_float_tensors":
                      len(report["unmapped_float_tensors"])}, indent=2))
    print(save_result(f"link_{args.model}", report))


if __name__ == "__main__":
    main()
