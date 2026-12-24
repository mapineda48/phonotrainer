# SPDX-License-Identifier: GPL-3.0-or-later
"""Praat's pitch and intensity (through parselmouth) with the arguments prosody.py uses,
over synthetic signals and over the clips."""

from __future__ import annotations

import numpy as np

from common import (SEED, clips_dir, fresh_dir, out_dir, read_json, require_app, write_json,
                    write_npy)

SR = 16000
# The application's first pass, then ranges of the kind its second pass derives per turn.
RANGES = ((50.0, 800.0), (75.0, 600.0), (65.0, 400.0), (50.0, 165.3), (112.35, 287.9),
          (217.4, 512.75), (337.5, 800.0))
CLIP_RANGES = ((50.0, 800.0), (81.7, 243.1), (150.25, 420.6))


def _t(seconds: float, sr: int = SR) -> np.ndarray:
    return np.arange(int(round(seconds * sr))) / sr


def sine(f0: float, seconds: float, amplitude: float = 0.5, sr: int = SR) -> np.ndarray:
    return amplitude * np.sin(2 * np.pi * f0 * _t(seconds, sr))


def voice(f_start: float, f_end: float, seconds: float, harmonics: int = 12,
          amplitude: float = 0.3, sr: int = SR) -> np.ndarray:
    """A harmonic glide with a 1/h spectrum, below 3.8 kHz."""
    f = np.linspace(f_start, f_end, int(round(seconds * sr)))
    phase = 2 * np.pi * np.cumsum(f) / sr
    out = np.zeros(len(f))
    for h in range(1, harmonics + 1):
        out += np.where(f * h < 3800, np.sin(h * phase) / h, 0.0)
    return amplitude * out


