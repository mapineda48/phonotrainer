import { emit } from "@tauri-apps/api/event";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { api } from "../../api";
import { expectNoAxeViolations } from "../../test/axe";
import { COMPONENTS_EVENT, DROP_EVENT, type Picked } from "../../bindings";
import { insideDesktop } from "../../test/desktop";
import { job, jobAt, queued } from "../../test/fixtures";
import { fullReference, renderPage } from "../../test/render";
import type { Job } from "../../types";
import { NewAnalysisPage } from "./NewAnalysisPage";

vi.mock("../../api", async (importOriginal) => {
  const original = await importOriginal<typeof import("../../api")>();
  return {
    ...original,
    api: {
      ...original.api,
      createJob: vi.fn(),
      chooseMedia: vi.fn(),
      chooseResults: vi.fn(),
      importResults: vi.fn(),
      cancelJob: vi.fn(),
      rerunJob: vi.fn(),
    },
  };
});

const defaults = fullReference.options.defaults;
const waiting: Job = { ...queued, source: "ep1.webm", options: defaults };
const picked: Picked = { handle: "picked-1", name: "ep1.webm", kind: "media" };

const render = () => renderPage(<NewAnalysisPage />, { reference: fullReference, path: "/new" });
const start = () => userEvent.click(screen.getByRole("button", { name: "Start analysis" }));
const choose = async () => {
  await userEvent.click(screen.getByRole("button", { name: "Choose a file…" }));
  await screen.findByText("ep1.webm");
};

beforeEach(() => {
  const { createJob, chooseMedia, chooseResults, importResults, cancelJob, rerunJob } = api;
  for (const fn of [createJob, chooseMedia, chooseResults, importResults, cancelJob, rerunJob]) {
    vi.mocked(fn).mockReset();
  }
  vi.mocked(createJob).mockResolvedValue(waiting);
  vi.mocked(chooseMedia).mockResolvedValue(picked);
  vi.mocked(cancelJob).mockResolvedValue(waiting);
});

