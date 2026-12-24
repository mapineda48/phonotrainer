# pt-asr

Speech to text for PhonoTrainer: whisper.cpp, through `whisper-rs`, behind
`pt_domain::ports::SpeechToText`.

Silero VAD finds the speech, Whisper transcribes it in windows of half a minute,
and each word gets its time from DTW over the attention of the decoder. Times
are those of the original recording.

## Building

The crate compiles whisper.cpp from source. It always needs:

- CMake and a C++ compiler (Visual Studio 2022 build tools on Windows).
- libclang, for the bindings. With LLVM installed it is found; otherwise point
  `LIBCLANG_PATH` at the directory that holds it. The Python wheel is enough and
  installs nothing system-wide:

  ```bash
  uv pip install --target .local/libclang libclang
  export LIBCLANG_PATH="$PWD/.local/libclang/clang/native"
  ```

  Do not rely on the bindings that `whisper-rs-sys` falls back to without it: on
  Windows their enum types are not those of the compiler.

`.cargo/config.toml` at the root sets how the C++ code is compiled: optimized
(the `cmake` crate loses those flags with MSVC) and for any x86-64 processor
with AVX2, instead of only for the one that builds.

### With a GPU

`--features vulkan` runs the model on a GPU with a Vulkan 1.2 driver. It also needs
the [Vulkan SDK](https://vulkan.lunarg.com/), with `VULKAN_SDK` set. Without the
feature none of this is used.

On Windows the paths of this build exceed 260 characters. It then fails with
`No CMAKE_C_COMPILER could be found` or `Cannot open compiler generated file`;
a short target directory solves it:

```bash
export CARGO_TARGET_DIR=C:/t
cargo build --release -p pt-asr --example transcribe --features vulkan
```

### Linux

Not tried yet. By what the build scripts ask for, it takes `cmake`, `g++` and
`libclang-dev`, and for Vulkan `libvulkan-dev` and `glslc`.

## Models

They come from `ggerganov/whisper.cpp` and `ggml-org/whisper-vad` on Hugging
Face, and are looked up by these names in the directory given to `WhisperCpp`:

| File | SHA-256 |
|---|---|
| `ggml-tiny.bin` | `be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21` |
| `ggml-base.bin` | `60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe` |
| `ggml-small.bin` | `1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b` |
| `ggml-medium.bin` | `6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208` |
| `ggml-silero-v6.2.0.bin` (always needed) | `2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987` |

## Trying it

```bash
cargo run --release -p pt-asr --example transcribe -- gpus
cargo run --release -p pt-asr --example transcribe -- <models> <out> cpu small speech.wav
```

It takes 16 kHz mono WAV files, prints the phrases and writes the transcripts as
JSON. Instead of `cpu`, give the index of a GPU from the first command.

The tests in `tests/` use `.local/models/whisper` and `.local/clips` at the root
of the workspace, or under `PHONOTRAINER_LOCAL`, and skip what is not there.
