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
| `ggml-tiny-q8_0.bin` | `c2085835d3f50733e2ff6e4b41ae8a2b8d8110461e18821b09a15c40c42d1cca` |
| `ggml-base-q8_0.bin` | `c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9` |
| `ggml-small-q8_0.bin` | `49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f` |
| `ggml-medium-q8_0.bin` | `42a1ffcbe4167d224232443396968db4d02d4e8e87e213d3ee2e03095dea6502` |
| `ggml-silero-v6.2.0.bin` (always needed) | `2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987` |

Their weights have eight bits. Against the original sixteen, `small` gives the same word
error rate as the Python application or better, is half the download, and is 15 % faster on
the CPU (13.1 against 15.6 s for a minute of speech on eight Zen 4 cores). Measured on 22
minutes of read and synthetic English, 2,210 words:

| `small` | Word error rate |
|---|---|
| faster-whisper, as in the Python application | 4.12 % |
| 16 bits, CPU / GPU | 3.85 % / 3.94 % |
| 8 bits, CPU / GPU | 3.94 % / 3.94 % |

With eight bits the other models give 8.0 % (`tiny`), 5.7 % (`base`) and 3.3 % (`medium`);
their original weights were not measured.

## Trying it

```bash
cargo run --release -p pt-asr --example transcribe -- gpus
cargo run --release -p pt-asr --example transcribe -- <models> <out> cpu small speech.wav
```

It takes 16 kHz mono WAV files, prints the phrases and writes the transcripts as
JSON. Instead of `cpu`, give the index of a GPU from the first command.

The tests in `tests/` use `.local/models/whisper` and `.local/clips` at the root
of the workspace, or under `PHONOTRAINER_LOCAL`, and skip what is not there.
