package com.mapineda48.phonotrainer.buildlogic

import com.android.build.api.variant.TestAndroidComponentsExtension
import java.io.BufferedReader
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.Writer
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URI
import java.nio.charset.StandardCharsets
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.gradle.api.Project
import org.gradle.api.Transformer
import org.gradle.api.logging.Logger
import org.gradle.api.logging.Logging
import org.gradle.api.provider.Property
import org.gradle.api.services.BuildService
import org.gradle.api.services.BuildServiceParameters
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.registerIfAbsent

/**
 * The host-side fake computer for the black-box modules (server-contract 12, architecture 21.6): `:qasmoke` through the
 * convention plugin `phonotrainer.android.test.hostcomputer` ([HostComputerSetup.QASMOKE]) and `:baselineprofile`
 * through `phonotrainer.android.baselineprofile` ([HostComputerSetup.BASELINE_PROFILE]). One command, the module's
 * device test task (`./gradlew :qasmoke:pixel9Api36QaAndroidTest`, `./gradlew :app:generateBaselineProfile`…), runs
 * them against the real server code.
 *
 * The test task gets two instrumentation arguments: [HOST_COMPUTER_ARGUMENT] = `10.0.2.2:<port>`, the address at which
 * the emulator reaches a small line-based harness that the build runs on this computer's loopback, and
 * [HOST_COMPUTER_TIMEOUT_ARGUMENT], how long a test waits for the harness's answer: longer than the harness's longest
 * start ([HostComputerSetup.startTimeoutMs]), so a start that fails reaches the test with its reason. The address is
 * computed when the test task reads its inputs, at execution time, so every run gets a free port, and the fake
 * computer starts then, in the background, while the managed device boots and the APKs are installed. A test asks
 * the harness, through that socket:
 * - `computer`: the fake computer's address as the emulator types it and the id of its seeded clip
 *   (`ok 10.0.2.2:41234 <job id>`), once `scripts/device-qa/host_computer.py` said "ready" and holds the setup's
 *   finished clips: the one it seeds and, for more, copies of its media added through its web API (NFR-02 measures
 *   Home "with 20 clips"). A command that comes earlier waits for that;
 * - `pair`: a fresh pairing code (`ok <six digits>`), which the harness gets by sending `pair` to the fake computer's
 *   standard input. A code lives five minutes and is single use, so each test asks for its own right before typing
 *   it; the code goes only through the two pipes and the socket, never to a file or to the build's log. A code that
 *   came after its caller stopped waiting is dropped, never handed out: the next `pair` has replaced it;
 * - `jobs`: how many jobs the fake computer holds (`ok <count>`, from the first line `status` answers), so a test sees
 *   a deletion reach the computer;
 * - `phones`: how many paired phones it has that are not revoked (`ok <count>`, from the second line), so a test sees
 *   "Forget this computer…" reach the computer: the phone forgets it either way (spec F-22).
 *
 * The fake computer and the harness stop when the build ends (the service is closed, a start still running included),
 * and the fake computer deletes its throwaway directory. It is started with `python` on Windows and `python3`
 * elsewhere, or with `-Pphonotrainer.python=<interpreter>`; `host_computer.py` then finds the repository's virtual
 * environment itself (`PHONOTRAINER_PYTHON`, then `.venv` in this checkout or in the main checkout of its worktrees).
 */
internal fun Project.useHostComputer(setup: HostComputerSetup) {
  val script = rootDir.resolve(HOST_COMPUTER_SCRIPT)
  // One per module: :qasmoke's and :baselineprofile's fake computers differ, and one build may run both.
  val name = "phonotrainerHostComputer" + path.replace(':', '_')
  val service = gradle.sharedServices.registerIfAbsent(name, HostComputerService::class) {
    parameters.launcher.set(providers.gradleProperty("phonotrainer.python").orElse(defaultPythonLauncher()))
    parameters.script.set(script.absolutePath)
    parameters.clips.set(setup.clips)
    parameters.analysisSeconds.set(setup.analysisSeconds)
  }
  extensions.configure<TestAndroidComponentsExtension> {
    onVariants { variant ->
      variant.instrumentationRunnerArguments.put(HOST_COMPUTER_ARGUMENT, service.map(HarnessAddress()))
      variant.instrumentationRunnerArguments.put(HOST_COMPUTER_TIMEOUT_ARGUMENT, setup.answerTimeoutMs.toString())
    }
  }
  tasks.named { it.endsWith("AndroidTest") }.configureEach { usesService(service) }
}

