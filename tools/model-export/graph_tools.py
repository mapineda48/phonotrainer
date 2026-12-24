# SPDX-License-Identifier: GPL-3.0-or-later
"""Clean-up applied to every exported graph before it is saved."""

from __future__ import annotations

from pathlib import Path

import onnx

# Initializers smaller than this stay inside the .onnx file: onnxruntime needs the
# values of shape constants while it loads the graph.
EXTERNAL_THRESHOLD_BYTES = 1024


def clean(model: onnx.ModelProto, metadata: dict[str, str],
          dimensions: dict[str, tuple] | None = None) -> onnx.ModelProto:
    """Drop the exporter's debug data, name the dynamic axes, record the origin.

    The exporter attaches to every node a Python stack trace, with the absolute paths
    of the machine that ran it: about 3 MB, and nothing a shipped file should carry.
    """
    graph = model.graph
    for item in (*graph.node, *graph.initializer, *graph.input, *graph.output):
        del item.metadata_props[:]
        item.doc_string = ""
    del graph.value_info[:]             # onnxruntime infers the shapes again
    del graph.metadata_props[:]
    graph.doc_string = model.doc_string = ""
    del model.metadata_props[:]
    onnx.helper.set_model_props(model, metadata)
    for value in (*graph.input, *graph.output):
        if dimensions and value.name in dimensions:
            dims = value.type.tensor_type.shape.dim
            for dim, name in zip(dims, dimensions[value.name], strict=True):
                if isinstance(name, str):
                    dim.Clear()
                    dim.dim_param = name
    return model


def save(model: onnx.ModelProto, path: Path) -> None:
    """Write `path` and its weights, `path`.data, replacing earlier ones."""
    data = path.with_name(path.name + ".data")
    path.unlink(missing_ok=True)
    data.unlink(missing_ok=True)
    onnx.save_model(model, str(path), save_as_external_data=True, all_tensors_to_one_file=True,
                    location=data.name, size_threshold=EXTERNAL_THRESHOLD_BYTES)


def origin(weights: Path, repo: str, license_id: str) -> dict[str, str]:
    """Metadata naming the weights a graph was made from. In the Hugging Face cache
    the folder of a file is the commit it belongs to."""
    return {"source_repository": f"https://huggingface.co/{repo}",
            "source_revision": weights.parent.name,
            "source_file": weights.name,
            "source_license": license_id}
