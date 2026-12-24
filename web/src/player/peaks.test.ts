import { afterEach, describe, expect, it, vi } from "vitest";

import { loadPeaks, readWavHeader } from "./peaks";

/** A 16-bit WAV with a LIST chunk of odd length before the samples, as ffmpeg may write. */
function wav(samples: number[], { channels = 1, format = 1 } = {}): ArrayBuffer {
  const extra = 5;
  const view = new DataView(new ArrayBuffer(12 + 24 + 8 + extra + 1 + 8 + samples.length * 2));
  const text = (at: number, value: string) => [...value].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF");
  view.setUint32(4, view.byteLength - 8, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, format, true);
  view.setUint16(22, channels, true);
  view.setUint32(24, 16_000, true);
  view.setUint16(34, 16, true);
  text(36, "LIST");
  view.setUint32(40, extra, true);
  text(50, "data");
  view.setUint32(54, samples.length * 2, true);
  samples.forEach((sample, i) => view.setInt16(58 + i * 2, sample, true));
  return view.buffer as ArrayBuffer;
}

/** Serves ranges of a file, never more than `cap` bytes at once. */
function serve(file: ArrayBuffer, cap = Infinity) {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (_url: string, init: { headers: { Range: string } }) => {
    asked.push(init.headers.Range);
    const [, first, last] = /^bytes=(\d+)-(\d+)$/.exec(init.headers.Range)!;
    const start = Number(first);
    if (start >= file.byteLength) return new Response(null, { status: 416 });
    const body = file.slice(start, Math.min(Number(last) + 1, start + cap));
    const range = `bytes ${start}-${start + body.byteLength - 1}/${file.byteLength}`;
    return new Response(body, { status: 206, headers: { "Content-Range": range } });
  });
  return asked;
}

const signal = new AbortController().signal;

afterEach(() => vi.unstubAllGlobals());

describe("loadPeaks", () => {
  it("gives the loudest sample of each bucket, relative to the loudest of all", async () => {
    serve(wav([10, -100, 0, 50, -200, 20, 0, 0]));
    expect([...(await loadPeaks("x", 4, signal))!]).toEqual([0.5, 0.25, 1, 0]);
  });

  it("reads on when an answer is shorter than asked, even in the middle of a sample", async () => {
    const asked = serve(wav([10, -100, 0, 50, -200, 20, 0, 0]), 61);
    // The header fits in the first 61 bytes; the samples then arrive in one answer.
    expect([...(await loadPeaks("x", 4, signal))!]).toEqual([0.5, 0.25, 1, 0]);
    expect(asked[0]).toBe("bytes=0-65535");

    const samples = Array.from({ length: 200 }, (_, i) => (i === 199 ? 100 : 50));
    const more = serve(wav(samples), 63);
    expect([...(await loadPeaks("x", 2, signal))!]).toEqual([0.5, 1]);
    expect(more.length).toBeGreaterThan(5);
  });

  it("looks at the first channel only", async () => {
    serve(wav([100, 999, 50, 999], { channels: 2 }));
    expect([...(await loadPeaks("x", 2, signal))!]).toEqual([1, 0.5]);
  });

  it("stops at the end of the file when the header promises more", async () => {
    const file = wav([10, 20, 30, 40]);
    new DataView(file).setUint32(54, 0xffffffff, true);
    serve(file);
    expect([...(await loadPeaks("x", 2, signal))!]).toEqual([0.5, 1]);
  });

  it("draws silence as silence", async () => {
    serve(wav([0, 0, 0, 0]));
    expect([...(await loadPeaks("x", 2, signal))!]).toEqual([0, 0]);
  });

  it("gives nothing for a file it does not read", async () => {
    expect(readWavHeader(new DataView(wav([1, 2], { format: 3 })))).toBeNull();
    expect(readWavHeader(new DataView(new TextEncoder().encode("<!doctype html><html>").buffer as ArrayBuffer))).toBeNull();
    expect(readWavHeader(new DataView(new ArrayBuffer(0)))).toBeNull();
  });
});
