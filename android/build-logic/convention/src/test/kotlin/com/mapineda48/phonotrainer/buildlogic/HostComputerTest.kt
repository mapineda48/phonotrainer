package com.mapineda48.phonotrainer.buildlogic

import com.google.common.truth.Truth.assertThat
import java.io.File
import java.net.InetAddress
import java.net.Socket
import java.nio.charset.StandardCharsets
import org.gradle.api.logging.Logging
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * `:qasmoke`'s harness for the host-side fake computer (server-contract 12; build-logic `HostComputer.kt`): the line
 * protocol a test speaks over the emulator's 10.0.2.2, the lazy and single start of the fake computer, the reading of
 * `host_computer.py`'s announcement, and the child process's own protocol, driven here by a stand-in program that
 * prints the same lines (a Java source file run by this JDK, so the test needs no Python).
 */
class HostComputerTest {
  @get:Rule
  val temporary = TemporaryFolder()

  private val log = Logging.getLogger(HostComputerTest::class.java)

  private class Stand(private val codes: Iterator<String>) : FakeComputer {
    var closed = false
    override val emulatorAddress = "10.0.2.2:41234"
    override val seededClip = "job-seeded"
    var jobs = 2
    var phones = 1
    override fun newPairingCode(): String = codes.next()
    override fun jobCount(): Int = jobs
    override fun phoneCount(): Int = phones
    override fun close() {
      closed = true
    }
  }

  @Test
  fun theFirstCommandStartsTheFakeComputerOnceAndEachPairAsksForAFreshCode() {
    var starts = 0
    val stand = Stand(listOf(PLACEHOLDER, "000000").iterator())
    HostComputerHarness(log) { starts++; stand }.use { harness ->
      assertThat(starts).isEqualTo(0)
      assertThat(harness.reply("computer")).isEqualTo("ok 10.0.2.2:41234 job-seeded")
      assertThat(harness.reply("pair")).isEqualTo("ok $PLACEHOLDER")
      assertThat(harness.reply("pair")).isEqualTo("ok 000000")
      assertThat(starts).isEqualTo(1)
    }
    assertThat(stand.closed).isTrue()
  }

  @Test
  fun jobsAnswersHowManyJobsTheFakeComputerHoldsNow() {
    val stand = Stand(emptyList<String>().iterator())
    HostComputerHarness(log) { stand }.use { harness ->
      assertThat(harness.reply("jobs")).isEqualTo("ok 2")
      stand.jobs = 1
      assertThat(ask(harness.port, "jobs")).isEqualTo("ok 1")
    }
  }

  @Test
  fun phonesAnswersHowManyPhonesArePairedAndNotRevoked() {
    val stand = Stand(emptyList<String>().iterator())
    HostComputerHarness(log) { stand }.use { harness ->
      assertThat(harness.reply("phones")).isEqualTo("ok 1")
      stand.phones = 0                                  // the phone forgot the computer, which revoked it
      assertThat(ask(harness.port, "phones")).isEqualTo("ok 0")
    }
  }

  @Test
  fun anUnknownCommandIsAnErrorAndStartsNothing() {
    var starts = 0
    HostComputerHarness(log) { starts++; Stand(emptyList<String>().iterator()) }.use { harness ->
      assertThat(harness.reply("download https://video.example/x")).startsWith("error unknown command")
      assertThat(harness.reply(null)).startsWith("error unknown command")
    }
    assertThat(starts).isEqualTo(0)
  }

  @Test
  fun aFailedStartIsReportedToEveryLaterCommandWithoutRetrying() {
    var starts = 0
    HostComputerHarness(log) { starts++; error("no interpreter") }.use { harness ->
      val first = assertThrows(IllegalStateException::class.java) { harness.reply("computer") }
      assertThat(first).hasMessageThat().contains("no interpreter")
      val again = assertThrows(IllegalStateException::class.java) { harness.reply("pair") }
      assertThat(again).hasMessageThat().contains("no interpreter")
    }
    assertThat(starts).isEqualTo(1)
  }

