# SPDX-License-Identifier: GPL-3.0-or-later
"""learner_audio: native spans of the analyzed clips against takes, measured and
compared by the application's own functions."""

from __future__ import annotations

from pathlib import Path

import numpy as np

from common import (SEED, clips_dir, fresh_dir, out_dir, plain, read_json, require_app,
                    write_json)
from stages import run_dir

SR = 16000


def _clip(name: str) -> np.ndarray:
    import soundfile as sf

    samples, rate = sf.read(str(clips_dir() / f"{name}.wav"), dtype="float64")
    assert rate == SR and samples.ndim == 1
    return samples


def make_takes(folder: Path) -> None:
    """Takes derived from the clips, as 16-bit WAV files."""
    import soundfile as sf

    rng = np.random.default_rng([SEED, 30])
    voice = _clip("ls_2035-147960-0006")
    room = lambda seconds: rng.normal(0.0, 0.0005, int(seconds * SR))  # noqa: E731
    middle = len(voice) // 2
    t = np.arange(int(1.4 * SR)) / SR
    monotone = sum(np.sin(2 * np.pi * 130 * h * t) / h for h in range(1, 9)) * 0.2
    takes = {
        # the same samples declared at another rate: slower and lower, faster and higher
        "slower_lower": (voice, 12800),
        "faster_higher": (voice, 20000),
        "with_a_pause": (np.concatenate([voice[:middle], room(0.6), voice[middle:]]), SR),
        "two_pauses": (np.concatenate([voice[:middle], room(0.4), voice[middle:middle + 8000],
                                       room(0.5), voice[middle + 8000:]]), SR),
        "late_start": (np.concatenate([room(1.1), voice, room(0.7)]), SR),
        "quiet": (0.02 * voice, SR),
        "monotone": (np.concatenate([room(0.3), monotone, room(0.3)]), SR),
        "beginning_only": (voice[:int(0.8 * SR)], SR),
        "noise": (rng.normal(0.0, 0.05, SR), SR),
        "too_short": (voice[:int(0.2 * SR)], SR),
    }
    for name, (samples, rate) in takes.items():
        sf.write(str(folder / f"{name}.wav"), samples, rate, subtype="PCM_16")


# (native clip, segment, word range or None for the whole segment, take). A take is a clip
# or, with a leading "takes/", one of make_takes().
PAIRS = (
    ("ls_2035-147960-0006", 0, None, "ls_2035-147960-0006"),
    ("ls_2035-147960-0006", 0, None, "takes/slower_lower"),
    ("ls_2035-147960-0006", 0, None, "takes/faster_higher"),
    ("ls_2035-147960-0006", 0, None, "takes/with_a_pause"),
    ("ls_2035-147960-0006", 0, None, "takes/two_pauses"),
    ("ls_2035-147960-0006", 0, None, "takes/late_start"),
    ("ls_2035-147960-0006", 0, None, "takes/quiet"),
    ("ls_2035-147960-0006", 0, None, "takes/monotone"),
    ("ls_2035-147960-0006", 0, None, "takes/beginning_only"),
    ("ls_2035-147960-0006", 0, None, "takes/noise"),
    ("ls_2035-147960-0006", 0, None, "takes/too_short"),
    ("ls_2035-147960-0006", 0, (0, 1), "takes/beginning_only"),
    ("ls_1272-135031-0018", 0, None, "ls_2035-147960-0006"),
    ("ls_1272-135031-0020", 0, None, "ls_5694-64038-0005"),
    ("ls_1462-170142-0008", 0, (0, 3), "ls_1272-135031-0018"),
    ("ls_1462-170142-0008", 0, (4, 4), "ls_1272-141231-0016"),
    ("ls_8297-275156-0002", 0, None, "ls_7976-110523-0002"),
    ("joined_speakers", 1, None, "ls_1272-135031-0018"),
    ("joined_speakers", -1, None, "ls_1272-135031-0020"),
    ("es_contractions", 0, (0, 4), "ls_1272-135031-0018"),
    ("es_numerals", -1, None, "es_numerals"),
    ("music_mix", 0, None, "music_mix"),
)


def main() -> None:
    from phonotrainer import learner_audio

    require_app()
    folder = fresh_dir(out_dir() / "learner")
    (folder / "takes").mkdir()
    make_takes(folder / "takes")
    rows, measured = [], {}
    for native_clip, index, span, take in PAIRS:
        app = run_dir(native_clip, False) / "app"
        segments = read_json(app / "analysis.json")["segments"]
        segment = segments[index]
        turn = (segment["start"], segment["end"])
        start, end = turn
        if span is not None:
            start, end = segment["words"][span[0]]["start"], segment["words"][span[1]]["end"]
        row = {"native_clip": native_clip, "segment": index % len(segments),
               "start": start, "end": end, "turn": turn, "take": f"{take}.wav"}
        try:
            native = learner_audio.measure_native(app / "audio.wav", start, end, turn=turn)
        except learner_audio.TakeError as exc:
            rows.append({**row, "native": None, "native_error": exc.code})
            continue
        if take not in measured:
            path = folder / f"{take}.wav" if take.startswith("takes/") else clips_dir() / f"{take}.wav"
            try:
                measured[take] = learner_audio.measure_take(path.read_bytes(), "audio/wav"), None
            except learner_audio.TakeError as exc:
                measured[take] = None, exc.code
        contour, error = measured[take]
        rows.append({**row, "native": plain(native), "take_error": error,
                     "compare": plain(learner_audio.compare(native, contour)) if contour else None})
    write_json(folder / "pairs.json", rows)
    write_json(folder / "takes.json", {
        f"{take}.wav": {"measure": contour, "error": error}
        for take, (contour, error) in measured.items()})
    print(f"{len(rows)} learner pairs, {len(measured)} takes")


if __name__ == "__main__":
    main()