/** The instrumentation argument that carries the harness's address (`10.0.2.2:<port>`) to the tests. */
const val HOST_COMPUTER_ARGUMENT = "hostComputer"

/** The instrumentation argument that tells the tests how long to wait for an answer, in ms. */
const val HOST_COMPUTER_TIMEOUT_ARGUMENT = "hostComputerTimeoutMs"

/** WP-06's host-side fake computer, relative to `android/`. */
internal const val HOST_COMPUTER_SCRIPT = "scripts/device-qa/host_computer.py"

/** The emulator's alias of this computer's loopback (server-contract 12). */
internal const val EMULATOR_HOST = "10.0.2.2"

/**
 * What a module's fake computer holds: [clips] finished clips (the one `host_computer.py` seeds, then copies of its
 * media) and analyses that take [analysisSeconds] s each (`--analysis-seconds`; the seeded clip is made without
 * pacing).
 */
internal data class HostComputerSetup(val clips: Int, val analysisSeconds: String) {
  init {
    require(clips >= 1) { "the fake computer always seeds one clip" }
  }

  /** The longest a start can take until the first answer: "ready", the extra clips, and that command itself. */
  val startTimeoutMs: Long
    get() = FakeComputerProcess.READY_TIMEOUT_MS + (if (clips > 1) FakeComputerProcess.SEED_TIMEOUT_MS else 0L) +
      FakeComputerProcess.COMMAND_TIMEOUT_MS

  /** How long a test waits for an answer ([HOST_COMPUTER_TIMEOUT_ARGUMENT]): past [startTimeoutMs], with a margin. */
  val answerTimeoutMs: Long
    get() = startTimeoutMs + ANSWER_MARGIN_MS

  companion object {
    /**
     * `:qasmoke`: its seeded clip, and analyses long enough for a test to open the request of an upload and cancel it
     * while the computer still analyzes it, short enough for a smoke. A cancel lands within one of the analysis's nine
     * steps (about 3 s).
     */
    val QASMOKE = HostComputerSetup(clips = 1, analysisSeconds = "30")

    /** `:baselineprofile`: NFR-02's twenty clips, analysed as fast as the fake computer goes. */
    val BASELINE_PROFILE = HostComputerSetup(clips = 20, analysisSeconds = "0.2")

    /** Between the harness giving up on a start and a test giving up on its answer: time for the reason to travel. */
    const val ANSWER_MARGIN_MS = 60_000L
  }
}

/** The fake computer on a free port, with no bytecode written; it prints the emulator's address of that port. */
internal fun hostComputerCommand(launcher: String, script: String, analysisSeconds: String): List<String> =
  listOf(launcher, "-B", script, "--port", "0", "--analysis-seconds", analysisSeconds)

/** Windows has no `python3` (its name there is the Store's installer stub); Linux and macOS may have no `python`. */
internal fun defaultPythonLauncher(os: String = System.getProperty("os.name").orEmpty()): String =
  if (os.startsWith("Windows", ignoreCase = true)) "python" else "python3"

/** Reads the harness's address from the service when the test task resolves its instrumentation arguments. */
internal class HarnessAddress : Transformer<String, HostComputerService> {
  override fun transform(service: HostComputerService): String = service.harnessAddress()
}

/**
 * The build service behind [useHostComputer]: the harness's socket, bound on first use, and the fake computer, started
 * then in the background. Closed by Gradle when the build ends, whatever its outcome.
 */
abstract class HostComputerService : BuildService<HostComputerService.Params>, AutoCloseable {
  interface Params : BuildServiceParameters {
    /** The interpreter that runs `host_computer.py` (which finds the repository's virtual environment itself). */
    val launcher: Property<String>

    /** The absolute path of `host_computer.py`. */
    val script: Property<String>