  @Test
  fun aTestTalksToTheHarnessOverItsLoopbackSocketOneLinePerConnection() {
    HostComputerHarness(log) { Stand(listOf(PLACEHOLDER).iterator()) }.use { harness ->
      assertThat(ask(harness.port, "computer")).isEqualTo("ok 10.0.2.2:41234 job-seeded")
      assertThat(ask(harness.port, "pair")).isEqualTo("ok $PLACEHOLDER")
      assertThat(ask(harness.port, "nonsense")).startsWith("error ")
    }
  }

  @Test
  fun aConnectionThatFailsOrSaysNothingLeavesTheHarnessServingTheNextTest() {
    HostComputerHarness(log) { Stand(emptyList<String>().iterator()) }.use { harness ->
      // A connection already closed under the harness: every call on its socket throws.
      harness.handle(Socket().apply { close() })
      // A test that connects and leaves without a word.
      Socket(InetAddress.getLoopbackAddress(), harness.port).close()
      assertThat(ask(harness.port, "computer")).isEqualTo("ok 10.0.2.2:41234 job-seeded")
    }
  }

  @Test
  fun theAnnouncementGivesTheEmulatorsAddressAndTheSeedAndTheLogNeverShowsACode() {
    val announcement = Announcement()
    ANNOUNCEMENT.forEach(announcement::read)
    assertThat(announcement.emulator).isEqualTo("10.0.2.2:41234")
    assertThat(announcement.seed).isEqualTo("job-seeded")

    assertThat(Announcement.code("pairing code: $PLACEHOLDER (valid for 5 minutes, single use)")).isEqualTo(PLACEHOLDER)
    assertThat(Announcement.code("ready")).isNull()
    val logged = ANNOUNCEMENT.map(Announcement::redact)
    assertThat(logged.joinToString("\n")).doesNotContain(PLACEHOLDER)
    assertThat(logged.joinToString("\n")).doesNotContain("/tmp/phonotrainer-fake-computer-x")
    assertThat(logged).contains("emulator: 10.0.2.2:41234")

    assertThat(Announcement.jobs("jobs: 3 (done 2, error 1)")).isEqualTo(3)
    assertThat(Announcement.jobs("jobs: 0")).isEqualTo(0)
    assertThat(Announcement.jobs("ready")).isNull()
    assertThat(Announcement.phones("phones: 2")).isEqualTo(2)
    assertThat(Announcement.phones("jobs: 2")).isNull()
    assertThat(Announcement.jobs("phones: 2")).isNull()
  }

  @Test
  fun theThrowawayPathIsKeptOutOfEveryLaterLineHoweverPythonSpellsIt() {
    val redaction = LogRedaction()
    val path = "C:\\Temp\\phonotrainer-fake-computer-x"
    val logged = listOf(
      "throwaway directory: $path",
      "pairing code: $PLACEHOLDER (valid for 5 minutes, single use)",
      // A traceback's frame names the path as it is; an OSError's message as Python's repr, backslashes doubled.
      "  File \"$path\\workspace\\job.py\", line 3, in remove",
      "PermissionError: [WinError 32] in use: '${path.replace("\\", "\\\\")}\\\\workspace'",
      "stopped: ${path.replace('\\', '/').uppercase()} could not be deleted",
      "ready",
    ).map(redaction::apply)
    val all = logged.joinToString("\n")
    assertThat(all.lowercase()).doesNotContain("fake-computer-x")
    assertThat(all).doesNotContain(PLACEHOLDER)
    assertThat(logged[2]).isEqualTo("  File \"(the throwaway directory)\\workspace\\job.py\", line 3, in remove")
    assertThat(logged.last()).isEqualTo("ready")
  }

  @Test
  fun theFakeComputerRunsOnAFreePortWithPacedAnalysesAndNoBytecode() {
    assertThat(hostComputerCommand("python", "/repo/android/$HOST_COMPUTER_SCRIPT")).containsExactly(
      "python", "-B", "/repo/android/scripts/device-qa/host_computer.py", "--port", "0", "--analysis-seconds", "30",
    ).inOrder()
  }

  @Test
  fun windowsStartsItWithPythonAndEveryOtherSystemWithPython3() {
    assertThat(defaultPythonLauncher("Windows 11")).isEqualTo("python")
    assertThat(defaultPythonLauncher("Linux")).isEqualTo("python3")
    assertThat(defaultPythonLauncher("Mac OS X")).isEqualTo("python3")
  }

