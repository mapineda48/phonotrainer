# SPDX-License-Identifier: GPL-3.0-or-later
"""Reference dialogue separation: numpy + onnxruntime only, no PyTorch.

This is the implementation the Rust port follows. It reproduces what the Python
application does (phonotrainer/separation.py over demucs' apply_model and the
STFT/iSTFT of its HTDemucs class) around the exported separation.onnx:

    separate(mix)                 whole track: statistics, 60 s chunks, 1 s crossfades
      └ separate_chunk(chunk)     one ≤60 s chunk: 7.8 s segments, triangular overlap-add
          └ separate_segment(x)   one 7.8 s segment: STFT → network → iSTFT + time branch

Arrays are float32 unless noted; audio is [2, samples] at 44.1 kHz.
"""

from __future__ import annotations

import sys

import numpy as np

SAMPLE_RATE = 44100
AUDIO_CHANNELS = 2

# --- Whole track (the application's own chunking, separation.py) -----------------
CHUNK_SAMPLES = 60 * SAMPLE_RATE
CROSSFADE_SAMPLES = 1 * SAMPLE_RATE
STATS_BLOCK_SAMPLES = 60 * SAMPLE_RATE
STD_EPSILON = 1e-8                      # added to the std, outside the square root

# --- Segments (demucs apply_model: shifts=0, split=True, overlap=0.25) -----------
SEGMENT_SAMPLES = 343980                # 39/5 s * 44100: the length it was trained on
SEGMENT_STRIDE = 257985                 # int((1 - 0.25) * SEGMENT_SAMPLES)

# --- Spectrogram (HTDemucs._spec / _ispec) ---------------------------------------
N_FFT = 4096
HOP = N_FFT // 4                        # 1024
FREQ_BINS = N_FFT // 2                  # 2048: the Nyquist bin is dropped
FRAMES = 336                            # ceil(SEGMENT_SAMPLES / HOP)
PAD_LEFT = HOP // 2 * 3                 # 1536
PAD_RIGHT = PAD_LEFT + FRAMES * HOP - SEGMENT_SAMPLES                       # 1620
PADDED_SAMPLES = PAD_LEFT + SEGMENT_SAMPLES + PAD_RIGHT                     # 347136
STFT_SCALE = np.float32(1.0 / np.sqrt(N_FFT))   # torch's normalized=True: 1/64
# Sum of the squared window over the frames covering a sample. With a periodic Hann
# window and HOP = N_FFT / 4 it is exactly 3/2 at every sample that is kept.
WINDOW_SQUARE_SUM = np.float32(1.5)
# Periodic Hann window: the denominator is N_FFT, not N_FFT - 1.
WINDOW = (0.5 - 0.5 * np.cos(2.0 * np.pi * np.arange(N_FFT) / N_FFT)).astype(np.float32)


def load_network(path: str, threads: int = 0):
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.intra_op_num_threads = threads      # 0: onnxruntime decides
    return ort.InferenceSession(path, options, providers=["CPUExecutionProvider"])


# ----------------------------------------------------------------------------------
# Spectrogram
# ----------------------------------------------------------------------------------
def spectrogram(segment: np.ndarray) -> np.ndarray:
    """[2, SEGMENT_SAMPLES] → [4, FREQ_BINS, FRAMES]: left re, left im, right re, right im.

    demucs pads by reflection, runs a centered torch.stft (which pads by N_FFT/2 more)
    and drops two frames at each side. The frames it keeps never touch that second
    padding, so plain frames over the first padding are the same thing.
    """
    padded = np.pad(segment, ((0, 0), (PAD_LEFT, PAD_RIGHT)), mode="reflect")
    out = np.empty((2 * AUDIO_CHANNELS, FREQ_BINS, FRAMES), dtype=np.float32)
    for channel in range(AUDIO_CHANNELS):
        for frame in range(FRAMES):
            start = frame * HOP
            bins = np.fft.rfft(padded[channel, start:start + N_FFT] * WINDOW)
            bins = bins[:FREQ_BINS] * STFT_SCALE
            out[2 * channel, :, frame] = bins.real
            out[2 * channel + 1, :, frame] = bins.imag
    return out


def inverse_spectrogram(spec: np.ndarray) -> np.ndarray:
    """[4, FREQ_BINS, FRAMES] → [2, SEGMENT_SAMPLES]: weighted overlap-add.

    The network's output is not the transform of a real signal: the imaginary part
    of bin 0 is not zero. An inverse real FFT ignores it, and so must the port.
    """
    out = np.zeros((AUDIO_CHANNELS, PADDED_SAMPLES), dtype=np.float32)
    bins = np.zeros(FREQ_BINS + 1, dtype=np.complex64)      # the Nyquist bin stays 0
    for channel in range(AUDIO_CHANNELS):
        for frame in range(FRAMES):
            bins.real[:FREQ_BINS] = spec[2 * channel, :, frame]
            bins.imag[:FREQ_BINS] = spec[2 * channel + 1, :, frame]
            # numpy's irfft includes the 1/N_FFT factor; an unscaled inverse FFT
            # must divide by N_FFT itself.
            samples = np.fft.irfft(bins, n=N_FFT) / STFT_SCALE
            start = frame * HOP
            out[channel, start:start + N_FFT] += samples * WINDOW
    return out[:, PAD_LEFT:PAD_LEFT + SEGMENT_SAMPLES] / WINDOW_SQUARE_SUM


