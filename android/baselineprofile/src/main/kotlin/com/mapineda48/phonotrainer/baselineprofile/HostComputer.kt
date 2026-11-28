package com.mapineda48.phonotrainer.baselineprofile

import androidx.test.platform.app.InstrumentationRegistry
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.charset.StandardCharsets

/**
 * The host-side fake computer (server-contract 12) as these tests reach it: through the harness that
 * `with_fake_computer.py` runs on the host, at the address the instrumentation argument [ARGUMENT] carries
 * (`10.0.2.2:<port>`, the emulator's alias of the host's loopback). One command per connection, one line back; the
 * protocol of `:qasmoke`'s harness.
 *
 * The fake computer is the real server code with synthetic analyses and a downloader that refuses every link, on
 * throwaway directories; nothing a test does here reaches a site or the owner's computer (spec D-36).
 */
internal object HostComputer {
  const val ARGUMENT = "hostComputer"

  /** Where the emulator reaches the fake computer, as a learner types it, and the job id of its seeded clip. */
  data class Computer(val address: String, val seededClip: String)

  /** The fake computer; the first call waits until the harness has started it and its clips are finished. */
  fun computer(): Computer {
    val (address, seed) = ask("computer").split(' ').also { check(it.size == 2) { "unexpected answer $it" } }
    return Computer(address, seed)
  }

  /** A fresh single-use pairing code, valid five minutes; it replaces the previous one. */
  fun newPairingCode(): String = ask("pair").also { code ->
    check(code.length == CODE_DIGITS && code.all(Char::isDigit)) { "the harness gave no pairing code" }
  }

  private fun ask(command: String): String {
    val harness = checkNotNull(InstrumentationRegistry.getArguments().getString(ARGUMENT)) {
      "No \"$ARGUMENT\" instrumentation argument: run through baselineprofile/with_fake_computer.py (README.md there)"
    }
    val host = harness.substringBeforeLast(':')
    val port = harness.substringAfterLast(':').toInt()
    Socket().use { socket ->
      socket.connect(InetSocketAddress(host, port), CONNECT_TIMEOUT_MS)
      socket.soTimeout = ANSWER_TIMEOUT_MS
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

  /**
   * The first command waits for the fake computer to start and finish its clips, which the harness gives up after
   * its START_TIMEOUT_S (510 s) and then answers why; this waits longer, so the reason reaches the test.
   */
  private const val ANSWER_TIMEOUT_MS = 600_000
}
