"""Tests of with_fake_computer.py's harness (run from android/: python -m unittest discover -s baselineprofile)."""

from __future__ import annotations

import queue
import re
import socket
import sys
import threading
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import with_fake_computer as harness  # noqa: E402


class FakeComputer:
    def __init__(self) -> None:
        self.address, self.seeded = "10.0.2.2:41234", "20260101-000000-abcd"
        self.codes = iter(["482913", "105377"])
        self.closed = False

    def new_code(self) -> str:
        return next(self.codes)

    def close(self) -> None:
        self.closed = True


def quiet(_line: str) -> None:
    pass


class AnnouncementTest(unittest.TestCase):
    def test_reads_the_lines_before_ready(self):
        announcement = harness.Announcement()
        for line in ("throwaway directory: /tmp/phonotrainer-fake-computer-x", "listening: 127.0.0.1:41234",
                     "emulator: 10.0.2.2:41234", "seeded clip: 20260101-000000-abcd",
                     "pairing code: 482913 (valid for 5 minutes, single use)"):
            announcement.read(line)
        self.assertEqual(announcement.emulator, "10.0.2.2:41234")
        self.assertEqual(announcement.port, 41234)
        self.assertEqual(announcement.seed, "20260101-000000-abcd")
        self.assertEqual(announcement.throwaway, Path("/tmp/phonotrainer-fake-computer-x"))

    def test_a_code_line_gives_its_code_and_nothing_else_does(self):
        self.assertEqual(harness.code_of("pairing code: 482913 (valid for 5 minutes, single use)"), "482913")
        self.assertIsNone(harness.code_of("pairing code: 48291"))
        self.assertIsNone(harness.code_of("ready"))

    def test_codes_and_paths_never_reach_the_log(self):
        self.assertNotIn("482913", harness.redact("pairing code: 482913 (valid for 5 minutes, single use)"))
        self.assertNotIn("/tmp/x", harness.redact("throwaway directory: /tmp/x"))
        self.assertEqual(harness.redact("ready"), "ready")


class GradleCommandTest(unittest.TestCase):
    def test_the_harness_address_goes_to_the_instrumentation(self):
        command = harness.gradle_command(["./gradlew", ":app:generateBaselineProfile"], 5555, windows=False)
        self.assertEqual(command, ["./gradlew", ":app:generateBaselineProfile",
                                   "-Pandroid.testInstrumentationRunnerArguments.hostComputer=10.0.2.2:5555"])

    def test_on_windows_gradlew_is_the_batch_file_beside_it(self):
        command = harness.gradle_command(["./gradlew", "tasks"], 5555, windows=True)
        self.assertEqual(Path(command[0]), harness.ANDROID / "gradlew.bat")
        self.assertEqual(command[1], "tasks")

    def test_another_command_is_left_alone(self):
        self.assertEqual(harness.gradle_command(["echo"], 1, windows=True)[0], "echo")

    def test_no_command_is_refused(self):
        with self.assertRaises(ValueError):
            harness.gradle_command([], 1)


class PairingCodeTest(unittest.TestCase):
    """FakeComputer.new_code against its queue of followed lines, without a process behind it."""

    def computer(self):
        computer = harness.FakeComputer.__new__(harness.FakeComputer)
        computer.lines = queue.Queue()
        computer.sent = []

        def send(command: str) -> None:
            computer.sent.append(command)
            computer.lines.put("pairing code: 105377 (valid for 5 minutes, single use)")

        computer._send = send
        return computer

    def test_a_code_left_by_an_earlier_call_is_not_handed_out(self):
        computer = self.computer()
        # A pair call that gave up waiting: its code came later, and the next pair replaces it.
        computer.lines.put("pairing code: 482913 (valid for 5 minutes, single use)")
        computer.lines.put("GET /api/phone/health 200")
        self.assertEqual(computer.new_code(), "105377")
        self.assertEqual(computer.sent, ["pair"])

    def test_the_end_of_the_output_is_kept(self):
        computer = self.computer()
        computer.lines.put(None)
        computer._send = lambda command: None
        computer.process = type("Exited", (), {"wait": lambda self: 1})()
        with self.assertRaisesRegex(RuntimeError, "exited"):
            computer.new_code()


