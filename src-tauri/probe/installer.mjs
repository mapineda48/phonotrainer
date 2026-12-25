// Installs the application without a question, looks at what it left in the computer, starts it,
// uninstalls it and checks that nothing stays.
//
//   node src-tauri/probe/installer.mjs --installer <setup.exe> --out <folder>
//
// Only with an installer made with probe/installer.json, which has another name and another
// identifier: the real application and the data of whoever runs this are never touched. It stops
// at the first thing that is not as it should be, after trying to uninstall.

import { execFile, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs, promisify } from "node:util";

import { launch, sleep } from "./app.mjs";

const NAME = "PhonoTrainer Probe";
const { identifier, productName } = JSON.parse(readFileSync(new URL("installer.json", import.meta.url), "utf8"));
const conf = JSON.parse(readFileSync(new URL("../tauri.conf.json", import.meta.url), "utf8"));
const publisher = conf.bundle.publisher;
const { values: args } = parseArgs({
  options: { installer: { type: "string" }, out: { type: "string" }, port: { type: "string", default: "9344" } },
});
if (!args.out || !args.installer || !path.basename(args.installer).startsWith(`${NAME}_`) || productName !== NAME) {
  console.error(`--out and --installer are required, and the installer must be the one of "${NAME}" (see README.md)`);
  process.exit(2);
}

const run = promisify(execFile);
const pwsh = async (script) => (await run("pwsh", ["-NoProfile", "-Command", script])).stdout.trim();
const folder = path.resolve(args.out, "installed");
const uninstaller = path.join(folder, "uninstall.exe");
const program = path.join(folder, "phonotrainer-desktop.exe");
/** Where the application of this name would have its data. */
const data = path.join(process.env.LOCALAPPDATA, identifier);
const UNINSTALL = `HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${NAME}`;
const OWN_KEY = `HKCU:\\Software\\${publisher}\\${NAME}`;

const check = (what, right) => {
  if (!right) throw new Error(`not as it should be: ${what}`);
};
const has = async (key) => (await pwsh(`Test-Path '${key}'`)) === "True";
/** The links to the application that a user would see. */
async function shortcuts() {
  const places = JSON.parse(await pwsh("@([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs')) | ConvertTo-Json"));
  return places.filter(existsSync).flatMap((place) =>
    readdirSync(place, { recursive: true })
      .filter((name) => path.basename(name) === `${NAME}.lnk`)
      .map((name) => path.join(place, name)),
  );
}
async function traces() {
  const found = await shortcuts();
  for (const key of [UNINSTALL, OWN_KEY]) if (await has(key)) found.push(key);
  for (const place of [folder, data]) if (existsSync(place)) found.push(place);
  return found;
}
/** NSIS wants `/D=` last and without quotes, also with spaces in it. */
const start = (file, ...options) =>
  new Promise((resolve, reject) => {
    spawn(file, options, { windowsVerbatimArguments: true, stdio: "ignore" }).once("exit", resolve).once("error", reject);
  });
const install = async () => check("the installer ends well", (await start(args.installer, "/S", `/D=${folder}`)) === 0);
async function uninstall(...options) {
  // It goes on in a copy of itself, since it could not delete its own file.
  await start(uninstaller, "/S", ...options);
  for (let tries = 0; existsSync(program) || (await has(UNINSTALL)); tries += 1) {
    check("the uninstaller ends within a minute", tries < 60);
    await sleep(1000);
  }
  await sleep(1000);
}

const report = {};
const before = await traces();
if (before.length) {
  console.error(`something of an earlier run is there, delete it first:\n${before.join("\n")}`);
  process.exit(2);
}
mkdirSync(args.out, { recursive: true });
let app;
try {
  const bytes = readFileSync(args.installer);
  report.installer = { file: path.basename(args.installer), megabytes: +(bytes.length / 1e6).toFixed(1) };
  check("it runs as whoever starts it", bytes.includes('level="asInvoker"'));

  await install();
  // Deleting the data, further down, deletes the folder with the name of the identifier.
  check("it is the installer of the probe", identifier !== conf.identifier && readFileSync(program).includes(identifier));
  report.files = Object.fromEntries(
    readdirSync(folder, { recursive: true }).map((name) => [name, statSync(path.join(folder, name)).size]),
  );
  for (const name of ["LICENSE.txt", "THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt", "msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"]) {
    check(`${name} is installed`, report.files[name] > 0);
  }
  report.entry = JSON.parse(await pwsh(`Get-ItemProperty '${UNINSTALL}' | Select-Object DisplayName, DisplayVersion, Publisher, DisplayIcon, UninstallString, EstimatedSize, HelpLink | ConvertTo-Json`));
  check("the entry of the list of applications", report.entry.DisplayName === NAME && report.entry.Publisher === publisher);
  report.shortcuts = (await shortcuts()).length;
  check("there is a shortcut", report.shortcuts > 0);
  report.about = JSON.parse(await pwsh(`(Get-Item '${program}').VersionInfo | Select-Object ProductName, ProductVersion, FileDescription, CompanyName, LegalCopyright | ConvertTo-Json`));

  app = await launch({ exe: program, out: args.out, port: args.port });
  await app.see("Library");
  // What a clean Windows does not have must come from here, although this computer has it.
  const loaded = (await pwsh(`(Get-Process -Id ${app.pid}).Modules.FileName`)).split(/\r?\n/);
  // msvcp_win.dll is another one, which is part of Windows.
  report.runtime = loaded.filter((file) => /\\(msvcp|vcruntime|concrt|vccorlib)\d[^\\]*$/i.test(file));
  check("it uses the runtime that came with it", report.runtime.length >= 4 && report.runtime.every((file) => path.dirname(file).toLowerCase() === folder.toLowerCase()));
  // The rest is of Windows, in its own folders.
  report.elsewhere = loaded.filter((file) => file && ![folder, process.env.SystemRoot].some((place) => file.toLowerCase().startsWith(place.toLowerCase())));
  await app.open("/settings/licenses");
  // The end of the list, which is not laid out until somebody gets there.
  await app.waitUntil("the licenses", () => app.evaluate(() => document.body.textContent.includes("THE INTERFACE")));
  await app.screenshot(path.join(args.out, "licenses.png"));
  report.problems = app.problems();
  check("it closes well", (await app.close()) === 0);
  app = undefined;

  // As if the user had worked with it.
  const precious = path.join(data, "library", "precious.txt");
  mkdirSync(path.dirname(precious), { recursive: true });
  writeFileSync(precious, "an analysis");
  await install();
  check("installing again keeps the analyses", existsSync(precious));
  await uninstall();
  check("uninstalling keeps the analyses", existsSync(precious));
  report.staysAfterUninstalling = (await traces()).map((place) => (place === data ? "the data of the user" : place));
  check("nothing else stays", report.staysAfterUninstalling.join() === "the data of the user");

  await install();
  await uninstall("/DELETEAPPDATA");
  report.staysAfterAlsoDeletingTheData = await traces();
  check("nothing stays", report.staysAfterAlsoDeletingTheData.length === 0);
  report.passed = true;
} catch (error) {
  report.failed = error.message;
  process.exitCode = 1;
  await app?.close();
  // Without the data: what failed may be whose it is.
  if (existsSync(uninstaller)) await uninstall().catch(() => undefined);
}
writeFileSync(path.join(args.out, "installer.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
