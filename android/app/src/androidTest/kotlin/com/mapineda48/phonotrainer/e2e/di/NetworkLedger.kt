package com.mapineda48.phonotrainer.e2e.di

import android.os.Bundle
import androidx.test.platform.app.InstrumentationRegistry
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Proxy
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.atomic.AtomicBoolean
import javax.inject.Inject
import javax.inject.Singleton
import okhttp3.Call
import okhttp3.EventListener
import okhttp3.Request

/**
 * The OkHttp `EventListener` of spec X-AC1's first half (work-plan WP-19; architecture 21.5): [TestNetworkModule] gives
 * it to the computer client, which adds it to every call after the cleartext guard's own listener
 * (`ComputerCallObserver`), so it hears each connection the guard allowed and each request sent on one; OkHttp runs the
 * job channel's WebSocket upgrade with no listener, and the client reports that connection and request to it too. One
 * ledger per test (the `@Singleton` of the test's component).
 *
 * In every end-to-end test it also refuses, as the guard would, a connection to anything it does not [admit]: the
 * loopback address the test's computers listen on, and the one address of a computer outside the emulator that the run
 * names with the instrumentation argument [HOST_COMPUTER] (the host-side fake computer of server-contract 12, reached
 * at 10.0.2.2, for an end-to-end run against it; `:qasmoke` runs the smoke without this ledger) or that a test admits
 * itself. So no test reaches past the computers it was given (the developer's network behind the emulator, spec D-36),
 * whatever it pairs with. The cross-area flows end with [assertOnlyContacted].
 *
 * The client gives its calls to this ledger only through `:core:network`'s optional `@ComputerCallObserver` binding
 * (work-plan WP-19's change request CR-NET-XAC1 to WP-05b). Without it the ledger hears nothing, and
 * [assertOnlyContacted] fails, saying so: X-AC1 is never assumed to hold.
 */
@Singleton
class NetworkLedger internal constructor(arguments: Bundle) : EventListener(), EventListener.Factory {
  @Inject constructor() : this(InstrumentationRegistry.getArguments())

  private val connected = CopyOnWriteArrayList<HostPort>()
  private val sent = CopyOnWriteArrayList<Sent>()
  private val refusedHere = CopyOnWriteArrayList<HostPort>()
  private val admitted = CopyOnWriteArraySet<HostPort>(listOfNotNull(hostComputer(arguments)))
  private val asked = AtomicBoolean(false)

  /** A request whose headers went out to [address]; [signed] when it carried an `Authorization` (PT1) header. */
  data class Sent(val address: HostPort, val method: String, val target: String, val signed: Boolean) {
    val path: String get() = target.substringBefore('?')

    override fun toString(): String = "$method ${address.host}:${address.port}$target${if (signed) " (signed)" else ""}"
  }

  /** Every connection the client started, in order. */
  val connections: List<HostPort> get() = connected.toList()

  /** Every request the client sent, in order. */
  val requests: List<Sent> get() = sent.toList()

  /** Every connection this ledger refused (none, unless a test reached past the computers it was given). */
  val refused: List<HostPort> get() = refusedHere.toList()

  /** Whether the client has asked this ledger for a call's listener, that is, whether it hears the client at all. */
  val hearsTheClient: Boolean get() = asked.get()

  override fun create(call: Call): EventListener {
    asked.set(true)
    return this
  }

  /**
   * Lets this test connect to [address] too: a computer outside the emulator, at exactly that address and port (the
   * host-side fake computer). Loopback is always admitted.
   */
  fun admit(address: HostPort) {
    admitted += address
  }

  /** Whether this test may connect to [address]: the loopback interface its computers listen on, or one it [admit]s. */
  fun admits(address: HostPort): Boolean = address.host == LOOPBACK || address in admitted

  override fun connectStart(call: Call, inetSocketAddress: InetSocketAddress, proxy: Proxy) {
    connecting(HostPort(inetSocketAddress.address?.hostAddress ?: inetSocketAddress.hostString, inetSocketAddress.port))
  }

