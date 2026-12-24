/** Context for the jobs channel: in production main.tsx mounts it; tests
 *  inject one with a fake socket (`test/fixtures.fakeJobsChannel`). */

import { isTauri } from "@tauri-apps/api/core";
import { createContext, useContext, useState, type ReactNode } from "react";

import { JobsChannel } from "./channel";
import { openJobEvents } from "./desktop";

const JobsContext = createContext<JobsChannel | null>(null);

export function JobsProvider({ channel, children }: { channel?: JobsChannel; children: ReactNode }) {
  // One instance per mount: the channel survives re-renders and StrictMode.
  const [value] = useState(() => channel ?? defaultChannel());
  return <JobsContext.Provider value={value}>{children}</JobsContext.Provider>;
}

export function useJobsChannel(): JobsChannel {
  const channel = useContext(JobsContext);
  if (!channel) throw new Error("useJobsChannel used outside a JobsProvider");
  return channel;
}

function defaultChannel(): JobsChannel {
  if (isTauri()) return new JobsChannel("", openJobEvents);
  const protocol = window.location.protocol === "https:" ? "wss" : "ws";
  return new JobsChannel(`${protocol}://${window.location.host}/ws/jobs`);
}
