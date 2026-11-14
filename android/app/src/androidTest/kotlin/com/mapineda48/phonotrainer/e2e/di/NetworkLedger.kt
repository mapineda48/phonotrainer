package com.mapineda48.phonotrainer.e2e.di

import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Proxy
import java.util.concurrent.CopyOnWriteArrayList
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
 * In every end-to-end test it also refuses, as the guard would, a connection to anything but the loopback address the
 * test's computers listen on: no test can reach a real computer on the emulator's network (the host computer at
 * 10.0.2.2, or the developer's network behind it, spec D-36), whatever it pairs with. The cross-area flows end with
 * [assertOnlyContacted].
 */
@Singleton
class NetworkLedger @Inject constructor() : EventListener(), EventListener.Factory {
  private val connected = CopyOnWriteArrayList<HostPort>()
  private val sent = CopyOnWriteArrayList<Sent>()
  private val refusedHere = CopyOnWriteArrayList<HostPort>()

  /** A request whose headers went out to [address]; [signed] when it carried an `Authorization` (PT1) header. */
  data class Sent(val address: HostPort, val method: String, val target: String, val signed: Boolean) {
    val path: String get() = target.substringBefore('?')

    override fun toString(): String = "$method ${address.host}:${address.port}$target${if (signed) " (signed)" else ""}"
  }

  /** Every connection the client started, in order. */
  val connections: List<HostPort> get() = connected.toList()

  /** Every request the client sent, in order. */
  val requests: List<Sent> get() = sent.toList()

  /** Every connection this ledger refused (none, unless a test reached past the loopback computers). */
  val refused: List<HostPort> get() = refusedHere.toList()

  override fun create(call: Call): EventListener = this

  override fun connectStart(call: Call, inetSocketAddress: InetSocketAddress, proxy: Proxy) {
    connecting(HostPort(inetSocketAddress.address?.hostAddress ?: inetSocketAddress.hostString, inetSocketAddress.port))
  }

  /**
   * A connection to [address] is about to start: recorded, or refused with an `IOException` (which fails that call, as
   * the guard's refusals do) when it is not the loopback interface the test's computers listen on.
   */
  fun connecting(address: HostPort) {
    if (!admits(address)) {
      refusedHere += address
      throw IOException("An end-to-end test reached past its loopback computers, to ${address.host}:${address.port}")
    }
    connected += address
  }

  override fun requestHeadersEnd(call: Call, request: Request) {
    val url = request.url
    val target = url.encodedPath + (url.encodedQuery?.let { "?$it" } ?: "")
    sent += Sent(HostPort(url.host, url.port), request.method, target, request.header(AUTHORIZATION) != null)
  }

  /**
   * X-AC1 for one test: every connection and request went to [computer]'s address, except unsigned `hello`s (the
   * identity check, spec 7.4) to the addresses in [checked], which a pairing or a probe may check (spec X-AC1: "or,
   * during pairing, to the address being checked"); nothing was refused; and every request [computer] received was
   * heard here, so the check cannot pass on a ledger that heard nothing.
   */
  fun assertOnlyContacted(computer: FakeComputer, checked: Collection<HostPort> = emptyList()) {
    // The computer's record first: a request it holds was heard here before its headers were even flushed.
    val received = computer.requests.map { "${it.method} ${it.target}" }
    val heard = requests
    val home = computer.address
    expect(refused.isEmpty()) { "X-AC1: connections were attempted past the loopback computers: $refused" }
    val strangers = connections.filter { it != home && it !in checked }
    expect(strangers.isEmpty()) { "X-AC1: the client connected to $strangers besides the computer at $home" }
    val elsewhere = heard.filter { it.address != home && !(it.address in checked && !it.signed && it.path == HELLO) }
    expect(elsewhere.isEmpty()) { "X-AC1: requests went elsewhere than the computer at $home: $elsewhere" }
    expect(received.isNotEmpty()) { "The flow never reached the computer at $home, so it proves nothing" }
    val missing = received.toMutableList()
    heard.filter { it.address == home }.forEach { missing.remove("${it.method} ${it.target}") }
    expect(missing.isEmpty()) {
      "The ledger did not hear ${missing.size} of the ${received.size} requests the computer received ($missing): is " +
        "it the client's ComputerCallObserver (the :core:network seam of work-plan WP-19's X-AC1 check)?"
    }
  }

  private inline fun expect(holds: Boolean, message: () -> String) {
    if (!holds) throw AssertionError(message())
  }

  companion object {
    /** The only address an end-to-end computer listens on (the fake computer and every impersonator). */
    private val LOOPBACK = FakeComputer.HOST

    private const val AUTHORIZATION = "Authorization"
    private const val HELLO = "/api/phone/hello"

    /** Whether a test may connect to [address]: the loopback interface its computers listen on, and nothing else. */
    fun admits(address: HostPort): Boolean = address.host == LOOPBACK
  }
}
