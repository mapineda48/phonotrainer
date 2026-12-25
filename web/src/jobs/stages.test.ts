import { describe, expect, it } from "vitest";

import type { Stage } from "../bindings";
import { job, jobAt, queued } from "../test/fixtures";
import type { Job } from "../types";
import { currentStep, jobSteps, queueText, stepSummary } from "./stages";

const statuses = (j: Job) => Object.fromEntries(jobSteps(j).map((step) => [step.key, step.status]));
const separation = (j: Job) => jobSteps(j).find((step) => step.key === "separate");

describe("pipeline steps", () => {
  it("puts every stage of the pipeline in a step", () => {
    const steps: [Stage, string][] = [
      ["download", "download"],
      ["extract_audio", "extract"],
      ["separate_dialogue", "separate"],
      ["transcribe", "transcribe"],
      ["recognize_phones", "phones"],
      ["measure_prosody", "save"],
      ["label_phenomena", "save"],
      ["save", "save"],
    ];
    for (const [stage, step] of steps) {
      expect(currentStep(jobAt(stage, null, { source_url: "https://youtu.be/abc" }))?.key).toBe(step);
    }
  });

  it("marks what is done, what runs now and what comes next", () => {
    const j = jobAt("recognize_phones", 0.3);
    expect(statuses(j)).toEqual({
      extract: "done",
      separate: "done",
      transcribe: "done",
      phones: "current",
      save: "pending",
    });
    expect(stepSummary(j)).toBe("Hear the phones · 30 %");
    expect(stepSummary({ ...j, cancelling: true })).toBe("Cancelling");
  });

  it("adds a download step for a link", () => {
    const j = jobAt("download", 0.45, { source_url: "https://youtu.be/abc" });
    expect(jobSteps(j)[0]).toMatchObject({ key: "download", status: "current", detail: "45 %" });
    expect(statuses(j).extract).toBe("pending");
  });

  it("the last step gives no percentage: it groups stages that start again from zero", () => {
    expect(stepSummary(jobAt("measure_prosody", 0.5))).toBe("Compare and save");
  });

  it("says separation was skipped, and why", () => {
    const off = { ...job.options, separate_dialogue: false };
    expect(separation(jobAt("extract_audio", null, { options: off }))).toMatchObject({
      status: "skipped",
      detail: "turned off for this analysis",
    });
    // it was asked for, and the analysis used the mix all the same
    expect(separation({ ...job, has_dialogue_audio: false })?.detail).toMatch(/original mix/);
    expect(separation({ ...job, has_dialogue_audio: true })?.status).toBe("done");
  });

  it("a queued job has every step still ahead, and says how many go before it", () => {
    expect(Object.values(statuses(queued)).every((status) => status === "pending")).toBe(true);
    expect(stepSummary(queued)).toBe("Waiting in line");
    expect(queueText(queued)).toMatch(/^Next in line/);
    expect(queueText({ ...queued, queue_position: 2 })).toMatch(/behind 1 other:/);
    expect(queueText({ ...queued, queue_position: 4 })).toMatch(/behind 3 others:/);
  });

  it("a job that stopped marks the step it stopped in", () => {
    const failed = jobAt("transcribe", null, { status: "error" });
    expect(statuses(failed)).toMatchObject({ extract: "done", transcribe: "failed", phones: "unreached" });
    const cancelled = { ...queued, status: "cancelled" as const, queue_position: null };
    expect(statuses(cancelled)).toMatchObject({ extract: "cancelled", transcribe: "unreached" });
  });

  it("a finished job has every step done", () => {
    expect(new Set(Object.values(statuses({ ...job, has_dialogue_audio: true })))).toEqual(new Set(["done"]));
    expect(stepSummary(job)).toBe("Ready");
  });
});
