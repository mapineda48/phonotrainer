import { emit } from "@tauri-apps/api/event";
import { expect, it, vi } from "vitest";

import { JOBS_EVENT } from "../bindings";
import { insideDesktop } from "../test/desktop";
import { job } from "../test/fixtures";
import { JobsChannel } from "./channel";
import { openJobEvents } from "./desktop";

it("the snapshot and the changes after it arrive as events", async () => {
  // As the Rust side does: the answer to watch_jobs is a message, not a return value.
  insideDesktop((command) => {
    if (command === "watch_jobs") return emit(JOBS_EVENT, { type: "snapshot", jobs: [job] });
  });
  const channel = new JobsChannel("", openJobEvents);
  channel.subscribe(() => undefined);
  await vi.waitFor(() => expect(channel.getSnapshot().connected).toBe(true));
  expect(channel.getSnapshot()).toMatchObject({ jobs: [job], loaded: true, error: null });

  await emit(JOBS_EVENT, { type: "job", job: { ...job, percent: 40 } });
  expect(channel.getSnapshot().jobs[0].percent).toBe(40);

  await emit(JOBS_EVENT, { type: "deleted", id: job.id });
  expect(channel.getSnapshot().jobs).toEqual([]);

  channel.dispose();
  await emit(JOBS_EVENT, { type: "job", job });
  expect(channel.getSnapshot().jobs).toEqual([]);
});

it("a refused subscription counts as a dropped connection, which the channel retries", async () => {
  const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
  insideDesktop(() => {
    throw { code: "internal", message: "no" };
  });
  const channel = new JobsChannel("", openJobEvents);
  channel.subscribe(() => undefined);
  await vi.waitFor(() => expect(channel.getSnapshot().error).toMatch(/retrying/));
  expect(errors).toHaveBeenCalled();
  channel.dispose();
});