def signals() -> list[tuple[str, int, float, np.ndarray]]:
    """(name, sample rate, start time, samples)."""
    rng = np.random.default_rng([SEED, 20])
    noise = rng.standard_normal
    hush = np.zeros(int(0.3 * SR))

    def at_16k(name: str, x: np.ndarray, start: float = 0.0):
        return name, SR, start, x

    octave = voice(210, 190, 1.0)
    t = _t(1.0)
    # even harmonics much stronger than the odd ones: the octave above competes
    strong_even = 0.05 * np.sin(2 * np.pi * 200 * t) + 0.4 * np.sin(2 * np.pi * 400 * t) \
        + 0.04 * np.sin(2 * np.pi * 600 * t) + 0.2 * np.sin(2 * np.pi * 800 * t)
    # every second pulse weaker: the octave below competes
    pulses = np.zeros(SR)
    for k, i in enumerate(range(0, SR, SR // 200)):
        pulses[i] = 1.0 if k % 2 else 0.8
    decay = np.exp(-np.arange(200) / 25.0) * np.cos(2 * np.pi * 700 * np.arange(200) / SR)
    subharmonic = 0.5 * np.convolve(pulses, decay)[:SR]
    tremolo = voice(150, 150, 1.0) * (0.55 + 0.45 * np.sin(2 * np.pi * 5 * t))
    chirp_f = 80 * (700 / 80) ** t
    chirp = 0.4 * np.sin(2 * np.pi * np.cumsum(chirp_f) / SR)
    return [
        at_16k("sine_100", sine(100, 1.0)),
        at_16k("sine_220", sine(220, 1.0)),
        at_16k("sine_440", sine(440, 1.0)),
        at_16k("sine_797", sine(797, 0.5)),
        at_16k("voice_120_flat", voice(120, 120, 1.0)),
        at_16k("voice_110_190", voice(110, 190, 1.2)),
        at_16k("voice_600_450", voice(600, 450, 0.8)),
        at_16k("chirp_80_700", chirp),
        at_16k("vibrato", 0.4 * np.sin(2 * np.pi * 200 * t + 3 * np.sin(2 * np.pi * 6 * t))),
        at_16k("strong_even_harmonics", strong_even),
        at_16k("alternating_pulses", subharmonic),
        at_16k("missing_fundamental", 0.2 * sum(np.sin(2 * np.pi * 150 * h * t)
                                               for h in (3, 4, 5, 6))),
        at_16k("tremolo", tremolo),
        at_16k("silence", np.zeros(SR // 2)),
        at_16k("constant_offset", np.full(SR // 2, 0.25)),
        at_16k("noise", 0.1 * noise(SR)),
        at_16k("voice_in_noise", octave + 0.15 * noise(SR)),
        at_16k("voice_with_offset", octave + 0.2),
        at_16k("quiet_voice", 1e-4 * octave),
        at_16k("clipped_voice", np.clip(3 * octave, -1, 1)),
        at_16k("quiet_after_loud", np.concatenate([octave, 0.02 * octave])),
        at_16k("voices_and_pauses", np.concatenate(
            [hush, voice(130, 100, 0.4), hush, voice(260, 330, 0.25), hush, 0.05 * noise(2400),
             voice(120, 180, 0.5), hush])),
        at_16k("two_voices", np.concatenate([voice(105, 110, 0.6), voice(430, 470, 0.6)])),
        at_16k("voice_16bit", np.rint(octave * 32767).clip(-32768, 32767) / 32768),
        # around the length of the analysis windows (3 periods of the floor for pitch,
        # 6.4 / 65 Hz for intensity)
        *(at_16k(f"short_{ms}ms", voice(200, 200, ms / 1000))
          for ms in (5, 15, 40, 59, 60, 61, 75, 98, 99, 120)),
        at_16k("odd_length", voice(180, 175, 1.0)[:15987]),
        at_16k("later_start", voice(140, 160, 0.7), 12.345),
        ("voice_44k", 44100, 0.0, voice(170, 140, 0.6, sr=44100)),
        ("voice_48k", 48000, 0.0, voice(100, 130, 0.5, sr=48000)),
    ]


def _pitch(sound, floor: float, ceiling: float, folder, stem: str, candidates: bool) -> dict:
    row = {"floor": floor, "ceiling": ceiling, "time_step": 0.01}
    try:
        pitch = sound.to_pitch(time_step=0.01, pitch_floor=floor, pitch_ceiling=ceiling)
    except Exception as exc:
        return {**row, "raises": type(exc).__name__, "message": str(exc)}
    base = f"{stem}_{floor:g}_{ceiling:g}"
    write_npy(folder / f"{base}_times.npy", pitch.xs(), "<f8")
    write_npy(folder / f"{base}_frequency.npy", pitch.selected_array["frequency"], "<f8")
    write_npy(folder / f"{base}_strength.npy", pitch.selected_array["strength"], "<f8")
    row.update(files=base, frames=pitch.nx, x1=pitch.x1, dx=pitch.dx,
               max_candidates=pitch.max_n_candidates)
    if candidates:
        table = pitch.to_array()             # [candidate, frame], NaN where there is none
        write_npy(folder / f"{base}_candidates.npy",
                  np.stack([table["frequency"], table["strength"]], axis=-1), "<f8")
        write_npy(folder / f"{base}_frame_intensity.npy",
                  [pitch.get_frame(k + 1).intensity for k in range(pitch.nx)], "<f8")
    return row


def _intensity(sound, folder, stem: str) -> dict:
    row = {"minimum_pitch": 65.0, "time_step": 0.01}
    try:
        intensity = sound.to_intensity(time_step=0.01, minimum_pitch=65.0)
    except Exception as exc:
        return {**row, "raises": type(exc).__name__, "message": str(exc)}
    write_npy(folder / f"{stem}_intensity_times.npy", intensity.xs(), "<f8")
    write_npy(folder / f"{stem}_intensity_db.npy", intensity.values[0], "<f8")
    return {**row, "files": stem, "frames": intensity.nx, "x1": intensity.x1, "dx": intensity.dx}


def _sound_info(sound) -> dict:
    return {"sample_rate": sound.sampling_frequency, "samples": sound.nx, "xmin": sound.xmin,
            "xmax": sound.xmax, "x1": sound.x1}


def synthetic() -> None:
    import parselmouth

    folder = fresh_dir(out_dir() / "praat" / "synthetic")
    rows = []
    for name, sr, start, samples in signals():
        write_npy(folder / f"{name}_samples.npy", samples, "<f8")
        sound = parselmouth.Sound(np.ascontiguousarray(samples, dtype=np.float64),
                                  sampling_frequency=sr, start_time=start)
        rows.append({"name": name, **_sound_info(sound),
                     "pitch": [_pitch(sound, floor, ceiling, folder, name, True)
                               for floor, ceiling in RANGES],
                     "intensity": _intensity(sound, folder, name)})
    write_json(out_dir() / "praat" / "synthetic.json", rows)


def parts() -> None:
    """extract_part() with preserved times, then pitch: what the second pass does."""
    import parselmouth

    folder = fresh_dir(out_dir() / "praat" / "parts")
    path = clips_dir() / "joined_speakers.wav"
    sound = parselmouth.Sound(str(path))
    rows = []
    for k, (t0, t1) in enumerate(((0.0, 1.0), (0.26, 2.3), (1.23456, 4.56789), (5.0, 5.07),
                                  (10.00003, 12.5), (66.0, 68.1), (60.0, sound.xmax))):
        part = sound.extract_part(from_time=max(sound.xmin, t0), to_time=min(sound.xmax, t1),
                                  preserve_times=True)
        write_npy(folder / f"part_{k}_samples.npy", part.values[0], "<f8")
        rows.append({"clip": path.name, "from_time": t0, "to_time": min(sound.xmax, t1),
                     **_sound_info(part),
                     "pitch": [_pitch(part, floor, ceiling, folder, f"part_{k}", False)
                               for floor, ceiling in CLIP_RANGES]})
    write_json(out_dir() / "praat" / "parts.json", rows)


def on_clips() -> None:
    """The source clips as they are: own sample rate, own channels.

    In stereo Praat averages the channels' energy, not their samples, so music_mix does
    not match an analysis of its downmix. The application only analyzes mono files.
    """
    import parselmouth

    folder = fresh_dir(out_dir() / "praat" / "clips")
    rows = []
    for name in read_json(clips_dir() / "index.json"):
        sound = parselmouth.Sound(str(clips_dir() / f"{name}.wav"))
        channels = sound.n_channels
        rows.append({"clip": f"{name}.wav", "channels": channels, **_sound_info(sound),
                     "pitch": [_pitch(sound, floor, ceiling, folder, name, False)
                               for floor, ceiling in CLIP_RANGES],
                     "intensity": _intensity(sound, folder, name)})
    write_json(out_dir() / "praat" / "clips.json", rows)


def main() -> None:
    require_app()
    fresh_dir(out_dir() / "praat")
    synthetic()
    parts()
    on_clips()


if __name__ == "__main__":
    main()
