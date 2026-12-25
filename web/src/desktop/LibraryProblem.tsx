/** Says that the library could not be opened, and why. Without it an empty list would look like
 *  lost analyses. */

import { RotateCcw } from "lucide-react";
import { useState } from "react";

import { api } from "../api";
import { useLibraryInfo } from "../hooks/useDesktop";
import { paths } from "../paths";
import { Button, LinkButton, Notice } from "../ui";

export function LibraryProblem() {
  const library = useLibraryInfo();
  const [busy, setBusy] = useState(false);
  if (!library?.problem) return null;

  const again = () => {
    setBusy(true);
    // the answer also arrives as an event, which is what this shows
    void api
      .reopenLibrary()
      .catch(() => undefined)
      .finally(() => setBusy(false));
  };
  return (
    <Notice tone="caution" title="Your library is not open" live>
      <p>{library.problem.message}</p>
      <p className="break-all">{library.path}</p>
      <div className="mt-2 flex flex-wrap gap-2">
        <Button size="sm" icon={RotateCcw} onPress={again} isDisabled={busy}>
          Try again
        </Button>
        <LinkButton size="sm" variant="quiet" href={paths.settings()}>
          Choose another in Settings
        </LinkButton>
      </div>
    </Notice>
  );
}