    /** How many finished clips the fake computer holds before it answers ([HostComputerSetup.clips]). */
    val clips: Property<Int>

    /** How long each of its synthetic analyses takes, in s ([HostComputerSetup.analysisSeconds]). */
    val analysisSeconds: Property<String>
  }

  private val log: Logger = Logging.getLogger(HostComputerService::class.java)
  private var harness: HostComputerHarness? = null

  /** `10.0.2.2:<port>` of the harness, which listens on this computer's loopback from now until the build ends. */
  @Synchronized
  fun harnessAddress(): String {
    val running = harness ?: HostComputerHarness(log) { stopped ->
      val seconds = parameters.analysisSeconds.get()
      val command = hostComputerCommand(parameters.launcher.get(), parameters.script.get(), seconds)
      FakeComputerProcess.start(command, log, clips = parameters.clips.get(), stopped = stopped)
    }.also {
      harness = it
      log.lifecycle("host-side fake computer harness: {} from the emulator", "$EMULATOR_HOST:${it.port}")
      it.prepare()
    }
    return "$EMULATOR_HOST:${running.port}"
  }

  @Synchronized
  override fun close() {
    harness?.close()
    harness = null
  }
}

/** What the harness needs of a fake computer: where the emulator reaches it, its seeded clip, fresh codes, a stop. */
internal interface FakeComputer : AutoCloseable {
  /** `10.0.2.2:<port>`, as a learner types it on the emulator. */
  val emulatorAddress: String

  /** The job id of the finished clip the fake computer seeds. */
  val seededClip: String

  /** A new pairing code (it replaces the previous one). */
  fun newPairingCode(): String

  /** How many jobs the fake computer holds now, of every status. */
  fun jobCount(): Int

  /** How many paired phones it has now that are not revoked (an unpaired phone revokes itself). */
  fun phoneCount(): Int
}

/**
 * The line-based harness: one command per connection on [port] (loopback only), answered with one line, `ok …` or
 * `error <reason>`. The fake computer is started by [start] once, by [prepare] or by the first command that needs it,
 * whichever comes first, and closed with the harness; [start] gets a check that says when the harness is closing, so
 * a start still running then ends at once.
 */
internal class HostComputerHarness(
  private val log: Logger,
  private val start: (stopped: () -> Boolean) -> FakeComputer,
) : AutoCloseable {
  private val server = ServerSocket(0, BACKLOG, InetAddress.getLoopbackAddress())

  @Volatile
  private var closed = false
  private var computer: FakeComputer? = null
  private var failure: String? = null

  val port: Int = server.localPort

  init {
    Thread(::serve, "host-computer-harness").apply { isDaemon = true }.start()
  }

  /**
   * Starts the fake computer now, in the background (while the managed device boots and the APKs are installed); a
   * command that comes meanwhile waits for it. A start that fails is kept for every command to answer.
   */
  fun prepare() {
    Thread({
      try {
        synchronized(this) { computer() }
      } catch (failed: Exception) {
        log.warn("host-side fake computer harness: {}", failed.message)
      }
    }, "host-computer-start").apply { isDaemon = true }.start()
  }

  private fun serve() {
    while (!server.isClosed) {
      val client = try {
        server.accept()
      } catch (failed: IOException) {
        if (server.isClosed) return
        log.warn("host-side fake computer harness: {}", failed.message)
        continue
      }
      handle(client)
    }
  }

  /**
   * Answers one connection and closes it. Whatever goes wrong with one test's connection is logged and ends only that
   * connection: the harness goes on serving, so a later test never meets a refused connection without a reason.
   */
  internal fun handle(client: Socket) {
    try {
      client.use(::answer)
    } catch (failed: Exception) {
      val reason = failed.message ?: failed.javaClass.simpleName
      log.warn("host-side fake computer harness: a connection failed ({})", reason)
    }
  }

  private fun answer(client: Socket) {
    val reply = try {
      client.soTimeout = READ_TIMEOUT_MS
      val command = client.getInputStream().bufferedReader(StandardCharsets.UTF_8).readLine()?.trim()
      reply(command)
    } catch (failed: Exception) {
      "error ${failed.message ?: failed.javaClass.simpleName}"
    }
    try {
      val out = client.getOutputStream().writer(StandardCharsets.UTF_8)
      out.write(reply + "\n")
      out.flush()
    } catch (gone: IOException) {
      log.warn("host-side fake computer harness: the test left before its answer ({})", gone.message)
    }
  }

  /** The answer to one command line (also the harness's unit-tested logic). */
  @Synchronized
  fun reply(command: String?): String = when (command) {
    "computer" -> computer().let { "ok ${it.emulatorAddress} ${it.seededClip}" }
    "pair" -> "ok ${computer().newPairingCode()}"
    "jobs" -> "ok ${computer().jobCount()}"
    "phones" -> "ok ${computer().phoneCount()}"
    else -> "error unknown command (computer, pair, jobs, phones)"
  }

  /** The running fake computer; a start that failed is not retried, so every later test reads the same reason. */
  private fun computer(): FakeComputer {
    computer?.let { return it }
    failure?.let { throw IllegalStateException(it) }
    return try {
      start { closed }.also { computer = it }
    } catch (failed: Exception) {
      failure = "the host-side fake computer did not start: ${failed.message}"
      throw IllegalStateException(failure, failed)
    }
  }

  /** Stops serving; a start still running sees it and ends, then the fake computer is closed. */
  override fun close() {
    closed = true
    try {
      server.close()
    } finally {
      synchronized(this) {
        computer?.close()
        computer = null
      }
    }
  }

  private companion object {
    const val BACKLOG = 8
    const val READ_TIMEOUT_MS = 30_000
  }
}

