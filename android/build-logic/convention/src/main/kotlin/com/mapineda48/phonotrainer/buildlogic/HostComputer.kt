package com.mapineda48.phonotrainer.buildlogic

import com.android.build.api.variant.TestAndroidComponentsExtension
import java.io.BufferedReader
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.Writer
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.charset.StandardCharsets
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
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
 * The host-side fake computer for `:qasmoke` (server-contract 12, architecture 21.6), applied through the convention
 * plugin `phonotrainer.android.test.hostcomputer`: one command, `./gradlew :qasmoke:pixel9Api36QaAndroidTest`, runs the
 * black-box smoke against the real server code.
 *
 * The test task gets one instrumentation argument, [HOST_COMPUTER_ARGUMENT] = `10.0.2.2:<port>`: the address at which
 * the emulator reaches a small line-based harness that the build runs on this computer's loopback. Its value is
 * computed when the test task reads its inputs, at execution time, so every run gets a free port. A test asks the
 * harness, through that socket:
 * - `computer`: the fake computer's address as the emulator types it and the id of its seeded clip
 *   (`ok 10.0.2.2:41234 <job id>`); the first command starts `scripts/device-qa/host_computer.py` and waits until it
 *   says "ready" (its synthetic analyses take [ANALYSIS_SECONDS] s, so a test sees an upload being analyzed);
 * - `pair`: a fresh pairing code (`ok <six digits>`), which the harness gets by sending `pair` to the fake computer's
 *   standard input. A code lives five minutes and is single use, so each test asks for its own right before typing
 *   it; the code goes only through the two pipes and the socket, never to a file or to the build's log;
 * - `jobs`: how many jobs the fake computer holds (`ok <count>`, from the first line `status` answers), so a test sees
 *   a deletion reach the computer;
 * - `phones`: how many paired phones it has that are not revoked (`ok <count>`, from the second line), so a test sees
 *   "Forget this computer…" reach the computer: the phone forgets it either way (spec F-22).
 *
 * The fake computer and the harness stop when the build ends (the service is closed), and the fake computer deletes
 * its throwaway directory. It is started with `python` on Windows and `python3` elsewhere, or with
 * `-Pphonotrainer.python=<interpreter>`; `host_computer.py` then finds the repository's virtual environment itself
 * (`PHONOTRAINER_PYTHON`, then `.venv` in this checkout or in the main checkout of its worktrees).
 */
internal fun Project.useHostComputer() {
  val script = rootDir.resolve(HOST_COMPUTER_SCRIPT)
  val service = gradle.sharedServices.registerIfAbsent("phonotrainerHostComputer", HostComputerService::class) {
    parameters.launcher.set(providers.gradleProperty("phonotrainer.python").orElse(defaultPythonLauncher()))
    parameters.script.set(script.absolutePath)
  }
  extensions.configure<TestAndroidComponentsExtension> {
    onVariants { variant ->
      variant.instrumentationRunnerArguments.put(HOST_COMPUTER_ARGUMENT, service.map(HarnessAddress()))
    }
  }
  tasks.named { it.endsWith("AndroidTest") }.configureEach { usesService(service) }
}

/** The instrumentation argument that carries the harness's address (`10.0.2.2:<port>`) to `:qasmoke`'s tests. */
const val HOST_COMPUTER_ARGUMENT = "hostComputer"

/** WP-06's host-side fake computer, relative to `android/`. */
internal const val HOST_COMPUTER_SCRIPT = "scripts/device-qa/host_computer.py"

/** The emulator's alias of this computer's loopback (server-contract 12). */
internal const val EMULATOR_HOST = "10.0.2.2"

/**
 * How long each synthetic analysis takes (the seeded clip is made without pacing): long enough for a test to open the
 * request of an upload and cancel it while the computer still analyzes it, short enough for a smoke. A cancel lands
 * within one of the analysis's nine steps (about 3 s).
 */
internal const val ANALYSIS_SECONDS = 30

/** The fake computer on a free port, with no bytecode written; it prints the emulator's address of that port. */
internal fun hostComputerCommand(launcher: String, script: String): List<String> =
  listOf(launcher, "-B", script, "--port", "0", "--analysis-seconds", ANALYSIS_SECONDS.toString())

