package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.PairingChallenge
import com.mapineda48.phonotrainer.core.network.api.PairingLink
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.network.support.TlsLibrary
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.util.Base64
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** The connection a pairing happens on (docs/phone-link.md 4.2): which keys it accepts, and the only two requests. */
@RunWith(Parameterized::class)
internal class PairingLinkTest(library: TlsLibrary) {
  private val computer = LinkComputer()
  private val stack = LinkStack(library)

  init {
    // While it shows a code, the computer lets in a phone it does not know.
    computer.knownPhones += stack.phone.pin
  }

  @After
  fun close() {
    stack.close()
    computer.close()
  }

  @Test
  fun withATypedCodeAnyKeyIsAcceptedAndSaysWhichItIs() = runBlocking<Unit> {
    opened(ExpectedComputer.AnyKey).use { link ->
      assertThat(link.computerPin).isEqualTo(computer.identity.pin)
      assertThat(link.phonePin).isEqualTo(stack.phone.pin)
    }
  }

  @Test
  fun withAScannedCodeOnlyItsKeyIsAccepted() = runBlocking<Unit> {
    opened(ExpectedComputer.WithPin(computer.identity.pin)).close()

    val other = ExpectedComputer.WithPin(SoftwareIdentity.create("other").pin)
    val opening = stack.pairing.open(DialedTransport(computer), stack.phone, other)

    assertThat(opening).isEqualTo(PairingOpening.Failed(LinkFailure.WRONG_KEY))
  }

  /** Accepting any key is a property of the pairing alone: the same computer gets no session with another pin. */
  @Test
  fun aSessionNeverAcceptsAnyKey() = runBlocking<Unit> {
    opened(ExpectedComputer.AnyKey).close()

    val paired = LinkedComputer(ServerId(computer.computerId), SoftwareIdentity.create("other").pin, stack.phone)
    val attempt = stack.connector.open(DialedTransport(computer), paired)

    assertThat(attempt).isEqualTo(LinkAttempt.Failed(LinkFailure.WRONG_KEY))
  }

  @Test
  fun theTwoStepsTravelAsTheDocumentSays() = runBlocking<Unit> {
    computer.on(START) { computer.json("""{"nonce": "${text(NONCE)}", "proof": "${text(PROOF)}"}""") }
    computer.on(FINISH) {
      computer.json(
        """{"device_id": "device_1", "computer_id": "computer_1", "library_id": "library_1", "name": "Study", """ +
          """"discovery_key": "${text(KEY)}"}""",
      )
    }
    opened(ExpectedComputer.AnyKey).use { link ->
      val challenge = (link.start(PROOF) as ApiResult.Ok<PairingChallenge>).value
      val grant = (link.finish(NONCE, PROOF, "Phone \"one\"") as ApiResult.Ok<LinkGrant>).value

      assertThat(challenge.nonce).isEqualTo(NONCE)
      assertThat(challenge.proof).isEqualTo(PROOF)
      assertThat(grant.deviceId.value).isEqualTo("device_1")
      assertThat(grant.computerId.value).isEqualTo("computer_1")
      assertThat(grant.libraryId.value).isEqualTo("library_1")
      assertThat(grant.name).isEqualTo("Study")
      assertThat(grant.discoveryKey).isEqualTo(KEY)
    }
    val (start, finish) = computer.requests
    assertThat(start.method).isEqualTo("POST")
    assertThat(start.headers["Content-Type"]).startsWith("application/json")
    assertThat(start.body?.utf8()).isEqualTo("""{"protocol":2,"seal":"${text(PROOF)}"}""")
    assertThat(finish.body?.utf8())
      .isEqualTo("""{"nonce":"${text(NONCE)}","proof":"${text(PROOF)}","name":"Phone \"one\""}""")
    assertThat(computer.requests.map { it.connectionIndex }.toSet()).containsExactly(0)
  }

  @Test
  fun aRefusalKeepsItsCode() = runBlocking<Unit> {
    computer.on(FINISH) { computer.json("""{"detail": "That is not the code.", "code": "code_invalid"}""", 403) }

    opened(ExpectedComputer.AnyKey).use { link ->
      val refused = link.finish(NONCE, PROOF, "Phone") as ApiResult.Refused

      assertThat(refused.status).isEqualTo(403)
      assertThat(refused.code).isEqualTo("code_invalid")
    }
  }

  /** The computer of the tests, as the real one (4.2): with a code on screen it lets strangers in, to pair and no more. */
  @Test
  fun aCodeOnTheScreenLetsAStrangerPairAndNothingElse() = runBlocking<Unit> {
    computer.knownPhones.clear()
    val paired = LinkedComputer(ServerId(computer.computerId), computer.identity.pin, stack.phone)
    val code = computer.showCode()
    assertThat(stack.connector.open(DialedTransport(computer), paired)).isInstanceOf(LinkAttempt.Failed::class.java)

    opened(ExpectedComputer.WithPin(computer.identity.pin)).use { link ->
      assertThat((link.start(PROOF) as ApiResult.Ok<PairingChallenge>).value.proof.size).isEqualTo(32)
      // The nonce does not open the seal.
      val refused = link.finish(NONCE, PROOF, "Phone") as ApiResult.Refused
      assertThat(refused.code).isEqualTo("code_invalid")
    }
    assertThat(code.asked).isEmpty()
    assertThat(computer.knownPhones).isEmpty()

    computer.hideCode()
    val opening = stack.pairing.open(DialedTransport(computer), stack.phone, ExpectedComputer.AnyKey)
    // In TLS 1.3 the phone may finish its handshake before the computer refuses it: then the first step fails.
    if (opening is PairingOpening.Opened) {
      opening.link.use { assertThat(it.start(PROOF)).isInstanceOf(ApiResult.Failed::class.java) }
    }
  }

  @Test
  fun bytesOfAnotherLengthAreNoAnswer() = runBlocking<Unit> {
    computer.on(START) { computer.json("""{"nonce": "${text(NONCE + 1)}", "proof": "${text(PROOF)}"}""") }

    opened(ExpectedComputer.AnyKey).use { link ->
      assertThat(link.start(PROOF)).isEqualTo(ApiResult.Failed(AppError.Computer.Malformed))
    }
  }

  @Test
  fun nobodyPairsFromAfar() {
    val remote = DialedTransport(computer, TransportKind.REMOTE)

    assertThrows(IllegalArgumentException::class.java) {
      runBlocking { stack.pairing.open(remote, stack.phone, ExpectedComputer.AnyKey) }
    }
    assertThat(remote.asked).isEqualTo(0)
  }

  private suspend fun opened(expected: ExpectedComputer): PairingLink {
    val opening = stack.pairing.open(DialedTransport(computer), stack.phone, expected)
    return (opening as PairingOpening.Opened).link
  }

  private fun text(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

  companion object {
    private const val START = "/api/phone/pair/start"
    private const val FINISH = "/api/phone/pair/finish"
    private val NONCE = ByteArray(16) { it.toByte() }
    private val PROOF = ByteArray(32) { (0xff - it).toByte() }
    private val KEY = ByteArray(32) { (3 * it).toByte() }

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun libraries(): List<TlsLibrary> = TlsLibrary.entries
  }
}
