/** The peaks of a recording, for drawing it.
 *
 *  The file is read and measured one piece at a time: an hour of it is 115 MB, and the
 *  browser's own decoder would hold all of that and its decoded form (700 MB) at once. */

const HEAD_BYTES = 64 * 1024;
const STEP_BYTES = 1024 * 1024;

interface Wav {
  /** Where the samples start and end in the file. */
  start: number;
  end: number;
  channels: number;
}

/** Find the samples of a 16-bit PCM WAV, which is what every analysis writes; null for
 *  anything else. */
export function readWavHeader(head: DataView): Wav | null {
  const tag = (at: number) => String.fromCharCode(...[0, 1, 2, 3].map((i) => head.getUint8(at + i)));
  if (head.byteLength < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let channels = 0;
  for (let at = 12; at + 8 <= head.byteLength; ) {
    const size = head.getUint32(at + 4, true);
    const body = at + 8;
    if (tag(at) === "fmt " && body + 16 <= head.byteLength) {
      if (head.getUint16(body, true) !== 1 || head.getUint16(body + 14, true) !== 16) return null;
      channels = head.getUint16(body + 2, true);
    }
    if (tag(at) === "data") return channels > 0 ? { start: body, end: body + size, channels } : null;
    at = body + size + (size % 2); // chunks are padded to an even length
  }
  return null;
}

/** Bytes from `start` up to `end`, or fewer: a server may answer with less than asked. */
async function readBytes(url: string, start: number, end: number, signal: AbortSignal) {
  const response = await fetch(url, { signal, headers: { Range: `bytes=${start}-${end - 1}` } });
  if (response.status !== 206) throw new Error(`no range of ${url}: ${response.status}`);
  const size = Number(/\/(\d+)$/.exec(response.headers.get("Content-Range") ?? "")?.[1] ?? Infinity);
  return { piece: new DataView(await response.arrayBuffer()), size };
}

/** Peak (absolute maximum of the first channel) per bucket, normalized to 0–1; null when
 *  the file is not a WAV this reads. */
export async function loadPeaks(url: string, buckets: number, signal: AbortSignal): Promise<Float32Array | null> {
  const { piece: head, size } = await readBytes(url, 0, HEAD_BYTES, signal);
  const wav = readWavHeader(head);
  if (!wav) return null;
  wav.end = Math.min(wav.end, size); // a header written before the length was known
  const frameBytes = 2 * wav.channels;
  const framesPerBucket = Math.max(1, Math.floor((wav.end - wav.start) / frameBytes / buckets));
  const peaks = new Float32Array(buckets);
  let frame = 0;
  for (let at = wav.start; at < wav.end && frame < framesPerBucket * buckets; ) {
    const { piece } = await readBytes(url, at, Math.min(at + STEP_BYTES, wav.end), signal);
    const frames = Math.floor(piece.byteLength / frameBytes);
    if (frames === 0) break; // cut short: draw what there is
    for (let i = 0; i < frames; i += 1, frame += 1) {
      const bucket = Math.floor(frame / framesPerBucket);
      if (bucket >= buckets) break;
      const value = Math.abs(piece.getInt16(i * frameBytes, true));
      if (value > peaks[bucket]) peaks[bucket] = value;
    }
    at += frames * frameBytes;
  }
  const max = peaks.reduce((a, b) => Math.max(a, b), 0) || 1;
  return peaks.map((peak) => peak / max);
}
