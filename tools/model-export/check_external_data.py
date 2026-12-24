# SPDX-License-Identifier: GPL-3.0-or-later
"""Where may a graph's external weights live? Asks onnxruntime, case by case.

Uses the separator's graph linked to its safetensors file (link_weights.py), rewritten
with other locations and laid out in a scratch folder.
"""

from __future__ import annotations

import os
import shutil
from pathlib import Path

import numpy as np
import onnx
import onnxruntime as ort

import separation_reference as reference
from common import (MODELS, SEPARATION_REPO, SEPARATION_WEIGHTS, WORK, hub_file,
                    save_result)

GRAPH = MODELS / "separation.linked.onnx"
ROOT = WORK / "external-data"
# Lets a model given as bytes, which has no folder of its own, find its weights.
FOLDER_KEY = "session.model_external_initializers_file_folder_path"


def options(**config) -> ort.SessionOptions:
    out = ort.SessionOptions()
    out.log_severity_level = 4
    for key, value in config.items():
        out.add_session_config_entry(key, value)
    return out


def graph_at(folder: Path, location: str) -> Path:
    """A copy of the graph in `folder` whose weights are said to be at `location`."""
    folder.mkdir(parents=True, exist_ok=True)
    model = onnx.load(GRAPH, load_external_data=False)
    for tensor in model.graph.initializer:
        for entry in tensor.external_data:
            if entry.key == "location":
                entry.value = location
    path = folder / "graph.onnx"
    path.write_bytes(model.SerializeToString())
    return path


def main() -> None:
    weights = hub_file(SEPARATION_REPO, SEPARATION_WEIGHTS).resolve()
    shutil.rmtree(ROOT, ignore_errors=True)
    elsewhere = ROOT / "elsewhere"
    elsewhere.mkdir(parents=True)
    shutil.copyfile(weights, elsewhere / weights.name)

    def beside(case: str, place) -> Path:
        """The graph in its own folder, its weights put next to it by `place`."""
        folder = ROOT / case
        folder.mkdir()
        place(elsewhere / weights.name, folder / weights.name)
        return graph_at(folder, weights.name)

    def from_path(path: Path):
        return ort.InferenceSession(str(path), options(), providers=["CPUExecutionProvider"])

    def subfolder():
        folder = ROOT / "subfolder"
        (folder / "weights").mkdir(parents=True)
        shutil.copyfile(weights, folder / "weights" / weights.name)
        return from_path(graph_at(folder, f"weights/{weights.name}"))

    def junction():
        # What a symbolic link does, without the privilege Windows asks for one.
        import _winapi

        folder = ROOT / "junction"
        path = graph_at(folder, f"weights/{weights.name}")
        _winapi.CreateJunction(str(elsewhere), str(folder / "weights"))
        return from_path(path)

    def bytes_with_folder(folder: Path):
        return ort.InferenceSession(GRAPH.read_bytes(), options(**{FOLDER_KEY: str(folder)}),
                                    providers=["CPUExecutionProvider"])

    def file_in_memory():
        opts = options()
        content = (elsewhere / weights.name).read_bytes()
        opts.add_external_initializers_from_files_in_memory(
            [weights.name], [content], [len(content)])
        return ort.InferenceSession(GRAPH.read_bytes(), opts,
                                    providers=["CPUExecutionProvider"])

    cases = {
        "same folder": lambda: from_path(beside("same", shutil.copyfile)),
        "subfolder of the graph's folder": subfolder,
        "parent folder (../elsewhere/)":
            lambda: from_path(graph_at(ROOT / "parent", f"../elsewhere/{weights.name}")),
        "absolute path":
            lambda: from_path(graph_at(ROOT / "absolute", str(elsewhere / weights.name))),
        "hard link in the same folder": lambda: from_path(beside("hardlink", os.link)),
        "symbolic link in the same folder": lambda: from_path(beside("symlink", os.symlink)),
        "directory junction that leads out of the folder (Windows)": junction,
        "graph as bytes, no folder given":
            lambda: ort.InferenceSession(GRAPH.read_bytes(), options(),
                                         providers=["CPUExecutionProvider"]),
        f"graph as bytes, {FOLDER_KEY}": lambda: bytes_with_folder(elsewhere),
        "graph as bytes, weights file in memory (AddExternalInitializersFromFilesInMemory)":
            file_in_memory,
    }
    segment = np.load(WORK / "separation_20.npy")[:, :reference.SEGMENT_SAMPLES]
    inputs = {"mix": segment[None], "spec": reference.spectrogram(segment)[None]}
    plain = from_path(MODELS / "separation.onnx").run(None, inputs)
    results = {"onnxruntime": ort.__version__}
    for name, load in cases.items():
        try:
            outputs = load().run(None, inputs)
            same = all(np.array_equal(a, b) for a, b in zip(outputs, plain))
            results[name] = "loads, identical output" if same else "loads, OTHER output"
        except Exception as exc:                # noqa: BLE001: the refusal is the result
            results[name] = f"{type(exc).__name__}: {str(exc)[:400]}"
        print(f"- {name}: {results[name]}")
    print(save_result("external_data", results))
    shutil.rmtree(ROOT, ignore_errors=True)


if __name__ == "__main__":
    main()