  /**
   * A connection to [address] is about to start: recorded, or refused with an `IOException` (which fails that call, as
   * the guard's refusals do) when this ledger [admits] no such address.
   */
  fun connecting(address: HostPort) {
    if (!admits(address)) {
      refusedHere += address
      throw IOException("An end-to-end test reached past its computers, to ${address.host}:${address.port}")
    }
    connected += address
  }

  override fun requestHeadersEnd(call: Call, request: Request) {
    val url = request.url
    val target = url.encodedPath + (url.encodedQuery?.let { "?$it" } ?: "")
    sent += Sent(HostPort(url.host, url.port), request.method, target, request.header(AUTHORIZATION) != null)
  }

  /**
   * X-AC1 for one test: the ledger hears the client; every connection and request went to [computer]'s address, except
   * unsigned `hello`s (the identity check, spec 7.4) to the addresses in [checked], which a pairing or a probe may
   * check (spec X-AC1: "or, during pairing, to the address being checked"); nothing was refused; and every request
   * [computer] received was heard here, so the check cannot pass on a ledger that heard nothing.
   */
  fun assertOnlyContacted(computer: FakeComputer, checked: Collection<HostPort> = emptyList()) {
    // The computer's record first: a request it holds was heard here before its headers were even flushed.
    val received = computer.requests.map { "${it.method} ${it.target}" }
    val heard = requests
    val home = computer.address
    expect(received.isNotEmpty()) { "The flow never reached the computer at $home, so it proves nothing" }
    expect(hearsTheClient) { NOT_HEARD }
    expect(refused.isEmpty()) { "X-AC1: connections were attempted past the test's computers: $refused" }
    val strangers = connections.filter { it != home && it !in checked }
    expect(strangers.isEmpty()) { "X-AC1: the client connected to $strangers besides the computer at $home" }
    val elsewhere = heard.filter { it.address != home && !(it.address in checked && !it.signed && it.path == HELLO) }
    expect(elsewhere.isEmpty()) { "X-AC1: requests went elsewhere than the computer at $home: $elsewhere" }
    val missing = received.toMutableList()
    heard.filter { it.address == home }.forEach { missing.remove("${it.method} ${it.target}") }
    expect(missing.isEmpty()) {
      "The ledger did not hear ${missing.size} of the ${received.size} requests the computer received ($missing): is " +
        "it the client's ComputerCallObserver for every call (CR-NET-XAC1)?"
    }
  }

  private inline fun expect(holds: Boolean, message: () -> String) {
    if (!holds) throw AssertionError(message())
  }

  companion object {
    /**
     * The instrumentation argument that names the one computer outside the emulator a run may reach, as `host:port`
     * (`-Pandroid.testInstrumentationRunnerArguments.hostComputer=10.0.2.2:<port>`, the host-side fake computer).
     */
    const val HOST_COMPUTER = "hostComputer"

    /** The only address an end-to-end computer listens on (the fake computer and every impersonator). */
    private val LOOPBACK = FakeComputer.HOST

    private const val AUTHORIZATION = "Authorization"
    private const val HELLO = "/api/phone/hello"
    private const val MAX_PORT = 65_535

    private const val NOT_HEARD = "X-AC1 cannot be checked: the computer client never gave a call to the " +
      "NetworkLedger. :core:network must add the @ComputerCallObserver factory's listener to every call " +
      "(NetworkSeams, work-plan WP-19's change request CR-NET-XAC1 to WP-05b)."

    /** The address [HOST_COMPUTER] names in [arguments], or null when none is given; a malformed one fails the run. */
    internal fun hostComputer(arguments: Bundle): HostPort? {
      val given = arguments.getString(HOST_COMPUTER)?.trim()?.takeIf { it.isNotEmpty() } ?: return null
      val host = given.substringBeforeLast(':', missingDelimiterValue = "")
      val port = given.substringAfterLast(':').toIntOrNull()
      require(host.isNotEmpty() && port != null && port in 1..MAX_PORT) {
        "The instrumentation argument $HOST_COMPUTER must be host:port, not \"$given\""
      }
      return HostPort(host, port)
    }
  }
}
