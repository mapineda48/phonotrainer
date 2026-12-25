/** The recording as the application measures it: samples of one channel. The browser decodes it,
 *  since it knows the format it recorded in, and nothing else is needed. */

/** What the pitch is measured at. A voice has nothing above it that matters here. */
const SAMPLE_RATE = 16_000;

export interface Samples {
  samples: Float32Array;
  rate: number;
}

/** Fails when the browser cannot read what it recorded. */
export async function samplesOf(recording: Blob): Promise<Samples> {
  // decodeAudioData also resamples, to the rate of its context.
  const context = new OfflineAudioContext(1, 1, SAMPLE_RATE);
  const sound = await context.decodeAudioData(await recording.arrayBuffer());
  const samples = new Float32Array(sound.length);
  for (let channel = 0; channel < sound.numberOfChannels; channel += 1) {
    sound.getChannelData(channel).forEach((value, i) => {
      samples[i] += value / sound.numberOfChannels;
    });
  }
  return { samples, rate: sound.sampleRate };
}
