# SPDX-License-Identifier: GPL-3.0-or-later
"""Reference pre- and post-processing of the phone recognizer: numpy + onnxruntime only.

Reproduces TimitPhoneEngine.log_probs and the CTC part of greedy_phones
(phonotrainer/phones_timit.py) around the exported phones.onnx. What comes after the
label spans (merge_units: closures, bursts, IPA) has no model in it and is not here.
"""

from __future__ import annotations

import sys

import numpy as np

SAMPLE_RATE = 16000
VARIANCE_EPSILON = np.float32(1e-7)     # added to the variance, inside the square root
# The convolutional front end: (kernel, stride) of its seven layers, no padding.
CONV_LAYERS = ((10, 5), (3, 2), (3, 2), (3, 2), (3, 2), (2, 2), (2, 2))
MIN_SAMPLES = 400                       # below this there is not even one frame

# vocab.json, in id order. The network has two more outputs, 64 and 65, that
# vocab.json does not name; the application reads them as "[UNK]".
LABELS = (
    "aa", "ae", "ah", "ao", "aw", "ax", "ax-h", "axr", "ay", "b", "bcl", "ch", "d",
    "dcl", "dh", "dx", "eh", "el", "em", "en", "eng", "epi", "er", "ey", "f", "g",
    "gcl", "h#", "hh", "hv", "ih", "ix", "iy", "jh", "k", "kcl", "l", "m", "n", "ng",
    "nx", "ow", "oy", "p", "pau", "pcl", "q", "r", "s", "sh", "t", "tcl", "th", "uh",
    "uw", "ux", "v", "w", "y", "z", "zh", "|", "[UNK]", "[PAD]", "[UNK]", "[UNK]",
)
BLANK_ID = 63                           # "[PAD]"
SILENCE_IDS = (21, 27, 44, 61)          # epi, h#, pau, |


def load_network(path: str, threads: int = 0):
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.intra_op_num_threads = threads      # 0: onnxruntime decides
    # Every segment has another length. With the memory pattern on, a second run of
    # the same length took five times the CPU time of the first with one thread.
    options.enable_mem_pattern = False
    return ort.InferenceSession(path, options, providers=["CPUExecutionProvider"])


def normalize(audio: np.ndarray) -> np.ndarray:
    """Zero mean, unit variance over exactly the samples that go into the network.

    The variance is the population one (divided by n, not n - 1).
    """
    audio = audio.astype(np.float32, copy=False)
    return (audio - audio.mean()) / np.sqrt(audio.var() + VARIANCE_EPSILON)


def frame_count(samples: int) -> int:
    """How many frames the network returns for `samples` input samples."""
    for kernel, stride in CONV_LAYERS:
        samples = (samples - kernel) // stride + 1
    return samples


def log_probs(network, audio: np.ndarray) -> np.ndarray:
    """Mono 16 kHz [n] → natural-log probabilities [frames, 66]."""
    return network.run(["log_probs"], {"input_values": normalize(audio)[None]})[0][0]


def greedy_spans(emissions: np.ndarray, samples: int) -> list[tuple[str, float, float, float]]:
    """Greedy CTC: (label, start s, end s, score) of each run of one non-blank label.

    A frame lasts samples / frames / SAMPLE_RATE, not a fixed 20 ms: the application
    stretches the frames over the whole input. The score is the geometric mean of the
    run's probabilities.
    """
    best = emissions.argmax(axis=1)
    frame_seconds = samples / len(best) / SAMPLE_RATE
    spans = []
    first = 0
    while first < len(best):
        last = first + 1
        while last < len(best) and best[last] == best[first]:
            last += 1
        if best[first] != BLANK_ID:
            score = float(np.exp(emissions[first:last, best[first]].mean()))
            spans.append((LABELS[best[first]], first * frame_seconds,
                          last * frame_seconds, score))
        first = last
    return spans


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("usage: phones_reference.py phones.onnx audio.npy")
    audio = np.load(sys.argv[2])
    for span in greedy_spans(log_probs(load_network(sys.argv[1]), audio), len(audio)):
        print("%-5s %7.3f %7.3f  %.3f" % span)


if __name__ == "__main__":
    main()
