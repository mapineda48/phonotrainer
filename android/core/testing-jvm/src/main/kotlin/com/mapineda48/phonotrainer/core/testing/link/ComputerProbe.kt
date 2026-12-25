package com.mapineda48.phonotrainer.core.testing.link

import java.nio.ByteBuffer
import java.security.SecureRandom
import java.time.Instant
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** The computer's half of finding the phone (docs/phone-link.md 6.1): the question it sends, and what it reads back. */
object ComputerProbe {
  /** Where the port is in the phone's answer. */
  private const val PORT_AT = 21
  private const val TAG_BYTES = 16
  private val random = SecureRandom()

  /** A probe signed with [key] that the computer sent [at] that time, each with another nonce. */
  fun of(key: ByteArray, at: Instant): ByteArray {
    val nonce = ByteArray(TAG_BYTES).also(random::nextBytes)
    val content = ByteBuffer.allocate("PTL1".length + 1 + nonce.size + Long.SIZE_BYTES)
      .put("PTL1".toByteArray()).put(1).put(nonce).putLong(at.epochSecond).array()
    val mac = Mac.getInstance("HmacSHA256").apply { init(SecretKeySpec(key, "HmacSHA256")) }
    return content + mac.doFinal(content).copyOf(TAG_BYTES)
  }

  /** The port that the phone says it is listening on. */
  fun portIn(answer: ByteArray): Int = ByteBuffer.wrap(answer).getShort(PORT_AT).toInt() and 0xffff
}
