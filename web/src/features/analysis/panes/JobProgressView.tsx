/** An analysis in flight (or one that failed) inside the workspace route: the pipeline
 *  steps, cancel and run again. The job arrives over the jobs channel, so every
 *  change shows up on its own, and the workspace opens by itself when it is
 *  done. The steps themselves are the library's stepper (read-only here). */

import { Ban, LoaderCircle, X } from "lucide-react";
import { useState } from "react";
import { useLocation } from "wouter";

import { api, messageOf } from "../../../api";
import { useJob } from "../../../hooks/useJobs";
import { fmtDate } from "../../../lib/format";
import { paths } from "../../../paths";
import type { Job } from "../../../types";
import { JobFailureNotice, RunAgain } from "../../library/JobFailure";
import { Button, ButtonRow, JobStepper, LinkButton, Notice, PageHeader } from "../../../ui";

export function JobProgressView({ job: initial }: { job: Job }) {
  const live = useJob(initial.id);
  const job = live ?? initial;
  const [problem, setProblem] = useState<string | null>(null);
  const [, navigate] = useLocation();
  const running = job.status === "running" || job.status === "queued";

  const cancel = () => {
    setProblem(null);
    api.cancelJob(job.id).catch((error: unknown) => setProblem(messageOf(error)));
  };

  const options = [
    `speech model ${job.options.whisper_model}`,
    !job.options.separate_dialogue && "no dialogue separation",
  ].filter(Boolean);

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-5 px-4 py-6 sm:px-6 sm:py-8">
      <PageHeader
        title={<span className="break-words">{job.source}</span>}
        lede={
          running
            ? "This clip is being analyzed. You can keep using the app; this page opens the analysis by itself when it is ready."
            : job.status === "error"
              ? "The analysis stopped with an error."
              : "The analysis was cancelled."
        }
        eyebrow={
          <p className="text-xs text-ink-2">
            Started {fmtDate(job.created)}
            {options.length > 0 && <> · {options.join(" · ")}</>}
          </p>
        }
      />

      <section aria-label="Progress" className="flex flex-col gap-4 rounded-card bg-surface p-4 shadow-1">
        {running && (
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="inline-flex items-center gap-2 text-lg font-semibold text-ink">
              <LoaderCircle size={20} aria-hidden="true" className="motion-ok:animate-spin" />
              {job.cancelling ? "Cancelling…" : job.status === "queued" ? "Queued…" : "Analyzing…"}
            </p>
            <Button size="sm" icon={X} onPress={cancel} isDisabled={job.cancelling}>
              Cancel
            </Button>
          </div>
        )}
        <JobStepper job={job} />
        {running && (
          <p className="text-xs text-ink-muted">The first analysis starts slowly: the models have to be loaded.</p>
        )}
      </section>

      {problem && (
        <Notice tone="caution" title="That did not work" live>
          {problem}
        </Notice>
      )}
      <JobFailureNotice job={job} />

      {job.status === "cancelled" && (
        <Notice
          title={
            <span className="inline-flex items-center gap-1.5">
              <Ban size={16} aria-hidden="true" /> Cancelled
            </span>
          }
        >
          This analysis was cancelled before it finished.
        </Notice>
      )}

      {!running && (
        <ButtonRow>
          <RunAgain job={job} onStarted={(fresh) => navigate(paths.analysis(fresh.id), { replace: true })} />
          <LinkButton href={paths.library()} variant="secondary">
            Back to your analyses
          </LinkButton>
          <LinkButton href={paths.newAnalysis()} variant="quiet">
            Start a new analysis
          </LinkButton>
        </ButtonRow>
      )}

    </div>
  );
}
