// Refuses to make an installer of an executable that names the folder of whoever built it. Tauri
// runs this before it bundles (`beforeBundleCommand`). tauri.mjs says where the names come from.
//
//   node tools/release/check-paths.mjs [file or folder…]     by default, the executable

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { shortPath } from "./short-path.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

function executable() {
  const target = process.env.CARGO_TARGET_DIR ?? path.join(REPO, "target");
  const name = process.platform === "win32" ? "phonotrainer-desktop.exe" : "phonotrainer-desktop";
  // With `--target`, Cargo adds a folder.
  const places = [process.env.TAURI_ENV_TARGET_TRIPLE ?? "", ""].map((triple) => path.join(target, triple, "release", name));
  return places.filter(existsSync).slice(0, 1);
}

const filesIn = (place) =>
  statSync(place).isDirectory()
    ? readdirSync(place, { recursive: true }).map((name) => path.join(place, name)).filter((file) => statSync(file).isFile())
    : [place];

const homes = [homedir(), shortPath(homedir())].map((home) => home.toLowerCase());
const names = homes.flatMap((home) => [home, home.replaceAll("\\", "/"), home.replaceAll("\\", "\\\\")]);
const patterns = [...new Set(names)].flatMap((name) => [Buffer.from(name, "latin1"), Buffer.from(name, "utf16le")]);

/** Lowercase in place: Windows does not care, and each tool writes the path in its own way. */
function lowercase(bytes) {
  for (let at = 0; at < bytes.length; at += 1) if (bytes[at] >= 65 && bytes[at] <= 90) bytes[at] += 32;
  return bytes;
}

const given = process.argv.slice(2);
const files = (given.length ? given : executable()).flatMap(filesIn);
if (files.length === 0) console.error("there is no executable to look at");
let named = 0;
for (const file of files) {
  const bytes = lowercase(readFileSync(file));
  const at = patterns.map((pattern) => bytes.indexOf(pattern)).find((index) => index >= 0);
  if (at === undefined) continue;
  named += 1;
  console.error(`${path.basename(file)} names a folder of this computer: …${bytes.subarray(at, at + 120).toString("latin1").replace(/[^\x20-\x7e].*$/s, "")}`);
}
if (named) {
  console.error(
    "Build with `npm run tauri build`. If that is what you did, the C code of another build was used again:\n" +
      "`cargo clean --release -p aws-lc-sys -p whisper-rs-sys`, and build once more.",
  );
}
process.exitCode = named || files.length === 0 ? 1 : 0;
