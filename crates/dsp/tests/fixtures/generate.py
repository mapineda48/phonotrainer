"""Writes reference.json: Praat's pitch and intensity, and the prosody and comparison of the
previous application, on synthetic signals that tests/reference.rs builds again by itself.

Run from a checkout of the legacy-python branch, with its virtual environment:
    PYTHONUTF8=1 python <path to this file>
"""
import json
import sys
import tempfile
from pathlib import Path

import numpy as np
import parselmouth
import soundfile as sf

sys.path.insert(0, str(Path.cwd()))
from phonotrainer import learner_audio, prosody  # noqa: E402

RATE = 16000

# Each part of a signal: [first Hz, last Hz, seconds, level of the voice, level of the noise].
SIGNALS = {
    "rising": [[0, 0, 0.3, 0, 0.002], [110, 190, 0.8, 0.5, 0.002], [0, 0, 0.2, 0, 0.002]],
    "falling": [[0, 0, 0.1, 0, 0.002], [260, 230, 0.4, 0.6, 0.002], [0, 0, 0.3, 0, 0.002],
                [250, 150, 0.7, 0.4, 0.004], [0, 0, 0.2, 0, 0.001]],
    "two_voices": [[95, 110, 0.5, 0.4, 0.001], [430, 480, 0.9, 0.3, 0.05]],
    # Where the path finder has to decide: voices about as weak as the noise, a voice that fades
    # through the silence threshold, and a whistle with more peaks than places for candidates.
    "rough": [[120, 125, 0.4, 0.3, 0.24], [120, 118, 0.3, 0.15, 0.13], [210, 190, 0.4, 0.2, 0.17],
              [0, 0, 0.05, 0, 0.1], [180, 85, 0.5, 0.25, 0.2], [300, 310, 0.04, 0.4, 0.1],
              [150, 155, 0.3, 0.2, 0.16]],
    "hoarse": [[120, 125, 0.4, 0.3, 0.3], [120, 118, 0.3, 0.15, 0.25], [210, 190, 0.4, 0.2, 0.28],
               [0, 0, 0.05, 0, 0.1], [180, 85, 0.5, 0.25, 0.27], [300, 310, 0.04, 0.4, 0.1],
               [150, 155, 0.3, 0.2, 0.24]],
    "fading": [[150, 152, 0.3, 0.6, 0.001], [152, 150, 0.15, 0.04, 0.012],
               [150, 148, 0.15, 0.028, 0.011], [148, 147, 0.15, 0.02, 0.01],
               [147, 146, 0.15, 0.014, 0.008], [146, 150, 0.2, 0.5, 0.001]],
    "whistle": [[2900, 3150, 0.3, 0.4, 0.05], [1450, 1300, 0.3, 0.4, 0.15]],
    "noise": [[0, 0, 0.4, 0, 0.2]],
    "silence": [[0, 0, 0.2, 0, 0]],
}
TURNS = {"two_voices": [[0.0, 0.5], [0.5, 1.4]]}
WORDS = [["I", 0.12, 0.3, 1], ["did.", 0.32, 0.5, 3], ["Why", 0.8, 1.0, 2], ["not", 1.0, 1.2, 3],
         ["him?", 1.2, 1.5, 3]]


def build(parts):
    """16-bit samples, so that the last bit of a sine does not matter."""
    samples, state = [], 48
    for first, last, seconds, voice, noise in parts:
        for i in range(round(seconds * RATE)):
            t = i / RATE
            phase = 2 * np.pi * (first * t + (last - first) * t * t / (2 * seconds))
            state = (state * 1664525 + 1013904223) % 2**32
            value = voice * (0.6 * np.sin(phase) + 0.3 * np.sin(2 * phase) + 0.1 * np.sin(3 * phase))
            value += noise * ((state >> 16) / 32768 - 1)
            samples.append(int(np.floor(value * 32767 + 0.5)))
    return np.array(samples, dtype=np.int16)


def pitch(sound, floor, ceiling):
    frames = sound.to_pitch(time_step=0.01, pitch_floor=floor, pitch_ceiling=ceiling)
    return {"floor": floor, "ceiling": ceiling, "first": frames.xs()[0],
            "f0": [round(float(v), 7) or None for v in frames.selected_array["frequency"]]}


def main():
    signals, takes = {}, {}
    with tempfile.TemporaryDirectory() as folder:
        for name, parts in SIGNALS.items():
            samples = build(parts)
            path = Path(folder) / f"{name}.wav"
            sf.write(str(path), samples, RATE, subtype="PCM_16")
            sound = parselmouth.Sound(str(path))
            intensity = sound.to_intensity(time_step=0.01, minimum_pitch=65.0)
            signals[name] = {
                "parts": parts,
                "samples": len(samples),
                "checksum": int(sum(int(v) * (i % 251 + 1) for i, v in enumerate(samples))),
                "pitch": [pitch(sound, *r) for r in ((50, 800), (75, 300))],
                "intensity": {"first": intensity.xs()[0],
                              "db": [round(float(v), 7) for v in intensity.values[0]]},
            }
            if name in TURNS:
                extractor = prosody.ProsodyExtractor(path, spans=TURNS[name])
                signals[name]["turns"] = [
                    {"span": span, "stats": extractor.segment_stats(*span)} for span in TURNS[name]]
            if name == "falling":
                extractor = prosody.ProsodyExtractor(path)
                words = [{"word": w, "start": s, "end": e, "canonical": [""] * n}
                         for w, s, e, n in WORDS]
                signals[name]["words"] = {
                    "words": WORDS, "units": extractor.intonation_units(words, seg_end=1.6),
                    "prominence": extractor.word_prominence(words)}
            if name in ("rising", "falling"):
                extractor = prosody.ProsodyExtractor(path)
                takes[name] = learner_audio.measure(extractor, 0.0, extractor.snd.xmax)
                signals[name]["contour"] = takes[name]
    comparison = learner_audio.compare(takes["falling"], takes["rising"])
    out = Path(__file__).with_name("reference.json")
    text = json.dumps({"signals": signals, "comparison": comparison}, ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False)
    out.write_text(text + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
