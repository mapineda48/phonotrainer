/** The jobs channel's transport in the desktop application: Tauri events in the shape of a
 *  WebSocket. Everything arrives through one event, the snapshot included, so messages are
 *  applied in the order the application sent them. */

import { listen } from "@tauri-apps/api/event";

import { api } from "../api";
import { JOBS_EVENT } from "../bindings";
import type { JobsMessage, JobsSocket } from "./channel";

export function openJobEvents(): JobsSocket {
  let closed = false;
  let unlisten: (() => void) | null = null;
  const socket: JobsSocket = {
    onopen: null,
    onmessage: null,
    onclose: null,
    close() {
      if (closed) return;
      closed = true;
      unlisten?.();
      socket.onclose?.();
    },
  };

  // Listen first, ask for the snapshot after: nothing that happens in between is missed.
  void (async () => {
    try {
      unlisten = await listen<JobsMessage>(JOBS_EVENT, ({ payload }) => {
        if (!closed) socket.onmessage?.({ data: payload });
      });
      if (closed) return unlisten();
      await api.watchJobs();
      socket.onopen?.();
    } catch (error) {
      console.error("Could not listen to the jobs:", error);
      socket.close();
    }
  })();
  return socket;
}
