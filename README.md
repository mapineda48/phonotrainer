# PhonoTrainer

Phonetic analyzer for native English speech: what a native speaker actually says, how
it departs from the dictionary form, and why.

This branch is a fresh start. The desktop application is being rebuilt on Tauri 2 and
Rust. It already analyzes clips, from its window and from the command line. Nothing is
published yet: [`src-tauri/README.md`](src-tauri/README.md) says how to run it from here and
how to make its installer.
The Android client still talks to the previous application.

- The working application (Python, the web interface and the Android client) is on the
  [`legacy-python`](https://github.com/mapineda48/phonotrainer/tree/legacy-python)
  branch, which is kept for reference and no longer developed.

Licensed under [GPL-3.0-or-later](LICENSE); the work of others it includes is
in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