/**
 * The lines a child process printed and nobody has read yet, with the mark of its end. [await] reads them in order;
 * [drain] drops those already there, so a command's answer is never taken from an earlier command's late one.
 */
internal class Lines {
  private val queue = LinkedBlockingQueue<Line>()

  fun put(text: String) = queue.put(Line.Text(text))

  /** The process's output ended (it exited): every later [await] fails with [exitStatus]. */
  fun end() = queue.put(Line.End)

  /** Drops the lines already followed and not read; the end of the output stays for [await]. */
  fun drain() {
    while (true) {
      when (queue.poll()) {
        null -> return
        Line.End -> {
          queue.put(Line.End)
          return
        }
        is Line.Text -> continue
      }
    }
  }

  /**
   * Reads lines until [done] says so; fails when the output ends first ([exitStatus] says how), when [timeoutMs]
   * passes or as soon as [stopped] says the harness is closing.
   */
  fun await(timeoutMs: Long, what: String, stopped: () -> Boolean, exitStatus: () -> Int, done: (String) -> Boolean) {
    val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMs)
    while (true) {
      check(!stopped()) { "the build ended before $what" }
      val left = deadline - System.nanoTime()
      check(left > 0) { "no $what from host_computer.py within ${timeoutMs / 1000} s" }
      when (val line = queue.poll(minOf(left, SLICE_NS), TimeUnit.NANOSECONDS)) {
        null -> continue
        Line.End -> {
          queue.put(Line.End)
          error("host_computer.py exited (status ${exitStatus()}) before $what")
        }
        is Line.Text -> if (done(line.text)) return
      }
    }
  }

  private sealed interface Line {
    data class Text(val text: String) : Line

    data object End : Line
  }

  private companion object {
    /** How often a wait looks whether the harness is closing. */
    val SLICE_NS = TimeUnit.MILLISECONDS.toNanos(250)
  }
}

/**
 * `host_computer.py` as a child process: its standard output followed line by line (server-contract 12's
 * announcement: "throwaway directory: …", "emulator: 10.0.2.2:<port>", "seeded clip: <id>", "pairing code: <code> …",
 * "ready"), its commands written to its standard input. Every line goes to the build's log as [LogRedaction] shows
 * it: no pairing code, no throwaway path.
 */
