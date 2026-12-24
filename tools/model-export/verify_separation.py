# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare the numpy + onnxruntime separation with the application's own module.

    python verify_separation.py [graph.onnx ...]      default: separation.onnx
"""

from __future__ import annotations

import sys
from pathlib import Path

import numpy as np

import separation_reference as reference
from common import MODELS, WORK, save_result, use_legacy_app
from make_test_audio import SEPARATION_SECONDS


def snr_db(expected: np.ndarray, actual: np.ndarray) -> float:
    expected = expected.astype(np.float64)
    noise = expected - actual
    return float(10 * np.log10((expected ** 2).sum() / (noise ** 2).sum()))


def application_output(seconds: float) -> np.ndarray:
    """The vocals of phonotrainer.separation, cached next to the test audio."""
    cached = WORK / f"separation_{seconds:g}.app.npy"
    if not cached.is_file():
        use_legacy_app()
        from phonotrainer import separation

        np.save(cached, separation._load()(np.load(WORK / f"separation_{seconds:g}.npy")))
    return np.load(cached)


def check_transforms() -> dict:
    """The numpy STFT/iSTFT against demucs' _spec/_ispec on their own."""
    import torch

    from export_separation import load_htdemucs

    net = load_htdemucs()
    x = np.load(WORK / "separation_20.npy")[:, :reference.SEGMENT_SAMPLES]
    with torch.no_grad():
        spec = net._magnitude(net._spec(torch.from_numpy(x)[None]))
        # An arbitrary channel tensor, like the network's output: not the transform
        # of any real signal.
        free = spec + 0.1 * torch.randn_like(spec)
        back = net._ispec(net._mask(None, free[:, None]), reference.SEGMENT_SAMPLES)[0, 0]
    ours = reference.spectrogram(x)
    ours_back = reference.inverse_spectrogram(free[0].numpy())
    return {
        "stft_max_abs": float(np.abs(ours - spec[0].numpy()).max()),
        "stft_snr_db": snr_db(spec[0].numpy(), ours),
        "istft_max_abs": float(np.abs(ours_back - back.numpy()).max()),
        "istft_snr_db": snr_db(back.numpy(), ours_back),
    }


def main() -> None:
    results = {"transforms": check_transforms()}
    print("transforms", results["transforms"])
    for graph in sys.argv[1:] or [str(MODELS / "separation.onnx")]:
        network = reference.load_network(graph)
        for seconds in SEPARATION_SECONDS:
            expected = application_output(seconds)
            actual = reference.separate(network, np.load(WORK / f"separation_{seconds:g}.npy"))
            assert actual.shape == expected.shape and actual.dtype == np.float32
            row = {"max_abs": float(np.abs(actual - expected).max()),
                   "snr_db": snr_db(expected, actual),
                   "peak": float(np.abs(expected).max())}
            results[f"{Path(graph).name} {seconds:g}s"] = row
            print(f"{Path(graph).name} {seconds:g} s", row)
    names = "_".join(Path(g).stem for g in sys.argv[1:]) or "separation"
    print(save_result(f"verify_{names}", results))


if __name__ == "__main__":
    main()
