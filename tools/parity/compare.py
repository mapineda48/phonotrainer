# SPDX-License-Identifier: GPL-3.0-or-later
"""The analyses of the Rust application against those of the Python one, on the same clips.

    python compare.py [--app target/release/phonotrainer.exe] [--components .local/components]
                      [--whisper small] [--keep]

Runs the command line over every clip that `export.py stages` recorded, and pairs the words of
both documents by their text. The speech engines differ, so neither the words nor their times are
the same to the last digit: this measures how much of that reaches the labels. `--keep` compares
the documents of an earlier run. Only the standard library is needed.
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
import subprocess
import time
from collections import Counter
from difflib import SequenceMatcher
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOCAL = ROOT / ".local"


def words(document: Path) -> list[dict]:
    analysis = json.loads(document.read_text(encoding="utf-8"))
    return [word for segment in analysis["segments"] for word in segment["words"]]


def text(word: dict) -> str:
    return re.sub(r"[^a-z0-9']", "", word["word"].lower())


def pairs(ours: list[dict], theirs: list[dict]) -> list[tuple[dict, dict]]:
    matcher = SequenceMatcher(None, [text(w) for w in ours], [text(w) for w in theirs], False)
    return [(ours[block.a + i], theirs[block.b + i])
            for block in matcher.get_matching_blocks() for i in range(block.size)]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--app", type=Path, default=ROOT / "target/release/phonotrainer.exe")
    parser.add_argument("--components", type=Path, default=LOCAL / "components")
    parser.add_argument("--whisper", default="small")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()

    total: Counter[str] = Counter()
    only_ours: Counter[str] = Counter()
    only_theirs: Counter[str] = Counter()
    shifts: list[float] = []
    for recorded in sorted((LOCAL / "parity" / "pipeline").glob("*/sep-*/app/analysis.json")):
        separation = recorded.parents[1].name
        clip = recorded.parents[2].name
        out = LOCAL / "runs" / f"{clip}.{separation}"
        seconds = 0.0
        if not (args.keep and (out / "analysis.json").is_file()):
            command = [args.app, "--components", args.components, "analyze",
                       LOCAL / "clips" / f"{clip}.wav", "-o", out,
                       "--whisper-model", args.whisper]
            if separation == "sep-off":
                command.append("--no-separate-dialogue")
            begin = time.perf_counter()
            subprocess.run(command, check=True, capture_output=True)
            seconds = time.perf_counter() - begin
        ours, theirs = words(out / "analysis.json"), words(recorded)
        paired = pairs(ours, theirs)
        count: Counter[str] = Counter(ours=len(ours), theirs=len(theirs), paired=len(paired))
        for our, their in paired:
            mine, other = set(our["phenomena"]), set(their["phenomena"])
            count["same labels"] += mine == other
            count["same phones"] += our["realized_ipa"] == their["realized_ipa"]
            count["labels in both"] += len(mine & other)
            count["labels in either"] += len(mine | other)
            only_ours.update(mine - other)
            only_theirs.update(other - mine)
            shifts.append(abs(our["start"] - their["start"]))
        total += count
        print(f"{clip + ' ' + separation:32} {seconds:6.1f} s  {row(count)}", flush=True)
    print(f"{'all':41}  {row(total)}")
    print(f"labels: {total['labels in both']} in both, only ours {dict(only_ours)}, "
          f"only theirs {dict(only_theirs)}")
    print(f"start of a word: median {1000 * statistics.median(shifts):.0f} ms apart, "
          f"95 % within {1000 * statistics.quantiles(shifts, n=20)[-1]:.0f} ms")


def row(count: Counter[str]) -> str:
    paired = max(count["paired"], 1)
    return (f"{count['ours']:4} / {count['theirs']:4} words, {count['paired']:4} paired; "
            f"same labels {100 * count['same labels'] / paired:5.1f} %, "
            f"same phones {100 * count['same phones'] / paired:5.1f} %")


if __name__ == "__main__":
    main()
