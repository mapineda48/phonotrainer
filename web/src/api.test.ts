import { afterEach, describe, expect, it, vi } from "vitest";

import { api, ApiError } from "./api";
import { insideDesktop } from "./test/desktop";

const failure = (promise: Promise<unknown>) => promise.then(() => null, (error: unknown) => error);

afterEach(() => vi.unstubAllGlobals());

describe("commands", () => {
  it("reach the Rust side and bring its answer", async () => {
    const info = { version: "0.2.0", rules_version: 3, can_analyze: true };
    const answer = vi.fn(() => info);
    insideDesktop(answer);
    expect(await api.appInfo()).toEqual(info);
    expect(answer).toHaveBeenCalledWith("app_info", expect.anything());
  });

  it("fail with the code and the message the Rust side gave", async () => {
    insideDesktop(() => {
      throw { code: "unavailable", message: "ffmpeg is not available" };
    });
    const error = await failure(api.appInfo());
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ code: "unavailable", message: "ffmpeg is not available", status: 0 });
  });

  it("say what has to be installed first", async () => {
    insideDesktop(() => {
      throw { code: "missing_components", message: "ffmpeg is missing", components: ["ffmpeg"] };
    });
    expect(await failure(api.rerunJob("a"))).toMatchObject({ code: "missing_components", components: ["ffmpeg"] });
  });

  it("fail as internal when Tauri itself refuses the call", async () => {
    insideDesktop(() => {
      throw "app_info not allowed";
    });
    expect(await failure(api.appInfo())).toMatchObject({ code: "internal", message: "app_info not allowed" });
  });

  it("say so outside the desktop, instead of breaking", async () => {
    expect(await failure(api.appInfo())).toMatchObject({ name: "ApiError", code: "unavailable" });
  });
});

describe("media", () => {
  it("comes from the media protocol in the desktop, and has an address elsewhere", () => {
    expect(api.audioUrl("a")).toBe("/media/a/mix");
    expect(api.audioUrl("a", "dialogue")).toBe("/media/a/dialogue");
    expect(api.videoUrl("a")).toBe("/media/a/original");

    insideDesktop(() => undefined);
    expect(api.audioUrl("a")).toBe("http://media.localhost/a/mix");
    expect(api.audioUrl("a", "dialogue")).toBe("http://media.localhost/a/dialogue");
    expect(api.videoUrl("a")).toBe("http://media.localhost/a/original");
  });
});

it("an endpoint nothing answers yet fails as no_backend, not as bad JSON", async () => {
  const page = () => new Response("<!doctype html>", { headers: { "Content-Type": "text/html" } });
  vi.stubGlobal("fetch", async () => page());
  expect(await failure(api.corpusStats())).toMatchObject({ name: "ApiError", code: "no_backend" });
});
