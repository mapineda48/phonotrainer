#!/usr/bin/env python3
"""Runs a Gradle command of :baselineprofile with the host-side fake computer behind it (architecture 21.6).

The Baseline Profile generator and the benchmarks drive the unmodified app on the managed emulator, so their clips
come the way a learner's do: the app pairs with a computer and syncs. The computer is WP-06's host-side fake computer
(`scripts/device-qa/host_computer.py`, server-contract 12): the real server code with synthetic analyses and a
downloader that refuses every link, on throwaway directories. Nothing reaches a site or the owner's computer.

This script listens on this computer's loopback for a line-based harness, starts the fake computer while Gradle
builds, appends the harness's address to the command as the instrumentation argument `hostComputer`
(`10.0.2.2:<port>`, the emulator's alias of the loopback), runs the command and stops the fake computer when it ends.
A test asks the harness, one command per connection, one line back:

- `computer`: `ok 10.0.2.2:<port> <seeded job id>`, once the fake computer has started, seeded its one finished clip
  and finished `--clips` minus one more added through its web API (NFR-02 measures Home "with 20 clips"); a command
  that comes earlier waits for that, at most START_TIMEOUT_S (the tests wait longer, `HostComputer.kt`);
- `pair`: `ok <six digits>`, a fresh single-use pairing code (it lives five minutes); codes go through the pipes and
  the socket only, never to a file or a log.

This is the protocol of the `:qasmoke` harness (build-logic `HostComputer.kt`), so the tests here can move to it.

Usage, from android/ (inside the GMD lock, scripts/device-qa/gmd_lock.py):
    python baselineprofile/with_fake_computer.py [--clips 20] -- ./gradlew :app:generateBaselineProfile
    python baselineprofile/with_fake_computer.py -- ./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ANDROID = HERE.parent
HOST_COMPUTER = ANDROID / "scripts" / "device-qa" / "host_computer.py"
WINDOWS = os.name == "nt"

ARGUMENT = "hostComputer"
EMULATOR_HOST = "10.0.2.2"
LOOPBACK = "127.0.0.1"
DEFAULT_CLIPS = 20

READY_TIMEOUT_S = 180.0
COMMAND_TIMEOUT_S = 30.0
SEED_TIMEOUT_S = 300.0
STOP_TIMEOUT_S = 30.0
# The longest a start can take: ready, the extra clips (a web request may be in flight at the seeding's deadline). The
# tests' ANSWER_TIMEOUT_MS (HostComputer.kt) is longer, so a slow start fails here, with its reason, not there.
START_TIMEOUT_S = READY_TIMEOUT_S + SEED_TIMEOUT_S + COMMAND_TIMEOUT_S

EMULATOR_LINE = re.compile(r"emulator: (10\.0\.2\.2:([0-9]{1,5}))")
SEED_LINE = re.compile(r"seeded clip: (\S+)")
THROWAWAY_LINE = re.compile(r"throwaway directory: (.+)")
CODE_LINE = re.compile(r"pairing code: ([0-9]{6})\b.*")
MEDIA_SUFFIXES = (".mp4", ".wav")


class Announcement:
    """What the fake computer says before "ready" (host_computer.py's module docstring)."""

    def __init__(self) -> None:
        self.emulator: str | None = None
        self.port: int | None = None
        self.seed: str | None = None
        self.throwaway: Path | None = None

    def read(self, line: str) -> None:
        if match := EMULATOR_LINE.fullmatch(line):
            self.emulator, self.port = match.group(1), int(match.group(2))
        elif match := SEED_LINE.fullmatch(line):
            self.seed = match.group(1)
        elif match := THROWAWAY_LINE.fullmatch(line):
            self.throwaway = Path(match.group(1))


def code_of(line: str) -> str | None:
    """The code of a "pairing code: …" line, or None."""
    match = CODE_LINE.fullmatch(line)
    return match.group(1) if match else None


def redact(line: str) -> str:
    """[line] as this script prints it: no pairing code, no path of this computer."""
    if CODE_LINE.fullmatch(line):
        return "pairing code: (passed to the test, not logged)"
    if THROWAWAY_LINE.fullmatch(line):
        return "throwaway directory: (in the system temporary directory, deleted at exit)"
    return line


def gradle_command(command: list[str], harness_port: int, windows: bool = WINDOWS) -> list[str]:
    """[command] with the harness's address as an instrumentation argument; on Windows `./gradlew` is the `.bat`."""
    if not command:
        raise ValueError("no command after --")
    first = command[0]
    if windows and first in ("./gradlew", "gradlew", ".\\gradlew"):
        first = str(ANDROID / "gradlew.bat")
    argument = f"-Pandroid.testInstrumentationRunnerArguments.{ARGUMENT}={EMULATOR_HOST}:{harness_port}"
    return [first, *command[1:], argument]


class FakeComputer:
    """host_computer.py as a child process: its lines followed, its commands written to its standard input."""

    def __init__(self, clips: int, python: str = sys.executable, say=print) -> None:
        self.say = say
        command = [python, "-B", str(HOST_COMPUTER), "--port", "0", "--analysis-seconds", "0.2"]
        environment = dict(os.environ, PYTHONUTF8="1", PYTHONIOENCODING="utf-8")
        # Started in the system temporary directory: nothing it writes lands in the repository.
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, text=True, encoding="utf-8", bufsize=1,
                                        cwd=tempfile.gettempdir(), env=environment)
        self.lines: queue.Queue[str | None] = queue.Queue()
        threading.Thread(target=self._follow, name="fake-computer-output", daemon=True).start()
        self.announcement = Announcement()
        try:
            self._await(READY_TIMEOUT_S, "ready", lambda line: self.announcement.read(line) or line == "ready")
            if self.announcement.emulator is None or self.announcement.seed is None:
                raise RuntimeError("the fake computer said ready before its address and seeded clip")
            self._seed(clips - 1)
        except BaseException:
            self.close()
            raise

    def _follow(self) -> None:
        for line in self.process.stdout:
            line = line.rstrip("\r\n")
            self.lines.put(line)
            self.say(f"fake computer: {redact(line)}")
        self.lines.put(None)

    def _await(self, timeout: float, what: str, done) -> None:
        deadline = time.monotonic() + timeout
        while True:
            left = deadline - time.monotonic()
            if left <= 0:
                raise RuntimeError(f"no {what} from host_computer.py within {timeout:.0f} s")
            try:
                line = self.lines.get(timeout=left)
            except queue.Empty:
                continue
            if line is None:
                raise RuntimeError(f"host_computer.py exited ({self.process.wait()}) before {what}")
            if done(line):
                return

    @property
    def address(self) -> str:
        return self.announcement.emulator

    @property
    def seeded(self) -> str:
        return self.announcement.seed

    def api(self, method: str, path: str, body: dict | None = None):
        data = None if body is None else json.dumps(body).encode("utf-8")
        request = urllib.request.Request(f"http://{LOOPBACK}:{self.announcement.port}{path}", data=data,
                                         method=method, headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=COMMAND_TIMEOUT_S) as answer:
            return json.loads(answer.read().decode("utf-8"))

    def _seed(self, more: int) -> None:
        """`more` finished clips besides the seeded one, from copies of its media, through the web API."""
        if more <= 0:
            return
        seed_dir = self.announcement.throwaway / "seed" if self.announcement.throwaway else None
        found = seed_dir.iterdir() if seed_dir and seed_dir.is_dir() else []
        media = [path for path in found if path.suffix in MEDIA_SUFFIXES]
        if not media:
            raise RuntimeError("the fake computer's seed media was not found")
        source = media[0]
        deadline = time.monotonic() + SEED_TIMEOUT_S
        for number in range(2, more + 2):
            if time.monotonic() >= deadline:
                break
            copy = source.with_name(f"Synthetic clip {number:02d}{source.suffix}")
            shutil.copyfile(source, copy)
            self.api("POST", "/api/jobs", {"path": str(copy)})
        while time.monotonic() < deadline:
            jobs = self.api("GET", "/api/jobs")
            failed = [job for job in jobs if job.get("status") in ("error", "cancelled")]
            if failed:
                raise RuntimeError(f"{len(failed)} seeded clip(s) did not finish: {failed[0].get('error')}")
            if sum(job.get("status") == "done" for job in jobs) >= more + 1:
                self.say(f"fake computer: {more + 1} finished clips")
                return
            time.sleep(0.25)
        raise RuntimeError(f"the {more} extra clips did not finish within {SEED_TIMEOUT_S:.0f} s")

    def new_code(self) -> str:
        # A code that came after its caller stopped waiting is still queued, and pair replaces it: never hand it out.
        self._drain()
        self._send("pair")
        codes: list[str] = []

        def found(line: str) -> bool:
            code = code_of(line)
            if code is not None:
                codes.append(code)
            return code is not None

        self._await(COMMAND_TIMEOUT_S, "a pairing code", found)
        return codes[0]

    def _drain(self) -> None:
        """Drops the lines already followed and not read; the end-of-output mark stays for `_await`."""
        while True:
            try:
                line = self.lines.get_nowait()
            except queue.Empty:
                return
            if line is None:
                self.lines.put(None)
                return

    def _send(self, command: str) -> None:
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()

    def close(self) -> None:
        if self.process.poll() is None:
            try:
                self._send("quit")
            except OSError:
                pass
            try:
                self.process.wait(STOP_TIMEOUT_S)
            except subprocess.TimeoutExpired:
                self.say("fake computer: no exit after quit; stopping it (its throwaway directory may stay)")
                self.process.kill()
                self.process.wait()


