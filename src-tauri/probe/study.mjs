// A learner's round through what is studied across analyses, in the real window: Insights,
// Learn, a practice session, a review that is saved and opened again, and takes compared with
// the clip through a microphone that plays a file.
//
//   node src-tauri/probe/study.mjs --parity <folder> --clips <folder> --out <folder>
//
// As library.mjs: the engines replay what tools/parity recorded, every step is a click of the
// mouse, and it stops at the first thing that is not as it should be.

import { existsSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

import { launch, options, sleep } from "./app.mjs";

const args = options({ parity: { type: "string" }, clips: { type: "string" } });
const data = path.resolve(args.out, "data");
const library = path.join(data, "library");
const choice = path.resolve(args.out, "choice.txt");
const silence = path.resolve(args.out, "silence.wav");
const clip = (name) => path.resolve(args.clips, `${name}.wav`);

/** One phrase and nothing else, so that a take of the whole file is a take of the phrase. */
const PHRASE = "ls_1272-135031-0018";
const CLIPS = ["es_contractions", "music_mix", PHRASE];

rmSync(data, { recursive: true, force: true });

/** `heard` is the file the microphone plays. The question for permission is left as it is: the
 *  application has to answer it. */
const start = (again, heard = clip(PHRASE)) =>
  launch({
    ...args,
    again,
    env: {
      PHONOTRAINER_PROBE_REPLAY: path.resolve(args.parity),
      PHONOTRAINER_PROBE_PACE: "0",
      PHONOTRAINER_PROBE_CHOICE: choice,
    },
    flags: [
      "--use-fake-device-for-media-stream",
      `--use-file-for-fake-audio-capture="${heard}"`,
      // the process of the sound may not read files otherwise
      "--disable-features=AudioServiceSandbox",
    ],
  });

const report = { steps: [], problems: [] };
let app;
let shots = 0;
const done = async (step, picture = false) => {
  report.steps.push(step);
  report.problems.push(...app.problems());
  if (!picture) return;
  shots += 1;
  await sleep(300);
  await app.screenshot(path.join(args.out, `study-${String(shots).padStart(2, "0")}.png`));
};
const check = (what, right) => {
  if (!right) throw new Error(`not as it should be: ${what}`);
};

const jobs = () =>
  readdirSync(library)
    .map((id) => path.join(library, id, "job.json"))
    .filter((file) => existsSync(file))
    .map((file) => JSON.parse(readFileSync(file, "utf8")));
const idOf = (name) => jobs().find((job) => job.source === `${name}.wav`).id;
const corpora = () => readdirSync(path.join(data, "corpus")).filter((name) => name.endsWith(".sqlite"));

/** Every file of the application but its log, with its size and when it was written. */
const files = () =>
  readdirSync(data, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => path.join(entry.parentPath, entry.name))
    .filter((file) => !file.startsWith(path.join(data, "logs")))
    .map((file) => `${path.relative(data, file)} ${statSync(file).size} ${statSync(file).mtimeMs}`)
    .join("\n");

/** A second of nothing, as 16-bit samples at 16 kHz. */
const writeSilence = () => {
  const wav = Buffer.alloc(44 + 32_000);
  wav.write("RIFF", 0);
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(16_000, 24);
  wav.writeUInt32LE(32_000, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(wav.length - 44, 40);
  writeFileSync(silence, wav);
};

const analyze = async (name) => {
  await app.open("/new");
  writeFileSync(choice, clip(name));
  await app.click("Choose a file…");
  await app.see(`Chosen: ${name}.wav`);
  await app.evaluate(() => document.querySelector("input[role=switch]").click());
  await app.click("Start analysis");
  await app.waitUntil(`${name} to be analyzed`, () =>
    jobs().some((job) => job.source === `${name}.wav` && job.status === "done"));
};

const text = (selector) => app.evaluate((s) => document.querySelector(s)?.innerText ?? null, selector);
/** The first control whose name starts so: some carry the key that also works them. */
const press = async (name) => {
  const full = await app.waitUntil(`“${name}…” to press`, () =>
    app.evaluate(
      (wanted) => [...document.querySelectorAll("button, [role=radio]")].find((e) => e.textContent.trim().startsWith(wanted) && !e.disabled)?.textContent.trim(),
      name,
    ));
  await app.click(full, "button, [role=radio]");
};

const openPhrase = async () => {
  await app.open(`/analysis/${idOf(PHRASE)}/w/0/0`);
  await app.waitUntil("the step of the lesson", () =>
    app.evaluate(() => {
      const step = [...document.querySelectorAll("article button[aria-expanded]")].find((b) => b.textContent.endsWith("Practice"));
      if (step?.ariaExpanded === "false") step.click();
      return Boolean(step);
    }));
  await app.click("the whole phrase", "label");
  await app.see("Record yourself");
};
const take = async (seconds) => {
  await press("Record");
  await app.waitUntil("the microphone to listen", () =>
    app.evaluate(() => [...document.querySelectorAll("button")].some((b) => b.textContent.trim().startsWith("Stop") && !b.textContent.includes("shadowing"))));
  await sleep(seconds * 1000);
  await press("Stop");
};

try {
  writeSilence();
  app = await start(false);
  await app.evaluate(() => window.localStorage.setItem("phonotrainer:tour", "dismissed"));
  await app.open("/insights");
  await app.see("Your corpus is empty");
  await app.open("/practice");
  await app.see("Nothing to practice yet");
  await done("nothing to study in an empty library", true);

  for (const name of CLIPS) await analyze(name);
  await app.open("/insights");
  await app.see("3 analyses of 3 recordings");
  await app.see("How reduced is what you hear");
  report.insights = await text("main");
  await done("insights of three analyses", true);

  await app.evaluate(() => document.querySelector("input[type=search]").focus());
  await app.type("to");
  await app.click("Search");
  await app.see("How “to” was said");
  await app.evaluate(() => [...document.querySelectorAll("h2, h3")].find((h) => h.textContent.includes("How “to” was said")).scrollIntoView());
  await done("how a word was said", true);
  await app.open("/insights?phenomenon=flapping");
  const lesson = await app.waitUntil("an occurrence to open", () =>
    app.evaluate(() => [...document.querySelectorAll("a")].map((a) => a.getAttribute("aria-label")).find((label) => label?.startsWith("Open “"))));
  await app.click(lesson);
  await app.click("Back to Insights");
  await app.see("3 analyses of 3 recordings");
  await done("an occurrence opens its lesson, and back");

  await app.open("/learn/linking");
  await app.see("How to hear it");
  await app.waitUntil("examples", () => app.evaluate(() => document.querySelectorAll('ul[aria-label^="Examples of"] li').length > 0));
  await done("a lesson has examples of the learner", true);

  for (const [width, height] of [[1280, 820], [1000, 760]]) {
    await app.size(width, height);
    await app.open("/learn/ipa");
    await app.see("Consonants");
    const hidden = await app.evaluate(() =>
      [...document.querySelectorAll("table")].map(({ parentElement: box }) => box.scrollWidth - box.clientWidth));
    check(`the charts are whole at ${width}: ${hidden}`, hidden.length === 3 && hidden.every((pixels) => pixels <= 0));
    await done(`the IPA chart at ${width}`, true);
  }
  await app.send("Emulation.clearDeviceMetricsOverride");
  await app.open("/learn/ipa?symbol=%C9%99");
  await app.see("In your clips");
  await done("a sound in the clips of the learner", true);

  await app.open("/practice");
  await app.click("Start practicing");
  report.practice = [];
  for (let question = 0; ; question += 1) {
    const kind = await app.waitUntil("a question", () => app.evaluate(() => document.querySelector("main h2")?.innerText));
    await press("Play");
    if (question === 0) await done("a question", true);
    await app.waitUntil("the options", () => app.evaluate(() => {
      const option = document.querySelector('[role=group][aria-labelledby] button:not([disabled])');
      option?.click();
      return Boolean(option);
    }));
    await app.see("Learn about");
    if (question === 0) await done("its answer", true);
    report.practice.push(kind);
    const last = await app.evaluate(() => [...document.querySelectorAll("button")].some((b) => b.textContent.trim() === "See your results"));
    await app.click(last ? "See your results" : "Next question");
    if (last) break;
  }
  await app.see("Session finished");
  await done("the session is over", true);

  const reviewed = idOf("es_contractions");
  const reviewFile = path.join(library, reviewed, "review.json");
  await app.open(`/analysis/${reviewed}`);
  await app.click("Review");
  await app.see("0/20 reviewed");
  for (const verdict of ["ok", "wrong", "unsure"]) {
    await app.evaluate((wanted) => {
      const words = [...document.querySelectorAll('ol[aria-label="Words to review"] > li')];
      const next = words.find((word) => !word.querySelector('[aria-checked="true"]'));
      [...next.querySelectorAll("[role=radio]")].find((option) => option.textContent.startsWith(wanted)).click();
    }, verdict);
  }
  await app.see("3/20 reviewed");
  await app.click("Save");
  await app.see("Saved: 1 ok · 1 wrong · 1 unsure");
  check("the review is on disk", JSON.parse(readFileSync(reviewFile, "utf8")).items.length === 3);
  await done("a review is saved", true);
  await app.open("/");
  await app.open(`/analysis/${reviewed}`);
  await app.click("Review");
  await app.see("3/20 reviewed");
  await app.see("Saved: 1 ok · 1 wrong · 1 unsure");
  await done("the review is opened again");

  const review = readFileSync(reviewFile);
  writeFileSync(reviewFile, "{ not a review");
  await app.open(`/analysis/${reviewed}`);
  await app.click("Review");
  await app.see("The review of this analysis could not be opened");
  check("it cannot be saved over", !(await app.evaluate(() => [...document.querySelectorAll("button")].some((b) => b.textContent.trim() === "Save"))));
  await done("a review that cannot be read says so", true);
  writeFileSync(reviewFile, review);
  await app.click("Try again");
  await app.see("3/20 reviewed");
  await done("and is opened once it can be read");

  await openPhrase();
  await app.waitUntil("the pitch of the clip", () => app.evaluate(() => document.querySelector("svg[role=img][aria-label]") !== null));
  await done("before recording", true);
  const before = files();
  await app.evaluate(() => [...document.querySelectorAll("label")].find((l) => l.textContent.includes("Play the original first")).querySelector("input").click());
  await take(2.3);
  await app.waitUntil("the comparison", () => app.evaluate(() => [...document.querySelectorAll("button")].some((b) => b.textContent.trim().startsWith("Alternate"))));
  report.comparison = await app.evaluate(() => {
    const panel = [...document.querySelectorAll("section")].find((s) => s.querySelector("h4")?.textContent === "Record yourself");
    panel.scrollIntoView();
    return panel.innerText;
  });
  await done("a take is compared", true);
  check("the take is nowhere on disk", files() === before);

  // The index is a copy: gone or damaged, it is made again.
  const [corpus] = corpora();
  report.exit = await app.close();
  check("it closes by itself", report.exit === 0);
  writeFileSync(path.join(data, "corpus", corpus), "this is no database");
  app = await start(true, silence);
  await app.open("/insights");
  await app.see("3 analyses of 3 recordings");
  check("there is one corpus", corpora().length === 1);
  await done("a damaged corpus is made again");

  await openPhrase();
  await take(1);
  await app.see("We couldn't hear a voice");
  await done("silence is not measured", true);

  await app.open("/");
  await app.click("More actions for music_mix.wav");
  await app.click("Delete…");
  await app.click("Delete");
  await app.notSee("music_mix.wav");
  await app.open("/insights");
  await app.see("2 analyses of 2 recordings");
  await done("a deleted analysis leaves the corpus", true);
  report.log = app.log().split("\n").filter((line) => /WARN|ERROR/.test(line));
} catch (error) {
  report.failed = error.message;
  report.problems.push(...(app?.problems() ?? []));
  await app?.screenshot(path.join(args.out, "study-failed.png")).catch(() => undefined);
  report.log = app?.log().split("\n").slice(-30);
  process.exitCode = 1;
} finally {
  report.lastExit = await app?.close();
}
writeFileSync(path.join(args.out, "study.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
