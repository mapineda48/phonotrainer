package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentities
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import java.io.ByteArrayInputStream
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.PrivateKey
import java.security.PublicKey
import java.security.Signature
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * An identity of the link whose key is an ordinary one of the JVM (docs/phone-link.md 3.2): the phone's in tests, and
 * the computer's, which has the same shape.
 */
class SoftwareIdentity private constructor(override val alias: String, keys: KeyPair) : PhoneIdentity {
  override val privateKey: PrivateKey = keys.private
  override val certificate: X509Certificate = SelfSigned.certificate(keys.public, keys.private)
  override val pin: KeyPin = checkNotNull(KeyPin.of(certificate)) { "not a P-256 key" }

  /** Shows the key of [other], which is public, and signs with its own: it does not have the other's private key. */
  fun posingAs(other: SoftwareIdentity): SoftwareIdentity =
    SoftwareIdentity(alias, KeyPair(other.certificate.publicKey, privateKey))

  companion object {
    // Lint warns of the random numbers of Android 4.3: a JVM module cannot tell it that the app starts at Android 10.
    @SuppressLint("TrulyRandom")
    fun create(alias: String): SoftwareIdentity {
      val generator = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }
      return SoftwareIdentity(alias, generator.generateKeyPair())
    }
  }
}

/** Android's annotation, which a JVM module does not have: lint knows it in compiled classes by its name alone. */
@Retention(AnnotationRetention.BINARY)
@Target(AnnotationTarget.FUNCTION)
internal annotation class SuppressLint(vararg val value: String)

/** The phone's keys, in memory. */
class FakePhoneIdentities : PhoneIdentities {
  private val made = AtomicInteger()
  val kept = ConcurrentHashMap<String, PhoneIdentity>()

  override suspend fun create(): PhoneIdentity =
    SoftwareIdentity.create("phone_${made.incrementAndGet()}").also { kept[it.alias] = it }

  override suspend fun find(alias: String): PhoneIdentity? = kept[alias]

  override suspend fun delete(alias: String) {
    kept.remove(alias)
  }

  override suspend fun deleteAllBut(alias: String?) {
    kept.keys.removeIf { it != alias }
  }
}

/**
 * The smallest X.509 v3 certificate, written byte by byte because the JDK has no public way to make one. It expired in
 * 1971: whoever looked at its dates would refuse it, and the link must not look at them.
 */
internal object SelfSigned {
  private const val SEQUENCE = 0x30
  private const val SET = 0x31
  private const val INTEGER = 0x02
  private const val BIT_STRING = 0x03
  private const val OBJECT_ID = 0x06
  private const val UTF8 = 0x0c
  private const val UTC_TIME = 0x17
  private const val VERSION = 0xa0
  private const val SHORT_LENGTH = 0x80
  private const val BYTE = 0xff

  private val ECDSA_WITH_SHA256 = byteArrayOf(0x2a, 0x86.toByte(), 0x48, 0xce.toByte(), 0x3d, 0x04, 0x03, 0x02)
  private val COMMON_NAME = byteArrayOf(0x55, 0x04, 0x03)

  fun certificate(key: PublicKey, signer: PrivateKey): X509Certificate {
    val algorithm = der(SEQUENCE, der(OBJECT_ID, ECDSA_WITH_SHA256))
    val name = der(SEQUENCE, der(SET, der(SEQUENCE, der(OBJECT_ID, COMMON_NAME), der(UTF8, "device".toByteArray()))))
    val validity =
      der(SEQUENCE, der(UTC_TIME, "700101000000Z".toByteArray()), der(UTC_TIME, "710101000000Z".toByteArray()))
    val content = der(
      SEQUENCE,
      der(VERSION, der(INTEGER, byteArrayOf(2))),
      der(INTEGER, byteArrayOf(1)),
      algorithm, name, validity, name, key.encoded,
    )
    val signature = Signature.getInstance("SHA256withECDSA").run {
      initSign(signer)
      update(content)
      sign()
    }
    val encoded = der(SEQUENCE, content, algorithm, der(BIT_STRING, byteArrayOf(0) + signature))
    return CertificateFactory.getInstance("X.509").generateCertificate(ByteArrayInputStream(encoded)) as X509Certificate
  }

  private fun der(tag: Int, vararg parts: ByteArray): ByteArray {
    val content = parts.fold(ByteArray(0), ByteArray::plus)
    return byteArrayOf(tag.toByte()) + length(content.size) + content
  }

  private fun length(size: Int): ByteArray = when {
    size < SHORT_LENGTH -> byteArrayOf(size.toByte())
    size <= BYTE -> byteArrayOf((SHORT_LENGTH or 1).toByte(), size.toByte())
    else -> byteArrayOf((SHORT_LENGTH or 2).toByte(), (size shr Byte.SIZE_BITS).toByte(), size.toByte())
  }
}
