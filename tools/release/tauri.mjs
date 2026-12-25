// The command line of Tauri (`npm run tauri` in web/), set so that a release does not say where it
// was built. Compilers write the paths of the sources into the executable, for messages of errors,
// and those of a personal computer have the name of its owner.

import { spawnSync } from "node:child_process";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { shortPath } from "./short-path.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const CLI = path.join(REPO, "web", "node_modules", "@tauri-apps", "cli", "tauri.js");

const env = { ...process.env };
// For Rust, from 1.101 on. It is not in Cargo.toml because an older Cargo refuses the whole file.
env.CARGO_PROFILE_RELEASE_TRIM_PATHS ??= "object";
if (process.platform === "win32") {
  // For C and C++: `cc` passes the setting above to GCC and Clang, but not to cl.exe, which takes
  // more options from this variable. The sources are where Cargo keeps the crates, and where
  // their builds copy them.
  const places = [
    process.env.CARGO_HOME ?? path.join(homedir(), ".cargo"),
    process.env.CARGO_TARGET_DIR ?? path.join(REPO, "target"),
  ].map((place) => path.resolve(place));
  // The build of aws-lc-sys uses the short names.
  const trims = [...new Set([...places, ...places.map(shortPath)])].map((place) => `/d1trimfile:"${place}"`);
  env.CL = [...trims, process.env.CL].filter(Boolean).join(" ");
}

const { status, error } = spawnSync(process.execPath, [CLI, ...process.argv.slice(2)], { env, stdio: "inherit" });
if (error) console.error(error.message);
process.exitCode = status ?? 1;
