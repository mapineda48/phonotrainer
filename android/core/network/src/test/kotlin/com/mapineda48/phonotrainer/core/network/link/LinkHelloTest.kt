package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.network.support.awaitState
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import java.time.Duration
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import org.junit.After
import org.junit.Test

/** The first exchange of a session (docs/phone-link.md 3.3), and the rules of 3.5 over real connections. */
internal class LinkHelloTest {
  private val computer = LinkComputer()
  private val stack = LinkStack(timings = LinkTimings(hello = Duration.ofSeconds(2), check = Duration.ofMillis(300)))

  @After
  fun close() {
    stack.close()
    computer.close()
  }

  @Test
  fun anotherLibraryThanThePairedOneIsNoSession() = runBlocking<Unit> {
    val paired = stack.pairedWith(computer)
    computer.computerId = "another"

    assertThat(stack.connector.open(DialedTransport(computer), paired))
      .isEqualTo(LinkAttempt.Failed(LinkFailure.WRONG_COMPUTER))
  }

  @Test
  fun aRemovedPhoneIsToldSo() = refusedWith(
    computer.json("""{"detail": "This phone was removed.", "code": "device_revoked"}""", 403), LinkFailure.REVOKED,
  )

  @Test
  fun anotherErrorIsARefusal() =
    refusedWith(computer.json("""{"detail": "Busy.", "code": "busy"}""", 503), LinkFailure.REFUSED)

  @Test
  fun anotherProtocolIsNotThisLink() =
    refusedWith(computer.json("""{"protocol": 3, "something": "else"}"""), LinkFailure.INCOMPATIBLE)

  @Test
  fun anAnswerWithoutItsFieldsIsMalformed() = refusedWith(computer.json("""{"protocol": 2}"""), LinkFailure.MALFORMED)

  @Test
  fun anAnswerThatIsNotJsonIsMalformed() = refusedWith(computer.json("<html>"), LinkFailure.MALFORMED)

  @Test
  fun aHelloWithoutAnAnswerIsGivenUp() = refusedWith(
    MockResponse.Builder().headersDelay(4, TimeUnit.SECONDS).build(), LinkFailure.TIMED_OUT,
  )

  @Test
  fun aTransportOfANewerComputerIsLeftOut() = runBlocking<Unit> {
    computer.on(LinkComputer.HELLO) {
      computer.json(computer.hello(TransportKind.USB).replace("\"usb\"", "\"bluetooth\""))
    }

    assertThat(stack.connect(computer, DialedTransport(computer)).hello.transport).isNull()
  }

  @Test
  fun theCableTakesOverFromTheWiFiAndEachHasItsStream() = runBlocking<Unit> {
    val wifi = DialedTransport(computer, TransportKind.WIFI)
    val usb = DialedTransport(computer, TransportKind.USB)
    val first = stack.connect(computer, wifi)

    val second = stack.connect(computer, usb)

    assertThat(stack.sessions.current.value).isSameInstanceAs(second)
    first.awaitState(LinkState.CLOSED)
    assertThat(second.state.value).isEqualTo(LinkState.OPEN)
    assertThat(listOf(wifi.asked, usb.asked)).containsExactly(1, 1)
    assertThat(wifi.streams.single().isClosed).isTrue()
  }

  @Test
  fun theWiFiIsNotNeededWhileTheCableAnswers() = runBlocking<Unit> {
    val usb = stack.connect(computer, DialedTransport(computer, TransportKind.USB))
    val wifi = DialedTransport(computer, TransportKind.WIFI)

    val offer = stack.sessions.connect(wifi, stack.pairedWith(computer))

    assertThat(offer).isEqualTo(LinkOffer.Unneeded)
    assertThat(wifi.streams.single().isClosed).isTrue()
    assertThat(stack.sessions.current.value).isSameInstanceAs(usb)
    // It was asked whether it still answers, on its own connection.
    assertThat(computer.requests.map { it.connectionIndex }).containsExactly(0, 1, 0).inOrder()
  }

  @Test
  fun theWiFiTakesOverFromACableThatWasPulled() = runBlocking<Unit> {
    val cable = DialedTransport(computer, TransportKind.USB)
    val usb = stack.connect(computer, cable)
    cable.streams.single().goSilent()

    val wifi = stack.connect(computer, DialedTransport(computer, TransportKind.WIFI))

    assertThat(stack.sessions.current.value).isSameInstanceAs(wifi)
    assertThat(usb.state.value).isEqualTo(LinkState.CLOSED)
  }

  @Test
  fun closingTheSessionsEndsTheCurrentOne() = runBlocking<Unit> {
    val transport = DialedTransport(computer)
    val session = stack.connect(computer, transport)

    stack.sessions.close()

    session.awaitState(LinkState.CLOSED)
    withTimeout(5_000) { while (stack.sessions.current.value != null) delay(10) }
    assertThat(transport.streams.single().isClosed).isTrue()
  }

  private fun refusedWith(answer: MockResponse, reason: LinkFailure) = runBlocking<Unit> {
    computer.on(LinkComputer.HELLO) { answer }
    val transport = DialedTransport(computer)

    val offer = stack.sessions.connect(transport, stack.pairedWith(computer))

    assertThat(offer).isEqualTo(LinkOffer.Failed(reason))
    assertThat(transport.streams.single().isClosed).isTrue()
    assertThat(stack.sessions.current.value).isNull()
  }
}
