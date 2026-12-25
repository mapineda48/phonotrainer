// The licenses of everything inside a release, in one text: THIRD-PARTY-NOTICES.md, what the
// native libraries carry, the Rust crates and the npm packages. The installer brings it and
// Settings shows it.
//
//   node tools/licenses/licenses.mjs            after `npm run build`, which lists the packages
//   node tools/licenses/licenses.mjs --check    only whether the licenses can go together
//
// It fails when a license is not known to be compatible with GPL-3.0-or-later, when something
// comes without its text, and when a text kept here belongs to another version.

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { chosen } from "./spdx.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..");
const APPLICATION = "phonotrainer-desktop";
/** Written by web/vite.config.ts with the packages of the interface, and completed here. */
const OUTPUT = path.join(REPO, "web", "dist", "third-party-licenses.txt");
const RULE = `\n\n${"=".repeat(78)}\n\n`;

/** Native code that no crate declares, and what is copied into this repository. `of` names the
 *  crate that brings it, at the version whose texts these are: with another one, look at the
 *  texts again. */
const OTHERS = [
  {
    name: "ONNX Runtime 1.31.0",
    license: "MIT",
    of: "ort-sys 2.0.0-rc.15",
    texts: ["tools/licenses/texts/onnxruntime.txt"],
  },
  {
    // It names every component of every build of ONNX Runtime. Intel MKL is one of them, and its
    // terms do not go with the GPL: the library that `ort` links has nothing of it.
    name: "What ONNX Runtime includes, in the words of its authors",
    license: null,
    of: "ort-sys 2.0.0-rc.15",
    texts: ["tools/licenses/texts/onnxruntime-third-party.txt"],
  },
  { name: "Loader of WebView2", license: "BSD-3-Clause", of: "webview2-com-sys 0.39.1", texts: ["tools/licenses/texts/webview2-sdk.txt"] },
  { name: "Standard library of Rust", license: "MIT OR Apache-2.0", texts: ["tools/licenses/texts/rust.txt"] },
  { name: "CMU Pronouncing Dictionary 0.7a", license: "BSD-2-Clause", texts: ["crates/phonetics/assets/LICENSE-cmudict.txt"] },
  { name: "g2p_en 2.1.0", license: "Apache-2.0", texts: ["crates/phonetics/assets/LICENSE-g2p_en.txt"] },
  { name: "Graphs of the two networks", license: "Apache-2.0 AND MIT", texts: ["crates/onnx/graphs/NOTICE.md"] },
];

/** Crates published without their license. A path with a `:` is inside another crate. */
const MISSING_TEXTS = {
  "alloc-stdlib": ["alloc-no-stdlib:LICENSE"],
  dlopen2: ["tools/licenses/texts/dlopen2.txt"],
  "webview2-com": ["tools/licenses/texts/webview2-rs.txt"],
  "webview2-com-sys": ["tools/licenses/texts/webview2-rs.txt"],
  // whisper.cpp is inside, with a license of its own.
  "whisper-rs-sys": ["whisper-rs:LICENSE", "whisper-rs-sys:whisper.cpp/LICENSE"],
};

const LICENSE_FILE = /^(licen[cs]e|unlicen[cs]e|copying|copyright|notice)([-._].*)?$/i;

const problems = [];
const cargo = (...args) => execFileSync("cargo", args, { cwd: REPO, encoding: "utf8", maxBuffer: 1 << 28 });
const read = (file) => readFileSync(file, "utf8").replace(/\r\n/g, "\n").trim();

/** The crates compiled into the application for this system: not the ones that only build or test
 *  it, nor the macros, which run in the compiler. */
