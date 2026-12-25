package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.connectivity.support.LinkVector
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import org.junit.Test

/** The calculations of the pairing against the vectors both sides share (docs/phone-link.md 4.2). */
class PairingProofsTest {
  @Test
  fun everyVectorGivesTheSameResults() {
    LinkVector.pairings().forEach { vector ->
      val keys = PairingKeys(vector.bytes("secret"))
      val proofs = proofs(vector, keys)
      val check = { name: String, actual: ByteArray ->
        assertWithMessage("$vector: $name").that(actual).isEqualTo(vector.bytes(name))
      }

      check("proof_key", keys.proof)
      check("probe_key", keys.probe)
      check("computer_pin", KeyPin.ofKey(vector.bytes("computer_spki")).toBytes())
      check("phone_pin", KeyPin.ofKey(vector.bytes("phone_spki")).toBytes())
      check("phone_seal", PairingProofs.seal(vector.bytes("phone_nonce")))
      check("transcript", proofs.transcript)
      check("phone_proof", proofs.ofPhone())
      assertWithMessage("$vector: computer_proof").that(proofs.isComputers(vector.bytes("computer_proof"))).isTrue()
      assertWithMessage("$vector: digits").that(proofs.digits()).isEqualTo(vector.text("digits"))
    }
  }

  @Test
  fun anyOtherProofIsNotTheComputers() {
    val vector = LinkVector.pairings().first()
    val proofs = proofs(vector)
    val right = vector.bytes("computer_proof")

    for (index in right.indices) {
      val wrong = right.copyOf().also { it[index] = (it[index].toInt() xor 1).toByte() }
      assertThat(proofs.isComputers(wrong)).isFalse()
    }
    assertThat(proofs.isComputers(ByteArray(0))).isFalse()
    assertThat(proofs.isComputers(right.copyOf(31))).isFalse()
    assertThat(proofs.isComputers(right + 0)).isFalse()
    // The phone's own proof, sent back to it, is not the computer's.
    assertThat(proofs.isComputers(proofs.ofPhone())).isFalse()
  }

  /** Somebody in the middle shows other keys: no proof passes and, even with the secret known, no digits match. */
  @Test
  fun aMachineInTheMiddleChangesEverything() {
    val (vector, other) = LinkVector.pairings()
    val keys = PairingKeys(vector.bytes("secret"))
    val honest = proofs(vector, keys)

    val fooled = PairingProofs(
      keys,
      KeyPin.of(other.bytes("computer_pin")),
      KeyPin.of(vector.bytes("phone_pin")),
      vector.bytes("phone_nonce"),
      vector.bytes("computer_nonce"),
    )

    assertThat(fooled.isComputers(vector.bytes("computer_proof"))).isFalse()
    assertThat(fooled.digits()).isNotEqualTo(honest.digits())
  }

  private fun proofs(vector: LinkVector, keys: PairingKeys = PairingKeys(vector.bytes("secret"))) = PairingProofs(
    keys,
    KeyPin.of(vector.bytes("computer_pin")),
    KeyPin.of(vector.bytes("phone_pin")),
    vector.bytes("phone_nonce"),
    vector.bytes("computer_nonce"),
  )
}
