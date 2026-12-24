# SPDX-License-Identifier: GPL-3.0-or-later
"""manifest.json: every exported file with its SHA-256, and what produced it."""

from __future__ import annotations

import importlib.metadata
import os
import platform
import re
import subprocess
import sys
from pathlib import Path

from common import HERE, SEED, clips_dir, legacy_dir, out_dir, require_app, sha256, write_json

PACKAGES = ("numpy", "torch", "torchaudio", "transformers", "faster-whisper", "ctranslate2",
            "onnxruntime", "av", "tokenizers", "praat-parselmouth", "panphon", "g2p-en", "nltk",
            "inflect", "demucs", "soundfile", "pytest")
MODELS = ("Systran/faster-whisper-small",
          "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k",
          "adefossez/HTDemucs")


def _first_line(*command: str) -> str:
    proc = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace")
    return (proc.stdout or proc.stderr).strip().splitlines()[0]


def _model_revisions() -> dict[str, str | None]:
    from huggingface_hub.constants import HF_HUB_CACHE

    found = {}
    for model in MODELS:
        ref = Path(HF_HUB_CACHE) / f"models--{model.replace('/', '--')}" / "refs" / "main"
        found[model] = ref.read_text(encoding="utf-8").strip() if ref.is_file() else None
    return found


def _data_files() -> dict[str, str]:
    """The dictionary and the g2p weights: neither carries a version of its own."""
    import g2p_en
    import nltk

    return {
        "nltk corpora/cmudict/cmudict": sha256(Path(str(nltk.data.find("corpora/cmudict/cmudict")))),
        "g2p_en/checkpoint20.npz": sha256(Path(g2p_en.__file__).parent / "checkpoint20.npz"),
        "g2p_en/homographs.en": sha256(Path(g2p_en.__file__).parent / "homographs.en"),
    }


def _legacy_commit() -> str | None:
    proc = subprocess.run(["git", "rev-parse", "--verify", "--quiet", "legacy-python"], cwd=HERE,
                          capture_output=True, encoding="utf-8")
    return proc.stdout.strip() or None


def files() -> list[Path]:
    root = out_dir()
    return sorted((p for p in root.rglob("*") if p.is_file() and p != root / "manifest.json"),
                  key=lambda p: p.relative_to(root).as_posix())


def write() -> None:
    import parselmouth
    import torch

    import phonotrainer
    from clips import espeak
    from phonotrainer import metrics, phenomena

    root, package = out_dir(), legacy_dir() / "phonotrainer"
    write_json(root / "manifest.json", {
        "application": {
            "version": phonotrainer.__version__,
            "legacy_python_commit": _legacy_commit(),
            "rules_version": phenomena.RULES_VERSION,
            "metrics_version": metrics.METRICS_VERSION,
        },
        "application_sources": {p.name: sha256(p) for p in sorted(package.glob("*.py"))},
        "seed": SEED,
        "python": platform.python_version(),
        "platform": f"{platform.system()} {platform.machine()}",
        "logical_cpus": os.cpu_count(),
        "torch_threads": torch.get_num_threads(),
        "packages": {name: importlib.metadata.version(name) for name in PACKAGES},
        "praat": parselmouth.PRAAT_VERSION,
        "ffmpeg": re.sub(r" Copyright.*", "", _first_line("ffmpeg", "-version")),
        "espeak_ng": re.sub(r"\s+Data at:.*", "", _first_line(str(espeak()), "--version")),
        "models": _model_revisions(),
        "data": _data_files(),
        "changes_to_the_run": [
            "av.open() ignores the metadata_errors argument that faster-whisper 1.2.1 passes "
            "and PyAV 19 rejects",
            "separation reads a frozen clock, so meta.dialogue_separation.seconds is 0.0",
            "one phone engine instance serves every clip",
        ],
        "clips": {p.name: sha256(p) for p in sorted(clips_dir().glob("*.wav"))},
        "files": {p.relative_to(root).as_posix(): {"bytes": p.stat().st_size, "sha256": sha256(p)}
                  for p in files()},
    })


if __name__ == "__main__":
    require_app()
    write()
    sys.exit(0)
