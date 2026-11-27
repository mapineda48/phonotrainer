package com.mapineda48.phonotrainer.e2e.flows

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.network.api.AllowedPeers
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ComputerClient
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.e2e.di.NetworkLedger
import dagger.hilt.android.testing.HiltAndroidTest
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertThrows
import org.junit.Test

/**
 * The check of spec X-AC1's first half itself (work-plan WP-19): the computer client gives every call to the test's
 * [NetworkLedger] (its OkHttp listener, after the cleartext guard's), so the ledger hears the whole pairing (the
 * unsigned `hello` and `pair`, then signed calls); the flows' [assertOnlyTheComputerWasContacted] cannot pass on a
 * request the ledger did not hear, nor for a computer the test never reached; and in every end-to-end test a connection
 * past the loopback computers (the emulator's host, at 10.0.2.2) is refused before it starts. While `:core:network` does
 * not give the client's calls to the ledger ([NetworkLedger.installed]), each test stops at once and the log says why
 * ([NetworkLedger.canCheck]).
 */
@HiltAndroidTest
class OnlyTheComputerTest : FlowTest() {
  @Inject lateinit var peers: AllowedPeers

  @Inject lateinit var client: ComputerClient

  @Test
  fun theLedgerHearsTheWholePairingAndTheCheckPasses() {
    hilt.inject()
    if (!ledger.canCheck()) return
    runBlocking { seeder.pair() }

    assertThat(ledger.connections.distinct()).containsExactly(computer.address)
    assertThat(ledger.requests.map { it.path }).containsAtLeast(HELLO, PAIR, HEALTH)
    assertThat(ledger.requests.filter { it.path == PAIR }.map { it.signed }).containsExactly(false)
    assertThat(ledger.requests.filter { it.path == HEALTH }.map { it.signed }.distinct()).containsExactly(true)
    assertOnlyTheComputerWasContacted()
  }

  @Test
  fun theCheckCannotPassOnARequestTheLedgerDidNotHearNorForAComputerNeverReached() {
    hilt.inject()
    if (!ledger.canCheck()) return
    runBlocking { seeder.pair() }
    assertOnlyTheComputerWasContacted()

    // A request the computer receives from outside the app's client is one the ledger never heard.
    val outside = URL(computer.url(LEGACY_HEALTH).toString()).openConnection() as HttpURLConnection
    try {
      assertThat(outside.responseCode).isGreaterThan(0)
    } finally {
      outside.disconnect()
    }
    assertThrows(AssertionError::class.java) { assertOnlyTheComputerWasContacted() }

    // And a computer the test never reached proves nothing (the requests went to another address besides).
    FakeComputer().start().use { other -> assertThrows(AssertionError::class.java) { ledger.assertOnlyContacted(other) } }
  }

  @Test
  fun aConnectionPastTheLoopbackComputersIsRefusedBeforeItStarts() {
    hilt.inject()
    // Without the ledger the client would really try the host's discard port, so the test does not run at all.
    if (!ledger.canCheck()) return
    // The emulator's alias of the computer it runs on is a private address, which the release policy (and so the
    // guard) lets the client check as a candidate; the ledger refuses it before the socket connects.
    val host = HostPort(HOST_ALIAS, DISCARD_PORT)

    val answer = runBlocking { peers.withCandidate(host) { client.hello(host) } }

    assertThat(answer).isInstanceOf(ApiResult.Failed::class.java)
    assertThat(ledger.refused).containsExactly(host)
    assertThat(ledger.connections).isEmpty()
    assertThat(ledger.requests).isEmpty()
    assertThat(NetworkLedger.admits(computer.address)).isTrue()
    assertThrows(IOException::class.java) { ledger.connecting(host) }
  }

  private companion object {
    /** The emulator's alias of the computer it runs on. */
    const val HOST_ALIAS = "10.0.2.2"

    /**
     * The discard port: should the ledger ever let the connection through, it would reach no PhonoTrainer on the
     * computer the emulator runs on (spec D-36).
     */
    const val DISCARD_PORT = 9
    const val HELLO = "/api/phone/hello"
    const val PAIR = "/api/phone/pair"
    const val HEALTH = "/api/phone/health"
    const val LEGACY_HEALTH = "/api/health"
  }
}
