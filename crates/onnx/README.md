# pt-onnx

The two networks of PhonoTrainer that run on ONNX Runtime, through `ort`:

| Engine | Port | Network | Reads |
|---|---|---|---|
| `Wav2Vec2` | `PhoneRecognizer` | wav2vec2 fine-tuned on TIMIT | `model.safetensors`, 1.26 GB |
| `HtDemucs` | `DialogueSeparator` | Hybrid Transformer Demucs | `955717e8.safetensors`, 84 MB |

The weights are the files their authors published, and `pt-assets` downloads and
verifies them. The graphs that say how to use them are in `graphs/`, compiled into
the crate; `graphs/NOTICE.md` has their origin and licenses, and
`tools/model-export` makes them. A graph holds offsets into one exact file: with
another one the engine answers `PortError::Unavailable`.

```rust
let phones = Wav2Vec2::new(store.path(phone_recognizer));
let separator = HtDemucs::new(store.path(dialogue_separator), Box::new(ffmpeg));
```

Neither reads anything until its first call. The recognizer then keeps its network
until it is dropped; the separator loads its own for each recording.

The weights must be real files, with their published names. Symbolic links are
resolved by the runtime, which then refuses what lies outside the folder.

## On the GPU

```rust
let provider = store.path(gpu_provider).join(pt_onnx::GPU_PROVIDER_FILE);
let separator = separator.with_gpu(provider);
```

The provider is Microsoft's WebGPU library for ONNX Runtime, which the runtime loads
when it is asked to. `pt-assets` offers it as an optional download (18 MB on Windows, 7
MB on Linux) and the executable does not grow. On Windows it uses Direct3D 12 and needs
`dxcompiler.dll` beside it, which comes in the same download; on Linux it uses Vulkan.
Of two GPUs it takes the fast one.

The work stays on the CPU, with a warning in the log, if the library is missing or is not
one, if there is no GPU, or if the network does not load there. If the GPU fails halfway,
the network moves to the CPU and repeats what it was doing; a test provokes that with an
error of its own, and no real GPU was unplugged. The provider ignores software
and remote-desktop adapters, according to its source: this was not tried on a machine
without a GPU.

What was left out:

- DirectML, although it is inside the library for Windows: neither network runs on it. The
  separator does not load and the recognizer fails in a `Reshape`.
- The WebGPU provider linked statically: `ort`'s library for it needs a newer MSVC than
  14.44, and it would weigh on whoever has no GPU.
- The separator in 16-bit floats: on the GPU its output is wrong.

The provider is young (0.6.0, "beta" on PyPI). It was only run on two AMD GPUs, on
Windows.

## Speed and accuracy

Release build, ONNX Runtime 1.31.0, Windows 11, Ryzen 7 PRO 250 (8 cores), with the
machine almost idle. Seconds, the best of several runs:

| | CPU | Radeon 780M (integrated) | Radeon RX 9060 XT |
|---|---|---|---|
| One segment of the separator: 5.85 s of recording | 2.2 | 2.0 | 0.31 |
| The recognizer, 6.1 s of speech | 1.1 | 0.90 | 0.09 |
| Loading the separator, and its first segment | 1.2 + 2.3 | 1.8 + 3.6 | 1.7 + 1.7 |
| Loading the recognizer, and its first phrase | 3.0 + 1.1 | 4.8 + 2.0 | 5.2 + 0.6 |

An integrated GPU gains nothing here but a free CPU. The first run on a GPU compiles its
programs, so short recordings gain nothing either.

The separator needs the same memory for any length: at most 1.9 GB on the CPU, with 31 s
and with 180 s of audio, and 0.5 GB on the GPU, with 31 s and with 620 s. The dialogue it
returns adds 3.8 MB per minute. The recognizer keeps 1.2 GB.

Against the recordings of the previous application (PyTorch):

| | CPU | RX 9060 XT |
|---|---|---|
| Dialogue of a clean phrase, 4.8 s | 122.1 dB | 129.9 dB |
| Dialogue over music, 31 s | 100.5 dB | 126.0 dB |
| Phones: frames with another label, of 10,759 | 0 | 0 |
| Phones: worst difference of a log-probability | 4.9e-3 | 4.2e-3 |

At 100 dB the worst sample is off by 1e-5, a third of a step of 16-bit audio.

A cancellation stops the separator within a second, also while it loads.

## Examples and tests

```bash
cargo run --release -p pt-onnx --example separate -- <955717e8.safetensors> <media> <output.wav>
cargo run --release -p pt-onnx --example phones -- <model.safetensors> <media>
```

Both take the library of the GPU provider as an optional last argument, and need ffmpeg
and ffprobe on the `PATH`.

The tests that need models or recordings look for them in `/.local/` and skip with a
message without them: `models/` (both weights, and a Whisper model for `with_whisper`),
`parity/` (exported from the previous application), `model-export/separation-cases/` (made
by `tools/model-export/separation_cases.py`) and `webgpu/` (the files of the GPU
provider).

## ONNX Runtime is linked statically

`ort` downloads a library built by its authors while it compiles, checks it against
the SHA-256 written in `ort-sys`, whose own hash is in `Cargo.lock`, and links it into
the executable. The alternative was Microsoft's DLL beside the executable.

- Nothing to find at run time. Windows has an `onnxruntime.dll` of its own in
  `System32`, of another version, and a DLL that is missing or found in the wrong
  place fails on the user's machine and not on ours.
- One file less to ship, sign and update, and tests run without preparing anything.
- whisper.cpp is in the same executable. Both are C++ built with the same dynamic
  runtime (`/MD`), as Rust's own code, and `tests/with_whisper.rs` runs one after the
  other in one process.

What it asks for:

| | Windows | Linux |
|---|---|---|
| To build | MSVC build tools, network the first time | GCC, network the first time |
| To run | Windows 10 2004 or later, Visual C++ runtime 14.44 | glibc 2.38: Ubuntu 24.04, Debian 13 |

- **The installer brings the Visual C++ runtime** (`msvcp140.dll`, `msvcp140_1.dll`,
  `vcruntime140.dll`, `vcruntime140_1.dll`): a clean Windows has none. It cannot be linked
  statically, because this library was not. `src-tauri/README.md` says how it is installed.
- The library for Windows is always built with DirectML. The executable therefore
  imports `DirectML.dll`, `d3d12.dll` and `dxgi.dll`, which are part of Windows, even
  though only the CPU is used.
- The library for Linux was compiled against glibc 2.38. To support older systems,
  link to Microsoft's `libonnxruntime.so` with `ORT_LIB_PATH` and
  `ORT_PREFER_DYNAMIC_LINK=1`, and ship it beside the executable: no code changes.
- To build without network, put the library in `ORT_LIB_PATH`.
- Whoever distributes the application distributes ONNX Runtime: its license (MIT) and
  its `ThirdPartyNotices.txt` go with it.
