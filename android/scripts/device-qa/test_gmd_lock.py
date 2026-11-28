"""Tests of gmd_lock.py: mutual exclusion, timeout, exit status, the lock file, util-linux flock interop, the spellings
of the Gradle wrapper on Windows, the lists of packages or classes that run one item at a time, and the reset of a
stale count of managed devices in use."""

from __future__ import annotations

import contextlib
import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path, PurePosixPath, PureWindowsPath
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gmd_lock  # noqa: E402

_AVD_HOME: tempfile.TemporaryDirectory | None = None
_SAVED_AVD_HOME: str | None = None


def setUpModule() -> None:
    """Every test, and every script it runs, reads an empty AVD home: never this computer's count of managed devices,
    which another copy's managed-device run may be using."""
    global _AVD_HOME, _SAVED_AVD_HOME
    _AVD_HOME = tempfile.TemporaryDirectory()
    _SAVED_AVD_HOME = os.environ.get("ANDROID_AVD_HOME")
    os.environ["ANDROID_AVD_HOME"] = _AVD_HOME.name


def tearDownModule() -> None:
    if _SAVED_AVD_HOME is None:
        os.environ.pop("ANDROID_AVD_HOME", None)
    else:
        os.environ["ANDROID_AVD_HOME"] = _SAVED_AVD_HOME
    _AVD_HOME.cleanup()

SCRIPT = Path(__file__).resolve().parent / "gmd_lock.py"
PACKAGE = "-Pandroid.testInstrumentationRunnerArguments.package="
SMOKE = "com.example.e2e.smoke"
CONNECT = "com.example.e2e.connect"

# A stand-in for Gradle: appends its arguments, and whether the GMD lock is held while it runs, to $GMD_TEST_LOG as a
# JSON line; exits 3 when an argument ends with $GMD_TEST_FAIL_ON.
FAKE_GRADLE = textwrap.dedent("""
    import json, os, sys
    from pathlib import Path
    sys.path.insert(0, os.environ["GMD_TEST_SCRIPTS"])
    import gmd_lock
    held = not gmd_lock.is_free(Path(os.environ["GMD_TEST_LOCK"]))
    with open(os.environ["GMD_TEST_LOG"], "a", encoding="utf-8") as log:
        log.write(json.dumps({"args": sys.argv[1:], "held": held}) + "\\n")
    fail = os.environ.get("GMD_TEST_FAIL_ON")
    sys.exit(3 if fail and any(arg.endswith(fail) for arg in sys.argv[1:]) else 0)
""")

# The lines of the Gradle wrapper's gradlew.bat that pass the arguments on and return the exit status, with Python and
# FAKE_GRADLE in place of Java and the wrapper's jar.
FAKE_GRADLEW_BAT = textwrap.dedent("""
    @if "%DEBUG%"=="" @echo off
    setlocal EnableExtensions
    set DIRNAME=%~dp0
    endlocal & "{python}" "%DIRNAME%fake_gradle.py" %* & call :exitWithErrorLevel & goto exitWithErrorLevel
    :exitWithErrorLevel
    "%COMSPEC%" /c exit %ERRORLEVEL%
""").lstrip()

FAKE_GRADLEW_SH = '#!/bin/sh\nexec "{python}" "$(dirname "$0")/fake_gradle.py" "$@"\n'

# Another process holding the lock the way this script takes it (flock(2), or msvcrt.locking on Windows).
HOLDER = textwrap.dedent("""
    import sys, time
    sys.path.insert(0, sys.argv[3])
    import gmd_lock
    with gmd_lock.gmd_lock(sys.argv[1], announce=None):
        print("held", flush=True)
        time.sleep(float(sys.argv[2]))
""")


