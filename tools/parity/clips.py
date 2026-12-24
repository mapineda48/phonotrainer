# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the source clips in .local/clips (audio is never committed)."""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import urllib.request
from pathlib import Path

import numpy as np

from common import SEED, HERE, clips_dir, fresh_dir, read_json, sha256, write_json

HF_REVISION = "5be91486e11a2d616f4ec5db8d3fd248585ac07a"
DOWNLOADS = {
    # 73 utterances, all of them by speaker 1272
    "librispeech_asr_dummy/validation-00000-of-00001.parquet": (
        "https://huggingface.co/datasets/hf-internal-testing/librispeech_asr_dummy/resolve/"
        f"{HF_REVISION}/clean/validation-00000-of-00001.parquet",
        "4e69a06fa5edc90921e5e7e39a7084881f8b3ed9c805c574f4f39c6fde27c603"),
    # the other speakers: same corpus, same license
    "mini_librispeech/dev-clean-2.tar.gz": (
        "https://www.openslr.org/resources/31/dev-clean-2.tar.gz",
        "176ec501490eced2d6c1f89f4f0ddc7dfe799e649e5322f8ba49fe3ff50c8012"),
}
READER_PACKAGES = ("pyarrow==27.0.0", "soundfile==0.14.0", "numpy==2.5.4")

# One clip per utterance: 7 speakers, 1.9 to 29.4 s.
SINGLE = (
    "1272-141231-0016", "1272-135031-0018", "1272-135031-0020", "1272-128104-0004",
    "1462-170142-0008", "1988-147956-0006", "2035-147960-0006", "5694-64038-0005",
    "7976-110523-0002", "8297-275156-0002",
)
# The joined file: (utterance, pause after it in seconds).
JOINED = (
    ("1462-170142-0008", 0.3), ("1272-135031-0018", 0.5), ("2412-153948-0003", 0.8),
    ("3752-4944-0008", 0.2), ("8297-275156-0002", 1.2), ("2035-147960-0006", 0.6),
    ("7976-110523-0002", 0.4), ("5694-64038-0005", 2.5), ("1988-147956-0006", 0.7),
    ("6295-244435-0005", 1.0), ("7850-281318-0003", 1.5), ("1272-135031-0020", 0.0),
)
# The speech under the synthetic music.
MIXED = ("8297-275156-0002", "2035-147960-0006", "5694-64038-0005", "1462-170142-0008",
         "1272-135031-0018")
MIX_RATE = 44100
MIX_SNR_DB = 6.0          # speech over music + noise, both measured over the whole clip

# espeak-ng: (clip, voice, words per minute, text). Only voices whose output is the same
# on every run: +f2, +f3 and +f5 mix in unseeded breath noise.
SYNTHESIZED = (
    ("es_contractions", "en-us", 165,
     "I wanna go home now. We're gonna be late. I gotta get out of here. "
     "You hafta try it again. I dunno what he wants. Do you want to eat? "
     "I'm going to call him later. Give me a minute. Let me see it. What are you doing?"),
    ("es_flap_deletion", "en-us+f1", 160,
     "The water in the city is better. Put it on the table a little later. "
     "The next day the old man just left. I don't know what happened last night. "
     "Twenty people met at the center in the winter. The button on that cotton coat is certain."),
    ("es_assimilation", "en-us+m3", 160,
     "Did you eat yet? I miss you. Would you help me? What did you say? "
     "Ten bucks is a good price. That boy could be in Canada. "
     "It was a good game, and I bet you want your money back. Don't you know?"),
    ("es_linking_h", "en-us+f4", 160,
     "Pick it up and turn it off. Tell him I saw her. Is he in his office? "
     "Go on, he is all alone. It is far away over our heads. Give them an apple. "
     "She must have told her that he has it. A cup of tea, a lot of it."),
    ("es_numerals", "en-us", 150,
     "The train leaves at nine thirty. It costs $5. There were 5,000 people there. "
     "She is twenty-one today. He was born in 1999. Call nine one one. "
     "About 50% of them agreed. It was the 3rd of May. The code is 9.30, not 7.45."),
)


