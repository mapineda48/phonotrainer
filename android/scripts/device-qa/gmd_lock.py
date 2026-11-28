#!/usr/bin/env python3
"""Runs a command while holding the one Gradle Managed Device lock of this computer (architecture 21.5; work-plan 1.2).

Every copy of the project shares the one managed AVD, so only one GMD run may happen at a time. The lock is an
exclusive flock(2) on a file outside the repository, the same kind of lock util-linux `flock FILE command` takes, so
this script and `flock` users of the same file exclude each other. On Windows it is a lock on the file's first byte
(msvcrt.locking), which excludes the other users of this script (image_check.py included), not `flock`.

Usage:
  gmd_lock.py [--timeout SECONDS] [--lock-file PATH] -- ./gradlew :app:pixel9Api36DebugAndroidTest ...
  gmd_lock.py --status        say whether the lock is free (exit 0) or held (exit 1)
  gmd_lock.py --where         print the lock file in use

The lock file is PHONOTRAINER_GMD_LOCK when set, otherwise ~/.cache/phonotrainer-orch/android/scratchpad/locks/
gmd.lock (the file the orchestration's `flock` users share). The command's exit status is returned; 75 means the lock
was not acquired before the timeout. The child does not inherit the lock descriptor, so a daemon it leaves behind
(the Gradle daemon) does not keep the lock. On Windows every spelling of the wrapper runs `gradlew.bat`: `./gradlew`,
`gradlew`, `./gradlew.bat`, `.\\gradlew.bat` and `gradlew.bat`.

A list of packages or classes runs as one Gradle run per item, one after the other under the same hold of the lock:
`-Pandroid.testInstrumentationRunnerArguments.package=<a>,<b>` runs `package=<a>`, then `package=<b>` (`class=` alike),
and the first non-zero status is returned once every run has ended. Android Gradle Plugin 9.4 hands the runner
arguments to its test engine as one `key=value,key=value` string, which the engine cuts at every comma, keeping only
the pieces with exactly one `=`: a list given to one run would run its first item only, and a value with `=` would be
dropped. So a comma in any other runner argument (`notPackage`, `notClass`, ...), a value with `=`, and two lists in
one command are refused before the lock is taken (exit 2). Each run writes the module's test reports afresh, so the
reports left at the end are the last run's; the console has every run's results.

Before each run, under the lock, a stale count of managed devices in use is reset (decisions I-26). The Android Gradle
Plugin counts them in `<AVD home>/gradle-managed/active_gradle_devices` (`MDLockCount N`); a run killed while it holds
the device leaves N behind, and every later run of every copy then waits 600 s and fails with "Could not acquire device
lock". So when N > 0 while no emulator process runs on this computer (`tasklist` on Windows, `ps` elsewhere), the
count is set to 0, under the plugin's own lock file when it exists, and a line on standard error says so. The AVD home
is found as the plugin finds it: ANDROID_AVD_HOME, otherwise `avd` under ANDROID_USER_HOME, otherwise `.android/avd`
under ANDROID_PREFS_ROOT, ANDROID_SDK_HOME or the user's home (USERPROFILE on Windows, HOME elsewhere). Nothing is
changed when an emulator runs, when the process list cannot be read or when the plugin holds its lock.
"""

from __future__ import annotations

import argparse
import csv
import errno
import os
import re
import signal
import subprocess
import sys
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path, PurePath, PurePosixPath, PureWindowsPath
from typing import Callable

ENV_VAR = "PHONOTRAINER_GMD_LOCK"
EX_TEMPFAIL = 75
EX_USAGE = 2
WINDOWS = os.name == "nt"

RUNNER_ARGUMENT = "android.testInstrumentationRunnerArguments."
# Inclusion filters: one run per item gives the union of the items, which is what the list asks for.
SPLIT_KEYS = ("package", "class")
PROJECT_PROPERTY_FLAGS = ("-P", "--project-prop")