describe("NewAnalysisPage", () => {
  it("cannot start before a clip is chosen", async () => {
    const { container } = render();
    await expectNoAxeViolations(container);
    expect(screen.getByRole("button", { name: "Start analysis" })).toBeDisabled();
    await choose();
    expect(screen.getByRole("button", { name: "Start analysis" })).toBeEnabled();
  });

  it("sends the application's defaults, with the dialogue separated", async () => {
    render();
    await choose();
    await start();

    await waitFor(() => expect(api.createJob).toHaveBeenCalled());
    expect(vi.mocked(api.createJob).mock.calls[0]).toEqual([
      { from: "file", handle: "picked-1" },
      { whisper_model: "small", language: "en", separate_dialogue: true },
    ]);
  });

  it("closing the dialog keeps the file chosen before", async () => {
    render();
    await choose();
    vi.mocked(api.chooseMedia).mockResolvedValue(null);
    await userEvent.click(screen.getByRole("button", { name: "Choose another file…" }));
    expect(screen.getByText("ep1.webm")).toBeInTheDocument();
  });

  it("every option can be changed", async () => {
    render();
    await userEvent.click(screen.getByRole("switch", { name: /Separate the dialogue/ }));
    await userEvent.click(screen.getByRole("button", { name: /Speech model/ }));
    // each model is named by itself and described by its trade-off
    const medium = screen.getByRole("option", { name: "medium" });
    expect(medium).toHaveAccessibleDescription("most accurate, slowest");
    await userEvent.click(medium);
    expect(screen.getByRole("button", { name: /Speech model/ })).not.toHaveTextContent("slowest");
    await choose();
    await start();

    await waitFor(() => expect(api.createJob).toHaveBeenCalled());
    expect(vi.mocked(api.createJob).mock.calls[0][1]).toEqual({
      whisper_model: "medium",
      language: "en",
      separate_dialogue: false,
    });
  });

  it("analyzes a YouTube link, optionally audio only", async () => {
    render();
    await userEvent.click(screen.getByRole("tab", { name: /YouTube link/ }));
    await userEvent.type(screen.getByRole("textbox", { name: "YouTube URL" }), "https://youtu.be/abc");
    await userEvent.click(screen.getByRole("switch", { name: /audio only/ }));
    await start();

    const link = { from: "link", url: "https://youtu.be/abc", audio_only: true };
    await waitFor(() => expect(api.createJob).toHaveBeenCalledWith(link, defaults));
  });

  it("says why the analysis could not start", async () => {
    vi.mocked(api.createJob).mockRejectedValue(new Error("The file does not exist"));
    render();
    await choose();
    await start();
    expect(await screen.findByText("The file does not exist")).toBeInTheDocument();
  });

  it("offers to install what is missing, with its size", async () => {
    const { api: real } = await vi.importActual<typeof import("../../api")>("../../api");
    vi.mocked(api.createJob).mockImplementation(real.createJob);
    const model = {
      id: "whisper-small", name: "Whisper small", purpose: "Writes down the words.",
      size: 487601967, version: "1", license: "MIT", source: "example.org", needed: true,
    };
    const asked = vi.fn();
    insideDesktop((command, args) => {
      if (command === "create_job") {
        throw { code: "missing_components", message: "Whisper small is missing", components: ["whisper-small"] };
      }
      if (command === "components") return [{ ...model, state: { is: "missing" } }, { ...model, id: "other" }];
      if (command === "install_components") asked(args);
    });
    render();
    await choose();
    await start();
    expect(await screen.findByText("Whisper small")).toHaveTextContent("465 MB");
    await userEvent.click(screen.getByRole("button", { name: "Install Whisper small" }));
    expect(asked).toHaveBeenCalledWith({ ids: ["whisper-small"] });

    await act(() => emit(COMPONENTS_EVENT, [{ ...model, state: { is: "installing", percent: 40 } }]));
    expect(screen.getByRole("progressbar", { name: "Installing Whisper small" })).toHaveAttribute("aria-valuenow", "40");
    await act(() => emit(COMPONENTS_EVENT, [{ ...model, state: { is: "installed" } }]));
    expect(screen.getByText("Everything is installed")).toBeInTheDocument();
  });

  it("says from the start that this version cannot analyze", async () => {
    insideDesktop((command) =>
      command === "app_info" ? { version: "0.2.0", rules_version: 3, can_analyze: false } : undefined,
    );
    render();
    expect(await screen.findByText("This version cannot analyze clips yet")).toBeInTheDocument();
    await choose();
    expect(screen.getByRole("button", { name: "Start analysis" })).toBeDisabled();
  });

  it("a tool the system blocks has its own explanation, which asks nobody to lower their guard", async () => {
    const { jobs } = render();
    await choose();
    await start();
    await screen.findByRole("heading", { name: "Analysis started" });
    const blocked = jobAt("extract_audio", null, {
      id: "new",
      status: "error",
      error: { code: "blocked", message: "Windows did not let a tool run." },
      can_rerun: true,
    });
    act(() => jobs.socket.push({ type: "job", job: blocked }));
    expect(await screen.findByText("Windows did not let a tool run.")).toBeInTheDocument();
    expect(screen.getByText(/You do not need to lower the protection/)).toBeInTheDocument();

    vi.mocked(api.rerunJob).mockResolvedValue({ ...waiting, id: "again" });
    await userEvent.click(screen.getByRole("button", { name: "Run it again" }));
    expect(api.rerunJob).toHaveBeenCalledWith("new");
    expect(await screen.findByRole("heading", { name: "Analysis started" })).toBeInTheDocument();
  });

  it("then shows the pipeline's steps live, announcing each new stage", async () => {
    const { jobs, container } = render();
    await choose();
    await start();

    expect(await screen.findByRole("heading", { name: "Analysis started" })).toBeInTheDocument();
    const steps = screen.getByRole("list", { name: "Analysis steps" });
    expect(within(steps).getByText("Separate the dialogue")).toBeInTheDocument();
    expect(screen.getByText(/^Next in line/)).toBeInTheDocument();
    await expectNoAxeViolations(container);

    act(() =>
      jobs.socket.push({
        type: "job",
        job: jobAt("transcribe", null, { id: "new", percent: 21 }),
      }),
    );
    expect(await screen.findByText("Now: Transcribe the words.")).toBeInTheDocument();
    const current = within(steps).getAllByRole("listitem").find((li) => li.getAttribute("aria-current") === "step");
    expect(current).toHaveTextContent(/Transcribe the words — in progress/);

    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancelJob).toHaveBeenCalledWith("new");

    act(() => jobs.socket.push({ type: "job", job: { ...waiting, status: "done", percent: 100 } }));
    expect(await screen.findByRole("heading", { name: "The analysis is ready" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open the analysis" })).toHaveAttribute("href", "/analysis/new");
  });

  it("“Analyze another clip” goes back to an empty form", async () => {
    render();
    await choose();
    await start();
    await screen.findByRole("heading", { name: "Analysis started" });
    await userEvent.click(screen.getByRole("button", { name: "Analyze another clip" }));
    expect(screen.getByRole("heading", { name: "New analysis" })).toBeInTheDocument();
  });

  it("imported results open straight away", async () => {
    vi.mocked(api.chooseResults).mockResolvedValue({ handle: "picked-2", name: "out", kind: "folder" });
    vi.mocked(api.importResults).mockResolvedValue({ ...job, id: "imp", imported: true });
    const { history } = render();
    await userEvent.click(screen.getByRole("button", { name: "Import results…" }));
    await waitFor(() => expect(history.at(-1)).toBe("/analysis/imp"));
    expect(api.importResults).toHaveBeenCalledWith("picked-2");
  });
});

describe("dropping on the window", () => {
  const drop = (items: Picked[]) => act(() => emit(DROP_EVENT, { type: "dropped", items }));

  beforeEach(() => insideDesktop(() => undefined));

  it("says so while the file is over it, and takes it wherever the learner is", async () => {
    const { history } = renderPage(<NewAnalysisPage />, { reference: fullReference, path: "/learn" });
    await act(() => emit(DROP_EVENT, { type: "over" }));
    expect(screen.getByText(/Drop a clip to analyze it/)).toBeInTheDocument();
    await act(() => emit(DROP_EVENT, { type: "left" }));
    expect(screen.queryByText(/Drop a clip to analyze it/)).not.toBeInTheDocument();

    await drop([{ ...picked, kind: "other", name: "notes.pdf", handle: "picked-0" }, picked]);
    expect(history.at(-1)).toBe("/new");
    expect(screen.getByText("ep1.webm")).toBeInTheDocument();
    await start();
    expect(vi.mocked(api.createJob).mock.calls[0][0]).toEqual({ from: "file", handle: "picked-1" });
  });

  it("a folder is an analysis to import", async () => {
    vi.mocked(api.importResults).mockResolvedValue({ ...job, id: "imp", imported: true });
    const { history } = render();
    await drop([{ handle: "picked-3", name: "out", kind: "folder" }]);
    await waitFor(() => expect(history.at(-1)).toBe("/analysis/imp"));
    expect(api.importResults).toHaveBeenCalledWith("picked-3");
  });

  it("refuses what is not video or audio", async () => {
    render();
    await drop([{ handle: "picked-4", name: "notes.pdf", kind: "other" }]);
    expect(await screen.findByText("“notes.pdf” is not a video or audio file.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByText(/notes\.pdf/)).not.toBeInTheDocument();
  });
});
