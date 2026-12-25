// The first evening of somebody new, with the real engines: a component is missing, it is
// installed from the page that says so, and a clip is analyzed and studied.
//
//   node src-tauri/probe/engines.mjs --components <folder> --clip <file> --word <word> --out <folder>
//
// --components is a folder filled by `phonotrainer install`. Its files are linked, not copied, but
// for the voice detector, which is left out so that there is something to download (1 MB).

import { existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

import { launch, options } from "./app.mjs";

const args = options({ components: { type: "string" }, clip: { type: "string" }, word: { type: "string" } });
const data = path.resolve(args.out, "data");
const library = path.join(data, "library");
const choice = path.resolve(args.out, "choice.txt");
const LEFT_OUT = "ggml-silero-v6.2.0.bin";

rmSync(data, { recursive: true, force: true });
for (const entry of readdirSync(args.components, { recursive: true, withFileTypes: true })) {
  if (!entry.isFile() || entry.name === LEFT_OUT || entry.name.endsWith(".lock")) continue;
  const from = path.join(entry.parentPath, entry.name);
  const to = path.join(data, "components", path.relative(args.components, from));
  mkdirSync(path.dirname(to), { recursive: true });
  linkSync(from, to);
}

const report = { steps: [], problems: [], memory: {} };
let app;
const done = async (step) => {
  report.steps.push(step);
  report.problems.push(...app.problems());
  await app.screenshot(path.join(args.out, `engines-${report.steps.length}.png`));
};

try {
  app = await launch({ ...args, env: { PHONOTRAINER_PROBE_CHOICE: choice } });
  await app.evaluate(() => window.localStorage.setItem("phonotrainer:tour", "dismissed"));
  await app.open("/");
  await app.see("Your library is empty");
  report.memory.idle = await app.memory();

  await app.click("New analysis");
  writeFileSync(choice, path.resolve(args.clip));
  await app.click("Choose a file…");
  await app.see(`Chosen: ${path.basename(args.clip)}`);
  await app.click("Start analysis");
  await app.see("Silero VAD");
  await done("a component is missing");

  await app.click("Install Silero VAD");
  await app.waitUntil("the component", () => app.evaluate(() => document.body.innerText.includes("Everything is installed")), 300);
  await done("it is installed");

  const begin = Date.now();
  await app.click("Start analysis");
  const record = () => {
    const folder = readdirSync(library).find((name) => existsSync(path.join(library, name, "job.json")));
    return folder ? JSON.parse(readFileSync(path.join(library, folder, "job.json"), "utf8")) : {};
  };
  const stages = new Set();
  await app.waitUntil("the analysis", () => {
    const { status, stage } = record();
    if (stage) stages.add(stage);
    return status === "done" || status === "error";
  }, 1800);
  report.seconds = (Date.now() - begin) / 1000;
  report.stages = [...stages];
  report.record = record();
  if (report.record.status !== "done") throw new Error("the analysis failed");
  report.memory.analyzed = await app.memory();

  await app.open("/");
  await app.click(path.basename(args.clip), "span[title]");
  await app.see("Pick a word to study");
  await app.evaluate((word) => {
    [...document.querySelectorAll("button[aria-pressed]")].find((b) => b.textContent.trim().startsWith(word)).click();
  }, args.word);
  await app.waitUntil("the word to sound", () =>
    app.evaluate(() => document.querySelector('[data-testid="player-audio"]').currentTime > 0));
  await done("a word is studied");
} catch (error) {
  report.failed = error.message;
  await app?.screenshot(path.join(args.out, "engines-failed.png")).catch(() => undefined);
  process.exitCode = 1;
} finally {
  report.log = app?.log().split("\n").filter((line) => /WARN|ERROR/.test(line)).slice(-30);
  report.exit = await app?.close();
  // With the engines loaded, ending is not trivial.
  if (report.exit !== 0) process.exitCode = 1;
}
writeFileSync(path.join(args.out, "engines.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
