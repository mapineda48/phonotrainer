// A learner's round through the library, in the real window: add clips, watch them being
// analyzed, study one, cancel, delete, close the application and come back.
//
//   node src-tauri/probe/library.mjs --parity <folder> --clips <folder> --out <folder>
//
// --parity is what tools/parity recorded: the engines of the probe build replay it. Every step
// is a click of the mouse, but for the dialogs of the system, whose answer is written to a file,
// and for dropping, which starts in Rust. Stops at the first thing that is not as it should be.

import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

import { launch, options, sleep } from "./app.mjs";

const args = options({ parity: { type: "string" }, clips: { type: "string" }, pace: { type: "string", default: "2500" } });
const data = path.resolve(args.out, "data");
const library = path.join(data, "library");
const choice = path.resolve(args.out, "choice.txt");
const outside = path.resolve(args.out, "outside");
const clip = (name) => path.resolve(args.clips, `${name}.wav`);
rmSync(data, { recursive: true, force: true });

const start = (again) =>
  launch({
    ...args,
    again,
    env: {
      PHONOTRAINER_PROBE_REPLAY: path.resolve(args.parity),
      PHONOTRAINER_PROBE_PACE: args.pace,
      PHONOTRAINER_PROBE_CHOICE: choice,
    },
  });

const report = { steps: [], problems: [] };
let app;
let shots = 0;
const done = async (step, picture = false) => {
  report.steps.push(step);
  report.problems.push(...app.problems());
  if (!picture) return;
  shots += 1;
  await sleep(250);
  await app.screenshot(path.join(args.out, `library-${String(shots).padStart(2, "0")}.png`));
};
const check = (what, right) => {
  if (!right) throw new Error(`not as it should be: ${what}`);
};
const choose = (file) => writeFileSync(choice, file);
const records = () =>
  Object.fromEntries(
    readdirSync(library)
      .filter((name) => existsSync(path.join(library, name, "job.json")))
      .map((name) => JSON.parse(readFileSync(path.join(library, name, "job.json"), "utf8")))
      .map((record) => [record.source, record]),
  );
const folderOf = (source) => {
  const found = readdirSync(library).find((name) => {
    const file = path.join(library, name, "job.json");
    return existsSync(file) && JSON.parse(readFileSync(file, "utf8")).source === source;
  });
  return found && path.join(library, found);
};
const addFile = async (name, { separate = false } = {}) => {
  await app.click("New analysis");
  choose(clip(name));
  await app.click("Choose a file…");
  await app.see(`Chosen: ${name}.wav`);
  if (!separate) await app.evaluate(() => document.querySelector("input[role=switch]").click());
};

