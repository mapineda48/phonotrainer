/** The pipeline as a learner sees it: a few named steps. The Rust side says which stage a job
 *  is in and how far; this groups the stages and gives them words. Pure functions: tested
 *  without rendering. */

import type { Stage } from "../bindings";
import type { Job } from "../types";

export type StepKey = "download" | "extract" | "separate" | "transcribe" | "phones" | "save";

export type StepStatus = "done" | "current" | "pending" | "unreached" | "skipped" | "failed" | "cancelled";

export interface Step {
  key: StepKey;
  label: string;
  /** One sentence: what happens here, for someone who has never seen a pipeline. */
  teaches: string;
  status: StepStatus;
  /** Extra detail for the current or skipped step ("45 %"). */
  detail?: string;
}

const STEP_OF: Record<Stage, StepKey> = {
  download: "download",
  extract_audio: "extract",
  separate_dialogue: "separate",
  transcribe: "transcribe",
  recognize_phones: "phones",
  measure_prosody: "save",
  label_phenomena: "save",
  save: "save",
};

const LABEL: Record<StepKey, string> = {
  download: "Download",
  extract: "Extract the audio",
  separate: "Separate the dialogue",
  transcribe: "Transcribe the words",
  phones: "Hear the phones",
  save: "Compare and save",
};

const TEACHES: Record<StepKey, string> = {
  download: "Fetching the video from the web.",
  extract: "Turning the file into a plain mono recording the models can read.",
  separate: "Removing music and effects so that only the voices remain.",
  transcribe: "Whisper writes down every word and when it is said.",
  phones: "The phone recognizer listens to each word and lines it up with its dictionary form.",
  save: "Labelling what changed in each word and saving the results.",
};

const STOPPED: Partial<Record<Job["status"], StepStatus>> = { error: "failed", cancelled: "cancelled" };

/** Why there was, or will be, no separation; undefined when there is. */
function noSeparation(job: Job): string | undefined {
  if (!job.options.separate_dialogue) return "turned off for this analysis";
  if (job.status === "done" && !job.has_dialogue_audio) return "not possible here, so the original mix was analyzed";
  return undefined;
}

/** The steps of this job, in order, each with its status. */
export function jobSteps(job: Job): Step[] {
  const keys: StepKey[] = [];
  if (job.source_url) keys.push("download");
  keys.push("extract", "separate", "transcribe", "phones", "save");

  const skipped = noSeparation(job);
  // a job that stopped before its first stage stopped at the first step
  const reached = job.progress ? keys.indexOf(STEP_OF[job.progress.stage]) : 0;
  return keys.map((key, index) => {
    const step = { key, label: LABEL[key], teaches: TEACHES[key] };
    if (key === "separate" && skipped) return { ...step, status: "skipped", detail: skipped };
    if (job.status === "done") return { ...step, status: "done" };
    const stopped = STOPPED[job.status];
    if (job.status === "queued" || index > reached) return { ...step, status: stopped ? "unreached" : "pending" };
    if (index < reached) return { ...step, status: "done" };
    if (stopped) return { ...step, status: stopped };
    const fraction = job.progress?.fraction;
    // the last step groups several stages, whose fractions would go back to zero
    const detail = fraction != null && key !== "save" ? `${Math.round(fraction * 100)} %` : undefined;
    return { ...step, status: "current", detail };
  });
}

/** The step being worked on now (or the one where it stopped), for one-line summaries. */
export function currentStep(job: Job): Step | null {
  return jobSteps(job).find((step) => ["current", "failed", "cancelled"].includes(step.status)) ?? null;
}

/** What a waiting job waits for. */
export function queueText(job: Job): string {
  const before = (job.queue_position ?? 1) - 1;
  if (before === 0) return "Next in line: analyses run one at a time.";
  return `Waiting in line behind ${before} ${before === 1 ? "other" : "others"}: analyses run one at a time.`;
}

/** One line for the library row and the progress bar. */
export function stepSummary(job: Job): string {
  if (job.status === "queued") return "Waiting in line";
  if (job.status === "done") return "Ready";
  if (job.cancelling) return "Cancelling";
  const step = currentStep(job);
  if (!step) return "";
  return step.detail ? `${step.label} · ${step.detail}` : step.label;
}
