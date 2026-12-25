package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.network.api.KeyPin
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.Base64
import java.util.Locale
import java.util.concurrent.CopyOnWriteArrayList
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlin.random.Random
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * The computer's side of one pairing code (docs/phone-link.md 4.2, `crates/link/src/pairing.rs`), for the tests of the
 * phone's. It makes its own calculations, so that a mistake of the phone's is not repeated here.
 *
 * It takes its [pin] from whoever serves it: a computer that knows the code and is not the one on the desk is another
 * [ComputerPairing] with the same [secret] and another pin.
 */
class ComputerPairing(
  val pin: KeyPin,
  val secret: ByteArray = Random.nextBytes(SECRET_BYTES),
  private val grant: () -> Grant = { Grant() },
) {
  /** What the person at the computer is asked to confirm. */
  data class Asking(val name: String, val digits: String)

  /** An answer to a phone's request. */
  class Answer(val code: Int, val body: String)

  /** What the phone is given when the person says yes. */
  data class Grant(
    val deviceId: String = "33333333-3333-4333-8333-333333333333",
    val computerId: String = "11111111-1111-4111-8111-111111111111",
    val libraryId: String = "22222222-2222-4222-8222-222222222222",
    val name: String = "Study",
    val discoveryKey: ByteArray = ByteArray(PROOF_BYTES) { (7 * it).toByte() },
  )

  private class Started(val phone: KeyPin, val seal: ByteArray, val nonce: ByteArray)

  private val lock = Any()
  private val started = HashMap<Any, Started?>()
  private val proofKey = hkdf("pt2/pair/proof")

  /** The key its probes are signed with while it shows this code: a phone with another code does not answer them. */
  val probeKey: ByteArray = hkdf("pt2/pair/probe")

  /** The text of the QR code, and the one the person types. */
  val scanned: String = "PT2:" + base32(byteArrayOf(1) + secret + pin.toBytes())
  val typed: String = base32(secret).chunked(TYPED_GROUP).joinToString("-")

  /** Who asked to be confirmed, in order: the name, and the digits this computer shows for it. */
  val asked = CopyOnWriteArrayList<Asking>()

  /** The phone it stored. */
  @Volatile var paired: KeyPin? = null
    private set

  /** What the person at the computer says, on the thread that answers the phone: it may take its time. */
  @Volatile var person: (Asking) -> Boolean = { true }

  /** The code of the error that it answers from now on: `code_expired`, `code_locked`, `code_used`… */
  @Volatile var refuses: String? = null

  /** It answers the first step without knowing the code. */
  @Volatile var guesses: Boolean = false

  /** `POST /api/phone/pair/start` over [connection], on which the phone showed [phone]. */
  fun start(connection: Any, phone: KeyPin, body: String): Answer {
    refuses?.let { return error(it) }
    val asked = parse(body) ?: return error("invalid_request")
    val seal = asked.bytes("seal")
    if (asked["protocol"]?.jsonPrimitive?.int != PROTOCOL || seal?.size != PROOF_BYTES) return error("invalid_request")
    val nonce = Random.nextBytes(NONCE_BYTES)
    val transcript = synchronized(lock) {
      if (connection in started) return error("invalid_request")
      transcript(Started(phone, seal, nonce).also { started[connection] = it })
    }
    val proof = if (guesses) ByteArray(PROOF_BYTES) else hmac(proofKey, "c".toByteArray() + transcript)
    return Answer(
      OK,
      buildJsonObject {
        put("nonce", text(nonce))
        put("proof", text(proof))
      }.toString(),
    )
  }

  /** `POST /api/phone/pair/finish` over [connection]: it answers when the person has said something. */
  fun finish(connection: Any, body: String): Answer {
    refuses?.let { return error(it) }
    val said = parse(body) ?: return error("invalid_request")
    val name = said["name"]?.jsonPrimitive?.content.orEmpty()
    if (name.isBlank() || name.codePointCount(0, name.length) > LONGEST_NAME) return error("invalid_request")
    val start = synchronized(lock) { started.put(connection, null) } ?: return error("invalid_request")
    val nonce = said.bytes("nonce") ?: return error("invalid_request")
    val transcript = transcript(start)
    val fits = MessageDigest.getInstance("SHA-256").digest("pt2/pair/nonce".toByteArray() + nonce)
      .contentEquals(start.seal) &&
      hmac(proofKey, "p".toByteArray() + transcript + nonce).contentEquals(said.bytes("proof"))
    if (!fits) return error("code_invalid")
    refuses = "code_used"
    val number = ByteBuffer.wrap(hmac(proofKey, "n".toByteArray() + transcript + nonce)).int.toUInt() % DIGITS_LIMIT
    val asking = Asking(name, String.format(Locale.ROOT, "%06d", number.toInt()))
    asked += asking
    if (!person(asking)) return error("not_confirmed")
    paired = start.phone
    val granted = grant()
    return Answer(
      OK,
      buildJsonObject {
        put("device_id", granted.deviceId)
        put("computer_id", granted.computerId)
        put("library_id", granted.libraryId)
        put("name", granted.name)
        put("discovery_key", text(granted.discoveryKey))
      }.toString(),
    )
  }

  private fun transcript(start: Started): ByteArray =
    "pt2-pair".toByteArray() + byteArrayOf(1) + pin.toBytes() + start.phone.toBytes() + start.seal + start.nonce

  private fun parse(body: String): JsonObject? = runCatching { Json.parseToJsonElement(body).jsonObject }.getOrNull()

  private fun JsonObject.bytes(name: String): ByteArray? =
    runCatching { Base64.getUrlDecoder().decode(this[name]?.jsonPrimitive?.content) }.getOrNull()

  private fun error(code: String): Answer {
    val status = when (code) {
      "invalid_request" -> BAD_REQUEST
      "server_error" -> SERVER_ERROR
      else -> FORBIDDEN
    }
    return Answer(status, """{"detail": "The computer says no.", "code": "$code"}""")
  }

  private fun hkdf(info: String): ByteArray =
    hmac(hmac(ByteArray(PROOF_BYTES), secret), info.toByteArray() + byteArrayOf(1))

  private fun hmac(key: ByteArray, message: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run {
    init(SecretKeySpec(key, "HmacSHA256"))
    doFinal(message)
  }

  private fun text(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

  private companion object {
    const val PROTOCOL = 2
    const val SECRET_BYTES = 10
    const val NONCE_BYTES = 16
    const val PROOF_BYTES = 32
    const val TYPED_GROUP = 4
    const val LONGEST_NAME = 60
    const val DIGITS_LIMIT = 1_000_000u
    const val OK = 200
    const val BAD_REQUEST = 400
    const val FORBIDDEN = 403
    const val SERVER_ERROR = 500
    const val ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"

    /** RFC 4648 without padding. */
    fun base32(bytes: ByteArray): String {
      val bits = bytes.joinToString("") { (it.toInt() and 0xff).toString(2).padStart(Byte.SIZE_BITS, '0') }
      return bits.chunked(5).joinToString("") { ALPHABET[it.padEnd(5, '0').toInt(2)].toString() }
    }
  }
}