try {
  app = await start(false);
  await app.evaluate(() => window.localStorage.setItem("phonotrainer:tour", "dismissed"));
  await app.open("/");
  await app.see("Your library is empty");
  await done("an empty library", true);

  await addFile("music_mix", { separate: true });
  await done("a file is chosen", true);
  await app.click("Start analysis");
  await app.see("Separate the dialogue — in progress");
  await done("the analysis runs", true);

  await app.click("Back to the library");
  await addFile("es_contractions");
  await app.click("Start analysis");
  await app.see("Next in line");
  await app.click("Back to the library");
  await addFile("es_numerals");
  await app.click("Start analysis");
  await app.click("Back to the library");
  await app.see("behind 1 other");
  await done("one runs and two wait", true);

  await app.click("More actions for es_contractions.wav");
  await app.click("Cancel the analysis");
  await app.see("Cancelled");
  await done("a waiting one is cancelled", true);

  await app.waitUntil("the first analysis", () => records()["music_mix.wav"].status === "done", 60);
  await app.click("music_mix.wav", "span[title]");
  await app.see("Pick a word to study");
  await done("the analysis is open", true);
  report.played = await app.evaluate(async () => {
    const word = [...document.querySelectorAll("button[aria-pressed]")].find((b) => b.textContent.trim().startsWith("newspaper"));
    const audio = document.querySelector('[data-testid="player-audio"]');
    let started = 0;
    audio.addEventListener("playing", () => (started += 1));
    word.click();
    const heard = [];
    for (let i = 0; i < 40; i += 1) {
      if (audio.currentTime > 0) heard.push(audio.currentTime);
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    return {
      word: word.textContent.trim(), track: new URL(audio.src).pathname.split("/").pop(), started,
      from: Math.min(...heard), to: Math.max(...heard), duration: audio.duration, error: audio.error?.message ?? null,
    };
  });
  check("a word sounds", report.played.to > report.played.from && !report.played.error);
  await done("a word plays", true);

  await app.click("More actions");
  await app.click("Open the report in the browser");
  const page = path.join(folderOf("music_mix.wav"), "report.html");
  await app.waitUntil("the report", () => existsSync(page));
  check("the report is of this analysis", readFileSync(page, "utf8").includes("<title>PhonoTrainer — music_mix.wav</title>"));
  await done("the report is written");

  await app.open("/");
  await app.waitUntil("the queue to be empty", () => records()["es_numerals.wav"].status === "done", 60);
  await addFile("joined_speakers");
  await app.click("Start analysis");
  await app.see("Extract the audio — in progress");
  await app.click("Cancel");
  await app.see("The analysis was cancelled");
  check("the record says so", records()["joined_speakers.wav"].status === "cancelled");
  await done("a running one is cancelled", true);

  await app.click("Back to the library");
  await app.click("New analysis");
  await app.click("YouTube link");
  await app.evaluate(() => document.querySelector("input[type=url]").focus());
  await app.type("https://example.com/blocked");
  await app.click("Start analysis");
  await app.see("You do not need to lower the protection");
  await done("a blocked tool explains itself", true);
  await app.click("Analyze another clip");

  await app.evaluate(() => window.__TAURI_INTERNALS__.invoke("probe_drop", { paths: [] }));
  await app.see("Drop a clip to analyze it");
  await done("a file is over the window", true);
  await app.evaluate((file) => window.__TAURI_INTERNALS__.invoke("probe_drop", { paths: [file] }), clip("es_assimilation"));
  await app.see("Chosen: es_assimilation.wav");
  await done("a file is dropped");

  // An analysis made elsewhere: the folder of the one that is ready, out of the library.
  rmSync(outside, { recursive: true, force: true });
  mkdirSync(outside);
  for (const file of ["analysis.json", "audio.wav"]) {
    writeFileSync(path.join(outside, file), readFileSync(path.join(folderOf("music_mix.wav"), file)));
  }
  await app.open("/");
  choose(outside);
  await app.click("Import results…");
  await app.see("Pick a word to study");
  await app.open("/");
  await app.see("imported");
  await done("results are imported", true);

  const gone = folderOf("es_contractions.wav");
  await app.click("More actions for es_contractions.wav");
  await app.click("Delete…");
  await app.see("This deletes the results");
  await done("deleting asks first", true);
  await app.click("Delete");
  await app.notSee("es_contractions.wav");
  await app.waitUntil("its folder to go", () => !existsSync(gone));
  await done("a deleted one leaves nothing");

  await app.open("/settings");
  await app.see("Library folder");
  await app.evaluate(() => [...document.querySelectorAll("h2")].find((h) => h.textContent === "Library folder").scrollIntoView());
  await done("the settings", true);
  const other = path.resolve(args.out, "other");
  rmSync(other, { recursive: true, force: true });
  mkdirSync(other);
  choose(other);
  await app.click("Choose another folder…");
  await app.see("Go back to the usual one");
  choose(path.resolve(args.clips));
  await app.click("Choose another folder…");
  await app.see("That folder has other things in it");
  await done("a folder that is no library is refused", true);
  await app.click("Library", "nav a");
  await app.see("Your library is empty");
  await app.open("/settings");
  await app.click("Go back to the usual one");
  await app.notSee("Go back to the usual one");
  await app.open("/");
  await app.see("music_mix.wav");
  await done("another library, and back");

  report.exit = await app.close();
  check("it closes by itself", report.exit === 0);
  app = await start(true);
  await app.see("Continue where you left off");
  await done("the application comes back", true);

  await app.click("More actions for joined_speakers.wav");
  await app.click("Run it again");
  await app.waitUntil("one that runs", () => Object.values(records()).some((record) => record.status === "running"));
  await app.kill();
  app = await start(true);
  await app.see("What went wrong");
  await done("after a crash", true);
  check("the crash has its code", Object.values(records()).some((record) => record.error_code === "interrupted"));

  // The newest of the two is the one that was imported, whose folder is not the library's.
  await app.click("More actions for music_mix.wav");
  await app.click("Remove from the list…");
  await app.see("stays on disk");
  await app.click("Remove");
  await app.notSee("imported");
  check("what was imported stays", existsSync(path.join(outside, "analysis.json")));
  await app.click("More actions for music_mix.wav");
  await app.click("Delete…");
  await app.click("Delete");
  await app.waitUntil("the finished one to go", () => folderOf("music_mix.wav") === undefined);
  await done("a finished one is deleted", true);
  report.log = app.log().split("\n").filter((line) => /WARN|ERROR/.test(line));
} catch (error) {
  report.failed = error.message;
  await app?.screenshot(path.join(args.out, "library-failed.png")).catch(() => undefined);
  report.log = app?.log().split("\n").slice(-30);
  process.exitCode = 1;
} finally {
  report.lastExit = await app?.close();
}
writeFileSync(path.join(args.out, "library.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
