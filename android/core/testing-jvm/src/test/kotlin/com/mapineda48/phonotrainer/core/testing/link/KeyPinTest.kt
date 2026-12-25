package com.mapineda48.phonotrainer.core.testing.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import org.junit.Assert.assertThrows
import org.junit.Test

/** The pin of a key (docs/phone-link.md 3.2), over the certificates that the tests of the link make. */
class KeyPinTest {
  @Test
  fun aPinIsTheHashOfTheKeyAndOfNothingElseInTheCertificate() {
    val keys = ec("secp256r1")
    val one = certificate(keys)
    val other = certificate(keys)

    // The signatures are random, so these are two certificates of one key.
    assertThat(one).isNotEqualTo(other)
    assertThat(KeyPin.of(one)).isEqualTo(KeyPin.of(other))
    assertThat(KeyPin.of(one)?.toBytes()).isEqualTo(MessageDigest.getInstance("SHA-256").digest(keys.public.encoded))
  }

  @Test
  fun onlyAP256KeyHasAPin() {
    assertThat(KeyPin.of(certificate(ec("secp384r1")))).isNull()
  }

  @Test
  fun aPinIsAValueNobodyCanChange() {
    val bytes = ByteArray(KeyPin.BYTES) { it.toByte() }
    val pin = KeyPin.of(bytes)
    bytes[0] = 9
    pin.toBytes()[1] = 9

    assertThat(pin).isEqualTo(KeyPin.of(ByteArray(KeyPin.BYTES) { it.toByte() }))
    assertThat(pin.hashCode()).isEqualTo(KeyPin.of(pin.toBytes()).hashCode())
    assertThat(pin).isNotEqualTo(KeyPin.of(bytes))
    assertThat(pin.toString()).isEqualTo("KeyPin(00010203…)")
    listOf(0, 31, 33).forEach { size ->
      assertThrows(IllegalArgumentException::class.java) { KeyPin.of(ByteArray(size)) }
    }
  }

  private fun ec(curve: String): KeyPair =
    KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec(curve)) }.generateKeyPair()

  private fun certificate(keys: KeyPair): X509Certificate = SelfSigned.certificate(keys.public, keys.private)
}
