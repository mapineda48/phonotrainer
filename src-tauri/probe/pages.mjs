// Opens the interface's pages in the real window, photographs them and lists what complained.
//
//   node src-tauri/probe/pages.mjs --media <folder> --out <folder>
//
// The endpoints that have no command yet are missing, so first it looks at the interface as it
// is, and then with the vocabulary every page needs (/api/reference) taken from the tests.
// It ends in an analysis of the one-hour sample, whose data this script makes up.

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { launch, options, sleep } from "./app.mjs";
import { JOBS } from "./samples.mjs";

const args = options();
const reference = readFileSync(
  path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../web/src/test/reference.full.json"), "utf8");

const PAGES = {
  library: "/",
  new: "/new",
  learn: "/learn",
  ipa: "/learn/ipa?symbol=%C9%BE",
  phenomenon: "/learn/flapping",
  practice: "/practice",
  insights: "/insights",
  settings: "/settings",
};

/* ---- a made-up analysis of the one-hour sample ---------------------------------------- */

const word = (text, start, ipa, phenomena = []) => ({
  word: text, start, end: start + 0.2, canonical_ipa: ipa, canonical_aligned: [[ipa[0], start, start + 0.1], [ipa[1], start + 0.1, start + 0.2]],
  realized_ipa: ipa, realized_aligned: [[ipa[0], start, start + 0.1], [ipa[1], start + 0.1, start + 0.2]], realized_raw_ipa: "",
  attracted_count: 0, diff_cost: 0, dict_ipa: ipa, oov: false, no_canonical: false, phenomena, low_confidence: false,
  boundary_link_next: false, boundary_link_type: null, lexical_form: null, lexical_expansion: null, alignment_fallback: false,
});
const segments = [0, 1800, 3590].map((start) => ({
  start, end: start + 2, text: "get it now",
  f0_stats: { mean: 120, range: 30, final_contour: "falling", range_st: 4, final_slope_st: -3, f0_floor: 75, f0_ceiling: 300 },
  f0_track: Array.from({ length: 100 }, (_, i) => [start + i / 50, 130 - i / 4]),
  emphasis_word_idx: 2, prominence: [0.3, 0.2, 0.9], word_classes: ["content", "function", "content"], intonation_units: [], rhythm: null,
  words: [word("get", start + 0.4, "ɡɛ", ["flapping"]), word("it", start + 0.7, "ɪt"), word("now", start + 1.1, "na")],
}));
const analysis = {
  meta: {
    source: "one-hour.mp4", duration: 3600, language: "en", phonotrainer_version: "0.2.0", rules_version: 3, phone_engine: "timit61",
    models: { asr: "small", phones: "timit61", alignment: "ctc" }, attraction: false, dialogue_separation: null, form_scoring: null,
    phone_cleanup: { normalized_phones: 0, attracted_phones: 0 },
  },
  segments,
  summary: { phenomena_counts: { flapping: 3 }, metrics: null },
};
const job = {
  id: JOBS.long, source: "one-hour.mp4", status: "done", options: {}, created: "2026-01-01T00:00:00", started: null, finished: null,
  error: null, imported: false, result_dir: "", percent: 100, last_message: null, has_analysis: true, has_audio: true,
  has_dialogue_audio: false, has_report: false, has_review: false, has_media: true, is_video: true, meta: analysis.meta,
  summary: { segments: 3, words: 9, duration: 3600, phenomena_counts: { flapping: 3 } }, progress: [],
};

/* ---- the run ---------------------------------------------------------------------------- */

const app = await launch(args);
const report = {};
const look = async (name) => {
  const text = await app.evaluate(() => document.body.innerText.replace(/\s+/g, " ").slice(0, 300));
  report[name] = { text, problems: [...new Set(app.problems())] };
  await app.screenshot(path.join(args.out, `page-${name}.png`));
};
try {
  await app.evaluate(() => {
    window.localStorage.setItem("phonotrainer:tour", "dismissed");
  });
  await sleep(2000);
  await look("as-it-is");

  report.bridge = await app.evaluate(async () => {
    const { invoke } = window.__TAURI_INTERNALS__;
    const outcome = (promise) => promise.then((value) => ({ value }), (error) => ({ error }));
    return {
      origin: window.location.origin,
      secureContext: window.isSecureContext,
      microphone: typeof navigator.mediaDevices?.getUserMedia,
      appInfo: await outcome(invoke("app_info")),
      commandError: await outcome(invoke("probe_jobs", { jobs: [] })),
      // Neither is in the capability: both must be refused.
      emit: await outcome(invoke("plugin:event|emit", { event: "jobs", payload: null })),
      title: await outcome(invoke("plugin:window|set_title", { label: "main", value: "x" })),
      // The policy must stop anything remote.
      remoteFetch: await outcome(fetch("https://example.com/").then((response) => response.status)),
    };
  });
  await app.evaluate(() => void (window.location.href = "https://example.com/"));
  await sleep(1500);
  report.bridge.afterLeaving = await app.evaluate(() => window.location.href);
  app.problems(); // the refusals just provoked

  await app.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/reference" }, { urlPattern: `*/api/jobs/${job.id}/analysis` }] });
  app.on("Fetch.requestPaused", ({ requestId, request }) =>
    app.send("Fetch.fulfillRequest", {
      requestId,
      responseCode: 200,
      responseHeaders: [{ name: "Content-Type", value: "application/json" }],
      body: Buffer.from(request.url.endsWith("reference") ? reference : JSON.stringify(analysis)).toString("base64"),
    }));
  for (const [name, route] of Object.entries(PAGES)) {
    await app.open(route);
    await sleep(2500);
    await look(name);
  }
  await app.evaluate(() => [...document.querySelectorAll("h2")].find((heading) => heading.textContent === "About").scrollIntoView());
  await sleep(500);
  await look("settings-end");

  await app.open(`/analysis/${job.id}`);
  await sleep(1000);
  await app.evaluate((jobs) => window.__TAURI_INTERNALS__.invoke("probe_jobs", { jobs }), [job]);
  await sleep(4000);
  await look("analysis");
  // Use it: open the video, loop a word half an hour in, at half speed.
  report.player = await app.evaluate(async () => {
    const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const button = (text, nth = 0) => [...document.querySelectorAll("button")].filter((b) => b.textContent.trim() === text)[nth];
    const audio = document.querySelector('[data-testid="player-audio"]');
    button("Video").click();
    button("Loop").click();
    button("get", 1).click(); // the word of the second phrase, at 30:00.4
    await wait(1500);
    const positions = [];
    for (let i = 0; i < 40; i += 1) {
      positions.push(audio.currentTime);
      await wait(50);
    }
    const video = document.querySelector("video");
    return {
      src: audio.src,
      duration: audio.duration,
      error: audio.error?.message ?? null,
      playing: !audio.paused,
      heardFrom: Math.min(...positions),
      heardTo: Math.max(...positions),
      video: { src: video?.src, at: video?.currentTime, width: video?.videoWidth, error: video?.error?.message ?? null },
    };
  });
  await look("analysis-playing");
  await app.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await sleep(500);
  await look("analysis-dark");
  report.log = app.log().split("\n").filter((line) => /WARN|ERROR/.test(line));
} finally {
  report.exit = await app.close();
}
writeFileSync(path.join(args.out, "pages.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
