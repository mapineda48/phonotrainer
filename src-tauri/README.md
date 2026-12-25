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
npm run tauri build                  # the same, and the installer in target/release/bundle/nsis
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

There is one PhonoTrainer for each user of the computer: starting it again brings its window to
the front (`tauri-plugin-single-instance`; on Linux it needs a session bus, and without one a
second window opens). Two of them can still meet in the same library, from two computers or two
users that share its folder: the second one says that it is in use.

The engines come from `crates/engines`, which the command line shares. `cargo run --release -p
pt-cli -- analyze clip.mp4 -o out` makes the same analysis with the same components, without a
window or a library, and its report; `-- install` downloads what is missing.

The report (`report.html`, `crates/app/src/report`) is made from `analysis.json` each time it is
asked for, in the folder of the analysis, and the browser opens it from there.

## The installer

`npm run tauri build` makes `PhonoTrainer_<version>_x64-setup.exe` with NSIS, which Tauri
downloads the first time. It installs for the current user, in `%LOCALAPPDATA%\PhonoTrainer`
unless another folder is chosen, and never asks for administrator rights.

- **C++ runtime.** The executable needs `msvcp140.dll`, `msvcp140_1.dll`, `vcruntime140.dll` and
  `vcruntime140_1.dll`; every other library it imports is part of Windows 11. They cannot be
  linked statically because ONNX Runtime comes compiled to use the DLLs, and half of a program
  with a copy of its own does not agree with the other half about exceptions. So
  `bundleVCRuntime` puts them beside the executable, where Windows looks first. Whoever builds
  needs the redistributable files of Visual Studio (component `VC.Redist.14.Latest`, which comes
  with the C++ tools). Microsoft's own installer of them asks for an administrator.
- **WebView2** is part of Windows 11. The installer carries Microsoft's small program that
  downloads and installs it, and runs it only where it is missing. If it is missing when the
  application starts, a message says so.
- **Models and tools** are not inside: the application downloads them when the user accepts.
- **Uninstalling** removes what was installed and nothing else. A box, not ticked, also deletes
  `%LOCALAPPDATA%\com.mapineda48.phonotrainer`: the library that is there, the models and the
  settings. A library in another folder is never deleted.
- **No path of the computer that builds** goes in the executable: `tools/release/tauri.mjs` has the
  compilers leave them out, and `tools/release/check-paths.mjs` stops the build if one is there.

`installer/hooks.nsh` has what differs from Tauri's template, and `installer/English.nsh` its texts.

### To settle before the first release

- **The C++ runtime and the GPL.** The FAQ of the GPL is said to allow linking with that runtime and
  not to allow handing out its DLLs together with the program, which is what this installer does.
  The other ways are an ONNX Runtime built here to carry the runtime inside, or Microsoft's
  installer of it, which asks for an administrator. Nobody has read the current text of the FAQ for
  this yet, nor asked whether the first way satisfies it.
- **The publisher** is `PhonoTrainer`. It is part of a key of the registry, so changing it later
  leaves the old one behind.

### It is not signed

What somebody who downloads it from the web finds on Windows 11:

- **SmartScreen** says "Windows protected your PC". *More info* and then *Run anyway* installs it.
  It goes on for each new version until enough people have downloaded that very file.
- **Smart App Control**, on in many new computers, blocks it, and there is no button to go on. It
  can only be turned off for the whole computer, which nobody should be asked to do for this. The
  same goes for the tools it downloads.
- The installer shows an unknown publisher. The SHA-256 of the file, published in another place than
  the file, is the only way to check it.

Signing means a certificate for code from an authority that Windows trusts, which checks who asks
for it and charges for it, with its key in a hardware token or in a service. Microsoft's own,
Artifact Signing, costs from 10 dollars a month and at the end of 2026 takes individuals of the
United States and Canada only, and organizations also of the European Union and the United Kingdom.
SignPath signs for some open source projects without charge. Tauri signs the executable, the
uninstaller and the installer with `bundle > windows > certificateThumbprint` or `signCommand`. A
signature removes the unknown publisher and is what Smart App Control asks for. SmartScreen goes on
warning until the certificate has a reputation, which then lasts from one version to the next
([Microsoft on it](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)).

## Keeping yt-dlp current

Sites change and an old yt-dlp stops working in weeks. *Settings > Components* looks for a later
one when the user asks, and so does the message of a download that failed because the site changed.
Nothing looks by itself. `crates/assets/src/yt_dlp.rs` says how a version that the application did
not know is checked (the signature of yt-dlp, whose key is in `crates/assets/keys/`), what that
proves and what it does not. The version of the catalog and the one that was replaced stay, and a
button goes back. ffmpeg, Deno and the models change only with the application.

## Licenses

`npm run tauri build` runs `tools/licenses/licenses.mjs`, which writes the license of every crate,
npm package and native library in `web/dist/third-party-licenses.txt`. Settings shows it, and the
installer brings it. It stops the build when a license is not known to go with GPL-3.0-or-later or
when something comes without its text; `--check` looks only at that, and CI runs it.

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

# A second start brings the first window to the front.
node src-tauri/probe/single.mjs --out .local/single
```

A probe is another application for Windows, one for each folder of data, so it runs beside a normal
PhonoTrainer and beside other probes.

`probe/installer.mjs` installs, starts and uninstalls, and checks that nothing stays. It needs an
installer with another name and another identifier, which `probe/installer.json` gives:

```bash
cd web && npm run tauri build -- --features probe --config src-tauri/probe/installer.json && cd ..
node src-tauri/probe/installer.mjs --out .local/installer \
  --installer "target/release/bundle/nsis/PhonoTrainer Probe_0.2.0_x64-setup.exe"
```

## Icons

`icons/icon.svg` is the Android launcher icon (`android/design-src/svg/brand`) as a tile. The
rest is made from it with `npm run tauri icon`, keeping only the files listed in
`tauri.conf.json`.
