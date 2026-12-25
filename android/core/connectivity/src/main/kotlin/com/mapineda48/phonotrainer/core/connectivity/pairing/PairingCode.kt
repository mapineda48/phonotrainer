package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin

/**
 * A pairing code as the phone received it (docs/phone-link.md 4.2): the secret the computer drew, and what the code
 * says about the computer's key. The camera reads `PT2:` and the base32 of `0x01 | S | pin_c`; a person types the
 * base32 of `S` alone.
 */
internal class PairingCode private constructor(val secret: ByteArray, val computer: ExpectedComputer) {
  /** Without the secret, which must not reach a log. */
  override fun toString(): String = "PairingCode($computer)"

  companion object {
    const val SECRET_BYTES: Int = 10
    private const val PREFIX = "PT2:"
    private const val VERSION: Byte = 1

    /**
     * Reads the text of a QR code or what a person typed, or returns null when it is not a code of this version. The
     * person may use lower case, leave the dashes out, put them elsewhere (keyboards like to change them for longer
     * ones) and add spaces.
     */
    fun read(text: String): PairingCode? {
      val written = text.filterNot { it.isWhitespace() || it.category == CharCategory.DASH_PUNCTUATION }
      return if (written.startsWith(PREFIX, ignoreCase = true)) {
        Base32.decode(written.substring(PREFIX.length))?.let(::scanned)
      } else {
        Base32.decode(written)?.let(::typed)
      }
    }

    private fun scanned(bytes: ByteArray): PairingCode? {
      if (bytes.size != 1 + SECRET_BYTES + KeyPin.BYTES || bytes[0] != VERSION) return null
      val pin = KeyPin.of(bytes.copyOfRange(1 + SECRET_BYTES, bytes.size))
      return PairingCode(bytes.copyOfRange(1, 1 + SECRET_BYTES), ExpectedComputer.WithPin(pin))
    }

    private fun typed(bytes: ByteArray): PairingCode? =
      if (bytes.size == SECRET_BYTES) PairingCode(bytes, ExpectedComputer.AnyKey) else null
  }
}

/** Base32 of RFC 4648 without padding, in either case. */
internal object Base32 {
  private const val ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
  private const val CHAR_BITS = 5

  /** The bytes of [text], or null when no bytes are written like that. */
  fun decode(text: String): ByteArray? {
    val bytes = ByteArray(text.length * CHAR_BITS / Byte.SIZE_BITS)
    var bits = 0
    var held = 0
    var next = 0
    for (char in text) {
      val value = ALPHABET.indexOf(char, ignoreCase = true)
      if (value < 0) return null
      bits = (bits shl CHAR_BITS) or value
      held += CHAR_BITS
      if (held >= Byte.SIZE_BITS) {
        held -= Byte.SIZE_BITS
        bytes[next++] = (bits shr held).toByte()
        bits = bits and ((1 shl held) - 1)
      }
    }
    // What is left over is less than a character and empty, or the text was cut or mistyped.
    return if (held < CHAR_BITS && bits == 0) bytes else null
  }
}
