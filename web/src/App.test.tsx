/** End-to-end walkthroughs of the whole app: the real App (settings, router, shell and
 *  every page) as if inside the desktop, with the Rust side's commands stubbed and analysis
 *  state pushed by a fake channel.
 *  The page tests cover each screen in depth; these follow a learner across screens. */

import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "./App";
import { TOUR } from "./didactic/tour-ids";
import { resolveSteps } from "./features/tour/steps";
import { JobsProvider } from "./jobs/JobsProvider";
import { insideDesktop } from "./test/desktop";
import { analysis, fakeJobsChannel, job, jobAt, queued, reference, wordButton } from "./test/fixtures";
import { phoneScreen } from "./test/media";
import { fullReference } from "./test/render";
import type { CorpusSummary, Job, Occurrence, Reference } from "./types";

type Commands = Record<string, (args: unknown) => unknown>;

/** The Rust side: the vocabulary, one analysis and whatever else a test needs. */
function application(commands: Commands = {}, vocabulary: Reference = reference) {
  const answer = vi.fn((command: string, args: unknown): unknown => {
    if (command === "reference") return vocabulary;
    if (command === "analysis") return analysis;
    return commands[command]?.(args);
  });
  insideDesktop(answer);
  return answer;
}

/** The app with its channel, opened at `path`: analyses arrive in the snapshot. */
function renderApp(jobs: Job[], path = "/") {
  window.history.pushState(null, "", path);
  const tools = fakeJobsChannel(jobs);
  render(
    <JobsProvider channel={tools.channel}>
      <App />
    </JobsProvider>,
  );
  return tools;
}

const nav = () => screen.getByRole("navigation", { name: "Main" });
const here = () => `${window.location.pathname}${window.location.search}`;

const corpusStats = (phenomena: CorpusSummary["phenomena"]): CorpusSummary => ({
  analyses: 1,
  sources: 1,
  materials: 1,
  words: 5,
  segments: 2,
  duration: 3,
  phenomena,
  top_words: [],
  pending: 0,
});

function occurrence(over: Partial<Occurrence>): Occurrence {
  return {
    analysis_id: "/tmp/out",
    job_id: job.id,
    analysis_source: "clip.wav",
    analysis_attraction: true,
    next_word: null,
    segment: 0,
    word_idx: 1,
    word: "that",
    start: 0.4,
    end: 0.55,
    dict_ipa: "ðæt",
    canonical_ipa: "ðæt",
    realized_ipa: "ðæ",
    realized_raw_ipa: "",
    diff_cost: 0.8,
    attracted_count: 0,
    low_confidence: false,
    oov: false,
    lexical_form: null,
    phenomena: ["t_deletion"],
    too_short: false,
    ...over,
  };
}

beforeEach(() => {
  window.localStorage.clear();
});

