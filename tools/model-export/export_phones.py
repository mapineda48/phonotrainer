# SPDX-License-Identifier: GPL-3.0-or-later
"""Export the phone recognizer (wav2vec2 + TIMIT-61 CTC) to ONNX.

Input:  input_values [1, samples]  float32, mono 16 kHz, already normalized
Output: log_probs    [1, frames, 66] float32, log-softmax over the labels
"""

from __future__ import annotations

import torch

from common import MODELS, OPSET, PHONES_REPO, PHONES_WEIGHTS, hub_file
from graph_tools import clean, origin, save

OUTPUT = MODELS / "phones.onnx"
EXAMPLE_SAMPLES = 3 * 16000 + 123       # any length: the time axis is dynamic
MIN_SAMPLES = 400                       # the receptive field of the first frame


class PhoneNetwork(torch.nn.Module):
    """The network followed by the log-softmax the application applies to its logits."""

    def __init__(self, model: torch.nn.Module):
        super().__init__()
        self.model = model

    def forward(self, input_values: torch.Tensor) -> torch.Tensor:
        return torch.log_softmax(self.model(input_values).logits, dim=-1)


def load_network() -> PhoneNetwork:
    from transformers import AutoModelForCTC

    model = AutoModelForCTC.from_pretrained(PHONES_REPO, local_files_only=True)
    return PhoneNetwork(model.float()).eval()


def main() -> None:
    MODELS.mkdir(parents=True, exist_ok=True)
    example = torch.randn(1, EXAMPLE_SAMPLES)
    samples = torch.export.Dim("samples", min=MIN_SAMPLES)
    with torch.no_grad():
        program = torch.onnx.export(
            load_network(), (example,), dynamo=True, opset_version=OPSET,
            input_names=["input_values"], output_names=["log_probs"],
            dynamic_shapes={"input_values": {1: samples}})
    model = clean(program.model_proto,
                  origin(hub_file(PHONES_REPO, PHONES_WEIGHTS), PHONES_REPO, "Apache-2.0"),
                  {"input_values": (1, "samples"), "log_probs": (1, "frames", 66)})
    save(model, OUTPUT)
    print(f"wrote {OUTPUT}")


if __name__ == "__main__":
    main()
