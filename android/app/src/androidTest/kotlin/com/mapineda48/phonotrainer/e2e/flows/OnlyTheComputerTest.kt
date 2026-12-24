package com.mapineda48.phonotrainer.e2e.flows

import android.os.Bundle
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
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
 * past the test's computers (the emulator's host, at 10.0.2.2) is refused before it starts, unless the run names that
 * one computer (the host-side fake computer's smoke, architecture 21.6). Each test first proves the ledger hears the
 * client: without `:core:network`'s seam (CR-NET-XAC1) they fail, never pass on a ledger that heard nothing.
 */
@HiltAndroidTest
class OnlyTheComputerTest : FlowTest() {
  @Inject lateinit var peers: AllowedPeers

  @Inject lateinit var client: ComputerClient

  @Test
  fun theLedgerHearsTheWholePairingAndTheCheckPasses() {
    hilt.inject()
    runBlocking { seeder.pair() }

    assertWithMessage("the client gives its calls to the ledger (CR-NET-XAC1)").that(ledger.hearsTheClient).isTrue()
    assertThat(ledger.connections.distinct()).containsExactly(computer.address)
    assertThat(ledger.requests.map { it.path }).containsAtLeast(HELLO, PAIR, HEALTH)
    assertThat(ledger.requests.filter { it.path == PAIR }.map { it.signed }).containsExactly(false)
    assertThat(ledger.requests.filter { it.path == HEALTH }.map { it.signed }.distinct()).containsExactly(true)
    assertOnlyTheComputerWasContacted()
  }

  @Test
  fun theCheckCannotPassOnARequestTheLedgerDidNotHearNorForAComputerNeverReached() {
    hilt.inject()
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
  fun aConnectionPastTheTestsComputersIsRefusedBeforeItStarts() {
    hilt.inject()
    // The ledger must stand in front of the client first: otherwise the client would really try the host's discard
    // port.
    val home = computer.address
    assertThat(runBlocking { peers.withCandidate(home) { client.hello(home) } }).isInstanceOf(ApiResult.Ok::class.java)
    assertWithMessage("the client gives its calls to the ledger (CR-NET-XAC1)").that(ledger.connections)
      .containsExactly(computer.address)
    // The emulator's alias of the computer it runs on is a private address, which the release policy (and so the
    // guard) lets the client check as a candidate; the ledger refuses it before the socket connects.
    val host = HostPort(HOST_ALIAS, DISCARD_PORT)

    val answer = runBlocking { peers.withCandidate(host) { client.hello(host) } }

    assertThat(answer).isInstanceOf(ApiResult.Failed::class.java)
    assertThat(ledger.refused).containsExactly(host)
    assertThat(ledger.connections).containsExactly(computer.address)
    assertThat(ledger.requests.map { it.address }).containsExactly(computer.address)
    assertThat(ledger.admits(computer.address)).isTrue()
    assertThrows(IOException::class.java) { ledger.connecting(host) }
    assertThrows(AssertionError::class.java) { assertOnlyTheComputerWasContacted() }
  }

  @Test
  fun aRunMayAdmitTheOneHostSideComputerAtItsAddressAndNothingBesides() {
    hilt.inject()
    val hostComputer = HostPort(HOST_ALIAS, HOST_COMPUTER_PORT)
    // Named by the run (the smoke of server-contract 12 passes the host-side fake computer's address).
    val named = Bundle().apply { putString(NetworkLedger.HOST_COMPUTER, "$HOST_ALIAS:$HOST_COMPUTER_PORT") }
    assertThat(NetworkLedger.hostComputer(named)).isEqualTo(hostComputer)
    assertThat(NetworkLedger.hostComputer(Bundle())).isNull()
    val malformed = Bundle().apply { putString(NetworkLedger.HOST_COMPUTER, HOST_ALIAS) }
    assertThrows(IllegalArgumentException::class.java) { NetworkLedger.hostComputer(malformed) }

    // Or admitted by the test itself: exactly that address and port, never the rest of the host.
    assertThat(ledger.admits(hostComputer)).isFalse()
    ledger.admit(hostComputer)
    assertThat(ledger.admits(hostComputer)).isTrue()
    ledger.connecting(hostComputer)
    assertThat(ledger.connections).containsExactly(hostComputer)
    assertThat(ledger.admits(HostPort(HOST_ALIAS, DISCARD_PORT))).isFalse()
    assertThrows(IOException::class.java) { ledger.connecting(HostPort(HOST_ALIAS, DISCARD_PORT)) }
    assertThat(ledger.admits(computer.address)).isTrue()
  }

  private companion object {
    /** The emulator's alias of the computer it runs on. */
    const val HOST_ALIAS = "10.0.2.2"

    /**
     * The discard port: should the ledger ever let the connection through, it would reach no PhonoTrainer on the
     * computer the emulator runs on (spec D-36).
     */
    const val DISCARD_PORT = 9

    /** A port the host-side fake computer could listen on (it picks a free one and prints it). */
    const val HOST_COMPUTER_PORT = 8_765
    const val HELLO = "/api/phone/hello"
    const val PAIR = "/api/phone/pair"
    const val HEALTH = "/api/phone/health"
    const val LEGACY_HEALTH = "/api/health"
  }
}
