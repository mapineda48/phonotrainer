// Starts the application twice: the second time has to bring back the window of the first and end.
// Another probe, with other data, has to run beside it.
//
//   node src-tauri/probe/single.mjs --out <folder>

import { execFile, spawn } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import path from "node:path";
import { promisify } from "node:util";

import { environment, launch, options, sleep } from "./app.mjs";

const args = options();
const run = promisify(execFile);
const check = (what, right) => {
  if (!right) throw new Error(`not as it should be: ${what}`);
};

const USER32 = `Add-Type -Namespace Probe -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
'@
`;
/** `script` has the window of a process in `$window`. It is not its MainWindowHandle, which may be
 *  the invisible one where the second start leaves its message. */
async function ofWindow(pid, script) {
  const find = `$window = [IntPtr]::Zero; $owner = 0
do {
  $window = [Probe.User]::FindWindowExW([IntPtr]::Zero, $window, [NullString]::Value, 'PhonoTrainer')
  [void][Probe.User]::GetWindowThreadProcessId($window, [ref]$owner)
} until ($window -eq [IntPtr]::Zero -or $owner -eq ${pid})
if ($window -eq [IntPtr]::Zero) { throw 'it has no window' }
`;
  const { stdout } = await run("pwsh", ["-NoProfile", "-Command", USER32 + find + script]);
  return stdout.trim();
}
const isMinimized = async (pid) => (await ofWindow(pid, "[Probe.User]::IsIconic($window)")) === "True";

/** Starts it again, and waits for it to end. */
async function startAgain() {
  const started = Date.now();
  const child = spawn(args.exe, [], { env: environment(args), stdio: "ignore" });
  const code = await Promise.race([new Promise((resolve) => child.once("exit", resolve)), sleep(20_000, "it goes on")]);
  if (code !== 0) child.kill();
  check(`the second one ends well: ${code}`, code === 0);
  return Date.now() - started;
}

const report = {};
const first = await launch(args);
let other;
try {
  await first.see("Library");
  const minimize = 6;
  await ofWindow(first.pid, `[Probe.User]::ShowWindow($window, ${minimize})`);
  check("it is minimized", await isMinimized(first.pid));
  report.secondEndsAfterMs = await startAgain();
  await sleep(500);
  check("the window is back", !(await isMinimized(first.pid)));
  // Windows only lets the program the user is working with give the front away. When a script
  // starts the second one, it may refuse.
  report.isInFront = (await ofWindow(first.pid, "[Probe.User]::GetForegroundWindow() -eq $window")) === "True";
  report.secondEndsAfterMsAgain = await startAgain();
  await first.open("/settings");
  await first.see("Library folder");
  await first.notSee("Your library is not open");

  const beside = path.join(args.out, "beside");
  mkdirSync(beside, { recursive: true });
  other = await launch({ ...args, out: beside, port: String(Number(args.port) + 1) });
  await other.see("Library");
  check("each has its data", existsSync(path.join(beside, "data", "library")));
  await first.see("Library folder");
  report.problems = [...first.problems(), ...other.problems()];
  report.passed = true;
} catch (error) {
  report.failed = error.message;
  process.exitCode = 1;
} finally {
  report.exitCodes = [await other?.close(), await first.close()];
}
console.log(JSON.stringify(report, null, 2));
