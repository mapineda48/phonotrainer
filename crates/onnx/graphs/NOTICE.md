# Where these graphs come from

Both files were exported from the authors' networks by `tools/model-export`, whose
README says how. They hold the operations and a few constants (shapes, tables of
sines), and no trained weights: those are read from the file the authors published,
which each graph names. They are compiled into the application, so this notice goes
with it.

| Graph | Network | Weights it reads |
|---|---|---|
| `phones.onnx` | wav2vec2 fine-tuned on TIMIT, by `excalibur12` | `model.safetensors` of <https://huggingface.co/excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k> at `40a033c49d0a444c76ee0f3ee709d19b5f06a3a7` |
| `separation.onnx` | Hybrid Transformer Demucs, by Meta | `955717e8.safetensors` of <https://huggingface.co/adefossez/HTDemucs> at `cbc8a9b1a87023b7fd74e7b3412e6321c0eab003` |

Changes in both: traced to ONNX operators for one recording at a time, with the weights
replaced by references to the published file. The phone recognizer ends in a log-softmax.
The separator only computes the voice, and its Fourier transforms stayed out.

## phones.onnx: Apache-2.0

The model is published under the Apache License, Version 2.0. The graph is traced from
its implementation in the `transformers` library, under the same license:

> Copyright 2021 The Fairseq Authors and the HuggingFace Inc. team. All rights reserved.
>
> Licensed under the Apache License, Version 2.0 (the "License"); you may not use this
> file except in compliance with the License. You may obtain a copy of the License at
> <http://www.apache.org/licenses/LICENSE-2.0>
>
> Unless required by applicable law or agreed to in writing, software distributed under
> the License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
> KIND, either express or implied. See the License for the specific language governing
> permissions and limitations under the License.

## separation.onnx: MIT

The model card names no license. The network and its weights belong to the `demucs`
project, <https://github.com/adefossez/demucs>:

> MIT License
>
> Copyright (c) Meta Platforms, Inc. and affiliates.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this
> software and associated documentation files (the "Software"), to deal in the Software
> without restriction, including without limitation the rights to use, copy, modify, merge,
> publish, distribute, sublicense, and/or sell copies of the Software, and to permit
> persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
> INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
> PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
> FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
> OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
> DEALINGS IN THE SOFTWARE.