class TimeoutTest(unittest.TestCase):
    def test_the_tests_wait_longer_than_a_start_can_take(self):
        source = next(harness.HERE.glob("src/main/kotlin/**/HostComputer.kt")).read_text(encoding="utf-8")
        answer_ms = int(re.search(r"ANSWER_TIMEOUT_MS = ([0-9_]+)", source).group(1).replace("_", ""))
        self.assertGreater(answer_ms, (harness.START_TIMEOUT_S + harness.COMMAND_TIMEOUT_S) * 1000)


class HarnessTest(unittest.TestCase):
    def setUp(self) -> None:
        self.starts = 0
        self.computer = FakeComputer()

    def start(self):
        self.starts += 1
        return self.computer

    def test_the_computer_starts_once_on_the_first_command(self):
        server = harness.Harness(self.start, say=quiet)
        try:
            self.assertEqual(self.starts, 0)
            self.assertEqual(server.reply("computer"), "ok 10.0.2.2:41234 20260101-000000-abcd")
            self.assertEqual(server.reply("pair"), "ok 482913")
            self.assertEqual(server.reply("pair"), "ok 105377")
            self.assertEqual(self.starts, 1)
        finally:
            server.close()
        self.assertTrue(self.computer.closed)

    def test_prepare_starts_the_computer_before_any_command(self):
        server = harness.Harness(self.start, say=quiet)
        try:
            server.prepare().join(10)
            self.assertEqual(self.starts, 1)
            self.assertEqual(server.reply("computer"), "ok 10.0.2.2:41234 20260101-000000-abcd")
            self.assertEqual(self.starts, 1)
        finally:
            server.close()

    def test_a_command_during_the_start_waits_for_it(self):
        release = threading.Event()

        def slow():
            self.starts += 1
            release.wait(10)
            return self.computer

        server = harness.Harness(slow, say=quiet)
        answers = []
        try:
            starting = server.prepare()
            asking = threading.Thread(target=lambda: answers.append(server.reply("computer")))
            asking.start()
            asking.join(0.2)
            self.assertEqual(answers, [])
            release.set()
            starting.join(10)
            asking.join(10)
        finally:
            server.close()
        self.assertEqual(answers, ["ok 10.0.2.2:41234 20260101-000000-abcd"])
        self.assertEqual(self.starts, 1)

    def test_an_unknown_command_says_which_exist(self):
        server = harness.Harness(self.start, say=quiet)
        try:
            self.assertEqual(server.reply("seed"), "error unknown command (computer, pair)")
            self.assertEqual(self.starts, 0)
        finally:
            server.close()

    def test_a_start_that_failed_is_not_retried(self):
        def failing():
            self.starts += 1
            raise RuntimeError("no virtual environment")

        server = harness.Harness(failing, say=quiet)
        try:
            first, second = server.reply("computer"), server.reply("pair")
        finally:
            server.close()
        self.assertEqual(self.starts, 1)
        self.assertTrue(first.startswith("error the host-side fake computer did not start: no virtual environment"))
        self.assertEqual(first, second)

    def test_one_command_per_connection_on_the_loopback(self):
        server = harness.Harness(self.start, say=quiet)
        try:
            with socket.create_connection((harness.LOOPBACK, server.port), timeout=10) as client:
                client.sendall(b"computer\n")
                answer = client.makefile("r", encoding="utf-8").readline().strip()
        finally:
            server.close()
        self.assertEqual(answer, "ok 10.0.2.2:41234 20260101-000000-abcd")


if __name__ == "__main__":
    unittest.main()
