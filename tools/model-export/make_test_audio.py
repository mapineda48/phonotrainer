# SPDX-License-Identifier: GPL-3.0-or-later
"""Synthesize the inputs of the parity checks: speech from eSpeak NG, a synthetic bed.

phones_<seconds>.npy      float32 [samples], mono 16 kHz speech
separation_<seconds>.npy  float32 [2, samples], stereo 44.1 kHz speech over music
"""

from __future__ import annotations

import os
import subprocess
import tempfile
from pathlib import Path

import numpy as np

from common import WORK

ESPEAK = os.environ.get("ESPEAK_NG", r"C:\Program Files\eSpeak NG\espeak-ng.exe")
PHONES_SR = 16000
SEPARATION_SR = 44100
# 0.3 s is a one-word segment; 25 s is about the longest Whisper segment.
PHONES_SECONDS = (0.3, 1.0, 2.7, 6.1, 13.0, 25.0)
# 3 s is shorter than the network's segment, 70 s needs two of the app's 60 s chunks.
SEPARATION_SECONDS = (3.0, 20.0, 70.0)
SEED = 20261224

SPEAKERS = (("en-us", 165, 50), ("en-gb", 185, 35), ("en-us+f3", 150, 60))
TEXT = (
    "What are you going to do about it? I should have told you a lot sooner.",
    "She got out of the water and put the button back on the counter.",
    "It is not that I can't, it is that I don't want to, not at all.",
    "They were waiting at the station until about eight thirty last night.",
    "Could you hand me that bottle? Thanks, just leave it on the table.",
    "The doctor said there was nothing to worry about, but he looked at us twice.",
    "We used to live around the corner, right next to the old theater.",
)


def speech(seconds: float, sample_rate: int, first: int = 0) -> np.ndarray:
    """`seconds` of consecutive sentences by alternating voices, mono float32."""
    wanted = int(seconds * sample_rate)
    parts, have, k = [], 0, first
    with tempfile.TemporaryDirectory() as tmp:
        while have < wanted:
            voice, speed, pitch = SPEAKERS[k % len(SPEAKERS)]
            wav = Path(tmp) / f"{k}.wav"
            subprocess.run([ESPEAK, "-v", voice, "-s", str(speed), "-p", str(pitch),
                            "-w", str(wav), TEXT[k % len(TEXT)]], check=True)
            pcm = subprocess.run(
                ["ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin", "-i", str(wav),
                 "-ac", "1", "-ar", str(sample_rate), "-f", "f32le", "-"],
                check=True, capture_output=True).stdout
            parts.append(np.frombuffer(pcm, dtype=np.float32))
            have += len(parts[-1])
            k += 1
    return np.concatenate(parts)[:wanted]


def music(seconds: float, rng: np.random.Generator) -> np.ndarray:
    """A chord progression with a noise-burst beat, stereo float32."""
    n = int(seconds * SEPARATION_SR)
    t = np.arange(n) / SEPARATION_SR
    out = np.zeros((2, n))
    chords = ((220.0, 277.2, 329.6), (196.0, 246.9, 293.7), (174.6, 220.0, 261.6))
    for bar in range(int(np.ceil(seconds / 2.0))):
        span = (t >= 2.0 * bar) & (t < 2.0 * (bar + 1))
        envelope = np.exp(-1.5 * (t[span] - 2.0 * bar))
        for k, f0 in enumerate(chords[bar % len(chords)]):
            pan = (k + 1) / (len(chords[0]) + 1)
            for harmonic in range(1, 6):
                phase = rng.uniform(0, 2 * np.pi)
                tone = np.sin(2 * np.pi * f0 * harmonic * t[span] + phase) / harmonic
                out[:, span] += envelope * tone * np.array([[1 - pan], [pan]])
    beat = np.exp(-30.0 * (t % 0.5))
    out += 0.4 * beat * rng.standard_normal((2, n))
    return (out / np.abs(out).max()).astype(np.float32)


def main() -> None:
    WORK.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(SEED)
    for k, seconds in enumerate(PHONES_SECONDS):
        np.save(WORK / f"phones_{seconds:g}.npy", speech(seconds, PHONES_SR, first=k))
    for seconds in SEPARATION_SECONDS:
        voice = speech(seconds, SEPARATION_SR)
        mix = np.stack([0.6 * voice, 0.5 * voice]) + 0.25 * music(seconds, rng)
        np.save(WORK / f"separation_{seconds:g}.npy", mix.astype(np.float32))
    print(f"wrote the test audio to {WORK}")


if __name__ == "__main__":
    main()
