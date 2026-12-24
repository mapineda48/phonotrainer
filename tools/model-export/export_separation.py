# SPDX-License-Identifier: GPL-3.0-or-later
"""Export the dialogue separator (htdemucs) to ONNX, without its STFT and iSTFT.

Inputs:  mix   [1, 2, 343980]     float32, one 7.8 s stereo segment at 44.1 kHz
         spec  [1, 4, 2048, 336]  float32, its spectrogram as real channels
                                  (left re, left im, right re, right im)
Outputs: vocals_spec [1, 4, 2048, 336]  frequency branch, same channel order
         vocals_wave [1, 2, 343980]     time branch

vocals = istft(vocals_spec) + vocals_wave. separation_reference.py is the full chain.
"""

from __future__ import annotations

import torch

from common import MODELS, OPSET, SEPARATION_REPO, SEPARATION_WEIGHTS, hub_file
from graph_tools import clean, origin, save

OUTPUT = MODELS / "separation.onnx"
# Of the demucs repository; the model card on the hub names none.
LICENSE = "MIT"


class SeparationNetwork(torch.nn.Module):
    """htdemucs' own forward() with its four spectrogram methods bypassed.

    The network's forward() calls `_spec` (STFT), `_magnitude` (complex → channels),
    `_mask` (channels → complex) and `_ispec` (iSTFT). They are replaced on the
    instance, so everything between them, including the per-segment mean/std
    normalization of both branches, stays demucs' code, unmodified and in the graph.
    """

    def __init__(self, net: torch.nn.Module):
        super().__init__()
        self.net = net
        self.vocals = net.sources.index("vocals")

    def forward(self, mix: torch.Tensor, spec: torch.Tensor):
        net = self.net
        branches = []
        net._spec = lambda _mix: spec
        net._magnitude = lambda z: z
        net._mask = lambda _z, x: x

        def keep_spectrogram(x, _length):
            branches.append(x)
            return torch.zeros(())          # forward() adds it to the time branch

        net._ispec = keep_spectrogram
        try:
            waveform = net(mix)
        finally:
            for name in ("_spec", "_magnitude", "_mask", "_ispec"):
                delattr(net, name)          # the class' own methods show through again
        return branches[0][:, self.vocals], waveform[:, self.vocals]


def load_htdemucs() -> torch.nn.Module:
    """The network inside the one-model "bag" that demucs.pretrained returns."""
    from demucs.hf import load_safetensors_model

    return load_safetensors_model(hub_file(SEPARATION_REPO, SEPARATION_WEIGHTS)).eval()


def example_inputs(net: torch.nn.Module) -> tuple[torch.Tensor, torch.Tensor]:
    mix = torch.randn(1, net.audio_channels, int(net.segment * net.samplerate))
    return mix, net._magnitude(net._spec(mix))


def main() -> None:
    MODELS.mkdir(parents=True, exist_ok=True)
    # nn.MultiheadAttention's inference shortcut is one opaque operator that the
    # exporter cannot translate; this public switch selects the plain path.
    torch.backends.mha.set_fastpath_enabled(False)
    net = load_htdemucs()
    with torch.no_grad():
        example = example_inputs(net)
        program = torch.onnx.export(
            SeparationNetwork(net).eval(), example, dynamo=True, opset_version=OPSET,
            input_names=["mix", "spec"], output_names=["vocals_spec", "vocals_wave"])
    weights = hub_file(SEPARATION_REPO, SEPARATION_WEIGHTS)
    save(clean(program.model_proto, origin(weights, SEPARATION_REPO, LICENSE)), OUTPUT)
    print(f"wrote {OUTPUT}")


if __name__ == "__main__":
    main()
