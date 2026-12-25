package com.mapineda48.phonotrainer.core.network.api

import java.security.PrivateKey
import java.security.cert.X509Certificate

/**
 * The key this phone shows to one computer (docs/phone-link.md 3.2 and 3.7): EC P-256, one per paired computer, so two
 * computers cannot tell that they know the same phone.
 */
interface PhoneIdentity {
  /** The name to find it by again: what the pairing keeps ([PhoneIdentities.find]). */
  val alias: String

  /** Self-signed; the computer reads nothing in it but the key. */
  val certificate: X509Certificate

  /** On a phone, a handle to a key of the Android Keystore: it signs, and its bytes cannot be read. */
  val privateKey: PrivateKey

  /** The pin of [certificate]: `pin_p` of the pairing (4.2). */
  val pin: KeyPin
}

/** The phone's keys. The app keeps them in the Android Keystore; JVM tests use ordinary ones. */
interface PhoneIdentities {
  /**
   * Makes the key for a computer that is about to be paired.
   *
   * @throws PhoneIdentityException when the keystore cannot.
   */
  suspend fun create(): PhoneIdentity

  /**
   * The identity made under [alias], or null when the phone no longer has it (another phone's backup, a wiped
   * keystore): the pairing is lost and the phone has to pair again.
   */
  suspend fun find(alias: String): PhoneIdentity?

  /** Deletes the key: the computer was forgotten, or the pairing did not end well. Nothing happens if it is gone. */
  suspend fun delete(alias: String)

  /**
   * Deletes every key but the one under [alias], or all of them if it is null: those of a pairing or a forgetting that
   * the system cut short by ending the app.
   */
  suspend fun deleteAllBut(alias: String?)
}

/** The phone's keystore could not make a key. */
class PhoneIdentityException(cause: Throwable) : Exception("The phone could not make its key.", cause)
