package com.mapineda48.phonotrainer.core.network.api

import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import java.io.Closeable

/** What the phone knows about the computer's key when it pairs (docs/phone-link.md 4.2). */
sealed interface ExpectedComputer {
  /** The QR code said which key: any other ends the connection. */
  data class WithPin(val pin: KeyPin) : ExpectedComputer

  /** A typed code says nothing about the key: only the computer's proof vouches for it. */
  data object AnyKey : ExpectedComputer
}

/**
 * Opens the connection a pairing happens on (docs/phone-link.md 4.2). It is not a [LinkSession] and cannot become one:
 * it may accept a key nobody has seen before, so it offers the two steps of the ceremony and no other request.
 */
interface PairingLinks {
  /** [transport] is USB or Wi-Fi: whoever pairs has to be there (4.1). */
  suspend fun open(transport: LinkTransport, phone: PhoneIdentity, expected: ExpectedComputer): PairingOpening
}

sealed interface PairingOpening {
  data class Opened(val link: PairingLink) : PairingOpening

  data class Failed(val reason: LinkFailure) : PairingOpening
}

/** The two steps of the ceremony. The proofs are the caller's to make and to check. */
interface PairingLink : Closeable {
  /** The key the computer showed on this very connection: `pin_c`. */
  val computerPin: KeyPin

  /** The key this phone showed on it: `pin_p`. */
  val phonePin: KeyPin

  /** `POST /api/phone/pair/start` with the seal of the phone's nonce. */
  suspend fun start(seal: ByteArray): ApiResult<PairingChallenge>

  /** `POST /api/phone/pair/finish`: answers once the person confirms on the computer, which may take a minute. */
  suspend fun finish(nonce: ByteArray, proof: ByteArray, name: String): ApiResult<LinkGrant>
}

/** The computer's answer to the first step: its nonce (16 bytes) and its proof (32 bytes), not checked yet. */
class PairingChallenge(val nonce: ByteArray, val proof: ByteArray)

/** What the phone keeps of a pairing. [discoveryKey] (32 bytes) is a secret: it recognizes the computer's probes. */
class LinkGrant(
  val deviceId: DeviceId,
  val computerId: ServerId,
  val libraryId: LibraryId,
  val name: String,
  val discoveryKey: ByteArray,
)
