import { execFileSync } from "node:child_process";

/** A folder as old programs of Windows know it (`PROGRA~1` for `Program Files`), which is how some
 *  builds name it. The same folder where the disk has no such names. */
export function shortPath(folder) {
  if (process.platform !== "win32") return folder;
  const script = `for %I in ("${folder}") do @echo %~sI`;
  return execFileSync("cmd.exe", ["/d", "/c", script], { encoding: "utf8", windowsVerbatimArguments: true }).trim();
}