class Harness:
    """The line-based harness on the loopback; the fake computer starts on `prepare` or on the first command."""

    def __init__(self, start, say=print) -> None:
        self.start, self.say = start, say
        self.server = socket.create_server((LOOPBACK, 0))
        self.port = self.server.getsockname()[1]
        self.lock = threading.Lock()
        self.computer = None
        self.failure: str | None = None
        threading.Thread(target=self._serve, name="harness", daemon=True).start()

    def _serve(self) -> None:
        while True:
            try:
                client, _ = self.server.accept()
            except OSError:
                return
            with client:
                client.settimeout(COMMAND_TIMEOUT_S)
                try:
                    command = client.makefile("r", encoding="utf-8").readline().strip()
                    client.sendall((self.reply(command) + "\n").encode("utf-8"))
                except OSError as gone:
                    self.say(f"harness: the test left before its answer ({gone})")

    def reply(self, command: str) -> str:
        with self.lock:
            try:
                if command == "computer":
                    computer = self._computer()
                    return f"ok {computer.address} {computer.seeded}"
                if command == "pair":
                    return f"ok {self._computer().new_code()}"
                return "error unknown command (computer, pair)"
            except Exception as failed:      # the test reads the reason on the device
                return f"error {failed}"

    def prepare(self) -> threading.Thread:
        """Starts the fake computer in the background (while Gradle builds); a command waits for it to be ready."""

        def start() -> None:
            with self.lock:
                try:
                    self._computer()
                except RuntimeError:
                    pass                # kept in self.failure, the reason every command answers

        thread = threading.Thread(target=start, name="fake-computer-start", daemon=True)
        thread.start()
        return thread

    def _computer(self):
        if self.computer is not None:
            return self.computer
        if self.failure is not None:
            raise RuntimeError(self.failure)
        try:
            self.computer = self.start()
        except Exception as failed:
            self.failure = f"the host-side fake computer did not start: {failed}"
            raise RuntimeError(self.failure) from failed
        return self.computer

    def close(self) -> None:
        self.server.close()
        with self.lock:
            if self.computer is not None:
                self.computer.close()
                self.computer = None


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if "--" not in argv:
        print("usage: with_fake_computer.py [--clips N] [--python PATH] -- ./gradlew <tasks>", file=sys.stderr)
        return 2
    split = argv.index("--")
    parser = argparse.ArgumentParser(description="Runs a command with the host-side fake computer behind it.")
    parser.add_argument("--clips", type=int, default=DEFAULT_CLIPS, help="finished clips on the fake computer")
    parser.add_argument("--python", default=sys.executable, help="the interpreter that starts host_computer.py")
    args = parser.parse_args(argv[:split])
    harness = Harness(lambda: FakeComputer(max(1, args.clips), python=args.python))
    try:
        command = gradle_command(argv[split + 1:], harness.port)
        print(f"harness: {LOOPBACK}:{harness.port} ({EMULATOR_HOST}:{harness.port} from the emulator)", flush=True)
        harness.prepare()
        return subprocess.call(command, cwd=ANDROID)
    finally:
        harness.close()


if __name__ == "__main__":
    sys.exit(main())
