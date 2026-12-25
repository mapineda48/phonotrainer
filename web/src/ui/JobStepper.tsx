/** The pipeline as numbered steps: what is done, what is happening now, what comes
 *  next — each with an icon AND a word, never a color alone. Stage changes are
 *  announced politely to screen readers (not every percent tick).
 *
 *  Shared by the "Analysis started" view (/new) and the analysis progress view
 *  (/analysis/:id while the job runs). The steps come from jobs/stages.ts. */

import { Check, Circle, CircleSlash, LoaderCircle, SkipForward, X, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { currentStep, jobSteps, queueText, stepSummary, type StepStatus } from "../jobs/stages";
import type { Job } from "../types";
import { cn } from "./cn";
import { ProgressBar } from "./Layout";

const STEP_STATUS: Record<StepStatus, { icon: LucideIcon; text: string }> = {
  done: { icon: Check, text: "done" },
  current: { icon: LoaderCircle, text: "in progress" },
  pending: { icon: Circle, text: "next" },
  unreached: { icon: Circle, text: "not reached" },
  skipped: { icon: SkipForward, text: "skipped" },
  failed: { icon: X, text: "failed" },
  cancelled: { icon: CircleSlash, text: "cancelled" },
};

/** What a screen reader hears when the job moves on. */
export function announcement(job: Job): string {
  if (job.status === "done") return "The analysis is ready.";
  if (job.status === "error") return `The analysis failed. ${job.error?.message ?? ""}`.trim();
  if (job.status === "cancelled") return "The analysis was cancelled.";
  if (job.status === "queued") return "Waiting in line.";
  if (job.cancelling) return "Cancelling.";
  const now = currentStep(job);
  return now ? `Now: ${now.label}.` : "";
}

interface Props {
  job: Job;
  className?: string;
}

export function JobStepper({ job, className }: Props) {
  const steps = jobSteps(job);
  const message = announcement(job);
  const [spoken, setSpoken] = useState("");
  const previous = useRef<string | null>(null);

  useEffect(() => {
    // the first render is not news; every later change of stage or status is
    if (previous.current !== null && previous.current !== message) setSpoken(message);
    previous.current = message;
  }, [message]);

  return (
    <div className={cn("flex flex-col gap-4", className)}>
      {job.status === "running" && (
        <ProgressBar
          label="Overall progress"
          value={job.percent}
          valueText={`${job.percent} % · ${stepSummary(job)}`}
        />
      )}
      {job.status === "queued" && (
        <p className="text-sm text-ink-2">
          {queueText(job)}
        </p>
      )}
      <ol className="flex flex-col gap-1" aria-label="Analysis steps">
        {steps.map((step, index) => {
          const visual = STEP_STATUS[step.status];
          const Icon = visual.icon;
          const isCurrent = step.status === "current";
          return (
            <li
              key={step.key}
              aria-current={isCurrent ? "step" : undefined}
              className={cn(
                "flex gap-3 rounded-card px-3 py-2",
                isCurrent && "bg-surface-2 shadow-[inset_3px_0_0_var(--ink)]",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-full text-sm font-semibold",
                  step.status === "done" && "bg-ink text-page",
                  step.status === "current" && "bg-surface text-ink shadow-[inset_0_0_0_2px_var(--ink)]",
                  ["pending", "unreached", "skipped"].includes(step.status) &&
                    "bg-surface text-ink-muted shadow-[inset_0_0_0_1px_var(--line-strong)]",
                  (step.status === "failed" || step.status === "cancelled") &&
                    "bg-surface text-ink shadow-[inset_0_0_0_2px_var(--critical)]",
                )}
              >
                {step.status === "pending" || step.status === "unreached" ? (
                  index + 1
                ) : (
                  <Icon size={16} className={cn(isCurrent && "motion-ok:animate-spin")} />
                )}
              </span>
              <span className="flex min-w-0 flex-col">
                <span className={cn("text-sm text-ink", isCurrent ? "font-semibold" : "font-medium")}>
                  {step.label}
                  <span className="text-ink-muted"> — {visual.text}</span>
                  {step.detail && <span className="text-ink-2"> · {step.detail}</span>}
                </span>
                <span className="text-xs text-ink-muted">{step.teaches}</span>
              </span>
            </li>
          );
        })}
      </ol>
      <div role="status" aria-live="polite" className="sr-only">
        {spoken}
      </div>
    </div>
  );
}
