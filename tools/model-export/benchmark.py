# SPDX-License-Identifier: GPL-3.0-or-later
"""CPU time of each network: onnxruntime against PyTorch, same inputs, same threads.

    python benchmark.py [--threads 1 4 8] [--rounds 5]

Only the networks are timed: neither the STFT of the separator nor the decoding of the
phones. The runners take turns round after round, so a busy moment of the machine
hits all of them, and the table has the fastest and the median time. The share of the
CPU that other processes took meanwhile is measured and printed.
"""

from __future__ import annotations

import argparse
import platform
import statistics
import time

import numpy as np
import psutil
import torch

import phones_reference
import separation_reference
from common import MODELS, WORK, save_result, session
from export_phones import load_network as load_phones
from export_separation import SeparationNetwork, load_htdemucs

PHONES_SECONDS = 6.1
SEGMENT_SECONDS = separation_reference.SEGMENT_SAMPLES / separation_reference.SAMPLE_RATE


class OtherLoad:
    """Share of the whole CPU used by other processes since the object was made."""

    def __init__(self):
        self.start = self._now()

    @staticmethod
    def _now() -> tuple[float, float, float]:
        system, own = psutil.cpu_times(), psutil.Process().cpu_times()
        return (time.perf_counter(), system.user + system.system, own.user + own.system)

    def percent(self) -> int:
        wall, system, own = (b - a for a, b in zip(self.start, self._now()))
        return round(100 * max(system - own, 0.0) / (wall * psutil.cpu_count()))


def phones_inputs() -> dict[str, np.ndarray]:
    audio = np.load(WORK / f"phones_{PHONES_SECONDS:g}.npy")
    return {"input_values": phones_reference.normalize(audio)[None]}


def separation_inputs() -> dict[str, np.ndarray]:
    mix = np.load(WORK / "separation_20.npy")[:, :separation_reference.SEGMENT_SAMPLES]
    mean, std = separation_reference.track_statistics(mix)
    mix = ((mix - mean) / std).astype(np.float32)
    return {"mix": mix[None], "spec": separation_reference.spectrogram(mix)[None]}


def torch_runner(module: torch.nn.Module, inputs: dict[str, np.ndarray], threads: int):
    tensors = [torch.from_numpy(value) for value in inputs.values()]

    def run():
        torch.set_num_threads(threads)
        with torch.inference_mode():
            module(*tensors)
    return run


def onnx_runner(graph: str, inputs: dict[str, np.ndarray], threads: int):
    # The phones as phones_reference.py runs them: no memory pattern.
    network = session(MODELS / graph, threads,
                      memory_pattern=not graph.startswith("phones"))
    return lambda: network.run(None, inputs)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--threads", type=int, nargs="+", default=[1, 4, 8])
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    results = {"cpu": platform.processor(), "torch": torch.__version__, "rows": []}
    models = (
        ("phones", PHONES_SECONDS, phones_inputs(), load_phones(),
         ("phones.onnx", "phones.fp16-weights.onnx", "phones.fp16.onnx")),
        ("separation", SEGMENT_SECONDS, separation_inputs(),
         SeparationNetwork(load_htdemucs()).eval(),
         ("separation.onnx", "separation.linked.onnx", "separation.fp16.onnx")),
    )
    for name, audio_seconds, inputs, module, graphs in models:
        for threads in args.threads:
            runners = {"PyTorch": torch_runner(module, inputs, threads)}
            runners |= {graph: onnx_runner(graph, inputs, threads) for graph in graphs}
            times = {runner: [] for runner in runners}
            others = OtherLoad()
            for round_ in range(args.rounds + 1):
                for runner, run in runners.items():
                    begin = time.perf_counter()
                    run()
                    if round_ > 0:              # the first round is the warm-up
                        times[runner].append(time.perf_counter() - begin)
            busy = others.percent()
            for runner, values in times.items():
                row = {"model": name, "audio_seconds": audio_seconds, "runner": runner,
                       "threads": threads, "best_s": round(min(values), 3),
                       "median_s": round(statistics.median(values), 3),
                       "other_load_percent": busy}
                results["rows"].append(row)
                print(f"{name:10} {audio_seconds:.1f} s of audio  {threads} threads  "
                      f"{runner:25} best {row['best_s']:.2f} s  median {row['median_s']:.2f} s  "
                      f"(others: {busy} % CPU)",
                      flush=True)
            del runners
    print(save_result("benchmark", results))


if __name__ == "__main__":
    main()