def _download(raw: Path) -> None:
    for name, (url, digest) in DOWNLOADS.items():
        path = raw / name
        if not path.is_file():
            path = fresh_dir(path.parent) / path.name
            print(f"downloading {url}")
            with urllib.request.urlopen(url) as src, path.open("wb") as dst:
                while chunk := src.read(1 << 20):
                    dst.write(chunk)
        if sha256(path) != digest:
            raise SystemExit(f"{path} does not have the expected SHA-256: delete it and retry")


def _extract(raw: Path) -> tuple[Path, dict]:
    wanted = sorted({*SINGLE, *MIXED, *(utt for utt, _ in JOINED)})
    out = fresh_dir(raw / "utterances")
    packages = [arg for package in READER_PACKAGES for arg in ("--with", package)]
    names = list(DOWNLOADS)
    env = {k: v for k, v in os.environ.items() if k != "VIRTUAL_ENV"}
    subprocess.run(["uv", "run", "--no-project", "--python", "3.12", *packages,
                    "python", "-I", "-X", "utf8", str(HERE / "read_corpora.py"),
                    str(raw / names[0]), str(raw / names[1]), str(out), *wanted],
                   check=True, cwd=out, env=env)
    return out, read_json(out / "index.json")


def _joined(source: Path) -> tuple[np.ndarray, list[dict]]:
    """The utterances of JOINED with pauses of room noise (about -66 dBFS)."""
    import soundfile as sf

    rng = np.random.default_rng([SEED, 1])
    parts, marks, at = [], [], 0
    for utt, pause in JOINED:
        samples, _ = sf.read(str(source / f"{utt}.wav"), dtype="int16")
        marks.append({"utterance": utt, "start": at / 16000,
                      "end": (at + len(samples)) / 16000})
        hush = np.rint(rng.normal(0.0, 16.0, int(pause * 16000))).astype(np.int16)
        parts += [samples, hush]
        at += len(samples) + len(hush)
    return np.concatenate(parts), marks


def _music(n: int, rng: np.random.Generator) -> np.ndarray:
    """A chord pad, a bass line, a noise snare and hiss: stereo [n, 2]."""
    t = np.arange(n) / MIX_RATE
    out = np.zeros((n, 2))
    beat = 60.0 / 96.0
    chords = ((220.0, 261.63, 329.63), (174.61, 220.0, 261.63),
              (130.81, 164.81, 196.0), (196.0, 246.94, 293.66))
    bar = 4 * beat
    for k in range(int(np.ceil(t[-1] / bar))):
        inside = (t >= k * bar) & (t < (k + 1) * bar)
        u = t[inside] - k * bar
        envelope = np.minimum(u / 0.05, 1.0) * np.minimum((bar - u) / 0.15, 1.0)
        chord = chords[k % len(chords)]
        for j, f0 in enumerate(chord):
            tone = sum(np.sin(2 * np.pi * f0 * h * u + rng.uniform(0, 2 * np.pi)) / h ** 1.3
                       for h in range(1, 9))
            pan = (j + 0.5) / len(chord)
            out[inside, 0] += 0.5 * envelope * tone * np.cos(pan * np.pi / 2)
            out[inside, 1] += 0.5 * envelope * tone * np.sin(pan * np.pi / 2)
        bass = np.sin(2 * np.pi * chord[0] / 2 * u) * np.exp(-1.5 * (u % beat))
        out[inside] += 0.9 * bass[:, None]
    for k in range(int(t[-1] / beat)):
        i0 = int((k + 0.5) * beat * MIX_RATE)
        length = min(int(0.12 * MIX_RATE), n - i0)
        if length <= 0:
            break
        burst = rng.normal(0.0, 1.0, (length, 2)) * np.exp(-np.arange(length) / 900.0)[:, None]
        out[i0:i0 + length] += (1.2 if k % 2 else 0.4) * burst
    return out + rng.normal(0.0, 0.05, (n, 2))