if WINDOWS:
    import msvcrt

    def _try_lock(fd: int) -> bool:
        """True when the lock was taken. LockFile refuses at once when another handle holds the byte, works on a
        read-only handle and past the end of the file."""
        os.lseek(fd, 0, os.SEEK_SET)
        try:
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
            return True
        except OSError as error:
            if error.errno in (errno.EACCES, errno.EDEADLOCK):
                return False
            raise

    def _unlock(fd: int) -> None:
        # Windows does not say when it releases the lock of a closed handle, so it is released first.
        os.lseek(fd, 0, os.SEEK_SET)
        msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)

    # Java's FileChannel.lock() is LockFileEx over the whole file, which the lock of its first byte overlaps.
    _try_record_lock, _record_unlock = _try_lock, _unlock
else:
    import fcntl

    def _try_lock(fd: int) -> bool:
        """True when the lock was taken."""
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return True
        except OSError as error:
            if error.errno in (errno.EWOULDBLOCK, errno.EAGAIN):
                return False
            raise

    def _unlock(fd: int) -> None:
        pass  # closing the descriptor releases the lock

    def _try_record_lock(fd: int) -> bool:
        """A POSIX record lock, the kind Java's FileChannel.lock() takes (flock(2) locks are a separate kind)."""
        try:
            fcntl.lockf(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return True
        except OSError as error:
            if error.errno in (errno.EACCES, errno.EAGAIN, errno.EWOULDBLOCK):
                return False
            raise

    def _record_unlock(fd: int) -> None:
        fcntl.lockf(fd, fcntl.LOCK_UN)


def default_lock_file(environ=None) -> Path:
    env = os.environ if environ is None else environ
    if env.get(ENV_VAR):
        return Path(env[ENV_VAR]).expanduser()
    home = Path(env.get("HOME") or Path.home())
    return home / ".cache" / "phonotrainer-orch" / "android" / "scratchpad" / "locks" / "gmd.lock"


def _open(path: Path) -> int:
    path.parent.mkdir(parents=True, exist_ok=True)
    # Windows has no O_CLOEXEC; its descriptors are not inherited anyway (PEP 446), and O_NOINHERIT says so.
    flags = os.O_RDONLY | os.O_CREAT | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NOINHERIT", 0)
    return os.open(path, flags, 0o666)


def _release(fd: int, locked: bool) -> None:
    try:
        if locked:
            _unlock(fd)
    except OSError:
        pass
    finally:
        os.close(fd)  # closing the descriptor releases the lock


@contextmanager
def gmd_lock(path: Path | None = None, timeout: float | None = None, poll: float = 0.5, announce=print):
    """Holds the lock for the body of the `with`; TimeoutError when it is not acquired in time."""
    path = Path(path or default_lock_file())
    fd = _open(path)
    locked = False
    try:
        deadline = None if timeout is None else time.monotonic() + timeout
        announced = False
        while not (locked := _try_lock(fd)):
            if deadline is not None and time.monotonic() >= deadline:
                raise TimeoutError(f"the GMD lock is still held after {timeout:g} s")
            if not announced and announce:
                announce("gmd_lock: another managed-device run holds the lock; waiting…")
                announced = True
            time.sleep(poll)
        yield path
    finally:
        _release(fd, locked)


def is_free(path: Path) -> bool:
    fd = _open(path)
    locked = False
    try:
        locked = _try_lock(fd)
        return locked
    except OSError:
        return False
    finally:
        _release(fd, locked)


# --- the Android Gradle Plugin's count of managed devices in use ------------------------------------------------------

DEVICE_COUNT_FILE = PurePosixPath("gradle-managed", "active_gradle_devices")
DEVICE_COUNT = re.compile(r"(MDLockCount[ \t]*[=: \t][ \t]*)([0-9]+)")
AGP_LOCK_WAIT = 5.0


def avd_home(environ=None, windows: bool = WINDOWS) -> PurePath:
    """The AVD home, as the Android Gradle Plugin's AndroidLocationsProvider finds it (see the module's notes)."""
    env = os.environ if environ is None else environ
    pure = PureWindowsPath if windows else PurePosixPath
    if env.get("ANDROID_AVD_HOME"):
        return pure(env["ANDROID_AVD_HOME"])
    if env.get("ANDROID_USER_HOME"):
        return pure(env["ANDROID_USER_HOME"], "avd")
    root = (env.get("ANDROID_PREFS_ROOT") or env.get("ANDROID_SDK_HOME")
            or env.get("USERPROFILE" if windows else "HOME") or str(Path.home()))
    return pure(root, ".android", "avd")


def device_count_file(environ=None, windows: bool = WINDOWS) -> PurePath:
    return avd_home(environ, windows) / DEVICE_COUNT_FILE


def is_emulator(process: str) -> bool:
    """An Android emulator's process: `qemu-system-…` (the virtual machine, `-headless` too) or the `emulator`
    launcher, given as a name or a path, with `.exe` or without (Linux's `comm` cuts names at 15 characters)."""
    name = re.split(r"[\\/]", process.strip())[-1].lower()
    name = name[:-4] if name.endswith(".exe") else name
    return name.startswith("qemu-system") or name == "emulator"


def process_names(listing: str, windows: bool = WINDOWS) -> list[str]:
    """The image names of `tasklist /FO CSV /NH` (Windows) or the commands of `ps -A -o comm=` (elsewhere)."""
    if windows:
        return [row[0] for row in csv.reader(listing.splitlines()) if row]
    return [line.strip() for line in listing.splitlines() if line.strip()]


def emulator_running(windows: bool = WINDOWS, run=subprocess.run) -> bool | None:
    """Whether an emulator process runs on this computer; None when the process list cannot be read."""
    command = ["tasklist", "/FO", "CSV", "/NH"] if windows else ["ps", "-A", "-o", "comm="]
    try:
        listed = run(command, capture_output=True, text=True, errors="replace", timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if listed.returncode != 0:
        return None
    return any(is_emulator(name) for name in process_names(listed.stdout, windows))


@contextmanager
def _agp_lock(path: Path, wait: float | None = None, poll: float = 0.1):
    """Holds the plugin's own lock file of the count ([path] with `.lock`) when it exists; yields False when another
    process holds it for longer than [wait] seconds (AGP_LOCK_WAIT)."""
    wait = AGP_LOCK_WAIT if wait is None else wait
    lock = path.with_name(path.name + ".lock")
    try:
        fd = os.open(lock, os.O_RDWR | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NOINHERIT", 0))
    except OSError:
        fd = None                                      # no lock file: the plugin has not made one here
    if fd is None:
        yield True
        return
    locked = False
    try:
        deadline = time.monotonic() + wait
        while not (locked := _try_record_lock(fd)) and time.monotonic() < deadline:
            time.sleep(poll)
        yield locked
    finally:
        try:
            if locked:
                _record_unlock(fd)
        except OSError:
            pass
        os.close(fd)


def reset_stale_device_count(path: Path | None = None, emulators: Callable[[], bool | None] | None = None,
                             say: Callable[[str], None] | None = None) -> bool:
    """Resets the plugin's count of managed devices in use to 0 when it is above 0 while no emulator runs (see the
    module's notes); True when it did. Called only while this script holds the GMD lock."""
    path = Path(path or device_count_file())
    say = say or (lambda line: print(line, file=sys.stderr, flush=True))
    try:
        if not DEVICE_COUNT.search(path.read_bytes().decode("latin-1")):
            return False
    except OSError:
        return False                                   # no managed device ever ran here (or it cannot be read)
    with _agp_lock(path) as locked:
        try:
            text = path.read_bytes().decode("latin-1")   # byte for byte, as the plugin wrote it
        except OSError:
            return False
        match = DEVICE_COUNT.search(text)
        if match is None or int(match[2]) == 0:
            return False
        count = int(match[2])
        if not locked:
            say(f"gmd_lock: {path} says MDLockCount {count} while the Android Gradle Plugin holds its lock; left as is")
            return False
        running = (emulators or emulator_running)()
        if running is None:
            say(f"gmd_lock: {path} says MDLockCount {count}, and the process list could not be read; left as is")
            return False
        if running:
            return False                               # a device is in use: the plugin's count may be right
        try:
            path.write_bytes((text[:match.start(2)] + "0" + text[match.end(2):]).encode("latin-1"))
        except OSError as error:
            say(f"gmd_lock: {path} says MDLockCount {count} with no emulator running, but could not be reset: {error}")
            return False
    say(f"gmd_lock: {path} said MDLockCount {count} with no emulator running, left by a managed-device run that was "
        f"killed; reset it to 0")
    return True


def _program_path(program: str, windows: bool) -> Path:
    # A Windows path may use either separator; on another system (this module's tests) "\" is read as one too.
    return Path(program.replace("\\", "/")) if windows and os.sep == "/" else Path(program)


def windows_command(command: list[str], windows: bool = WINDOWS) -> list[str]:
    """On Windows, the Gradle wrapper runs as the absolute path of its batch file, whichever way it is written.

    `./gradlew` is a POSIX script, which CreateProcess cannot start, so it becomes the `gradlew.bat` beside it. A batch
    file runs through cmd.exe, which cannot start a relative path written with "/" (`./gradlew.bat` fails with "'.' is
    not recognized as an internal or external command"), so it becomes absolute, with the system's separators. Any
    other command is unchanged, and so is everything on other systems.
    """
    if not windows or not command:
        return command
    program = _program_path(command[0], windows)
    suffix = program.suffix.lower()
    if suffix in (".bat", ".cmd"):
        batch = program
    elif suffix == "" and not program.is_dir():
        batch = program.with_name(program.name + ".bat")
    else:
        return command
    if not batch.is_file():
        return command
    return [str(batch.absolute()), *command[1:]]


class CommandError(ValueError):
    """A command this script refuses to run as given (exit 2, before the lock is taken)."""


@dataclass(frozen=True)
class Run:
    """One Gradle run: [command], and the runner argument it was given out of a list ([label]; None for no list)."""

    command: list[str]
    label: str | None = None


def _runner_arguments(command: list[str]):
    """Yields (index, prefix, key, value) for every runner argument of [command] given as a Gradle project property:
    `-P<name>=<value>`, `-P <name>=<value>`, `--project-prop=<name>=<value>` and `--project-prop <name>=<value>`;
    [prefix] is what comes before the name in that argument ("" when the flag is the argument before)."""
    for index, argument in enumerate(command):
        if index > 0 and command[index - 1] in PROJECT_PROPERTY_FLAGS:
            prefix, rest = "", argument
        elif argument.startswith("--project-prop="):
            prefix, rest = "--project-prop=", argument[len("--project-prop="):]
        elif argument.startswith("-P") and len(argument) > 2:
            prefix, rest = "-P", argument[2:]
        else:
            continue
        if not rest.startswith(RUNNER_ARGUMENT) or "=" not in rest:
            continue
        name, value = rest.split("=", 1)
        yield index, prefix, name[len(RUNNER_ARGUMENT):], value


def plan_runs(command: list[str]) -> list[Run]:
    """The Gradle runs [command] stands for: itself, or one run per item of its `package` or `class` list.

    Raises CommandError for what Android Gradle Plugin 9.4's test engine would silently cut (see the module's notes).
    """
    split: tuple[int, str, str, list[str]] | None = None
    for index, prefix, key, value in _runner_arguments(command):
        if "=" in value:
            raise CommandError(
                f"the runner argument {key!r} has '=' in its value, which the Android Gradle Plugin's test engine drops"
            )
        if "," not in value:
            continue
        items = [item.strip() for item in value.split(",") if item.strip()]
        if key not in SPLIT_KEYS:
            raise CommandError(
                f"the runner argument {key!r} lists several values; the Android Gradle Plugin's test engine would keep "
                f"only the first, and only {' and '.join(SPLIT_KEYS)} lists can run one item at a time"
            )
        if not items:
            raise CommandError(f"the runner argument {key!r} lists nothing to run")
        if split is not None:
            raise CommandError("give one list of packages or classes per command; each item runs on its own")
        split = (index, prefix, key, items)
    if split is None:
        return [Run(list(command))]
    index, prefix, key, items = split
    runs = []
    for item in items:
        argument = f"{prefix}{RUNNER_ARGUMENT}{key}={item}"
        runs.append(Run([*command[:index], argument, *command[index + 1:]], f"{key}={item}"))
    return runs


def run_locked(command: list[str], path: Path, timeout: float | None) -> int:
    try:
        runs = plan_runs(command)
    except CommandError as error:
        print(f"gmd_lock: {error}", file=sys.stderr)
        return EX_USAGE
    try:
        # Flushed, so that a log the output goes to says when the wait began, before the run's own output.
        with gmd_lock(path, timeout, announce=lambda message: print(message, flush=True)):
            return _run_all(runs)
    except TimeoutError as error:
        print(f"gmd_lock: {error}", file=sys.stderr)
        return EX_TEMPFAIL


def _run_all(runs: list[Run]) -> int:
    stopped: list[int] = []
    child: subprocess.Popen | None = None

    def forward(signum, _frame):
        stopped.append(signum)  # no further run starts
        if child is None or (WINDOWS and signum != signal.SIGTERM):
            # Ctrl-C and Ctrl-Break reach the child through the console it shares with this process (and
            # Popen.send_signal cannot forward SIGINT there): keep the lock until the child has stopped.
            return
        child.send_signal(signum)

    stops = (signal.SIGINT, signal.SIGTERM) + ((signal.SIGBREAK,) if hasattr(signal, "SIGBREAK") else ())
    previous = {s: signal.signal(s, forward) for s in stops}
    statuses: list[tuple[Run, int]] = []
    try:
        for number, run in enumerate(runs, start=1):
            if stopped:
                break
            if run.label:
                print(f"gmd_lock: run {number} of {len(runs)}: {run.label}", flush=True)
            reset_stale_device_count()
            child = subprocess.Popen(windows_command(run.command), close_fds=True)
            statuses.append((run, child.wait()))
            child = None
    finally:
        for s, handler in previous.items():
            signal.signal(s, handler)
    # The status each run itself returned, after its output: what this script returns comes from these lines.
    for run, status in statuses:
        print(f"gmd_lock: {run.label + ': ' if run.label else ''}exit {status}", flush=True)
    if len(statuses) < len(runs):
        print(f"gmd_lock: stopped; {len(runs) - len(statuses)} run(s) not started", flush=True)
    failed = [status for _, status in statuses if status != 0]
    if failed:
        return failed[0]
    return 0 if len(statuses) == len(runs) else 128 + stopped[0]


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    command: list[str] = []
    if "--" in args:
        split = args.index("--")
        args, command = args[:split], args[split + 1 :]
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--timeout", type=float, help="give up after this many seconds (default: wait)")
    parser.add_argument("--lock-file", type=Path, help=f"the lock file (default: ${ENV_VAR} or the shared one)")
    parser.add_argument("--status", action="store_true")
    parser.add_argument("--where", action="store_true")
    options = parser.parse_args(args)
    path = options.lock_file or default_lock_file()
    if options.where:
        print(path)
        return 0
    if options.status:
        free = is_free(path)
        print("free" if free else "held")
        return 0 if free else 1
    if not command:
        parser.error("give the command after `--`")
    return run_locked(command, path, options.timeout)


if __name__ == "__main__":
    sys.exit(main())
