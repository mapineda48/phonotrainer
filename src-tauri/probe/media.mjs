// Measures how the real window plays and seeks one-hour recordings through the media protocol.
//
//   node src-tauri/probe/media.mjs --media <folder> --out <folder> [--cap <bytes>] [--loopback]
//
// --cap changes how much one response carries. --loopback serves the same files from a plain
// HTTP server instead, to tell what the protocol costs from what decoding costs.
// Prints a table and writes media-<variant>.json to the output folder.

import { createReadStream, readdirSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";

import { launch, options, sleep } from "./app.mjs";
import { FPS, JOBS } from "./samples.mjs";

const args = options({ cap: { type: "string" }, loopback: { type: "boolean", default: false }, seeks: { type: "string", default: "50" } });
const SEEKS = Number(args.seeks);
const variant = args.loopback ? "loopback" : `cap-${args.cap ?? "default"}`;

const RECORDINGS = [
  { name: "WAV 16 kHz mono", tag: "audio", path: `${JOBS.long}/mix` },
  { name: "MP3", tag: "audio", path: `${JOBS.mp3}/original` },
  { name: "MP4 720p", tag: "video", path: `${JOBS.long}/original` },
  { name: "MP4, index last", tag: "video", path: `${JOBS.tail}/original` },
  { name: "WebM VP9/Opus", tag: "video", path: `${JOBS.webm}/original` },
];

/* ---- functions that run inside the page ---------------------------------------------- */

async function openMedia(tag, src, cors) {
  window.probe?.element.remove();
  const element = document.createElement(tag);
  if (cors) element.crossOrigin = "anonymous";
  element.preload = "auto";
  element.style.cssText = "position:fixed;right:0;bottom:0;width:320px;z-index:99999";
  window.probe = { element, stalls: 0 };
  element.addEventListener("waiting", () => (window.probe.stalls += 1));
  const started = performance.now();
  const loaded = new Promise((resolve, reject) => {
    element.addEventListener("loadedmetadata", resolve, { once: true });
    element.addEventListener("error", () => reject(new Error(`media error ${element.error?.code}: ${element.error?.message}`)), { once: true });
  });
  element.src = src;
  document.body.append(element);
  await loaded;
  const metadataMs = performance.now() - started;
  if (element.readyState < 3) await new Promise((resolve) => element.addEventListener("canplay", resolve, { once: true }));
  return { metadataMs, canPlayMs: performance.now() - started, duration: element.duration };
}

/** Seek to each time; the time to `seeked`, and how far from it the element says it is. */
async function seekAll(times) {
  const { element } = window.probe;
  const results = [];
  for (const time of times) {
    const started = performance.now();
    const seeked = new Promise((resolve, reject) => {
      element.addEventListener("seeked", resolve, { once: true });
      setTimeout(() => reject(new Error(`no "seeked" at ${time}`)), 30_000);
    });
    element.currentTime = time;
    await seeked;
    results.push({ ms: performance.now() - started, off: Math.abs(element.currentTime - time) });
  }
  return results;
}

/** The time written in the picture after seeking to each time: strips of 20 bits (samples.mjs). */
async function picturesAt(times, fps) {
  const { element } = window.probe;
  const canvas = document.createElement("canvas");
  canvas.width = element.videoWidth;
  canvas.height = 40;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const block = element.videoWidth / 20;
  const found = [];
  for (const time of times) {
    const seeked = new Promise((resolve) => element.addEventListener("seeked", resolve, { once: true }));
    element.currentTime = time;
    await seeked;
    context.drawImage(element, 0, 0);
    let frame = 0;
    for (let bit = 0; bit < 20; bit += 1) {
      if (context.getImageData(Math.round((bit + 0.5) * block), 20, 1, 1).data[0] > 127) frame += 2 ** bit;
    }
    found.push(frame / fps);
  }
  return found;
}

/** The second written in the sound (two tones) after seeking to the middle of each second. */
async function soundsAt(times) {
  const { element } = window.probe;
  const context = new AudioContext({ sampleRate: 16_000 });
  const analyser = new AnalyserNode(context, { fftSize: 4096, smoothingTimeConstant: 0 });
  context.createMediaElementSource(element).connect(analyser);
  await context.resume();
  const bins = new Float32Array(analyser.frequencyBinCount);
  const loudest = (from, to) => {
    let best = 0;
    for (let bin = Math.floor((from * 4096) / 16_000); bin <= (to * 4096) / 16_000; bin += 1) if (bins[bin] > bins[best] || !best) best = bin;
    return (best * 16_000) / 4096;
  };
  const found = [];
  for (const time of times) {
    const second = Math.floor(time);
    const seeked = new Promise((resolve) => element.addEventListener("seeked", resolve, { once: true }));
    element.currentTime = second + 0.1;
    await seeked;
    await element.play();
    // The analyser hears the last 256 ms, which must be inside the second.
    while (element.currentTime < second + 0.55) await new Promise((resolve) => setTimeout(resolve, 5));
    analyser.getFloatFrequencyData(bins);
    element.pause();
    found.push(Math.round((loudest(450, 3600) - 500) / 50) * 60 + Math.round((loudest(3900, 7100) - 4000) / 50));
  }
  await context.close();
  return found;
}

/** Loop a span the way PlayerProvider does, for `seconds`; when each round ended. */
async function loopSpan(start, end, seconds) {
  const { element } = window.probe;
  element.currentTime = start;
  await element.play();
  window.probe.stalls = 0;
  const rounds = [];
  let overshoot = 0;
  let last = performance.now();
  const until = last + seconds * 1000;
  await new Promise((resolve) => {
    const tick = () => {
      const now = element.currentTime;
      if (now >= end - 0.015) {
        overshoot = Math.max(overshoot, now - end);
        element.currentTime = start;
        rounds.push(performance.now() - last);
        last = performance.now();
      }
      if (performance.now() < until) requestAnimationFrame(tick);
      else resolve();
    };
    requestAnimationFrame(tick);
  });
  element.pause();
  return { rounds, overshoot, stalls: window.probe.stalls };
}

async function playAt(rate, from, seconds) {
  const { element } = window.probe;
  element.currentTime = from;
  element.playbackRate = rate;
  await element.play();
  await new Promise((resolve) => setTimeout(resolve, 300));
  window.probe.stalls = 0;
  const [wall, media] = [performance.now(), element.currentTime];
  await new Promise((resolve) => setTimeout(resolve, seconds * 1000));
  const measured = (element.currentTime - media) / ((performance.now() - wall) / 1000);
  element.pause();
  element.playbackRate = 1;
  return { rate: measured, stalls: window.probe.stalls };
}

async function readInRanges(url, step) {
  const started = performance.now();
  let next = 0;
  let size = Infinity;
  let requests = 0;
  while (next < size) {
    const response = await fetch(url, { headers: { Range: `bytes=${next}-${next + step - 1}` } });
    if (response.status !== 206) throw new Error(`${response.status}`);
    size = Number(response.headers.get("Content-Range").split("/")[1]);
    next += (await response.arrayBuffer()).byteLength;
    requests += 1;
  }
  return { bytes: next, requests, ms: performance.now() - started };
}

/* ---- the run ------------------------------------------------------------------------- */

/** The same numbers on every run, so variants are compared on the same seeks. */
function random(seed) {
  let state = seed;
  return () => {
    state = (state * 48271) % 2147483647;
    return state / 2147483647;
  };
}

function loopbackServer(folder) {
  const names = { mix: "audio", original: "media" };
  const types = { ".wav": "audio/wav", ".mp3": "audio/mpeg", ".mp4": "video/mp4", ".webm": "video/webm" };
  const served = { requests: 0, bytes: 0 };
  const server = createServer((request, response) => {
    const [, job, track] = request.url.split("/");
    const name = readdirSync(path.join(folder, job)).find((file) => path.parse(file).name === names[track]);
    const file = path.join(folder, job, name);
    const { size } = statSync(file);
    const [, first, last] = /bytes=(\d+)-(\d*)/.exec(request.headers.range ?? "bytes=0-");
    const [start, end] = [Number(first), last ? Math.min(Number(last), size - 1) : size - 1];
    response.writeHead(206, {
      "Accept-Ranges": "bytes",
      "Access-Control-Allow-Origin": "*",
      "Access-Control-Expose-Headers": "Content-Range",
      "Content-Length": end - start + 1,
      "Content-Range": `bytes ${start}-${end}/${size}`,
      "Content-Type": types[path.extname(file)],
    });
    served.requests += 1;
    createReadStream(file, { start, end }).on("data", (chunk) => (served.bytes += chunk.length)).on("error", () => undefined).pipe(response);
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve({
    base: `http://127.0.0.1:${server.address().port}/`,
    close: () => { server.closeAllConnections(); server.close(); },
    take: () => { const now = { ...served }; Object.assign(served, { requests: 0, bytes: 0 }); return now; },
  })));
}

const quantile = (values, q) => values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(q * values.length))];
const round = (value, digits = 0) => Number(value.toFixed(digits));
const MB = 1024 * 1024;

