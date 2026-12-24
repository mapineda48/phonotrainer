// Writes the sample files the probe build serves: one hour of each format, whose sound and
// picture say where in the recording they are, so a seek can be checked by content.
//
//   node src-tauri/probe/make-media.mjs <folder> [minutes]
//
// Sound: every second is a pair of tones, 500 + 50·minute Hz and 4000 + 50·second Hz.
// Picture: a strip of 20 blocks on top holds the frame number in binary, lowest bit first.
// Needs ffmpeg on the PATH. Files already there are kept.

import { spawnSync } from "node:child_process";
import { closeSync, existsSync, mkdirSync, openSync, renameSync, writeSync } from "node:fs";
import path from "node:path";

import { FPS, JOBS, RATE } from "./samples.mjs";

const [folder, minutes = "60"] = process.argv.slice(2);
if (!folder) {
  console.error("usage: node make-media.mjs <folder> [minutes]");
  process.exit(2);
}
const seconds = Number(minutes) * 60;

function make(job, name, write) {
  const target = path.join(folder, JOBS[job], name);
  if (existsSync(target)) return target;
  mkdirSync(path.dirname(target), { recursive: true });
  const partial = path.join(path.dirname(target), `partial-${name}`);
  const started = Date.now();
  write(partial);
  renameSync(partial, target);
  console.log(`${target} (${Math.round((Date.now() - started) / 1000)} s)`);
  return target;
}

function ffmpeg(...args) {
  const { status } = spawnSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], { stdio: "inherit" });
  if (status !== 0) throw new Error(`ffmpeg failed: ${args.join(" ")}`);
}

function writeWav(file) {
  const samples = seconds * RATE;
  const header = Buffer.alloc(44);
  header.write("RIFF", 0);
  header.writeUInt32LE(36 + samples * 2, 4);
  header.write("WAVEfmt ", 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20); // PCM
  header.writeUInt16LE(1, 22); // mono
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write("data", 36);
  header.writeUInt32LE(samples * 2, 40);
  const out = openSync(file, "w");
  writeSync(out, header);
  const block = new Int16Array(RATE);
  for (let second = 0; second < seconds; second += 1) {
    const low = 500 + 50 * Math.floor(second / 60);
    const high = 4000 + 50 * (second % 60);
    for (let i = 0; i < RATE; i += 1) {
      const t = (2 * Math.PI * i) / RATE;
      block[i] = 8000 * (Math.sin(low * t) + Math.sin(high * t));
    }
    writeSync(out, Buffer.from(block.buffer));
  }
  closeSync(out);
}

/** The test pattern with the frame number on top. */
const picture = (size, stripHeight) => [
  "-f", "lavfi", "-i", `testsrc2=size=${size}:rate=${FPS}:duration=${seconds}`,
  "-f", "lavfi", "-i",
  `color=black:size=20x2:rate=${FPS}:duration=${seconds},format=gray,` +
    `geq=lum='255*mod(floor(N/pow(2,X)),2)',scale=${size.split("x")[0]}:${stripHeight}:flags=neighbor`,
];
const overlay = ["-filter_complex", "[0][1]overlay=0:0,format=yuv420p[v]", "-map", "[v]", "-map", "2:a"];

const wav = make("long", "audio.wav", writeWav);
make("mp3", "media.mp3", (file) => ffmpeg("-i", wav, "-c:a", "libmp3lame", "-q:a", "4", "-ar", "44100", file));
const mp4 = make("long", "media.mp4", (file) =>
  ffmpeg(...picture("1280x720", 40), "-i", wav, ...overlay,
    "-c:v", "libx264", "-preset", "veryfast", "-b:v", "2000k", "-g", String(FPS * 5),
    "-c:a", "aac", "-b:a", "128k", "-ar", "44100", "-movflags", "+faststart", file));
// The index at the end, as a muxer leaves it by default: the player must fetch the tail first.
make("tail", "media.mp4", (file) => ffmpeg("-i", mp4, "-c", "copy", file));
make("webm", "media.webm", (file) =>
  ffmpeg(...picture("854x480", 40), "-i", wav, ...overlay,
    "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-row-mt", "1", "-threads", "8",
    "-b:v", "1000k", "-g", String(FPS * 5), "-c:a", "libopus", "-b:a", "96k", file));
