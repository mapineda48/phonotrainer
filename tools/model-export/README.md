# Model export

Exports the two PyTorch models of PhonoTrainer to ONNX, so the Rust application can run
them with the `ort` crate (ONNX Runtime 1.31), and checks the result against the Python
application.

| Model | Used for | Weights | Graph |
|---|---|---|---|
| wav2vec2 + TIMIT-61 CTC | phones actually pronounced, forced alignment | [`excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k`](https://huggingface.co/excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k) (Apache-2.0) | `phones.onnx` |
| htdemucs, vocals only | separating dialogue from music and effects | [`adefossez/HTDemucs`](https://huggingface.co/adefossez/HTDemucs) (MIT, by the demucs repository) | `separation.onnx` |

**Porting to Rust: read [`phones_reference.py`](phones_reference.py) and
[`separation_reference.py`](separation_reference.py).** They use numpy and onnxruntime
only, name every constant, and are what the numbers below were measured with. This page
explains them and lists the traps.

## Running it

```bash
uv venv --python 3.12 <venv>
uv pip install --python <venv> --index https://download.pytorch.org/whl/cpu \
    --index-strategy unsafe-best-match -r requirements.txt
export PYTHONUTF8=1

python export_phones.py                       # phones.onnx
python export_separation.py                   # separation.onnx
python link_weights.py phones --copy-weights  # phones.linked.onnx + model.safetensors
python link_weights.py separation --copy-weights
python convert_fp16.py phones                 # phones.fp16.onnx, phones.fp16-weights.onnx
python convert_fp16.py separation             # separation.fp16.onnx
python write_manifest.py                      # manifest.json: sizes, SHA-256, inputs, outputs

python make_test_audio.py                     # needs eSpeak NG and ffmpeg
python verify_phones.py [graph ...]
python verify_separation.py [graph ...]
python check_external_data.py
python benchmark.py
```

The two weight files must already be in the Hugging Face cache; nothing is downloaded.
Graphs go to `.local/models` and measurements to `.local/model-export`, both in the main
checkout and never committed (`PHONOTRAINER_LOCAL` moves them). The verification imports
the Python application from the `legacy-python` branch, by default checked out at
`.claude/worktrees/legacy-python` (`PHONOTRAINER_LEGACY`).

Both exports use the supported route, `torch.onnx.export(dynamo=True)`, at opset 20, the
first with a native `Gelu`. No model code is copied or edited. The separator needs its
STFT kept out of the graph, so `export_separation.py` replaces four methods *on the
instance* (`_spec`, `_magnitude`, `_mask`, `_ispec`) while demucs' own `forward()` runs.
The wrapper gives bit for bit the output of the original network.

## Phones

| | Name | Type | Shape |
|---|---|---|---|
| Input | `input_values` | float32 | `[1, samples]`, `samples` ≥ 400 |
| Output | `log_probs` | float32 | `[1, frames, 66]`, natural log, already log-softmax |

**Input.** Mono, 16 kHz, float32. The application feeds one Whisper segment at a time,
with some padding around it, and normalizes exactly the samples it feeds:

```
x = (audio - mean(audio)) / sqrt(var(audio) + 1e-7)
```

`var` is the population variance (divided by n, not n - 1). The epsilon is inside the
square root. No attention mask, no padding, no pre-emphasis.

**Frames.** Seven unpadded convolutions with kernels 10, 3, 3, 3, 3, 2, 2 and strides
5, 2, 2, 2, 2, 2, 2: apply `n = (n - kernel) / stride + 1` (integer division) for each.
The hop is 320 samples, but the application does not use 20 ms per frame. It spreads the
frames over the input: `frame_seconds = samples / frames / 16000`.

**Labels.** The ids are in `LABELS`, in `phones_reference.py` (from `vocab.json`):

- the CTC blank is **63** (`[PAD]`), not 0;
- the silence labels are `epi` 21, `h#` 27, `pau` 44 and `|` 61. The application drops
  them from the decoded phones. Before a forced alignment it adds their probability to
  the blank: `lp[blank] = logsumexp(lp[blank], lp[21], lp[27], lp[44], lp[61])`;
- the network has 66 outputs and `vocab.json` names 64: 62 is `[UNK]`, and the
  application reads the nameless 64 and 65 as `[UNK]` too.

**Greedy decoding.** The best label of each frame; runs of the same label are one span;
blanks are dropped and separate two spans of the same label. A span's score is
`exp(mean of its log-probabilities)`.

## Dialogue separation

| | Name | Type | Shape |
|---|---|---|---|
| Input | `mix` | float32 | `[1, 2, 343980]`: 7.8 s of stereo at 44.1 kHz |
| Input | `spec` | float32 | `[1, 4, 2048, 336]`: its spectrogram, channels = left re, left im, right re, right im |
| Output | `vocals_spec` | float32 | `[1, 4, 2048, 336]`: frequency branch, same channel order |
| Output | `vocals_wave` | float32 | `[1, 2, 343980]`: time branch |

`vocals = istft(vocals_spec) + vocals_wave`. The shapes are fixed: htdemucs always runs
on its training length. The three other stems are cut inside the graph. The mean/std
normalization that htdemucs applies to each segment, in both branches, is also inside:
the caller passes the plain segment and its plain spectrogram.

The chain has three levels.

1. **Track** (`separate`). The mean and the population std of the mono downmix of the
   whole track, in float64, with `1e-8` added to the std. Standardize both channels with
   those two numbers; undo it on the vocals, then average the two channels. Tracks over
   60 s go in 60 s chunks that start every 59 s, with a linear crossfade of 1 s. The fades
   include both end points (`i / 44099`).
2. **Chunk** (`separate_chunk`), demucs' `apply_model(shifts=0, split=True,
   overlap=0.25)`. Segments of 343980 samples start every 257985. Each output is
   multiplied by a triangular weight and the sum is divided by the sum of the weights.
3. **Segment** (`separate_segment`). STFT, network, inverse STFT, sum of the branches.

**STFT.** Window: periodic Hann of 4096. Hop: 1024. Pad the segment by reflection
(without repeating the edge sample) with 1536 samples on the left and 1620 on the right,
take the 336 frames that start at `i * 1024`, window, real FFT, divide by 64, drop the
Nyquist bin. demucs gets there with a second reflection padding and four frames that it
throws away; the frames it keeps never touch either.

**Inverse STFT.** Put back a zero Nyquist bin, inverse real FFT (with the 1/4096 factor),
multiply by 64, window, overlap-add, divide by 1.5, and keep the 343980 samples from
1536 on. 1.5 is the sum of the squared window, which is constant over the samples kept.

## Traps for the port

- **The last segment of a chunk is not zero-padded on the right.** A segment shorter than
  343980 samples is centered in the input (`missing / 2` samples on its left, the rest on
  its right), and that room is filled with the *audio around it*. Zeros appear only past
  the two ends of the chunk. After the network, the same margins are cut.
- **Its weights are not re-centered.** The trimmed segment takes the first `length`
  values of the triangle, not the middle ones.
- **Bin 0 of `vocals_spec` has an imaginary part.** The network's output is not the
  transform of a real signal. An inverse real FFT must ignore that part; `realfft`
  does the transform but returns an error when it is not zero, so set it to 0 first.
- **FFT scaling.** `realfft` and `rustfft` do not scale. The forward transform needs
  `/ 64`; the inverse needs `* 64 / 4096`, that is `/ 64` as well.
- **Hann window**: periodic (`2πn / 4096`), not symmetric (`2πn / 4095`).
- **Three epsilons, three places**: `1e-7` inside the square root for the phones, `1e-8`
  outside it for the track's std, and `1e-5` for the segments, already in the graph.
- **Turn the memory pattern off for the phones** (`enable_mem_pattern = False`). With one
  thread and the default options, the first run of a 6.1 s input took 4.8 s of CPU time and
  the next ones 28 to 31 s, all of it in `MatMul`; with the pattern off, 6 s each time. A
  2.7 s input did not show it. The cause was not investigated.
- **The vocals go through more steps in the application**: resampling to 16 kHz with
  torchaudio's `sinc_interp_hann` (`lowpass_filter_width=6`, `rolloff=0.99`), clipping to
  ±1 and 16-bit PCM. They are not part of this reference, and another resampler will not
  give identical samples.

## Parity with the Python application

Measured with `verify_phones.py` and `verify_separation.py`: PyTorch 2.15.0 (CPU),
onnxruntime 1.31.1, eSpeak NG speech (three voices), over a synthetic music bed for the
separator.

**Phones**, against `TimitPhoneEngine.log_probs`. The greedy decoding is identical on the
six inputs with every graph, frame by frame. Largest absolute difference of a
log-probability:

| Input | Frames | `phones.onnx` | PyTorch, 1 thread against 8 | `phones.fp16.onnx` | `phones.fp16-weights.onnx` |
|---|---|---|---|---|---|
| 0.3 s | 14 | 0.0006 | 0.0007 | 0.073 | 0.050 |
| 1 s | 49 | 0.0010 | 0.0010 | 0.072 | 0.014 |
| 2.7 s | 134 | 0.0005 | 0.0005 | 0.033 | 0.014 |
| 6.1 s | 304 | 0.0009 | 0.0008 | 0.058 | 0.032 |
| 13 s | 649 | 0.0016 | 0.0017 | 0.229 | 0.204 |
| 25 s | 1249 | 0.0011 | 0.0011 | 0.160 | 0.156 |

The export is as close to PyTorch as PyTorch is to itself with another thread count.

**Separation**, `separation_reference.separate` against `phonotrainer.separation`, on the
mono vocals of the whole track:

| Input (44.1 kHz stereo) | `separation.onnx`: max. error | SNR | `separation.fp16.onnx`: max. error | SNR |
|---|---|---|---|---|
| 3 s (less than a segment) | 0.0000075 | 96.3 dB | 0.00013 | 69.0 dB |
| 20 s | 0.000097 | 87.9 dB | 0.00025 | 68.5 dB |
| 70 s (two 60 s chunks) | 0.000083 | 91.4 dB | 0.00028 | 69.2 dB |

One step of 16-bit PCM is 0.00003. The STFT and the inverse STFT alone match demucs' at
135 dB and 134 dB.

## Shipping the graphs without the weights

**It works, for both models.** `link_weights.py` rewrites a graph so that its initializers
point into the safetensors file its authors published. The application can ship the graph
and download the weights from their own repository.

| Graph | Size | Reads | Output |
|---|---|---|---|
| `phones.linked.onnx` | 154 kB | `model.safetensors` (1262 MB) | bit for bit that of `phones.onnx` |
| `separation.linked.onnx` | 609 kB | `955717e8.safetensors` (84 MB) | bit for bit that of `separation.onnx` |

- Every weight that inference uses is mapped. The graphs hold no weights, only shape constants and, in the separator's, 367 kB of positional-embedding
  tables that the exporter computed.
- 277 phone tensors are used as they are. 146 matrices are stored transposed with respect
  to what `MatMul` wants, so the graph has a `Transpose` after each. The weight-normalized
  positional convolution is computed in the graph from its two original tensors.
- The separator's file is **float16**, so all its 533 mapped initializers have a `Cast` to
  float32 (26 also a `Transpose`). The network computes in float32, as in PyTorch.
- onnxruntime runs those nodes once, while it loads the model.
- The offsets belong to one exact file. **Download a pinned revision and check its
  SHA-256** (both in `manifest.json`): with another file onnxruntime may load garbage
  without an error.

Where onnxruntime 1.31.1 accepts the weights (`check_external_data.py`):

| Location | Result |
|---|---|
| Same folder as the graph, a subfolder, or a hard link there | loads |
| `../` or an absolute path in the graph | refused |
| Through a directory junction that leads out of the graph's folder | refused: the check is on the resolved path |
| Graph given as bytes, nothing else | refused: it looks in the working directory |
| Graph given as bytes + `session.model_external_initializers_file_folder_path` | loads |
| Graph given as bytes + the weights file in memory | loads |

For the application, the fifth row is the convenient one: embed the graph in the binary,
download the weights to any folder under their original name, set that session entry
(`with_config_entry` in `ort`) and use `commit_from_memory`. The folder must hold the real
file. Symbolic links could not be tested here (Windows asks for a privilege); according to
onnxruntime's source they are resolved before the check, so the Hugging Face cache on Linux
and macOS, whose files are links into `blobs/`, should be refused in this mode.

## Float16

| File | Size | Weights | Arithmetic |
|---|---|---|---|
| `phones.fp16.onnx` + `.data` | 648 MB | float16 | float16 |
| `phones.fp16-weights.onnx` + `.data` | 631 MB | float16 | float32 |
| `separation.fp16.onnx` + `.data` | 91 MB | float16 | float16 |
| `separation.linked.onnx` + the original file | 85 MB | float16 | float32, lossless |

The float16-arithmetic graphs are meant for GPU providers. They were only run on the CPU
provider, which has few float16 kernels and wraps the other operators in casts: the errors
above include rounding the weights and the intermediate tensors to float16, but they are
not a test on a GPU. Inputs and outputs stay float32. These stay float32 inside:

- `LogSoftmax`: float16 has steps of 1/64 at the -16 to -32 of the unlikely labels.
- `InstanceNormalization` (the export of `GroupNorm(1, C)`): it adds up to 8 million
  values, and float16 ends at 65504.
- The separator's mean/std normalization of a segment and its inverse. The sums of squares
  reach 741513 on the test input. They are the only two of its 1362 intermediate tensors
  over 65504; the phone model has none (its largest value is 587).
- Weight normalization and positional embeddings, which run once, at load time.

## CPU time

AMD Ryzen 7 PRO 250 (8 cores, 16 threads), Windows 11, `benchmark.py`, five rounds,
**provisional**: other jobs were using the machine, by the share of the CPU in the last
column. Compare runners inside a row, not rows with each other. Seconds, fastest round
(median), for the network alone.

| Input | Threads | PyTorch | `*.onnx` | `*.fp16.onnx` | Third graph | Others |
|---|---|---|---|---|---|---|
| Phones, 6.1 s | 1 | 5.35 (5.74) | 4.95 (5.23) | 11.43 (12.61) | 4.76 (5.32) | 82 % |
| Phones, 6.1 s | 4 | 2.30 (3.73) | 1.73 (1.98) | 1.87 (3.24) | 1.99 (2.23) | 78 % |
| Phones, 6.1 s | 8 | 1.02 (1.09) | 1.06 (1.16) | 1.01 (1.21) | 0.98 (1.12) | 34 % |
| Separation, one 7.8 s segment | 1 | 5.40 (5.60) | 4.40 (4.81) | 5.05 (5.59) | 4.44 (4.97) | 39 % |
| Separation, one 7.8 s segment | 4 | 10.02 (12.20) | 4.32 (4.87) | 5.64 (6.18) | 4.47 (5.06) | 84 % |
| Separation, one 7.8 s segment | 8 | 3.79 (6.60) | 3.13 (4.00) | 5.03 (6.85) | 3.18 (4.96) | 72 % |

The third graph is `phones.fp16-weights.onnx` or `separation.linked.onnx`. The last row
comes from an earlier run; the later one was stopped before it. A full 60 s chunk of the
separator takes 11 network runs. To do: repeat all of it on an idle machine.
