# SPDX-License-Identifier: GPL-3.0-or-later
"""What separation_reference.py makes of the test clips, for the tests of crates/onnx.

    python separation_cases.py separation.onnx clips/ out/ [clip.wav ...]

Writes out/<clip>/decode_44k.npy, float32 [2, n], and out/<clip>/speech_44k.npy,
float32 [n], as the parity kit lays them out. Without names, it takes the clips that
between them cover what can go wrong: more than one chunk, less than one segment,
mono files at several rates, and music. Five seconds of silence are always added.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import numpy as np

from separation_reference import SAMPLE_RATE, load_network, separate

CLIPS = (
    "joined_speakers.wav",          # 68 s, mono at 16 kHz: two chunks
    "music_mix.wav",                # stereo at 44.1 kHz
    "ls_2035-147960-0006.wav",      # shorter than a segment, mono at 16 kHz
    "es_numerals.wav",              # mono at 22.05 kHz
)


def decode(path: Path) -> np.ndarray:
    """Stereo [2, n] at 44.1 kHz, as the application asks ffmpeg for it."""
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-vn", "-ac", "2",
         "-ar", str(SAMPLE_RATE), "-f", "f32le", "pipe:1"],
        check=True, stdout=subprocess.PIPE).stdout
    return np.frombuffer(raw, dtype="<f4").reshape(-1, 2).T


def main() -> None:
    if len(sys.argv) < 4:
        raise SystemExit(__doc__)
    network = load_network(sys.argv[1])
    clips, out = Path(sys.argv[2]), Path(sys.argv[3])
    mixes = {Path(name).stem: decode(clips / name) for name in sys.argv[4:] or CLIPS}
    mixes["silence"] = np.zeros((2, 5 * SAMPLE_RATE), dtype=np.float32)
    for name, mix in mixes.items():
        folder = out / name
        folder.mkdir(parents=True, exist_ok=True)
        np.save(folder / "decode_44k.npy", np.ascontiguousarray(mix))
        speech = separate(network, mix)
        np.save(folder / "speech_44k.npy", speech.astype("<f4"))
        print(f"{name}: {mix.shape[-1] / SAMPLE_RATE:.1f} s, peak {np.abs(speech).max():.2e}")


if __name__ == "__main__":
    main()
