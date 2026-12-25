package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ProbeOutcome
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.PairingChallenge
import com.mapineda48.phonotrainer.core.network.api.PairingLink
import com.mapineda48.phonotrainer.core.network.api.PairingLinks
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.util.Base64
import kotlin.coroutines.ContinuationInterceptor
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * A computer that calls to pair, in memory: what [FakePairingLinks] opens. [hangsUp] is a call that comes to nothing,
 * and [confirms] holds the answer to the last step until the person at the computer says something.
 */
class PairingCaller(
  val pairing: ComputerPairing,
  override val kind: TransportKind = TransportKind.WIFI,
  val hangsUp: LinkFailure? = null,
) : LinkTransport {
  /** The person at this computer: what they say, when they say it. Set to a complete one, they are quick. */
  var confirms: CompletableDeferred<Unit> = CompletableDeferred(Unit)

  /** The connection drops while the phone waits for the last answer. */
  var cutAtTheEnd: Boolean = false

  override suspend fun stream(): LinkStream = error("There are no bytes in memory.")
}

/**
 * [PairingLinks] over [ComputerPairing]s, without sockets nor TLS: for the tests of the ceremony, whose clock is
 * virtual. That the real one does the same is tested where it is, with `LinkComputer`.
 */
class FakePairingLinks : PairingLinks {
  /** The links that are open now: whoever ends a pairing has to close its own. */
  val open = mutableSetOf<PairingLink>()

  /** Where the links were used: never the thread of a screen. */
  val usedOn = mutableSetOf<ContinuationInterceptor?>()

  override suspend fun open(
    transport: LinkTransport,
    phone: PhoneIdentity,
    expected: ExpectedComputer,
  ): PairingOpening {
    usedOn += currentCoroutineContext()[ContinuationInterceptor]
    val caller = transport as PairingCaller
    caller.hangsUp?.let { return PairingOpening.Failed(it) }
    if (expected is ExpectedComputer.WithPin && expected.pin != caller.pairing.pin) {
      return PairingOpening.Failed(LinkFailure.WRONG_KEY)
    }
    return PairingOpening.Opened(Link(caller, phone.pin).also { open += it })
  }

  private inner class Link(private val caller: PairingCaller, override val phonePin: KeyPin) : PairingLink {
    override val computerPin: KeyPin = caller.pairing.pin

    override suspend fun start(seal: ByteArray): ApiResult<PairingChallenge> {
      val body = buildJsonObject {
        put("protocol", 2)
        put("seal", text(seal))
      }
      return answer(caller.pairing.start(this, phonePin, body.toString())) {
        PairingChallenge(bytes("nonce"), bytes("proof"))
      }
    }

    override suspend fun finish(nonce: ByteArray, proof: ByteArray, name: String): ApiResult<LinkGrant> {
      val body = buildJsonObject {
        put("nonce", text(nonce))
        put("proof", text(proof))
        put("name", name)
      }
      usedOn += currentCoroutineContext()[ContinuationInterceptor]
      caller.confirms.await()
      if (caller.cutAtTheEnd) return ApiResult.Failed(AppError.Computer.Unreachable(ProbeOutcome.Reset))
      return answer(caller.pairing.finish(this, body.toString())) {
        LinkGrant(
          DeviceId(text("device_id")), ServerId(text("computer_id")), LibraryId(text("library_id")), text("name"),
          bytes("discovery_key"),
        )
      }
    }

    override fun close() {
      open -= this
    }
  }

  private fun <T> answer(answer: ComputerPairing.Answer, read: JsonObject.() -> T): ApiResult<T> {
    val body = Json.parseToJsonElement(answer.body).jsonObject
    return if (answer.code == 200) ApiResult.Ok(body.read(), answer.code) else refused(answer.code, body)
  }

  private fun refused(status: Int, body: JsonObject) = ApiResult.Refused(status, body.text("code"), body.text("detail"))

  private fun JsonObject.text(name: String): String = getValue(name).jsonPrimitive.content

  private fun JsonObject.bytes(name: String): ByteArray = Base64.getUrlDecoder().decode(text(name))

  private fun text(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
}
