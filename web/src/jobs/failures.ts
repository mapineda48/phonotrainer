/** What a learner can do about a job that failed. The Rust side says what happened
 *  (`job.error.message`); this adds the way out, when there is one. */

import type { FailureCode } from "../bindings";

const HELP: Partial<Record<FailureCode, string>> = {
  interrupted: "Nothing is wrong with the clip. Run it again.",
  source_missing: "Put the file back where it was and run it again, or add it from its new place.",
  bad_media: "Try to play it in another program. If it plays there, convert it to MP4 or WAV and add that.",
  unavailable: "Settings lists the components and installs the ones that are missing.",
  blocked:
    "This computer only runs programs that it recognizes, and it does not recognize that one. You do not need to lower the protection of your computer: if this happened with a link, get the video some other way and add the file.",
  playlist: "Open the video you want on its own page and copy that link.",
  download_failed:
    "Check the link and your connection. Private, paid or age-restricted videos cannot be downloaded.",
  site_changed:
    "Sites change often, and yt-dlp follows them with new versions. Look for a newer one, then run the analysis again. If there is none yet, try in a few days, or get the video some other way and add the file.",
  storage: "Free some space and run it again.",
  analysis_failed: "Settings opens the folder of the log, which says more.",
  internal: "Settings opens the folder of the log, which says more.",
};

export const failureHelp = (code: FailureCode): string | null => HELP[code] ?? null;
