/** Everything the interface asks of the application.
 *
 *  In the desktop application (src-tauri) that is `command`: a function of the Rust side,
 *  answered in process. The calls still written as `request` are HTTP endpoints of the
 *  previous server that have no command yet: in the desktop they fail with the code
 *  "no_backend". The analysis list does NOT come through here: it is pushed
 *  (`jobs/channel.ts`).
 *
 *  Importing this outside the desktop (tests, a plain browser) is safe: Tauri is only
 *  touched when a command is called. */

import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";

import {
  MEDIA_SCHEME,
  type AppInfo,
  type CommandError,
  type CommandName,
  type Component,
  type ErrorCode,
  type LibraryInfo,
  type MediaChoice,
  type Picked,
  type Track,
} from "./bindings";
import type {
  Analysis,
  CorpusAnalysis,
  CorpusMetrics,
  CorpusStats,
  GivenVerdict,
  Job,
  JobOptions,
  NativePitchContour,
  Occurrence,
  Reference,
  Review,
  SampleItem,
  TakeComparison,
  WordVariant,
} from "./types";

export type AudioTrack = Exclude<Track, "original">;

export class ApiError extends Error {
  constructor(
    message: string,
    /** The HTTP status; 0 for a command, which has none. */
    readonly status: number,
    /** Machine-readable reason: always there from a command (ErrorCode), and from an
     *  endpoint when it gives one ("no_voice", "too_long"…). */
    readonly code: string | null = null,
    /** With "missing_components", what has to be installed first. */
    readonly components: readonly string[] = [],
  ) {
    super(message);
    this.name = "ApiError";
  }
}

const isCommandError = (error: unknown): error is CommandError =>
  typeof error === "object" && error !== null && "code" in error && "message" in error;

/** Call the Rust side. It fails with an ApiError whose `code` is one of ErrorCode. */
async function command<T>(name: CommandName, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) throw new ApiError("Only the desktop application can do this.", 0, "unavailable" satisfies ErrorCode);
  try {
    return await invoke<T>(name, args);
  } catch (error) {
    if (isCommandError(error)) throw new ApiError(error.message, 0, error.code, error.components);
    // Tauri itself refused the call (an argument, a permission): a plain string.
    throw new ApiError(String(error), 0, "internal" satisfies ErrorCode);
  }
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  // The desktop answers any path it does not know with the interface's own page.
  if (res.ok && res.headers?.get("Content-Type")?.startsWith("text/html")) {
    throw new ApiError("This part of the application is not built yet.", 501, "no_backend");
  }
  if (!res.ok) {
    let detail = `${res.status} ${res.statusText}`;
    let code: string | null = null;
    try {
      const body = await res.json();
      if (body?.detail) detail = typeof body.detail === "string" ? body.detail : JSON.stringify(body.detail);
      if (typeof body?.code === "string") code = body.code;
    } catch {
      /* response with no JSON body */
    }
    throw new ApiError(detail, res.status, code);
  }
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

/** What to tell the user about anything that was thrown. */
export const messageOf = (error: unknown): string => (error instanceof Error ? error.message : String(error));

const jsonInit = (method: string, body: unknown): RequestInit => ({
  method,
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});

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

  review: (id: string) => request<Review>(`/api/jobs/${id}/review`),
  reviewSample: (id: string, n: number, seed: number) =>
    request<{ seed: number; n: number; items: SampleItem[] }>(
      `/api/jobs/${id}/review/sample?n=${n}&seed=${seed}`,
    ),
  saveReview: (
    id: string,
    sample: { n: number; seed: number },
    verdicts: GivenVerdict[],
  ) => request<Review>(`/api/jobs/${id}/review`, jsonInit("PUT", { ...sample, verdicts })),

  corpusStats: () => request<CorpusStats>("/api/corpus/stats"),
  corpusMetrics: () => request<CorpusMetrics>("/api/corpus/metrics"),
  corpusAnalyses: () => request<{ items: CorpusAnalysis[] }>("/api/corpus/analyses"),
  corpusOccurrences: (params: { phenomenon?: string; word?: string; limit?: number }) => {
    const query = new URLSearchParams();
    if (params.phenomenon) query.set("phenomenon", params.phenomenon);
    if (params.word) query.set("word", params.word);
    query.set("limit", String(params.limit ?? 100));
    return request<{
      phenomenon: string | null;
      word: string | null;
      total: number;
      items: Occurrence[];
    }>(`/api/corpus/occurrences?${query}`);
  },
  corpusVariants: (word: string) =>
    request<{ word: string; variants: WordVariant[] }>(
      `/api/corpus/variants?word=${encodeURIComponent(word)}`,
    ),

  /** Record yourself: the clip's pitch over a span, measured the way a take is. */
  contour: (id: string, span: { start: number; end: number }, signal?: AbortSignal) =>
    request<NativePitchContour>(
      `/api/jobs/${id}/contour?start=${span.start.toFixed(3)}&end=${span.end.toFixed(3)}`,
      { signal },
    ),
  /** Record yourself: a take compared with the span it shadows. Measured on the local
   *  server and deleted there; nothing is stored. */
  compareTake: (id: string, take: Blob, span: { start: number; end: number }, signal?: AbortSignal) => {
    const form = new FormData();
    form.append("file", take, "take");
    form.append("start", span.start.toFixed(3));
    form.append("end", span.end.toFixed(3));
    return request<TakeComparison>(`/api/jobs/${id}/compare`, { method: "POST", body: form, signal });
  },

  /** "mix" = the original audio; "dialogue" = the separated speech the
   *  analysis actually read (only when the job has it). */
  audioUrl: (id: string, track: AudioTrack = "mix") => media(id, track),
  /** The picture of a video. Never its sound: the clock of the player is the audio that was
   *  analyzed. */
  videoUrl: (id: string) => media(id, "original"),
  reportUrl: (id: string) => `/api/jobs/${id}/report`,
};
