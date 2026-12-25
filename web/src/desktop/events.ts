/** Events of the Rust side, for as long as something listens. */

import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** Calls `hear` with each message until the returned function is called. Outside the desktop
 *  nothing ever arrives. */
export function onDesktopEvent<T>(event: string, hear: (message: T) => void): () => void {
  if (!isTauri()) return () => undefined;
  let stopped = false;
  let unlisten: (() => void) | null = null;
  listen<T>(event, ({ payload }) => {
    if (!stopped) hear(payload);
  }).then(
    (stop) => {
      if (stopped) stop();
      else unlisten = stop;
    },
    (error: unknown) => console.error(`Could not listen to “${event}”:`, error),
  );
  return () => {
    stopped = true;
    unlisten?.();
  };
}
