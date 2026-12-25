package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.http.Failures
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.network.support.TlsLibrary
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.io.IOException
import java.security.cert.X509Certificate
import java.time.Duration
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * Who gets a session and who does not (docs/phone-link.md 3.1, 3.2), as the phone sees it: over TLS 1.3 and `h2` alone,
 * with both keys recognized by their pins. The computer dials.
 */
@RunWith(Parameterized::class)
internal class LinkHandshakeTest(private val library: TlsLibrary) {
  private val stack = LinkStack(library)
  private var computer = LinkComputer()

  @After
  fun close() {
    stack.close()
    computer.close()
  }

  @Test
  fun thePairedComputerAndThePairedPhoneGetASession() = runBlocking<Unit> {
    val transport = DialedTransport(computer, TransportKind.WIFI)

    val session = stack.connect(computer, transport)

    assertThat(session.transport).isEqualTo(TransportKind.WIFI)
    assertThat(session.hello.name).isEqualTo("Study")
    assertThat(session.hello.apiVersion).isEqualTo(8)
    assertThat(session.hello.transport).isEqualTo(TransportKind.WIFI)
    assertThat(session.hello.capabilities.renditions).isTrue()
    assertThat(computer.phonesSeen).containsExactly(stack.phone.pin)
    val hello = computer.requests.single()
    assertThat(hello.version).isEqualTo("HTTP/2")
    assertThat(hello.handshake?.tlsVersion?.javaName).isEqualTo("TLSv1.3")
    assertThat(hello.handshakeServerNames).containsExactly("computer.invalid")
    assertThat(transport.asked).isEqualTo(1)
  }

  @Test
  fun aPhoneTheComputerDoesNotKnowIsHungUpOn() = runBlocking<Unit> {
    stack.pairedWith(computer)
    computer.knownPhones.clear()

    assertThat(open()).isEqualTo(LinkFailure.HUNG_UP)

    assertThat(computer.phonesSeen).containsExactly(stack.phone.pin)
    assertThat(computer.requests).isEmpty()
  }

  /**
   * The phone always shows its key, so this one is another program, or a phone that lost it. TLS 1.3 lets it finish its
   * side of the handshake before the computer refuses it: it learns so at the first answer, like an unknown phone.
   */
  @Test
  fun aPhoneWithoutAKeyIsHungUpOn() = runBlocking<Unit> {
    val raw = StreamSocket(DialedTransport(computer).stream(), Duration.ofSeconds(5))
    val context = library.provider?.let { SSLContext.getInstance(LinkParameters.TLS, it) }
      ?: SSLContext.getInstance(LinkParameters.TLS)
    context.init(null, arrayOf(ComputerTrust(ExpectedComputer.WithPin(computer.identity.pin))), null)
    val tls = context.socketFactory
      .createSocket(raw, LinkParameters.SERVER_NAME, LinkParameters.PORT, true) as SSLSocket
    tls.sslParameters = tls.sslParameters.apply { applicationProtocols = arrayOf("h2") }

    val failure = runCatching {
      tls.startHandshake()
      check(tls.inputStream.read() < 0) { "The computer answered." }
    }.exceptionOrNull()

    if (failure != null) {
      assertThat(failure).isInstanceOf(IOException::class.java)
      assertThat(ApiResult.Failed(Failures.toError(failure, 1)).failure()).isEqualTo(LinkFailure.HUNG_UP)
    }
    assertThat(computer.phonesSeen).isEmpty()
    assertThat(computer.requests).isEmpty()
  }

  @Test
  fun anotherKeyThanThePairedComputersIsNotSpokenTo() = runBlocking<Unit> {
    val paired = stack.pairedWith(computer)
    val expected = LinkedComputer(paired.id, SoftwareIdentity.create("other").pin, stack.phone)

    val failure = failureOf(stack.connector.open(DialedTransport(computer), expected))

    assertThat(failure).isEqualTo(LinkFailure.WRONG_KEY)
    // Not even who the phone is: the computer's key is checked before the phone shows its own.
    assertThat(computer.phonesSeen).isEmpty()
    assertThat(computer.requests).isEmpty()
  }

