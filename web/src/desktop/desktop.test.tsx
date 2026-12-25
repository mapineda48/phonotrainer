import { emit } from "@tauri-apps/api/event";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { COMPONENTS_EVENT, LIBRARY_EVENT, type Component, type LibraryInfo } from "../bindings";
import { LibraryPage } from "../features/library/LibraryPage";
import { SettingsPage } from "../shell/SettingsPage";
import { expectNoAxeViolations } from "../test/axe";
import { insideDesktop } from "../test/desktop";
import { renderPage } from "../test/render";

const usual: LibraryInfo = { path: "C:\\data\\library", is_usual: true, problem: null };
const other: LibraryInfo = { path: "D:\\clips", is_usual: false, problem: null };
const inUse: LibraryInfo = {
  ...other,
  problem: { code: "library_in_use", message: "Another PhonoTrainer has it open.", components: [] },
};

const component = (id: string, state: Component["state"], size = 1024 ** 2, needed = true): Component => ({
  id,
  name: id,
  purpose: `What ${id} is for.`,
  size,
  version: "1",
  license: "MIT",
  source: "example.org",
  needed,
  state,
});

describe("Library folder", () => {
  it("shows where the analyses are, opens another folder and goes back", async () => {
    const asked = vi.fn();
    insideDesktop((command) => {
      asked(command);
      if (command === "library_info") return usual;
      if (command === "choose_library") return emit(LIBRARY_EVENT, other).then(() => other);
      if (command === "use_usual_library") return emit(LIBRARY_EVENT, usual).then(() => usual);
    });
    const { container } = renderPage(<SettingsPage />);
    expect(await screen.findByText(usual.path)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Go back to the usual one" })).not.toBeInTheDocument();
    await expectNoAxeViolations(container);

    await userEvent.click(screen.getByRole("button", { name: "Choose another folder…" }));
    expect(await screen.findByText(other.path)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Go back to the usual one" }));
    expect(await screen.findByText(usual.path)).toBeInTheDocument();
    expect(asked).toHaveBeenCalledWith("use_usual_library");
  });

  it("a folder that is refused leaves the library as it was, and says why", async () => {
    insideDesktop((command) => {
      if (command === "library_info") return usual;
      if (command === "choose_library") throw { code: "not_a_library", message: "That folder has other things in it." };
    });
    renderPage(<SettingsPage />);
    await userEvent.click(await screen.findByRole("button", { name: "Choose another folder…" }));
    expect(await screen.findByText("That folder has other things in it.")).toBeInTheDocument();
    expect(screen.getByText(usual.path)).toBeInTheDocument();
  });

  it("the library page says that it is not open, instead of looking empty for no reason", async () => {
    insideDesktop((command) => {
      if (command === "library_info") return inUse;
      if (command === "reopen_library") return emit(LIBRARY_EVENT, other).then(() => other);
    });
    renderPage(<LibraryPage />);
    expect(await screen.findByText("Another PhonoTrainer has it open.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByText("Your library is not open")).not.toBeInTheDocument());
  });
});

describe("Components", () => {
  it("lists them with their size, and installs, cancels and tries again", async () => {
    const asked = vi.fn();
    insideDesktop((command, args) => {
      if (command === "components") {
        return [
          component("ffmpeg", { is: "own" }),
          component("whisper", { is: "missing" }, 3 * 1024 ** 2),
          component("phones", { is: "failed", code: "connection", message: "The download was cut." }),
          component("whisper-large", { is: "missing" }, 1024 ** 3, false),
        ];
      }
      if (command === "install_components" || command === "cancel_component") asked(command, args);
    });
    const { container } = renderPage(<SettingsPage />);
    const row = async (name: string) => (await screen.findByText(`What ${name} is for.`)).closest("li") as HTMLElement;
    expect(within(await row("ffmpeg")).getByText("Your own copy is used")).toBeInTheDocument();
    expect(within(await row("ffmpeg")).queryByRole("button")).not.toBeInTheDocument();
    expect(within(await row("phones")).getByText("The download was cut.")).toBeInTheDocument();
    await expectNoAxeViolations(container);

    await userEvent.click(screen.getByRole("button", { name: "Install what an analysis needs (4.0 MB)" }));
    expect(asked).toHaveBeenLastCalledWith("install_components", { ids: ["whisper", "phones"] });
    await userEvent.click(screen.getByRole("button", { name: "Install phones" }));
    expect(asked).toHaveBeenLastCalledWith("install_components", { ids: ["phones"] });

    const news = [component("whisper", { is: "installing", percent: 30 }), component("phones", { is: "waiting" })];
    await act(() => emit(COMPONENTS_EVENT, news));
    expect(screen.getByRole("progressbar", { name: "Installing whisper" })).toHaveAttribute("aria-valuenow", "30");
    await userEvent.click(screen.getByRole("button", { name: "Cancel phones" }));
    expect(asked).toHaveBeenLastCalledWith("cancel_component", { id: "phones" });
  });
});
