/** Bringing yt-dlp up to date, and going back. Sites change every few weeks, and it is the only
 *  component that stops working by itself. Nothing is looked for until the user asks. */

import { RefreshCw, Undo2, X } from "lucide-react";
import { useState } from "react";

import { api, messageOf } from "../api";
import type { BeforeUpdate, Component, Updates } from "../bindings";
import { useComponents } from "../hooks/useDesktop";
import { Button, ProgressBar } from "../ui";

const nameOf = (before: BeforeUpdate): string =>
  before.is === "own" ? "your own copy" : `version ${before.version}`;

/** What the last search ended in; null when there is nothing to tell. */
function outcome({ last, version }: Updates): string | null {
  switch (last.is) {
    case "current":
      return "This is the latest version.";
    case "updated":
      return `Updated to version ${version}.`;
    case "failed":
      return last.message;
    default:
      return null;
  }
}

interface Props {
  component: Component;
  updates: Updates;
  /** Next to a failed download, going back is not what helps. */
  canGoBack?: boolean;
}

export function YtDlpUpdate({ component: { id, name }, updates, canGoBack = true }: Props) {
  const [problem, setProblem] = useState<string | null>(null);
  const { version, before, last } = updates;
  const working = last.is === "waiting" || last.is === "updating";

  // how it goes arrives as an event
  const ask = (request: Promise<void>) => {
    setProblem(null);
    request.catch((error: unknown) => setProblem(messageOf(error)));
  };
  return (
    <div className="mt-1 flex flex-col gap-2">
      <p className="text-sm text-ink-2">
        {version ? `Version ${version}.` : "Your own copy."} Sites change often, and an old version stops being able to
        download from them.
      </p>
      {last.is === "updating" && (
        <ProgressBar
          label={`Updating ${name}`}
          hideLabel
          value={last.percent}
          valueText={`${last.percent} %`}
          className="max-w-xl"
        />
      )}
      <p role="status" className="text-sm text-ink empty:hidden">
        {problem ?? outcome(updates)}
      </p>
      <div className="flex flex-wrap gap-2">
        {working ? (
          <Button size="sm" icon={X} onPress={() => ask(api.cancelComponent(id))} aria-label={`Cancel the update of ${name}`}>
            Cancel
          </Button>
        ) : (
          <Button
            size="sm"
            icon={RefreshCw}
            onPress={() => ask(api.updateYtDlp())}
            aria-label={`Look for a newer version of ${name}`}
          >
            Look for a newer version
          </Button>
        )}
        {canGoBack && before && !working && (
          <Button size="sm" variant="quiet" icon={Undo2} onPress={() => ask(api.undoYtDlpUpdate())}>
            {`Go back to ${nameOf(before)}`}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Next to a download that failed because the site is not as yt-dlp knows it. */
export function YtDlpUpdateOffer() {
  const component = useComponents()?.find(({ updates }) => updates !== null);
  if (!component?.updates) return null;
  return <YtDlpUpdate component={component} updates={component.updates} canGoBack={false} />;
}
