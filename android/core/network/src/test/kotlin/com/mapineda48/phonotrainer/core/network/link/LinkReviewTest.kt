package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.network.support.TlsLibrary
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** What the security review of the link added to the tests of the phone's side (docs/phone-link.md 3.2, 4.2). */
@RunWith(Parameterized::class)
internal class LinkReviewTest(library: TlsLibrary) {
  private val real = SoftwareIdentity.create("computer")

  /** It saw the certificate of the computer, which whoever connects to it gets, and has another key. */
  private val computer = LinkComputer(SoftwareIdentity.create("impostor").posingAs(real))
  private val stack = LinkStack(library)

  init {
    computer.knownPhones += stack.phone.pin
  }

  @After
  fun close() {
    stack.close()
    computer.close()
  }

  /** The trust manager only compares the pin, so everything rests on the library checking the signature. */
  @Test
  fun theCertificateOfTheComputerWithoutItsKeyIsNoSession() = runBlocking<Unit> {
    val paired = LinkedComputer(ServerId(computer.computerId), real.pin, stack.phone)

    val attempt = stack.connector.open(DialedTransport(computer), paired)

    assertThat(attempt).isEqualTo(LinkAttempt.Failed(LinkFailure.INCOMPATIBLE))
    assertThat(computer.requests).isEmpty()
  }

  /** Otherwise the pin in what both sides prove would not be that of the connection. */
  @Test
  fun norDoesItServeToPair() = runBlocking<Unit> {
    listOf(ExpectedComputer.WithPin(real.pin), ExpectedComputer.AnyKey).forEach { expected ->
      val opening = stack.pairing.open(DialedTransport(computer), stack.phone, expected)

      assertThat(opening).isEqualTo(PairingOpening.Failed(LinkFailure.INCOMPATIBLE))
    }
    assertThat(computer.phonesSeen).isEmpty()
  }

  @Test
  fun aSessionThatIsBeingOpenedEndsWithTheOthers() = runBlocking<Unit> {
    LinkComputer().use { known ->
      val asked = CountDownLatch(1)
      val answer = CountDownLatch(1)
      known.on(LinkComputer.HELLO) {
        asked.countDown()
        answer.await(10, TimeUnit.SECONDS)
        known.json(known.hello(TransportKind.USB))
      }
      val offer = async { stack.sessions.connect(DialedTransport(known), stack.pairedWith(known)) }
      withTimeout(5_000) { while (asked.count > 0) delay(10) }

      // The person forgets the computer.
      stack.sessions.close()
      answer.countDown()

      assertThat(offer.await()).isInstanceOf(LinkOffer.Failed::class.java)
      assertThat(stack.sessions.current.value?.state?.value).isNotEqualTo(LinkState.OPEN)
    }
  }

  companion object {
    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun libraries(): List<TlsLibrary> = TlsLibrary.entries
  }
}
