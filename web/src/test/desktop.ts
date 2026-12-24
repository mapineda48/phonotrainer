/** Makes a test run as if inside the desktop application. */

import { clearMocks, mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { onTestFinished } from "vitest";

/** `answer` stands for the Rust side: it gets each command and returns or throws. */
export function insideDesktop(answer: (command: string, args: unknown) => unknown): void {
  const scope = globalThis as { isTauri?: boolean };
  scope.isTauri = true;
  mockIPC(answer, { shouldMockEvents: true });
  mockConvertFileSrc("windows");
  onTestFinished(() => {
    delete scope.isTauri;
    clearMocks();
  });
}
