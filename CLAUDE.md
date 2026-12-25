# CLAUDE.md

PhonoTrainer analyzes English pronunciation phenomena (connected speech) from
video/audio. This branch is its desktop application on Tauri 2 and Rust: a Cargo
workspace in `crates/`, the React + TypeScript interface in `web/`, and the
Android client in `android/`. Licensed **GPL-3.0-or-later**.

The previous application (Python) lives on the `legacy-python` branch. It is the
reference the port is measured against, and it is no longer developed.

## Language policy (MANDATORY)

**ALL repository content MUST be in English.** This covers code, identifiers,
comments, docstrings, tests and test names, documentation, UI strings, error
messages, and commit messages — without exception.

No Spanish (or any other language) may be committed. The user communicates in
Spanish and you may reply to them in Spanish, but everything written into the
repository must be English. If you find Spanish in a file you are editing,
translate it as part of the change.

The subject matter is English phonetics, so IPA symbols, phone labels, and
linguistic examples are content, not language violations.

## Crates

Dependencies point inward, and `pt-domain` depends on no other crate here.

| Crate | Holds | May do I/O |
|---|---|---|
| `domain` | phones, transcripts, the analysis document, jobs, ports (traits) | no |
| `phonetics` | dictionary, alignment, rules, metrics, reference texts | no |
| `dsp` | pitch, intensity, resampling, STFT, prosody | no |
| `asr` | whisper.cpp behind `ports::SpeechToText` | models |
| `onnx` | phone recognizer and dialogue separator on ONNX Runtime | models |
| `media` | ffmpeg, yt-dlp, WAV files | processes, files |
| `assets` | catalog of tools and models, verified downloads | network, files |
| `app` | the analysis pipeline, the job queue, storage | through the others |
| `engines` | the installed tools and models behind the ports of `app` | through the others |
| `link` | the phone: identity, pairing, session, its routes, transports | network, its own state files |
| `cli`, `src-tauri` | thin shells over `app` and `engines` | — |

- `app` receives models and media tools as `pt_domain::ports` traits. Only
  `engines` chooses the implementations, so the pipeline is tested with fakes.
- `analysis.json` is a contract with the Android client and with old analyses:
  add fields, never rename or remove them.
- States, stages and errors are enums. Never parse a message to learn a state.
- No `unwrap`, `expect` or `panic!` outside tests; errors are typed
  (`thiserror`). `unsafe` is denied; a crate that must bind native code allows
  it in one module and says why.
- Third-party versions are chosen in the root `Cargo.toml` only.
- Comments say why, not what. Port the reasoning the Python comments hold when
  it still explains the code; do not port their history.

## Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features
cargo test --workspace
cd web && npx vitest run
```

Parity data exported from the Python application lives in `/.local/` (ignored by
git: audio and derived transcripts are never committed). Tests that need it skip
with a message when it is absent. Fixtures in the repository are synthetic.

## Pointers

- `src-tauri/README.md` — running and building the desktop application, and how the
  interface and Rust talk (commands, events, media).
- `references/NOTES.md` — the research behind the engines and the rules.
- `android/docs/server-contract.md` — what the phone expects of the computer.
