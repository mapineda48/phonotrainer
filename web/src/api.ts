/** Everything the interface asks of the application (src-tauri): functions of the Rust side,
 *  answered in process. The analysis list does NOT come through here: it is pushed
 *  (`jobs/channel.ts`).
 *
 *  Importing this outside the desktop (tests, a plain browser) is safe: Tauri is only
 *  touched when a command is called. */

import { convertFileSrc, invoke, isTauri, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";

import {
  MEDIA_SCHEME,
  TAKE_HEADER,
  type AppInfo,
  type CommandError,
  type CommandName,
  type Component,
  type CorpusAnalyses,
  type CorpusReduction,
  type CorpusSummary,
  type ErrorCode,
  type LibraryInfo,
  type MediaChoice,
  type NativeContour,
  type OccurrenceQuery,
  type Occurrences,
  type Picked,
  type Review,
  type ReviewRequest,
  type ReviewSample,
  type TakeComparison,
  type TakeRequest,
  type TimeSpan,
  type Track,
  type WordVariants,
} from "./bindings";
import type { Analysis, Job, JobOptions, Reference } from "./types";

export type AudioTrack = Exclude<Track, "original">;

export class ApiError extends Error {
  constructor(
    message: string,
    readonly code: ErrorCode,
    /** With "missing_components", what has to be installed first. */
    readonly components: readonly string[] = [],
  ) {
    super(message);
    this.name = "ApiError";
  }
}

const isCommandError = (error: unknown): error is CommandError =>
  typeof error === "object" && error !== null && "code" in error && "message" in error;

/** Call the Rust side. Whatever goes wrong is an ApiError. */
async function command<T>(name: CommandName, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (!isTauri()) throw new ApiError("Only the desktop application can do this.", "unavailable");
  try {
    return await invoke<T>(name, args, options);
  } catch (error) {
    if (isCommandError(error)) throw new ApiError(error.message, error.code, error.components);
    // Tauri itself refused the call (an argument, a permission): a plain string.
    throw new ApiError(String(error), "internal");
  }
}

/** What to tell the user about anything that was thrown. */
export const messageOf = (error: unknown): string => (error instanceof Error ? error.message : String(error));

/** Served from disk by the desktop itself (src-tauri/src/media). Elsewhere nothing answers, but
 *  the interface can still be looked at. */
const media = (id: string, track: Track) =>
  isTauri() ? `${convertFileSrc("", MEDIA_SCHEME)}${encodeURIComponent(id)}/${track}` : `/media/${encodeURIComponent(id)}/${track}`;

export const api = {
  /** The desktop application itself; fails with "unavailable" anywhere else. */
  appInfo: () => command<AppInfo>("app_info"),
  /** Ask for the job events (`jobs/desktop.ts` listens to them). */
  watchJobs: () => command<void>("watch_jobs"),

  /** The phenomena, the figures and the choices, with their texts. */
  reference: () => command<Reference>("reference"),

  /** A dialog of the system; null when the user changes their mind. The page gets a handle and
   *  a name, never a path. */
  chooseMedia: () => command<Picked | null>("choose_media"),
  chooseResults: () => command<Picked | null>("choose_results"),

  createJob: (media: MediaChoice, options: JobOptions) => command<Job>("create_job", { media, options }),
  importResults: (handle: string) => command<Job>("import_results", { handle }),
  cancelJob: (id: string) => command<Job>("cancel_job", { id }),
  deleteJob: (id: string) => command<void>("delete_job", { id }),
  /** A new job in the place of a failed or cancelled one, which goes away. */
  rerunJob: (id: string) => command<Job>("rerun_job", { id }),
  analysis: (id: string) => command<Analysis>("analysis", { id }),
  /** Makes report.html in the folder of the analysis and opens it in the browser. */
  openReport: (id: string) => command<void>("open_report", { id }),

  /** The open library. Its changes arrive as events (`hooks/useDesktop.ts`). */
  libraryInfo: () => command<LibraryInfo>("library_info"),
  /** null when the user changes their mind. */
  chooseLibrary: () => command<LibraryInfo | null>("choose_library"),
  useUsualLibrary: () => command<LibraryInfo>("use_usual_library"),
  reopenLibrary: () => command<LibraryInfo>("reopen_library"),

  /** The tools and models the analyses need. Their changes arrive as events. */
  components: () => command<Component[]>("components"),
  installComponents: (ids: string[]) => command<void>("install_components", { ids }),
  cancelComponent: (id: string) => command<void>("cancel_component", { id }),
  /** Looks for a later yt-dlp and installs it. How it goes arrives with the components. */
  updateYtDlp: () => command<void>("update_yt_dlp"),
  /** Goes back to the yt-dlp there was before the last update. */
  undoYtDlpUpdate: () => command<void>("undo_yt_dlp_update"),

  /** Opens the folder of the log in the file manager. */
  showLogs: () => command<void>("show_logs"),

  review: (id: string) => command<Review>("review", { id }),
  /** Always the same words for the same `n` and `seed`. */
  reviewSample: (id: string, n: number, seed: number) => command<ReviewSample>("review_sample", { id, n, seed }),
  /** Adds the verdicts to those the review had. */
  saveReview: (id: string, review: ReviewRequest) => command<Review>("save_review", { id, review }),

  /** While `pending` is not 0 the corpus is being filled, and everything it answers may fall short. */
  corpusStats: () => command<CorpusSummary>("corpus_stats"),
  corpusReduction: () => command<CorpusReduction>("corpus_reduction"),
  corpusAnalyses: () => command<CorpusAnalyses>("corpus_analyses"),
  corpusOccurrences: (query: OccurrenceQuery) => command<Occurrences>("corpus_occurrences", { query }),
  corpusVariants: (word: string) => command<WordVariants>("corpus_variants", { word }),

  /** The pitch of the clip over a span, measured the way a take is. */
  contour: (id: string, span: TimeSpan) => command<NativeContour>("contour", { id, span }),
  /** A recording of the learner compared with the span it imitates. It is measured in memory and
   *  nothing is stored. The samples go as the body of the call, and what they are, in a header. */
  compareTake: (request: TakeRequest, samples: Float32Array) =>
    command<TakeComparison>("compare_take", new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength), {
      headers: { [TAKE_HEADER]: JSON.stringify(request) },
    }),

  /** "mix" = the original audio; "dialogue" = the separated speech the
   *  analysis actually read (only when the job has it). */
  audioUrl: (id: string, track: AudioTrack = "mix") => media(id, track),
  /** The picture of a video. Never its sound: the clock of the player is the audio that was
   *  analyzed. */
  videoUrl: (id: string) => media(id, "original"),
};
