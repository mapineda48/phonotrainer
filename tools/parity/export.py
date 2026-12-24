# SPDX-License-Identifier: GPL-3.0-or-later
"""Regenerate the whole parity kit: clips, pipeline stages, tables, cases, manifest.

    PYTHONUTF8=1 <the application's python> tools/parity/export.py [step ...]

Without arguments every step runs in order and the result is verified. See README.md.
"""

from __future__ import annotations

import os
import subprocess
import sys

from common import HERE, clips_dir, legacy_dir, out_dir, require_app

STEPS = ("clips", "stages", "tables", "cases", "praat", "learner", "manifest", "verify")


def main() -> None:
    require_app()
    chosen = sys.argv[1:] or list(STEPS)
    unknown = set(chosen) - set(STEPS)
    if unknown:
        sys.exit(f"unknown step {sorted(unknown)}; the steps are {', '.join(STEPS)}")
    for root in (clips_dir(), out_dir()):
        root.mkdir(parents=True, exist_ok=True)
    env = {**os.environ,
           "PYTHONUTF8": "1", "PYTHONDONTWRITEBYTECODE": "1",
           # the models come from the local cache: nothing is looked up or updated
           "HF_HUB_OFFLINE": "1", "HF_HUB_DISABLE_PROGRESS_BARS": "1", "TQDM_DISABLE": "1",
           "PARITY_LEGACY": str(legacy_dir()), "PARITY_OUT": str(out_dir()),
           "PARITY_CLIPS": str(clips_dir())}
    for step in STEPS:
        if step in chosen:
            print(f"== {step}", flush=True)
            subprocess.run([sys.executable, str(HERE / f"{step}.py")], check=True, env=env)


if __name__ == "__main__":
    main()
