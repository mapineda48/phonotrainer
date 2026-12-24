# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare the ONNX phone recognizer with the application's engine (PyTorch).

    python verify_phones.py [graph.onnx ...]          default: phones.onnx
"""

from __future__ import annotations

import sys
from pathlib import Path

import numpy as np

import phones_reference as reference
from common import MODELS, WORK, save_result, use_legacy_app
from make_test_audio import PHONES_SECONDS


def main() -> None:
    use_legacy_app()
    from phonotrainer.phones_timit import SILENCES, TimitPhoneEngine

    engine = TimitPhoneEngine()
    # The constants a port copies from phones_reference.py, against the model's files.
    for label, index in engine.label_to_id.items():
        assert reference.LABELS[index] == label
    assert engine.blank_id == reference.BLANK_ID
    assert {reference.LABELS[i] for i in reference.SILENCE_IDS} == SILENCES

    def one_thread(audio):
        """PyTorch against itself: the size of its own rounding noise."""
        import torch

        threads = torch.get_num_threads()
        torch.set_num_threads(1)
        try:
            return engine.log_probs(audio).numpy()
        finally:
            torch.set_num_threads(threads)

    results = {}
    expected, noise = {}, {}
    for graph in sys.argv[1:] or [str(MODELS / "phones.onnx")]:
        network = reference.load_network(graph)
        for seconds in PHONES_SECONDS:
            audio = np.load(WORK / f"phones_{seconds:g}.npy")
            if seconds not in expected:
                expected[seconds] = engine.log_probs(audio).numpy()
                noise[seconds] = float(np.abs(one_thread(audio) - expected[seconds]).max())
            theirs = expected[seconds]
            ours = reference.log_probs(network, audio)
            assert ours.shape == theirs.shape == (reference.frame_count(len(audio)), 66)
            difference = np.abs(ours - theirs)
            row = {"samples": len(audio), "frames": len(ours),
                   "max_abs": float(difference.max()),
                   "pytorch_1_thread_max_abs": noise[seconds],
                   # where it matters: labels with a probability above 1e-4
                   "max_abs_likely": float(difference[theirs > np.log(1e-4)].max()),
                   "frames_with_other_argmax": int((ours.argmax(1) != theirs.argmax(1)).sum()),
                   "same_greedy_labels":
                       [s[0] for s in reference.greedy_spans(ours, len(audio))]
                       == [s[0] for s in reference.greedy_spans(theirs, len(audio))],
                   "labels": len(reference.greedy_spans(theirs, len(audio)))}
            results[f"{Path(graph).name} {seconds:g}s"] = row
            print(f"{Path(graph).name} {seconds:g} s", row)
    names = "_".join(Path(g).stem for g in sys.argv[1:]) or "phones"
    print(save_result(f"verify_{names}", results))


if __name__ == "__main__":
    main()
