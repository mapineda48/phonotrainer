/** What the Rust side says of itself: its version, the open library and the components. Each
 *  hook asks once and then follows the changes. */

import { useEffect, useState } from "react";

import { api } from "../api";
import { COMPONENTS_EVENT, LIBRARY_EVENT, type AppInfo, type Component, type LibraryInfo } from "../bindings";
import { onDesktopEvent } from "../desktop/events";

/** null until it is known, and wherever there is no Rust side to ask. */
export function useAppInfo(): AppInfo | null {
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    api.appInfo().then(setInfo, () => undefined);
  }, []);
  return info;
}

/** Listens first and asks after, so that no change falls in between. */
function useLive<T>(event: string, ask: () => Promise<T>): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let told = false;
    let gone = false;
    const stop = onDesktopEvent<T>(event, (news) => {
      told = true;
      setValue(news);
    });
    ask().then(
      (answer) => {
        // an event is newer than the answer to a question asked before it
        if (!told && !gone) setValue(answer);
      },
      () => undefined,
    );
    return () => {
      gone = true;
      stop();
    };
  }, [event, ask]);
  return value;
}

export const useLibraryInfo = (): LibraryInfo | null => useLive(LIBRARY_EVENT, api.libraryInfo);
export const useComponents = (): Component[] | null => useLive(COMPONENTS_EVENT, api.components);