class Lock(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.lock = Path(self.tmp.name) / "locks" / "gmd.lock"

    def hold(self, seconds: float) -> subprocess.Popen:
        self.lock.parent.mkdir(parents=True, exist_ok=True)
        holder = subprocess.Popen([sys.executable, "-B", "-c", HOLDER, str(self.lock), str(seconds),
                                   str(SCRIPT.parent)], stdout=subprocess.PIPE, text=True)
        self.addCleanup(holder.stdout.close)
        self.addCleanup(holder.wait)
        self.addCleanup(holder.kill)
        self.assertEqual("held", holder.stdout.readline().strip())
        return holder

    def run_script(self, *args: str) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, str(SCRIPT), "--lock-file", str(self.lock), *args],
                              capture_output=True, text=True, timeout=60)

    def test_runs_the_command_and_returns_its_status(self):
        self.assertEqual(0, self.run_script("--", sys.executable, "-c", "pass").returncode)
        self.assertEqual(3, self.run_script("--", sys.executable, "-c", "raise SystemExit(3)").returncode)
        self.assertTrue(self.lock.exists())

    def test_waits_for_the_holder_and_times_out(self):
        self.hold(30)
        result = self.run_script("--timeout", "1", "--", sys.executable, "-c", "pass")
        self.assertEqual(gmd_lock.EX_TEMPFAIL, result.returncode)
        self.assertIn("still held", result.stderr)
        self.assertEqual(1, self.run_script("--status").returncode)

    def test_acquires_once_the_holder_ends(self):
        self.hold(1.5)
        start = time.monotonic()
        result = self.run_script("--timeout", "20", "--", sys.executable, "-c", "pass")
        self.assertEqual(0, result.returncode)
        self.assertGreater(time.monotonic() - start, 0.5)
        self.assertEqual(0, self.run_script("--status").returncode)

    def test_the_context_manager_excludes_another_holder(self):
        with gmd_lock.gmd_lock(self.lock, timeout=1, announce=None):
            self.assertFalse(gmd_lock.is_free(self.lock))
            with self.assertRaises(TimeoutError):
                with gmd_lock.gmd_lock(self.lock, timeout=0.3, poll=0.1, announce=None):
                    pass
        self.assertTrue(gmd_lock.is_free(self.lock))

    def test_the_child_does_not_inherit_the_lock(self):
        # the command starts a background process that outlives it; the lock must be free once the command ends
        code = "import subprocess, sys; subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(3)'])"
        self.assertEqual(0, self.run_script("--", sys.executable, "-c", code).returncode)
        self.assertTrue(gmd_lock.is_free(self.lock))

    @unittest.skipUnless(os.name == "posix" and shutil.which("flock"),
                         "util-linux flock is not installed (on Windows the lock is msvcrt.locking, not flock(2))")
    def test_util_linux_flock_and_this_script_exclude_each_other(self):
        self.lock.parent.mkdir(parents=True, exist_ok=True)
        # flock passes the lock to its child, so the whole process group is stopped to release it
        holder = subprocess.Popen(["flock", str(self.lock), sys.executable, "-c",
                                   "import time; print('in', flush=True); time.sleep(30)"],
                                  stdout=subprocess.PIPE, text=True, start_new_session=True)

        def stop() -> None:
            try:
                os.killpg(holder.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            holder.wait()

        self.addCleanup(stop)
        self.assertEqual("in", holder.stdout.readline().strip())
        self.assertEqual(gmd_lock.EX_TEMPFAIL,
                         self.run_script("--timeout", "1", "--", sys.executable, "-c", "pass").returncode)
        stop()
        with gmd_lock.gmd_lock(self.lock, timeout=5, announce=None):
            busy = subprocess.run(["flock", "-n", str(self.lock), "true"])
            self.assertNotEqual(0, busy.returncode)

    def test_default_lock_file(self):
        self.assertEqual(Path("/x/lock"), gmd_lock.default_lock_file({gmd_lock.ENV_VAR: "/x/lock", "HOME": "/h"}))
        expected = Path("/h/.cache/phonotrainer-orch/android/scratchpad/locks/gmd.lock")
        self.assertEqual(expected, gmd_lock.default_lock_file({"HOME": "/h"}))

    def test_usage(self):
        self.assertEqual(2, self.run_script().returncode)
        self.assertEqual(str(self.lock), self.run_script("--where").stdout.strip())

    def test_gradlew_runs_its_batch_file_on_windows_only(self):
        folder = Path(self.tmp.name)
        (folder / "gradlew").write_text("#!/bin/sh\n", encoding="utf-8")
        (folder / "gradlew.bat").write_text("@echo off\r\n", encoding="utf-8")
        command = [str(folder / "gradlew"), "tasks"]
        expected = [str(folder / "gradlew.bat"), "tasks"] if os.name == "nt" else command
        self.assertEqual(expected, gmd_lock.windows_command(command))
        self.assertEqual([sys.executable, "-c", "pass"], gmd_lock.windows_command([sys.executable, "-c", "pass"]))

    def test_the_status_each_run_returned_is_printed(self):
        result = self.run_script("--", sys.executable, "-c", "raise SystemExit(4)")
        self.assertEqual(4, result.returncode)
        self.assertEqual("gmd_lock: exit 4", result.stdout.strip().splitlines()[-1])


class WrapperSpellings(unittest.TestCase):
    """On Windows the wrapper is written in many ways; each must run gradlew.bat by its absolute path (cmd.exe cannot
    start `./gradlew.bat`). The mapping is checked here on every system, as Windows would make it."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.folder = Path(self.tmp.name)
        (self.folder / "gradlew").write_text("#!/bin/sh\n", encoding="utf-8")
        (self.folder / "gradlew.bat").write_text("@echo off\r\n", encoding="utf-8")
        here = os.getcwd()
        os.chdir(self.folder)
        self.addCleanup(os.chdir, here)

    def test_every_spelling_of_the_wrapper_becomes_the_absolute_batch_file(self):
        batch = str((self.folder / "gradlew.bat").absolute())
        spellings = ["./gradlew", "gradlew", ".\\gradlew", "./gradlew.bat", ".\\gradlew.bat", "gradlew.bat",
                     "./GRADLEW.BAT" if os.name == "nt" else "./gradlew.bat",
                     str(self.folder / "gradlew"), str(self.folder / "gradlew.bat")]
        for spelling in spellings:
            with self.subTest(spelling=spelling):
                mapped = gmd_lock.windows_command([spelling, "tasks", "-Px=a,b"], windows=True)
                self.assertEqual(batch.lower(), mapped[0].lower())
                self.assertEqual(["tasks", "-Px=a,b"], mapped[1:])
                self.assertNotIn("/" if os.name == "nt" else "\\", mapped[0])

    def test_other_commands_and_other_systems_are_unchanged(self):
        (self.folder / "tool").mkdir()
        for command in ([sys.executable, "-c", "pass"], ["./tool", "x"], ["./missing.bat"], ["./gradlew.sh"], []):
            with self.subTest(command=command):
                self.assertEqual(command, gmd_lock.windows_command(command, windows=True))
        self.assertEqual(["./gradlew", "tasks"], gmd_lock.windows_command(["./gradlew", "tasks"], windows=False))


class RunPlans(unittest.TestCase):
    """Android Gradle Plugin 9.4's test engine cuts the runner arguments at every comma, so a list runs one item at a
    time, and what it would cut silently is refused."""

    def plan(self, *command: str) -> list[tuple[list[str], str | None]]:
        return [(run.command, run.label) for run in gmd_lock.plan_runs(list(command))]

    def test_a_command_without_a_list_is_one_run_as_given(self):
        command = ["./gradlew", ":app:pixel9Api36DebugAndroidTest", PACKAGE + SMOKE, "-Pother=a,b", "--console=plain"]
        self.assertEqual([(command, None)], self.plan(*command))

    def test_a_package_list_is_one_run_per_package_in_order_with_every_other_argument(self):
        runs = self.plan("./gradlew", "-Dx=1", ":app:t", f"{PACKAGE}{SMOKE},{CONNECT}", "--console=plain")
        self.assertEqual([
            (["./gradlew", "-Dx=1", ":app:t", PACKAGE + SMOKE, "--console=plain"], f"package={SMOKE}"),
            (["./gradlew", "-Dx=1", ":app:t", PACKAGE + CONNECT, "--console=plain"], f"package={CONNECT}"),
        ], runs)

    def test_a_class_list_and_every_way_gradle_takes_a_project_property(self):
        name = "android.testInstrumentationRunnerArguments.class"
        for given, expected in (([f"-P{name}=A, B,"], [[f"-P{name}=A"], [f"-P{name}=B"]]),
                                (["-P", f"{name}=A,B"], [["-P", f"{name}=A"], ["-P", f"{name}=B"]]),
                                ([f"--project-prop={name}=A,B"], [[f"--project-prop={name}=A"], [f"--project-prop={name}=B"]]),
                                (["--project-prop", f"{name}=A,B"], [["--project-prop", f"{name}=A"], ["--project-prop", f"{name}=B"]])):
            with self.subTest(given=given):
                runs = self.plan("gradlew.bat", "t", *given)
                self.assertEqual([["gradlew.bat", "t", *e] for e in expected], [command for command, _ in runs])
                self.assertEqual(["class=A", "class=B"], [label for _, label in runs])

    def test_what_the_test_engine_would_cut_is_refused(self):
        runner = "-Pandroid.testInstrumentationRunnerArguments."
        for command in ([f"{runner}notPackage=a,b"], [f"{runner}notClass=A,B"], [f"{runner}annotation=a,b"],
                        [f"{runner}package=a=b"], [f"{PACKAGE}a,b", f"{runner}class=A,B"], [f"{PACKAGE}, ,"]):
            with self.subTest(command=command):
                with self.assertRaises(gmd_lock.CommandError):
                    gmd_lock.plan_runs(["./gradlew", "t", *command])


class ListRuns(unittest.TestCase):
    """A list through the script itself: one run per item under one hold of the lock, and the first failure returned."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.folder = Path(self.tmp.name)
        self.lock = self.folder / "locks" / "gmd.lock"
        self.log = self.folder / "runs.jsonl"
        (self.folder / "fake_gradle.py").write_text(FAKE_GRADLE, encoding="utf-8")

    def run_script(self, *command: str, fail_on: str = "") -> subprocess.CompletedProcess:
        env = dict(os.environ, GMD_TEST_SCRIPTS=str(SCRIPT.parent), GMD_TEST_LOCK=str(self.lock),
                   GMD_TEST_LOG=str(self.log), GMD_TEST_FAIL_ON=fail_on)
        return subprocess.run([sys.executable, str(SCRIPT), "--lock-file", str(self.lock), "--", *command],
                              capture_output=True, text=True, timeout=120, env=env, cwd=self.folder)

    def runs(self) -> list[dict]:
        if not self.log.exists():
            return []
        return [json.loads(line) for line in self.log.read_text(encoding="utf-8").splitlines()]

    def test_each_package_runs_on_its_own_under_the_lock_and_the_first_failure_is_returned(self):
        fake = [sys.executable, str(self.folder / "fake_gradle.py")]
        result = self.run_script(*fake, ":app:t", f"{PACKAGE}{SMOKE},{CONNECT}", fail_on=SMOKE)

        self.assertEqual(3, result.returncode, result.stderr)
        self.assertEqual([[":app:t", PACKAGE + SMOKE], [":app:t", PACKAGE + CONNECT]], [r["args"] for r in self.runs()])
        self.assertEqual([True, True], [r["held"] for r in self.runs()])
        lines = result.stdout.splitlines()
        self.assertIn(f"gmd_lock: run 1 of 2: package={SMOKE}", lines)
        self.assertIn(f"gmd_lock: run 2 of 2: package={CONNECT}", lines)
        self.assertEqual([f"gmd_lock: package={SMOKE}: exit 3", f"gmd_lock: package={CONNECT}: exit 0"], lines[-2:])
        self.assertTrue(gmd_lock.is_free(self.lock))

    def test_a_list_the_engine_would_cut_runs_nothing(self):
        result = self.run_script(sys.executable, str(self.folder / "fake_gradle.py"),
                                 "-Pandroid.testInstrumentationRunnerArguments.notPackage=a,b")
        self.assertEqual(gmd_lock.EX_USAGE, result.returncode)
        self.assertIn("notPackage", result.stderr)
        self.assertEqual([], self.runs())

    def test_the_wrapper_keeps_the_list_whole_and_returns_each_status(self):
        """Through a real wrapper script: gradlew.bat (cmd.exe) on Windows in every spelling, `./gradlew` elsewhere."""
        if os.name == "nt":
            (self.folder / "gradlew.bat").write_text(FAKE_GRADLEW_BAT.format(python=sys.executable), encoding="utf-8",
                                                     newline="\r\n")
            spellings = ["./gradlew", "gradlew", ".\\gradlew.bat", "./gradlew.bat", "gradlew.bat"]
        else:
            wrapper = self.folder / "gradlew"
            wrapper.write_text(FAKE_GRADLEW_SH.format(python=sys.executable), encoding="utf-8")
            wrapper.chmod(0o755)
            spellings = ["./gradlew"]
        for spelling in spellings:
            with self.subTest(spelling=spelling):
                self.log.unlink(missing_ok=True)
                result = self.run_script(spelling, "-Pk=v;w", f"{PACKAGE}{SMOKE},{CONNECT}", fail_on=CONNECT)
                self.assertEqual(3, result.returncode, result.stdout + result.stderr)
                self.assertEqual([["-Pk=v;w", PACKAGE + SMOKE], ["-Pk=v;w", PACKAGE + CONNECT]],
                                 [r["args"] for r in self.runs()])
                ok = self.run_script(spelling, f"{PACKAGE}{SMOKE}")
                self.assertEqual(0, ok.returncode, ok.stdout + ok.stderr)


# Another process holding the Android Gradle Plugin's lock file the way Java's FileChannel.lock() does.
AGP_HOLDER = textwrap.dedent("""
    import os, sys, time
    sys.path.insert(0, sys.argv[2])
    import gmd_lock
    fd = os.open(sys.argv[1], os.O_RDWR)
    assert gmd_lock._try_record_lock(fd)
    print("held", flush=True)
    time.sleep(30)
""")

TASKLIST = ('"System Idle Process","0","Services","0","8 K"\n'
            '"qemu-system-x86_64-headless.exe","4242","Console","1","2,114,560 K"\n'
            '"adb.exe","4300","Console","1","12,000 K"\n')
PS = "systemd\nnetsimd\nqemu-system-x86\nbash\n"


class StaleDeviceCount(unittest.TestCase):
    """A managed-device run killed while it holds the device leaves the plugin's count behind; under the lock, with no
    emulator running, it is reset (CR-A11Y-4)."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        # A temporary home, read through the variable the plugin reads on this system.
        home = {"USERPROFILE" if os.name == "nt" else "HOME": self.tmp.name}
        self.count = Path(gmd_lock.device_count_file(home))
        self.count.parent.mkdir(parents=True)
        self.said: list[str] = []

    def reset(self, emulators) -> bool:
        return gmd_lock.reset_stale_device_count(self.count, emulators=lambda: emulators, say=self.said.append)

    def test_the_count_file_is_found_where_the_plugin_looks_on_windows_and_on_linux(self):
        windows = PureWindowsPath("D:/qa-home/.android/avd/gradle-managed/active_gradle_devices")
        self.assertEqual(windows, gmd_lock.device_count_file({"USERPROFILE": "D:\\qa-home", "HOME": "/x"}, windows=True))
        linux = PurePosixPath("/srv/qa-home/.android/avd/gradle-managed/active_gradle_devices")
        self.assertEqual(linux, gmd_lock.device_count_file({"HOME": "/srv/qa-home", "USERPROFILE": "D:\\x"},
                                                           windows=False))
        for environ, expected in (({"ANDROID_AVD_HOME": "/avd", "ANDROID_USER_HOME": "/user", "HOME": "/h"}, "/avd"),
                                  ({"ANDROID_USER_HOME": "/user", "ANDROID_SDK_HOME": "/sdk", "HOME": "/h"}, "/user/avd"),
                                  ({"ANDROID_PREFS_ROOT": "/prefs", "HOME": "/h"}, "/prefs/.android/avd"),
                                  ({"ANDROID_SDK_HOME": "/sdk", "HOME": "/h"}, "/sdk/.android/avd")):
            with self.subTest(environ=environ):
                self.assertEqual(PurePosixPath(expected), gmd_lock.avd_home(environ, windows=False))
        self.assertEqual(PureWindowsPath("E:/avd/gradle-managed/active_gradle_devices"),
                         gmd_lock.device_count_file({"ANDROID_AVD_HOME": "E:\\avd"}, windows=True))

    def test_a_stale_count_with_no_emulator_running_is_reset_and_said(self):
        self.count.write_bytes(b"MDLockCount 1")

        self.assertTrue(self.reset(emulators=False))

        self.assertEqual(b"MDLockCount 0", self.count.read_bytes(), "written as the plugin writes it")
        self.assertEqual(1, len(self.said))
        self.assertIn("said MDLockCount 1 with no emulator running", self.said[0])
        self.assertIn("reset it to 0", self.said[0])

    def test_the_count_is_left_alone_while_an_emulator_runs_or_when_nothing_is_to_reset(self):
        self.count.write_bytes(b"MDLockCount 2\n")
        self.assertFalse(self.reset(emulators=True))
        self.assertEqual(b"MDLockCount 2\n", self.count.read_bytes())
        self.assertEqual([], self.said, "a device in use is not news")

        self.assertFalse(self.reset(emulators=None))
        self.assertEqual(b"MDLockCount 2\n", self.count.read_bytes())
        self.assertIn("the process list could not be read", self.said[-1])

        self.said.clear()
        for content in (b"MDLockCount 0", b"not the plugin's count"):
            with self.subTest(content=content):
                self.count.write_bytes(content)
                self.assertFalse(self.reset(emulators=False))
                self.assertEqual(content, self.count.read_bytes())
        self.count.unlink()
        self.assertFalse(self.reset(emulators=False))
        self.assertFalse(self.count.exists(), "no file is made where the plugin has none")
        self.assertEqual([], self.said)

    def test_the_count_is_left_alone_while_the_plugin_holds_its_lock(self):
        self.count.write_bytes(b"MDLockCount 1")
        lock = self.count.with_name(self.count.name + ".lock")
        lock.write_bytes(b"")
        holder = subprocess.Popen([sys.executable, "-B", "-c", AGP_HOLDER, str(lock), str(SCRIPT.parent)],
                                  stdout=subprocess.PIPE, text=True)
        self.addCleanup(holder.stdout.close)
        self.addCleanup(holder.wait)
        self.addCleanup(holder.kill)
        self.assertEqual("held", holder.stdout.readline().strip())

        with mock.patch.object(gmd_lock, "AGP_LOCK_WAIT", 0.3):
            self.assertFalse(self.reset(emulators=False))
        self.assertEqual(b"MDLockCount 1", self.count.read_bytes())
        self.assertIn("holds its lock", self.said[-1])

        holder.kill()
        holder.wait()
        self.assertTrue(self.reset(emulators=False), "the plugin's lock, once free, is taken for the reset")
        self.assertEqual(b"MDLockCount 0", self.count.read_bytes())

    def test_emulator_processes_are_told_from_the_others_in_both_process_lists(self):
        for name in ("qemu-system-x86_64.exe", "qemu-system-x86_64-headless.exe", "qemu-system-x86", "emulator",
                     "EMULATOR.EXE", "/opt/android-sdk/emulator/qemu/linux-x86_64/qemu-system-x86_64",
                     "C:\\Android\\emulator\\emulator.exe"):
            with self.subTest(name=name):
                self.assertTrue(gmd_lock.is_emulator(name))
        for name in ("netsimd", "emulator64-crash-service", "adb.exe", "python3", "qemu-img", ""):
            with self.subTest(name=name):
                self.assertFalse(gmd_lock.is_emulator(name))
        self.assertEqual(["System Idle Process", "qemu-system-x86_64-headless.exe", "adb.exe"],
                         gmd_lock.process_names(TASKLIST, windows=True))
        self.assertEqual(["systemd", "netsimd", "qemu-system-x86", "bash"], gmd_lock.process_names(PS, windows=False))

    def test_the_process_list_is_read_with_tasklist_on_windows_and_ps_elsewhere(self):
        asked = []

        def run(output: str, code: int = 0):
            def answer(command, **kwargs):
                asked.append(command[0])
                return subprocess.CompletedProcess(command, code, stdout=output, stderr="")
            return answer

        self.assertTrue(gmd_lock.emulator_running(windows=True, run=run(TASKLIST)))
        self.assertFalse(gmd_lock.emulator_running(windows=True, run=run('"adb.exe","1","Console","1","8 K"\n')))
        self.assertTrue(gmd_lock.emulator_running(windows=False, run=run(PS)))
        self.assertFalse(gmd_lock.emulator_running(windows=False, run=run("bash\nnetsimd\n")))
        self.assertIsNone(gmd_lock.emulator_running(windows=False, run=run("", code=1)))
        self.assertEqual(["tasklist", "tasklist", "ps", "ps", "ps"], asked)

        def missing(command, **kwargs):
            raise FileNotFoundError(command[0])

        self.assertIsNone(gmd_lock.emulator_running(windows=True, run=missing))

    def test_a_run_under_the_lock_starts_with_the_count_reset(self):
        count = Path(gmd_lock.device_count_file())     # the module's empty AVD home (setUpModule)
        count.parent.mkdir(parents=True, exist_ok=True)
        count.write_bytes(b"MDLockCount 1")
        self.addCleanup(count.unlink)
        seen = Path(self.tmp.name) / "seen"
        copy = [sys.executable, "-c", "import shutil, sys; shutil.copyfile(sys.argv[1], sys.argv[2])", str(count),
                str(seen)]
        errors = io.StringIO()
        with mock.patch.object(gmd_lock, "emulator_running", lambda: False), contextlib.redirect_stderr(errors):
            status = gmd_lock.run_locked(copy, Path(self.tmp.name) / "gmd.lock", timeout=10)

        self.assertEqual(0, status)
        self.assertEqual(b"MDLockCount 0", seen.read_bytes(), "the run saw the count already reset")
        self.assertIn("reset it to 0", errors.getvalue())


if __name__ == "__main__":
    unittest.main()