def _mixed(source: Path) -> tuple[np.ndarray, list[dict]]:
    import soundfile as sf
    import torch
    import torchaudio

    rng = np.random.default_rng([SEED, 2])
    gap = np.zeros(int(1.3 * 16000), dtype=np.float32)
    parts, marks, at = [gap], [], len(gap)
    for utt in MIXED:
        samples, _ = sf.read(str(source / f"{utt}.wav"), dtype="float32")
        samples = samples * (0.1 / np.sqrt(np.mean(samples ** 2)))
        marks.append({"utterance": utt, "start": at / 16000, "end": (at + len(samples)) / 16000})
        parts += [samples, gap]
        at += len(samples) + len(gap)
    speech = torchaudio.functional.resample(torch.from_numpy(np.concatenate(parts)),
                                            16000, MIX_RATE).numpy().astype(np.float64)
    music = _music(len(speech), rng)
    level = np.sqrt(np.mean(speech ** 2) / np.mean(music ** 2)) * 10 ** (-MIX_SNR_DB / 20)
    # the speech slightly off center, as in a real stereo mix
    mix = np.stack([speech * 1.0, speech * 0.92], axis=1) + music * level
    return mix * (0.89 / np.max(np.abs(mix))), marks


def espeak() -> Path:
    base = Path(os.environ.get("ProgramFiles", r"C:\Program Files"))
    for candidate in (base / "eSpeak NG" / "espeak-ng.exe", Path("/usr/bin/espeak-ng")):
        if candidate.is_file():
            return candidate
    raise SystemExit("espeak-ng is not installed")


def build() -> None:
    import soundfile as sf

    root = clips_dir()
    raw = root / "_raw"
    raw.mkdir(parents=True, exist_ok=True)
    _download(raw)
    source, index = _extract(raw)
    work = fresh_dir(raw / "build")
    listing = {}

    def add(name: str, kind: str, **info) -> None:
        path = work / f"{name}.wav"
        meta = sf.info(str(path))
        listing[name] = {
            "file": path.name, "kind": kind, "seconds": meta.frames / meta.samplerate,
            "sample_rate": meta.samplerate, "channels": meta.channels,
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(), **info}

    for utt in SINGLE:
        name = f"ls_{utt}"
        (work / f"{name}.wav").write_bytes((source / f"{utt}.wav").read_bytes())
        add(name, "librispeech", utterances=[{"utterance": utt, **index[utt]}])

    samples, marks = _joined(source)
    sf.write(str(work / "joined_speakers.wav"), samples, 16000, subtype="PCM_16")
    add("joined_speakers", "librispeech joined",
        utterances=[{**mark, **index[mark["utterance"]]} for mark in marks])

    mix, marks = _mixed(source)
    sf.write(str(work / "music_mix.wav"), mix, MIX_RATE, subtype="PCM_16")
    add("music_mix", "librispeech with synthetic music",
        utterances=[{**mark, **index[mark["utterance"]]} for mark in marks])

    for name, voice, speed, text in SYNTHESIZED:
        subprocess.run([str(espeak()), "-v", voice, "-s", str(speed),
                        "-w", str(work / f"{name}.wav"), text], check=True)
        add(name, "espeak-ng", voice=voice, words_per_minute=speed, text=text)

    # replace only what changed: another tool may be reading the clips
    write_json(work / "index.json", listing)
    for path in work.iterdir():
        target = root / path.name
        if not target.is_file() or sha256(target) != sha256(path):
            path.replace(target)
    for old in root.glob("*.wav"):
        if old.stem not in listing:
            old.unlink()
    shutil.rmtree(work)
    print(f"{len(listing)} clips in {root}")


if __name__ == "__main__":
    build()
