/** What a learner can do about a job that failed. The Rust side says what happened
 *  (`job.error.message`); this adds the way out, when there is one. */

import type { FailureCode } from "../bindings";

const HELP: Partial<Record<FailureCode, string>> = {
  interrupted: "Nothing is wrong with the clip. Run it again.",
  source_missing: "Put the file back where it was and run it again, or add it from its new place.",
  bad_media: "Try to play it in another program. If it plays there, convert it to MP4 or WAV and add that.",
  unavailable: "Settings lists the components and installs the ones that are missing.",
  blocked:
    "Its maker has not signed it, and this computer only runs programs it can recognize. PhonoTrainer cannot change that, and you do not need to lower the protection of your computer: if this happened with a link, get the video some other way and add the file.",
  playlist: "Open the video you want on its own page and copy that link.",
  download_failed:
    "Check the link and your connection. Private, paid or age-restricted videos cannot be downloaded.",
  storage: "Free some space and run it again.",
  analysis_failed: "Settings opens the folder of the log, which says more.",
  internal: "Settings opens the folder of the log, which says more.",
};

export const failureHelp = (code: FailureCode): string | null => HELP[code] ?? null;
