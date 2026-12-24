package com.mapineda48.phonotrainer.buildlogic

import com.google.common.truth.Truth.assertThat
import java.io.File
import java.net.InetAddress
import java.net.Socket
import java.nio.charset.StandardCharsets
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import org.gradle.api.logging.Logging
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The harness for the host-side fake computer of `:qasmoke` and `:baselineprofile` (server-contract 12; build-logic
 * `HostComputer.kt`): the line protocol a test speaks over the emulator's 10.0.2.2, the single start of the fake
 * computer (in the background as soon as the harness is bound, or on the first command), the reading of
 * `host_computer.py`'s announcement, fresh pairing codes only, the extra clips, the timeouts, and the child process's
 * own protocol, driven here by a stand-in program that prints the same lines and serves the same web call (a Java
 * source file run by this JDK, so the test needs no Python).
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
  fun prepareStartsTheFakeComputerBeforeAnyCommandAndOnlyOnce() {
    val starts = AtomicInteger()
    val stand = Stand(emptyList<String>().iterator())
    HostComputerHarness(log) { starts.incrementAndGet(); stand }.use { harness ->
      harness.prepare()
      waitUntil { starts.get() == 1 }
      assertThat(harness.reply("computer")).isEqualTo("ok 10.0.2.2:41234 job-seeded")
      assertThat(starts.get()).isEqualTo(1)
    }
  }

  @Test
  fun aCommandThatComesDuringTheStartWaitsForIt() {
    val release = CountDownLatch(1)
    val starts = AtomicInteger()
    val stand = Stand(emptyList<String>().iterator())
    HostComputerHarness(log) {
      starts.incrementAndGet()
      release.await(10, TimeUnit.SECONDS)
      stand
    }.use { harness ->
      harness.prepare()
      waitUntil { starts.get() == 1 }
      val answer = AtomicReference<String>()
      val asking = Thread { answer.set(ask(harness.port, "computer")) }.apply { start() }
      asking.join(300)
      assertThat(answer.get()).isNull()
      release.countDown()
      asking.join(10_000)
      assertThat(answer.get()).isEqualTo("ok 10.0.2.2:41234 job-seeded")
      assertThat(starts.get()).isEqualTo(1)
    }
  }

  @Test(timeout = 30_000)
  fun closingTheHarnessEndsAStartStillRunning() {
    val started = CountDownLatch(1)
    val harness = HostComputerHarness(log) { stopped ->
      started.countDown()
      // A start that would wait for minutes looks at the harness between its reads.
      while (!stopped()) Thread.sleep(10)
      error("the build ended")
    }
    harness.prepare()
    assertThat(started.await(10, TimeUnit.SECONDS)).isTrue()
    val begun = System.nanoTime()
    harness.close()
    assertThat(TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - begun)).isLessThan(5_000L)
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
  fun aLineLeftByAnEarlierCommandIsNeverTheAnswerOfTheNext() {
    // A `pair` that gave up waiting: its code came later, and the next `pair` replaces it.
    val lines = Lines()
    lines.put("pairing code: $PLACEHOLDER (valid for 5 minutes, single use)")
    lines.put("GET /api/phone/health 200")
    lines.drain()
    lines.put("pairing code: 105377 (valid for 5 minutes, single use)")
    var code: String? = null
    lines.await(1_000, "a pairing code", { false }, { 0 }) { line ->
      Announcement.code(line)?.also { code = it } != null
    }
    assertThat(code).isEqualTo("105377")
  }

  @Test
  fun theEndOfTheOutputOutlivesADrainAndFailsEveryWait() {
    val lines = Lines()
    lines.put("ready")
    lines.end()
    lines.drain()
    repeat(2) {
      val failed = assertThrows(IllegalStateException::class.java) {
        lines.await(1_000, "a pairing code", { false }, { 3 }) { true }
      }
      assertThat(failed).hasMessageThat().contains("exited (status 3) before a pairing code")
    }
  }

  @Test
  fun aWaitEndsAsSoonAsTheHarnessCloses() {
    val failed = assertThrows(IllegalStateException::class.java) {
      Lines().await(60_000, "ready", { true }, { 0 }) { true }
    }
    assertThat(failed).hasMessageThat().contains("the build ended before ready")
  }

  @Test
  fun theAnnouncementGivesTheEmulatorsAddressAndTheSeedAndTheLogNeverShowsACode() {
    val announcement = Announcement()
    ANNOUNCEMENT.forEach(announcement::read)
    assertThat(announcement.emulator).isEqualTo("10.0.2.2:41234")
    assertThat(announcement.seed).isEqualTo("job-seeded")
    assertThat(announcement.throwaway).isEqualTo(File("/tmp/phonotrainer-fake-computer-x"))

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
  fun theStatusLineGivesTheCountOfEachStatus() {
    assertThat(Announcement.statuses("jobs: 20 (done 18, error 1, running 1)"))
      .containsExactly("done", 18, "error", 1, "running", 1)
    assertThat(Announcement.statuses("jobs: 0")).isEmpty()
    assertThat(Announcement.statuses("ready")).isEmpty()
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
  fun theTestsWaitLongerThanTheLongestStart() {
    for (setup in listOf(HostComputerSetup.QASMOKE, HostComputerSetup.BASELINE_PROFILE)) {
      assertThat(setup.answerTimeoutMs).isGreaterThan(setup.startTimeoutMs)
    }
    // Twenty clips: "ready", the extra clips, then the command itself.
    val ready = FakeComputerProcess.READY_TIMEOUT_MS
    val command = FakeComputerProcess.COMMAND_TIMEOUT_MS
    assertThat(HostComputerSetup.BASELINE_PROFILE.startTimeoutMs)
      .isEqualTo(ready + FakeComputerProcess.SEED_TIMEOUT_MS + command)
    assertThat(HostComputerSetup.QASMOKE.startTimeoutMs).isEqualTo(ready + command)
    assertThat(HostComputerSetup.BASELINE_PROFILE.answerTimeoutMs).isEqualTo(570_000L)
    assertThat(HostComputerSetup.QASMOKE.answerTimeoutMs).isEqualTo(270_000L)
  }

  @Test
  fun aPathGoesToTheWebCallAsOneJsonString() {
    val path = "C:\\Temp\\a \"b\"\n"
    assertThat(FakeComputerProcess.jsonString(path)).isEqualTo("\"C:\\\\Temp\\\\a \\\"b\\\"\\u000a\"")
  }

  @Test
  fun theFakeComputerRunsOnAFreePortWithItsModulesAnalysesAndNoBytecode() {
    val script = "/repo/android/$HOST_COMPUTER_SCRIPT"
    assertThat(hostComputerCommand("python", script, HostComputerSetup.QASMOKE.analysisSeconds)).containsExactly(
      "python", "-B", "/repo/android/scripts/device-qa/host_computer.py", "--port", "0", "--analysis-seconds", "30",
    ).inOrder()
    assertThat(hostComputerCommand("python3", script, HostComputerSetup.BASELINE_PROFILE.analysisSeconds).last())
      .isEqualTo("0.2")
    assertThat(HostComputerSetup.QASMOKE.clips).isEqualTo(1)
    assertThat(HostComputerSetup.BASELINE_PROFILE.clips).isEqualTo(20)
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
  fun aCodeThatCameAfterItsCallerStoppedWaitingIsNeverHandedOut() {
    // The stand-in follows each status answer with a code nobody asked for, as a `pair` that gave up waiting leaves.
    val computer = FakeComputerProcess.start(stand(lateCode = true), log, readyTimeoutMs = 60_000)
    try {
      val before = computer.linesFollowed
      assertThat(computer.jobCount()).isEqualTo(2)
      waitUntil { computer.linesFollowed >= before + 2 }
      assertThat(computer.newPairingCode()).isEqualTo("111111")
    } finally {
      computer.close()
    }
  }

  @Test
  fun aStartWithMoreClipsAddsCopiesOfTheSeedMediaAndIsReadyOnceTheyAreDone() {
    val computer = FakeComputerProcess.start(stand(serveClips = true), log, clips = 4, readyTimeoutMs = 60_000)
    try {
      // The stand-in counts its seeded clip and each one its web call took, all done at once.
      assertThat(computer.jobCount()).isEqualTo(4)
      val seed = temporary.root.resolve("throwaway/seed")
      assertThat(seed.list()!!.sorted()).containsExactly(
        "Synthetic clip 02.mp4",
        "Synthetic clip 03.mp4",
        "Synthetic clip 04.mp4",
        "seed.mp4",
      ).inOrder()
      assertThat(temporary.root.resolve("posted").readLines()).containsExactly(
        seed.resolve("Synthetic clip 02.mp4").absolutePath,
        seed.resolve("Synthetic clip 03.mp4").absolutePath,
        seed.resolve("Synthetic clip 04.mp4").absolutePath,
      ).inOrder()
      assertThat(computer.newPairingCode()).isEqualTo("111111")
    } finally {
      computer.close()
    }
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

  private fun waitUntil(condition: () -> Boolean) {
    val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
    while (!condition()) {
      check(System.nanoTime() < end) { "timed out" }
      Thread.sleep(10)
    }
  }

  /**
   * A Java program that speaks host_computer.py's protocol, run with this JDK's source launcher. With [serveClips] it
   * announces a throwaway directory holding seed media, and serves `POST /api/jobs` on the port of its emulator line
   * (each path it takes appended to the file `posted`); its `status` then counts its seeded clip and those, all done.
   * With [lateCode] each `status` answer is followed by a pairing code nobody asked for.
   */
  private fun stand(
    exitBeforeReady: Boolean = false,
    serveClips: Boolean = false,
    lateCode: Boolean = false,
  ): List<String> {
    val throwaway = File(temporary.root, "throwaway").apply { resolve("seed").mkdirs() }
    throwaway.resolve("seed/seed.mp4").writeBytes(byteArrayOf(0, 0, 0, 24))
    val properties = temporary.newFile("stand.properties")
    properties.writeText(
      listOf(
        "quit" to File(temporary.root, "quit"),
        "posted" to File(temporary.root, "posted"),
        "throwaway" to throwaway,
      ).joinToString("\n") { (key, file) -> "$key=" + file.absolutePath.replace("\\", "\\\\") },
    )
    val announcement = if (serveClips) STAND_CLIPS_ANNOUNCEMENT else STAND_ANNOUNCEMENT
    val source = temporary.newFile("Stand.java")
    source.writeText(
      STAND_SOURCE.replace("ANNOUNCEMENT;", announcement)
        .replace("EXIT_BEFORE_READY", "$exitBeforeReady")
        .replace("LATE_CODE", "$lateCode"),
    )
    val java = File(System.getProperty("java.home"), "bin/java").absolutePath
    return listOf(java, "-Xshare:auto", source.absolutePath, properties.absolutePath)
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

    /** The stand-in's lines before "ready": [ANNOUNCEMENT]'s, or its own with its web call's port. */
    val STAND_ANNOUNCEMENT = ANNOUNCEMENT.dropLast(1).joinToString("\n") { "System.out.println(\"$it\");" }
    const val STAND_CLIPS_ANNOUNCEMENT = """
          System.out.println("throwaway directory: " + settings.getProperty("throwaway"));
          System.out.println("emulator: 10.0.2.2:" + server.getAddress().getPort());
          System.out.println("seeded clip: job-seeded");
          clipsServed = true;
    """

    /** The stand-in; its paths come from a properties file, so no path is spliced into its source. */
    val STAND_SOURCE = """
      import com.sun.net.httpserver.HttpServer;
      import java.io.*;
      import java.net.InetSocketAddress;
      import java.nio.charset.StandardCharsets;
      import java.nio.file.*;
      import java.util.Properties;
      import java.util.concurrent.atomic.AtomicInteger;
      public class Stand {
        static boolean clipsServed = false;
        public static void main(String[] args) throws Exception {
          Properties settings = new Properties();
          try (Reader reader = Files.newBufferedReader(Paths.get(args[0]), StandardCharsets.UTF_8)) {
            settings.load(reader);
          }
          Path posted = Paths.get(settings.getProperty("posted"));
          AtomicInteger clips = new AtomicInteger();
          HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
          server.createContext("/api/jobs", exchange -> {
            String body = new String(exchange.getRequestBody().readAllBytes(), StandardCharsets.UTF_8);
            int start = body.indexOf("\"path\": \"") + 9;
            String path = body.substring(start, body.lastIndexOf('"')).replace("\\\\", "\\");
            Files.write(posted, (path + "\n").getBytes(StandardCharsets.UTF_8),
              StandardOpenOption.CREATE, StandardOpenOption.APPEND);
            clips.incrementAndGet();
            exchange.sendResponseHeaders(201, -1);
            exchange.close();
          });
          server.start();
          ANNOUNCEMENT;
          if (EXIT_BEFORE_READY) System.exit(3);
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
              int done = 1 + clips.get();
              int at = Math.min(asked++, 3);
              System.out.println(clipsServed ? "jobs: " + done + " (done " + done + ")" : "jobs: " + jobs[at] + " (done 1, error 1)");
              System.out.println("phones: " + phones[at]);
              if (LATE_CODE) System.out.println("pairing code: 999999 (valid for 5 minutes)");
            }
            if (line.equals("quit")) {
              Files.write(Paths.get(settings.getProperty("quit")), new byte[0]);
              System.out.println("stopped: the throwaway directory was deleted");
              System.exit(0);
            }
            System.out.flush();
          }
          server.stop(0);
        }
      }
    """.trimIndent()
  }
}
