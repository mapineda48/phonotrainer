import type { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";

import { api, ApiError } from "./api";
import { insideDesktop } from "./test/desktop";

const failure = (promise: Promise<unknown>) => promise.then(() => null, (error: unknown) => error);

describe("commands", () => {
  it("reach the Rust side and bring its answer", async () => {
    const info = { version: "0.2.0", rules_version: 3 };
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
    expect(error).toMatchObject({ code: "unavailable", message: "ffmpeg is not available" });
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

it("a recording goes as the bytes of its samples, and what it is of, in a header", async () => {
  const answer = vi.fn(() => ({}));
  insideDesktop(answer);
  const { __TAURI_INTERNALS__: tauri } = window as unknown as { __TAURI_INTERNALS__: { invoke: typeof invoke } };
  const call = vi.spyOn(tauri, "invoke");
  const request = { id: "a", span: { start: 0.5, end: 1.25 }, sample_rate: 16_000 };
  // a part of a longer recording
  await api.compareTake(request, new Float32Array([9, 0.5, -1]).subarray(1));
  const [command, body, options] = call.mock.calls[0];
  expect(command).toBe("compare_take");
  expect([...(body as Uint8Array)]).toEqual([0, 0, 0, 0x3f, 0, 0, 0x80, 0xbf]);
  expect(JSON.parse(new Headers(options?.headers).get("take")!)).toEqual(request);
});
