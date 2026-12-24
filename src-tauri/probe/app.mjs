// Starts the probe build of the application, drives its window over the DevTools protocol
// and closes it. Node 22 has all this needs: fetch, WebSocket.

import { execFile, spawn } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const run = promisify(execFile);

/** Command line shared by the scripts. */
export function options(extra = {}) {
  const { values } = parseArgs({
    options: {
      exe: { type: "string", default: path.join(REPO, "target", "release", "phonotrainer-desktop.exe") },
      /** Folder made by make-media.mjs. */
      media: { type: "string", default: "" },
      /** Where screenshots, results and the web view's profile go. */
      out: { type: "string" },
      port: { type: "string", default: "9333" },
      ...extra,
    },
  });
  if (!values.out || !existsSync(values.exe)) {
    console.error(`--out is required, and ${values.exe} must be built with --features probe (see README.md)`);
    process.exit(2);
  }
  mkdirSync(values.out, { recursive: true });
  return values;
}

export async function launch({ exe, media, out, port, cap, bypassCsp = false }) {
  // A profile of its own: the settings of whoever runs this stay as they are.
  const profile = path.resolve(out, "webview");
  rmSync(profile, { recursive: true, force: true });
  const child = spawn(exe, [], {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: profile,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
        `--remote-debugging-port=${port} --disable-backgrounding-occluded-windows --disable-renderer-backgrounding`,
      PHONOTRAINER_PROBE_MEDIA: path.resolve(media),
      RUST_LOG: "phonotrainer_desktop=debug",
      NO_COLOR: "1",
      ...(cap ? { PHONOTRAINER_PROBE_CAP: String(cap) } : {}),
    },
    stdio: ["ignore", "inherit", "pipe"],
  });
  const log = [];
  child.stderr.setEncoding("utf8").on("data", (text) => log.push(text));
  const exited = new Promise((resolve) => child.once("exit", resolve));

  const close = async () => {
    // As the user closes it; by force only if that is not enough.
    await run("taskkill", ["/PID", String(child.pid)]).catch(() => undefined);
    const code = await Promise.race([exited, sleep(10_000, "timeout")]);
    if (code === "timeout") await run("taskkill", ["/PID", String(child.pid), "/T", "/F"]).catch(() => undefined);
    return code;
  };

  try {
    const page = await connect(await target(port), { bypassCsp });
    return {
      ...page,
      close: async () => {
        page.disconnect();
        return close();
      },
      /** What the media protocol answered since the last call. */
      mediaLog() {
        const lines = log.join("").split("\n").filter((line) => line.includes(" media "));
        log.length = 0;
        const sizes = lines.map((line) => Number(/bytes=(\d+)$/.exec(line.trim())?.[1] ?? 0));
        return { requests: lines.length, bytes: sizes.reduce((a, b) => a + b, 0), lines };
      },
      log: () => log.join(""),
      memory: () => memory(child.pid, profile),
    };
  } catch (error) {
    await close();
    throw new Error(`the application did not answer: ${error.message}\n${log.join("")}`);
  }
}

async function target(port) {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    const pages = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
    const page = pages.find((p) => p.type === "page" && /tauri\.localhost|localhost:5173/.test(p.url));
    if (page) return page.webSocketDebuggerUrl;
    await sleep(500);
  }
  throw new Error("no page to debug after 60 s");
}

async function connect(url, { bypassCsp }) {
  const socket = new WebSocket(url);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = () => reject(new Error("no DevTools connection"));
  });
  let last = 0;
  const pending = new Map();
  const listeners = new Map();
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    if (message.id) {
      const { resolve, reject } = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) reject(new Error(message.error.message));
      else resolve(message.result);
    } else for (const listener of listeners.get(message.method) ?? []) listener(message.params);
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      last += 1;
      pending.set(last, { resolve, reject });
      socket.send(JSON.stringify({ id: last, method, params }));
    });
  const on = (method, listener) => listeners.set(method, [...(listeners.get(method) ?? []), listener]);

  const problems = [];
  on("Runtime.exceptionThrown", ({ exceptionDetails: e }) =>
    problems.push(`exception: ${e.exception?.description ?? e.text}`));
  on("Runtime.consoleAPICalled", ({ type, args }) => {
    if (type === "error" || type === "warning") problems.push(`console.${type}: ${args.map((a) => a.value ?? a.description).join(" ")}`);
  });
  on("Log.entryAdded", ({ entry }) => {
    if (entry.level === "error" || entry.level === "warning") problems.push(`${entry.source} ${entry.level}: ${entry.text} ${entry.url ?? ""}`);
  });
  await Promise.all(["Page", "Runtime", "Log"].map((domain) => send(`${domain}.enable`)));
  if (bypassCsp) await send("Page.setBypassCSP", { enabled: true });

  /** Run a function of this script inside the page, as if the user had just clicked. */
  const evaluate = async (fn, ...args) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", {
      expression: `(${fn})(...${JSON.stringify(args)})`,
      awaitPromise: true,
      returnByValue: true,
      userGesture: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };

  return {
    send,
    on,
    evaluate,
    /** Exceptions, console errors and refused requests since the last call. */
    problems: () => problems.splice(0),
    disconnect: () => socket.close(),
    async open(route) {
      const loaded = new Promise((resolve) => on("Page.loadEventFired", resolve));
      await evaluate((to) => void (window.location.href = to), route);
      await loaded;
    },
    async screenshot(file) {
      const { data } = await send("Page.captureScreenshot", { format: "png" });
      writeFileSync(file, Buffer.from(data, "base64"));
    },
  };
}

/** Private megabytes of the application and of each kind of web view process. */
async function memory(pid, profile) {
  const script =
    `Get-CimInstance Win32_Process -Filter "ProcessId=${pid} OR Name='msedgewebview2.exe'" | ` +
    `Where-Object { $_.ProcessId -eq ${pid} -or $_.CommandLine -like '*${profile}*' } | ` +
    `ForEach-Object { [pscustomobject]@{ kind = if ($_.ProcessId -eq ${pid}) { 'application' } ` +
    `elseif ($_.CommandLine -match '--type=([\\w-]+)') { $Matches[1] } else { 'browser' }; ` +
    `mb = (Get-Process -Id $_.ProcessId).PrivateMemorySize64 / 1MB } } | ConvertTo-Json -Compress`;
  const { stdout } = await run("pwsh", ["-NoProfile", "-Command", script]);
  const kinds = {};
  for (const { kind, mb } of [JSON.parse(stdout)].flat()) kinds[kind] = (kinds[kind] ?? 0) + mb;
  kinds.total = Object.values(kinds).reduce((a, b) => a + b, 0);
  return Object.fromEntries(Object.entries(kinds).map(([kind, mb]) => [kind, Math.round(mb)]));
}

export { sleep };
