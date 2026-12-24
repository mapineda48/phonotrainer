# SPDX-License-Identifier: GPL-3.0-or-later
"""Paths and small helpers shared by the export and verification scripts."""

from __future__ import annotations

import hashlib
import json
import os
import sys
from pathlib import Path

PHONES_REPO = "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k"
PHONES_WEIGHTS = "model.safetensors"
SEPARATION_REPO = "adefossez/HTDemucs"
SEPARATION_WEIGHTS = "955717e8.safetensors"

# ONNX opset of every exported graph. 20 is the first one with a native Gelu operator,
# which both networks use everywhere.
OPSET = 20


def _main_checkout() -> Path:
    """The main checkout, also when this file lives in a worktree under .claude/worktrees."""
    here = Path(__file__).resolve()
    for parent in here.parents:
        if parent.name == "worktrees" and parent.parent.name == ".claude":
            return parent.parent.parent
    return here.parents[2]


LOCAL = Path(os.environ.get("PHONOTRAINER_LOCAL", _main_checkout() / ".local"))
MODELS = LOCAL / "models"          # exported graphs, never committed
WORK = LOCAL / "model-export"      # test audio and measurement results, never committed

# The Python application the exports are compared with (read-only).
LEGACY_APP = Path(os.environ.get(
    "PHONOTRAINER_LEGACY", _main_checkout() / ".claude" / "worktrees" / "legacy-python"))


def hub_file(repo: str, name: str) -> Path:
    """A file of the Hugging Face cache; never downloads."""
    from huggingface_hub import hf_hub_download

    return Path(hf_hub_download(repo, name, local_files_only=True))


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        while block := fh.read(1 << 22):
            digest.update(block)
    return digest.hexdigest()


def session(path: Path | str, threads: int = 0, **config: str):
    """An onnxruntime CPU session; `threads` 0 lets onnxruntime choose."""
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.intra_op_num_threads = threads
    options.log_severity_level = 3
    for key, value in config.items():
        options.add_session_config_entry(key.replace("__", "."), value)
    return ort.InferenceSession(str(path), options, providers=["CPUExecutionProvider"])


def save_result(name: str, data: dict) -> Path:
    """Write a measurement as JSON next to the test audio (never committed)."""
    WORK.mkdir(parents=True, exist_ok=True)
    path = WORK / f"{name}.json"
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    return path


def use_legacy_app() -> None:
    """Make the Python application importable, to compare against the real thing."""
    if not (LEGACY_APP / "phonotrainer").is_dir():
        raise SystemExit(f"the Python application is not at {LEGACY_APP}: "
                         "set PHONOTRAINER_LEGACY to its checkout")
    sys.path.insert(0, str(LEGACY_APP))
    sys.dont_write_bytecode = True
