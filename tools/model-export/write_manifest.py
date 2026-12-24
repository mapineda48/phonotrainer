# SPDX-License-Identifier: GPL-3.0-or-later
"""Describe the exported files in <models>/manifest.json."""

from __future__ import annotations

import json

import onnx
import onnxruntime as ort

from common import (MODELS, PHONES_REPO, PHONES_WEIGHTS, SEPARATION_REPO,
                    SEPARATION_WEIGHTS, hub_file, session, sha256)

GRAPHS = {
    "phones": ("phones.onnx", "phones.linked.onnx", "phones.fp16.onnx",
               "phones.fp16-weights.onnx"),
    "separation": ("separation.onnx", "separation.linked.onnx", "separation.fp16.onnx"),
}
WEIGHTS = {"phones": (PHONES_REPO, PHONES_WEIGHTS),
           "separation": (SEPARATION_REPO, SEPARATION_WEIGHTS)}


def describe_file(name: str) -> dict:
    path = MODELS / name
    return {"file": name, "bytes": path.stat().st_size, "sha256": sha256(path)}


def describe_graph(name: str) -> dict:
    model = onnx.load(MODELS / name, load_external_data=False)
    locations = sorted({entry.value for tensor in model.graph.initializer
                        for entry in tensor.external_data if entry.key == "location"})
    network = session(MODELS / name)            # also proves that it loads

    def values(items):
        return [{"name": v.name, "type": v.type, "shape": v.shape} for v in items]

    return {**describe_file(name),
            "opset": next(o.version for o in model.opset_import if o.domain == ""),
            "ir_version": model.ir_version,
            "inputs": values(network.get_inputs()),
            "outputs": values(network.get_outputs()),
            "external_data": [describe_file(location) for location in locations]}


def main() -> None:
    manifest = {"onnxruntime": ort.__version__, "models": {}}
    for model, graphs in GRAPHS.items():
        repo, file = WEIGHTS[model]
        manifest["models"][model] = {
            "source": {"repository": repo, "revision": hub_file(repo, file).parent.name,
                       "file": file},
            "graphs": [describe_graph(name) for name in graphs]}
    path = MODELS / "manifest.json"
    path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {path}")


if __name__ == "__main__":
    main()
