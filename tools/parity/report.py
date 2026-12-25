# SPDX-License-Identifier: GPL-3.0-or-later
"""The report of a made-up analysis, small enough to commit.

    PYTHONUTF8=1 <the application's python> tools/parity/report.py

The recorded clips hold no text that needs escaping, and nothing of the engine and the fields that
only older analyses have. crates/app/tests/parity/report/analysis.json does, written by hand, and
this writes the page of the application next to it.
"""

from __future__ import annotations

import json

import numpy as np
from phonotrainer.report import render_html

from common import HERE, require_app

FOLDER = HERE.parents[1] / "crates" / "app" / "tests" / "parity" / "report"


def main() -> None:
    require_app()
    analysis = json.loads((FOLDER / "analysis.json").read_text(encoding="utf-8"))
    for segment in analysis["segments"]:
        # as when the application writes the page, before the times go through JSON: see the
        # rounding rules in README.md
        segment.update(start=np.float64(segment["start"]), end=np.float64(segment["end"]))
    page = FOLDER / "report.html"
    page.write_text(render_html(analysis), encoding="utf-8", newline="\n")
    print(page, page.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
