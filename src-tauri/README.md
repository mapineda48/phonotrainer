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

## The bridge

| From the interface | In Rust | |
|---|---|---|
| `api.*` in `web/src/api.ts` | `src/commands.rs` | answers `Result<T, CommandError>`; the error becomes an `ApiError` with its `code` |
| `web/src/jobs/desktop.ts` | `src/events.rs` | one event, `jobs`, carries the list and then each change |
| `api.audioUrl`, `api.mediaUrl` | `src/media/` | the `media` protocol: `<job id>/<track>`, in ranges |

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
- The window never leaves the interface; an `https` link opens in the browser.
- The developer tools exist in debug builds only.

## Probes

`probe/` drives the real window over WebView2's DevTools port. It needs a build with the
`probe` feature, which serves a folder of sample files as if they were jobs. Never ship one.

```bash
node src-tauri/probe/make-media.mjs .local/shell/media     # once: an hour of each format
cd web && npm run tauri build -- --no-bundle --features probe && cd ..
node src-tauri/probe/media.mjs --media .local/shell/media --out .local/shell   # playback and seeking
node src-tauri/probe/pages.mjs --media .local/shell/media --out .local/shell   # every page, with screenshots
```

## Icons

`icons/icon.svg` is the Android launcher icon (`android/design-src/svg/brand`) as a tile. The
rest is made from it with `npm run tauri icon`, keeping only the files listed in
`tauri.conf.json`.
