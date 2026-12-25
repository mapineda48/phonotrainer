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
  refused_address:
    "A phone asked for it. Phones can only ask for videos of the internet, and this link leads to your own network or to this computer.",
  too_long: "A phone asked for it. Add the link here to analyze it whatever its length.",
  no_space: "Free some space and run it again.",
  unsupported_site:
    "A phone asked for it, and phones can only ask for videos of the sites that yt-dlp knows by name. Add the link here to try it anyway.",
  video_unavailable: "Open the link in a browser without your accounts: only what plays there can be downloaded.",
  network: "Check the connection of this computer and run it again.",
  storage: "Free some space and run it again.",
  analysis_failed: "Settings opens the folder of the log, which says more.",
  internal: "Settings opens the folder of the log, which says more.",
};

export const failureHelp = (code: FailureCode): string | null => HELP[code] ?? null;