internal class FakeComputerProcess private constructor(
  private val process: Process,
  private val log: Logger,
  private val stopped: () -> Boolean,
) : FakeComputer {
  private val lines = Lines()
  private val followed = AtomicInteger()
  private val input: Writer = process.outputStream.writer(StandardCharsets.UTF_8)
  private val redaction = LogRedaction()
  private val announcement = Announcement()

  override val emulatorAddress: String
    get() = checkNotNull(announcement.emulator)
  override val seededClip: String
    get() = checkNotNull(announcement.seed)

  init {
    follow(process.inputStream, "host-computer-stdout") { line ->
      lines.put(line)
      followed.incrementAndGet()
      log.lifecycle("host-side fake computer: {}", redaction.apply(line))
    }
    follow(process.errorStream, "host-computer-stderr") { line ->
      log.warn("host-side fake computer: {}", redaction.apply(line))
    }
  }

  /** How many lines of its standard output were followed so far (for the tests). */
  internal val linesFollowed: Int
    get() = followed.get()

  private fun awaitReady(timeoutMs: Long) {
    await(timeoutMs, "ready") { line ->
      announcement.read(line)
      line == "ready"
    }
    checkNotNull(announcement.emulator) { "no \"emulator:\" line before \"ready\"" }
    checkNotNull(announcement.seed) { "no \"seeded clip:\" line before \"ready\"" }
  }

  @Synchronized
  override fun newPairingCode(): String {
    send("pair")
    var code: String? = null
    await(COMMAND_TIMEOUT_MS, "a pairing code") { line -> Announcement.code(line)?.also { code = it } != null }
    return checkNotNull(code)
  }

  override fun jobCount(): Int = status().jobs

  override fun phoneCount(): Int = status().phones

  /**
   * `status` on its standard input; it answers two lines, "jobs: <count> (<count by status>)" and "phones: <count>".
   * Both are read, so neither is left for the next command to take as its answer.
   */
  @Synchronized
  private fun status(): Status {
    send("status")
    var jobs: Pair<Int, Map<String, Int>>? = null
    await(COMMAND_TIMEOUT_MS, "a job count") { line ->
      Announcement.jobs(line)?.let { count -> jobs = count to Announcement.statuses(line) } != null
    }
    var phones: Int? = null
    await(COMMAND_TIMEOUT_MS, "a phone count") { line -> Announcement.phones(line)?.also { phones = it } != null }
    val (count, statuses) = checkNotNull(jobs)
    return Status(count, statuses, checkNotNull(phones))
  }

  /** A `status` answer: how many jobs, how many of each status, and how many paired phones are not revoked. */
  private class Status(val jobs: Int, val statuses: Map<String, Int>, val phones: Int)

  /**
   * Makes [clips] finished clips in all: the seeded one and copies of its media in its seed folder, each added through
   * the fake computer's web API on the loopback (`POST /api/jobs` with its path, as the browser's "Analyze" does), then
   * waits until `status` counts them done. A clip that ends in error or cancelled fails the start.
   */
  private fun seed(clips: Int, timeoutMs: Long) {
    if (clips <= 1) return
    val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMs)
    val throwaway = checkNotNull(announcement.throwaway) { "no \"throwaway directory:\" line before \"ready\"" }
    val folder = File(throwaway, "seed")
    val media = folder.listFiles().orEmpty()
      .filter { it.isFile && it.extension.lowercase() in MEDIA }
      .minByOrNull { it.name } ?: error("the fake computer's seed media was not found")
    val port = emulatorAddress.substringAfterLast(':').toInt()
    for (number in 2..clips) {
      val copy = File(folder, "Synthetic clip %02d.%s".format(number, media.extension))
      media.copyTo(copy, overwrite = true)
      addJob(port, copy)
    }
    while (true) {
      val statuses = status().statuses
      val failed = FAILED.sumOf { statuses[it] ?: 0 }
      check(failed == 0) { "$failed of the fake computer's clips did not finish" }
      val done = statuses["done"] ?: 0
      if (done >= clips) {
        log.lifecycle("host-side fake computer: {} finished clips", done)
        return
      }
      check(System.nanoTime() < deadline) { "$done of $clips clips finished within ${timeoutMs / 1000} s" }
      check(!stopped()) { "the build ended before the clips finished" }
      TimeUnit.MILLISECONDS.sleep(SEED_POLL_MS)
    }
  }

  /** `POST /api/jobs {"path": …}`; the answer is the new job, 201. */
  private fun addJob(port: Int, media: File) {
    val connection = URI("http://127.0.0.1:$port/api/jobs").toURL().openConnection() as HttpURLConnection
    try {
      connection.requestMethod = "POST"
      connection.connectTimeout = COMMAND_TIMEOUT_MS.toInt()
      connection.readTimeout = COMMAND_TIMEOUT_MS.toInt()
      connection.doOutput = true
      connection.setRequestProperty("Content-Type", "application/json")
      val body = """{"path": ${jsonString(media.absolutePath)}}"""
      connection.outputStream.use { it.write(body.toByteArray(StandardCharsets.UTF_8)) }
      // The status only: an error's body may name the throwaway directory, which stays out of every message.
      check(connection.responseCode == HTTP_CREATED) { "adding a clip answered ${connection.responseCode}" }
    } finally {
      connection.disconnect()
    }
  }

  private fun send(command: String) {
    // A line printed after its reader stopped waiting would pass for this command's answer.
    lines.drain()
    input.write(command + "\n")
    input.flush()
  }

  private fun await(timeoutMs: Long, what: String, done: (String) -> Boolean) =
    lines.await(timeoutMs, what, stopped, { process.waitFor() }, done)

  /** `quit` on its standard input; it deletes its throwaway directory and exits. Forced only when it does not. */
  override fun close() {
    if (process.isAlive) {
      try {
        input.write("quit\n")
        input.flush()
      } catch (gone: IOException) {
        log.warn("host-side fake computer: its input is closed ({})", gone.message)
      }
    }
    if (!process.waitFor(STOP_TIMEOUT_MS, TimeUnit.MILLISECONDS)) {
      val seconds = STOP_TIMEOUT_MS / 1000
      log.warn("host-side fake computer: still running {} s after quit; stopped, its directory may stay", seconds)
      // On Windows host_computer.py runs the virtual environment's interpreter as a child: stop it first.
      process.descendants().forEach { it.destroyForcibly() }
      process.destroyForcibly().waitFor()
    }
  }

  private fun follow(stream: InputStream, name: String, onLine: (String) -> Unit) {
    Thread({
      stream.bufferedReader(StandardCharsets.UTF_8).use { reader: BufferedReader ->
        try {
          reader.lineSequence().forEach(onLine)
        } catch (closed: IOException) {
          // The process ended while a line was being read.
        }
      }
      if (name.endsWith("stdout")) lines.end()
    }, name).apply { isDaemon = true }.start()
  }

  companion object {
    /** Until "ready": the server imported, its seeded clip analysed without pacing and its checksums warm. */
    const val READY_TIMEOUT_MS = 180_000L

    /** Until the extra clips are done (each takes the setup's analysis time, one after the other). */
    const val SEED_TIMEOUT_MS = 300_000L
    const val COMMAND_TIMEOUT_MS = 30_000L
    const val STOP_TIMEOUT_MS = 30_000L
    private const val SEED_POLL_MS = 250L
    private const val HTTP_CREATED = 201
    private val MEDIA = setOf("mp4", "wav")
    private val FAILED = listOf("error", "cancelled")

    /**
     * Starts [command] in the system temporary directory and waits until it is ready and holds [clips] finished clips;
     * [stopped] ends the wait at once (the harness is closing).
     */
    fun start(
      command: List<String>,
      log: Logger,
      clips: Int = 1,
      readyTimeoutMs: Long = READY_TIMEOUT_MS,
      seedTimeoutMs: Long = SEED_TIMEOUT_MS,
      stopped: () -> Boolean = { false },
    ): FakeComputerProcess {
      val builder = ProcessBuilder(command).directory(File(System.getProperty("java.io.tmpdir")))
      // Its lines are read as UTF-8 whatever the console's code page (the throwaway path may hold any character).
      builder.environment()["PYTHONUTF8"] = "1"
      builder.environment()["PYTHONIOENCODING"] = "utf-8"
      log.lifecycle("host-side fake computer: starting {}", command.getOrNull(2)?.let { File(it).name } ?: command)
      val computer = FakeComputerProcess(builder.start(), log, stopped)
      try {
        computer.awaitReady(readyTimeoutMs)
        computer.seed(clips, seedTimeoutMs)
      } catch (failed: Exception) {
        computer.close()
        throw failed
      }
      return computer
    }

    /** [text] as a JSON string literal. */
    internal fun jsonString(text: String): String = buildString {
      append('"')
      for (char in text) {
        when {
          char == '"' -> append("\\\"")
          char == '\\' -> append("\\\\")
          char < ' ' -> append("\\u%04x".format(char.code))
          else -> append(char)
        }
      }
      append('"')
    }
  }
}