  @Test
  fun tls12IsRefused() = refused(LinkComputer(tlsVersion = "TLSv1.2"))

  @Test
  fun aComputerThatDoesNotSpeakHttp2IsRefused() = refused(LinkComputer(speaksHttp2 = false))

  @Test
  fun aComputerThatDoesNotChooseAProtocolIsRefused() = refused(LinkComputer(negotiates = false))

  @Test
  fun aComputerThatDoesNotAskWhoThePhoneIsIsRefused() = refused(LinkComputer(asksWhoThePhoneIs = false))

  @Test
  fun aComputerThatSaysNothingIsGivenUpAndItsStreamClosed() = runBlocking<Unit> {
    LinkStack(library, LinkTimings(handshake = Duration.ofMillis(300))).use { hurried ->
      val transport = Quiet(DialedTransport(computer))

      val failure = failureOf(hurried.connector.open(transport, hurried.pairedWith(computer)))

      assertThat(failure).isEqualTo(LinkFailure.TIMED_OUT)
      assertThat(transport.dialed.streams.single().isClosed).isTrue()
    }
  }

  @Test
  fun givingUpWhileTheHandshakeWaitsClosesTheStream() = runBlocking<Unit> {
    val transport = Quiet(DialedTransport(computer))
    val attempt = async { stack.connector.open(transport, stack.pairedWith(computer)) }
    withTimeout(5_000) { while (transport.dialed.streams.isEmpty()) delay(10) }

    withTimeout(5_000) { attempt.cancelAndJoin() }

    assertThat(transport.dialed.streams.single().isClosed).isTrue()
  }

  @Test
  fun aTransportWithoutAStreamIsNoSession() = runBlocking<Unit> {
    val transport = object : LinkTransport {
      override val kind = TransportKind.REMOTE

      override suspend fun stream(): LinkStream = throw IOException("nobody came")
    }

    val failure = failureOf(stack.connector.open(transport, stack.pairedWith(computer)))

    assertThat(failure).isEqualTo(LinkFailure.NO_STREAM)
  }

  @Test
  fun aSecondSessionIsNeverResumedFromTheFirst() = runBlocking<Unit> {
    stack.connect(computer, DialedTransport(computer))
    stack.connect(computer, DialedTransport(computer))

    // A resumed session would skip the certificates, and with them the pins.
    assertThat(computer.phonesSeen).containsExactly(stack.phone.pin, stack.phone.pin)
    val certificates = computer.requests.map { it.handshake?.peerCertificates?.single() as X509Certificate }
    assertThat(certificates.map { KeyPin.of(it) }.toSet()).containsExactly(stack.phone.pin)
  }

  private fun refused(other: LinkComputer) = runBlocking<Unit> {
    computer.close()
    computer = other
    stack.pairedWith(computer)
    assertThat(open()).isEqualTo(LinkFailure.INCOMPATIBLE)
    assertThat(computer.requests).isEmpty()
  }

  private suspend fun open(): LinkFailure {
    val paired = LinkedComputer(
      ServerId(computer.computerId), computer.identity.pin, stack.phone,
    )
    return failureOf(stack.connector.open(DialedTransport(computer), paired))
  }

  private fun failureOf(attempt: LinkAttempt): LinkFailure {
    assertWithMessage("$attempt").that(attempt).isInstanceOf(LinkAttempt.Failed::class.java)
    return (attempt as LinkAttempt.Failed).reason
  }

  /** The stream is there, and nothing ever comes out of it. */
  private class Quiet(val dialed: DialedTransport) : LinkTransport by dialed {
    override suspend fun stream(): LinkStream = dialed.stream().also { dialed.streams.last().goSilent() }
  }

  companion object {
    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun libraries(): List<TlsLibrary> = TlsLibrary.entries
  }
}