function crates() {
  // Tauri names the system it builds for.
  const target = process.env.TAURI_ENV_TARGET_TRIPLE ?? /^host: (.+)$/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
  const { packages } = JSON.parse(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", target));
  const known = new Map(packages.map((crate) => [`${crate.name} v${crate.version}`, crate]));
  const tree = cargo(
    "tree", "--locked", "--package", APPLICATION, "--target", target,
    "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
  );
  const names = new Set(tree.split("\n").map((line) => line.split(" ").slice(0, 2).join(" ").trim()).filter(Boolean));
  return [...names]
    .map((name) => known.get(name) ?? fail(`cargo does not say what ${name} is`))
    // Those without a source are ours.
    .filter((crate) => crate?.source)
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** What npm installs for the interface to run. The bundle holds some of them. */
function packages() {
  const lock = JSON.parse(readFileSync(path.join(REPO, "web", "package-lock.json"), "utf8"));
  return Object.entries(lock.packages)
    .filter(([where, { dev, optional }]) => where && !dev && !optional)
    .map(([where, { version, license }]) => ({ name: where.split("node_modules/").pop(), version, license }));
}

function fail(problem) {
  problems.push(problem);
  return undefined;
}

function judge(name, license) {
  if (!license) fail(`${name} does not say its license`);
  else if (!chosen(license)) fail(`${name} is ${license}: not known to be compatible with GPL-3.0-or-later`);
}

function textsOf(crate, all) {
  const inCrate = (name) => path.dirname(all.find((other) => other.name === name)?.manifest_path ?? fail(`${name} is not in the application`) ?? "");
  const missing = MISSING_TEXTS[crate.name];
  if (missing) {
    return missing.map((text) => {
      const [name, file] = text.split(":");
      return read(file ? path.join(inCrate(name), file) : path.join(REPO, text));
    });
  }
  const folder = path.dirname(crate.manifest_path);
  const files = readdirSync(folder, { withFileTypes: true }).filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name));
  if (files.length === 0) fail(`${crate.name} ${crate.version} comes without the text of its license: add it to MISSING_TEXTS`);
  return files.map((file) => read(path.join(folder, file.name)));
}

/** Each text once, after the names of the crates that use it: hundreds share a few. */
function cratesSection(all) {
  const texts = new Map();
  for (const crate of all) {
    for (const text of textsOf(crate, all)) {
      const key = text.replace(/\s+/g, " ");
      const entry = texts.get(key) ?? { text, names: new Set() };
      texts.set(key, entry);
      entry.names.add(`${crate.name} ${crate.version}`);
    }
  }
  const list = all.map(({ name, version, license, repository }) => `${name} ${version} — ${license}${repository ? ` — ${repository}` : ""}`);
  const groups = [...texts.values()].map(({ names, text }) => `${wrapped([...names].join(", "))}\n\n${text}`);
  return [`RUST CRATES\n\n${list.join("\n")}`, ...groups];
}

function wrapped(text, width = 78) {
  const lines = [""];
  for (const word of text.split(" ")) {
    if (lines.at(-1).length + word.length >= width) lines.push("");
    lines[lines.length - 1] += `${lines.at(-1) && " "}${word}`;
  }
  return lines.join("\n");
}

const compiled = crates();
for (const { name, version, license } of [...compiled, ...packages()]) judge(`${name} ${version}`, license);
const others = OTHERS.filter(({ name, license, of }) => {
  if (license) judge(name, license);
  if (!of) return true;
  const [crate, version] = of.split(" ");
  const brings = compiled.find((other) => other.name === crate);
  if (brings && brings.version !== version) fail(`${name}: its texts are those of ${of}, and ${brings.version} is compiled`);
  // Not every system has them all.
  return brings;
});
const ofCrates = cratesSection(compiled);

if (!process.argv.includes("--check") && problems.length === 0) {
  if (!existsSync(OUTPUT)) fail(`there is no ${path.relative(REPO, OUTPUT)}: run \`npm run build\` in web/ first`);
  else {
    const MARK = "THE INTERFACE\n\n";
    // Run twice over the same build, it keeps what vite.config.ts wrote.
    const interfacePart = read(OUTPUT).split(MARK).pop();
    const ofOthers = others.map(({ name, license, texts }) => {
      const title = license ? `${name} — ${license}` : name;
      return `${title}\n\n${texts.map((file) => read(path.join(REPO, file))).join("\n\n")}`;
    });
    const parts = [read(path.join(REPO, "THIRD-PARTY-NOTICES.md")), ...ofOthers, ...ofCrates, MARK + interfacePart];
    writeFileSync(OUTPUT, `${parts.join(RULE)}\n`);
    console.log(`${compiled.length} crates, ${(readFileSync(OUTPUT).length / 1024).toFixed(0)} KB in ${path.relative(REPO, OUTPUT)}`);
  }
}
for (const problem of problems) console.error(problem);
process.exitCode = problems.length ? 1 : 0;
