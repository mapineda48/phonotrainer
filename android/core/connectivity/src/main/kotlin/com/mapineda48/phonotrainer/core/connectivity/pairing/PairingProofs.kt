package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.network.api.KeyPin
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.Locale
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** The two keys that come out of a pairing code's secret (docs/phone-link.md 4.2). */
internal class PairingKeys(secret: ByteArray) {
  /** `Kproof`: signs what each side proves to the other. */
  val proof: ByteArray = hkdf(secret, "pt2/pair/proof")

  /** `Kprobe`: signs the probes and their answers while there is no discovery key yet. */
  val probe: ByteArray = hkdf(secret, "pt2/pair/probe")

  private companion object {
    /** HKDF-SHA256 (RFC 5869) with an empty salt, which is the same as one of zeros, for one block of output. */
    fun hkdf(secret: ByteArray, info: String): ByteArray {
      val extracted = hmacSha256(ByteArray(HMAC_BYTES), secret)
      return hmacSha256(extracted, info.toByteArray(Charsets.US_ASCII), byteArrayOf(1))
    }
  }
}

/**
 * The calculations of one pairing (docs/phone-link.md 4.2) once the computer has answered the first step. The pins are
 * those of the certificates of the very connection the two sides are talking on: a machine in the middle has others,
 * so nothing it passes on fits.
 */
internal class PairingProofs(
  private val keys: PairingKeys,
  computerPin: KeyPin,
  phonePin: KeyPin,
  private val phoneNonce: ByteArray,
  computerNonce: ByteArray,
) {
  /** `T`: everything both sides must agree on, except the nonce that the phone has only sealed so far. */
  val transcript: ByteArray

  init {
    require(phoneNonce.size == NONCE_BYTES && computerNonce.size == NONCE_BYTES) { "A nonce has $NONCE_BYTES bytes." }
    transcript = TITLE + VERSION + computerPin.toBytes() + phonePin.toBytes() + seal(phoneNonce) + computerNonce
  }

  /** Whether [proof] shows that the computer knows the code's secret. If not, the phone closes and shows no digits. */
  fun isComputers(proof: ByteArray): Boolean =
    MessageDigest.isEqual(hmacSha256(keys.proof, COMPUTER, transcript), proof)

  /** The phone's proof, sent together with its nonce. */
  fun ofPhone(): ByteArray = hmacSha256(keys.proof, PHONE, transcript, phoneNonce)

  /** The six digits that the person compares with those on the computer. */
  fun digits(): String {
    val number = ByteBuffer.wrap(hmacSha256(keys.proof, NUMBER, transcript, phoneNonce)).int.toUInt() % DIGITS_LIMIT
    return "%06d".format(Locale.ROOT, number.toInt())
  }

  companion object {
    const val NONCE_BYTES: Int = 16
    private const val DIGITS_LIMIT = 1_000_000u
    private const val VERSION: Byte = 1
    private val TITLE = "pt2-pair".toByteArray(Charsets.US_ASCII)
    private val SEAL = "pt2/pair/nonce".toByteArray(Charsets.US_ASCII)
    private val COMPUTER = "c".toByteArray(Charsets.US_ASCII)
    private val PHONE = "p".toByteArray(Charsets.US_ASCII)
    private val NUMBER = "n".toByteArray(Charsets.US_ASCII)

    /**
     * What the first step says of the phone's nonce: it fixes it without showing it, so nobody in between can choose
     * the computer's nonce to make the digits of both screens match.
     */
    fun seal(phoneNonce: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(SEAL + phoneNonce)
  }
}

internal const val HMAC_BYTES = 32

/** HMAC-SHA256 of [parts], one after the other. */
internal fun hmacSha256(key: ByteArray, vararg parts: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run {
  init(SecretKeySpec(key, "HmacSHA256"))
  parts.forEach(::update)
  doFinal()
}
