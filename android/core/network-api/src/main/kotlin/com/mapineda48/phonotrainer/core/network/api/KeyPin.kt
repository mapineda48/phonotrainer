package com.mapineda48.phonotrainer.core.network.api

import java.security.MessageDigest
import java.security.cert.X509Certificate
import java.util.Locale

/**
 * The pin of a computer's or a phone's key (docs/phone-link.md 3.2): the SHA-256 of its certificate's
 * SubjectPublicKeyInfo, the only part of a certificate the link compares. It is public.
 */
class KeyPin private constructor(private val digest: ByteArray) {
  /** The 32 bytes, a copy. */
  fun toBytes(): ByteArray = digest.copyOf()

  override fun equals(other: Any?): Boolean = other is KeyPin && MessageDigest.isEqual(digest, other.digest)

  override fun hashCode(): Int = digest.contentHashCode()

  /** The first bytes only: enough to tell two keys apart while debugging. */
  override fun toString(): String =
    digest.take(SHOWN_BYTES).joinToString("", "KeyPin(", "…)") { byte -> "%02x".format(Locale.ROOT, byte) }

  companion object {
    const val BYTES: Int = 32
    private const val SHOWN_BYTES = 4

    /** What precedes the point in the SubjectPublicKeyInfo of every uncompressed P-256 key. */
    private val P256_PREFIX = byteArrayOf(
      0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86.toByte(), 0x48, 0xce.toByte(), 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
      0x86.toByte(), 0x48, 0xce.toByte(), 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
    )
    private const val P256_BYTES = 91

    /** The pin whose [BYTES] bytes were stored or read from a pairing code. */
    fun of(bytes: ByteArray): KeyPin {
      require(bytes.size == BYTES) { "A pin has $BYTES bytes, not ${bytes.size}." }
      return KeyPin(bytes.copyOf())
    }

    /** The pin of a key given as its SubjectPublicKeyInfo (DER). */
    fun ofKey(subjectPublicKeyInfo: ByteArray): KeyPin =
      KeyPin(MessageDigest.getInstance("SHA-256").digest(subjectPublicKeyInfo))

    /**
     * The pin of [certificate]'s key, or null when it is not an EC P-256 key: the link has no other kind (3.2), and
     * during pairing with a typed code this is the only thing asked of a key nobody has seen before.
     */
    fun of(certificate: X509Certificate): KeyPin? {
      val key = certificate.publicKey?.encoded ?: return null
      if (key.size != P256_BYTES || !key.copyOf(P256_PREFIX.size).contentEquals(P256_PREFIX)) return null
      return ofKey(key)
    }
  }
}