/** Windows has no `python3` (its name there is the Store's installer stub); Linux and macOS may have no `python`. */
internal fun defaultPythonLauncher(os: String = System.getProperty("os.name").orEmpty()): String =
  if (os.startsWith("Windows", ignoreCase = true)) "python" else "python3"

/** Reads the harness's address from the service when the test task resolves its instrumentation arguments. */
internal class HarnessAddress : Transformer<String, HostComputerService> {
  override fun transform(service: HostComputerService): String = service.harnessAddress()
}

/**
 * The build service behind [useHostComputer]: the harness's socket, bound on first use, and the fake computer,
 * started on the first test command. Closed by Gradle when the build ends, whatever its outcome.
 */
abstract class HostComputerService : BuildService<HostComputerService.Params>, AutoCloseable {
  interface Params : BuildServiceParameters {
    /** The interpreter that runs `host_computer.py` (which finds the repository's virtual environment itself). */
    val launcher: Property<String>

    /** The absolute path of `host_computer.py`. */
    val script: Property<String>
  }

  private val log: Logger = Logging.getLogger(HostComputerService::class.java)
  private var harness: HostComputerHarness? = null

  /** `10.0.2.2:<port>` of the harness, which listens on this computer's loopback from now until the build ends. */
  @Synchronized
  fun harnessAddress(): String {
    val running = harness ?: HostComputerHarness(log) {
      FakeComputerProcess.start(hostComputerCommand(parameters.launcher.get(), parameters.script.get()), log)
    }.also {
      harness = it
      log.lifecycle("host-side fake computer harness: {} from the emulator", "$EMULATOR_HOST:${it.port}")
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
 * `error <reason>`. The fake computer is started by [start] on the first command that needs it, and closed with the
 * harness.
 */
internal class HostComputerHarness(
  private val log: Logger,
  private val start: () -> FakeComputer,
) : AutoCloseable {
  private val server = ServerSocket(0, BACKLOG, InetAddress.getLoopbackAddress())
  private var computer: FakeComputer? = null
  private var failure: String? = null

  val port: Int = server.localPort

  init {
    Thread(::serve, "host-computer-harness").apply { isDaemon = true }.start()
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
      start().also { computer = it }
    } catch (failed: Exception) {
      failure = "the host-side fake computer did not start: ${failed.message}"
      throw IllegalStateException(failure, failed)
    }
  }

  @Synchronized
  override fun close() {
    try {
      server.close()
    } finally {
      computer?.close()
      computer = null
    }
  }

  private companion object {
    const val BACKLOG = 8
    const val READ_TIMEOUT_MS = 30_000
  }
}

/**
 * `host_computer.py` as a child process: its standard output followed line by line (server-contract 12's announcement:
 * "emulator: 10.0.2.2:<port>", "seeded clip: <id>", "pairing code: <code> …", "ready"), its commands written to its
 * standard input. Every line goes to the build's log as [LogRedaction] shows it: no pairing code, no throwaway path.
 */
internal class FakeComputerProcess private constructor(
  private val process: Process,
  private val log: Logger,
) : FakeComputer {
  private val lines = LinkedBlockingQueue<Line>()
  private val input: Writer = process.outputStream.writer(StandardCharsets.UTF_8)
  private val redaction = LogRedaction()

  override lateinit var emulatorAddress: String
    private set
  override lateinit var seededClip: String
    private set

  init {
    follow(process.inputStream, "host-computer-stdout") { line ->
      lines.put(Line.Text(line))
      log.lifecycle("host-side fake computer: {}", redaction.apply(line))
    }
    follow(process.errorStream, "host-computer-stderr") { line ->
      log.warn("host-side fake computer: {}", redaction.apply(line))
    }
  }

  private fun awaitReady(timeoutMs: Long) {
    val announcement = Announcement()
    await(timeoutMs, "ready") { line ->
      announcement.read(line)
      line == "ready"
    }
    emulatorAddress = checkNotNull(announcement.emulator) { "no \"emulator:\" line before \"ready\"" }
    seededClip = checkNotNull(announcement.seed) { "no \"seeded clip:\" line before \"ready\"" }
  }

  @Synchronized
  override fun newPairingCode(): String {
    send("pair")
    var code: String? = null
    await(COMMAND_TIMEOUT_MS, "a pairing code") { line -> Announcement.code(line)?.also { code = it } != null }
    return checkNotNull(code)
  }

  override fun jobCount(): Int = status().first

  override fun phoneCount(): Int = status().second

  /**
   * `status` on its standard input; it answers two lines, "jobs: <count> (<count by status>)" and "phones: <count>".
   * Both are read, so neither is left for the next command to take as its answer.
   */
  @Synchronized
  private fun status(): Pair<Int, Int> {
    send("status")
    var jobs: Int? = null
    await(COMMAND_TIMEOUT_MS, "a job count") { line -> Announcement.jobs(line)?.also { jobs = it } != null }
    var phones: Int? = null
    await(COMMAND_TIMEOUT_MS, "a phone count") { line -> Announcement.phones(line)?.also { phones = it } != null }
    return checkNotNull(jobs) to checkNotNull(phones)
  }

  private fun send(command: String) {
    input.write(command + "\n")
    input.flush()
  }

  /** Reads lines until [done] says so; fails when the process ends first or [timeoutMs] passes. */
  private fun await(timeoutMs: Long, what: String, done: (String) -> Boolean) {
    val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMs)
    while (true) {
      val left = deadline - System.nanoTime()
      check(left > 0) { "no $what from host_computer.py within ${timeoutMs / 1000} s" }
      when (val line = lines.poll(left, TimeUnit.NANOSECONDS)) {
        null -> continue
        Line.End -> error("host_computer.py exited (status ${process.waitFor()}) before $what")
        is Line.Text -> if (done(line.text)) return
      }
    }
  }

  /** `quit` on its standard input; it deletes its throwaway directory and exits. Forced only when it does not. */
  override fun close() {
    if (process.isAlive) {
      try {
        send("quit")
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
      if (name.endsWith("stdout")) lines.put(Line.End)
    }, name).apply { isDaemon = true }.start()
  }

  private sealed interface Line {
    data class Text(val text: String) : Line
    data object End : Line
  }

  companion object {
    const val READY_TIMEOUT_MS = 180_000L
    const val COMMAND_TIMEOUT_MS = 30_000L
    const val STOP_TIMEOUT_MS = 30_000L

    /** Starts [command] in the system temporary directory and waits until it is ready. */
    fun start(command: List<String>, log: Logger, readyTimeoutMs: Long = READY_TIMEOUT_MS): FakeComputerProcess {
      val builder = ProcessBuilder(command).directory(File(System.getProperty("java.io.tmpdir")))
      // Its lines are read as UTF-8 whatever the console's code page (the throwaway path may hold any character).
      builder.environment()["PYTHONUTF8"] = "1"
      builder.environment()["PYTHONIOENCODING"] = "utf-8"
      log.lifecycle("host-side fake computer: starting {}", command.getOrNull(2)?.let { File(it).name } ?: command)
      val computer = FakeComputerProcess(builder.start(), log)
      try {
        computer.awaitReady(readyTimeoutMs)
      } catch (failed: Exception) {
        computer.close()
        throw failed
      }
      return computer
    }
  }
}

/** The lines of `host_computer.py`'s announcement that the harness reads (server-contract 12; its module docstring). */
internal class Announcement {
  var emulator: String? = null
    private set
  var seed: String? = null
    private set

  fun read(line: String) {
    EMULATOR.matchEntire(line)?.let { emulator = it.groupValues[1] }
    SEED.matchEntire(line)?.let { seed = it.groupValues[1] }
  }

  companion object {
    private val EMULATOR = Regex("""emulator: (10\.0\.2\.2:[0-9]{1,5})""")
    private val SEED = Regex("""seeded clip: (\S+)""")
    private val CODE = Regex("""pairing code: ([0-9]{6})\b.*""")
    private val THROWAWAY = Regex("""throwaway directory: (.*)""")
    private val JOBS = Regex("""jobs: ([0-9]{1,9})(?: .*)?""")
    private val PHONES = Regex("""phones: ([0-9]{1,9})""")

    /** The code of a "pairing code: …" line, or null. */
    fun code(line: String): String? = CODE.matchEntire(line)?.groupValues?.get(1)

    /** The count of a `status` answer ("jobs: 3 (done 2, error 1)"), or null. */
    fun jobs(line: String): Int? = JOBS.matchEntire(line)?.groupValues?.get(1)?.toInt()

    /** The count of `status`'s second line ("phones: 1"), or null. */
    fun phones(line: String): Int? = PHONES.matchEntire(line)?.groupValues?.get(1)?.toInt()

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
