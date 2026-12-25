package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.connectivity.support.LinkVector
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import org.junit.Test

/** The two forms of a pairing code (docs/phone-link.md 4.2), as the camera and a person give them. */
class PairingCodeTest {
  @Test
  fun theQrCodeGivesTheSecretAndTheComputersKey() {
    LinkVector.pairings().forEach { vector ->
      val code = checkNotNull(PairingCode.read(vector.text("qr"))) { "$vector" }

      assertThat(code.secret).isEqualTo(vector.bytes("secret"))
      assertThat(code.computer).isEqualTo(ExpectedComputer.WithPin(KeyPin.of(vector.bytes("computer_pin"))))
    }
  }

  @Test
  fun theTypedCodeGivesTheSecretAndNoKey() {
    LinkVector.pairings().forEach { vector ->
      val code = checkNotNull(PairingCode.read(vector.text("typed"))) { "$vector" }

      assertThat(code.secret).isEqualTo(vector.bytes("secret"))
      assertThat(code.computer).isEqualTo(ExpectedComputer.AnyKey)
    }
  }

  @Test
  fun aPersonMayTypeItInTheirOwnWay() {
    val vector = LinkVector.pairings().first()
    val typed = vector.text("typed")
    val ways = listOf(
      typed.lowercase(),
      typed.replace("-", ""),
      typed.replace("-", " "),
      typed.replace('-', '\u2013'),
      typed.replace('-', '\u2014').lowercase(),
      "  $typed\n",
      typed.replace("-", " - "),
      typed.replace("-", "").chunked(2).joinToString("-"),
      typed.replace('-', '\u00a0'),
    )

    ways.forEach { way ->
      assertWithMessage(way).that(PairingCode.read(way)?.secret).isEqualTo(vector.bytes("secret"))
    }
  }

  @Test
  fun whateverElseIsNoCode() {
    val vector = LinkVector.pairings().first()
    val typed = vector.text("typed")
    val qr = vector.text("qr")
    val others = listOf(
      "",
      "PT2:",
      "https://example.org/",
      typed.dropLast(1),
      typed + "A",
      typed.replaceFirstChar { '0' },
      typed.replaceFirstChar { '1' },
      qr.dropLast(1),
      qr + "A",
      qr.removePrefix("PT2:"),
      qr.replace("PT2:", "PT1:"),
      "PT2:$typed",
      // The first byte says the version: this is the same code as version 2.
      qr.replace("PT2:A", "PT2:B"),
      // The last character holds a bit too many, which must be empty.
      qr.dropLast(1) + "H",
    )

    others.forEach { text -> assertWithMessage(text).that(PairingCode.read(text)).isNull() }
  }

  @Test
  fun aCodeDoesNotSpellItsSecret() {
    val vector = LinkVector.pairings().first()

    val shown = PairingCode.read(vector.text("qr")).toString()

    assertThat(shown).doesNotContain(vector.text("secret"))
    assertThat(shown).doesNotContain(vector.bytes("secret").contentToString())
  }

  /** The examples of RFC 4648, section 10. */
  @Test
  fun base32IsTheOneOfTheStandard() {
    val examples = mapOf(
      "" to "", "MY" to "f", "MZXQ" to "fo", "MZXW6" to "foo", "MZXW6YQ" to "foob", "MZXW6YTB" to "fooba",
      "MZXW6YTBOI" to "foobar",
    )

    examples.forEach { (text, bytes) ->
      assertWithMessage(text).that(Base32.decode(text)).isEqualTo(bytes.toByteArray(Charsets.US_ASCII))
    }
    // One character is no byte, and spare bits are zeros.
    listOf("M", "MZX", "MZXW6Y", "MZ", "MZXW7").forEach { text ->
      assertWithMessage(text).that(Base32.decode(text)).isNull()
    }
  }
}
