# SPDX-License-Identifier: GPL-3.0-or-later
"""The pipeline's own decisions at their edges, on synthetic input small enough to commit.

    PYTHONUTF8=1 <the application's python> tools/parity/edges.py

The recorded clips hold no word without a citation form, no phrase that fails to align and no
silent recording. Here the application's own `pipeline.analyze` runs over made-up transcripts,
emissions and waves, and crates/app/tests/pipeline/fixtures/edges.json gets what goes in and what comes
out. Nothing in it comes from a real recording, and no model is loaded.

Audio is a list of [samples, first Hz, last Hz, amplitude]: sawtooths that glide, made of integers
so that every language makes the same ones. They glide because the prominence of a word is
relative to its phrase: over a flat tone it would be the last bits of the pitch analysis.
The emissions of a phrase are one label per frame ("-" is the blank).
"""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

import numpy as np
import soundfile as sf
import torch
from phonotrainer import phones_timit, pipeline, separation

from common import HERE, require_app

FIXTURE = HERE.parents[1] / "crates" / "app" / "tests" / "pipeline" / "fixtures" / "edges.json"
RATE = 16000
LABELS = (
    "aa ae ah ao aw ax ax-h axr ay b bcl ch d dcl dh dx eh el em en eng epi er ey f g "
    "gcl h# hh hv ih ix iy jh k kcl l m n ng nx ow oy p pau pcl q r s sh t tcl th uh "
    "uw ux v w y z zh |"
).split() + ["[UNK]", "[PAD]"]
# log-probabilities of the label a frame spells and of all the others
BEST, REST = -0.25, -12.0


def spoken(*words: str, lead: int = 7, gap: int = 1) -> str:
    """Frames that say `words` (TIMIT labels, two frames each) after `lead` of silence."""
    frames = ["h#"] * lead
    for word in words:
        for label in word.split():
            frames += [label] * 2
        frames += ["-"] * gap
    return " ".join(frames)


def padded(frames: str, count: int) -> str:
    """The same up to `count` frames, with silence at the end."""
    out = frames.split()
    assert len(out) <= count, (len(out), count)
    return " ".join(out + ["h#"] * (count - len(out)))


def segment(start: float, end: float, *words: tuple[str, float, float]) -> dict:
    return {"start": start, "end": end, "text": " ".join(w for w, _, _ in words),
            "words": [{"word": w, "start": a, "end": b, "probability": 1.0}
                      for w, a, b in words]}


VOICE = [16000, 110, 190, 6000]          # one second, rising
HIGH_VOICE = [16000, 290, 210, 9000]     # one second, falling
SILENCE = [8000, 100, 100, 0]

CASES = [
    {   # "9" and ".30" are nine thirty; "#" has nothing to pronounce
        "name": "numerals and a bare symbol",
        "audio": [VOICE, SILENCE],
        "segments": [segment(0.2, 1.0, ("at", 0.2, 0.35), ("9", 0.35, 0.55),
                             (".30", 0.55, 0.85), ("#", 0.85, 1.0))],
        "emissions": [padded(spoken("ae tcl t", "n ay n", "th er dcl d iy"), 55)],
    },
    {
        "name": "a phrase with nothing to pronounce",
        "audio": [VOICE, HIGH_VOICE],
        "segments": [segment(0.1, 0.6, ("#", 0.1, 0.3), ("--", 0.3, 0.6)),
                     segment(0.9, 1.6, ("no", 0.9, 1.2), ("way.", 1.2, 1.6))],
        "emissions": [padded(spoken("hh ah"), 37), padded(spoken("n ow", "w ey"), 50)],
    },
    {   # two phrases overlap and the second is far too short for its words
        "name": "a phrase that does not fit in its audio",
        "audio": [VOICE, HIGH_VOICE],
        "segments": [segment(0.3, 0.9, ("that", 0.3, 0.6), ("cat", 0.6, 0.9)),
                     segment(0.9, 0.94, ("unbelievable", 0.9, 0.92),
                             ("circumstances", 0.92, 0.94), ("#", 0.94, 0.94)),
                     segment(1.0, 1.5, ("got", 1.0, 1.2), ("it?", 1.2, 1.5))],
        "emissions": [padded(spoken("dh ae tcl", "kcl k ae tcl t"), 45),
                      "h# h# tcl tcl ax ax n n b b ax ax h# h# s s h#",
                      padded(spoken("gcl g aa dx", "ih tcl"), 40)],
    },
    {   # the /n/ of "scene" lies past the end of its phrase and stays with it; the one of
        # "now" goes to the third phrase, though the second heard it too
        "name": "neighbors that hear the same sound",
        "audio": [VOICE, HIGH_VOICE],
        "segments": [segment(0.3, 0.6, ("the", 0.3, 0.45), ("scene!", 0.45, 0.6)),
                     segment(0.8, 1.4, ("blowing", 0.8, 1.1), ("up", 1.1, 1.4)),
                     segment(1.42, 1.8, ("now", 1.42, 1.8))],
        "emissions": [padded(spoken("dh ax", "s iy n", lead=17, gap=0) + " - q -", 30),
                      padded(padded(spoken("n", "bcl b l ow ix ng", "ah pcl p", lead=0), 38)
                             + " n n", 45),
                      padded(spoken("n aw"), 34)],
    },
    {
        "name": "phrases at both ends of the recording",
        "audio": [VOICE],
        "segments": [segment(0.0, 0.4, ("Hey,", 0.0, 0.4)),
                     segment(0.6, 1.0, ("you!", 0.6, 1.0))],
        "emissions": [padded(spoken("hh ey", lead=1), 27), padded(spoken("y uw"), 27)],
    },
    {   # neither /h/ is there, but at the start of a phrase that is no dropped h; nor is the /t/
        # of "not", which this engine would have written had it been held
        "name": "sounds missing at the start and at the end",
        "audio": [VOICE, HIGH_VOICE],
        "segments": [segment(0.2, 1.4, ("He", 0.2, 0.4), ("told", 0.4, 0.8),
                             ("her", 0.8, 1.0), ("not.", 1.0, 1.4))],
        "emissions": [padded(spoken("iy", "tcl t ow l dcl d", "er", "n aa"), 75)],
    },
    {
        "name": "words over silence",
        "audio": [SILENCE, SILENCE],
        "segments": [segment(0.2, 0.8, ("Hello?", 0.2, 0.8))],
        "emissions": [padded("", 45)],
    },
    {
        "name": "nobody speaks",
        "audio": [VOICE],
        "segments": [],
        "emissions": [],
    },
    {
        "name": "shorter than the prosody can measure",
        "audio": [[1500, 160, 160, 6000]],
        "segments": [],
        "emissions": [],
        "fails": True,
    },
    {
        "name": "the dialogue apart",
        "audio": [VOICE],
        "dialogue": [HIGH_VOICE],
        "segments": [segment(0.2, 0.8, ("wanna", 0.2, 0.5), ("go.", 0.5, 0.8))],
        "emissions": [padded(spoken("w aa nx ax", "gcl g ow"), 45)],
    },
    {
        "name": "a separator that fails",
        "audio": [VOICE],
        "dialogue": "the weights are missing",
        "segments": [segment(0.2, 0.8, ("did", 0.2, 0.5), ("you?", 0.5, 0.8))],
        "emissions": [padded(spoken("dcl d ih dcl jh", "ax"), 45)],
    },
]


