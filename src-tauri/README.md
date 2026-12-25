# The desktop application

A window (Tauri 2, WebView2 on Windows) that shows the interface in `web/` and answers it
from Rust. No port is opened: commands, events and media all travel inside the process.

## Run and build

Needs Rust, Node 22 and, on Windows, the WebView2 runtime (part of Windows 11).

```bash
cd web
npm ci
npm run tauri dev                    # the window over the Vite server, with hot reload
npm run tauri build -- --no-bundle   # target/release/phonotrainer-desktop.exe
npm run tauri build                  # the same, and the installer
```

`cargo run -p phonotrainer-desktop` alone also opens the development window, but expects
`npm run dev` to be running. `RUST_LOG=phonotrainer_desktop=debug` logs every media request.

## Where things are

Everything is in one folder of the user's local data: `%LOCALAPPDATA%\com.mapineda48.phonotrainer`
on Windows, next to the web view's own `EBWebView`.

| | |
|---|---|
| `library/` | The analyses, unless Settings names another folder. Its layout is in `crates/app/src/library/workspace.rs` |
| `corpus/` | An index of each library that was opened, `<id of the library>.sqlite`. Only a copy: one that is gone or damaged is made again from the analyses |
| `components/` | The tools and models that were installed from Settings |
| `logs/` | A file per day, a week of them. Settings opens the folder |
| `settings.json` | What Rust has to know before there is a page: the folder of the library |

A library of the earlier application is opened only when the user chooses its folder in Settings.
Two PhonoTrainers cannot have the same library open; the second one says so.

The engines come from `crates/engines`, which the command line shares. `cargo run --release -p
pt-cli -- analyze clip.mp4 -o out` makes the same analysis with the same components, without a
window or a library, and its report; `-- install` downloads what is missing.

The report (`report.html`, `crates/app/src/report`) is made from `analysis.json` each time it is
asked for, in the folder of the analysis, and the browser opens it from there.

## The bridge

| From the interface | In Rust | |
|---|---|---|
| `api.*` in `web/src/api.ts` | `src/commands.rs`, `src/commands/` | answers `Result<T, CommandError>`; the error becomes an `ApiError` with its `code` |
| `web/src/jobs/desktop.ts` | `src/events.rs` | the event `jobs` carries the list and then each change |
| `web/src/hooks/useDesktop.ts` | `src/events.rs` | `library` and `components`, complete each time |
| `web/src/desktop/PickedFile.tsx` | `src/window.rs`, `src/picked.rs` | `drop`: files over the window and dropped on it |
| `api.audioUrl`, `api.videoUrl` | `src/media/` | the `media` protocol: `<job id>/<track>`, in ranges |

While a library is being indexed, `corpus_stats` says how many analyses are `pending`, and the pages
that study the corpus wait or read it again.

A recording of the learner never touches the disk. The page decodes it to samples of one channel at
16 kHz, which are the body of `compare_take` (32-bit floats, little-endian); what it is a take of goes
as JSON in the header `take`.

The sound of the player is always the WAV that was analyzed, never the original: the times of an
MP3 drift. The original is served only when it has a picture.

To add a command: write it in `commands.rs`, list it in `command_names.rs` and in
`generate_handler!` (`main.rs`), allow it in `capabilities/main.json`, add its types to
`typescript.rs`, write the bindings again and call it from `api.ts`.

`web/src/bindings.ts` is generated from the Rust types, and `web/src/test/reference.full.json`
from the `reference` command. A test fails when one is stale; this writes them again:

```bash
UPDATE_BINDINGS=1 cargo test -p phonotrainer-desktop bindings
```

## What the page may do

- The Content-Security-Policy in `tauri.conf.json` allows the interface's own files, `blob:`
  sound (recorded takes) and the two in-process schemes. No remote content.
- `capabilities/main.json` lists the commands it can call, and nothing of Tauri's but hearing
  events: no shell, file system or window control.
- It never sees a path it could use. The user chooses files in a dialog that Rust opens, or drops
  them on the window; the page gets a name and a handle, and gives the handle back.
- It may use the microphone, which it opens only while the learner records, and nothing else that a
  web view asks permission for (`src/window.rs`). The question of the web view is not shown.
- The window never leaves the interface; an `https` link opens in the browser.
- The developer tools exist in debug builds only.

## Probes

`probe/` drives the real window over WebView2's DevTools port. It needs a build with the
`probe` feature, which keeps its data in the folder of the script (never the user's), replays
recorded analyses instead of running engines and takes the answer of a dialog from a file
(`src/probe/`). Never ship one.

```bash
cd web && npm run tauri build -- --no-bundle --features probe && cd ..
# A round through the library: add, watch, play, cancel, delete, close, come back, crash.
# It needs the recordings of tools/parity.
node src-tauri/probe/library.mjs --parity .local/parity --clips .local/clips --out .local/library

# Insights, Learn, a practice session, a review saved and opened again, and takes compared with the
# clip, through a microphone that plays a file. It needs the same recordings.
node src-tauri/probe/study.mjs --parity .local/parity --clips .local/clips --out .local/study

# A first analysis with the real engines, after `phonotrainer --components <folder> install`.
node src-tauri/probe/engines.mjs --components .local/components --clip .local/clips/music_mix.wav \
  --word newspaper --out .local/first

node src-tauri/probe/make-media.mjs .local/shell/media     # once: an hour of each format
node src-tauri/probe/media.mjs --media .local/shell/media --out .local/shell   # playback and seeking
node src-tauri/probe/pages.mjs --media .local/shell/media --out .local/shell   # every page, with screenshots
```

## Icons

`icons/icon.svg` is the Android launcher icon (`android/design-src/svg/brand`) as a tile. The
rest is made from it with `npm run tauri icon`, keeping only the files listed in
`tauri.conf.json`.