const loopback = args.loopback ? await loopbackServer(args.media) : null;
const app = await launch({ ...args, bypassCsp: args.loopback });
const results = { variant, recordings: {} };
try {
  await sleep(1500);
  if (loopback) await app.open("/");
  results.userAgent = await app.evaluate(() => navigator.userAgent);
  const base = loopback?.base ?? (await app.evaluate(() => window.__TAURI_INTERNALS__.convertFileSrc("", "media")));
  const traffic = () => {
    const { requests, bytes } = loopback ? loopback.take() : app.mediaLog();
    return { requests, mb: round(bytes / MB, 1) };
  };
  results.memoryAtStart = await app.memory();

  for (const { name, tag, path: track } of RECORDINGS) {
    const next = random(20261224);
    const src = base + track;
    traffic();
    const before = await app.memory();
    const opened = await app.evaluate(openMedia, tag, src, false);
    const opening = traffic();
    const times = Array.from({ length: SEEKS }, () => round(next() * (opened.duration - 2), 3));
    const seeks = await app.evaluate(seekAll, times);
    const seeking = traffic();
    const loops = await app.evaluate(loopSpan, 1800.4, 1800.6, 10);
    const looping = traffic();
    const slow = await app.evaluate(playAt, 0.5, 1200, 4);
    const afterUse = await app.memory();

    // Where it really is, by content: another element, because reading it needs CORS.
    await app.evaluate(openMedia, tag, src, true);
    const found = await app.evaluate(...(tag === "video" ? [picturesAt, times, FPS] : [soundsAt, times]));
    const wrong = times.filter((time, i) => (tag === "video" ? Math.abs(found[i] - time) > 1.5 / FPS : found[i] !== Math.floor(time)));
    traffic();

    const ms = seeks.map((seek) => seek.ms);
    results.recordings[name] = {
      metadataMs: round(opened.metadataMs),
      canPlayMs: round(opened.canPlayMs),
      duration: opened.duration,
      opening,
      seek: { median: round(quantile(ms, 0.5)), p95: round(quantile(ms, 0.95)), max: round(Math.max(...ms)), ...seeking },
      reportedOffMax: Math.max(...seeks.map((seek) => seek.off)),
      wrongContent: wrong.length,
      wrongAt: wrong.slice(0, 5).map((time) => [time, found[times.indexOf(time)]]),
      loop: {
        rounds: loops.rounds.length - 1,
        medianMs: round(quantile(loops.rounds.slice(1), 0.5)),
        maxMs: round(Math.max(...loops.rounds.slice(1))),
        overshootMs: round(loops.overshoot * 1000),
        stalls: loops.stalls,
        ...looping,
      },
      halfSpeed: { rate: round(slow.rate, 3), stalls: slow.stalls },
      memory: { before: before.total, after: afterUse.total },
    };
    console.log(name, JSON.stringify(results.recordings[name], null, 1));
  }

  // The waveform needs every sample of the WAV, which no single response gives.
  results.wholeWav = await app.evaluate(readInRanges, `${base}${JOBS.long}/mix`, MB);
  await app.evaluate(() => { window.probe.element.removeAttribute("src"); window.probe.element.load(); window.probe.element.remove(); });

  // Memory growth: 500 more seeks in the largest file, then 60 s at 8x (8 minutes of video).
  await app.evaluate(openMedia, "video", `${base}${JOBS.long}/original`, false);
  results.growth = [await app.memory()];
  const next = random(7);
  for (let batch = 0; batch < 5; batch += 1) {
    await app.evaluate(seekAll, Array.from({ length: 100 }, () => next() * 3590));
    results.growth.push(await app.memory());
  }
  results.fast = await app.evaluate(playAt, 8, 600, 60);
  results.growth.push(await app.memory());
  results.growthTraffic = traffic();
  await app.evaluate(() => { window.probe.element.removeAttribute("src"); window.probe.element.load(); window.probe.element.remove(); });
  await sleep(5000);
  results.memoryAtEnd = await app.memory();
  results.problems = app.problems();
} finally {
  results.exit = await app.close();
  loopback?.close();
}
writeFileSync(path.join(args.out, `media-${variant}.json`), JSON.stringify(results, null, 2));
const { recordings, ...rest } = results;
console.log(JSON.stringify(rest, null, 1));
console.table(Object.fromEntries(Object.entries(recordings).map(([name, r]) => [name, {
  metadata: r.metadataMs, "seek p50": r.seek.median, "seek p95": r.seek.p95, "seek max": r.seek.max, wrong: r.wrongContent,
  "MB / 50 seeks": r.seek.mb, "loop ms": r.loop.medianMs, "loop max": r.loop.maxMs, "0.5x": r.halfSpeed.rate, "MB before": r.memory.before, "MB after": r.memory.after,
}])));
