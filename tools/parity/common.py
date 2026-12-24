# SPDX-License-Identifier: GPL-3.0-or-later
"""Paths, serialization and small helpers shared by the parity exporters."""

from __future__ import annotations

import contextlib
import hashlib
import json
import math
import os
import subprocess
import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
SEED = 20261224          # every random signal, word sample and fuzz case derives from it


def _main_checkout() -> Path:
    """The main working tree of this repository: linked worktrees share its .local/."""
    common = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=HERE, capture_output=True, encoding="utf-8", check=True).stdout.strip()
    return Path(common).parent


def _path(variable: str, default) -> Path:
    value = os.environ.get(variable)
    return Path(value).resolve() if value else default()


def legacy_dir() -> Path:
    """The checkout of the Python application (read only)."""
    return _path("PARITY_LEGACY",
                 lambda: _main_checkout() / ".claude" / "worktrees" / "legacy-python")


def out_dir() -> Path:
    return _path("PARITY_OUT", lambda: _main_checkout() / ".local" / "parity")


def clips_dir() -> Path:
    return _path("PARITY_CLIPS", lambda: _main_checkout() / ".local" / "clips")


def require_app() -> None:
    """Fail early when the wrong interpreter, mode or application is in use."""
    if not sys.flags.utf8_mode:
        sys.exit("run the exporters with PYTHONUTF8=1 (or python -X utf8)")
    import phonotrainer

    found = Path(phonotrainer.__file__).resolve().parent.parent
    if found != legacy_dir().resolve():
        sys.exit(f"phonotrainer is imported from {found}, not from {legacy_dir()}")


# --- serialization ------------------------------------------------------------------
def plain(obj):
    """A deep copy of `obj` made of JSON types only, at full precision.

    NaN becomes None; an infinity is written as the string "inf" or "-inf".
    float32 scalars are widened to float64 exactly. Tuples become lists and sets
    sorted lists.
    """
    if obj is None or isinstance(obj, (bool, str)):
        return obj
    if isinstance(obj, np.bool_):
        return bool(obj)
    if isinstance(obj, (int, np.integer)):
        return int(obj)
    if isinstance(obj, (float, np.floating)):
        value = float(obj)
        if math.isnan(value):
            return None
        if math.isinf(value):
            return "inf" if value > 0 else "-inf"
        return value
    if isinstance(obj, np.ndarray):
        return [plain(v) for v in obj]
    if isinstance(obj, dict):
        return {k if isinstance(k, str) else str(k): plain(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple)):
        return [plain(v) for v in obj]
    if isinstance(obj, (set, frozenset)):
        return sorted(plain(v) for v in obj)
    raise TypeError(f"not serializable: {type(obj).__name__}")


def write_json(path: Path, obj) -> None:
    """UTF-8 JSON, LF, one line per entry of the top-level containers."""
    path.parent.mkdir(parents=True, exist_ok=True)
    data = plain(obj)

    def line(value) -> str:
        return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(", ", ": "))

    def block(value, indent: str) -> str:
        if isinstance(value, list) and value and isinstance(value[0], (dict, list)):
            inner = ",\n".join(f"{indent} {line(v)}" for v in value)
            return f"[\n{inner}\n{indent}]"
        return line(value)

    if isinstance(data, dict):
        body = ",\n".join(f" {line(k)}: {block(v, ' ')}" for k, v in data.items())
        text = "{\n" + body + "\n}\n"
    else:
        text = block(data, "") + "\n"
    path.write_text(text, encoding="utf-8", newline="\n")


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def write_npy(path: Path, array, dtype: str) -> None:
    """`dtype` is explicit and little-endian ('<f4', '<f8', '<i4'…); C order."""
    path.parent.mkdir(parents=True, exist_ok=True)
    np.save(path, np.ascontiguousarray(np.asarray(array), dtype=np.dtype(dtype)),
            allow_pickle=False)


def read_npy(path: Path) -> np.ndarray:
    return np.load(path, allow_pickle=False)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        while chunk := fh.read(1 << 20):
            digest.update(chunk)
    return digest.hexdigest()


def fresh_dir(path: Path) -> Path:
    """An empty directory below the output or clips root, wiped if it existed."""
    import shutil

    resolved = path.resolve()
    if not any(resolved.is_relative_to(root.resolve()) and resolved != root.resolve()
               for root in (out_dir(), clips_dir())):
        raise ValueError(f"refusing to wipe {resolved}")
    if resolved.exists():
        shutil.rmtree(resolved)
    resolved.mkdir(parents=True)
    return resolved


@contextlib.contextmanager
def patched(owner, name: str, make):
    """Replace `owner.name` with `make(original)` for the duration of the block."""
    original = getattr(owner, name)
    setattr(owner, name, make(original))
    try:
        yield original
    finally:
        setattr(owner, name, original)