def wave(parts: list[list[int]]) -> np.ndarray:
    samples = []
    for count, first, last, amplitude in parts:
        phase = 0                           # of 65536
        for i in range(count):
            samples.append(2 * amplitude * phase // 65536 - amplitude)
            step = (first * count + (last - first) * i) * 65536 // (count * RATE)
            phase = (phase + step) % 65536
    return np.array(samples, dtype=np.int16)


def fake_engine(emissions: list[str]) -> phones_timit.TimitPhoneEngine:
    engine = object.__new__(phones_timit.TimitPhoneEngine)
    engine.torch = torch
    engine._init_vocab({label: i for i, label in enumerate(LABELS)})
    waiting = iter(emissions)

    def log_probs(_audio):
        frames = ["[PAD]" if label == "-" else label for label in next(waiting).split()]
        out = torch.full((len(frames), len(LABELS)), REST)
        for i, label in enumerate(frames):
            out[i, engine.label_to_id[label]] = BEST
        return out

    engine.log_probs = log_probs
    return engine


def run(case: dict) -> dict | None:
    """The document of a case, or None when the application refuses the recording."""
    samples = wave(case["audio"])
    transcript = {"language": "en", "language_probability": 1.0,
                  "duration": round(len(samples) / RATE, 3), "segments": case["segments"]}
    dialogue = case.get("dialogue")

    def extract(_media, out):
        sf.write(str(out), samples, RATE, subtype="PCM_16")
        return Path(out)

    def separate(_media, out):
        if isinstance(dialogue, str):
            raise separation.SeparationUnavailable(dialogue)
        sf.write(str(out), wave(dialogue), RATE, subtype="PCM_16")
        return {"seconds": 0.0}

    pipeline.extract_audio = extract
    pipeline.transcribe = lambda *_args, **_kwargs: transcript
    pipeline.build_engine = lambda *_args, **_kwargs: fake_engine(case["emissions"])
    separation.separate_file = separate
    with tempfile.TemporaryDirectory() as out:
        try:
            pipeline.analyze("clip.wav", out, separate_dialogue=dialogue is not None)
        except Exception as error:                 # noqa: BLE001: the refusal is the result
            # without a single word, it is report.html that fails, once the document is saved
            print(f"{case['name']}: {type(error).__name__}: {error}")
        document = Path(out) / "analysis.json"
        return json.loads(document.read_text(encoding="utf-8")) if document.exists() else None


def main() -> None:
    require_app()
    cases = []
    for case in CASES:
        document = run(case)
        assert (document is None) == bool(case.get("fails")), case["name"]
        words = [w for s in (document or {}).get("segments", []) for w in s["words"]]
        print(case["name"], [(w["word"], w["canonical_ipa"], w["realized_ipa"],
                              w["alignment_fallback"], w["phenomena"]) for w in words])
        cases.append({"name": case["name"], "audio": case["audio"],
                      "dialogue": case.get("dialogue"), "segments": case["segments"],
                      "emissions": case["emissions"], "document": document})
    fixture = {"labels": LABELS, "best": BEST, "rest": REST, "cases": cases}
    text = json.dumps(fixture, ensure_ascii=False, separators=(",", ":"))
    # one case per line, so that a change shows where it is
    text = text.replace('{"name":', '\n{"name":')
    FIXTURE.write_text(text + "\n", encoding="utf-8", newline="\n")
    print(FIXTURE, FIXTURE.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
