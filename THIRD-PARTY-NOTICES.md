# Third-party notices

PhonoTrainer is licensed under the [GPL, version 3 or later](LICENSE). It contains, or
downloads when the user accepts, work of others under the licenses below.

The Rust crates and npm packages it depends on are not listed here.
[`tools/licenses`](tools/licenses/licenses.mjs) makes the list, with the text of each license,
every time the application is built: it is installed as `THIRD-PARTY-LICENSES.txt`, and Settings
shows it. The Android client lists its own in
`android/core/designsystem/src/main/assets/licenses/`.

## In the source of this repository

| Work | Where | License |
|---|---|---|
| [Praat](https://www.praat.org) 6.1.38, (C) 1992-2020 Paul Boersma and David Weenink: pitch and intensity analyses, translated to Rust | `crates/dsp/src/praat/` | GPL-2.0-or-later, used under version 3 or later |
| [CMU Pronouncing Dictionary](http://www.speech.cs.cmu.edu/cgi-bin/cmudict) 0.7a, (C) 1993-2008 Carnegie Mellon University, re-encoded | `crates/phonetics/assets/cmudict.bin` | BSD-2-Clause: [text](crates/phonetics/assets/LICENSE-cmudict.txt) |
| [g2p_en](https://github.com/Kyubyong/g2p) 2.1.0, by Kyubyong Park and Jongseok Kim: weights of the spelling model, repacked, and list of homographs | `crates/phonetics/assets/g2p.bin`, `homographs.txt` | Apache-2.0: [text](crates/phonetics/assets/LICENSE-g2p_en.txt) |
| [PanPhon](https://github.com/dmort27/panphon) 0.22.2, (C) 2015 Carnegie Mellon University: distances between phones, computed with it | `crates/phonetics/src/diff/panphon.rs` | MIT (1) |
| [faster-whisper](https://github.com/SYSTRAN/faster-whisper), (C) 2023 SYSTRAN: rules that join tokens into words | `crates/asr/src/words.rs` | MIT (1) |
| Graphs of the two networks below that ONNX Runtime runs, exported from their authors' code, without weights | `crates/onnx/graphs/` | Apache-2.0 and MIT: [text](crates/onnx/graphs/NOTICE.md) |
| [Charis](https://software.sil.org/charis/) 7.000, by SIL Global | `web/src/assets/fonts/charis/` | OFL-1.1: [text](web/src/assets/fonts/charis/OFL.txt) |

## Compiled into the application

| Work | License |
|---|---|
| [whisper.cpp and ggml](https://github.com/ggml-org/whisper.cpp), (C) 2023-2024 The ggml authors | MIT (1) |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) 1.31, (C) Microsoft Corporation | MIT (1), and [those of what it includes](https://github.com/microsoft/onnxruntime/blob/main/ThirdPartyNotices.txt) |
| Loader of [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), (C) Microsoft Corporation, only on Windows | BSD-3-Clause: [text](tools/licenses/texts/webview2-sdk.txt) |

## Installed next to the application, on Windows

| Work | License |
|---|---|
| Runtime libraries of Microsoft Visual C++ (`msvcp140*.dll`, `vcruntime140*.dll`, `concrt140.dll`, `vccorlib140.dll`), unmodified | [Terms of Visual Studio](https://visualstudio.microsoft.com/license-terms/), which let them go with a program. They are no part of PhonoTrainer, and their source is not available |

The installer also carries the program of Microsoft that installs WebView2, and runs it only on a
computer that lacks it.

## Downloaded by the application, after asking

`crates/assets/src/catalog.rs` pins each file by its SHA-256 and names its license and source.

| Work | License |
|---|---|
| [FFmpeg](https://ffmpeg.org), run as a separate program | LGPL-3.0-or-later |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp), run as a separate program | GPL-3.0-or-later (the published executable) |
| [Deno](https://deno.com), run as a separate program | MIT |
| [Whisper](https://github.com/openai/whisper) models by OpenAI, converted by the authors of whisper.cpp | MIT |
| [Silero VAD](https://github.com/snakers4/silero-vad), (C) 2020-present Silero Team | MIT |
| [wav2vec2 phone recognizer](https://huggingface.co/excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k), trained on TIMIT | Apache-2.0 |
| [Hybrid Transformer Demucs](https://huggingface.co/adefossez/HTDemucs), by Meta Platforms | MIT |
| [WebGPU provider of ONNX Runtime](https://github.com/microsoft/onnxruntime) 0.6.0, only to run on the graphics card | MIT, with its own notices next to it |

## (1) MIT License

Applies to each work marked above, with its own copyright line.

> Permission is hereby granted, free of charge, to any person obtaining a copy of this
> software and associated documentation files (the "Software"), to deal in the Software
> without restriction, including without limitation the rights to use, copy, modify, merge,
> publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
> to whom the Software is furnished to do so, subject to the following conditions:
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
