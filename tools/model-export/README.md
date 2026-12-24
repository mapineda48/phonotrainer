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
  returns an error when it is not zero, so set it to 0 first.
- **FFT scaling.** `realfft` and `rustfft` do not scale. The forward transform needs
  `/ 64`; the inverse needs `* 64 / 4096`, that is `/ 64` as well.
- **Hann window**: periodic (`2πn / 4096`), not symmetric (`2πn / 4095`).
- **Three epsilons, three places**: `1e-7` inside the square root for the phones, `1e-8`
  outside it for the track's std, and `1e-5` for the segments, already in the graph.
- **The vocals go through more steps in the application**: resampling to 16 kHz with
  torchaudio's `sinc_interp_hann` (`lowpass_filter_width=6`, `rolloff=0.99`), clipping to
  ±1 and 16-bit PCM. They are not part of this reference, and another resampler will not
  give identical samples.
