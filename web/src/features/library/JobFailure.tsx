/** A job that stopped: what happened, what to do, and running it again. */

import { RotateCcw } from "lucide-react";
import { useState } from "react";

import { api } from "../../api";
import { NotStarted } from "../../desktop/NotStarted";
import { YtDlpUpdateOffer } from "../../desktop/YtDlpUpdate";
import { useJobsChannel } from "../../jobs/JobsProvider";
import { failureHelp } from "../../jobs/failures";
import type { Job } from "../../types";
import { Button, Notice } from "../../ui";

export function JobFailureNotice({ job }: { job: Job }) {
  if (!job.error) return null;
  const help = failureHelp(job.error.code);
  return (
    <Notice tone="caution" title="What went wrong">
      <p className="text-ink">{job.error.message}</p>
      {help && <p className="mt-1">{help}</p>}
      {job.error.code === "site_changed" && <YtDlpUpdateOffer />}
    </Notice>
  );
}

/** Shown only for a job that can run again. The new one takes its place. */
export function RunAgain({ job, onStarted }: { job: Job; onStarted: (job: Job) => void }) {
  const channel = useJobsChannel();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  if (!job.can_rerun) return null;

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const fresh = await api.rerunJob(job.id);
      channel.upsert(fresh);
      onStarted(fresh);
    } catch (err) {
      setError(err);
      setBusy(false);
    }
  };
  return (
    <>
      {error !== null && (
        <div className="basis-full">
          <NotStarted title="The analysis could not run again" error={error} />
        </div>
      )}
      <Button variant="primary" icon={RotateCcw} onPress={() => void run()} isDisabled={busy}>
        Run it again
      </Button>
    </>
  );
}