  @Test
  fun theChildProcessIsReadyAfterItsAnnouncementGivesCodesAndCountsOnRequestAndQuitsOnClose() {
    val computer = FakeComputerProcess.start(stand(), log, readyTimeoutMs = 60_000)
    assertThat(computer.emulatorAddress).isEqualTo("10.0.2.2:41234")
    assertThat(computer.seededClip).isEqualTo("job-seeded")
    assertThat(computer.newPairingCode()).isEqualTo("111111")
    assertThat(computer.jobCount()).isEqualTo(2)
    // Each `status` answers two lines, and both are read: the phone count is this answer's, never the last one's.
    assertThat(computer.phoneCount()).isEqualTo(1)
    assertThat(computer.jobCount()).isEqualTo(3)
    assertThat(computer.newPairingCode()).isEqualTo("222222")
    assertThat(computer.phoneCount()).isEqualTo(0)
    val quit = temporary.root.resolve("quit")
    computer.close()
    // The stand-in writes this file when `quit` reaches it, before it exits.
    assertThat(quit.isFile).isTrue()
  }

  @Test
  fun aChildThatEndsBeforeReadyFailsTheStartWithItsStatus() {
    val failed = assertThrows(IllegalStateException::class.java) {
      FakeComputerProcess.start(stand(exitBeforeReady = true), log, readyTimeoutMs = 60_000)
    }
    assertThat(failed).hasMessageThat().contains("exited (status 3) before ready")
  }

  private fun ask(port: Int, command: String): String =
    Socket(InetAddress.getLoopbackAddress(), port).use { socket ->
      socket.soTimeout = 10_000
      socket.getOutputStream().write((command + "\n").toByteArray(StandardCharsets.UTF_8))
      socket.getOutputStream().flush()
      socket.getInputStream().bufferedReader(StandardCharsets.UTF_8).readLine()
    }

  /** A Java program that speaks host_computer.py's protocol, run with this JDK's source launcher. */
  private fun stand(exitBeforeReady: Boolean = false): List<String> {
    val source = temporary.newFile("Stand.java")
    val quit = File(temporary.root, "quit").absolutePath.replace("\\", "\\\\")
    source.writeText(
      """
      import java.io.*;
      import java.nio.file.*;
      public class Stand {
        public static void main(String[] args) throws Exception {
          ${ANNOUNCEMENT.dropLast(1).joinToString("\n") { "System.out.println(\"$it\");" }}
          if ($exitBeforeReady) System.exit(3);
          System.out.println("ready");
          System.out.flush();
          BufferedReader in = new BufferedReader(new InputStreamReader(System.in, "UTF-8"));
          String[] codes = {"111111", "222222"};
          int[] jobs = {2, 2, 3, 3};
          int[] phones = {5, 1, 7, 0};
          int next = 0;
          int asked = 0;
          for (String line; (line = in.readLine()) != null; ) {
            if (line.equals("pair")) System.out.println("pairing code: " + codes[next++] + " (valid for 5 minutes)");
            if (line.equals("status")) {
              System.out.println("jobs: " + jobs[asked] + " (done 1, error 1)");
              System.out.println("phones: " + phones[asked++]);
            }
            if (line.equals("quit")) {
              Files.write(Paths.get("$quit"), new byte[0]);
              System.out.println("stopped: the throwaway directory was deleted");
              System.exit(0);
            }
            System.out.flush();
          }
        }
      }
      """.trimIndent(),
    )
    val java = File(System.getProperty("java.home"), "bin/java").absolutePath
    return listOf(java, "-Xshare:auto", source.absolutePath)
  }

  private companion object {
    /** The pairing-code placeholder documents may show (server-contract 2.2). */
    const val PLACEHOLDER = "482913"

    val ANNOUNCEMENT = listOf(
      "PhonoTrainer host-side fake computer: synthetic analyses, every download refused (server-contract 12).",
      "throwaway directory: /tmp/phonotrainer-fake-computer-x",
      "listening: 127.0.0.1:41234",
      "emulator: 10.0.2.2:41234",
      "seeded clip: job-seeded",
      "pairing code: $PLACEHOLDER (valid for 5 minutes, single use)",
      "ready",
    )
  }
}