/** The lines of `host_computer.py`'s announcement that the harness reads (server-contract 12; its module docstring). */
internal class Announcement {
  var emulator: String? = null
    private set
  var seed: String? = null
    private set
  var throwaway: File? = null
    private set

  fun read(line: String) {
    EMULATOR.matchEntire(line)?.let { emulator = it.groupValues[1] }
    SEED.matchEntire(line)?.let { seed = it.groupValues[1] }
    throwaway(line)?.let { throwaway = File(it) }
  }

  companion object {
    private val EMULATOR = Regex("""emulator: (10\.0\.2\.2:[0-9]{1,5})""")
    private val SEED = Regex("""seeded clip: (\S+)""")
    private val CODE = Regex("""pairing code: ([0-9]{6})\b.*""")
    private val THROWAWAY = Regex("""throwaway directory: (.*)""")
    private val JOBS = Regex("""jobs: ([0-9]{1,9})(?: \((.*)\))?""")
    private val STATUS = Regex("""([a-z]+) ([0-9]{1,9})""")
    private val PHONES = Regex("""phones: ([0-9]{1,9})""")

    /** The code of a "pairing code: …" line, or null. */
    fun code(line: String): String? = CODE.matchEntire(line)?.groupValues?.get(1)

    /** The count of a `status` answer ("jobs: 3 (done 2, error 1)"), or null. */
    fun jobs(line: String): Int? = JOBS.matchEntire(line)?.groupValues?.get(1)?.toInt()

    /** The count of `status`'s second line ("phones: 1"), or null. */
    fun phones(line: String): Int? = PHONES.matchEntire(line)?.groupValues?.get(1)?.toInt()

    /** The count of each status of a `status` answer ("done" to 2, "error" to 1), empty for none or another line. */
    fun statuses(line: String): Map<String, Int> {
      val detail = JOBS.matchEntire(line)?.groupValues?.get(2).orEmpty()
      return detail.split(", ").mapNotNull { STATUS.matchEntire(it.trim()) }
        .associate { it.groupValues[1] to it.groupValues[2].toInt() }
    }

    /** The path of the "throwaway directory: …" line, or null. */
    fun throwaway(line: String): String? = THROWAWAY.matchEntire(line)?.groupValues?.get(1)?.trim()?.ifEmpty { null }

    /** [line] as the build's log may show it: no pairing code, and the announcement's line without its path. */
    fun redact(line: String): String = when {
      CODE.matches(line) -> "pairing code: (passed to the test, not logged)"
      THROWAWAY.matches(line) -> "throwaway directory: (in the system temporary directory, deleted at exit)"
      else -> line
    }
  }
}

/**
 * What the build's log shows of the fake computer's lines: never a pairing code, and never the path of its throwaway
 * directory, which it announces first and any later line may name (a traceback; Python's `repr` doubles a Windows
 * path's backslashes). Other paths of this computer may still show, the repository's and its virtual environment's in
 * a traceback for one. A process's two followers, standard output and error, share one.
 */
internal class LogRedaction {
  @Volatile
  private var spellings: List<String> = emptyList()

  fun apply(line: String): String {
    Announcement.throwaway(line)?.let { path -> spellings = spellingsOf(path) }
    return spellings.fold(Announcement.redact(line)) { shown, path -> shown.replace(path, HIDDEN, ignoreCase = true) }
  }

  private companion object {
    const val HIDDEN = "(the throwaway directory)"

    /** The path as printed, as Python's `repr` prints it, and with forward slashes; the longest first. */
    fun spellingsOf(path: String): List<String> =
      listOf(path.replace("\\", "\\\\"), path, path.replace('\\', '/')).distinct().sortedByDescending { it.length }
  }
}
