package com.mapineda48.phonotrainer.qasmoke

import androidx.test.platform.app.InstrumentationRegistry
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.charset.StandardCharsets

/**
 * The host-side fake computer (server-contract 12) as these tests reach it: through the harness that the test task
 * runs on the host (build-logic `HostComputer.kt`), at the address the instrumentation argument [ARGUMENT] carries
 * (`10.0.2.2:<port>`, the emulator's alias of the host's loopback). One command per connection, one line back.
 *
 * The fake computer is the real server code with synthetic analyses and a downloader that refuses every link, on
 * throwaway directories; nothing a test does here reaches a site or the owner's computer (spec D-36).
 */
internal object HostComputer {
  /** The instrumentation argument (build-logic `HOST_COMPUTER_ARGUMENT`). */
  const val ARGUMENT = "hostComputer"

  /**
   * How long to wait for an answer, in ms (build-logic `HOST_COMPUTER_TIMEOUT_ARGUMENT`): longer than the harness's
   * longest start, so a start that failed reaches the test with its reason.
   */
  const val TIMEOUT_ARGUMENT = "hostComputerTimeoutMs"

  /** What the fake computer's downloader says to every link (`host_computer.py`, `REFUSAL`; server-contract 12). */
  const val REFUSAL = "downloads are disabled on the fake computer"

  /** A link that names no real site (the reserved `.example` domain); it only ever goes to the fake computer. */
  const val LINK = "https://video.example/qasmoke-never-fetched"

  /** Where the emulator reaches the fake computer, as a learner types it, and the job id of its seeded clip. */
  data class Computer(val address: String, val seededClip: String)

  /** The fake computer; the first call waits until it is ready on the host (it starts while the device boots). */
  fun computer(): Computer {
    val (address, seed) = ask("computer").split(' ').also { check(it.size == 2) { "unexpected answer $it" } }
    return Computer(address, seed)
  }

  /** A fresh single-use pairing code, valid five minutes; it replaces the previous one. */
  fun newPairingCode(): String = ask("pair").also { code ->
    check(code.length == CODE_DIGITS && code.all(Char::isDigit)) { "the harness gave no pairing code" }
  }

  /** How many jobs the fake computer holds now, of every status; a test reads it to see its deletion reach it. */
  fun jobs(): Int = ask("jobs").toInt()

  /**
   * How many paired phones the fake computer has that are not revoked; a test reads it to see its unpair reach the
   * computer (`DELETE /api/phone/devices/self` revokes the phone), which the phone's own screens cannot show: the phone
   * forgets the computer whether or not that call succeeds (spec F-22).
   */
  fun phones(): Int = ask("phones").toInt()

  private fun ask(command: String): String {
    val arguments = InstrumentationRegistry.getArguments()
    val harness = checkNotNull(arguments.getString(ARGUMENT)) {
      "No \"$ARGUMENT\" instrumentation argument: run these tests with ./gradlew :qasmoke:pixel9Api36QaAndroidTest, " +
        "whose task starts the host-side fake computer"
    }
    val answerMs = checkNotNull(arguments.getString(TIMEOUT_ARGUMENT)?.toIntOrNull()) {
      "No \"$TIMEOUT_ARGUMENT\" instrumentation argument beside \"$ARGUMENT\""
    }
    val host = harness.substringBeforeLast(':')
    val port = harness.substringAfterLast(':').toInt()
    Socket().use { socket ->
      socket.connect(InetSocketAddress(host, port), CONNECT_TIMEOUT_MS)
      socket.soTimeout = answerMs
      socket.getOutputStream().apply {
        write("$command\n".toByteArray(StandardCharsets.UTF_8))
        flush()
      }
      val line = socket.getInputStream().bufferedReader(StandardCharsets.UTF_8).readLine()
        ?: error("the harness at $harness closed without answering \"$command\"")
      check(line.startsWith("ok ")) { "the harness answered \"$command\" with: $line" }
      return line.removePrefix("ok ")
    }
  }

  private const val CODE_DIGITS = 6
  private const val CONNECT_TIMEOUT_MS = 10_000
}