describe("App", () => {
  it("offers to create one when there are no previous analyses", async () => {
    application();
    renderApp([]);

    expect(await screen.findByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Analyze your first clip/ })).toHaveAttribute("href", "/new");
    // the shell is there too: the rail and its current page
    expect(within(nav()).getByRole("link", { name: "Library" })).toHaveAttribute("aria-current", "page");
  });

  it("opens an analysis from the library and shows the transcript", async () => {
    const openReport = vi.fn(() => null);
    application({ open_report: openReport });
    renderApp([job]);

    // "/" lists the analyses and no longer opens the last one by itself
    await userEvent.click(await screen.findByText("clip.wav"));
    expect(here()).toBe(`/analysis/${job.id}`);

    expect(await screen.findByRole("heading", { level: 1, name: "clip.wav" })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: /^does,/ })).toBeInTheDocument();
    expect(wordButton("wanna")).toBeInTheDocument();
    expect(screen.getByText(/2 phrases · 5 words/)).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Pick a word to study" })).toBeInTheDocument();

    // the report is one menu away
    await userEvent.click(screen.getByRole("button", { name: "More actions" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Open the report in the browser" }));
    expect(openReport).toHaveBeenCalledWith({ id: job.id });
  });

  it("shows progress for an analysis in flight, then opens it when done", async () => {
    const running = jobAt("recognize_phones", 0.3);
    application();
    const { socket } = renderApp([running]);

    const row = await screen.findByRole("row", { name: /clip\.wav/ });
    expect(within(row).getByText("Analyzing")).toBeInTheDocument();
    expect(within(row).getByText("40 % · Hear the phones · 30 %")).toBeInTheDocument();

    // the analysis page shows the steps while the job runs
    await userEvent.click(within(row).getByText("clip.wav"));
    const steps = await screen.findByRole("list", { name: "Analysis steps" });
    expect(within(steps).getByText(/Hear the phones/).closest("li")).toHaveAttribute("aria-current", "step");

    // the channel says it finished: the workspace opens in place
    act(() => socket.push({ type: "job", job }));
    expect(await screen.findByRole("button", { name: /^does,/ })).toBeInTheDocument();
  });

  it("launches a new analysis with the chosen file and options", async () => {
    const createJob = vi.fn(() => queued);
    application({
      choose_media: () => ({ handle: "picked-1", name: "ep1.webm", kind: "media" }),
      create_job: createJob,
    });
    renderApp([]);

    await userEvent.click(await screen.findByRole("link", { name: /Analyze your first clip/ }));
    expect(here()).toBe("/new");

    await userEvent.click(await screen.findByRole("button", { name: "Choose a file…" }));
    await userEvent.click(screen.getByRole("button", { name: /Speech model/ }));
    await userEvent.click(screen.getByRole("option", { name: "medium" }));
    await userEvent.click(screen.getByRole("button", { name: "Start analysis" }));

    // the answer is applied to the channel at once: its steps show
    expect(await screen.findByRole("heading", { name: "Analysis started" })).toBeInTheDocument();
    expect(screen.getByText(/^Next in line/)).toBeInTheDocument();
    expect(createJob).toHaveBeenCalledWith({
      media: { from: "file", handle: "picked-1" },
      options: { whisper_model: "medium", language: "en", separate_dialogue: true },
    });
  });

  it("analyzes a YouTube URL without going through disk", async () => {
    const downloading = jobAt("download", 0.45, { id: "yt", percent: 8, source_url: "https://youtu.be/abc123" });
    const createJob = vi.fn(() => ({ ...queued, id: "yt", source_url: downloading.source_url }));
    application({ create_job: createJob });
    const { socket } = renderApp([], "/new");

    await userEvent.click(await screen.findByRole("tab", { name: /YouTube link/ }));
    await userEvent.type(screen.getByRole("textbox", { name: "YouTube URL" }), "https://youtu.be/abc123");
    await userEvent.click(screen.getByRole("switch", { name: /audio only/ }));
    await userEvent.click(screen.getByRole("button", { name: "Start analysis" }));

    await waitFor(() =>
      expect(createJob).toHaveBeenCalledWith({
        media: { from: "link", url: "https://youtu.be/abc123", audio_only: true },
        options: reference.options.defaults,
      }),
    );

    // download progress arrives pushed by the channel
    act(() => socket.push({ type: "job", job: downloading }));
    const steps = await screen.findByRole("list", { name: "Analysis steps" });
    expect(await within(steps).findByText(/45 %/)).toBeInTheDocument();
  });

  it("Insights → Open → the word lesson, and back to Insights", async () => {
    const answer = application({
      corpus_stats: () =>
        corpusStats([{ phenomenon: "contraction_lex", count: 1, analyses: 1 }]),
      corpus_analyses: () => ({
        items: [
          {
            id: "/tmp/out", job_id: job.id, source: "clip.wav", duration: 3, words: 5, segments: 2,
            attraction: true, duplicate_source: false, indexed_at: "2026-07-26T18:00:00+00:00",
          },
        ],
      }),
      corpus_occurrences: () => ({
        phenomenon: null,
        word: null,
        total: 1,
        items: [
          occurrence({
            next_word: "go", segment: 1, word_idx: 0, word: "wanna", start: 2, end: 2.3,
            dict_ipa: "wɑnə", canonical_ipa: "wɑnə", realized_ipa: "wɑnə", diff_cost: 0, attracted_count: 1,
            lexical_form: "want to", phenomena: ["contraction_lex"],
          }),
        ],
      }),
    });
    renderApp([job]);
    await screen.findByRole("grid", { name: "Your analyses" });

    await userEvent.click(within(nav()).getByRole("link", { name: "Insights" }));
    expect(here()).toBe("/insights");
    await userEvent.click(await screen.findByRole("link", { name: /Open “wanna”/ }));

    // the analysis opens on that word with its lesson, and says where you came from
    expect(here()).toBe(`/analysis/${job.id}/w/1/0?from=insights`);
    await waitFor(() => expect(wordButton("wanna")).toHaveAttribute("aria-pressed", "true"));
    expect(screen.getByRole("heading", { level: 2, name: "“wanna”" })).toBeInTheDocument();
    expect(screen.getByText("reduced form")).toBeInTheDocument();
    // and only once: the deep link must not re-trigger itself
    const before = answer.mock.calls.length;
    await new Promise((resolve) => setTimeout(resolve, 250));
    expect(wordButton("wanna")).toHaveAttribute("aria-pressed", "true");
    expect(answer.mock.calls.length - before).toBeLessThan(5);

    await userEvent.click(screen.getByRole("button", { name: "Back to Insights" }));
    await waitFor(() => expect(window.location.pathname).toBe("/insights"));
    expect(await screen.findByRole("link", { name: /Open “wanna”/ })).toBeInTheDocument();
  });

  it("Learn → a phenomenon → “Practice this” → a practice session on it", async () => {
    vi.spyOn(Math, "random").mockReturnValue(0);
    application({
      corpus_stats: () => corpusStats([{ phenomenon: "t_deletion", count: 2, analyses: 1 }]),
      corpus_occurrences: () => ({
        phenomenon: "t_deletion",
        word: null,
        total: 2,
        items: [occurrence({}), occurrence({ segment: 0, word_idx: 0, word: "does", start: 0, end: 0.3 })],
      }),
      corpus_variants: (args) => ({
        ...(args as { word: string }),
        variants: [{ realized_ipa: "ðæʔ", count: 1, analyses: 1, dict_ipa: "ðæt" }],
      }),
    }, fullReference);
    renderApp([job]);
    await screen.findByRole("grid", { name: "Your analyses" });

    await userEvent.click(within(nav()).getByRole("link", { name: "Learn" }));
    expect(here()).toBe("/learn");
    await userEvent.click(await screen.findByRole("link", { name: /^T\/d deletion$/i }));
    expect(here()).toBe("/learn/t_deletion");
    expect(await screen.findByRole("heading", { level: 1, name: /t\/d deletion/i })).toBeInTheDocument();

    await userEvent.click(screen.getByRole("link", { name: "Practice this" }));
    expect(here()).toBe("/practice?focus=t_deletion");
    const start = await screen.findByRole("button", { name: /start practicing/i });
    expect(screen.getByText("Only:")).toBeInTheDocument();
    await userEvent.click(start);

    // with a focus, the session asks "which pronunciation?" or "how many words?"
    expect(
      await screen.findByRole("heading", { name: /which pronunciation did you hear|how many words did you hear/i }),
    ).toBeInTheDocument();
  });

  it("the tour finds every one of its anchors on the real pages", async () => {
    application();
    renderApp([job], `/analysis/${job.id}/w/0/1`);
    await waitFor(() => expect(wordButton("that")).toHaveAttribute("aria-pressed", "true"));
    const anchored = () =>
      resolveSteps()
        .map(({ step, element }) => (element ? step.anchor : null))
        .filter(Boolean);

    // the workspace: rail, transcript, lesson and speed
    expect(anchored()).toEqual([TOUR.nav, TOUR.transcript, TOUR.wordLesson, TOUR.playerSpeed, TOUR.learnNav]);

    // the library: its "New analysis"
    await userEvent.click(within(nav()).getByRole("link", { name: "Library" }));
    await screen.findByRole("grid", { name: "Your analyses" });
    expect(anchored()).toEqual([TOUR.nav, TOUR.libraryNew, TOUR.learnNav]);

    // settings: the colors
    await userEvent.click(within(nav()).getByRole("link", { name: "Settings" }));
    await screen.findByRole("heading", { level: 1, name: "Settings" });
    expect(anchored()).toEqual([TOUR.nav, TOUR.learnNav, TOUR.settingsColors]);
  });

  it("on a phone the tour points at the Menu button and at the tabs that open each pane", async () => {
    phoneScreen();
    application();
    renderApp([job], `/analysis/${job.id}/w/0/1`);
    const lessonTab = await screen.findByRole("tab", { name: "Lesson" });
    await waitFor(() => expect(lessonTab).toHaveAttribute("aria-selected", "true"));
    const anchors = () =>
      resolveSteps()
        .filter(({ element }) => element)
        .map(({ step, element }) => [step.anchor, element]);

    // a deep link arrives on the lesson: the transcript is a tab away, Learn is in the drawer
    expect(anchors()).toEqual([
      [TOUR.nav, screen.getByRole("button", { name: "Menu" })],
      [TOUR.wordLesson, lessonTab],
      [TOUR.playerSpeed, expect.any(HTMLElement)],
    ]);

    await userEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    expect(anchors().map(([anchor]) => anchor)).toEqual([TOUR.nav, TOUR.transcript, TOUR.wordLesson, TOUR.playerSpeed]);
  });

  it("says why when the application does not answer", async () => {
    insideDesktop(() => {
      throw { code: "internal", message: "no vocabulary" };
    });
    renderApp([]);

    expect(await screen.findByText(/PhonoTrainer could not start: no vocabulary/)).toBeInTheDocument();
  });
});