# ----------------------------------------------------------------------------------
# One segment, one chunk, one track
# ----------------------------------------------------------------------------------
def separate_segment(network, segment: np.ndarray) -> np.ndarray:
    """The vocals [2, SEGMENT_SAMPLES] of one full-length segment.

    The per-segment mean/std normalization of both branches is inside the graph.
    """
    vocals_spec, vocals_wave = network.run(
        ["vocals_spec", "vocals_wave"],
        {"mix": segment[None], "spec": spectrogram(segment)[None]})
    return inverse_spectrogram(vocals_spec[0]) + vocals_wave[0]


def transition_weight() -> np.ndarray:
    """Triangle 1, 2 … N/2, N/2 … 2, 1 (N = SEGMENT_SAMPLES), scaled to a peak of 1."""
    half = SEGMENT_SAMPLES // 2
    rise = np.arange(1, half + 1)
    fall = np.arange(SEGMENT_SAMPLES - half, 0, -1)
    return (np.concatenate([rise, fall]) / half).astype(np.float32)


def separate_chunk(network, chunk: np.ndarray) -> np.ndarray:
    """demucs' apply_model over [2, n] standardized audio, any n ≥ 1."""
    n = chunk.shape[-1]
    weight = transition_weight()
    out = np.zeros((AUDIO_CHANNELS, n), dtype=np.float32)
    weight_sum = np.zeros(n, dtype=np.float32)
    for offset in range(0, n, SEGMENT_STRIDE):
        length = min(SEGMENT_SAMPLES, n - offset)
        # A short last segment is centered in the network's input. The room at its
        # sides is filled with the audio around it, and with zeros only past the
        # two ends of the chunk.
        missing = SEGMENT_SAMPLES - length
        start = offset - missing // 2
        end = start + SEGMENT_SAMPLES
        first, last = max(0, start), min(n, end)
        segment = np.zeros((AUDIO_CHANNELS, SEGMENT_SAMPLES), dtype=np.float32)
        segment[:, first - start:last - start] = chunk[:, first:last]

        vocals = separate_segment(network, segment)

        vocals = vocals[:, missing // 2:missing // 2 + length]
        # The weights start from the beginning of the triangle, also when `length`
        # is short: the trimmed segment is not re-centered on the peak.
        out[:, offset:offset + length] += weight[:length] * vocals
        weight_sum[offset:offset + length] += weight[:length]
    return out / weight_sum


def track_statistics(mix: np.ndarray) -> tuple[float, float]:
    """Mean and (population) std of the mono downmix of the whole track, in float64."""
    n = mix.shape[-1]
    total = squares = 0.0
    for start in range(0, n, STATS_BLOCK_SAMPLES):
        mono = mix[:, start:start + STATS_BLOCK_SAMPLES].mean(axis=0, dtype=np.float64)
        total += float(mono.sum())
        squares += float((mono * mono).sum())
    mean = total / n
    return mean, float(np.sqrt(max(squares / n - mean * mean, 0.0))) + STD_EPSILON


def separate(network, mix: np.ndarray) -> np.ndarray:
    """The dialogue of a whole track: stereo [2, n] at 44.1 kHz → mono [n]."""
    n = mix.shape[-1]
    mean, std = track_statistics(mix)

    def chunk_speech(start: int, end: int) -> np.ndarray:
        standardized = ((mix[:, start:end] - mean) / std).astype(np.float32)
        vocals = separate_chunk(network, standardized)
        return (vocals * np.float32(std) + np.float32(mean)).mean(axis=0)

    if n <= CHUNK_SAMPLES:
        return chunk_speech(0, n)

    # Both fades include their end points: the divisor is CROSSFADE_SAMPLES - 1.
    fade_in = np.linspace(0.0, 1.0, CROSSFADE_SAMPLES, dtype=np.float32)
    fade_out = np.linspace(1.0, 0.0, CROSSFADE_SAMPLES, dtype=np.float32)
    out = np.zeros(n, dtype=np.float32)
    start = 0
    while True:
        end = min(start + CHUNK_SAMPLES, n)
        gain = np.ones(end - start, dtype=np.float32)
        if start > 0:
            gain[:CROSSFADE_SAMPLES] = fade_in
        if end < n:
            gain[-CROSSFADE_SAMPLES:] *= fade_out
        out[start:end] += chunk_speech(start, end) * gain
        if end == n:
            return out
        start = end - CROSSFADE_SAMPLES


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit("usage: separation_reference.py separation.onnx mix.npy vocals.npy")
    network = load_network(sys.argv[1])
    np.save(sys.argv[3], separate(network, np.load(sys.argv[2])))


if __name__ == "__main__":
    main()
